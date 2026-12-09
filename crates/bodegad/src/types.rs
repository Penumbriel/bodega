//! Tipos partilhados entre backend, cliente AUR, fila de jobs e D-Bus.
//!
//! `Package` e `Update` são os tipos que viajam no D-Bus (por isso
//! derivam `zvariant::Type`); `JobCommand` é o que a fila executa.

use serde::{Deserialize, Serialize};
use zbus::zvariant::Type;

/// Pacote encontrado numa busca (repositório oficial ou AUR).
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub description: String,
    /// "core" | "extra" | "multilib" | ... | "aur"
    pub repository: String,
    pub installed: bool,
}

/// Atualização disponível para um pacote instalado.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct Update {
    pub name: String,
    pub old_version: String,
    pub new_version: String,
    /// Repositório de origem. Para atualizações oficiais fica vazio:
    /// o `pacman -Qu` não informa o repositório (limitação da Alpha 1).
    pub repository: String,
}

/// Comando que a fila de jobs executa, um por vez, em FIFO.
#[derive(Clone, Debug)]
pub enum JobCommand {
    InstallOfficial { name: String },
    InstallAur { name: String },
    Remove { name: String },
    /// Atualiza os oficiais (`pacman -Syu`) e, se `aur` for true,
    /// os pacotes do AUR (`paru -Sua`).
    UpdateAll { aur: bool },
}

impl JobCommand {
    /// Verdadeiro para os comandos que dependem do AUR estar ligado.
    /// Um job desses enfileirado é cancelado se o AUR for desligado
    /// antes de ele começar (ver `jobs::run_one`).
    pub fn is_aur(&self) -> bool {
        matches!(self, JobCommand::InstallAur { .. })
    }

    /// Descrição curta, usada nas mensagens de progresso.
    pub fn describe(&self) -> String {
        match self {
            JobCommand::InstallOfficial { name } => format!("Instalando {name}"),
            JobCommand::InstallAur { name } => format!("Instalando {name} (AUR)"),
            JobCommand::Remove { name } => format!("Removendo {name}"),
            JobCommand::UpdateAll { aur } => {
                if *aur {
                    "Atualizando o sistema e os pacotes do AUR".to_string()
                } else {
                    "Atualizando o sistema".to_string()
                }
            }
        }
    }
}
