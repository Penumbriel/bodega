//! Cliente da API RPC do AUR (`https://aur.archlinux.org/rpc/?v=5`).
//!
//! Tudo aqui é HTTP via `curl` em subprocesso. A primeira versão usava
//! `ureq` (rustls/`ring`), mas o CI quebrou na ligação do `ring`
//! (`ld.lld: error: undefined symbol: ring_core_0_17_14_...` — o
//! `ring` não linka no container Arch). O `curl` existe em qualquer
//! Arch (o `pacman` depende da libcurl e o binário vem no sistema da
//! Penumbriel); sem ele, o erro é claro em vez de silencioso. Sem
//! TLS em Rust no binário, o build do CI fica menor e mais rápido.
//!
//! As chamadas de rede são bloqueantes e rodam em `spawn_blocking` —
//! o D-Bus nunca fica esperando rede na task principal.

use serde::Deserialize;

use crate::types::Package;

/// Resposta genérica da RPC do AUR (v5).
#[derive(Debug, Deserialize)]
struct AurResponse {
    #[serde(default)]
    results: Vec<AurPackage>,
}

/// Um pacote do AUR, como a RPC devolve. Só os campos que usamos.
// `out_of_date`, `maintainer`, `num_votes` e `popularity` ainda não
// são lidos na Alpha 1 — ficam parseados para a Beta (ex.: o filtro
// "só AUR popular/mantido" das Configurações).
#[allow(dead_code)]
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AurPackage {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub out_of_date: Option<i64>,
    #[serde(default)]
    pub maintainer: Option<String>,
    #[serde(default)]
    pub num_votes: u32,
    #[serde(default)]
    pub popularity: f64,
}

impl AurPackage {
    fn to_package(&self) -> Package {
        Package {
            name: self.name.clone(),
            version: self.version.clone(),
            description: self.description.clone(),
            repository: "aur".to_string(),
            // A origem real é conferida por quem chama, via Backend.
            installed: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AurClient;

impl AurClient {
    pub fn new() -> Self {
        Self
    }

    /// Busca pacotes no AUR (`type=search`).
    pub async fn search(&self, query: &str) -> Result<Vec<Package>, String> {
        let url = rpc_search_url(query);
        let text = get_text(&url).await?;
        parse_aur_search_json(&text)
    }

    /// Informações de vários pacotes de uma vez (`type=info`).
    pub async fn info(&self, names: &[String]) -> Result<Vec<AurPackage>, String> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let url = rpc_info_url(names);
        let text = get_text(&url).await?;
        parse_aur_info_json(&text)
    }

    /// O PKGBUILD cru de um pacote do AUR.
    pub async fn pkgbuild(&self, name: &str) -> Result<String, String> {
        let url = pkgbuild_url(name);
        let text = get_text(&url).await?;
        if text.trim().is_empty() {
            return Err(format!("PKGBUILD vazio para o pacote '{name}'"));
        }
        Ok(text)
    }
}

/// GET bloqueante (`curl -sS`, com o código HTTP no fim da saída)
/// dentro de `spawn_blocking`.
async fn get_text(url: &str) -> Result<String, String> {
    let url = url.to_string();
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("curl")
            .args(["-sS", "-w", "\n%{http_code}", "--max-time", "30", &url])
            .output()
            .map_err(|e| {
                format!("não consegui rodar o curl ({e}); o AUR precisa dele")
            })?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "falha de rede ao falar com o AUR (curl exit {}): {}",
                output.status.code().unwrap_or(-1),
                detail.trim()
            ));
        }
        let body = String::from_utf8(output.stdout)
            .map_err(|e| format!("resposta do AUR não é UTF-8 válido: {e}"))?;
        // Última linha é o `%{http_code}`; o resto é o corpo.
        let (body, code) = match body.rsplit_once('\n') {
            Some((body, code)) => (body.to_string(), code.trim().to_string()),
            None => (body, String::new()),
        };
        match code.as_str() {
            "200" => Ok(body),
            "404" => Err(format!("não encontrado no AUR ({url})")),
            "" => Err(format!("o AUR devolveu resposta sem código HTTP ({url})")),
            other => Err(format!("o AUR devolveu HTTP {other} ({url})")),
        }
    })
    .await
    .map_err(|e| format!("tarefa de rede interrompida: {e}"))?
}

/// Codificação percentual mínima para parâmetros de query
/// (RFC 3986: deixa passar só o que é seguro sem codificar).
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

const RPC_BASE: &str = "https://aur.archlinux.org/rpc/?v=5";

/// `https://aur.archlinux.org/rpc/?v=5&type=search&arg=<query>`
pub fn rpc_search_url(query: &str) -> String {
    format!("{RPC_BASE}&type=search&arg={}", percent_encode(query))
}

