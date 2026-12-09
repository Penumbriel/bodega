# Bodega — plano

Nome: **Bodega**, escolhido pelo Dudu em 2026-12-09.
Pacote/binário/daemon: `bodega` / `bodegad`.
Repo: separado, só da loja. A ISO puxa o pacote desse repo
via repositório binário (CI compila -> repo.db -> archiso
aponta o Server no pacman.conf do perfil e lista `bodega`
em packages.x86_64).

## Decisões trancadas

- AUR desligado por padrão, `aur_enabled=false` no config.
  Ligar com 1 clique, com aviso de riscos. Desligar não
  desinstala: pacotes do AUR ficam "sem atualização".
- `paru` + `base-devel` + `git` pré-instalados mas dormentes,
  para o ligar ser instantâneo, sem baixar nada nem pedir senha.
- Um daemon só (`bodegad`, Rust, D-Bus `org.bodega.Store`):
  loja, launcher do iNiR, quick settings, barra e notificações
  consomem o mesmo daemon. Sem duplicar lógica.
- iNiR não precisa ser recriado. Ele só precisa ter (ou ganhar
  uma vez) pontos de extensão: pasta de módulos, registro de
  tile, provedor de busca, notificações com progresso.
- Amigo com Arch + iNiR já instalado: só `pacman -S bodega`,
  o hook pós-instalação habilita o serviço e recarrega o iNiR.
  Se o iNiR for velho, a loja funciona solta, sem integração.

## MVP

1. Buscar/instalar/remover/atualizar dos oficiais (libalpm)
2. AUR: EnableAUR/DisableAUR, busca via RPC, instalar com
   revisão do PKGBUILD via paru
3. Fila, progresso, notificações via iNiR

## Depois do MVP

Flatpak opcional, vitrine/coleções, rollback btrfs/snapper,
atualização do sistema sem terminal.

## Decisões das conversas de 2026-12-09 (depois do esqueleto)

- **Progresso:** atualização do sistema e dos apps aparecem
  juntas na aba Atualizações (sistema em cima, apps embaixo,
  com versão antiga/nova e tamanho; kernel marca "vai pedir
  reinício"). "Atualizar tudo" baixa tudo e depois instala,
  mostrando % geral, pacote atual, quantos faltam e velocidade.
  Instalação de app mostra % de verdade no download e na
  instalação (libalpm avisa arquivo por arquivo). AUR não tem
  % exata na compilação: mostra fase ("Baixando PKGBUILD",
  "Compilando… 1m 12s", "Instalando pacote") e log ao lado.
  O mesmo progresso aparece na notificação do iNiR (com
  cancelar) e no ícone da barra; fechar a loja não para o
  daemon, que avisa quando termina.
- **Configurações:** engrenagem no topo da loja ou `Super + ,`;
  segurar o tile do AUR no quick settings do iNiR abre direto
  em Fontes; na unha, `~/.config/bodega/config.toml`, lido
  pelo daemon na hora.
- **Fontes (Configurações > Fontes):** oficiais sempre ligados
  e travados. AUR é o mesmo interruptor do topo da loja e do
  quick settings (não três configs); ligado, mostra opções
  extras (mostrar PKGBUILD sempre, só AUR popular/mantido).
  Flatpak é outro interruptor de 1 clique: ligar instala o
  `flatpak` e adiciona o Flathub; apps ganham a etiqueta
  FLATPAK. Atualizações: verificação automática, baixar só
  no Wi-Fi, avisar quando houver coisa nova (sistema junto).
  Aparência: seguir tema/cor do iNiR; mostrar status do
  `bodegad` e versão.

## Próximos passos

1. Criar repo no GitHub (Dudu cria pelo site — API dá 403 —
   e convida marcos-magnus como colaborador; commits sempre
   como marcos-magnus, regra permanente)
2. Subir este esqueleto, ligar o CI para compilar o pacote
   — feito em 2026-12-09: `.github/workflows/build-release.yml`
   compila o pacote a cada push na main e cria uma release
   `v0.1.0-r<N>` com o `.pkg.tar.zst` anexado. O pkgrel vira o
   número do run; o Cargo.lock é gerado durante o build, porque
   o PKGBUILD usa `cargo build --release --locked` e o lockfile
   ainda não está commitado.
3. Implementar o bodegad de verdade: libalpm, RPC do AUR,
   D-Bus, fila de instalação
4. Ligar o QML ao D-Bus e testar o toggle do AUR ao vivo
