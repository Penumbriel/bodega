//! Backend de pacotes.
//!
//! # Decisão (Alpha 1): subprocessos `pacman`/`paru` atrás de um trait
//!
//! A crate `alpm` (libalpm de verdade) foi avaliada e descartada para a
//! Alpha 1: o `alpm-sys` gera os bindings com `bindgen`, que exige
//! `libclang` — uma dependência nova de build que o container do CI
//! (archlinux + base-devel + rust + git) não tem garantida, e que
//! também pesaria no build local. Em vez disso, as operações oficiais
//! vão por subprocesso `pacman` e as do AUR por `paru`, atrás do trait
//! `Backend` abaixo. A troca pela libalpm na Beta é só implementar o
//! mesmo trait com a crate `alpm` — a fila, o D-Bus e a QML não mudam.
//!
//! Privilégio: comandos `pacman` que escrevem no sistema rodam via
//! `pkexec` quando ele existe (o polkit pede a senha na interface
//! gráfica); sem `pkexec`, roda o `pacman` direto e o erro do sistema
//! aparece no `job_finished`. O `paru` NUNCA vai por `pkexec`: ele se
//! recusa a rodar como root e escala sozinho via `sudo`.

use std::cmp::Ordering;
use std::path::Path;

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::types::{JobCommand, Package, Update};

/// Callback de progresso dos jobs: `(linha_de_saída, percentual)`.
/// É síncrono de propósito — quem emite sinais D-Bus a partir dele
/// só precisa de um `send` (também síncrono) num canal.
pub type ProgressCb<'a> = &'a mut (dyn FnMut(&str, u32) + Send);

/// Operações de pacotes que o daemon precisa. A implementação da
/// Alpha 1 é `PacmanBackend` (subprocessos); a Beta pode trocar pela
/// libalpm sem tocar no resto.
#[async_trait]
pub trait Backend: Send + Sync {
    /// Busca nos repositórios oficiais (`pacman -Ss`).
    async fn search_official(&self, terms: &[String]) -> Result<Vec<Package>, String>;
    /// Atualizações oficiais: sincroniza (`pacman -Sy`) e lista (`-Qu`).
    async fn official_updates(&self) -> Result<Vec<Update>, String>;
    /// Pacotes estrangeiros instalados (`pacman -Qm`): (nome, versão).
    /// São os candidatos a atualização do AUR.
    async fn foreign_packages(&self) -> Result<Vec<(String, String)>, String>;
    /// Verdadeiro se o pacote estiver instalado (qualquer origem).
    fn is_installed(&self, name: &str) -> bool;
    /// Executa um comando longo da fila, reportando progresso.
    async fn run_job(&self, command: &JobCommand, progress: ProgressCb<'_>)
        -> Result<(), String>;
}

/// Backend da Alpha 1: `pacman` e `paru` como subprocessos.
pub struct PacmanBackend {
    /// Verdadeiro quando `pkexec` foi encontrado no PATH.
    has_pkexec: bool,
}

impl PacmanBackend {
    pub fn new() -> Self {
        Self {
            has_pkexec: find_in_path("pkexec"),
        }
    }

    /// Monta um `tokio::process::Command`; com `privileged=true` e
    /// `pkexec` disponível, o comando roda via `pkexec <programa>`.
    fn make_command(&self, program: &str, args: &[String], privileged: bool) -> Command {
        if privileged && self.has_pkexec {
            let mut cmd = Command::new("pkexec");
            cmd.arg(program);
            cmd.args(args);
            cmd
        } else {
            let mut cmd = Command::new(program);
            cmd.args(args);
            cmd
        }
    }

    /// Roda um comando com stdout/stderr em pipes, repassando cada
    /// linha de saída ao `progress` (com o percentual extraído, quando
    /// houver) e devolvendo o stderr no erro — sem esconder nada.
    async fn run_streaming(
        &self,
        mut cmd: Command,
        progress: ProgressCb<'_>,
    ) -> Result<(), String> {
        use tokio::process::ChildStdout;
        use tokio::process::ChildStderr;

        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("falha ao iniciar o comando: {e}"))?;

