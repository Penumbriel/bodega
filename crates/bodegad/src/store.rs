//! Interface D-Bus `org.bodega.Store` em `/org/bodega/Store`.
//!
//! É a única superfície que a loja (QML) e o iNiR enxergam. Métodos
//! de consulta respondem na hora; `install` / `remove` / `update_all`
//! só enfileiram e devolvem o `job_id` — o trabalho acontece na fila
//! (`jobs`) e o progresso chega pelos sinais.

use std::sync::Arc;

use zbus::fdo;
use zbus::interface;
use zbus::object_server::SignalContext;

use crate::backend::vercmp_is_older;
use crate::state::Shared;
use crate::types::{JobCommand, Package, Update};

fn failed(message: impl Into<String>) -> fdo::Error {
    fdo::Error::Failed(message.into())
}

pub struct Store {
    shared: Arc<Shared>,
}

impl Store {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

#[interface(name = "org.bodega.Store")]
impl Store {
    /// Busca pacotes. Com `include_aur=true`, inclui o AUR — e exige
    /// o AUR ligado, senão devolve erro claro em vez de silenciar.
    /// Pacotes que existem nos dois lados aparecem uma vez só, como
    /// oficiais.
    async fn search(
        &self,
        query: String,
        include_aur: bool,
    ) -> fdo::Result<Vec<Package>> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|t| t.to_string())
            .collect();
        if terms.is_empty() {
            return Err(fdo::Error::InvalidArgs("busca vazia".into()));
        }
        let mut results = self
            .shared
            .backend
            .search_official(&terms)
            .await
            .map_err(failed)?;
        if include_aur {
            if !self.shared.aur_enabled() {
                return Err(failed(
                    "AUR desativado: ligue o AUR para incluir resultados do AUR.",
                ));
            }
            let mut aur = self.shared.aur.search(&query).await.map_err(failed)?;
            for pkg in aur.iter_mut() {
                pkg.installed = self.shared.backend.is_installed(&pkg.name);
            }
            for pkg in aur {
                if !results.iter().any(|r| r.name == pkg.name) {
                    results.push(pkg);
                }
            }
        }
        Ok(results)
    }

    /// Enfileira a instalação e devolve o `job_id` na hora.
    ///
    /// AUR: exige o AUR ligado, `confirm=true` E o PKGBUILD já
    /// revisado via `get_pkgbuild` nesta execução do daemon. Sem
    /// isso, o job nem entra na fila.
    #[zbus(name = "Install")]
    async fn install(
        &self,
        name: String,
        from_aur: bool,
        confirm: bool,
    ) -> fdo::Result<u64> {
        if from_aur {
            if !self.shared.aur_enabled() {
                return Err(failed("AUR desativado: ligue o AUR para instalar dele."));
            }
            if !confirm || !self.shared.is_reviewed(&name) {
                return Err(failed(
                    "Antes de instalar do AUR, chame GetPkgbuild para revisar \
                     o PKGBUILD e passe confirm=true.",
                ));
            }
            self.shared
                .enqueue(JobCommand::InstallAur { name })
                .map_err(failed)
        } else {
            self.shared
                .enqueue(JobCommand::InstallOfficial { name })
                .map_err(failed)
        }
    }

    /// Enfileira a remoção e devolve o `job_id` na hora.
    #[zbus(name = "Remove")]
    async fn remove(&self, name: String) -> fdo::Result<u64> {
        if !self.shared.backend.is_installed(&name) {
            return Err(failed(format!("o pacote '{name}' não está instalado.")));
        }
        self.shared
            .enqueue(JobCommand::Remove { name })
            .map_err(failed)
    }

    /// Atualizações disponíveis: oficiais (`pacman -Qu`, com `-Sy`
    /// antes) e, com o AUR ligado, dos pacotes estrangeiros instalados
    /// cuja versão no AUR for mais nova (comparada com `vercmp`).
    #[zbus(name = "CheckUpdates")]
    async fn check_updates(&self) -> fdo::Result<Vec<Update>> {
        let mut updates = self
            .shared
            .backend
            .official_updates()
            .await
            .map_err(failed)?;
        if self.shared.aur_enabled() {
            let foreign = self
                .shared
                .backend
                .foreign_packages()
                .await
                .unwrap_or_default();
            if !foreign.is_empty() {
                let names: Vec<String> =
                    foreign.iter().map(|(name, _)| name.clone()).collect();
                if let Ok(infos) = self.shared.aur.info(&names).await {
                    for info in infos {
                        if let Some((_, installed)) =
                            foreign.iter().find(|(n, _)| n == &info.name)
                        {
                            if vercmp_is_older(installed, &info.version)
                                .await
                                .unwrap_or(false)
                            {
                                updates.push(Update {
                                    name: info.name.clone(),
                                    old_version: installed.clone(),
                                    new_version: info.version.clone(),
                                    repository: "aur".to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }
        Ok(updates)
    }

    /// Enfileira a atualização de tudo e devolve o `job_id` na hora.
    /// Com o AUR ligado, inclui os pacotes do AUR (`paru -Sua`).
    #[zbus(name = "UpdateAll")]
    async fn update_all(&self) -> fdo::Result<u64> {
        let aur = self.shared.aur_enabled();
        self.shared
            .enqueue(JobCommand::UpdateAll { aur })
            .map_err(failed)
    }

    /// Liga o AUR, persiste no config e avisa os ouvintes.
    #[zbus(name = "EnableAUR")]
    async fn enable_aur(
        &self,
        #[zbus(signal_context)] ctxt: SignalContext<'_>,
    ) -> fdo::Result<()> {
        self.shared.set_aur_enabled(true).map_err(failed)?;
        Self::aur_enabled_changed(&ctxt, true)
            .await
            .map_err(|e| failed(e.to_string()))?;
        Ok(())
    }

    /// Desliga o AUR e persiste no config. Não desinstala nada;
    /// jobs do AUR ainda na fila são cancelados (ver `jobs`).
    #[zbus(name = "DisableAUR")]
    async fn disable_aur(
        &self,
        #[zbus(signal_context)] ctxt: SignalContext<'_>,
    ) -> fdo::Result<()> {
        self.shared.set_aur_enabled(false).map_err(failed)?;
        Self::aur_enabled_changed(&ctxt, false)
            .await
            .map_err(|e| failed(e.to_string()))?;
        Ok(())
    }

    /// Estado atual do interruptor do AUR.
    #[zbus(name = "AurEnabled")]
    fn aur_enabled(&self) -> bool {
        self.shared.aur_enabled()
    }

    /// Devolve o PKGBUILD cru de um pacote do AUR e marca o pacote
    /// como revisado nesta execução do daemon (pré-requisito do
    /// `install` com `confirm=true`). Exige o AUR ligado.
    #[zbus(name = "GetPkgbuild")]
    async fn get_pkgbuild(&self, name: String) -> fdo::Result<String> {
        if !self.shared.aur_enabled() {
            return Err(failed("AUR desativado: ligue o AUR para ver PKGBUILDs."));
        }
        let text = self.shared.aur.pkgbuild(&name).await.map_err(failed)?;
        self.shared.mark_reviewed(&name);
        Ok(text)
    }

    /// Progresso de um job: `(job_id, mensagem, percentual)`.
    #[zbus(signal)]
    pub async fn job_progress(
        signal_ctxt: &SignalContext<'_>,
        job_id: u64,
        message: String,
        percent: u32,
    ) -> zbus::Result<()>;

    /// Fim de um job: `(job_id, sucesso, mensagem)`. Na falha, a
    /// mensagem traz o stderr do comando — sem esconder erro.
    #[zbus(signal)]
    pub async fn job_finished(
        signal_ctxt: &SignalContext<'_>,
        job_id: u64,
        success: bool,
        message: String,
    ) -> zbus::Result<()>;

    /// O interruptor do AUR mudou.
    #[zbus(signal)]
    pub async fn aur_enabled_changed(
        signal_ctxt: &SignalContext<'_>,
        enabled: bool,
    ) -> zbus::Result<()>;
}
