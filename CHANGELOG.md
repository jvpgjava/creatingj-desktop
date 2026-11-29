# Changelog — CreatingJ Studio (Desktop IDE em Rust)

Todas as mudanças relevantes do CreatingJ Studio são documentadas neste arquivo.

## [0.1.0] - 2026-11-28

### Adicionado
- **F0 — Fundação & Baseline:** workspace Rust (`unsafe_code = "forbid"`), engine reativa `eframe 0.37` (`egui` + `glow`, `multisampling = 0`, 0% CPU em repouso), temas Dark/Light estilo Zed, telemetria local (`--bench-baseline`, `--smoke-check`) e CI `Jenkinsfile`.
- **F1 — Núcleo de Edição:** `creatingj-text-buffer` sobre Rope (`ropey 1.6.1`) com preservação de `LF`/`CRLF`, `save_atomic`, Undo/Redo limitado, testes property-based (`proptest`), `creatingj-text-editor` e viewport virtualizado (`ScrollArea::show_rows`).
- **F2 — Workspace & Busca:** `creatingj-workspace` com `LazyFileTree` (expansão sob demanda ignorando diretórios pesados), `safe_resolve` contra traversal, `FileStamp` para conflitos externos com banner de resolução e `creatingj-search` em background ignorando binários e arquivos sensíveis.
- **F3 — Syntax Highlighting:** `creatingj-syntax` pure Rust sem FFI/AST completo para Rust, Java, Kotlin, TypeScript/JS, Python, JSON, YAML, TOML, SQL e Markdown com paletas Dark/Light estilo Zed.
- **F4 — Cliente LSP:** `creatingj-lsp-client` com framing JSON-RPC 2.0 `Content-Length`, diagnósticos, hover, completions, go-to-definition, timeouts/cancelamento, encerramento limpo de subprocessos e aba **Problemas** sob demanda.
- **F5 — Terminal & Git:** `creatingj-terminal` isolado ao workspace com ring buffer limitado e distinção `[MANUAL]` / `[AGENTE APROVADO]`, e `creatingj-git-client` com status, branch, diff limitado e stage/unstage seguros.
- **F6 — Conta PKCE & Chat IA:** `creatingj-ai-client` sobre `ureq` + `rustls` (sem Tokio), login PKCE `S256` loopback, cofre nativo do SO (`keyring` v4), streaming SSE UTF-8 com cancelamento remoto e painel lateral de Chat IA com preview explícito de contexto.
- **F7 — Agente & Tarefas Remotas:** `creatingj-agent-bridge` com política determinística de patches/comandos, verificação `SHA-256` + rollback, auto-rejeição de propostas inseguras e abas **Agente** e **Tarefas** (Mobile/Web).
- **F8–F9 — Perfis, Auditoria & Release:** benchmark consolidado de 100k linhas + highlight, suíte de auditoria de segurança de release e binário único otimizado (`--release`).
