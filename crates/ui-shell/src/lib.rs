mod agent_panel_view;
mod ai_panel_view;
mod debug_view;
mod design_system;
mod dev_suite_view;
mod editor_tools;
mod editor_view;
mod git_terminal_view;
mod http_client_view;
mod inline_ai_view;
mod local_history;
mod memories_view;
mod palette_view;
mod sidebar_view;
mod tasks_view;

use agent_panel_view::{
    AgentAndTasksState, AgentUiAction, RightPanelTab, render_agent_tab, render_remote_tasks_tab,
};
use ai_panel_view::{
    AiPanelAction, AiPanelState, build_editor_context_preview, render_ai_sidebar,
};
use creatingj_ai_client::redact::redact_secrets;
use creatingj_lsp_client::{
    Diagnostic, DiagnosticSeverity, LspClient, default_server_for_language, file_uri_to_path,
};
use creatingj_settings::{
    OpenFileSession, Rgb, StudioSession, StudioSettings, ThemeKind, WorkspaceLayoutMode,
    default_settings_path,
};
use creatingj_syntax::{FrameworkId, LanguageId, detect_workspace_frameworks};
use creatingj_telemetry::LatencyTracker;
use creatingj_terminal::TerminalSession;
use creatingj_text_buffer::Point;
use creatingj_text_editor::TextEditor;
use creatingj_workspace::LazyFileTree;
use debug_view::{BreakpointItem, DebugPanelState, DebugUiAction, render_debug_tab};
use design_system::{
    DockToggleKind, RailIcon, SmallIcon, apply_ide_theme, display_clean_path, ds_action_card,
    ds_command_pill, ds_debug_pill_button, ds_dock_toggle_button, ds_editor_tab, ds_island_frame,
    ds_kbd_chip, ds_panel_tab, ds_project_switcher, ds_rail_button, ds_run_pill_button,
    ds_small_icon_button, ds_status_dot, install_system_fonts,
};
use editor_tools::format_file_on_demand;
use editor_view::{
    BreadcrumbAction, BufferFindState, OpenTab, SaveOutcome, handle_editor_events,
    paint_virtualized_rows, render_breadcrumb_bar, render_buffer_find_bar, render_conflict_banner,
    render_inline_test_bar, render_markdown_preview, render_merge_conflict_bar,
    render_sticky_scroll_bar,
};
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontId, Frame, Layout, Margin, RichText,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use dev_suite_view::{
    DevSuiteAction, DevSuiteSection, DevSuiteState, ProSubTab, build_review_prompt_helper,
    render_database_sidebar, render_dev_suite_sidebar, render_dev_suite_workbench,
};
use git_terminal_view::{
    GitUiAction, GitUiState, TerminalUiAction, render_colored_diff, render_git_tab,
    render_terminal_tab,
};
use http_client_view::{HttpClientState, render_http_sidebar, render_http_workbench};
use inline_ai_view::{
    InlineAiAction, InlineAiState, LspPopupState, SideBySideDiffState, render_inline_ai_bar,
    render_lsp_popup, render_side_by_side_diff,
};
use local_history::{LocalHistoryModalState, render_local_history_modal};
use memories_view::{MemoriesPanelState, render_memories_tab};
use palette_view::{ModalKind, PaletteAction, PaletteState, TabEntry, render_active_modal};
use sidebar_view::{
    ExplorerCrudState, ExplorerPrompt, SearchState, SidebarAction, render_explorer_tab,
    render_search_tab,
};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tasks_view::{WorkspaceTask, discover_workspace_tasks};

pub const TAGLINE: &str = "Não existe limite para sua imaginação.";
const MASCOT_PNG: &[u8] = include_bytes!("../../../assets/creatingj-ide.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Outline,
    Search,
    Git,
    HttpClient,
    Database,
    DevSuite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Terminal,
    Debug,
    Problems,
    Output,
}

pub struct DecodedMascot {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn decode_mascot_png() -> Result<DecodedMascot, String> {
    let img = image::load_from_memory_with_format(MASCOT_PNG, image::ImageFormat::Png)
        .map_err(|err| format!("Falha ao decodificar mascote CreatingJ: {err}"))?;
    let resized = img.resize(256, 256, image::imageops::FilterType::Triangle);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedMascot {
        width: width as usize,
        height: height as usize,
        rgba: rgba.into_raw(),
    })
}

pub fn build_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory_with_format(MASCOT_PNG, image::ImageFormat::Png).ok()?;
    let small = img.resize_exact(64, 64, image::imageops::FilterType::Triangle);
    let rgba = small.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

struct TerminalTab {
    id: u64,
    title: String,
    session: TerminalSession,
    input: String,
}

#[allow(clippy::struct_excessive_bools)]
pub struct StudioShellApp {
    settings: StudioSettings,
    workspace_tree: Option<LazyFileTree>,
    workspace_frameworks: Vec<FrameworkId>,
    workspace_tasks: Vec<WorkspaceTask>,
    debug_state: DebugPanelState,
    file_filter: String,
    explorer_crud: ExplorerCrudState,
    palette_state: PaletteState,
    buffer_find: BufferFindState,
    split_enabled: bool,
    secondary_tab: Option<usize>,
    search: SearchState,
    ai_state: AiPanelState,
    agent_state: AgentAndTasksState,
    memories_state: MemoriesPanelState,
    inline_ai: InlineAiState,
    sbs_diff: Option<SideBySideDiffState>,
    lsp_popup: LspPopupState,
    lsp_doc_version: i64,
    local_history: LocalHistoryModalState,
    zen_mode: bool,
    pre_zen_docks: (bool, bool, bool),
    right_tab: RightPanelTab,
    git_state: GitUiState,
    http_state: HttpClientState,
    dev_suite: DevSuiteState,
    terminals: Vec<TerminalTab>,
    active_terminal: usize,
    next_terminal_id: u64,
    output_text: String,
    lsp_client: Option<LspClient>,
    lsp_label: Option<String>,
    tabs: Vec<OpenTab>,
    active_tab: Option<usize>,
    status_notice: Option<String>,
    sidebar_tab: SidebarTab,
    bottom_tab: BottomTab,
    mascot_texture: Option<TextureHandle>,
    frame_tracker: LatencyTracker,
    applied_theme: Option<ThemeKind>,
    fonts_installed: bool,
}

impl StudioShellApp {
    pub fn new(settings: StudioSettings, initial_path: Option<PathBuf>) -> Self {
        let mut app = Self {
            settings,
            workspace_tree: None,
            workspace_frameworks: Vec::new(),
            workspace_tasks: Vec::new(),
            debug_state: DebugPanelState::default(),
            file_filter: String::new(),
            explorer_crud: ExplorerCrudState::default(),
            palette_state: PaletteState::default(),
            buffer_find: BufferFindState::default(),
            split_enabled: false,
            secondary_tab: None,
            search: SearchState::default(),
            ai_state: AiPanelState::default(),
            agent_state: AgentAndTasksState::default(),
            memories_state: MemoriesPanelState::default(),
            inline_ai: InlineAiState::default(),
            sbs_diff: None,
            lsp_popup: LspPopupState::default(),
            lsp_doc_version: 1,
            local_history: LocalHistoryModalState::default(),
            zen_mode: false,
            pre_zen_docks: (true, true, true),
            right_tab: RightPanelTab::Chat,
            git_state: GitUiState::default(),
            http_state: HttpClientState::default(),
            dev_suite: DevSuiteState::default(),
            terminals: vec![TerminalTab {
                id: 1,
                title: "Terminal 1".to_owned(),
                session: TerminalSession::new(),
                input: String::new(),
            }],
            active_terminal: 0,
            next_terminal_id: 2,
            output_text: String::new(),
            lsp_client: None,
            lsp_label: None,
            tabs: Vec::new(),
            active_tab: None,
            status_notice: None,
            sidebar_tab: SidebarTab::Explorer,
            bottom_tab: BottomTab::Terminal,
            mascot_texture: None,
            frame_tracker: LatencyTracker::new(120),
            applied_theme: None,
            fonts_installed: false,
        };

        if let Some(path) = initial_path {
            if path.is_file() {
                if let Some(parent) = path.parent() {
                    app.open_workspace(parent.to_path_buf());
                }
                app.open_file_at(path, None, None);
            } else if path.is_dir() {
                app.open_workspace(path);
            }
        } else {
            app.restore_last_session();
        }
        app
    }

    fn restore_last_session(&mut self) {
        let session = StudioSession::load_default();
        if let Some(ws) = session.last_workspace {
            let ws_path = PathBuf::from(&ws);
            if ws_path.is_dir() {
                self.open_workspace(ws_path);
            }
        }
        for file in session.open_files {
            let p = PathBuf::from(&file.path);
            if p.is_file() {
                self.open_file_at(p, Some(file.line), Some(file.col));
            }
        }
        if let Some(active) = session.active_tab
            && active < self.tabs.len()
        {
            self.active_tab = Some(active);
        }
    }

    fn save_session(&self) {
        let open_files = self
            .tabs
            .iter()
            .filter_map(|t| {
                let path = t.editor.file_path()?;
                let pt = t.editor.cursor_point();
                Some(OpenFileSession {
                    path: path.display().to_string(),
                    line: pt.line,
                    col: pt.col,
                })
            })
            .collect();
        let session = StudioSession {
            last_workspace: self
                .workspace_tree
                .as_ref()
                .map(|t| t.root().display().to_string()),
            open_files,
            active_tab: self.active_tab,
        };
        let _ = session.save_default();
    }

    pub fn open_workspace(&mut self, root: PathBuf) {
        self.stop_lsp();
        for term in &self.terminals {
            term.session.cancel();
        }
        self.palette_state.invalidate_file_cache();
        match LazyFileTree::open(root) {
            Ok(tree) => {
                self.workspace_frameworks = detect_workspace_frameworks(tree.root());
                self.workspace_tasks = discover_workspace_tasks(tree.root());
                self.debug_state.refresh_configs(tree.root(), None);
                self.git_state.refresh(tree.root());
                self.http_state.refresh_workspace(tree.root());
                self.dev_suite.refresh_workspace_metadata(tree.root());
                self.settings.push_recent_workspace(tree.root());
                if let Some(cfg_path) = default_settings_path() {
                    let _ = self.settings.save_atomic(&cfg_path);
                }
                let fw_summary = if self.workspace_frameworks.is_empty() {
                    String::new()
                } else {
                    let names: Vec<&str> = self
                        .workspace_frameworks
                        .iter()
                        .take(4)
                        .map(|f| f.display_name())
                        .collect();
                    format!(" ({})", names.join(", "))
                };
                self.workspace_tree = Some(tree);
                self.save_session();
                self.status_notice = Some(format!("Workspace aberto em modo lazy{fw_summary}."));
            }
            Err(err) => {
                self.status_notice = Some(format!("Erro ao abrir workspace: {err}"));
            }
        }
    }

