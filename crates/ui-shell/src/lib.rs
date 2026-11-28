use creatingj_settings::{Rgb, StudioSettings, ThemeKind};
use creatingj_telemetry::LatencyTracker;
use creatingj_text_buffer::Point;
use creatingj_text_editor::TextEditor;
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, Event, FontId, Frame, Key, Layout, Margin,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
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
    workspace_path: Option<PathBuf>,
    editors: Vec<TextEditor>,
    active_editor: Option<usize>,
    status_notice: Option<String>,
    sidebar_tab: SidebarTab,
    bottom_tab: BottomTab,
    mascot_texture: Option<TextureHandle>,
    frame_tracker: LatencyTracker,
    applied_theme: Option<ThemeKind>,
}

impl StudioShellApp {
    pub fn new(settings: StudioSettings, initial_path: Option<PathBuf>) -> Self {
        let mut editors = Vec::new();
        let mut active_editor = None;
        let mut workspace_path = None;
        let mut status_notice = None;

        if let Some(path) = initial_path {
            if path.is_file() {
                workspace_path = path.parent().map(PathBuf::from);
                match TextEditor::open_file(path.clone()) {
                    Ok(editor) => {
                        editors.push(editor);
                        active_editor = Some(0);
                    }
                    Err(err) => {
                        status_notice = Some(format!("Erro ao abrir arquivo: {err}"));
                    }
                }
            } else {
                workspace_path = Some(path);
            }
        }

        Self {
            settings,
            workspace_path,
            editors,
            active_editor,
            status_notice,
            sidebar_tab: SidebarTab::Explorer,
            bottom_tab: BottomTab::Terminal,
            mascot_texture: None,
            frame_tracker: LatencyTracker::new(120),
            applied_theme: None,
        }
    }

    pub fn open_new_scratch_editor(&mut self) {
        let sample = "// CreatingJ Studio — Editor Rope Virtualizado (F1)\n// Não existe limite para sua imaginação.\n\nfn main() {\n    println!(\"CreatingJ Studio pronto!\");\n}\n";
        self.editors.push(TextEditor::from_text(sample, None));
        self.active_editor = Some(self.editors.len() - 1);
        self.status_notice =
            Some("Novo buffer aberto (edite à vontade, Ctrl+Z/Ctrl+Y ativos).".to_owned());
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
            .workspace_path
            .as_ref()
            .and_then(|p| p.file_name())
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
        let active = self.active_editor.and_then(|i| self.editors.get(i));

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
                        let right_text = if let Some(ed) = active {
                            let pt = ed.cursor_point();
                            let dirty_flag = if ed.is_dirty() { "Modificado | " } else { "" };
                            format!(
                                "{}Ln {}, Col {} | {} linhas | {} | UTF-8 | Frame: {:.2} ms",
                                dirty_flag,
                                pt.line + 1,
                                pt.col + 1,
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
        egui::Panel::left("creatingj_sidebar")
            .default_size(230.0)
            .min_size(170.0)
            .max_size(420.0)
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
                        ui.label(
                            RichText::new("Árvore lazy de workspace (F2)")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                    SidebarTab::Search => {
                        ui.label(
                            RichText::new("Busca incremental local (F2)")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                    SidebarTab::Git => {
                        ui.label(
                            RichText::new("Status e diff Git (F5)")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                    }
                }
            });
    }

    fn render_ai_panel(&self, ui: &mut egui::Ui) {
        if !self.settings.show_ai_panel {
            return;
        }
        let palette = self.settings.theme.palette();
        egui::Panel::right("creatingj_ai_panel")
            .default_size(300.0)
            .min_size(220.0)
            .max_size(520.0)
            .frame(
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .stroke(Stroke::new(1.0, to_color(palette.border)))
                    .inner_margin(Margin::same(10)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Assistente CreatingJ")
                        .strong()
                        .color(to_color(palette.text_primary)),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "O editor funciona 100% offline. O chat IA e as aprovações do agente se conectam ao backend CreatingJ somente quando você autenticar via PKCE (F6/F7).",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
            });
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
                let placeholder = match self.bottom_tab {
                    BottomTab::Terminal => "PTY local isolado sob demanda (F5).",
                    BottomTab::Problems => "Diagnósticos LSP em tempo real (F4).",
                    BottomTab::Output => "Logs redigidos sem segredos.",
                };
                ui.label(
                    RichText::new(placeholder)
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            });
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
                if self.editors.is_empty() {
                    self.render_welcome_screen(ui);
                } else {
                    self.render_editor_tabs(ui);
                    self.render_virtualized_editor(ui);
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
                        RichText::new("Núcleo F1 — Editor Rope Virtualizado em Rust")
                            .strong()
                            .color(to_color(palette.accent)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "• Buffer Rope O(log N) com preservação de LF/CRLF e Undo/Redo\n• Viewport virtualizado: renderiza apenas linhas visíveis na tela\n• Zero redraw contínuo em repouso (0% CPU idle)",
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
                    for (idx, ed) in self.editors.iter().enumerate() {
                        let is_active = self.active_editor == Some(idx);
                        let label = if ed.is_dirty() {
                            format!("{} *", ed.title())
                        } else {
                            ed.title()
                        };
                        if ui.selectable_label(is_active, label).clicked() {
                            self.active_editor = Some(idx);
                        }
                        if ui.small_button("x").clicked() {
                            to_close = Some(idx);
                        }
                        ui.add_space(6.0);
                    }
                });
            });

        if let Some(idx) = to_close {
            self.editors.remove(idx);
            self.active_editor = if self.editors.is_empty() {
                None
            } else {
                Some(idx.min(self.editors.len() - 1))
            };
        }
    }

