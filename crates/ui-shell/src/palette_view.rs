use crate::design_system::{ds_kbd_chip, ds_modal_frame, ds_primary_button, ds_secondary_button};
use crate::tasks_view::WorkspaceTask;
use crate::to_color;
use creatingj_search::quick_find_files;
use creatingj_settings::{StudioSettings, ThemeKind, ThemePalette, WorkspaceLayoutMode};
use creatingj_syntax::{LanguageId, OutlineSymbol};
use eframe::egui::{self, Align, Frame, Key, Layout, RichText};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModalKind {
    #[default]
    None,
    QuickOpen,
    CommandPalette,
    SymbolOutline,
    GoToLine,
    LanguagePicker,
    TasksRunner,
    TabSwitcher,
    Settings,
}

#[derive(Debug, Clone)]
pub enum PaletteAction {
    PickFolder,
    PickFile,
    SaveAs,
    OpenFile { path: PathBuf, line: Option<usize> },
    JumpToLine(usize),
    SelectTab(usize),
    SetActiveLanguage(LanguageId),
    RunTask(String),
    NewFile,
    SaveActive,
    CloseActiveTab,
    NextTab,
    ToggleFindBar,
    ToggleReplaceBar,
    OpenInlineAi,
    OpenGlobalReplace,
    LspComplete,
    LspHover,
    LspGotoDefinition,
    FoldAtCursor,
    UnfoldAtCursor,
    SelectAllOccurrences,
    ToggleMinimap,
    ToggleInlineBlame,
    ToggleZenMode,
    FormatActiveFile,
    OpenLocalHistory,
    NewTerminalTab,
    ToggleStickyScroll,
    ToggleFormatOnSave,
    ToggleSplitView,
    ToggleMarkdownPreview,
    ToggleLineEnding,
    ToggleComment,
    DuplicateLine,
    DeleteLine,
    ToggleBookmark,
    NextBookmark,
    ToggleSidebar,
    ToggleBottomPanel,
    ToggleAiPanel,
    CycleTheme,
    SetLayoutMode(WorkspaceLayoutMode),
    ZoomIn,
    ZoomOut,
    ToggleLsp,
    OpenLanguagePicker,
    OpenTasksRunner,
    OpenTabSwitcher,
    OpenSettings,
    SaveSettings,
    FocusSidebarExplorer,
    FocusSidebarSearch,
    FocusSidebarGit,
    FocusSidebarOutline,
    FocusSidebarHttp,
    FocusDatabase,
    FocusDockerPorts,
    FocusDevTools,
    FocusEnvQuality,
    FocusRenameSymbol,
    FocusGitHubPrs,
    FocusE2eRunner,
    ScanCodeRoutesToApiClient,
    FocusLogAnalyzer,
    FocusArchMap,
    FocusUpdater,
    TriggerAiCodeReview,
    TriggerEduOnboardingGuide,
}

#[derive(Default)]
pub struct PaletteState {
    pub kind: ModalKind,
    pub query: String,
    pub selected_idx: usize,
    cached_root: Option<PathBuf>,
    cached_query: Option<String>,
    cached_files: Vec<PathBuf>,
    pub settings_api_input: String,
    pub settings_web_input: String,
    pub settings_error: Option<String>,
}

struct PaletteCommand {
    id: &'static str,
    label: &'static str,
    shortcut: &'static str,
    action: fn() -> PaletteAction,
}

const COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: "file:open-folder",
        label: "Arquivo: Abrir Pasta (Workspace)...",
        shortcut: "Ctrl+O",
        action: || PaletteAction::PickFolder,
    },
    PaletteCommand {
        id: "file:open-file",
        label: "Arquivo: Abrir Arquivo do Computador...",
        shortcut: "",
        action: || PaletteAction::PickFile,
    },
    PaletteCommand {
        id: "view:toggle-zen",
        label: "Visual: Alternar Zen Mode (Modo Foco)",
        shortcut: "F11",
        action: || PaletteAction::ToggleZenMode,
    },
    PaletteCommand {
        id: "editor:format-file",
        label: "Editor: Formatar Arquivo Atual (rustfmt / prettier / ruff / gofmt)",
        shortcut: "Alt+Shift+F",
        action: || PaletteAction::FormatActiveFile,
    },
    PaletteCommand {
        id: "file:local-history",
        label: "Arquivo: Histórico Local (Restaurar Versões Salvas)",
        shortcut: "",
        action: || PaletteAction::OpenLocalHistory,
    },
    PaletteCommand {
        id: "terminal:new-tab",
        label: "Terminal: Abrir Nova Aba de Terminal",
        shortcut: "",
        action: || PaletteAction::NewTerminalTab,
    },
    PaletteCommand {
        id: "view:toggle-sticky-scroll",
        label: "Visual: Alternar Sticky Scroll no Editor",
        shortcut: "",
        action: || PaletteAction::ToggleStickyScroll,
    },
    PaletteCommand {
        id: "editor:toggle-format-on-save",
        label: "Editor: Alternar Formatar ao Salvar",
        shortcut: "",
        action: || PaletteAction::ToggleFormatOnSave,
    },
    PaletteCommand {
        id: "http:open-api-client",
        label: "API Client: Abrir Coleções, Ambientes, OpenAPI e WebSocket/SSE",
        shortcut: "",
        action: || PaletteAction::FocusSidebarHttp,
    },
    PaletteCommand {
        id: "db:open-database",
        label: "Banco de Dados: PostgreSQL, SQLite, Redis e MySQL",
        shortcut: "",
        action: || PaletteAction::FocusDatabase,
    },
    PaletteCommand {
        id: "docker:open-containers-ports",
        label: "Docker & Portas: Containers, Compose e Matar Processo em Porta",
        shortcut: "",
        action: || PaletteAction::FocusDockerPorts,
    },
    PaletteCommand {
        id: "devtools:open-offline",
        label: "DevTools Offline: JWT, Regex, Diff JSON, Base64/Hash/UUID e Cron",
        shortcut: "",
        action: || PaletteAction::FocusDevTools,
    },
    PaletteCommand {
        id: "quality:open-env-todos",
        label: "Qualidade: Editor Visual .env vs .env.example, TODOs e Bookmarks",
        shortcut: "",
        action: || PaletteAction::FocusEnvQuality,
    },
    PaletteCommand {
        id: "refactor:rename-symbol",
        label: "Refatoração: Renomear Símbolo em Todo o Projeto",
        shortcut: "",
        action: || PaletteAction::FocusRenameSymbol,
    },
    PaletteCommand {
        id: "github:open-prs",
        label: "GitHub: Pull Requests & Issues (Checkout em 1 clique)",
        shortcut: "",
        action: || PaletteAction::FocusGitHubPrs,
    },
    PaletteCommand {
        id: "e2e:open-runner",
        label: "Testes E2E: Runner Integrado (API + Web Smoke + CLI)",
        shortcut: "",
        action: || PaletteAction::FocusE2eRunner,
    },
    PaletteCommand {
        id: "api:scan-code-routes",
        label: "API Client: Escanear Rotas do Código Automaticamente (Qualquer Framework)",
        shortcut: "",
        action: || PaletteAction::ScanCodeRoutesToApiClient,
    },
    PaletteCommand {
        id: "logs:analyze-stacktrace",
        label: "Logs & Stacktraces: Analisar Erros com Clique-para-o-Código e IA",
        shortcut: "",
        action: || PaletteAction::FocusLogAnalyzer,
    },
    PaletteCommand {
        id: "arch:visual-map",
        label: "Arquitetura: Mapa Visual de Dependências e Detecção de Ciclos",
        shortcut: "",
        action: || PaletteAction::FocusArchMap,
    },
    PaletteCommand {
        id: "studio:check-updates",
        label: "CreatingJ Studio: Verificar Atualizações (Auto-Updater)",
        shortcut: "",
        action: || PaletteAction::FocusUpdater,
    },
    PaletteCommand {
        id: "ai:code-review-diff",
        label: "IA: Revisar Diff / PR (Constituição + Clean Code + Auto-Fix)",
        shortcut: "",
        action: || PaletteAction::TriggerAiCodeReview,
    },
    PaletteCommand {
        id: "ai:edu-onboarding-guide",
        label: "Modo EDU: Gerar Guia Interativo de Onboarding do Projeto",
        shortcut: "",
        action: || PaletteAction::TriggerEduOnboardingGuide,
    },
    PaletteCommand {
        id: "file:new",
        label: "Arquivo: Novo Buffer",
        shortcut: "Ctrl+N",
        action: || PaletteAction::NewFile,
    },
    PaletteCommand {
        id: "file:save",
        label: "Arquivo: Salvar Atual",
        shortcut: "Ctrl+S",
        action: || PaletteAction::SaveActive,
    },
    PaletteCommand {
        id: "file:save-as",
        label: "Arquivo: Salvar Como...",
        shortcut: "Ctrl+Shift+S",
        action: || PaletteAction::SaveAs,
    },
    PaletteCommand {
        id: "tasks:run",
        label: "Tasks: Executar Tarefa do Projeto (Cargo / Maven / npm / Make)",
        shortcut: "Ctrl+Shift+B",
        action: || PaletteAction::OpenTasksRunner,
    },
    PaletteCommand {
        id: "tabs:switcher",
        label: "Abas: Trocar Aba Aberta",
        shortcut: "Ctrl+E",
        action: || PaletteAction::OpenTabSwitcher,
    },
    PaletteCommand {
        id: "file:close",
        label: "Aba: Fechar Atual",
        shortcut: "Ctrl+W",
        action: || PaletteAction::CloseActiveTab,
    },
    PaletteCommand {
        id: "file:next-tab",
        label: "Aba: Próxima Aba",
        shortcut: "Ctrl+Tab",
        action: || PaletteAction::NextTab,
    },
    PaletteCommand {
        id: "ai:inline-edit",
        label: "IA: Edição Inline no Trecho Selecionado",
        shortcut: "Ctrl+K",
        action: || PaletteAction::OpenInlineAi,
    },
    PaletteCommand {
        id: "search:global-replace",
        label: "Busca: Buscar e Substituir no Workspace",
        shortcut: "Ctrl+Shift+H",
        action: || PaletteAction::OpenGlobalReplace,
    },
    PaletteCommand {
        id: "editor:select-all-occ",
        label: "Editor: Multi-Cursor em Todas as Ocorrências",
        shortcut: "Ctrl+Shift+L",
        action: || PaletteAction::SelectAllOccurrences,
    },
    PaletteCommand {
        id: "editor:fold",
        label: "Editor: Recolher Bloco de Código (Fold)",
        shortcut: "Ctrl+Shift+[",
        action: || PaletteAction::FoldAtCursor,
    },
    PaletteCommand {
        id: "editor:unfold",
        label: "Editor: Expandir Bloco de Código (Unfold)",
        shortcut: "Ctrl+Shift+]",
        action: || PaletteAction::UnfoldAtCursor,
    },
    PaletteCommand {
        id: "lsp:complete",
        label: "LSP: Autocomplete no Cursor",
        shortcut: "Ctrl+Space",
        action: || PaletteAction::LspComplete,
    },
    PaletteCommand {
        id: "lsp:hover",
        label: "LSP: Documentação / Hover no Cursor",
        shortcut: "Ctrl+I",
        action: || PaletteAction::LspHover,
    },
    PaletteCommand {
        id: "lsp:definition",
        label: "LSP: Ir para Definição",
        shortcut: "F12",
        action: || PaletteAction::LspGotoDefinition,
    },
    PaletteCommand {
        id: "editor:minimap",
        label: "Editor: Alternar Minimapa",
        shortcut: "",
        action: || PaletteAction::ToggleMinimap,
    },
    PaletteCommand {
        id: "editor:blame",
        label: "Git: Alternar Inline Git Blame",
        shortcut: "",
        action: || PaletteAction::ToggleInlineBlame,
    },
    PaletteCommand {
        id: "editor:find",
        label: "Editor: Buscar no Arquivo",
        shortcut: "Ctrl+F",
        action: || PaletteAction::ToggleFindBar,
    },
    PaletteCommand {
        id: "editor:replace",
        label: "Editor: Buscar e Substituir no Arquivo",
        shortcut: "Ctrl+H",
        action: || PaletteAction::ToggleReplaceBar,
    },
    PaletteCommand {
        id: "editor:comment",
        label: "Editor: Comentar / Descomentar Linha",
        shortcut: "Ctrl+/",
        action: || PaletteAction::ToggleComment,
    },
    PaletteCommand {
        id: "editor:duplicate",
        label: "Editor: Duplicar Linha Atual",
        shortcut: "Ctrl+Shift+D",
        action: || PaletteAction::DuplicateLine,
    },
    PaletteCommand {
        id: "editor:delete-line",
        label: "Editor: Excluir Linha Atual",
        shortcut: "Ctrl+Shift+K",
        action: || PaletteAction::DeleteLine,
    },
    PaletteCommand {
        id: "editor:bookmark",
        label: "Editor: Alternar Marcador na Linha",
        shortcut: "Ctrl+F2",
        action: || PaletteAction::ToggleBookmark,
    },
    PaletteCommand {
        id: "editor:next-bookmark",
        label: "Editor: Próximo Marcador",
        shortcut: "F2",
        action: || PaletteAction::NextBookmark,
    },
    PaletteCommand {
        id: "editor:language",
        label: "Linguagem: Trocar Modo de Sintaxe (57 linguagens)",
        shortcut: "",
        action: || PaletteAction::OpenLanguagePicker,
    },
    PaletteCommand {
        id: "editor:line-ending",
        label: "Editor: Alternar Quebra de Linha (LF / CRLF)",
        shortcut: "",
        action: || PaletteAction::ToggleLineEnding,
    },
    PaletteCommand {
        id: "editor:markdown-preview",
        label: "Markdown: Alternar Preview Lado a Lado",
        shortcut: "Ctrl+Shift+V",
        action: || PaletteAction::ToggleMarkdownPreview,
    },
    PaletteCommand {
        id: "editor:split",
        label: "Editor: Alternar Visão Dividida (Split)",
        shortcut: "Ctrl+\\",
        action: || PaletteAction::ToggleSplitView,
    },
    PaletteCommand {
        id: "editor:zoom-in",
        label: "Editor: Aumentar Fonte",
        shortcut: "Ctrl+=",
        action: || PaletteAction::ZoomIn,
    },
    PaletteCommand {
        id: "editor:zoom-out",
        label: "Editor: Diminuir Fonte",
        shortcut: "Ctrl+-",
        action: || PaletteAction::ZoomOut,
    },
    PaletteCommand {
        id: "layout:editor",
        label: "Layout: Modo Editor (Foco em Código)",
        shortcut: "",
        action: || PaletteAction::SetLayoutMode(WorkspaceLayoutMode::Editor),
    },
    PaletteCommand {
        id: "layout:agent",
        label: "Layout: Modo Agente (IA + Terminal)",
        shortcut: "",
        action: || PaletteAction::SetLayoutMode(WorkspaceLayoutMode::Agent),
    },
    PaletteCommand {
        id: "theme:cycle",
        label: "Tema: Alternar (Obsidian / Midnight / Daylight)",
        shortcut: "",
        action: || PaletteAction::CycleTheme,
    },
    PaletteCommand {
        id: "lsp:toggle",
        label: "LSP: Iniciar / Parar Servidor de Linguagem",
        shortcut: "",
        action: || PaletteAction::ToggleLsp,
    },
    PaletteCommand {
        id: "dock:explorer",
        label: "Painel: Focar Explorer de Arquivos",
        shortcut: "Ctrl+B",
        action: || PaletteAction::FocusSidebarExplorer,
    },
    PaletteCommand {
        id: "dock:search",
        label: "Painel: Busca Global no Workspace",
        shortcut: "",
        action: || PaletteAction::FocusSidebarSearch,
    },
    PaletteCommand {
        id: "dock:git",
        label: "Painel: Controle de Versão Git",
        shortcut: "",
        action: || PaletteAction::FocusSidebarGit,
    },
    PaletteCommand {
        id: "dock:outline",
        label: "Painel: Outline de Símbolos",
        shortcut: "",
        action: || PaletteAction::FocusSidebarOutline,
    },
    PaletteCommand {
        id: "dock:terminal",
        label: "Painel: Alternar Terminal / Problemas",
        shortcut: "Ctrl+J",
        action: || PaletteAction::ToggleBottomPanel,
    },
    PaletteCommand {
        id: "dock:ai",
        label: "Painel: Alternar Assistente IA / Agente",
        shortcut: "Ctrl+L",
        action: || PaletteAction::ToggleAiPanel,
    },
    PaletteCommand {
        id: "dock:sidebar",
        label: "Painel: Alternar Barra Lateral Esquerda",
        shortcut: "Ctrl+B",
        action: || PaletteAction::ToggleSidebar,
    },
    PaletteCommand {
        id: "studio:settings",
        label: "CreatingJ: Abrir Configurações",
        shortcut: "Ctrl+,",
        action: || PaletteAction::OpenSettings,
    },
];

