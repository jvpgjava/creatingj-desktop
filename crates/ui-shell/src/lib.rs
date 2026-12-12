mod agent_panel_view;
mod ai_panel_view;
mod debug_view;
mod editor_view;
mod git_terminal_view;
mod inline_ai_view;
mod memories_view;
mod palette_view;
mod sidebar_view;
mod tasks_view;

use agent_panel_view::{
    AgentAndTasksState, AgentUiAction, RightPanelTab, render_agent_tab, render_remote_tasks_tab,
};
use ai_panel_view::{AiPanelState, render_ai_sidebar};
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
use editor_view::{
    BreadcrumbAction, BufferFindState, OpenTab, SaveOutcome, handle_editor_events,
    paint_virtualized_rows, render_breadcrumb_bar, render_buffer_find_bar, render_conflict_banner,
    render_markdown_preview,
};
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontId, Frame, Layout, Margin, RichText,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use git_terminal_view::{
    GitUiAction, GitUiState, render_colored_diff, render_git_tab, render_terminal_tab,
};
use inline_ai_view::{
    InlineAiAction, InlineAiState, LspPopupState, SideBySideDiffState, render_inline_ai_bar,
    render_lsp_popup, render_side_by_side_diff,
};
use memories_view::{MemoriesPanelState, render_memories_tab};
use palette_view::{ModalKind, PaletteAction, PaletteState, TabEntry, render_active_modal};
use sidebar_view::{
    ExplorerCrudState, SearchState, SidebarAction, render_explorer_tab, render_search_tab,
};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tasks_view::{WorkspaceTask, discover_workspace_tasks};

