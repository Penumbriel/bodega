# Bodega

Loja de apps para Arch Linux. Rápida, leve e bonita.

A vendinha de bairro do sistema: repositórios oficiais, AUR e
Flatpak (opcional) no mesmo balcão.

- **AUR desligado por padrão.** Liga com 1 clique na loja ou no
  quick settings do iNiR. Desligar não apaga o que já foi instalado,
  só corta a fonte de atualização.
- **Backend em Rust:** daemon `bodegad` falando com libalpm,
  API RPC do AUR e `paru` para compilar, sempre mostrando o PKGBUILD.
- **Frontend QML / Quickshell:** mesma cara do Umbriel + iNiR.
  A loja é um módulo do shell, não um app solto.
- **Integração com iNiR:** busca no launcher, tile do AUR nos
  ajustes rápidos, notificações e badge de atualizações na barra.
  Tudo via um daemon só, por D-Bus.

## Estrutura

```
bodega/
  Cargo.toml                 # workspace Rust
  crates/bodegad/            # daemon (libalpm + AUR + D-Bus)
  ui/qml/Main.qml            # janela principal da loja
  inir/bodega-tile.qml       # tile do AUR + atalho da loja no iNiR
  bodegad.service            # systemd --user
  PKGBUILD                   # pacote Arch (pacote: bodega)
  docs/PLAN.md               # MVP e decisões
```

## MVP

1. Buscar, instalar, remover e atualizar dos repositórios oficiais
2. AUR básico: ligar/desligar com 1 clique, buscar, instalar
   com revisão do PKGBUILD
3. Fila de instalação, progresso e notificações via iNiR

Fora do MVP (depois): Flatpak, vitrine/coleções, rollback
com btrfs/snapper, atualização do sistema sem terminal.

## Pacote e releases

A cada commit na `main`, o GitHub Actions compila o pacote Arch e
cria uma release com o `.pkg.tar.zst` anexado
(`.github/workflows/build-release.yml`).

Para instalar a última build:

```sh
sudo pacman -U bodega-0.1.0-*.pkg.tar.zst
```

## Build (rascunho)

```sh
cargo build --release
makepkg -si   # a partir do PKGBUILD
systemctl --user enable --now bodegad
```

## Nome

Bodega, ideia do Dudu em 2026-12-09. A mercearia de bairro
do Nordeste, onde tem de tudo, e a lojinha da esquina em
espanhol/inglês. Pacote e binário: `bodega`.