pub struct TabEntry {
    pub index: usize,
    pub title: String,
    pub badge: &'static str,
    pub badge_color: creatingj_settings::Rgb,
    pub dirty: bool,
}

impl PaletteState {
    pub fn open(&mut self, kind: ModalKind, settings: &StudioSettings) {
        self.kind = kind;
        self.query.clear();
        self.selected_idx = 0;
        self.settings_error = None;
        if kind == ModalKind::Settings {
            self.settings_api_input
                .clone_from(&settings.platform.api_base_url);
            self.settings_web_input
                .clone_from(&settings.platform.web_app_url);
        }
    }

    pub fn close(&mut self) {
        self.kind = ModalKind::None;
        self.query.clear();
        self.selected_idx = 0;
        self.settings_error = None;
    }

    pub fn invalidate_file_cache(&mut self) {
        self.cached_root = None;
        self.cached_query = None;
        self.cached_files.clear();
    }

    fn quick_open_matches(&mut self, root: &Path) -> &[PathBuf] {
        let same_root = self.cached_root.as_deref() == Some(root);
        let same_query = self.cached_query.as_deref() == Some(self.query.as_str());
        if !same_root || !same_query {
            let file_query = self.query.split(':').next().unwrap_or("").trim();
            self.cached_files = quick_find_files(root, file_query, 24);
            self.cached_root = Some(root.to_path_buf());
            self.cached_query = Some(self.query.clone());
            self.selected_idx = 0;
        }
        &self.cached_files
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_active_modal(
    ctx: &egui::Context,
    state: &mut PaletteState,
    settings: &mut StudioSettings,
    workspace_root: Option<&Path>,
    symbols: &[OutlineSymbol],
    tasks: &[WorkspaceTask],
    open_tabs: &[TabEntry],
    palette: ThemePalette,
) -> Option<PaletteAction> {
    match state.kind {
        ModalKind::None => None,
        ModalKind::QuickOpen => render_quick_open(ctx, state, workspace_root, palette),
        ModalKind::CommandPalette => render_command_palette(ctx, state, palette),
        ModalKind::SymbolOutline => render_symbol_picker(ctx, state, symbols, palette),
        ModalKind::GoToLine => render_go_to_line(ctx, state, palette),
        ModalKind::LanguagePicker => render_language_picker(ctx, state, palette),
        ModalKind::TasksRunner => render_tasks_picker(ctx, state, tasks, palette),
        ModalKind::TabSwitcher => render_tab_switcher(ctx, state, open_tabs, palette),
        ModalKind::Settings => render_settings_modal(ctx, state, settings, palette),
    }
}

fn modal_frame(palette: ThemePalette) -> Frame {
    ds_modal_frame(palette)
}

fn handle_list_nav(ui: &egui::Ui, selected: &mut usize, count: usize) -> bool {
    if count == 0 {
        *selected = 0;
        return false;
    }
    if *selected >= count {
        *selected = count - 1;
    }
    if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
        *selected = (*selected + 1) % count;
    }
    if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
        *selected = if *selected == 0 {
            count - 1
        } else {
            *selected - 1
        };
    }
    ui.input(|i| i.key_pressed(Key::Enter))
}