pub const TAGLINE: &str = "Não existe limite para sua imaginação.";
const MASCOT_PNG: &[u8] = include_bytes!("../../../assets/creatingj-mascot.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Outline,
    Search,
    Git,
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
    right_tab: RightPanelTab,
    git_state: GitUiState,
    terminal: TerminalSession,
    terminal_input: String,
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
            right_tab: RightPanelTab::Chat,
            git_state: GitUiState::default(),
            terminal: TerminalSession::new(),
            terminal_input: String::new(),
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
        self.terminal.cancel();
        self.palette_state.invalidate_file_cache();
        match LazyFileTree::open(root) {
            Ok(tree) => {
                self.workspace_frameworks = detect_workspace_frameworks(tree.root());
                self.workspace_tasks = discover_workspace_tasks(tree.root());
                self.debug_state.refresh_configs(tree.root(), None);
                self.git_state.refresh(tree.root());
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

    fn run_workspace_task(&mut self, command: &str, ctx: egui::Context) {
        let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf()) else {
            self.status_notice = Some("Abra um workspace antes de executar uma tarefa.".to_owned());
            return;
        };
        self.settings.show_bottom_panel = true;
        self.bottom_tab = BottomTab::Terminal;
        match self.terminal.run_command(
            &root,
            &root,
            command,
            creatingj_terminal::TerminalOrigin::UserManual,
            move || ctx.request_repaint(),
        ) {
            Ok(()) => self.status_notice = Some(format!("Executando tarefa: {command}")),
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
        if self.applied_theme == Some(self.settings.theme) {
            return;
        }
        let palette = self.settings.theme.palette();
        let mut visuals = if self.settings.theme.is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.panel_fill = to_color(palette.bg_panel);
        visuals.window_fill = to_color(palette.bg_app);
        visuals.extreme_bg_color = to_color(palette.bg_editor);
        visuals.faint_bg_color = to_color(palette.bg_elevated);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.widgets.noninteractive.bg_fill = to_color(palette.bg_panel);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, to_color(palette.border));
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, to_color(palette.text_primary));
        visuals.widgets.inactive.bg_fill = to_color(palette.bg_elevated);
        visuals.widgets.inactive.bg_stroke = Stroke::new(0.5, to_color(palette.border));
        visuals.widgets.inactive.corner_radius = CornerRadius::same(5);
        visuals.widgets.hovered.bg_fill = to_color(palette.bg_elevated);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, to_color(palette.accent));
        visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
        visuals.widgets.active.corner_radius = CornerRadius::same(5);
        visuals.selection.bg_fill = to_color(palette.accent).linear_multiply(0.22);
        visuals.selection.stroke = Stroke::new(1.0, to_color(palette.accent));

        ctx.set_visuals(visuals);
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
            .map_or_else(|| "Selecionar Pasta...".to_owned(), ToOwned::to_owned);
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
            .exact_size(36.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::symmetric(8, 3)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if let Some(tex) = &self.mascot_texture {
                        ui.image((tex.id(), Vec2::splat(18.0)));
                    }
                    ui.label(
                        RichText::new("CreatingJ")
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.label(RichText::new("›").color(to_color(palette.text_muted)));
                    if ui
                        .small_button(
                            RichText::new(workspace_label)
                                .strong()
                                .small()
                                .color(to_color(palette.accent)),
                        )
                        .on_hover_text("Abrir seletor de pastas do PC (Ctrl+O)")
                        .clicked()
                    {
                        self.spawn_folder_picker(ctx.clone());
                    }

                    if let Some((pill, hover)) = branch_pill
                        && ui
                            .small_button(
                                RichText::new(pill)
                                    .monospace()
                                    .small()
                                    .color(to_color(palette.accent_secondary)),
                            )
                            .on_hover_text(hover)
                            .clicked()
                    {
                        self.settings.show_sidebar = true;
                        self.sidebar_tab = SidebarTab::Git;
                    }

                    if let Some(fw) = self.workspace_frameworks.first() {
                        Frame::new()
                            .fill(to_color(palette.bg_elevated))
                            .stroke(Stroke::new(0.5, to_color(palette.border)))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(fw.display_name())
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                );
                            });
                    }

                    ui.separator();
                    if !self.debug_state.configs.is_empty() {
                        let current_cfg = self
                            .debug_state
                            .active_config()
                            .map_or("Alvo", |c| c.name.as_str())
                            .to_owned();
                        egui::ComboBox::from_id_salt("creatingj_run_cfg_top")
                            .selected_text(RichText::new(current_cfg).small())
                            .width(135.0)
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
                    if ui
                        .small_button(
                            RichText::new("▶ Run")
                                .small()
                                .strong()
                                .color(to_color(palette.success)),
                        )
                        .on_hover_text("Executar projeto no Terminal")
                        .clicked()
                    {
                        self.start_active_run(ctx.clone());
                    }
                    if ui
                        .small_button(
                            RichText::new("● Debug")
                                .small()
                                .strong()
                                .color(to_color(palette.danger)),
                        )
                        .on_hover_text("Iniciar modo Debug (F5)")
                        .clicked()
                    {
                        self.start_active_debug(ctx.clone());
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if ui
                            .small_button("Config")
                            .on_hover_text("Configurações (Ctrl+,)")
                            .clicked()
                        {
                            self.palette_state.open(ModalKind::Settings, &self.settings);
                        }
                        if ui
                            .small_button(self.settings.theme.short_label())
                            .on_hover_text("Alternar tema CreatingJ")
                            .clicked()
                        {
                            self.settings.theme = self.settings.theme.toggled();
                        }
                        if ui
                            .small_button("Cmd")
                            .on_hover_text("Paleta de Comandos (Ctrl+Shift+P)")
                            .clicked()
                        {
                            self.palette_state
                                .open(ModalKind::CommandPalette, &self.settings);
                        }
                        ui.separator();
                        if ui
                            .selectable_label(
                                self.settings.layout_mode == WorkspaceLayoutMode::Agent,
                                "Agente",
                            )
                            .clicked()
                        {
                            self.apply_layout_mode(WorkspaceLayoutMode::Agent);
                        }
                        if ui
                            .selectable_label(
                                self.settings.layout_mode == WorkspaceLayoutMode::Editor,
                                "Editor",
                            )
                            .clicked()
                        {
                            self.apply_layout_mode(WorkspaceLayoutMode::Editor);
                        }
                    });
                });
            });
    }

    fn render_tool_rail(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let ctx = ui.ctx().clone();
        egui::Panel::left("creatingj_tool_rail")
            .exact_size(44.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::symmetric(3, 6)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (tab, label, tip) in [
                        (SidebarTab::Explorer, "Arq", "Arquivos (Ctrl+B)"),
                        (SidebarTab::Outline, "Out", "Outline de Símbolos (Ctrl+Shift+O)"),
                        (SidebarTab::Search, "Bus", "Busca Global no Projeto"),
                        (SidebarTab::Git, "Git", "Git, Commits e Origem de Branch"),
                    ] {
                        let active = self.settings.show_sidebar && self.sidebar_tab == tab;
                        if ui
                            .selectable_label(active, RichText::new(label).small().monospace())
                            .on_hover_text(tip)
                            .clicked()
                        {
                            if active {
                                self.settings.show_sidebar = false;
                            } else {
                                self.settings.show_sidebar = true;
                                self.sidebar_tab = tab;
                            }
                        }
                    }

                    ui.separator();

                    let dbg_active =
                        self.settings.show_bottom_panel && self.bottom_tab == BottomTab::Debug;
                    if ui
                        .selectable_label(dbg_active, RichText::new("Dbg").small().monospace())
                        .on_hover_text("Modo Debug & Breakpoints (F5 / F9)")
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
                    if ui
                        .selectable_label(trm_active, RichText::new("Trm").small().monospace())
                        .on_hover_text("Terminal Integrado (Ctrl+J)")
                        .clicked()
                    {
                        if trm_active {
                            self.settings.show_bottom_panel = false;
                        } else {
                            self.settings.show_bottom_panel = true;
                            self.bottom_tab = BottomTab::Terminal;
                        }
                    }

                    if ui
                        .selectable_label(
                            self.settings.show_ai_panel,
                            RichText::new("IA").small().monospace(),
                        )
                        .on_hover_text("Assistente IA & Agente (Ctrl+L)")
                        .clicked()
                    {
                        self.settings.show_ai_panel = !self.settings.show_ai_panel;
                    }

                    if ui
                        .small_button(RichText::new("Tsk").small().monospace())
                        .on_hover_text("Executar Tarefas do Projeto (Ctrl+Shift+B)")
                        .clicked()
                    {
                        self.palette_state
                            .open(ModalKind::TasksRunner, &self.settings);
                    }

                    if ui
                        .small_button(RichText::new("Dir").small().monospace())
                        .on_hover_text("Abrir Pasta do PC (Ctrl+O)")
                        .clicked()
                    {
                        self.spawn_folder_picker(ctx);
                    }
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
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::symmetric(10, 2)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let (conn_label, conn_color) = if let Some(user) = &self.ai_state.user {
                        (
                            format!("● CreatingJ: {}", user.display_name),
                            to_color(palette.success),
                        )
                    } else {
                        ("● Offline-ready".to_owned(), to_color(palette.accent))
                    };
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
                                    RichText::new("● Modificado")
                                        .small()
                                        .color(to_color(palette.accent)),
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

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_sidebar {
            return;
        }
        let palette = self.settings.theme.palette();
        let mut pending_action: Option<SidebarAction> = None;
        let mut jump_line: Option<usize> = None;

        egui::Panel::left("creatingj_sidebar")
            .default_size(258.0)
            .min_size(198.0)
            .max_size(440.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Explorer, "Arquivos");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Outline, "Outline");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Search, "Busca");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Git, "Git");
                });
                ui.separator();

                match self.sidebar_tab {
                    SidebarTab::Explorer => {
                        pending_action = render_explorer_tab(
                            ui,
                            &mut self.file_filter,
                            &mut self.explorer_crud,
                            &mut self.workspace_tree,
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
                                GitUiAction::Notice(msg) => {
                                    pending_action = Some(SidebarAction::Notice(msg));
                                }
                            }
                        }
                    }
                }
            });

        if let Some(line) = jump_line {
            self.jump_active_to_line(line);
        }
        if let Some(action) = pending_action {
            match action {
                SidebarAction::PickFolder => self.spawn_folder_picker(ui.ctx().clone()),
                SidebarAction::PickFile => self.spawn_file_picker(ui.ctx().clone()),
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

    fn render_ai_panel(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_ai_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        let active_tab = self.active_tab.and_then(|i| self.tabs.get(i));
        let workspace_root = self.workspace_tree.as_ref().map(LazyFileTree::root);
        let mut agent_action: Option<AgentUiAction> = None;

        egui::Panel::right("creatingj_ai_panel")
            .default_size(336.0)
            .min_size(250.0)
            .max_size(560.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(10)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.right_tab, RightPanelTab::Chat, "Chat IA");
                    ui.selectable_value(&mut self.right_tab, RightPanelTab::Agent, "Agente");
                    ui.selectable_value(&mut self.right_tab, RightPanelTab::Memories, "Memórias");
                    ui.selectable_value(&mut self.right_tab, RightPanelTab::RemoteTasks, "Tarefas");
                });
                ui.separator();

                match self.right_tab {
                    RightPanelTab::Chat => render_ai_sidebar(
                        ui,
                        &mut self.ai_state,
                        &self.settings.platform,
                        active_tab,
                        palette,
                    ),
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

        if let Some(AgentUiAction::RunApprovedCommand(cmd)) = agent_action
            && let Some(root) = self.workspace_tree.as_ref().map(|t| t.root().to_path_buf())
        {
            let ctx = ui.ctx().clone();
            self.settings.show_bottom_panel = true;
            self.bottom_tab = BottomTab::Terminal;
            if let Err(err) = self.terminal.run_command(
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

    fn render_bottom_panel(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_bottom_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::bottom("creatingj_bottom_panel")
            .default_size(175.0)
            .min_size(100.0)
            .resizable(true)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Terminal, "Terminal");
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Debug, "Debug");
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Problems, "Problemas");
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Output, "Diff / Saída");
                });
                ui.separator();
                match self.bottom_tab {
                    BottomTab::Terminal => {
                        let root = self.workspace_tree.as_ref().map(LazyFileTree::root);
                        if let Some(msg) = render_terminal_tab(
                            ui,
                            &self.terminal,
                            &mut self.terminal_input,
                            root,
                            palette,
                        ) {
                            self.status_notice = Some(msg);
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
                                DebugUiAction::Notice(msg) => self.status_notice = Some(msg),
                            }
                        }
                    }
                    BottomTab::Problems => self.render_problems_tab(ui, palette),
                    BottomTab::Output => render_colored_diff(ui, &self.output_text, palette),
                }
            });
    }

    fn render_problems_tab(
        &mut self,
        ui: &mut egui::Ui,
        palette: creatingj_settings::ThemePalette,
    ) {
        let mut jump_target: Option<(PathBuf, usize, usize)> = None;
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
                            if ui
                                .selectable_label(false, RichText::new(label).small().color(color))
                                .clicked()
                                && let Some(path) = file_uri_to_path(&d.uri)
                            {
                                jump_target = Some((path, d.line, d.character));
                            }
                        }
                    });
            }
        }

        if let Some((path, line, col)) = jump_target {
            self.open_file_at(path, Some(line), Some(col));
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
                    .fill(to_color(palette.bg_editor))
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| {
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
        let mut request_save_as = false;
        if is_primary && self.palette_state.kind == ModalKind::None && !self.inline_ai.open {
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
                    ui.add_space(24.0);
                    if let Some(tex) = &self.mascot_texture {
                        ui.image((tex.id(), Vec2::splat(80.0)));
                        ui.add_space(8.0);
                    }
                    ui.label(
                        RichText::new("CreatingJ Studio")
                            .font(FontId::proportional(22.0))
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(TAGLINE)
                            .font(FontId::proportional(13.0))
                            .color(to_color(palette.accent)),
                    );
                    ui.add_space(16.0);

                    Frame::new()
                        .fill(to_color(palette.bg_panel))
                        .stroke(Stroke::new(1.0, to_color(palette.border)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            ui.set_width(480.0);
                            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .button(
                                            RichText::new("Abrir Pasta... (Ctrl+O)")
                                                .strong()
                                                .color(to_color(palette.accent)),
                                        )
                                        .clicked()
                                    {
                                        self.spawn_folder_picker(ctx.clone());
                                    }
                                    if ui.button("Abrir Arquivo...").clicked() {
                                        self.spawn_file_picker(ctx.clone());
                                    }
                                    if ui.button("Novo Buffer (Ctrl+N)").clicked() {
                                        self.open_new_scratch_editor();
                                    }
                                    if ui.button("Comandos").clicked() {
                                        self.palette_state
                                            .open(ModalKind::CommandPalette, &self.settings);
                                    }
                                });
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "Dica: arraste qualquer pasta ou arquivo do Explorer para esta janela.",
                                    )
                                    .small()
                                    .color(to_color(palette.text_muted)),
                                );

                                if !self.settings.recent_workspaces.is_empty() {
                                    ui.add_space(10.0);
                                    ui.separator();
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("PROJETOS RECENTES")
                                            .small()
                                            .strong()
                                            .color(to_color(palette.accent_secondary)),
                                    );
                                    ui.add_space(4.0);
                                    for recent in &self.settings.recent_workspaces {
                                        let pb = PathBuf::from(recent);
                                        let name = pb
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or(recent.as_str())
                                            .to_owned();
                                        ui.horizontal(|ui| {
                                            if ui
                                                .selectable_label(
                                                    false,
                                                    RichText::new(name)
                                                        .strong()
                                                        .small()
                                                        .color(to_color(palette.text_primary)),
                                                )
                                                .clicked()
                                            {
                                                open_recent = Some(pb);
                                            }
                                            ui.label(
                                                RichText::new(recent)
                                                    .small()
                                                    .monospace()
                                                    .color(to_color(palette.text_muted)),
                                            );
                                        });
                                    }
                                }

                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "ATALHOS · 57 linguagens · 32 frameworks · Tasks · 0% CPU idle",
                                    )
                                    .small()
                                    .strong()
                                    .color(to_color(palette.accent_secondary)),
                                );
                                ui.add_space(6.0);
                                egui::Grid::new("creatingj_welcome_shortcuts")
                                    .num_columns(2)
                                    .spacing([18.0, 4.0])
                                    .show(ui, |ui| {
                                        for (key, desc) in [
                                            ("Ctrl+O", "Abrir pasta do projeto (seletor nativo)"),
                                            ("Ctrl+P / Ctrl+E", "Quick Open (:linha) / Abas abertas"),
                                            ("Ctrl+Shift+P", "Paleta de Comandos completa"),
                                            ("Ctrl+Shift+B", "Executar Tasks (Cargo, Maven, npm, Make)"),
                                            ("Ctrl+Shift+O", "Outline de símbolos do arquivo"),
                                            ("Ctrl+F / Ctrl+H", "Buscar / Buscar e Substituir no arquivo"),
                                            ("Ctrl+Shift+H", "Buscar e Substituir Global no workspace"),
                                            ("Ctrl+K", "Inline IA (editar trecho com preview)"),
                                            ("Ctrl+D / Alt+Click", "Multi-Cursor real (Ctrl+Shift+L todas)"),
                                            ("Ctrl+Shift+[ / ]", "Code Folding (recolher / expandir bloco)"),
                                            ("Ctrl+Space / F12", "Autocomplete LSP / Ir para Definição"),
                                            ("Ctrl+/  ·  Alt+↑↓", "Comentar linha  ·  Mover linha"),
                                            ("Ctrl+\\  ·  Ctrl+,", "Split View  ·  Configurações"),
                                        ] {
                                            ui.label(
                                                RichText::new(key)
                                                    .monospace()
                                                    .small()
                                                    .color(to_color(palette.accent)),
                                            );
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
            .fill(to_color(palette.bg_app))
            .stroke(Stroke::new(0.5, to_color(palette.border)))
            .inner_margin(Margin::symmetric(6, 3))
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("creatingj_tab_bar")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (idx, tab) in self.tabs.iter().enumerate() {
                                let is_active = self.active_tab == Some(idx);
                                let is_secondary =
                                    self.split_enabled && self.secondary_tab == Some(idx);
                                let bg = if is_active {
                                    to_color(palette.bg_editor)
                                } else {
                                    to_color(palette.bg_app)
                                };
                                let border = if is_active {
                                    Stroke::new(1.0, to_color(palette.accent))
                                } else if is_secondary {
                                    Stroke::new(1.0, to_color(palette.accent_secondary))
                                } else {
                                    Stroke::new(0.5, to_color(palette.border))
                                };
                                Frame::new()
                                    .fill(bg)
                                    .stroke(border)
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            ui.label(
                                                RichText::new(tab.language.short_badge())
                                                    .monospace()
                                                    .small()
                                                    .strong()
                                                    .color(to_color(tab.language.badge_color())),
                                            );
                                            let title = if tab.editor.is_dirty() {
                                                format!("{} ●", tab.editor.title())
                                            } else {
                                                tab.editor.title()
                                            };
                                            let text_color = if is_active {
                                                to_color(palette.text_primary)
                                            } else {
                                                to_color(palette.text_muted)
                                            };
                                            let resp = ui.selectable_label(
                                                false,
                                                RichText::new(title).small().color(text_color),
                                            );
                                            if resp.clicked() {
                                                self.active_tab = Some(idx);
                                            } else if resp.middle_clicked() {
                                                to_close = Some(idx);
                                            }
                                            if ui
                                                .small_button(
                                                    RichText::new("×")
                                                        .small()
                                                        .color(to_color(palette.text_muted)),
                                                )
                                                .clicked()
                                            {
                                                to_close = Some(idx);
                                            }
                                        });
                                    });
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
