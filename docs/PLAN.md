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

## Alpha 1 — só o daemon (2026-12-09)

Escopo escolhido pelo Dudu: o `bodegad` de verdade, sem QML
(a QML fica para a Alpha 2). O que foi implementado:

- **D-Bus `org.bodega.Store`** em `/org/bodega/Store`, sessão do
  usuário (`crates/bodegad/src/store.rs`, zbus 4 + tokio):
  `Search`, `Install`, `Remove`, `CheckUpdates`, `UpdateAll`,
  `EnableAUR`, `DisableAUR`, `AurEnabled`, `GetPkgbuild`;
  sinais `JobProgress`, `JobFinished`, `AurEnabledChanged`.
- **Fila de jobs** (`jobs.rs`): FIFO, um por vez, em background.
  `Install`/`Remove`/`UpdateAll` devolvem o `job_id` na hora;
  o progresso (com `%` extraído da saída) e o fim chegam
  pelos sinais. Desligar o AUR cancela jobs do AUR enfileirados.
- **Busca oficial** via `pacman -Ss`; **updates** via `pacman -Sy`
  + `pacman -Qu`; **updates do AUR** comparando os estrangeiros
  (`pacman -Qm`) com a RPC, via `vercmp`.
- **AUR** (`aur.rs`, `curl` em subprocesso): busca e info na RPC v5,
  PKGBUILD cru via cgit. Instalar do AUR exige o AUR ligado,
  `GetPkgbuild` antes (marca o pacote como revisado em memória)
  e `confirm=true` no `Install`. Sem isso, o job nem entra na
  fila. A revisão não sobrevive a reinícios do daemon.
- **Config**: `aur_enabled` persiste em `~/.config/bodega/config.toml`
  ao ligar/desligar (mesmo formato de antes); `enable/disable`
  emitem `AurEnabledChanged`.

### Decisões

- **Backend: subprocessos, não libalpm.** A crate `alpm` foi
  avaliada e descartada para a Alpha 1: o `alpm-sys` gera bindings
  com `bindgen`, que exige `libclang` — dependência nova de build
  que o container do CI não tem garantida. As operações vão por
  `pacman`/`paru` atrás do trait `Backend` (`backend.rs`); a Beta
  troca pela libalpm implementando o mesmo trait, sem tocar na
  fila, no D-Bus ou na QML.
- **Privilégio via `pkexec` com fallback.** Comandos `pacman` que
  escrevem no sistema rodam via `pkexec` quando ele existe (o
  polkit pede a senha na interface gráfica); sem `pkexec`, roda
  direto e o erro aparece no `job_finished`. O `paru` nunca vai
  por `pkexec`: ele se recusa a rodar como root e escala sozinho
  via `sudo` — e o `Install` do AUR usa `--skipreview` porque a
  revisão do PKGBUILD já aconteceu no `GetPkgbuild`.
- **Dependências mínimas, sem libs de sistema novas e sem TLS
  em Rust:** `tokio`, `zbus 4` (feature `tokio`, sem `async-io`),
  `async-trait`, `serde_json`. O `Cargo.lock` está commitado no
  repo; o CI continua gerando/atualizando o dele.
- **O AUR era `ureq` + rustls/`ring` — e o CI quebrou nele.**
  A run 2 falhou na ligação do `ring` (`ld.lld: error: undefined
  symbol: ring_core_0_17_14_...`) no container Arch. Trocado por
  `curl` em subprocesso no `aur.rs`: o `curl` existe em qualquer
  Arch, não precisa de mudança no workflow e o binário ficou
  menor (8,4 MB → 5,5 MB). A RPC ao vivo foi testada (busca
  "paru" devolve JSON com 40 resultados).
- **Erros nunca são escondidos:** falha de comando devolve o
  stderr (últimos 2000 caracteres) na mensagem do `job_finished`.

### Limitações conhecidas

- `CheckUpdates` não informa o repositório oficial exato
  (`repository` fica vazio): o `pacman -Qu` não o inclui. A Beta
  com libalpm resolve isso.
- O daemon precisa do barramento D-Bus da sessão; fora da sessão
  gráfica ele sai com erro claro. Sem `pkexec` e sem root, os
  comandos de escrita do `pacman` falham (e o erro é reportado).
- O `paru` chama `sudo` internamente: sem `sudo` sem senha ou sem
  terminal, a instalação do AUR pode pedir senha e falhar.
- Sem `Cargo.lock` no tarball da tag o CI gerava o dele; agora o
  lockfile está no repo e o `cargo build --release --locked` do
  PKGBUILD usa ele.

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
