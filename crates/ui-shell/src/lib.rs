mod agent_panel_view;
mod ai_panel_view;
mod editor_view;
mod git_terminal_view;
mod sidebar_view;

use agent_panel_view::{
    AgentAndTasksState, AgentUiAction, RightPanelTab, render_agent_tab, render_remote_tasks_tab,
};
use ai_panel_view::{AiPanelState, render_ai_sidebar};

use creatingj_lsp_client::{
    DiagnosticSeverity, LspClient, default_server_for_language, file_uri_to_path,
};
use creatingj_settings::{Rgb, StudioSettings, ThemeKind};
use creatingj_syntax::LanguageId;
use creatingj_telemetry::LatencyTracker;
use creatingj_terminal::TerminalSession;
use creatingj_text_buffer::Point;
use creatingj_text_editor::TextEditor;
use creatingj_workspace::LazyFileTree;
use editor_view::{OpenTab, handle_editor_events, paint_virtualized_rows, render_conflict_banner};
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontId, Frame, Layout, Margin, RichText,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use git_terminal_view::{GitUiAction, GitUiState, render_git_tab, render_terminal_tab};
use sidebar_view::{SearchState, SidebarAction, render_explorer_tab, render_search_tab};
use std::path::PathBuf;
use std::time::Instant;