        let stdout: ChildStdout = child.stdout.take().ok_or("sem stdout do comando")?;
        let stderr: ChildStderr = child.stderr.take().ok_or("sem stderr do comando")?;

        // O stderr é lido numa tarefa separada para não travar o pipe
        // enquanto o stdout é consumido linha a linha.
        let stderr_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut text = String::new();
            let mut line = String::new();
            loop {
                match reader.read_line(&mut line).await {
                    Ok(0) => break,
                    Ok(_) => {
                        text.push_str(&line);
                        line.clear();
                    }
                    Err(_) => break,
                }
            }
            text
        });

        let mut last_percent = 0u32;
        let mut lines = BufReader::new(stdout).lines();
        loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    if let Some(pct) = parse_percent(&line) {
                        last_percent = pct;
                    }
                    let msg: String = line.chars().take(200).collect();
                    progress(&msg, last_percent);
                }
                Ok(None) => break,
                Err(e) => return Err(format!("falha ao ler a saída do comando: {e}")),
            }
        }

        let status = child
            .wait()
            .await
            .map_err(|e| format!("falha ao aguardar o comando: {e}"))?;
        let stderr_text = stderr_task.await.unwrap_or_default();

        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "comando falhou ({}): {}",
                status,
                tail_text(&stderr_text, 2000)
            ))
        }
    }

    /// Roda um comando curto e devolve o stdout (ou o stderr no erro).
    async fn run_capture(&self, cmd: &mut Command) -> Result<String, String> {
        let output = cmd
            .output()
            .await
            .map_err(|e| format!("falha ao executar o comando: {e}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(format!(
                "comando falhou ({}): {}",
                output.status,
                tail_text(&String::from_utf8_lossy(&output.stderr), 2000)
            ))
        }
    }
}

#[async_trait]
impl Backend for PacmanBackend {
    async fn search_official(&self, terms: &[String]) -> Result<Vec<Package>, String> {
        let mut cmd = self.make_command("pacman", &{
            let mut args = vec!["-Ss".to_string()];
            args.extend_from_slice(terms);
            args
        }, false);
        let out = self.run_capture(&mut cmd).await?;
        Ok(parse_pacman_ss(&out))
    }

    async fn official_updates(&self) -> Result<Vec<Update>, String> {
        // Sincroniza primeiro, senão o -Qu lista contra um banco velho.
        let mut sync = self.make_command("pacman", &["-Sy".to_string()], true);
        self.run_capture(&mut sync).await?;
        let mut cmd = self.make_command("pacman", &["-Qu".to_string()], false);
        let out = self.run_capture(&mut cmd).await?;
        Ok(parse_pacman_qu(&out))
    }

    async fn foreign_packages(&self) -> Result<Vec<(String, String)>, String> {
        let mut cmd = self.make_command("pacman", &["-Qm".to_string()], false);
        let out = self.run_capture(&mut cmd).await?;
        Ok(parse_pacman_qm(&out))
    }