#[allow(clippy::too_many_lines)]
fn render_quick_open(
    ctx: &egui::Context,
    state: &mut PaletteState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Ir para Arquivo (Ctrl+P)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(540.0)
        .max_width(580.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(470.0)
                        .hint_text("Digite o nome do arquivo ou :linha (ex.: main.rs:42)..."),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            ui.add_space(6.0);

            if let Some(line_str) = state.query.trim().strip_prefix(':') {
                if let Ok(line_num) = line_str.trim().parse::<usize>()
                    && line_num > 0
                {
                    ui.label(
                        RichText::new(format!("Enter para pular para a linha {line_num}"))
                            .small()
                            .color(to_color(palette.accent)),
                    );
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        action = Some(PaletteAction::JumpToLine(line_num.saturating_sub(1)));
                        close_now = true;
                    }
                } else {
                    ui.label(
                        RichText::new("Digite o número da linha após ':' (ex.: :120)")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                }
                return;
            }

            let target_line = state
                .query
                .split_once(':')
                .and_then(|(_, l)| l.trim().parse::<usize>().ok())
                .map(|n| n.saturating_sub(1));

            let Some(root) = workspace_root else {
                ui.label(
                    RichText::new("Abra um workspace (Ctrl+O) para usar Quick Open.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            };

            let matches = state.quick_open_matches(root).to_vec();
            let enter = handle_list_nav(ui, &mut state.selected_idx, matches.len());
            if matches.is_empty() {
                ui.label(
                    RichText::new("Nenhum arquivo encontrado para o filtro.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }
            if enter {
                action = Some(PaletteAction::OpenFile {
                    path: matches[state.selected_idx].clone(),
                    line: target_line,
                });
                close_now = true;
            }

            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    for (idx, path) in matches.iter().enumerate() {
                        let rel = path.strip_prefix(root).unwrap_or(path).display().to_string();
                        let lang = LanguageId::from_path(Some(path));
                        let is_sel = idx == state.selected_idx;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(lang.short_badge())
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(lang.badge_color())),
                            );
                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(rel)
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                )
                                .clicked()
                            {
                                action = Some(PaletteAction::OpenFile {
                                    path: path.clone(),
                                    line: target_line,
                                });
                                close_now = true;
                            }
                        });
                    }
                });
        });

    if close_now {
        state.close();
    }
    action
}

