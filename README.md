<p align="center">
  <img src=".github/assets/creatingj-mascot.png" alt="Mascote CreatingJ" width="220" />
</p>

<h1 align="center">CreatingJ Studio — IDE Desktop em Rust</h1>

<p align="center">
  <strong>Não existe limite para sua imaginação.</strong>
</p>

<p align="center">
  IDE de programação nativa, inspirada na fluidez do Zed e projetada em <strong>Rust</strong> para consumir o mínimo possível de CPU, RAM e GPU — rodando suave até em hardware modesto.
</p>

---

## Sumário

- [Visão geral](#visão-geral)
- [Funcionalidades](#funcionalidades)
- [Decisão de engine gráfica](#decisão-de-engine-gráfica)
- [Benchmarks reais medidos](#benchmarks-reais-medidos)
- [Arquitetura do Workspace (14 crates)](#arquitetura-do-workspace-14-crates)
- [Build, instalação e uso](#build-instalação-e-uso)
- [Segurança por padrão](#segurança-por-padrão)
- [Autor](#autor)

---

## Visão geral

O **CreatingJ Studio** é uma IDE própria em Rust focada em edição rápida 100% offline, com integração opcional à plataforma **CreatingJ** (`/api/v1`) e aprovação segura de execuções de agente e tarefas remotas (Mobile/Web). Zero Electron, zero Chromium, zero runtime pesado.

---

## Funcionalidades

- **Editor Rope Virtualizado (`ropey`):** edita arquivos de 100k+ linhas em microssegundos, preserva `LF`/`CRLF`, realiza `save_atomic` (temp + rename), possui Undo/Redo limitado e pinta apenas as linhas visíveis na viewport.
- **Workspace Lazy & Conflitos Externos:** expande diretórios sob demanda ignorando pastas pesadas (`.git`, `target`, `node_modules`, `build`, `.gradle`), bloqueia path traversal e detecta alterações externas no disco antes de sobrescrever (`Recarregar` ou `Sobrescrever`).
- **Busca Incremental em Background:** ignora binários, pastas pesadas e arquivos sensíveis sem travar a UI, com salto direto para arquivo/linha/coluna.
- **Syntax Highlighting Multi-Linguagem (Paleta Zed Dark & Light):** Rust, Java, Kotlin, TypeScript/JS, Python, JSON, YAML, TOML, SQL e Markdown em Rust puro (sem FFI/segfaults).
- **LSP JSON-RPC sob demanda:** diagnósticos, hover, completions, go-to-definition, timeouts com `$/cancelRequest` e encerramento garantido de subprocessos ao trocar workspace ou sair.
- **Terminal Isolado & Git Seguro:** terminal preso ao workspace com ring buffer limitado e distinção visual `[MANUAL]` vs `[AGENTE APROVADO]`; cliente Git com branch, status, diff limitado e stage/unstage seguros.
- **Chat IA (PKCE + Cofre do SO) & Agente / Tarefas Remotas:** login PKCE `S256` com tokens no cofre nativo do SO (`keyring` v4), streaming SSE UTF-8 com cancelamento, preview explícito do contexto enviado, política local determinística bloqueando comandos/patches perigosos e aprovação de tarefas remotas disparadas pelo Mobile/Web.

---

## Decisão de engine gráfica

| Critério | GPUI (Zed) | `eframe` 0.37 (`egui` + `glow`) — **Escolhida** |
| :--- | :--- | :--- |
| Requisitos de GPU | Vulkan / DirectX 12 / Metal | OpenGL leve (`glow`, `multisampling = 0`) — roda em GPUs integradas antigas e Mesa software |
| Consumo em repouso | Pipeline GPU retido + shader cache | **Reativo event-driven (0% CPU em idle)** — zero redraw contínuo |
| Portabilidade & Build | Dependências pesadas por SO / pins frequentes | Pure Rust, MIT/Apache-2.0, binário único leve em Windows, Linux e macOS |
| Desacoplamento | Acoplamento forte ao toolkit | Todas as 12 crates de domínio são 100% independentes do toolkit gráfico |

---

## Benchmarks reais medidos

Medidos em `windows/x86_64` com binário `--release` (`opt-level = "s"`, `lto = "thin"`, `strip = true`):

| Métrica | Resultado medido (`0.1.0`) |
| :--- | :--- |
| Binário único (`creatingj-studio.exe`, com mascote 3D embutido) | **`8.18 MB`** |
| Cold init + decodificação do mascote PNG | **`14.0 ms`** (`14.046 µs`) |
| Leitura de viewport (45 linhas no meio de 100.000 linhas) | **`54 µs`** (`0.054 ms`) |
| 1.000 inserções sequenciais no meio de 100.000 linhas | **`176 µs`** (`0.176 µs`/tecla) |
| Syntax highlighting de 1.000 linhas Rust | **`1.35 ms`** (`1.352 µs`) |
| RSS do processo após benchmark | **`10.244 KiB`** (~`10.0 MB`) |
| Modo em repouso | **`event-driven (0% CPU idle)`** |

Reproduza localmente:

```bash
cargo build --release -p creatingj-desktop-app
./target/release/creatingj-studio --bench-baseline
```

---

## Arquitetura do Workspace (14 crates)

```text
creatingj-desktop/
├── Cargo.toml
├── CHANGELOG.md
├── Jenkinsfile
├── assets/
│   └── creatingj-mascot.png
└── crates/
    ├── settings/       # Temas Dark/Light, validação TLS e save atômico
    ├── telemetry/      # Ring buffer p50/p95 e medição de RSS local
    ├── text-buffer/    # Rope (ropey), LF/CRLF, save atômico, Undo/Redo, proptest
    ├── text-editor/    # Cursor, seleção, sticky column, auto-indent, viewport
    ├── workspace/      # LazyFileTree, safe_resolve, FileStamp, guarda de sensíveis
    ├── search/         # Busca incremental limitada e quick-find de arquivos
    ├── syntax/         # Highlight pure Rust multi-linguagem (Dark & Light)
    ├── lsp-client/     # JSON-RPC 2.0 Content-Length, diagnósticos, hover, completion
    ├── terminal/       # Execução isolada no workspace, ring buffer e origem explícita
    ├── git-client/     # Status, branch, diff limitado e stage/unstage seguros
    ├── ai-client/      # PKCE S256 loopback, OS Keyring, API v1 (ureq/rustls), SSE
    ├── agent-bridge/   # Política determinística de patches/comandos, SHA-256 + rollback
    ├── ui-shell/       # Shell reativo modular (egui + glow)
    └── desktop-app/    # Binário creatingj-studio + suíte release_security
```

---

## Build, instalação e uso

Requer **Rust stable** (`cargo`/`rustc`):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p creatingj-desktop-app
```

Para abrir um workspace ou arquivo diretamente:

```bash
creatingj-studio .
creatingj-studio src/main.rs
creatingj-studio --smoke-check
creatingj-studio --bench-baseline
```

---

## Segurança por padrão

- `unsafe_code = "forbid"` em todas as 14 crates do workspace.
- **Zero chaves de provedor de IA** no binário, configurações ou logs (verificado por `release_security.rs`).
- **Tokens exclusivamente no cofre do SO** (`keyring` v4) e transporte HTTPS obrigatório para servidores remotos.
- **Editor 100% offline:** envio de contexto é explícito, bloqueia `.env*`/chaves/certificados e redige segredos; comandos/patches do agente passam por política determinística local com verificação `SHA-256`.

---

## Autor

Criado por **João Vitor Prestes Grando** ([@jvpgjava](https://github.com/jvpgjava)).