    fn is_installed(&self, name: &str) -> bool {
        std::process::Command::new("pacman")
            .args(["-Q", name])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    async fn run_job(
        &self,
        command: &JobCommand,
        progress: ProgressCb<'_>,
    ) -> Result<(), String> {
        match command {
            JobCommand::InstallOfficial { name } => {
                let cmd = self.make_command(
                    "pacman",
                    &[
                        "-S".to_string(),
                        "--noconfirm".to_string(),
                        "--needed".to_string(),
                        name.clone(),
                    ],
                    true,
                );
                self.run_streaming(cmd, progress).await
            }
            JobCommand::InstallAur { name } => {
                let cmd = self.make_command(
                    "paru",
                    &[
                        "-S".to_string(),
                        "--noconfirm".to_string(),
                        "--needed".to_string(),
                        "--skipreview".to_string(),
                        name.clone(),
                    ],
                    false,
                );
                self.run_streaming(cmd, progress).await
            }
            JobCommand::Remove { name } => {
                let cmd = self.make_command(
                    "pacman",
                    &["-R".to_string(), "--noconfirm".to_string(), name.clone()],
                    true,
                );
                self.run_streaming(cmd, progress).await
            }
            JobCommand::UpdateAll { aur } => {
                progress("Atualizando os repositórios oficiais…", 0);
                let cmd = self.make_command(
                    "pacman",
                    &["-Syu".to_string(), "--noconfirm".to_string()],
                    true,
                );
                self.run_streaming(cmd, progress).await?;
                if *aur {
                    progress("Atualizando os pacotes do AUR…", 0);
                    let cmd = self.make_command(
                        "paru",
                        &[
                            "-Sua".to_string(),
                            "--noconfirm".to_string(),
                            "--skipreview".to_string(),
                        ],
                        false,
                    );
                    self.run_streaming(cmd, progress).await?;
                }
                Ok(())
            }
        }
    }
}

/// Verdadeiro se `installed` for mais velho que `candidate`
/// segundo o `vercmp` do pacman.
pub async fn vercmp_is_older(installed: &str, candidate: &str) -> Result<bool, String> {
    let output = Command::new("vercmp")
        .args([installed, candidate])
        .output()
        .await
        .map_err(|e| format!("falha ao executar vercmp: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "vercmp falhou: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    match parse_vercmp(&String::from_utf8_lossy(&output.stdout)) {
        Some(Ordering::Less) => Ok(true),
        Some(_) => Ok(false),
        None => Err("vercmp devolveu saída inesperada".to_string()),
    }
}

/// Extrai o percentual de uma linha de saída do pacman/paru, ex.:
/// `"  (12/300)  45% ..."` -> `Some(45)`. Devolve o ÚLTIMO `%` da
/// linha. Sem `%` com dígitos antes, devolve `None`.
pub fn parse_percent(line: &str) -> Option<u32> {
    let idx = line.rfind('%')?;
    let bytes = line.as_bytes();
    let mut start = idx;
    while start > 0 && bytes[start - 1].is_ascii_digit() {
        start -= 1;
    }
    if start == idx {
        return None;
    }
    line[start..idx].parse().ok()
}

/// Parser puro da saída do `pacman -Ss`:
///
/// ```text
/// extra/firefox 130.0-1 [installed]
///     Standalone web browser from mozilla.org
/// core/linux 6.10.0-1
///     The Linux kernel
/// ```
pub fn parse_pacman_ss(output: &str) -> Vec<Package> {
    let mut packages = Vec::new();
    let mut lines = output.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with(char::is_whitespace) || !line.contains('/') {
            continue;
        }
        let (repo, rest) = match line.split_once('/') {
            Some((r, rest)) => (r.trim(), rest),
            None => continue,
        };
        let mut parts = rest.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let Some(version) = parts.next() else { continue };
        let installed = parts.any(|p| p.starts_with("[installed"));
        // A descrição é a próxima linha, indentada.
        let mut description = String::new();
        if let Some(next) = lines.peek() {
            if next.starts_with(char::is_whitespace) {
                description = next.trim().to_string();
                lines.next();
            }
        }
        packages.push(Package {
            name: name.to_string(),
            version: version.to_string(),
            description,
            repository: repo.to_string(),
            installed,
        });
    }
    packages
}

/// Parser puro da saída do `pacman -Qu`:
///
/// ```text
/// firefox 130.0-1 -> 131.0-1
/// linux 6.10.0-1 -> 6.10.1-1
/// ```
pub fn parse_pacman_qu(output: &str) -> Vec<Update> {
    let mut updates = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() == 4 && parts[2] == "->" {
            updates.push(Update {
                name: parts[0].to_string(),
                old_version: parts[1].to_string(),
                new_version: parts[3].to_string(),
                // O -Qu não informa o repositório (limitação da Alpha 1).
                repository: String::new(),
            });
        }
    }
    updates
}

/// Parser puro da saída do `pacman -Qm`:
///
/// ```text
/// paru 2.0.0-1
/// visual-studio-code-bin 1.90.0-1
/// ```
pub fn parse_pacman_qm(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(name), Some(version)) => {
                    Some((name.to_string(), version.to_string()))
                }
                _ => None,
            }
        })
        .collect()
}

