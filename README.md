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
- [Decisão de engine gráfica (F0)](#decisão-de-engine-gráfica-f0)
- [Baseline medido (F0)](#baseline-medido-f0)
- [Arquitetura do Workspace](#arquitetura-do-workspace)
- [Build, execução e testes](#build-execução-e-testes)
- [Segurança por padrão](#segurança-por-padrão)
- [Autor](#autor)

---

## Visão geral

O **CreatingJ Studio** é uma IDE própria em Rust focada em edição rápida offline, com integração opcional à plataforma **CreatingJ** (`/api/v1`) e ao runner local (`creatingj-agent`). Nenhuma dependência de Electron, Chromium ou runtime pesado.

---

## Decisão de engine gráfica (F0)

| Critério | GPUI (Zed) | `eframe` 0.37 (`egui` + `glow`) — **Escolhida** |
| :--- | :--- | :--- |
| Requisitos de GPU | Vulkan / DirectX 12 / Metal | OpenGL leve (`glow`, `multisampling = 0`) — roda em GPUs integradas antigas e Mesa software |
| Consumo em repouso | Pipeline GPU retido + shader cache | **Reativo event-driven (0% CPU em idle)** — zero redraw contínuo |
| Portabilidade & Build | Dependências pesadas por SO / pins frequentes | Pure Rust, MIT/Apache-2.0, compila rápido em Windows, Linux e macOS |
| Desacoplamento | Acoplamento forte ao toolkit | Crates de domínio (`settings`, `telemetry`, `text-buffer`, `workspace`, `syntax`, `lsp`, `ai-client`) 100% independentes da UI |

---

## Baseline medido (F0)

Medido em `windows/x86_64` com binário `--release` (`opt-level = "s"`, `lto = "thin"`, `strip = true`):

- **Tamanho do binário único (com mascote embutido):** `5.31 MB`
- **Inicialização fria + decodificação do mascote:** `14.9 ms` (`14.935 µs`)
- **RSS do processo no baseline:** `9.460 KiB` (~`9.24 MB`)
- **Modo em repouso:** `event-driven` (`0% CPU idle`, sem loop de animação contínua)

Reproduza localmente a qualquer momento:

```bash
cargo build --release -p creatingj-desktop-app
./target/release/creatingj-studio --bench-baseline
```

---

## Arquitetura do Workspace

```text
creatingj-desktop/
├── Cargo.toml
├── Jenkinsfile
├── assets/
│   └── creatingj-mascot.png
└── crates/
    ├── settings/       # Temas Dark/Light, preferências, validação TLS e save atômico
    ├── telemetry/      # Rastreador p50/p95 em ring buffer e medição de RSS local
    ├── ui-shell/       # Shell visual reativo inspirado no Zed (egui + glow)
    └── desktop-app/    # Binário creatingj-studio (--smoke-check, --bench-baseline, GUI)
```

---

## Build, execução e testes

Requer **Rust stable** (`cargo`/`rustc`):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release -p creatingj-desktop-app
```

Verificação rápida sem servidor gráfico (CI):

```bash
cargo run --release -p creatingj-desktop-app -- --smoke-check
```

---

## Segurança por padrão

- `unsafe_code = "forbid"` em todo o workspace.
- **Zero chaves de provedor de IA** no binário, configurações ou logs.
- **Editor 100% offline:** login PKCE e comunicação com o `creatingj-backend` são opcionais e exigem HTTPS para servidores remotos (HTTP permitido apenas em loopback local).

---

## Autor

Criado por **João Vitor Prestes Grando** ([@jvpgjava](https://github.com/jvpgjava)).