/// `https://aur.archlinux.org/rpc/?v=5&type=info&arg[]=a&arg[]=b`
pub fn rpc_info_url(names: &[String]) -> String {
    let mut url = format!("{RPC_BASE}&type=info");
    for name in names {
        url.push_str(&format!("&arg[]={}", percent_encode(name)));
    }
    url
}

/// `https://aur.archlinux.org/cgit/aur.git/plain/PKGBUILD?h=<pkg>`
pub fn pkgbuild_url(name: &str) -> String {
    format!(
        "https://aur.archlinux.org/cgit/aur.git/plain/PKGBUILD?h={}",
        percent_encode(name)
    )
}

/// Parser puro do JSON de `type=search` da RPC do AUR.
pub fn parse_aur_search_json(text: &str) -> Result<Vec<Package>, String> {
    let resp: AurResponse =
        serde_json::from_str(text).map_err(|e| format!("JSON inválido do AUR: {e}"))?;
    Ok(resp.results.iter().map(AurPackage::to_package).collect())
}

/// Parser puro do JSON de `type=info` da RPC do AUR.
pub fn parse_aur_info_json(text: &str) -> Result<Vec<AurPackage>, String> {
    let resp: AurResponse =
        serde_json::from_str(text).map_err(|e| format!("JSON inválido do AUR: {e}"))?;
    Ok(resp.results)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH_JSON: &str = r#"{
        "version": 5,
        "type": "search",
        "resultcount": 2,
        "results": [
            {
                "ID": 123,
                "Name": "paru",
                "PackageBaseID": 100,
                "PackageBase": "paru",
                "Version": "2.0.0-1",
                "Description": "Feature packed AUR helper",
                "URL": "https://github.com/Morganamilo/paru",
                "NumVotes": 900,
                "Popularity": 9.5,
                "OutOfDate": null,
                "Maintainer": "Morganamilo",
                "FirstSubmitted": 1600000000,
                "LastModified": 1700000000,
                "URLPath": "/packages/paru"
            },
            {
                "ID": 124,
                "Name": "paru-bin",
                "PackageBaseID": 101,
                "PackageBase": "paru-bin",
                "Version": "2.0.0-1",
                "Description": "Feature packed AUR helper - binary",
                "URL": "https://github.com/Morganamilo/paru",
                "NumVotes": 100,
                "Popularity": 1.2,
                "OutOfDate": null,
                "Maintainer": null,
                "FirstSubmitted": 1600000000,
                "LastModified": 1700000000,
                "URLPath": "/packages/paru-bin"
            }
        ]
    }"#;

    #[test]
    fn parse_search_json() {
        let pkgs = parse_aur_search_json(SEARCH_JSON).expect("parse do JSON de busca");
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].name, "paru");
        assert_eq!(pkgs[0].version, "2.0.0-1");
        assert_eq!(pkgs[0].description, "Feature packed AUR helper");
        assert_eq!(pkgs[0].repository, "aur");
        assert!(!pkgs[0].installed);
        assert_eq!(pkgs[1].name, "paru-bin");
    }

    #[test]
    fn parse_info_json() {
        let infos = parse_aur_info_json(SEARCH_JSON).expect("parse do JSON de info");
        assert_eq!(infos.len(), 2);
        assert_eq!(infos[0].maintainer.as_deref(), Some("Morganamilo"));
        assert_eq!(infos[1].maintainer, None);
        assert_eq!(infos[0].num_votes, 900);
    }

    #[test]
    fn parse_json_invalido() {
        assert!(parse_aur_search_json("não é json").is_err());
        assert!(parse_aur_search_json("{}").is_ok());
        assert_eq!(parse_aur_search_json("{}").unwrap().len(), 0);
    }

    #[test]
    fn montagem_das_urls() {
        assert_eq!(
            rpc_search_url("visual studio code"),
            "https://aur.archlinux.org/rpc/?v=5&type=search&arg=visual%20studio%20code"
        );
        assert_eq!(
            rpc_info_url(&["paru".to_string(), "yay".to_string()]),
            "https://aur.archlinux.org/rpc/?v=5&type=info&arg[]=paru&arg[]=yay"
        );
        assert_eq!(
            pkgbuild_url("visual-studio-code-bin"),
            "https://aur.archlinux.org/cgit/aur.git/plain/PKGBUILD?h=visual-studio-code-bin"
        );
    }

    #[test]
    fn percent_encode_basico() {
        assert_eq!(percent_encode("abc-._~123"), "abc-._~123");
        assert_eq!(percent_encode("a b+c"), "a%20b%2Bc");
        assert_eq!(percent_encode("ção"), "%C3%A7%C3%A3o");
    }
}