fn render_command_palette(
    ctx: &egui::Context,
    state: &mut PaletteState,
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Paleta de Comandos (Ctrl+Shift+P)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(540.0)
        .max_width(580.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(470.0)
                        .hint_text("Digite uma ação (ex.: task, linguagem, tema, split, markdown)..."),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            ui.add_space(6.0);

            let q = state.query.trim().to_ascii_lowercase();
            let filtered: Vec<&PaletteCommand> = COMMANDS
                .iter()
                .filter(|c| {
                    q.is_empty()
                        || c.label.to_ascii_lowercase().contains(&q)
                        || c.id.contains(&q)
                })
                .collect();

            let enter = handle_list_nav(ui, &mut state.selected_idx, filtered.len());
            if enter && !filtered.is_empty() {
                action = Some((filtered[state.selected_idx].action)());
                close_now = true;
            }

            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for (idx, cmd) in filtered.iter().enumerate() {
                        let is_sel = idx == state.selected_idx;
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(cmd.label)
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                )
                                .clicked()
                            {
                                action = Some((cmd.action)());
                                close_now = true;
                            }
                            if !cmd.shortcut.is_empty() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ds_kbd_chip(ui, cmd.shortcut, palette);
                                });
                            }
                        });
                    }
                });
        });

    if close_now {
        state.close();
    }
    action
}

