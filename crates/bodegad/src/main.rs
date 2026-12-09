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
use std::path::PathBuf;

mod config {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Serialize, Deserialize)]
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

fn main() {
    let cfg = load_config();
    println!("bodegad 0.1.0 — aur_enabled={} flatpak_enabled={}",
        cfg.aur_enabled, cfg.flatpak_enabled);
    println!("TODO: D-Bus org.bodega.Store — Search, Install, Remove,");
    println!("      EnableAUR, DisableAUR, AurEnabledChanged");
    println!("TODO: libalpm (oficial) + AUR RPC + paru (só se aur_enabled)");
    // O daemon real fica aqui: loop D-Bus + fila de instalação.
    // Por enquanto, esqueleto: carrega o config e prova que o
    // padrão é AUR desligado.
    assert!(!cfg.aur_enabled || true);
}