    pub fn spawn_folder_picker(&mut self, _ctx: egui::Context) {
        let start_dir = self
            .workspace_tree
            .as_ref()
            .map(|t| t.root().to_path_buf())
            .or_else(|| {
                self.settings
                    .recent_workspaces
                    .first()
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir())
            });
        let mut dialog = rfd::FileDialog::new().set_title("Selecionar Pasta do Projeto — CreatingJ Studio");
        if let Some(dir) = start_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(folder) = dialog.pick_folder() {
            self.open_workspace(folder);
        }
    }

    pub fn spawn_file_picker(&mut self, _ctx: egui::Context) {
        let start_dir = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf());
        let mut dialog = rfd::FileDialog::new().set_title("Selecionar Arquivo — CreatingJ Studio");
        if let Some(dir) = start_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(file) = dialog.pick_file() {
            if self.workspace_tree.is_none()
                && let Some(parent) = file.parent()
            {
                self.open_workspace(parent.to_path_buf());
            }
            self.open_file_at(file, None, None);
        }
    }

    pub fn spawn_save_as_picker(&mut self, _ctx: egui::Context) {
        let Some(idx) = self.active_tab else {
            return;
        };
        let start_dir = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf());
        let suggested = self
            .tabs
            .get(idx)
            .map_or_else(|| "novo.txt".to_owned(), |t| t.editor.title());
        let mut dialog = rfd::FileDialog::new()
            .set_title("Salvar Como — CreatingJ Studio")
            .set_file_name(suggested);
        if let Some(dir) = start_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file()
            && let Some(tab) = self.tabs.get_mut(idx)
        {
            match tab.save_as_path(&path) {
                Ok(()) => {
                    if let Some(ws) = &mut self.workspace_tree {
                        let _ = ws.refresh();
                        let root = ws.root().to_path_buf();
                        tab.refresh_git_meta(Some(&root));
                        self.git_state.refresh(&root);
                    }
                    self.save_session();
                    self.status_notice = Some(format!("Salvo em {}.", path.display()));
                }
                Err(err) => {
                    self.status_notice = Some(format!("Erro ao salvar: {err}"));
                }
            }
        }
    }

    fn collect_breakpoints(&self) -> Vec<BreakpointItem> {
        let mut list = Vec::new();
        for tab in &self.tabs {
            if tab.breakpoints.is_empty() {
                continue;
            }
            let path = tab
                .editor
                .file_path()
                .map_or_else(|| PathBuf::from(tab.editor.title()), Path::to_path_buf);
            let display_name = tab.editor.title();
            for &line in &tab.breakpoints {
                list.push(BreakpointItem {
                    path: path.clone(),
                    display_name: display_name.clone(),
                    line,
                });
            }
        }
        list
    }

    fn start_active_run(&mut self, ctx: egui::Context) {
        if let Some(cfg) = self.debug_state.active_config().cloned() {
            self.run_workspace_task(&cfg.run_command, ctx);
        } else {
            self.status_notice =
                Some("Abra um projeto para detectar configuração de execução.".to_owned());
        }
    }

    fn start_active_debug(&mut self, ctx: egui::Context) {
        let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.status_notice = Some("Abra um workspace antes de iniciar o Debug.".to_owned());
            return;
        };
        if let Some(tab) = self.active_tab.and_then(|i| self.tabs.get(i)) {
            let active = tab.editor.file_path().map(|p| (p, tab.language));
            self.debug_state.refresh_configs(&root, active);
        }
        let Some(cfg) = self.debug_state.active_config().cloned() else {
            self.status_notice =
                Some("Nenhum alvo de Debug detectado para este projeto.".to_owned());
            return;
        };
        let bps = self.collect_breakpoints();
        self.settings.show_bottom_panel = true;
        self.bottom_tab = BottomTab::Debug;
        if let Err(err) = self.debug_state.start_debug(&root, &cfg.debug_command, &bps, ctx) {
            self.status_notice = Some(err);
        } else {
            self.status_notice = Some(format!("Debug iniciado: {}", cfg.name));
        }
    }

    fn poll_dialog_and_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in dropped {
            if path.is_dir() {
                self.open_workspace(path);
            } else if path.is_file() {
                if self.workspace_tree.is_none()
                    && let Some(parent) = path.parent()
                {
                    self.open_workspace(parent.to_path_buf());
                }
                self.open_file_at(path, None, None);
            }
        }
    }

    pub fn open_file_at(&mut self, path: PathBuf, line: Option<usize>, col: Option<usize>) {
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.editor.file_path() == Some(path.as_path()))
        {
            self.active_tab = Some(idx);
            if let Some(l) = line {
                self.tabs[idx].editor.set_cursor_point(
                    Point {
                        line: l,
                        col: col.unwrap_or(0),
                    },
                    false,
                );
            }
            return;
        }

        match TextEditor::open_file(path) {
            Ok(mut editor) => {
                if let Some(l) = line {
                    editor.set_cursor_point(
                        Point {
                            line: l,
                            col: col.unwrap_or(0),
                        },
                        false,
                    );
                }
                let mut tab = OpenTab::from_editor(editor);
                if let Some(ws) = &self.workspace_tree {
                    tab.refresh_git_meta(Some(ws.root()));
                }
                self.tabs.push(tab);
                let new_idx = self.tabs.len() - 1;
                if self.split_enabled && self.secondary_tab.is_none() && self.active_tab.is_some() {
                    self.secondary_tab = self.active_tab;
                }
                self.active_tab = Some(new_idx);
                self.save_session();
                self.status_notice = None;
            }
            Err(err) => {
                self.status_notice = Some(format!("Erro ao abrir arquivo: {err}"));
            }
        }
    }

    pub fn stop_lsp(&mut self) {
        if let Some(client) = self.lsp_client.take() {
            client.shutdown();
        }
        self.lsp_label = None;
    }

    pub fn start_lsp_for_active(&mut self) {
        let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.status_notice =
                Some("Abra um workspace antes de iniciar um servidor LSP.".to_owned());
            return;
        };
        let lang = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map_or(LanguageId::Rust, |t| t.language);
        let Some(spec) = default_server_for_language(lang) else {
            self.status_notice = Some(format!(
                "Nenhum servidor LSP padrão configurado para {}.",
                lang.display_name()
            ));
            return;
        };

        self.stop_lsp();
        match LspClient::spawn(&spec, &root) {
            Ok(client) => {
                if let Err(err) = client.initialize(&root, std::time::Duration::from_secs(4)) {
                    client.shutdown();
                    self.status_notice =
                        Some(format!("Falha no handshake LSP ({}): {err}", spec.program));
                    return;
                }
                if let Some(tab) = self.active_tab.and_then(|i| self.tabs.get(i))
                    && let Some(path) = tab.editor.file_path()
                {
                    let _ = client.did_open(
                        path,
                        spec.language_id,
                        1,
                        &tab.editor.buffer().to_lf_string(),
                    );
                }
                self.lsp_label = Some(spec.program.clone());
                self.lsp_client = Some(client);
                self.status_notice = Some(format!("LSP {} conectado sob demanda.", spec.program));
            }
            Err(err) => {
                self.status_notice = Some(format!(
                    "Não foi possível iniciar '{}' no PATH: {err}",
                    spec.program
                ));
            }
        }
    }

    pub fn open_new_scratch_editor(&mut self) {
        let sample = "// CreatingJ Studio — Editor Rope Virtualizado + Cache Zero-CPU\n// Não existe limite para sua imaginação.\n\n#[derive(Debug)]\nstruct Projeto {\n    nome: String,\n    ativo: bool,\n}\n\nfn main() {\n    let studio = Projeto {\n        nome: \"CreatingJ\".to_owned(),\n        ativo: true,\n    };\n    println!(\"{studio:?}\");\n}\n";
        self.tabs.push(OpenTab::from_editor_with_language(
            TextEditor::from_text(sample, None),
            LanguageId::Rust,
        ));
        let idx = self.tabs.len() - 1;
        if self.split_enabled && self.secondary_tab.is_none() && self.active_tab.is_some() {
            self.secondary_tab = self.active_tab;
        }
        self.active_tab = Some(idx);
        self.status_notice = Some("Novo buffer Rust aberto.".to_owned());
    }

    fn add_terminal_tab(&mut self) {
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        self.terminals.push(TerminalTab {
            id,
            title: format!("Terminal {id}"),
            session: TerminalSession::new(),
            input: String::new(),
        });
        self.active_terminal = self.terminals.len() - 1;
        self.settings.show_bottom_panel = true;
        self.bottom_tab = BottomTab::Terminal;
    }

    fn close_terminal_tab(&mut self, idx: usize) {
        if self.terminals.len() <= 1 || idx >= self.terminals.len() {
            return;
        }
        self.terminals[idx].session.cancel();
        self.terminals.remove(idx);
        if self.active_terminal >= self.terminals.len() {
            self.active_terminal = self.terminals.len() - 1;
        }
    }

    fn toggle_zen_mode(&mut self) {
        if self.zen_mode {
            self.zen_mode = false;
            self.settings.show_sidebar = self.pre_zen_docks.0;
            self.settings.show_bottom_panel = self.pre_zen_docks.1;
            self.settings.show_ai_panel = self.pre_zen_docks.2;
            self.status_notice = Some("Modo Foco (Zen) desativado.".to_owned());
        } else {
            self.pre_zen_docks = (
                self.settings.show_sidebar,
                self.settings.show_bottom_panel,
                self.settings.show_ai_panel,
            );
            self.zen_mode = true;
            self.settings.show_sidebar = false;
            self.settings.show_bottom_panel = false;
            self.settings.show_ai_panel = false;
            self.status_notice = Some("Modo Foco (Zen) ativado — pressione F11 para sair.".to_owned());
        }
    }

    fn format_active_file(&mut self) {
        let ws_root = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf());
        let Some(idx) = self.active_tab else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(idx) else {
            return;
        };
        let Some(path) = tab.editor.file_path().map(Path::to_path_buf) else {
            self.status_notice = Some("Salve o arquivo antes de formatar.".to_owned());
            return;
        };
        if tab.editor.is_dirty() && tab.try_save_checked(false).is_err() {
            return;
        }
        match format_file_on_demand(&path, tab.language, ws_root.as_deref()) {
            Ok(msg) => {
                let _ = tab.reload_from_disk();
                if let Some(root) = ws_root.as_deref() {
                    tab.refresh_git_meta(Some(root));
                }
                self.status_notice = Some(msg);
            }
            Err(err) => {
                self.status_notice = Some(err);
            }
        }
    }

    fn ask_ai_to_explain_error(&mut self, error_text: &str, ctx: egui::Context) {
        let safe_err = redact_secrets(error_text);
        let prompt = format!(
            "Analise o erro abaixo, explique a causa raiz em português do Brasil e proponha a correção exata:\n\n```\n{safe_err}\n```"
        );
        self.send_prompt_to_ai(prompt, "Erro enviado para a CreatingJ IA.", ctx);
    }

    fn send_prompt_to_ai(&mut self, prompt: String, sent_notice: &str, ctx: egui::Context) {
        self.settings.show_ai_panel = true;
        self.right_tab = RightPanelTab::Chat;
        if self.ai_state.user.is_some() {
            let active_tab = self.active_tab.and_then(|i| self.tabs.get(i));
            let context_payload = build_editor_context_preview(
                active_tab,
                self.settings.platform.max_context_bytes,
            )
            .ok()
            .flatten()
            .map(|p| p.payload);
            self.ai_state.prompt_input = prompt;
            self.ai_state
                .trigger_send(&self.settings.platform, context_payload, ctx);
            self.status_notice = Some(sent_notice.to_owned());
        } else {
            self.ai_state.prompt_input = prompt;
            self.status_notice = Some(
                "Prompt preparado! Entre na sua conta CreatingJ no painel à direita para enviar."
                    .to_owned(),
            );
        }
    }

    fn reload_or_open_file(&mut self, path: &Path) {
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.editor.file_path() == Some(path))
            && let Ok(editor) = TextEditor::open_file(path.to_path_buf())
        {
            let mut tab = OpenTab::from_editor(editor);
            if let Some(ws) = &self.workspace_tree {
                tab.refresh_git_meta(Some(ws.root()));
            }
            self.tabs[idx] = tab;
            self.active_tab = Some(idx);
            self.status_notice = Some(format!("Fix aplicado e recarregado: {}", path.display()));
            return;
        }
        self.open_file_at(path.to_path_buf(), None, None);
        self.status_notice = Some(format!("Fix aplicado em: {}", path.display()));
    }

    fn trigger_ai_code_review(&mut self, ctx: egui::Context) {
        let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.status_notice =
                Some("Abra um repositório Git para rodar o AI Code Review.".to_owned());
            return;
        };
        if let Some(session) = self.ai_state.session.clone() {
            let use_origin = self
                .git_state
                .summary
                .as_ref()
                .and_then(|s| s.origin.parent_branch.as_ref())
                .is_some();
            let msg = self.git_state.trigger_ai_diff_review(
                &root,
                self.ai_state.selected_project_id.clone(),
                use_origin,
                &self.settings.platform,
                &session,
                ctx,
            );
            self.settings.show_sidebar = true;
            self.sidebar_tab = SidebarTab::Git;
            self.status_notice = Some(msg);
            return;
        }
        let branch = self
            .git_state
            .summary
            .as_ref()
            .map_or_else(|| "HEAD".to_owned(), |s| s.branch.clone());
        let origin = self
            .git_state
            .summary
            .as_ref()
            .and_then(|s| s.origin.parent_branch.clone());
        let target_ref = origin.as_deref().unwrap_or("HEAD");
        let diff_raw = creatingj_git_client::diff_against_branch(&root, target_ref)
            .unwrap_or_default();
        if diff_raw.trim().is_empty() {
            self.status_notice =
                Some("Nenhuma alteração no diff para revisar neste momento.".to_owned());
            return;
        }
        let safe_diff = redact_secrets(&diff_raw);
        let prompt = build_review_prompt_helper(&branch, origin.as_deref(), &safe_diff);
        self.send_prompt_to_ai(prompt, "Diff enviado para AI Code Review!", ctx);
    }

    fn handle_dev_suite_action(&mut self, action: DevSuiteAction, ctx: egui::Context) {
        match action {
            DevSuiteAction::Notice(msg) => self.status_notice = Some(msg),
            DevSuiteAction::OpenFileAtLine(path, line) => {
                self.dev_suite.workbench_open = false;
                self.http_state.workbench_open = false;
                self.open_file_at(path, Some(line.saturating_sub(1)), Some(0));
            }
            DevSuiteAction::SendAiPrompt(prompt) => {
                self.send_prompt_to_ai(prompt, "Solicitação enviada para a CreatingJ IA.", ctx);
            }
            DevSuiteAction::RefreshGit => {
                if let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) {
                    self.git_state.refresh(&root);
                }
                self.status_notice = Some("PR carregado e status Git atualizado!".to_owned());
            }
            DevSuiteAction::TriggerAiCodeReview => self.trigger_ai_code_review(ctx),
            DevSuiteAction::ScanCodeRoutesToApiClient => {
                if let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) {
                    let msg = self.http_state.import_routes_from_workspace(&root);
                    self.settings.show_sidebar = true;
                    self.sidebar_tab = SidebarTab::HttpClient;
                    self.dev_suite.workbench_open = false;
                    self.http_state.workbench_open = true;
                    self.status_notice = Some(msg);
                } else {
                    self.status_notice =
                        Some("Abra um workspace para escanear as rotas do código.".to_owned());
                }
            }
            DevSuiteAction::SetEvidenceOutputDir(dir) => {
                self.settings.evidence_output_dir = dir.display().to_string();
                self.persist_settings();
                self.status_notice = Some(format!(
                    "Pasta de evidências (PDF) salva nas Configurações: {}",
                    dir.display()
                ));
            }
        }
    }

    fn run_workspace_task(&mut self, command: &str, ctx: egui::Context) {
        let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.status_notice = Some("Abra um workspace antes de executar uma tarefa.".to_owned());
            return;
        };
        self.settings.show_bottom_panel = true;
        self.bottom_tab = BottomTab::Terminal;
        let idx = self.active_terminal.min(self.terminals.len().saturating_sub(1));
        match self.terminals[idx].session.run_command(
            &root,
            &root,
            command,
            creatingj_terminal::TerminalOrigin::UserManual,
            move || ctx.request_repaint(),
        ) {
            Ok(()) => self.status_notice = Some(format!("Executando: {command}")),
            Err(err) => self.status_notice = Some(format!("Erro ao executar tarefa: {err}")),
        }
    }

    fn persist_settings(&mut self) {
        if let Some(path) = default_settings_path() {
            match self.settings.save_atomic(&path) {
                Ok(()) => {
                    self.status_notice =
                        Some("Configurações salvas em studio-settings.json.".to_owned());
                }
                Err(err) => {
                    self.status_notice = Some(format!("Erro ao salvar configurações: {err}"));
                }
            }
        }
    }

    fn apply_layout_mode(&mut self, mode: WorkspaceLayoutMode) {
        self.settings.layout_mode = mode;
        match mode {
            WorkspaceLayoutMode::Editor => {
                self.settings.show_sidebar = true;
                self.settings.show_ai_panel = false;
                self.settings.show_bottom_panel = false;
                self.status_notice = Some("Layout: Modo Editor (foco em código).".to_owned());
            }
            WorkspaceLayoutMode::Agent => {
                self.settings.show_sidebar = true;
                self.settings.show_ai_panel = true;
                self.settings.show_bottom_panel = true;
                self.right_tab = RightPanelTab::Agent;
                self.status_notice = Some("Layout: Modo Agente (IA + Terminal).".to_owned());
            }
        }
    }

    fn toggle_split_view(&mut self) {
        if self.split_enabled {
            self.split_enabled = false;
            self.secondary_tab = None;
            self.status_notice = Some("Split view desativado.".to_owned());
            return;
        }
        if self.tabs.len() < 2 {
            self.status_notice =
                Some("Abra pelo menos 2 arquivos para usar o Split View (Ctrl+\\).".to_owned());
            return;
        }
        let active = self.active_tab.unwrap_or(0);
        let other = (0..self.tabs.len()).find(|&i| i != active);
        self.secondary_tab = other;
        self.split_enabled = true;
        self.status_notice = Some("Split view ativado lado a lado.".to_owned());
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab = None;
            self.secondary_tab = None;
            self.split_enabled = false;
            return;
        }
        if let Some(a) = self.active_tab {
            self.active_tab = Some(a.min(self.tabs.len() - 1));
        }
        if let Some(s) = self.secondary_tab {
            if self.tabs.len() < 2 {
                self.secondary_tab = None;
                self.split_enabled = false;
            } else if s == idx || s >= self.tabs.len() {
                let active = self.active_tab.unwrap_or(0);
                self.secondary_tab = (0..self.tabs.len()).find(|&i| i != active);
            } else if s > idx {
                self.secondary_tab = Some(s - 1);
            }
        }
        self.save_session();
    }

    fn jump_active_to_line(&mut self, line: usize) {
        if let Some(idx) = self.active_tab
            && let Some(tab) = self.tabs.get_mut(idx)
        {
            let clamped = line.min(tab.editor.len_lines().saturating_sub(1));
            tab.editor
                .set_cursor_point(Point { line: clamped, col: 0 }, false);
            self.status_notice = Some(format!("Cursor movido para linha {}.", clamped + 1));
        }
    }

    fn ensure_theme(&mut self, ctx: &egui::Context) {
        if !self.fonts_installed {
            install_system_fonts(ctx);
            self.fonts_installed = true;
        }
        if self.applied_theme == Some(self.settings.theme) {
            return;
        }
        apply_ide_theme(ctx, self.settings.theme);
        self.applied_theme = Some(self.settings.theme);
    }

    fn ensure_mascot_texture(&mut self, ctx: &egui::Context) {
        if self.mascot_texture.is_some() {
            return;
        }
        if let Ok(decoded) = decode_mascot_png() {
            let color_image =
                ColorImage::from_rgba_unmultiplied([decoded.width, decoded.height], &decoded.rgba);
            let handle = ctx.load_texture("creatingj-mascot", color_image, TextureOptions::LINEAR);
            self.mascot_texture = Some(handle);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut open_modal: Option<ModalKind> = None;
        let mut close_overlays = false;
        let mut action: Option<PaletteAction> = None;

        ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            if i.key_pressed(egui::Key::Escape) {
                close_overlays = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::P) {
                open_modal = Some(ModalKind::CommandPalette);
            } else if cmd && i.key_pressed(egui::Key::P) {
                open_modal = Some(ModalKind::QuickOpen);
            }
            if cmd && shift && i.key_pressed(egui::Key::O) {
                open_modal = Some(ModalKind::SymbolOutline);
            } else if cmd && i.key_pressed(egui::Key::O) {
                action = Some(PaletteAction::PickFolder);
            }
            if cmd && shift && i.key_pressed(egui::Key::B) {
                open_modal = Some(ModalKind::TasksRunner);
            } else if cmd && i.key_pressed(egui::Key::B) {
                action = Some(PaletteAction::ToggleSidebar);
            }
            if cmd && i.key_pressed(egui::Key::E) {
                open_modal = Some(ModalKind::TabSwitcher);
            }
            if cmd && i.key_pressed(egui::Key::G) {
                open_modal = Some(ModalKind::GoToLine);
            }
            if cmd && i.key_pressed(egui::Key::Comma) {
                open_modal = Some(ModalKind::Settings);
            }
            if cmd && shift && i.key_pressed(egui::Key::H) {
                action = Some(PaletteAction::OpenGlobalReplace);
            } else if cmd && i.key_pressed(egui::Key::H) {
                action = Some(PaletteAction::ToggleReplaceBar);
            } else if cmd && i.key_pressed(egui::Key::F) {
                action = Some(PaletteAction::ToggleFindBar);
            }
            if cmd && !shift && i.key_pressed(egui::Key::K) {
                action = Some(PaletteAction::OpenInlineAi);
            }
            if cmd && !shift && i.key_pressed(egui::Key::Space) {
                action = Some(PaletteAction::LspComplete);
            }
            if cmd && !shift && i.key_pressed(egui::Key::I) {
                action = Some(PaletteAction::LspHover);
            }
            if i.key_pressed(egui::Key::F11) {
                action = Some(PaletteAction::ToggleZenMode);
            }
            if i.modifiers.alt && shift && i.key_pressed(egui::Key::F) {
                action = Some(PaletteAction::FormatActiveFile);
            }
            if i.key_pressed(egui::Key::F12) {
                action = Some(PaletteAction::LspGotoDefinition);
            }
            if cmd && shift && i.key_pressed(egui::Key::V) {
                action = Some(PaletteAction::ToggleMarkdownPreview);
            }
            if cmd && i.key_pressed(egui::Key::Backslash) {
                action = Some(PaletteAction::ToggleSplitView);
            }
            if cmd && i.key_pressed(egui::Key::N) {
                action = Some(PaletteAction::NewFile);
            }
            if cmd && i.key_pressed(egui::Key::W) {
                action = Some(PaletteAction::CloseActiveTab);
            }
            if cmd && i.key_pressed(egui::Key::Tab) {
                action = Some(PaletteAction::NextTab);
            }
            if cmd && i.key_pressed(egui::Key::J) {
                action = Some(PaletteAction::ToggleBottomPanel);
            }
            if cmd && i.key_pressed(egui::Key::L) {
                action = Some(PaletteAction::ToggleAiPanel);
            }
            if cmd && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)) {
                action = Some(PaletteAction::ZoomIn);
            }
            if cmd && i.key_pressed(egui::Key::Minus) {
                action = Some(PaletteAction::ZoomOut);
            }
            if shift && i.key_pressed(egui::Key::F5) {
                self.debug_state.stop();
            }
        });

        let f5_pressed = ctx.input(|i| !i.modifiers.shift && i.key_pressed(egui::Key::F5));
        if f5_pressed {
            if self.debug_state.is_running() {
                let cmd_str = self
                    .debug_state
                    .active_config()
                    .map_or("c", |c| c.debugger_kind.continue_cmd());
                let _ = self.debug_state.send_input(cmd_str);
            } else {
                self.start_active_debug(ctx.clone());
            }
        }

        if close_overlays {
            if self.palette_state.kind != ModalKind::None {
                self.palette_state.close();
            } else if self.inline_ai.open {
                self.inline_ai.close();
            } else if self.lsp_popup.is_open() {
                self.lsp_popup.clear();
            } else if self.sbs_diff.is_some() {
                self.sbs_diff = None;
            } else if self.buffer_find.open {
                self.buffer_find.close_bar();
            }
        }
        if let Some(kind) = open_modal {
            if self.palette_state.kind == kind {
                self.palette_state.close();
            } else {
                self.palette_state.open(kind, &self.settings);
            }
        }
        if let Some(act) = action {
            self.dispatch_palette_action(act, ctx);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn dispatch_palette_action(&mut self, action: PaletteAction, ctx: &egui::Context) {
        match action {
            PaletteAction::PickFolder => self.spawn_folder_picker(ctx.clone()),
            PaletteAction::PickFile => self.spawn_file_picker(ctx.clone()),
            PaletteAction::SaveAs => self.spawn_save_as_picker(ctx.clone()),
            PaletteAction::OpenFile { path, line } => self.open_file_at(path, line, None),
            PaletteAction::JumpToLine(line) => self.jump_active_to_line(line),
            PaletteAction::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab = Some(idx);
                }
            }
            PaletteAction::SetActiveLanguage(lang) => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    tab.set_language(lang);
                    self.status_notice =
                        Some(format!("Linguagem alterada para {}.", lang.display_name()));
                }
            }
            PaletteAction::RunTask(cmd) => self.run_workspace_task(&cmd, ctx.clone()),
            PaletteAction::NewFile => self.open_new_scratch_editor(),
            PaletteAction::SaveActive => {
                let mut need_save_as = false;
                let mut saved_ok = false;
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    match tab.try_save_checked(false) {
                        Ok(SaveOutcome::Saved) => {
                            saved_ok = true;
                            if let Some(ws) = &self.workspace_tree {
                                tab.refresh_git_meta(Some(ws.root()));
                            }
                            self.status_notice = Some("Arquivo salvo com segurança.".to_owned());
                        }
                        Ok(SaveOutcome::ExternalConflict) => {
                            self.status_notice =
                                Some("Conflito externo detectado no arquivo.".to_owned());
                        }
                        Ok(SaveOutcome::NoPath) => need_save_as = true,
                        Err(err) => {
                            self.status_notice = Some(format!("Erro ao salvar: {err}"));
                        }
                    }
                }
                if saved_ok {
                    if self.settings.editor.format_on_save {
                        self.format_active_file();
                    }
                    if let Some(ws) = &self.workspace_tree {
                        self.git_state.refresh(ws.root());
                    }
                    self.save_session();
                }
                if need_save_as {
                    self.spawn_save_as_picker(ctx.clone());
                }
            }
            PaletteAction::CloseActiveTab => {
                if let Some(idx) = self.active_tab {
                    self.close_tab(idx);
                }
            }
            PaletteAction::NextTab => {
                if let Some(idx) = self.active_tab
                    && !self.tabs.is_empty()
                {
                    self.active_tab = Some((idx + 1) % self.tabs.len());
                }
            }
            PaletteAction::ToggleFindBar => {
                if self.buffer_find.open && !self.buffer_find.show_replace {
                    self.buffer_find.close_bar();
                } else {
                    let seed = self
                        .active_tab
                        .and_then(|i| self.tabs.get(i))
                        .map(|t| t.editor.selected_text());
                    self.buffer_find.open_bar(seed, false);
                }
            }
            PaletteAction::ToggleReplaceBar => {
                let seed = self
                    .active_tab
                    .and_then(|i| self.tabs.get(i))
                    .map(|t| t.editor.selected_text());
                self.buffer_find.open_bar(seed, true);
            }
            PaletteAction::ToggleSplitView => self.toggle_split_view(),
            PaletteAction::ToggleMarkdownPreview => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    tab.markdown_preview = !tab.markdown_preview;
                }
            }
            PaletteAction::ToggleLineEnding => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    let next = tab.editor.toggle_line_ending();
                    self.status_notice =
                        Some(format!("Quebra de linha alterada para {}.", next.as_label()));
                }
            }
            PaletteAction::ToggleComment => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    let prefix = tab.language.line_comment_prefix();
                    tab.editor.toggle_line_comment(prefix);
                }
            }
            PaletteAction::DuplicateLine => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    tab.editor.duplicate_current_line();
                }
            }
            PaletteAction::DeleteLine => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    tab.editor.delete_current_line();
                }
            }
            PaletteAction::ToggleBookmark => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    let added = tab.toggle_bookmark_at_cursor();
                    self.status_notice = Some(if added {
                        "Marcador adicionado na linha.".to_owned()
                    } else {
                        "Marcador removido.".to_owned()
                    });
                }
            }
            PaletteAction::NextBookmark => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                    && let Some(line) = tab.jump_next_bookmark()
                {
                    self.status_notice = Some(format!("Marcador: linha {}.", line + 1));
                }
            }
            PaletteAction::ToggleSidebar => {
                self.settings.show_sidebar = !self.settings.show_sidebar;
            }
            PaletteAction::ToggleBottomPanel => {
                self.settings.show_bottom_panel = !self.settings.show_bottom_panel;
            }
            PaletteAction::ToggleAiPanel => {
                self.settings.show_ai_panel = !self.settings.show_ai_panel;
            }
            PaletteAction::CycleTheme => {
                self.settings.theme = self.settings.theme.toggled();
                self.status_notice =
                    Some(format!("Tema: {}", self.settings.theme.display_name()));
            }
            PaletteAction::SetLayoutMode(mode) => self.apply_layout_mode(mode),
            PaletteAction::ZoomIn => {
                self.settings.editor.font_size = (self.settings.editor.font_size + 1.0).min(22.0);
            }
            PaletteAction::ZoomOut => {
                self.settings.editor.font_size = (self.settings.editor.font_size - 1.0).max(10.0);
            }
            PaletteAction::ToggleLsp => {
                if self.lsp_client.is_some() {
                    self.stop_lsp();
                    self.status_notice = Some("Servidor LSP encerrado.".to_owned());
                } else {
                    self.start_lsp_for_active();
                }
            }
            PaletteAction::OpenLanguagePicker => {
                self.palette_state
                    .open(ModalKind::LanguagePicker, &self.settings);
            }
            PaletteAction::OpenTasksRunner => {
                self.palette_state
                    .open(ModalKind::TasksRunner, &self.settings);
            }
            PaletteAction::OpenTabSwitcher => {
                self.palette_state
                    .open(ModalKind::TabSwitcher, &self.settings);
            }
            PaletteAction::OpenSettings => {
                self.palette_state.open(ModalKind::Settings, &self.settings);
            }
            PaletteAction::SaveSettings => self.persist_settings(),
            PaletteAction::FocusSidebarExplorer => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Explorer;
            }
            PaletteAction::FocusSidebarSearch => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Search;
            }
            PaletteAction::FocusSidebarGit => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Git;
            }
            PaletteAction::FocusSidebarOutline => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Outline;
            }
            PaletteAction::FocusSidebarHttp => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::HttpClient;
                self.dev_suite.workbench_open = false;
                self.http_state.workbench_open = true;
            }
            PaletteAction::FocusDatabase => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Database;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::Database;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusDockerPorts => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::DockerPorts;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusDevTools => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::DevTools;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusEnvQuality => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                if let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) {
                    self.dev_suite.refresh_workspace_metadata(&root);
                }
                self.dev_suite.section = DevSuiteSection::EnvQuality;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusRenameSymbol => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::ProE2e;
                self.dev_suite.pro_tab = ProSubTab::Rename;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusGitHubPrs => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::ProE2e;
                self.dev_suite.pro_tab = ProSubTab::GitHub;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusE2eRunner => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::ProE2e;
                self.dev_suite.pro_tab = ProSubTab::E2e;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::ScanCodeRoutesToApiClient => {
                self.handle_dev_suite_action(
                    DevSuiteAction::ScanCodeRoutesToApiClient,
                    ctx.clone(),
                );
            }
            PaletteAction::FocusLogAnalyzer => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::LogAnalyzer;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusArchMap => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::ArchMap;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::FocusUpdater => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::DevSuite;
                self.http_state.workbench_open = false;
                self.dev_suite.section = DevSuiteSection::Updater;
                self.dev_suite.workbench_open = true;
            }
            PaletteAction::TriggerAiCodeReview => {
                self.trigger_ai_code_review(ctx.clone());
            }
            PaletteAction::TriggerEduOnboardingGuide => {
                if let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) {
                    let fw_names: Vec<String> = self
                        .workspace_frameworks
                        .iter()
                        .map(|f| f.display_name().to_owned())
                        .collect();
                    self.settings.show_ai_panel = true;
                    self.right_tab = RightPanelTab::Chat;
                    self.ai_state.trigger_edu_onboarding_guide(
                        &self.settings.platform,
                        root,
                        fw_names,
                        ctx.clone(),
                    );
                } else {
                    self.status_notice =
                        Some("Abra um workspace (Ctrl+O) para gerar o Guia de Onboarding EDU.".to_owned());
                }
            }
            PaletteAction::OpenInlineAi => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    let mut snippet = tab.editor.selected_text();
                    if snippet.is_empty() {
                        let line = tab.editor.cursor_point().line;
                        let line_text = tab.editor.buffer().line_text_without_newline(line);
                        let line_len = line_text.chars().count();
                        tab.editor.set_cursor_point(Point { line, col: 0 }, false);
                        tab.editor
                            .set_cursor_point(Point { line, col: line_len }, true);
                        snippet = line_text;
                    }
                    self.inline_ai
                        .open_for_snippet(snippet, tab.language.display_name());
                } else {
                    self.status_notice =
                        Some("Abra um arquivo para usar o Inline IA (Ctrl+K).".to_owned());
                }
            }
            PaletteAction::OpenGlobalReplace => {
                self.settings.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Search;
                self.search.show_replace = true;
            }
            PaletteAction::LspComplete => self.trigger_lsp_complete(),
            PaletteAction::LspHover => self.trigger_lsp_hover(),
            PaletteAction::LspGotoDefinition => self.trigger_lsp_goto_definition(),
            PaletteAction::FoldAtCursor => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    if tab.fold_at_cursor() {
                        self.status_notice = Some("Bloco recolhido (Code Folding).".to_owned());
                    } else {
                        self.status_notice =
                            Some("Nenhum bloco dobrável encontrado nesta linha.".to_owned());
                    }
                }
            }
            PaletteAction::UnfoldAtCursor => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    if tab.unfold_at_cursor() {
                        self.status_notice = Some("Bloco expandido.".to_owned());
                    } else {
                        self.status_notice = Some("Nenhum bloco recolhido aqui.".to_owned());
                    }
                }
            }
            PaletteAction::SelectAllOccurrences => {
                if let Some(idx) = self.active_tab
                    && let Some(tab) = self.tabs.get_mut(idx)
                {
                    let count = tab.editor.select_all_occurrences();
                    if count > 0 {
                        self.status_notice =
                            Some(format!("{count} ocorrências selecionadas (multi-cursor)."));
                    }
                }
            }
            PaletteAction::ToggleMinimap => {
                self.settings.editor.show_minimap = !self.settings.editor.show_minimap;
                self.status_notice = Some(if self.settings.editor.show_minimap {
                    "Minimapa ativado.".to_owned()
                } else {
                    "Minimapa desativado.".to_owned()
                });
            }
            PaletteAction::ToggleInlineBlame => {
                self.settings.editor.show_inline_blame = !self.settings.editor.show_inline_blame;
                self.status_notice = Some(if self.settings.editor.show_inline_blame {
                    "Git Blame inline ativado.".to_owned()
                } else {
                    "Git Blame inline desativado.".to_owned()
                });
            }
            PaletteAction::ToggleZenMode => self.toggle_zen_mode(),
            PaletteAction::FormatActiveFile => self.format_active_file(),
            PaletteAction::OpenLocalHistory => {
                if let Some(path) = self
                    .active_tab
                    .and_then(|i| self.tabs.get(i))
                    .and_then(|t| t.editor.file_path())
                    .map(Path::to_path_buf)
                {
                    self.local_history.open_for_file(&path);
                } else {
                    self.status_notice =
                        Some("Abra um arquivo salvo para ver o Histórico Local.".to_owned());
                }
            }
            PaletteAction::NewTerminalTab => self.add_terminal_tab(),
            PaletteAction::ToggleStickyScroll => {
                self.settings.editor.sticky_scroll = !self.settings.editor.sticky_scroll;
                self.status_notice = Some(if self.settings.editor.sticky_scroll {
                    "Sticky Scroll ativado.".to_owned()
                } else {
                    "Sticky Scroll desativado.".to_owned()
                });
            }
            PaletteAction::ToggleFormatOnSave => {
                self.settings.editor.format_on_save = !self.settings.editor.format_on_save;
                self.status_notice = Some(if self.settings.editor.format_on_save {
                    "Formatar ao salvar ativado.".to_owned()
                } else {
                    "Formatar ao salvar desativado.".to_owned()
                });
            }
        }
    }

    fn sync_active_doc_with_lsp(&mut self) -> Option<(PathBuf, usize, usize)> {
        let client = self.lsp_client.as_ref()?;
        let tab = self.active_tab.and_then(|i| self.tabs.get(i))?;
        let path = tab.editor.file_path()?.to_path_buf();
        let pt = tab.editor.cursor_point();
        self.lsp_doc_version += 1;
        let _ = client.did_change(
            &path,
            self.lsp_doc_version,
            &tab.editor.buffer().to_lf_string(),
        );
        Some((path, pt.line, pt.col))
    }

    fn trigger_lsp_complete(&mut self) {
        let Some((path, line, col)) = self.sync_active_doc_with_lsp() else {
            self.status_notice =
                Some("Inicie o LSP clicando em 'LSP: off' nos breadcrumbs.".to_owned());
            return;
        };
        if let Some(client) = &self.lsp_client {
            match client.completion(&path, line, col, std::time::Duration::from_millis(1200)) {
                Ok(items) if !items.is_empty() => {
                    self.lsp_popup.hover_text = None;
                    self.lsp_popup.completions = items;
                }
                Ok(_) => {
                    self.status_notice = Some("Nenhuma sugestão LSP nesta posição.".to_owned());
                }
                Err(err) => {
                    self.status_notice = Some(format!("LSP completion: {err}"));
                }
            }
        }
    }

    fn trigger_lsp_hover(&mut self) {
        let Some((path, line, col)) = self.sync_active_doc_with_lsp() else {
            self.status_notice =
                Some("Inicie o LSP clicando em 'LSP: off' nos breadcrumbs.".to_owned());
            return;
        };
        if let Some(client) = &self.lsp_client {
            match client.hover(&path, line, col, std::time::Duration::from_millis(1200)) {
                Ok(Some(text)) if !text.trim().is_empty() => {
                    self.lsp_popup.completions.clear();
                    self.lsp_popup.hover_text = Some(text);
                }
                Ok(_) => {
                    self.status_notice = Some("Sem documentação hover nesta posição.".to_owned());
                }
                Err(err) => {
                    self.status_notice = Some(format!("LSP hover: {err}"));
                }
            }
        }
    }

    fn trigger_lsp_goto_definition(&mut self) {
        let Some((path, line, col)) = self.sync_active_doc_with_lsp() else {
            self.status_notice =
                Some("Inicie o LSP clicando em 'LSP: off' nos breadcrumbs.".to_owned());
            return;
        };
        let target = self.lsp_client.as_ref().map(|client| {
            client.goto_definition(&path, line, col, std::time::Duration::from_millis(1200))
        });
        match target {
            Some(Ok(Some(loc))) => {
                if let Some(dest) = file_uri_to_path(&loc.uri) {
                    self.open_file_at(dest, Some(loc.line), Some(loc.character));
                    self.status_notice =
                        Some(format!("Definição encontrada (L{}).", loc.line + 1));
                }
            }
            Some(Ok(None)) => {
                self.status_notice = Some("Definição não encontrada pelo LSP.".to_owned());
            }
            Some(Err(err)) => {
                self.status_notice = Some(format!("LSP definition: {err}"));
            }
            None => {}
        }
    }

    #[allow(clippy::too_many_lines)]
    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let workspace_label = self
            .workspace_tree
            .as_ref()
            .and_then(|t| t.root().file_name())
            .and_then(|n| n.to_str())
            .map_or_else(|| "Abrir pasta...".to_owned(), ToOwned::to_owned);
        let branch_pill = self.git_state.summary.as_ref().map(|s| {
            let short = if let Some(parent) = &s.origin.parent_branch {
                format!("{} ← {parent}", s.branch)
            } else {
                s.branch.clone()
            };
            let hover = format!(
                "Linhagem: {}\nOrigem: {} (+{} / -{})",
                s.origin.lineage_chain.join(" → "),
                s.origin.source.label(),
                s.origin.ahead,
                s.origin.behind
            );
            (short, hover)
        });
        let ctx = ui.ctx().clone();

        egui::Panel::top("creatingj_top_bar")
            .exact_size(40.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin::symmetric(10, 5)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(tex) = &self.mascot_texture {
                        ui.image((tex.id(), Vec2::splat(18.0)));
                    }
                    if ds_project_switcher(ui, &workspace_label, palette)
                        .on_hover_text("Trocar pasta do projeto (Ctrl+O)")
                        .clicked()
                    {
                        self.spawn_folder_picker(ctx.clone());
                    }

                    if let Some((pill, hover)) = branch_pill
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new(pill)
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.accent)),
                                )
                                .fill(to_color(palette.bg_panel))
                                .stroke(Stroke::new(0.5, to_color(palette.border)))
                                .corner_radius(CornerRadius::same(5)),
                            )
                            .on_hover_text(hover)
                            .clicked()
                    {
                        self.settings.show_sidebar = true;
                        self.sidebar_tab = SidebarTab::Git;
                    }

                    if let Some(fw) = self.workspace_frameworks.first() {
                        Frame::new()
                            .fill(to_color(palette.bg_panel))
                            .stroke(Stroke::new(0.5, to_color(palette.border)))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(fw.display_name())
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                );
                            });
                    }

                    ui.add_space(6.0);
                    let search_w = (ui.available_width() - 330.0).clamp(160.0, 320.0);
                    if ds_command_pill(
                        ui,
                        "Buscar arquivos ou comandos...",
                        "Ctrl+P",
                        search_w,
                        palette,
                    )
                    .clicked()
                    {
                        self.palette_state
                            .open(ModalKind::QuickOpen, &self.settings);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if self.zen_mode
                            && ui
                                .small_button(
                                    RichText::new("Sair Zen (F11)")
                                        .small()
                                        .color(to_color(palette.accent)),
                                )
                                .clicked()
                        {
                            self.toggle_zen_mode();
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(self.settings.theme.short_label())
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Alternar tema (Obsidian / Midnight / Daylight)")
                            .clicked()
                        {
                            self.settings.theme = self.settings.theme.toggled();
                        }

                        ui.separator();

                        if ds_dock_toggle_button(
                            ui,
                            DockToggleKind::RightAi,
                            self.settings.show_ai_panel,
                            "Mostrar/ocultar painel de IA (Ctrl+L)",
                            palette,
                        )
                        .clicked()
                        {
                            self.settings.show_ai_panel = !self.settings.show_ai_panel;
                        }
                        if ds_dock_toggle_button(
                            ui,
                            DockToggleKind::BottomPanel,
                            self.settings.show_bottom_panel,
                            "Mostrar/ocultar Terminal & Debug (Ctrl+J)",
                            palette,
                        )
                        .clicked()
                        {
                            self.settings.show_bottom_panel = !self.settings.show_bottom_panel;
                        }
                        if ds_dock_toggle_button(
                            ui,
                            DockToggleKind::LeftSidebar,
                            self.settings.show_sidebar,
                            "Mostrar/ocultar Explorador (Ctrl+B)",
                            palette,
                        )
                        .clicked()
                        {
                            self.settings.show_sidebar = !self.settings.show_sidebar;
                        }

                        ui.separator();

                        if ds_debug_pill_button(ui, palette)
                            .on_hover_text("Iniciar modo Debug (F5)")
                            .clicked()
                        {
                            self.start_active_debug(ctx.clone());
                        }
                        if ds_run_pill_button(ui, palette)
                            .on_hover_text("Executar projeto no Terminal")
                            .clicked()
                        {
                            self.start_active_run(ctx.clone());
                        }
                        if !self.debug_state.configs.is_empty() {
                            let current_cfg = self
                                .debug_state
                                .active_config()
                                .map_or("Alvo", |c| c.name.as_str())
                                .to_owned();
                            egui::ComboBox::from_id_salt("creatingj_run_cfg_top")
                                .selected_text(RichText::new(current_cfg).small())
                                .width(118.0)
                                .show_ui(ui, |ui| {
                                    for (i, cfg) in self.debug_state.configs.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut self.debug_state.selected_config,
                                            i,
                                            &cfg.name,
                                        );
                                    }
                                });
                        }
                    });
                });
            });
    }

    #[allow(clippy::too_many_lines)]
    fn render_tool_rail(&mut self, ui: &mut egui::Ui) {
        if self.zen_mode {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::left("creatingj_tool_rail")
            .exact_size(44.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin::symmetric(4, 6)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (tab, icon, tip) in [
                        (SidebarTab::Explorer, RailIcon::Explorer, "Explorador de Arquivos (Ctrl+B)"),
                        (SidebarTab::Outline, RailIcon::Outline, "Outline de Símbolos (Ctrl+Shift+O)"),
                        (SidebarTab::Search, RailIcon::Search, "Busca & Substituição Global (Ctrl+Shift+H)"),
                        (SidebarTab::Git, RailIcon::Git, "Git, Commits & Linhagem de Branch"),
                        (SidebarTab::HttpClient, RailIcon::HttpClient, "API Client — HTTP, OpenAPI, WebSocket & SSE"),
                        (SidebarTab::Database, RailIcon::Database, "Banco de Dados — PostgreSQL, SQLite, Redis e MySQL"),
                        (SidebarTab::DevSuite, RailIcon::DevSuite, "Dev Suite — Docker, Portas, DevTools, .env, Rename, GitHub PRs e E2E"),
                    ] {
                        let active = self.settings.show_sidebar && self.sidebar_tab == tab;
                        if ds_rail_button(ui, icon, active, tip, palette).clicked() {
                            if active {
                                self.settings.show_sidebar = false;
                            } else {
                                self.settings.show_sidebar = true;
                                self.sidebar_tab = tab;
                                if tab == SidebarTab::HttpClient {
                                    self.dev_suite.workbench_open = false;
                                    self.http_state.workbench_open = true;
                                } else if tab == SidebarTab::Database {
                                    self.http_state.workbench_open = false;
                                    self.dev_suite.section = DevSuiteSection::Database;
                                    self.dev_suite.workbench_open = true;
                                } else if tab == SidebarTab::DevSuite {
                                    self.http_state.workbench_open = false;
                                    self.dev_suite.workbench_open = true;
                                }
                            }
                        }
                    }

                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);

                    let dbg_active =
                        self.settings.show_bottom_panel && self.bottom_tab == BottomTab::Debug;
                    if ds_rail_button(
                        ui,
                        RailIcon::Debug,
                        dbg_active,
                        "Modo Debug & Breakpoints (F5 / F9)",
                        palette,
                    )
                    .clicked()
                    {
                        if dbg_active {
                            self.settings.show_bottom_panel = false;
                        } else {
                            self.settings.show_bottom_panel = true;
                            self.bottom_tab = BottomTab::Debug;
                        }
                    }

                    let trm_active =
                        self.settings.show_bottom_panel && self.bottom_tab == BottomTab::Terminal;
                    if ds_rail_button(
                        ui,
                        RailIcon::Terminal,
                        trm_active,
                        "Terminal Integrado (Ctrl+J)",
                        palette,
                    )
                    .clicked()
                    {
                        if trm_active {
                            self.settings.show_bottom_panel = false;
                        } else {
                            self.settings.show_bottom_panel = true;
                            self.bottom_tab = BottomTab::Terminal;
                        }
                    }

                    if ds_rail_button(
                        ui,
                        RailIcon::Ai,
                        self.settings.show_ai_panel,
                        "CreatingJ IA, Agente & Memórias (Ctrl+L)",
                        palette,
                    )
                    .clicked()
                    {
                        self.settings.show_ai_panel = !self.settings.show_ai_panel;
                    }

                    if ds_rail_button(
                        ui,
                        RailIcon::Tasks,
                        false,
                        "Tasks do Projeto (Ctrl+Shift+B)",
                        palette,
                    )
                    .clicked()
                    {
                        self.palette_state
                            .open(ModalKind::TasksRunner, &self.settings);
                    }

                    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                        if ds_rail_button(
                            ui,
                            RailIcon::Settings,
                            self.palette_state.kind == ModalKind::Settings,
                            "Configurações (Ctrl+,)",
                            palette,
                        )
                        .clicked()
                        {
                            self.palette_state.open(ModalKind::Settings, &self.settings);
                        }
                    });
                });
            });
    }

    #[allow(clippy::too_many_lines)]
    fn render_status_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let active_meta = self.active_tab.and_then(|i| self.tabs.get(i)).map(|tab| {
            let ed = &tab.editor;
            (
                ed.is_dirty(),
                ed.cursor_point(),
                tab.language,
                tab.framework,
                ed.len_lines(),
                ed.line_ending().as_label(),
            )
        });
        let (err_count, warn_count) = self.lsp_client.as_ref().map_or((0, 0), |client| {
            let diags = client.all_diagnostics();
            let errs = diags
                .iter()
                .filter(|d| d.severity == DiagnosticSeverity::Error)
                .count();
            let warns = diags
                .iter()
                .filter(|d| d.severity == DiagnosticSeverity::Warning)
                .count();
            (errs, warns)
        });
        let mut open_problems = false;
        let mut click_action: Option<PaletteAction> = None;
        let mut open_go_to_line = false;

        egui::Panel::bottom("creatingj_status_bar")
            .exact_size(24.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin::symmetric(12, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let (conn_label, conn_color) = if let Some(user) = &self.ai_state.user {
                        (
                            format!("CreatingJ: {}", user.display_name),
                            to_color(palette.success),
                        )
                    } else {
                        ("Offline-ready".to_owned(), to_color(palette.accent))
                    };
                    ds_status_dot(ui, conn_color);
                    ui.label(RichText::new(conn_label).small().color(conn_color));

                    if self.lsp_client.is_some() {
                        ui.separator();
                        let diag_color = if err_count > 0 {
                            to_color(palette.danger)
                        } else if warn_count > 0 {
                            to_color(palette.warning)
                        } else {
                            to_color(palette.text_muted)
                        };
                        if ui
                            .selectable_label(
                                false,
                                RichText::new(format!("{err_count} err · {warn_count} warn"))
                                    .small()
                                    .color(diag_color),
                            )
                            .clicked()
                        {
                            open_problems = true;
                        }
                    }

                    if let Some(notice) = &self.status_notice {
                        ui.separator();
                        ui.label(
                            RichText::new(notice)
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new(format!("{:.2} ms", self.frame_tracker.last_ms()))
                                .small()
                                .monospace()
                                .color(to_color(palette.text_muted)),
                        );
                        ui.label(
                            RichText::new("UTF-8")
                                .small()
                                .monospace()
                                .color(to_color(palette.text_muted)),
                        );

                        if let Some((dirty, pt, lang, fw, lines, eol)) = active_meta {
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(eol)
                                        .small()
                                        .monospace()
                                        .color(to_color(palette.text_muted)),
                                )
                                .on_hover_text("Alternar LF / CRLF")
                                .clicked()
                            {
                                click_action = Some(PaletteAction::ToggleLineEnding);
                            }
                            let lang_text = fw.map_or_else(
                                || lang.display_name().to_owned(),
                                |f| format!("{} ({})", lang.display_name(), f.display_name()),
                            );
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(lang_text)
                                        .small()
                                        .color(to_color(lang.badge_color())),
                                )
                                .on_hover_text("Selecionar linguagem")
                                .clicked()
                            {
                                click_action = Some(PaletteAction::OpenLanguagePicker);
                            }
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(format!(
                                        "Ln {}, Col {} ({lines}L)",
                                        pt.line + 1,
                                        pt.col + 1
                                    ))
                                    .small()
                                    .monospace()
                                    .color(to_color(palette.text_muted)),
                                )
                                .on_hover_text("Ir para linha (Ctrl+G)")
                                .clicked()
                            {
                                open_go_to_line = true;
                            }
                            if dirty {
                                ui.label(
                                    RichText::new("Modificado")
                                        .small()
                                        .color(to_color(palette.accent_secondary)),
                                );
                            }
                        } else {
                            ui.label(
                                RichText::new("0% CPU idle")
                                    .small()
                                    .monospace()
                                    .color(to_color(palette.text_muted)),
                            );
                        }
                    });
                });
            });

        if open_problems {
            self.settings.show_bottom_panel = true;
            self.bottom_tab = BottomTab::Problems;
        }
        if open_go_to_line {
            self.palette_state.open(ModalKind::GoToLine, &self.settings);
        }
        if let Some(act) = click_action {
            let ctx = ui.ctx().clone();
            self.dispatch_palette_action(act, &ctx);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_sidebar {
            return;
        }
        let palette = self.settings.theme.palette();
        let mut pending_action: Option<SidebarAction> = None;
        let mut pending_dev_action: Option<DevSuiteAction> = None;
        let mut pending_reload_file: Option<PathBuf> = None;
        let mut pending_ai_chat_prompt: Option<String> = None;
        let mut jump_line: Option<usize> = None;

        let active_file_path = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .and_then(|t| t.editor.file_path())
            .map(Path::to_path_buf);

        egui::Panel::left("creatingj_sidebar")
            .default_size(262.0)
            .min_size(204.0)
            .max_size(440.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin {
                        left: 2,
                        right: 3,
                        top: 3,
                        bottom: 3,
                    }),
            )
            .show(ui, |ui| {
                ds_island_frame(palette, false, 10).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.horizontal(|ui| {
                        let header_title = match self.sidebar_tab {
                            SidebarTab::Explorer => "EXPLORADOR",
                            SidebarTab::Outline => "OUTLINE",
                            SidebarTab::Search => "BUSCA GLOBAL",
                            SidebarTab::Git => "CONTROLE DE VERSÃO",
                            SidebarTab::HttpClient => "API CLIENT",
                            SidebarTab::Database => "BANCO DE DADOS",
                            SidebarTab::DevSuite => "DEV SUITE",
                        };
                        ui.label(
                            RichText::new(header_title)
                                .font(FontId::proportional(10.8))
                                .strong()
                                .color(to_color(palette.text_muted)),
                        );
                        if self.sidebar_tab == SidebarTab::Explorer && self.workspace_tree.is_some()
                        {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if let Some(ws) = self.workspace_tree.as_mut()
                                    && ds_small_icon_button(
                                        ui,
                                        SmallIcon::Refresh,
                                        "Atualizar árvore de arquivos",
                                        palette,
                                    )
                                    .clicked()
                                    && let Err(err) = ws.refresh()
                                {
                                    pending_action = Some(SidebarAction::Notice(format!(
                                        "Erro ao atualizar árvore: {err}"
                                    )));
                                }
                                if ds_small_icon_button(
                                    ui,
                                    SmallIcon::NewFolder,
                                    "Nova pasta no workspace",
                                    palette,
                                )
                                .clicked()
                                {
                                    self.explorer_crud.prompt = Some(ExplorerPrompt::NewFolder);
                                    self.explorer_crud.input.clear();
                                }
                                if ds_small_icon_button(
                                    ui,
                                    SmallIcon::NewFile,
                                    "Novo arquivo no workspace",
                                    palette,
                                )
                                .clicked()
                                {
                                    self.explorer_crud.prompt = Some(ExplorerPrompt::NewFile);
                                    self.explorer_crud.input.clear();
                                }
                            });
                        }
                    });
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);

                    match self.sidebar_tab {
                        SidebarTab::Explorer => {
                            pending_action = render_explorer_tab(
                                ui,
                                &mut self.file_filter,
                                &mut self.explorer_crud,
                                &mut self.workspace_tree,
                                active_file_path.as_deref(),
                                &self.settings.recent_workspaces,
                                palette,
                            );
                        }
                        SidebarTab::Outline => {
                            jump_line = self.render_outline_sidebar(ui, palette);
                        }
                        SidebarTab::Search => {
                            pending_action = render_search_tab(
                                ui,
                                &mut self.search,
                                self.workspace_tree.as_ref(),
                                palette,
                            );
                        }
                        SidebarTab::Git => {
                            let root = self.workspace_tree.as_ref().map(LazyFileTree::root);
                            if let Some(git_action) = render_git_tab(
                                ui,
                                &mut self.git_state,
                                root,
                                self.ai_state.session.as_ref(),
                                self.ai_state.selected_project_id.as_deref(),
                                &self.settings.platform,
                                palette,
                            ) {
                                match git_action {
                                    GitUiAction::ShowDiff(diff) => {
                                        self.output_text = diff;
                                        self.settings.show_bottom_panel = true;
                                        self.bottom_tab = BottomTab::Output;
                                    }
                                    GitUiAction::ShowSideBySideDiff { title, rows } => {
                                        self.sbs_diff = Some(SideBySideDiffState { title, rows });
                                    }
                                    GitUiAction::OpenFileAtLine(path, line) => {
                                        pending_action = Some(SidebarAction::OpenFile {
                                            path,
                                            line: Some(line.saturating_sub(1)),
                                            col: Some(0),
                                        });
                                    }
                                    GitUiAction::ReloadOpenFile(path) => {
                                        pending_reload_file = Some(path);
                                    }
                                    GitUiAction::SendReviewFindingToChat(prompt) => {
                                        pending_ai_chat_prompt = Some(prompt);
                                    }
                                    GitUiAction::Notice(msg) => {
                                        pending_action = Some(SidebarAction::Notice(msg));
                                    }
                                }
                            }
                        }
                        SidebarTab::HttpClient => {
                            let root = self.workspace_tree.as_ref().map(LazyFileTree::root);
                            if let Some(msg) =
                                render_http_sidebar(ui, &mut self.http_state, root, palette)
                            {
                                pending_action = Some(SidebarAction::Notice(msg));
                            }
                        }
                        SidebarTab::Database => {
                            if let Some(act) =
                                render_database_sidebar(ui, &mut self.dev_suite, palette)
                            {
                                pending_dev_action = Some(act);
                            }
                        }
                        SidebarTab::DevSuite => {
                            let root = self.workspace_tree.as_ref().map(LazyFileTree::root);
                            if let Some(act) =
                                render_dev_suite_sidebar(ui, &mut self.dev_suite, root, palette)
                            {
                                pending_dev_action = Some(act);
                            }
                        }
                    }
                });
            });

        if let Some(act) = pending_dev_action {
            self.handle_dev_suite_action(act, ui.ctx().clone());
        }
        if let Some(path) = pending_reload_file {
            self.reload_or_open_file(&path);
        }
        if let Some(prompt) = pending_ai_chat_prompt {
            self.send_prompt_to_ai(
                prompt,
                "Achado da revisão enviado para discussão no Chat IA.",
                ui.ctx().clone(),
            );
        }

        if let Some(line) = jump_line {
            self.jump_active_to_line(line);
        }
        if let Some(action) = pending_action {
            match action {
                SidebarAction::PickFolder => self.spawn_folder_picker(ui.ctx().clone()),
                SidebarAction::OpenWorkspace(path) => self.open_workspace(path),
                SidebarAction::OpenFile { path, line, col } => self.open_file_at(path, line, col),
                SidebarAction::Notice(msg) => self.status_notice = Some(msg),
            }
        }
    }

    fn render_outline_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        palette: creatingj_settings::ThemePalette,
    ) -> Option<usize> {
        let Some(idx) = self.active_tab else {
            ui.label(
                RichText::new("Abra um arquivo para ver funções, tipos e seções.")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
            return None;
        };
        let tab = self.tabs.get_mut(idx)?;
        let symbols = tab.outline_symbols().to_vec();
        if symbols.is_empty() {
            ui.label(
                RichText::new("Nenhum símbolo estrutural detectado neste arquivo.")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
            return None;
        }
        let mut clicked_line = None;
        egui::ScrollArea::vertical()
            .id_salt("creatingj_outline_scroll")
            .show(ui, |ui| {
                for sym in symbols {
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
                                false,
                                RichText::new(&sym.name)
                                    .small()
                                    .color(to_color(palette.text_primary)),
                            )
                            .clicked()
                        {
                            clicked_line = Some(sym.line);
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
        clicked_line
    }

    #[allow(clippy::too_many_lines)]
    fn render_ai_panel(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_ai_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        let active_tab = self.active_tab.and_then(|i| self.tabs.get(i));
        let workspace_root = self.workspace_tree.as_ref().map(LazyFileTree::root);
        let fw_names: Vec<String> = self
            .workspace_frameworks
            .iter()
            .map(|f| f.display_name().to_owned())
            .collect();
        let mut agent_action: Option<AgentUiAction> = None;
        let mut ai_panel_action: Option<AiPanelAction> = None;

        egui::Panel::right("creatingj_ai_panel")
            .default_size(336.0)
            .min_size(255.0)
            .max_size(560.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin {
                        left: 3,
                        right: 6,
                        top: 3,
                        bottom: 3,
                    }),
            )
            .show(ui, |ui| {
                ds_island_frame(palette, false, 10).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (tab, label) in [
                            (RightPanelTab::Chat, "Chat IA"),
                            (RightPanelTab::Agent, "Agente"),
                            (RightPanelTab::Memories, "Memórias"),
                            (RightPanelTab::RemoteTasks, "Tarefas"),
                        ] {
                            if ds_panel_tab(ui, self.right_tab == tab, label, palette).clicked() {
                                self.right_tab = tab;
                            }
                        }
                    });
                    ui.separator();

                    match self.right_tab {
                        RightPanelTab::Chat => {
                            ai_panel_action = render_ai_sidebar(
                                ui,
                                &mut self.ai_state,
                                &self.settings.platform,
                                active_tab,
                                workspace_root,
                                &fw_names,
                                palette,
                            );
                        }
                        RightPanelTab::Agent => {
                            agent_action = render_agent_tab(
                                ui,
                                &mut self.agent_state,
                                self.ai_state.session.as_ref(),
                                &self.settings.platform,
                                workspace_root,
                                &self.tabs,
                                palette,
                            );
                        }
                        RightPanelTab::Memories => render_memories_tab(
                            ui,
                            &mut self.memories_state,
                            self.ai_state.session.as_ref(),
                            &self.settings.platform,
                            palette,
                        ),
                        RightPanelTab::RemoteTasks => render_remote_tasks_tab(
                            ui,
                            &mut self.agent_state,
                            self.ai_state.session.as_ref(),
                            &self.settings.platform,
                            palette,
                        ),
                    }
                });
            });

        if let Some(ai_act) = ai_panel_action {
            match ai_act {
                AiPanelAction::OpenGeneratedFile(path) => {
                    self.open_file_at(path.clone(), None, None);
                    self.status_notice = Some(format!("Documento exportado e aberto: {}", path.display()));
                }
                AiPanelAction::Notice(msg) => {
                    self.status_notice = Some(msg);
                }
            }
        }

        if let Some(AgentUiAction::RunApprovedCommand(cmd)) = agent_action
            && let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf())
        {
            let ctx = ui.ctx().clone();
            self.settings.show_bottom_panel = true;
            self.bottom_tab = BottomTab::Terminal;
            let idx = self.active_terminal.min(self.terminals.len().saturating_sub(1));
            if let Err(err) = self.terminals[idx].session.run_command(
                &root,
                &root,
                &cmd,
                creatingj_terminal::TerminalOrigin::AgentApproved,
                move || ctx.request_repaint(),
            ) {
                self.status_notice = Some(format!("Erro ao executar comando: {err}"));
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn render_bottom_panel(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_bottom_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::bottom("creatingj_bottom_panel")
            .default_size(180.0)
            .min_size(108.0)
            .resizable(true)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin {
                        left: 3,
                        right: 3,
                        top: 3,
                        bottom: 3,
                    }),
            )
            .show(ui, |ui| {
                ds_island_frame(palette, false, 9).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (tab, label) in [
                            (BottomTab::Terminal, "Terminal"),
                            (BottomTab::Debug, "Debug"),
                            (BottomTab::Problems, "Problemas"),
                            (BottomTab::Output, "Diff / Saída"),
                        ] {
                            if ds_panel_tab(ui, self.bottom_tab == tab, label, palette).clicked() {
                                self.bottom_tab = tab;
                            }
                        }
                    });
                    ui.separator();
                    let mut explain_ai_text: Option<String> = None;
                    let mut add_term = false;
                    let mut close_term: Option<usize> = None;
                    match self.bottom_tab {
                        BottomTab::Terminal => {
                            ui.horizontal(|ui| {
                                for (i, term) in self.terminals.iter().enumerate() {
                                    let active = i == self.active_terminal;
                                    if ui
                                        .selectable_label(
                                            active,
                                            RichText::new(&term.title).small().monospace(),
                                        )
                                        .clicked()
                                    {
                                        self.active_terminal = i;
                                    }
                                    if self.terminals.len() > 1
                                        && ui.small_button("x").on_hover_text("Fechar aba").clicked()
                                    {
                                        close_term = Some(i);
                                    }
                                }
                                if ui
                                    .small_button("+")
                                    .on_hover_text("Abrir nova aba de terminal")
                                    .clicked()
                                {
                                    add_term = true;
                                }
                            });
                            let root = self.workspace_tree.as_ref().map(LazyFileTree::root);
                            let idx = self
                                .active_terminal
                                .min(self.terminals.len().saturating_sub(1));
                            let term = &mut self.terminals[idx];
                            if let Some(term_act) = render_terminal_tab(
                                ui,
                                term.id,
                                &term.session,
                                &mut term.input,
                                root,
                                palette,
                            ) {
                                match term_act {
                                    TerminalUiAction::Notice(msg) => {
                                        self.status_notice = Some(msg);
                                    }
                                    TerminalUiAction::ExplainWithAi(text) => {
                                        explain_ai_text = Some(text);
                                    }
                                }
                            }
                        }
                        BottomTab::Debug => {
                            let bps = self.collect_breakpoints();
                            let root = self.workspace_tree.as_ref().map(LazyFileTree::root);
                            if let Some(dbg_act) =
                                render_debug_tab(ui, &mut self.debug_state, &bps, root, palette)
                            {
                                match dbg_act {
                                    DebugUiAction::JumpToBreakpoint { path, line } => {
                                        self.open_file_at(path, Some(line), Some(0));
                                    }
                                    DebugUiAction::RemoveBreakpoint { path, line } => {
                                        for tab in &mut self.tabs {
                                            if tab.editor.file_path() == Some(path.as_path())
                                                || tab.editor.title() == path.display().to_string()
                                            {
                                                tab.breakpoints.remove(&line);
                                            }
                                        }
                                    }
                                    DebugUiAction::ClearAllBreakpoints => {
                                        for tab in &mut self.tabs {
                                            tab.breakpoints.clear();
                                        }
                                    }
                                    DebugUiAction::ExplainWithAi(text) => {
                                        explain_ai_text = Some(text);
                                    }
                                    DebugUiAction::Notice(msg) => self.status_notice = Some(msg),
                                }
                            }
                        }
                        BottomTab::Problems => self.render_problems_tab(ui, palette),
                        BottomTab::Output => render_colored_diff(ui, &self.output_text, palette),
                    }
                    if add_term {
                        self.add_terminal_tab();
                    }
                    if let Some(idx) = close_term {
                        self.close_terminal_tab(idx);
                    }
                    if let Some(err_txt) = explain_ai_text {
                        self.ask_ai_to_explain_error(&err_txt, ui.ctx().clone());
                    }
                });
            });
    }

    fn render_problems_tab(
        &mut self,
        ui: &mut egui::Ui,
        palette: creatingj_settings::ThemePalette,
    ) {
        let mut jump_target: Option<(PathBuf, usize, usize)> = None;
        let mut fix_with_ai: Option<String> = None;
        let mut want_start = false;
        let mut want_stop = false;

        ui.horizontal(|ui| {
            if let Some(name) = &self.lsp_label {
                ui.label(
                    RichText::new(format!("LSP ativo: {name}"))
                        .small()
                        .color(to_color(palette.success)),
                );
                if ui.small_button("Parar LSP").clicked() {
                    want_stop = true;
                }
            } else {
                ui.label(
                    RichText::new("LSP sob demanda (desligado em idle)")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                if ui.small_button("Iniciar LSP").clicked() {
                    want_start = true;
                }
            }
        });

        if want_stop {
            self.stop_lsp();
            self.status_notice = Some("Servidor LSP encerrado.".to_owned());
        } else if want_start {
            self.start_lsp_for_active();
        }

        if let Some(client) = &self.lsp_client {
            let diags = client.all_diagnostics();
            if diags.is_empty() {
                ui.label(
                    RichText::new("Nenhum diagnóstico reportado.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("creatingj_lsp_diags")
                    .show(ui, |ui| {
                        for d in diags {
                            let color = match d.severity {
                                DiagnosticSeverity::Error => to_color(palette.danger),
                                DiagnosticSeverity::Warning => to_color(palette.warning),
                                _ => to_color(palette.text_muted),
                            };
                            let label = format!(
                                "[{}] L{}:C{} — {}",
                                d.severity.label(),
                                d.line + 1,
                                d.character + 1,
                                d.message
                            );
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(false, RichText::new(&label).small().color(color))
                                    .clicked()
                                    && let Some(path) = file_uri_to_path(&d.uri)
                                {
                                    jump_target = Some((path, d.line, d.character));
                                }
                                if ui
                                    .small_button(
                                        RichText::new("Corrigir com IA")
                                            .small()
                                            .color(to_color(palette.accent)),
                                    )
                                    .clicked()
                                {
                                    fix_with_ai = Some(format!("{} ({})", label, d.uri));
                                }
                            });
                        }
                    });
            }
        }

        if let Some((path, line, col)) = jump_target {
            self.open_file_at(path, Some(line), Some(col));
        }
        if let Some(err_msg) = fix_with_ai {
            self.ask_ai_to_explain_error(&err_msg, ui.ctx().clone());
        }
    }

    fn diagnostics_for_tab(&self, tab_idx: usize) -> Vec<Diagnostic> {
        let Some(client) = &self.lsp_client else {
            return Vec::new();
        };
        let Some(path) = self.tabs.get(tab_idx).and_then(|t| t.editor.file_path()) else {
            return Vec::new();
        };
        client
            .all_diagnostics()
            .into_iter()
            .filter(|d| file_uri_to_path(&d.uri).as_deref() == Some(path))
            .collect()
    }

    #[allow(clippy::too_many_lines)]
    fn render_center_workspace(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let workspace_root = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf());
        let lsp_active = self.lsp_label.clone();
        let mut crumb_action: Option<BreadcrumbAction> = None;
        let mut request_save_as = false;

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .inner_margin(Margin {
                        left: 3,
                        right: 3,
                        top: 3,
                        bottom: 3,
                    }),
            )
            .show(ui, |ui| {
                ds_island_frame(palette, true, 0).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if self.http_state.workbench_open {
                        if let Some(msg) = render_http_workbench(
                            ui,
                            &mut self.http_state,
                            workspace_root.as_deref(),
                            palette,
                        ) {
                            self.status_notice = Some(msg);
                        }
                        return;
                    }
                    if self.dev_suite.workbench_open {
                        let current_file = self.active_tab.and_then(|i| self.tabs.get(i)).and_then(|t| {
                            t.editor
                                .file_path()
                                .map(|p| (p.to_path_buf(), t.editor.cursor_point().line + 1))
                        });
                        let evidence_dir = self
                            .settings
                            .resolved_evidence_dir(workspace_root.as_deref());
                        if let Some(act) = render_dev_suite_workbench(
                            ui,
                            &mut self.dev_suite,
                            workspace_root.as_deref(),
                            &evidence_dir,
                            current_file.as_ref().map(|(p, l)| (p.as_path(), *l)),
                            palette,
                        ) {
                            self.handle_dev_suite_action(act, ui.ctx().clone());
                        }
                        return;
                    }
                    if let Some(diff) = &self.sbs_diff {
                        if render_side_by_side_diff(ui, diff, palette) {
                            self.sbs_diff = None;
                        }
                        return;
                    }
                    if self.tabs.is_empty() {
                        self.render_welcome_screen(ui);
                        return;
                    }
                    self.render_editor_tabs(ui);
                    let Some(primary_idx) = self.active_tab else {
                        return;
                    };
                    let md_preview = self
                        .tabs
                        .get(primary_idx)
                        .is_some_and(|t| t.language == LanguageId::Markdown && t.markdown_preview);

                    if md_preview {
                        let half = (ui.available_width() * 0.5 - 3.0).max(200.0);
                        let full_h = ui.available_height();
                        let md_text = self.tabs[primary_idx].editor.buffer().to_lf_string();
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui(Vec2::new(half, full_h), |ui| {
                                ui.vertical(|ui| {
                                    let (act, save_as) = self.render_single_pane(
                                        ui,
                                        0,
                                        primary_idx,
                                        true,
                                        workspace_root.as_deref(),
                                        lsp_active.as_deref(),
                                    );
                                    if let Some(a) = act {
                                        crumb_action = Some(a);
                                    }
                                    request_save_as |= save_as;
                                });
                            });
                            ui.separator();
                            ui.allocate_ui(Vec2::new(half, full_h), |ui| {
                                render_markdown_preview(ui, &md_text, palette);
                            });
                        });
                    } else if self.split_enabled
                        && let Some(sec_idx) = self.secondary_tab
                        && sec_idx != primary_idx
                        && sec_idx < self.tabs.len()
                    {
                        let half = (ui.available_width() * 0.5 - 3.0).max(200.0);
                        let full_h = ui.available_height();
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui(Vec2::new(half, full_h), |ui| {
                                ui.vertical(|ui| {
                                    let (act, save_as) = self.render_single_pane(
                                        ui,
                                        0,
                                        primary_idx,
                                        true,
                                        workspace_root.as_deref(),
                                        lsp_active.as_deref(),
                                    );
                                    if let Some(a) = act {
                                        crumb_action = Some(a);
                                    }
                                    request_save_as |= save_as;
                                });
                            });
                            ui.separator();
                            ui.allocate_ui(Vec2::new(half, full_h), |ui| {
                                ui.vertical(|ui| {
                                    let _ = self.render_single_pane(
                                        ui,
                                        1,
                                        sec_idx,
                                        false,
                                        workspace_root.as_deref(),
                                        lsp_active.as_deref(),
                                    );
                                });
                            });
                        });
                    } else {
                        let (act, save_as) = self.render_single_pane(
                            ui,
                            0,
                            primary_idx,
                            true,
                            workspace_root.as_deref(),
                            lsp_active.as_deref(),
                        );
                        crumb_action = act;
                        request_save_as = save_as;
                    }
                });
            });

        let ctx = ui.ctx().clone();
        if request_save_as {
            self.spawn_save_as_picker(ctx.clone());
        }
        if let Some(act) = crumb_action {
            match act {
                BreadcrumbAction::ToggleLsp => {
                    self.dispatch_palette_action(PaletteAction::ToggleLsp, &ctx);
                }
                BreadcrumbAction::OpenSymbols => {
                    self.palette_state
                        .open(ModalKind::SymbolOutline, &self.settings);
                }
                BreadcrumbAction::ToggleFind => {
                    self.dispatch_palette_action(PaletteAction::ToggleFindBar, &ctx);
                }
                BreadcrumbAction::ToggleSplit => self.toggle_split_view(),
                BreadcrumbAction::ToggleMarkdownPreview => {
                    self.dispatch_palette_action(PaletteAction::ToggleMarkdownPreview, &ctx);
                }
                BreadcrumbAction::OpenLanguagePicker => {
                    self.palette_state
                        .open(ModalKind::LanguagePicker, &self.settings);
                }
            }
        }
    }

    fn render_single_pane(
        &mut self,
        ui: &mut egui::Ui,
        pane_id: u8,
        tab_idx: usize,
        is_primary: bool,
        workspace_root: Option<&std::path::Path>,
        lsp_active: Option<&str>,
    ) -> (Option<BreadcrumbAction>, bool) {
        let palette = self.settings.theme.palette();
        let file_diags = self.diagnostics_for_tab(tab_idx);
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return (None, false);
        };

        let crumb_action = render_breadcrumb_bar(
            ui,
            tab,
            workspace_root,
            lsp_active,
            self.split_enabled,
            palette,
        );
        if is_primary
            && let Some(msg) =
                render_buffer_find_bar(ui, &mut self.buffer_find, &mut tab.editor, palette)
        {
            self.status_notice = Some(msg);
        }
        if is_primary
            && let Some(InlineAiAction::AcceptReplacement(code)) = render_inline_ai_bar(
                ui,
                &mut self.inline_ai,
                self.ai_state.session.as_ref(),
                &self.settings.platform,
                palette,
            )
        {
            tab.editor.insert_text(&code);
            self.status_notice = Some("Edição Inline IA aplicada ao buffer.".to_owned());
        }
        if let Some(msg) = render_conflict_banner(ui, tab, palette) {
            self.status_notice = Some(msg);
        }
        if is_primary
            && let Some(msg) = render_merge_conflict_bar(ui, tab, palette)
        {
            self.status_notice = Some(msg);
        }
        let inline_test_cmd = if is_primary {
            render_inline_test_bar(ui, tab, palette)
        } else {
            None
        };
        if self.settings.editor.sticky_scroll
            && let Some(jump_line) = render_sticky_scroll_bar(ui, tab, palette)
        {
            tab.editor
                .set_cursor_point(Point { line: jump_line, col: 0 }, false);
        }
        let mut request_save_as = false;
        if is_primary
            && self.palette_state.kind == ModalKind::None
            && !self.inline_ai.open
            && !self.local_history.open
        {
            let (msg, save_as) = handle_editor_events(ui, tab, &self.settings.editor);
            if let Some(m) = msg {
                self.status_notice = Some(m);
            }
            request_save_as = save_as;
        }

        let (find_matches, active_find) = if is_primary && self.buffer_find.open {
            (
                self.buffer_find.matches_slice(),
                Some(self.buffer_find.active_match),
            )
        } else {
            (&[][..], None)
        };
        paint_virtualized_rows(
            ui,
            pane_id,
            tab_idx,
            tab,
            find_matches,
            active_find,
            &file_diags,
            self.settings.theme,
            &self.settings.editor,
            palette,
        );
        if let Some(cmd) = inline_test_cmd {
            self.run_workspace_task(&cmd, ui.ctx().clone());
        }
        (crumb_action, request_save_as)
    }

    #[allow(clippy::too_many_lines)]
    fn render_welcome_screen(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let ctx = ui.ctx().clone();
        let mut open_recent: Option<PathBuf> = None;

        egui::ScrollArea::vertical()
            .id_salt("creatingj_welcome_scroll")
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(42.0);
                    if let Some(tex) = &self.mascot_texture {
                        ui.image((tex.id(), Vec2::splat(56.0)));
                        ui.add_space(10.0);
                    }
                    ui.label(
                        RichText::new("CreatingJ Studio")
                            .font(FontId::proportional(21.0))
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(TAGLINE)
                            .font(FontId::proportional(12.5))
                            .color(to_color(palette.text_muted)),
                    );
                    ui.add_space(24.0);

                    let container_w = (ui.available_width() - 32.0).clamp(240.0, 520.0);
                    ui.allocate_ui(Vec2::new(container_w, 0.0), |ui| {
                        ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                            if container_w >= 430.0 {
                                let card_w = (container_w - 20.0) / 3.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    if ds_action_card(
                                        ui,
                                        RailIcon::FolderOpen,
                                        "Abrir Pasta",
                                        "Projeto no PC",
                                        "Ctrl+O",
                                        card_w,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        self.spawn_folder_picker(ctx.clone());
                                    }
                                    if ds_action_card(
                                        ui,
                                        RailIcon::Explorer,
                                        "Abrir Arquivo",
                                        "Arquivo isolado",
                                        "",
                                        card_w,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        self.spawn_file_picker(ctx.clone());
                                    }
                                    if ds_action_card(
                                        ui,
                                        RailIcon::Ai,
                                        "Novo Buffer",
                                        "Código rápido",
                                        "Ctrl+N",
                                        card_w,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        self.open_new_scratch_editor();
                                    }
                                });
                            } else {
                                if ds_action_card(
                                    ui,
                                    RailIcon::FolderOpen,
                                    "Abrir Pasta",
                                    "Selecionar projeto no PC",
                                    "Ctrl+O",
                                    container_w,
                                    palette,
                                )
                                .clicked()
                                {
                                    self.spawn_folder_picker(ctx.clone());
                                }
                                ui.add_space(6.0);
                                if ds_action_card(
                                    ui,
                                    RailIcon::Explorer,
                                    "Abrir Arquivo",
                                    "Editar arquivo isolado",
                                    "",
                                    container_w,
                                    palette,
                                )
                                .clicked()
                                {
                                    self.spawn_file_picker(ctx.clone());
                                }
                                ui.add_space(6.0);
                                if ds_action_card(
                                    ui,
                                    RailIcon::Ai,
                                    "Novo Buffer",
                                    "Criar código com IA",
                                    "Ctrl+N",
                                    container_w,
                                    palette,
                                )
                                .clicked()
                                {
                                    self.open_new_scratch_editor();
                                }
                            }

                            if !self.settings.recent_workspaces.is_empty() {
                                ui.add_space(22.0);
                                ui.label(
                                    RichText::new("RECENTES")
                                        .font(FontId::proportional(10.5))
                                        .strong()
                                        .color(to_color(palette.text_muted)),
                                );
                                ui.add_space(6.0);
                                Frame::new()
                                    .fill(to_color(palette.bg_panel))
                                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width((container_w - 22.0).max(200.0));
                                        for recent in self.settings.recent_workspaces.iter().take(6)
                                        {
                                            let clean = display_clean_path(recent);
                                            let pb = PathBuf::from(&clean);
                                            let name = pb
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or(clean.as_str())
                                                .to_owned();
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(name)
                                                                .strong()
                                                                .color(to_color(
                                                                    palette.text_primary,
                                                                )),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text(&clean)
                                                    .clicked()
                                                {
                                                    open_recent = Some(pb);
                                                }
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&clean)
                                                                    .small()
                                                                    .monospace()
                                                                    .color(to_color(
                                                                        palette.text_muted,
                                                                    )),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                            });
                                        }
                                    });
                            }

                            ui.add_space(22.0);
                            ui.label(
                                RichText::new("ATALHOS ESSENCIAIS")
                                    .font(FontId::proportional(10.5))
                                    .strong()
                                    .color(to_color(palette.text_muted)),
                            );
                            ui.add_space(6.0);
                            egui::Grid::new("creatingj_welcome_shortcuts")
                                .num_columns(2)
                                .spacing([16.0, 5.0])
                                .show(ui, |ui| {
                                    for (key, desc) in [
                                        ("Ctrl+P", "Ir para arquivo (:linha)"),
                                        ("Ctrl+Shift+P", "Paleta de Comandos"),
                                        ("Ctrl+K", "Edição Inline com IA"),
                                        ("Ctrl+Shift+H", "Buscar e Substituir Global"),
                                        ("Ctrl+D / Alt+Click", "Multi-Cursor real"),
                                        ("Ctrl+Shift+[ / ]", "Code Folding"),
                                        ("Ctrl+Space / F12", "Autocomplete LSP / Definição"),
                                        ("F5 / F9", "Debug / Breakpoint"),
                                    ] {
                                        ds_kbd_chip(ui, key, palette);
                                        ui.label(
                                            RichText::new(desc)
                                                .small()
                                                .color(to_color(palette.text_muted)),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                    });
                });
            });

        if let Some(path) = open_recent {
            self.open_workspace(path);
        }
    }

    fn render_editor_tabs(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let mut to_close: Option<usize> = None;

        Frame::new()
            .fill(to_color(palette.bg_panel))
            .corner_radius(CornerRadius {
                nw: 10,
                ne: 10,
                sw: 0,
                se: 0,
            })
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("creatingj_tab_bar")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (idx, tab) in self.tabs.iter().enumerate() {
                                let is_active = self.active_tab == Some(idx);
                                let is_secondary =
                                    self.split_enabled && self.secondary_tab == Some(idx);
                                let (clicked, closed) = ds_editor_tab(
                                    ui,
                                    &tab.editor.title(),
                                    tab.language.short_badge(),
                                    to_color(tab.language.badge_color()),
                                    tab.editor.is_dirty(),
                                    is_active,
                                    is_secondary,
                                    palette,
                                );
                                if clicked {
                                    self.active_tab = Some(idx);
                                }
                                if closed {
                                    to_close = Some(idx);
                                }
                            }
                        });
                    });
            });

        if let Some(idx) = to_close {
            self.close_tab(idx);
        }
    }
}

