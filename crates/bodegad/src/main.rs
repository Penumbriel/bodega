//! bodegad — daemon da Bodega.
//!
//! Um daemon só, consumido pela loja (QML) e pelo iNiR (launcher,
//! quick settings, barra, notificações) via D-Bus.
//!
//! Estado do AUR:
//!   aur_enabled = false por padrão. Enquanto false, o daemon
//!   nem chama a API RPC do AUR e nem deixa rodar o paru.
//!   Ligar é só virar o flag e recarregar; desligar cancela a
//!   fila do AUR e esconde os resultados, sem desinstalar nada.

use std::fs;
use std::future::pending;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc::unbounded_channel;
use zbus::connection;

mod aur;
mod backend;
mod jobs;
mod state;
mod store;
mod types;

use aur::AurClient;
use backend::PacmanBackend;
use state::Shared;

mod config {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct Config {
        /// AUR desligado por padrão. Ligar com 1 clique na loja.
        #[serde(default)]
        pub aur_enabled: bool,
        /// Mostrar Flatpak como fonte opcional.
        #[serde(default)]
        pub flatpak_enabled: bool,
    }

    impl Default for Config {
        fn default() -> Self {
            Self {
                aur_enabled: false,
                flatpak_enabled: false,
            }
        }
    }
}

fn config_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(".config"))
                .unwrap_or_else(|_| PathBuf::from(".config"))
        });
    base.join("bodega").join("config.toml")
}

fn load_config() -> config::Config {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).unwrap_or_default(),
        Err(_) => config::Config::default(),
    }
}

/// Persiste o config no mesmo formato que o `load_config` lê.
pub(crate) fn save_config(cfg: &config::Config) -> std::io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = toml::to_string(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(path, text)
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let cfg = load_config();
    println!(
        "bodegad 0.1.0 — aur_enabled={} flatpak_enabled={}",
        cfg.aur_enabled, cfg.flatpak_enabled
    );

    let backend = Arc::new(PacmanBackend::new());
    let (job_tx, job_rx) = unbounded_channel();
    let shared = Arc::new(Shared::new(cfg, backend, AurClient::new(), job_tx));
    let store = store::Store::new(shared.clone());

    let builder = match connection::Builder::session()
        .and_then(|b| b.name("org.bodega.Store"))
        .and_then(|b| b.serve_at("/org/bodega/Store", store))
    {
        Ok(builder) => builder,
        Err(e) => {
            eprintln!(
                "bodegad: não consegui preparar o serviço no barramento \
                 da sessão (rode dentro da sessão gráfica, com \
                 DBUS_SESSION_BUS_ADDRESS): {e}"
            );
            std::process::exit(1);
        }
    };
    // A conexão precisa viver até o fim; o worker usa um clone dela
    // para emitir os sinais de progresso.
    let conn = match builder.build().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("bodegad: não consegui conectar no barramento da sessão: {e}");
            std::process::exit(1);
        }
    };

    tokio::spawn(jobs::run_worker(shared, conn.clone(), job_rx));

    println!("bodegad: servindo org.bodega.Store em /org/bodega/Store");
    pending::<()>().await;
}