    fn handle_editor_events(&mut self, ui: &mut egui::Ui, active_idx: usize) {
        let tab_size = self.settings.editor.tab_size;
        let insert_spaces = self.settings.editor.insert_spaces;
        let events = ui.input(|i| i.events.clone());
        let mut clipboard_out: Option<String> = None;
        let mut save_notice: Option<String> = None;

        if let Some(editor) = self.editors.get_mut(active_idx) {
            for event in events {
                match event {
                    Event::Text(text) => {
                        if !text.chars().all(char::is_control) {
                            editor.insert_text(&text);
                        }
                    }
                    Event::Paste(text) => editor.insert_text(&text),
                    Event::Copy => {
                        let selected = editor.selected_text();
                        if !selected.is_empty() {
                            clipboard_out = Some(selected);
                        }
                    }
                    Event::Cut => {
                        if let Some(cut) = editor.cut_selected() {
                            clipboard_out = Some(cut);
                        }
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let cmd = modifiers.command || modifiers.ctrl;
                        match key {
                            Key::Z if cmd && modifiers.shift => {
                                editor.redo();
                            }
                            Key::Z if cmd => {
                                editor.undo();
                            }
                            Key::Y if cmd => {
                                editor.redo();
                            }
                            Key::A if cmd => {
                                editor.select_all();
                            }
                            Key::S if cmd => match editor.save() {
                                Ok(true) => {
                                    save_notice = Some("Arquivo salvo com segurança.".to_owned());
                                }
                                Ok(false) => {
                                    save_notice = Some(
                                        "Buffer sem caminho em disco (abra um arquivo via CLI para salvar).".to_owned(),
                                    );
                                }
                                Err(err) => save_notice = Some(format!("Erro ao salvar: {err}")),
                            },
                            Key::Enter => editor.insert_newline_with_indent(),
                            Key::Tab => editor.insert_tab(tab_size, insert_spaces),
                            Key::Backspace => editor.backspace(),
                            Key::Delete => editor.delete_forward(),
                            Key::ArrowLeft => editor.move_left(modifiers.shift),
                            Key::ArrowRight => editor.move_right(modifiers.shift),
                            Key::ArrowUp => editor.move_up(1, modifiers.shift),
                            Key::ArrowDown => editor.move_down(1, modifiers.shift),
                            Key::PageUp => editor.move_up(25, modifiers.shift),
                            Key::PageDown => editor.move_down(25, modifiers.shift),
                            Key::Home => editor.move_line_start(modifiers.shift),
                            Key::End => editor.move_line_end(modifiers.shift),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(text) = clipboard_out {
            ui.ctx().copy_text(text);
        }
        if let Some(notice) = save_notice {
            self.status_notice = Some(notice);
        }
    }

    fn render_virtualized_editor(&mut self, ui: &mut egui::Ui) {
        let Some(active_idx) = self.active_editor else {
            return;
        };
        if active_idx >= self.editors.len() {
            return;
        }
        self.handle_editor_events(ui, active_idx);
        self.paint_virtualized_rows(ui, active_idx);
    }

    fn paint_virtualized_rows(&mut self, ui: &mut egui::Ui, active_idx: usize) {
        let palette = self.settings.theme.palette();
        let font_id = FontId::monospace(self.settings.editor.font_size);
        let row_height = (self.settings.editor.font_size * 1.48).round().max(18.0);
        let show_line_numbers = self.settings.editor.show_line_numbers;

        let Some(editor) = self.editors.get_mut(active_idx) else {
            return;
        };

        let total_lines = editor.len_lines();
        let gutter_digits = total_lines.to_string().len().max(3);
        let char_width = ui.fonts_mut(|f| f.glyph_width(&font_id, '0'));
        let gutter_width = if show_line_numbers {
            (gutter_digits as f32 * char_width) + 22.0
        } else {
            10.0
        };
        let cursor_pt = editor.cursor_point();
        let sel_range = editor.selection().range();
        let sel_start_pt = editor.buffer().char_to_point(sel_range.start);
        let sel_end_pt = editor.buffer().char_to_point(sel_range.end);
        let has_selection = !sel_range.is_empty();
        let mut clicked_point: Option<(Point, bool)> = None;

        ScrollArea::both()
            .id_salt(("creatingj_editor_scroll", active_idx))
            .auto_shrink([false, false])
            .show_rows(ui, row_height, total_lines, |ui, row_range| {
                let count = row_range.end.saturating_sub(row_range.start);
                let visible = editor.viewport_lines(row_range.start, count);
                let avail_width = ui.available_width().max(480.0);

                for line in visible {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(avail_width, row_height), Sense::click());
                    let painter = ui.painter_at(rect);

                    if line.is_cursor_line {
                        painter.rect_filled(
                            rect,
                            CornerRadius::ZERO,
                            to_color(palette.bg_elevated).linear_multiply(0.55),
                        );
                    }

                    if show_line_numbers {
                        paint_gutter(
                            &painter,
                            rect,
                            gutter_width,
                            line.line_idx + 1,
                            line.is_cursor_line,
                            &font_id,
                            palette,
                        );
                    }

                    let text_origin_x = rect.min.x + gutter_width + 8.0;
                    if has_selection
                        && line.line_idx >= sel_start_pt.line
                        && line.line_idx <= sel_end_pt.line
                    {
                        paint_selection_span(
                            &painter,
                            rect,
                            text_origin_x,
                            char_width,
                            line.line_idx,
                            line.text.chars().count(),
                            sel_start_pt,
                            sel_end_pt,
                            to_color(palette.accent).linear_multiply(0.32),
                        );
                    }

                    painter.text(
                        Pos2::new(text_origin_x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &line.text,
                        font_id.clone(),
                        to_color(palette.text_primary),
                    );

                    if line.is_cursor_line {
                        let caret_x = text_origin_x + (cursor_pt.col as f32 * char_width);
                        paint_caret(&painter, caret_x, rect, to_color(palette.accent));
                    }

                    if response.clicked()
                        && let Some(pos) = response.interact_pointer_pos()
                    {
                        let rel_x = (pos.x - text_origin_x).max(0.0);
                        let col = (rel_x / char_width.max(1.0)).round() as usize;
                        let shift = ui.input(|i| i.modifiers.shift);
                        clicked_point = Some((
                            Point {
                                line: line.line_idx,
                                col,
                            },
                            shift,
                        ));
                    }
                }
            });

        if let Some((pt, extend)) = clicked_point {
            editor.set_cursor_point(pt, extend);
        }
    }
}

impl eframe::App for StudioShellApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let start = Instant::now();
        let ctx = ui.ctx().clone();
        self.ensure_theme(&ctx);
        self.ensure_mascot_texture(&ctx);

        self.render_top_bar(ui);
        self.render_status_bar(ui);
        self.render_sidebar(ui);
        self.render_ai_panel(ui);
        self.render_bottom_panel(ui);
        self.render_center_workspace(ui);

        self.frame_tracker.record(start.elapsed());
    }
}

fn paint_caret(painter: &egui::Painter, caret_x: f32, rect: Rect, color: Color32) {
    painter.line_segment(
        [
            Pos2::new(caret_x, rect.min.y + 2.0),
            Pos2::new(caret_x, rect.max.y - 2.0),
        ],
        Stroke::new(1.8, color),
    );
}

fn paint_gutter(
    painter: &egui::Painter,
    rect: Rect,
    gutter_width: f32,
    line_number: usize,
    is_cursor_line: bool,
    font_id: &FontId,
    palette: creatingj_settings::ThemePalette,
) {
    let gutter_rect =
        Rect::from_min_max(rect.min, Pos2::new(rect.min.x + gutter_width, rect.max.y));
    painter.rect_filled(gutter_rect, CornerRadius::ZERO, to_color(palette.bg_panel));
    let line_num_color = if is_cursor_line {
        to_color(palette.text_primary)
    } else {
        to_color(palette.text_muted)
    };
    painter.text(
        Pos2::new(rect.min.x + gutter_width - 10.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        line_number.to_string(),
        font_id.clone(),
        line_num_color,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_selection_span(
    painter: &egui::Painter,
    rect: Rect,
    text_origin_x: f32,
    char_width: f32,
    line_idx: usize,
    line_chars: usize,
    sel_start: Point,
    sel_end: Point,
    fill: Color32,
) {
    let col_from = if line_idx == sel_start.line {
        sel_start.col
    } else {
        0
    };
    let col_to = if line_idx == sel_end.line {
        sel_end.col
    } else {
        line_chars.max(1)
    };
    if col_to > col_from {
        let x1 = text_origin_x + (col_from as f32 * char_width);
        let x2 = text_origin_x + (col_to as f32 * char_width);
        let sel_rect = Rect::from_min_max(Pos2::new(x1, rect.min.y), Pos2::new(x2, rect.max.y));
        painter.rect_filled(sel_rect, CornerRadius::ZERO, fill);
    }
}

fn to_color(rgb: Rgb) -> Color32 {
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