pub const TAGLINE: &str = "Não existe limite para sua imaginação.";
const MASCOT_PNG: &[u8] = include_bytes!("../../../assets/creatingj-mascot.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Search,
    Git,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Terminal,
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

pub struct StudioShellApp {
    settings: StudioSettings,
    workspace_tree: Option<LazyFileTree>,
    workspace_input: String,
    file_filter: String,
    search: SearchState,
    ai_state: AiPanelState,
    agent_state: AgentAndTasksState,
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
            workspace_input: String::new(),
            file_filter: String::new(),
            search: SearchState::default(),
            ai_state: AiPanelState::default(),
            agent_state: AgentAndTasksState::default(),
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
        }
        app
    }

    pub fn open_workspace(&mut self, root: PathBuf) {
        self.stop_lsp();
        self.terminal.cancel();
        match LazyFileTree::open(root) {
            Ok(tree) => {
                self.workspace_input = tree.root().display().to_string();
                self.git_state.refresh(tree.root());
                self.workspace_tree = Some(tree);
                self.status_notice = Some("Workspace aberto em modo lazy.".to_owned());
            }
            Err(err) => {
                self.status_notice = Some(format!("Erro ao abrir workspace: {err}"));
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
                self.tabs.push(OpenTab::from_editor(editor));
                self.active_tab = Some(self.tabs.len() - 1);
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
        let sample = "// CreatingJ Studio — Editor Rope Virtualizado + Syntax Highlighting\n// Não existe limite para sua imaginação.\n\n#[derive(Debug)]\nstruct Projeto {\n    nome: String,\n    ativo: bool,\n}\n\nfn main() {\n    let studio = Projeto {\n        nome: \"CreatingJ\".to_owned(),\n        ativo: true,\n    };\n    println!(\"{studio:?}\");\n}\n";
        self.tabs.push(OpenTab::from_editor_with_language(
            TextEditor::from_text(sample, None),
            LanguageId::Rust,
        ));
        self.active_tab = Some(self.tabs.len() - 1);
        self.status_notice = Some("Novo buffer Rust aberto.".to_owned());
    }

    fn ensure_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme == Some(self.settings.theme) {
            return;
        }
        let palette = self.settings.theme.palette();
        let mut visuals = match self.settings.theme {
            ThemeKind::Dark => egui::Visuals::dark(),
            ThemeKind::Light => egui::Visuals::light(),
        };

        visuals.panel_fill = to_color(palette.bg_panel);
        visuals.window_fill = to_color(palette.bg_app);
        visuals.extreme_bg_color = to_color(palette.bg_editor);
        visuals.faint_bg_color = to_color(palette.bg_elevated);
        visuals.widgets.noninteractive.bg_fill = to_color(palette.bg_panel);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, to_color(palette.border));
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, to_color(palette.text_primary));
        visuals.widgets.inactive.bg_fill = to_color(palette.bg_elevated);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, to_color(palette.border));
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, to_color(palette.accent));
        visuals.selection.bg_fill = to_color(palette.accent).linear_multiply(0.28);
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

    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let workspace_label = self
            .workspace_tree
            .as_ref()
            .and_then(|t| t.root().file_name())
            .and_then(|n| n.to_str())
            .map_or_else(|| "Nenhum workspace aberto".to_owned(), ToOwned::to_owned);

        egui::Panel::top("creatingj_top_bar")
            .exact_size(34.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_app))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::symmetric(10, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("CreatingJ Studio")
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.separator();
                    ui.label(RichText::new(workspace_label).color(to_color(palette.text_muted)));
                    ui.separator();
                    if ui.button("Novo Arquivo").clicked() {
                        self.open_new_scratch_editor();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let theme_label = match self.settings.theme {
                            ThemeKind::Dark => "Tema: Dark",
                            ThemeKind::Light => "Tema: Light",
                        };
                        if ui.button(theme_label).clicked() {
                            self.settings.theme = self.settings.theme.toggled();
                        }
                        if ui
                            .selectable_label(self.settings.show_ai_panel, "IA")
                            .clicked()
                        {
                            self.settings.show_ai_panel = !self.settings.show_ai_panel;
                        }
                        if ui
                            .selectable_label(self.settings.show_bottom_panel, "Terminal")
                            .clicked()
                        {
                            self.settings.show_bottom_panel = !self.settings.show_bottom_panel;
                        }
                        if ui
                            .selectable_label(self.settings.show_sidebar, "Explorer")
                            .clicked()
                        {
                            self.settings.show_sidebar = !self.settings.show_sidebar;
                        }
                    });
                });
            });
    }

    fn render_status_bar(&self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let active = self.active_tab.and_then(|i| self.tabs.get(i));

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
                    ui.label(
                        RichText::new("Offline-ready")
                            .small()
                            .color(to_color(palette.success)),
                    );
                    if let Some(notice) = &self.status_notice {
                        ui.separator();
                        ui.label(
                            RichText::new(notice)
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let right_text = if let Some(tab) = active {
                            let ed = &tab.editor;
                            let pt = ed.cursor_point();
                            let dirty_flag = if ed.is_dirty() { "Modificado | " } else { "" };
                            format!(
                                "{}Ln {}, Col {} | {} | {} linhas | {} | UTF-8 | Frame: {:.2} ms",
                                dirty_flag,
                                pt.line + 1,
                                pt.col + 1,
                                tab.language.display_name(),
                                ed.len_lines(),
                                ed.line_ending().as_label(),
                                self.frame_tracker.last_ms()
                            )
                        } else {
                            format!(
                                "Frame: {:.2} ms | UTF-8 | Reativo (0% CPU idle)",
                                self.frame_tracker.last_ms()
                            )
                        };
                        ui.label(
                            RichText::new(right_text)
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    });
                });
            });
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        if !self.settings.show_sidebar {
            return;
        }
        let palette = self.settings.theme.palette();
        let mut pending_action: Option<SidebarAction> = None;

        egui::Panel::left("creatingj_sidebar")
            .default_size(250.0)
            .min_size(190.0)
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
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Search, "Busca");
                    ui.selectable_value(&mut self.sidebar_tab, SidebarTab::Git, "Git");
                });
                ui.separator();

                match self.sidebar_tab {
                    SidebarTab::Explorer => {
                        pending_action = render_explorer_tab(
                            ui,
                            &mut self.workspace_input,
                            &mut self.file_filter,
                            &mut self.workspace_tree,
                            palette,
                        );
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
                        if let Some(git_action) =
                            render_git_tab(ui, &mut self.git_state, root, palette)
                        {
                            match git_action {
                                GitUiAction::ShowDiff(diff) => {
                                    self.output_text = diff;
                                    self.settings.show_bottom_panel = true;
                                    self.bottom_tab = BottomTab::Output;
                                }
                                GitUiAction::Notice(msg) => {
                                    pending_action = Some(SidebarAction::Notice(msg));
                                }
                            }
                        }
                    }
                }
            });

        if let Some(action) = pending_action {
            match action {
                SidebarAction::OpenWorkspace(path) => self.open_workspace(path),
                SidebarAction::OpenFile { path, line, col } => self.open_file_at(path, line, col),
                SidebarAction::Notice(msg) => self.status_notice = Some(msg),
            }
        }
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
            .default_size(330.0)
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
            .default_size(170.0)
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
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Problems, "Problemas");
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::Output, "Saída");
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
                    BottomTab::Problems => self.render_problems_tab(ui, palette),
                    BottomTab::Output => {
                        egui::ScrollArea::vertical()
                            .id_salt("creatingj_output_scroll")
                            .show(ui, |ui| {
                                let text = if self.output_text.is_empty() {
                                    "Logs redigidos e visualização de Git Diff aparecerão aqui."
                                } else {
                                    &self.output_text
                                };
                                ui.label(
                                    RichText::new(text)
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.text_primary)),
                                );
                            });
                    }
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

    fn render_center_workspace(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_editor))
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| {
                if self.tabs.is_empty() {
                    self.render_welcome_screen(ui);
                } else {
                    self.render_editor_tabs(ui);
                    if let Some(idx) = self.active_tab
                        && let Some(tab) = self.tabs.get_mut(idx)
                    {
                        if let Some(msg) = render_conflict_banner(ui, tab, palette) {
                            self.status_notice = Some(msg);
                        }
                        if let Some(msg) = handle_editor_events(ui, tab, &self.settings.editor) {
                            self.status_notice = Some(msg);
                        }
                        paint_virtualized_rows(
                            ui,
                            idx,
                            &mut tab.editor,
                            tab.language,
                            self.settings.theme,
                            &self.settings.editor,
                            palette,
                        );
                    }
                }
            });
    }

    fn render_welcome_screen(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            if let Some(tex) = &self.mascot_texture {
                ui.image((tex.id(), Vec2::splat(112.0)));
                ui.add_space(12.0);
            }
            ui.label(
                RichText::new("CreatingJ Studio")
                    .font(FontId::proportional(24.0))
                    .strong()
                    .color(to_color(palette.text_primary)),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(TAGLINE)
                    .font(FontId::proportional(14.0))
                    .color(to_color(palette.text_muted)),
            );
            ui.add_space(20.0);

            if ui.button("Criar Novo Arquivo no Editor").clicked() {
                self.open_new_scratch_editor();
            }
            ui.add_space(16.0);

            Frame::new()
                .fill(to_color(palette.bg_panel))
                .stroke(Stroke::new(1.0, to_color(palette.border)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(
                        RichText::new("CreatingJ Studio — Workspace Lazy + Editor Rope")
                            .strong()
                            .color(to_color(palette.accent)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "• Árvore lazy de arquivos: abre pastas enormes sem travar\n• Detecção de conflito externo antes de sobrescrever no disco\n• Busca incremental em segundo plano ignorando binários e segredos",
                        )
                        .color(to_color(palette.text_primary)),
                    );
                });
        });
    }

    fn render_editor_tabs(&mut self, ui: &mut egui::Ui) {
        let palette = self.settings.theme.palette();
        let mut to_close: Option<usize> = None;

        Frame::new()
            .fill(to_color(palette.bg_app))
            .stroke(Stroke::new(1.0, to_color(palette.border)))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (idx, tab) in self.tabs.iter().enumerate() {
                        let is_active = self.active_tab == Some(idx);
                        let label = if tab.editor.is_dirty() {
                            format!("{} *", tab.editor.title())
                        } else {
                            tab.editor.title()
                        };
                        if ui.selectable_label(is_active, label).clicked() {
                            self.active_tab = Some(idx);
                        }
                        if ui.small_button("x").clicked() {
                            to_close = Some(idx);
                        }
                        ui.add_space(6.0);
                    }
                });
            });

        if let Some(idx) = to_close {
            self.tabs.remove(idx);
            self.active_tab = if self.tabs.is_empty() {
                None
            } else {
                Some(idx.min(self.tabs.len() - 1))
            };
        }
    }
}

impl eframe::App for StudioShellApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let start = Instant::now();
        let ctx = ui.ctx().clone();
        self.ensure_theme(&ctx);
        self.ensure_mascot_texture(&ctx);
        self.search.poll_results();
        self.ai_state.poll_events();
        self.agent_state.poll_events();

        self.render_top_bar(ui);
        self.render_status_bar(ui);
        self.render_sidebar(ui);
        self.render_ai_panel(ui);
        self.render_bottom_panel(ui);
        self.render_center_workspace(ui);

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
