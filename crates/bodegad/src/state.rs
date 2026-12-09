//! Estado partilhado entre a interface D-Bus e a fila de jobs.
//!
//! Tudo que os dois lados precisam ver vive aqui, atrás de um `Arc`:
//! o config (com o flag do AUR), o backend, o cliente AUR, o conjunto
//! de pacotes com PKGBUILD já revisado e o canal da fila.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use tokio::sync::mpsc::UnboundedSender;

use crate::aur::AurClient;
use crate::backend::Backend;
use crate::config::Config;
use crate::jobs::JobRequest;
use crate::save_config;
use crate::types::JobCommand;

pub struct Shared {
    pub config: Mutex<Config>,
    pub backend: Arc<dyn Backend>,
    pub aur: AurClient,
    /// Pacotes do AUR cujo PKGBUILD já foi devolvido por `get_pkgbuild`
    /// nesta execução do daemon. Só esses podem ser instalados com
    /// `confirm=true` — a revisão não sobrevive a reinícios.
    pub reviewed: Mutex<HashSet<String>>,
    pub job_tx: UnboundedSender<JobRequest>,
    pub next_job_id: AtomicU64,
}

impl Shared {
    pub fn new(
        config: Config,
        backend: Arc<dyn Backend>,
        aur: AurClient,
        job_tx: UnboundedSender<JobRequest>,
    ) -> Self {
        Self {
            config: Mutex::new(config),
            backend,
            aur,
            reviewed: Mutex::new(HashSet::new()),
            job_tx,
            next_job_id: AtomicU64::new(1),
        }
    }

    pub fn aur_enabled(&self) -> bool {
        self.config.lock().unwrap().aur_enabled
    }

    /// Liga/desliga o AUR e persiste no `~/.config/bodega/config.toml`.
    /// Quem chama emite o sinal `aur_enabled_changed` depois.
    pub fn set_aur_enabled(&self, enabled: bool) -> Result<(), String> {
        let mut cfg = self.config.lock().unwrap();
        cfg.aur_enabled = enabled;
        save_config(&cfg).map_err(|e| format!("falha ao salvar o config: {e}"))?;
        Ok(())
    }

    pub fn is_reviewed(&self, name: &str) -> bool {
        self.reviewed.lock().unwrap().contains(name)
    }

    pub fn mark_reviewed(&self, name: &str) {
        self.reviewed.lock().unwrap().insert(name.to_string());
    }

    /// Enfileira um job e devolve o `job_id` na hora. A execução é
    /// em FIFO, um job por vez, na task da fila (`jobs::run_worker`).
    pub fn enqueue(&self, command: JobCommand) -> Result<u64, String> {
        let id = self.next_job_id.fetch_add(1, Ordering::SeqCst);
        self.job_tx
            .send(JobRequest { id, command })
            .map_err(|_| "a fila de jobs não está mais rodando".to_string())?;
        Ok(id)
    }
}