/// Parser puro da saída do `vercmp`: "-1", "0" ou "1".
pub fn parse_vercmp(output: &str) -> Option<Ordering> {
    match output.trim() {
        "-1" => Some(Ordering::Less),
        "0" => Some(Ordering::Equal),
        "1" => Some(Ordering::Greater),
        _ => None,
    }
}

/// Verdadeiro se `program` existir no PATH e for executável.
fn find_in_path(program: &str) -> bool {
    let Ok(path) = std::env::var("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let candidate = dir.join(program);
        candidate.is_file() && is_executable(&candidate)
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Últimas linhas de um texto (para caber o stderr na mensagem de erro).
fn tail_text(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let tail: String = trimmed.chars().rev().take(max_chars).collect();
    tail.chars().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SS: &str = "extra/firefox 130.0-1 [installed]\n    Standalone web browser from mozilla.org\ncore/linux 6.10.0-1\n    The Linux kernel and modules\nmultilib/lib32-mesa 24.1.0-1\n    An open-source implementation of the OpenGL specification\n";

    #[test]
    fn parse_ss_basico() {
        let pkgs = parse_pacman_ss(SAMPLE_SS);
        assert_eq!(pkgs.len(), 3);
        assert_eq!(pkgs[0].name, "firefox");
        assert_eq!(pkgs[0].version, "130.0-1");
        assert_eq!(pkgs[0].repository, "extra");
        assert!(pkgs[0].installed);
        assert_eq!(pkgs[0].description, "Standalone web browser from mozilla.org");
        assert_eq!(pkgs[1].name, "linux");
        assert_eq!(pkgs[1].repository, "core");
        assert!(!pkgs[1].installed);
        assert_eq!(pkgs[2].name, "lib32-mesa");
        assert_eq!(pkgs[2].repository, "multilib");
    }

    #[test]
    fn parse_ss_vazio() {
        assert!(parse_pacman_ss("").is_empty());
        assert!(parse_pacman_ss("nada por aqui\n").is_empty());
    }

    #[test]
    fn parse_qu_basico() {
        let out = "firefox 130.0-1 -> 131.0-1\nlinux 6.10.0-1 -> 6.10.1-1\n";
        let updates = parse_pacman_qu(out);
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0].name, "firefox");
        assert_eq!(updates[0].old_version, "130.0-1");
        assert_eq!(updates[0].new_version, "131.0-1");
        assert!(parse_pacman_qu("").is_empty());
    }

    #[test]
    fn parse_qm_basico() {
        let out = "paru 2.0.0-1\nvisual-studio-code-bin 1.90.0-1\n";
        let pkgs = parse_pacman_qm(out);
        assert_eq!(
            pkgs,
            vec![
                ("paru".to_string(), "2.0.0-1".to_string()),
                ("visual-studio-code-bin".to_string(), "1.90.0-1".to_string()),
            ]
        );
    }

    #[test]
    fn parse_percent_varios() {
        assert_eq!(parse_percent("  (12/300)  45% ..."), Some(45));
        assert_eq!(parse_percent("100%"), Some(100));
        assert_eq!(parse_percent(":: Processando alterações..."), None);
        assert_eq!(parse_percent("%"), None);
        assert_eq!(parse_percent("sem percentual aqui"), None);
        assert_eq!(parse_percent("[####------]   7%"), Some(7));
    }

    #[test]
    fn parse_vercmp_varios() {
        assert_eq!(parse_vercmp("-1\n"), Some(Ordering::Less));
        assert_eq!(parse_vercmp("0"), Some(Ordering::Equal));
        assert_eq!(parse_vercmp("1\n"), Some(Ordering::Greater));
        assert_eq!(parse_vercmp("banana"), None);
    }
}