fn render_language_picker(
    ctx: &egui::Context,
    state: &mut PaletteState,
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Selecionar Linguagem (57 suportadas)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(460.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(390.0)
                        .hint_text("Filtrar linguagem (ex.: Rust, Java, TypeScript, SQL)..."),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            ui.add_space(6.0);

            let q = state.query.trim().to_ascii_lowercase();
            let filtered: Vec<LanguageId> = LanguageId::all()
                .iter()
                .copied()
                .filter(|l| q.is_empty() || l.display_name().to_ascii_lowercase().contains(&q))
                .collect();

            let enter = handle_list_nav(ui, &mut state.selected_idx, filtered.len());
            if enter && !filtered.is_empty() {
                action = Some(PaletteAction::SetActiveLanguage(filtered[state.selected_idx]));
                close_now = true;
            }

            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    for (idx, lang) in filtered.iter().enumerate() {
                        let is_sel = idx == state.selected_idx;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(lang.short_badge())
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(lang.badge_color())),
                            );
                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(lang.display_name())
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                )
                                .clicked()
                            {
                                action = Some(PaletteAction::SetActiveLanguage(*lang));
                                close_now = true;
                            }
                        });
                    }
                });
        });

    if close_now {
        state.close();
    }
    action
}

fn render_tasks_picker(
    ctx: &egui::Context,
    state: &mut PaletteState,
    tasks: &[WorkspaceTask],
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Executar Tarefa do Projeto (Ctrl+Shift+B)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(540.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(470.0)
                        .hint_text("Filtrar tarefa (cargo, maven, gradle, npm, make, pytest)..."),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            ui.add_space(6.0);

            let q = state.query.trim().to_ascii_lowercase();
            let filtered: Vec<&WorkspaceTask> = tasks
                .iter()
                .filter(|t| {
                    q.is_empty()
                        || t.label.to_ascii_lowercase().contains(&q)
                        || t.command.to_ascii_lowercase().contains(&q)
                })
                .collect();

            if filtered.is_empty() {
                ui.label(
                    RichText::new(
                        "Nenhuma tarefa detectada automaticamente (abra um projeto Cargo, Maven, Gradle, Node, Go, Python ou Make).",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
                return;
            }

            let enter = handle_list_nav(ui, &mut state.selected_idx, filtered.len());
            if enter {
                action = Some(PaletteAction::RunTask(
                    filtered[state.selected_idx].command.clone(),
                ));
                close_now = true;
            }

            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    for (idx, task) in filtered.iter().enumerate() {
                        let is_sel = idx == state.selected_idx;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("[{}]", task.category))
                                    .monospace()
                                    .small()
                                    .color(to_color(palette.accent)),
                            );
                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(&task.label)
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                )
                                .clicked()
                            {
                                action = Some(PaletteAction::RunTask(task.command.clone()));
                                close_now = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(&task.command)
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                );
                            });
                        });
                    }
                });
        });

    if close_now {
        state.close();
    }
    action
}