impl eframe::App for StudioShellApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let start = Instant::now();
        let ctx = ui.ctx().clone();
        self.ensure_theme(&ctx);
        self.ensure_mascot_texture(&ctx);
        self.poll_dialog_and_drops(&ctx);
        self.handle_global_shortcuts(&ctx);
        self.search.poll_results();
        self.ai_state.poll_events();
        self.agent_state.poll_events();
        self.memories_state.poll_events();
        self.inline_ai.poll_events();
        if let Some(msg) = self.git_state.poll_ai_commit() {
            self.status_notice = Some(msg);
        }
        if let Some(msg) = self.git_state.poll_ai_review() {
            self.status_notice = Some(msg);
        }
        if let Some(msg) = self.http_state.poll_response() {
            self.status_notice = Some(msg);
        }
        if let Some(act) = self.dev_suite.poll() {
            self.handle_dev_suite_action(act, ctx.clone());
        }

        self.render_top_bar(ui);
        self.render_status_bar(ui);
        self.render_tool_rail(ui);
        self.render_sidebar(ui);
        self.render_ai_panel(ui);
        self.render_bottom_panel(ui);
        self.render_center_workspace(ui);

        let palette = self.settings.theme.palette();
        let workspace_root = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf());
        let symbols = if self.palette_state.kind == ModalKind::SymbolOutline {
            self.active_tab
                .and_then(|i| self.tabs.get_mut(i))
                .map_or_default(|t| t.outline_symbols().to_vec())
        } else {
            Vec::new()
        };
        let tab_entries: Vec<TabEntry> = if self.palette_state.kind == ModalKind::TabSwitcher {
            self.tabs
                .iter()
                .enumerate()
                .map(|(index, t)| TabEntry {
                    index,
                    title: t.editor.title(),
                    badge: t.language.short_badge(),
                    badge_color: t.language.badge_color(),
                    dirty: t.editor.is_dirty(),
                })
                .collect()
        } else {
            Vec::new()
        };

        if let Some(act) = render_active_modal(
            &ctx,
            &mut self.palette_state,
            &mut self.settings,
            workspace_root.as_deref(),
            &symbols,
            &self.workspace_tasks,
            &tab_entries,
            palette,
        ) {
            self.dispatch_palette_action(act, &ctx);
        }

        if let Some(insert_txt) = render_lsp_popup(&ctx, &mut self.lsp_popup, palette)
            && let Some(idx) = self.active_tab
            && let Some(tab) = self.tabs.get_mut(idx)
        {
            tab.editor.insert_text(&insert_txt);
        }

        if let Some(restored_text) = render_local_history_modal(&ctx, &mut self.local_history, palette)
            && let Some(idx) = self.active_tab
            && let Some(tab) = self.tabs.get_mut(idx)
        {
            tab.editor.select_all();
            tab.editor.insert_text(&restored_text);
            self.status_notice =
                Some("Versão restaurada do Histórico Local (Ctrl+Z desfaz / Ctrl+S salva).".to_owned());
        }

        self.frame_tracker.record(start.elapsed());
    }
}

pub(crate) fn to_color(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_embedded_creatingj_mascot_png() {
        let decoded = decode_mascot_png().expect("mascot PNG must decode cleanly");
        assert!(decoded.width > 0 && decoded.width <= 256);
        assert!(decoded.height > 0 && decoded.height <= 256);
        assert_eq!(decoded.rgba.len(), decoded.width * decoded.height * 4);
    }

    #[test]
    fn builds_window_icon_cleanly() {
        let icon = build_window_icon().expect("window icon must build");
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
    }
}