fn render_tab_switcher(
    ctx: &egui::Context,
    state: &mut PaletteState,
    open_tabs: &[TabEntry],
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Abas Abertas (Ctrl+E)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(480.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(410.0)
                        .hint_text("Filtrar aba aberta..."),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            ui.add_space(6.0);

            let q = state.query.trim().to_ascii_lowercase();
            let filtered: Vec<&TabEntry> = open_tabs
                .iter()
                .filter(|t| q.is_empty() || t.title.to_ascii_lowercase().contains(&q))
                .collect();

            if filtered.is_empty() {
                ui.label(
                    RichText::new("Nenhuma aba aberta.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }

            let enter = handle_list_nav(ui, &mut state.selected_idx, filtered.len());
            if enter {
                action = Some(PaletteAction::SelectTab(filtered[state.selected_idx].index));
                close_now = true;
            }

            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for (idx, tab) in filtered.iter().enumerate() {
                        let is_sel = idx == state.selected_idx;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tab.badge)
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(tab.badge_color)),
                            );
                            let label = if tab.dirty {
                                format!("{} ●", tab.title)
                            } else {
                                tab.title.clone()
                            };
                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(label)
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                )
                                .clicked()
                            {
                                action = Some(PaletteAction::SelectTab(tab.index));
                                close_now = true;
                            }
                        });
                    }
                });
        });

    if close_now {
        state.close();
    }
    action
}

fn render_symbol_picker(
    ctx: &egui::Context,
    state: &mut PaletteState,
    symbols: &[OutlineSymbol],
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Ir para Símbolo no Arquivo (Ctrl+Shift+O)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(520.0)
        .max_width(560.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(450.0)
                        .hint_text("Filtrar funções, classes, structs, seções..."),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            ui.add_space(6.0);

            let q = state.query.trim().to_ascii_lowercase();
            let filtered: Vec<&OutlineSymbol> = symbols
                .iter()
                .filter(|s| q.is_empty() || s.name.to_ascii_lowercase().contains(&q))
                .collect();

            if filtered.is_empty() {
                ui.label(
                    RichText::new("Nenhum símbolo encontrado no arquivo ativo.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }

            let enter = handle_list_nav(ui, &mut state.selected_idx, filtered.len());
            if enter {
                action = Some(PaletteAction::JumpToLine(filtered[state.selected_idx].line));
                close_now = true;
            }

            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    for (idx, sym) in filtered.iter().enumerate() {
                        let is_sel = idx == state.selected_idx;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(sym.kind.badge())
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(sym.kind.color())),
                            );
                            if ui
                                .selectable_label(
                                    is_sel,
                                    RichText::new(&sym.name)
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                )
                                .clicked()
                            {
                                action = Some(PaletteAction::JumpToLine(sym.line));
                                close_now = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("L{}", sym.line + 1))
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                );
                            });
                        });
                    }
                });
        });

    if close_now {
        state.close();
    }
    action
}

fn render_go_to_line(
    ctx: &egui::Context,
    state: &mut PaletteState,
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Ir para Linha (Ctrl+G)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 52.0])
        .default_width(360.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .desired_width(280.0)
                        .hint_text("Número da linha (ex.: 140)"),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    close_now = true;
                }
            });
            if ui.input(|i| i.key_pressed(Key::Enter))
                && let Ok(n) = state.query.trim().parse::<usize>()
                && n > 0
            {
                action = Some(PaletteAction::JumpToLine(n.saturating_sub(1)));
                close_now = true;
            }
        });

    if close_now {
        state.close();
    }
    action
}

#[allow(clippy::too_many_lines)]
fn render_settings_modal(
    ctx: &egui::Context,
    state: &mut PaletteState,
    settings: &mut StudioSettings,
    palette: ThemePalette,
) -> Option<PaletteAction> {
    let mut action = None;
    let mut close_now = false;

    egui::Window::new("Configurações do CreatingJ Studio (Ctrl+,)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 48.0])
        .default_width(480.0)
        .frame(modal_frame(palette))
        .show(ctx, |ui| {
            ui.label(RichText::new("Tema visual").strong().small());
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut settings.theme,
                    ThemeKind::Dark,
                    ThemeKind::Dark.display_name(),
                );
                ui.selectable_value(
                    &mut settings.theme,
                    ThemeKind::Midnight,
                    ThemeKind::Midnight.display_name(),
                );
                ui.selectable_value(
                    &mut settings.theme,
                    ThemeKind::Light,
                    ThemeKind::Light.display_name(),
                );
            });
            ui.separator();

            ui.label(RichText::new("Editor").strong().small());
            ui.horizontal(|ui| {
                ui.label("Fonte:");
                ui.add(egui::Slider::new(&mut settings.editor.font_size, 11.0..=22.0).step_by(0.5));
            });
            ui.horizontal(|ui| {
                ui.label("Indentação:");
                ui.selectable_value(&mut settings.editor.tab_size, 2, "2 espaços");
                ui.selectable_value(&mut settings.editor.tab_size, 4, "4 espaços");
                ui.checkbox(&mut settings.editor.show_line_numbers, "Números de linha");
            });
            ui.horizontal(|ui| {
                ui.label("Guia de coluna:");
                ui.selectable_value(&mut settings.editor.wrap_guide_column, None, "Off");
                ui.selectable_value(&mut settings.editor.wrap_guide_column, Some(80), "80");
                ui.selectable_value(&mut settings.editor.wrap_guide_column, Some(100), "100");
                ui.selectable_value(&mut settings.editor.wrap_guide_column, Some(120), "120");
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut settings.editor.show_minimap, "Mostrar Minimapa");
                ui.checkbox(&mut settings.editor.show_inline_blame, "Git Blame inline");
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut settings.editor.sticky_scroll, "Sticky Scroll");
                ui.checkbox(&mut settings.editor.auto_close_pairs, "Auto-fechar pares");
                ui.checkbox(&mut settings.editor.format_on_save, "Formatar ao salvar");
            });

            ui.separator();
            ui.label(
                RichText::new("Pasta de Evidências de Critérios de Aceite (PDF)")
                    .strong()
                    .small(),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut settings.evidence_output_dir)
                        .desired_width(320.0)
                        .hint_text("Padrão: <workspace>/.creatingj/evidencias"),
                );
                if ds_secondary_button(ui, "Escolher Pasta...", true, palette).clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    settings.evidence_output_dir = dir.display().to_string();
                }
            });
            ui.label(
                RichText::new(
                    "Os prints das telas e o PDF de evidências serão salvos automaticamente nesta pasta.",
                )
                .small()
                .color(to_color(palette.text_muted)),
            );

            if let Some(err) = &state.settings_error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).small().color(to_color(palette.danger)));
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ds_primary_button(ui, "Salvar", true, false, palette).clicked() {
                    action = Some(PaletteAction::SaveSettings);
                    close_now = true;
                }
                if ds_secondary_button(ui, "Fechar", true, palette).clicked() {
                    close_now = true;
                }
            });
        });

    if close_now {
        state.close();
    }
    action
}
