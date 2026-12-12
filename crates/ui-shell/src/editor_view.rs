use crate::to_color;
use creatingj_settings::{EditorSettings, ThemeKind, ThemePalette};
use creatingj_syntax::{
    FrameworkId, LanguageId, LexerState, detect_file_framework, highlight_line, token_color,
};
use creatingj_text_buffer::Point;
use creatingj_text_editor::TextEditor;
use creatingj_workspace::FileStamp;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Event, FontId, Frame, Key, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, Vec2,
};
use std::path::Path;

pub struct OpenTab {
    pub editor: TextEditor,
    pub language: LanguageId,
    pub framework: Option<FrameworkId>,
    pub disk_stamp: Option<FileStamp>,
    pub external_conflict: bool,
}

impl OpenTab {
    pub fn from_editor(editor: TextEditor) -> Self {
        let first_line = editor.buffer().line_text_without_newline(0);
        let head_sample = sample_head_lines(&editor, 25);
        let first_opt = (!first_line.is_empty()).then_some(first_line.as_str());
        let language = LanguageId::detect(editor.file_path(), first_opt);
        let framework = detect_file_framework(editor.file_path(), &head_sample);
        let disk_stamp = editor.file_path().and_then(|p| FileStamp::capture(p).ok());
        Self {
            editor,
            language,
            framework,
            disk_stamp,
            external_conflict: false,
        }
    }

    pub fn from_editor_with_language(editor: TextEditor, language: LanguageId) -> Self {
        let mut tab = Self::from_editor(editor);
        tab.language = language;
        tab
    }

    pub fn try_save_checked(&mut self, force_overwrite: bool) -> Result<SaveOutcome, String> {
        let Some(path) = self.editor.file_path().map(ToOwned::to_owned) else {
            return Ok(SaveOutcome::NoPath);
        };
        if !force_overwrite
            && let Some(stamp) = &self.disk_stamp
            && stamp.has_external_change(&path)
        {
            self.external_conflict = true;
            return Ok(SaveOutcome::ExternalConflict);
        }
        self.editor.save().map_err(|e| e.to_string())?;
        self.disk_stamp = FileStamp::capture(&path).ok();
        self.external_conflict = false;
        Ok(SaveOutcome::Saved)
    }

    pub fn reload_from_disk(&mut self) -> Result<(), String> {
        let Some(path) = self.editor.file_path().map(ToOwned::to_owned) else {
            return Ok(());
        };
        let reloaded = TextEditor::open_file(path.clone()).map_err(|e| e.to_string())?;
        self.editor = reloaded;
        self.disk_stamp = FileStamp::capture(&path).ok();
        self.external_conflict = false;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    NoPath,
    ExternalConflict,
}

pub fn render_breadcrumb_bar(
    ui: &mut egui::Ui,
    tab: &OpenTab,
    workspace_root: Option<&Path>,
    lsp_active: Option<&str>,
    palette: ThemePalette,
) -> bool {
    let mut toggle_lsp = false;
    Frame::new()
        .fill(to_color(palette.bg_editor))
        .stroke(Stroke::new(0.5, to_color(palette.border)))
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let crumbs = match (tab.editor.file_path(), workspace_root) {
                    (Some(file), Some(root)) => file
                        .strip_prefix(root)
                        .unwrap_or(file)
                        .to_string_lossy()
                        .replace(['/', '\\'], " › "),
                    (Some(file), None) => file.to_string_lossy().replace(['/', '\\'], " › "),
                    (None, _) => tab.editor.title(),
                };
                ui.label(
                    RichText::new(crumbs)
                        .small()
                        .color(to_color(palette.text_muted)),
                );

                if let Some(fw) = tab.framework {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(to_color(palette.accent).linear_multiply(0.14))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(fw.display_name())
                                    .small()
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                        });
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let lsp_text = lsp_active
                        .map_or_else(|| "LSP: off".to_owned(), |name| format!("LSP: {name}"));
                    let lsp_color = if lsp_active.is_some() {
                        to_color(palette.success)
                    } else {
                        to_color(palette.text_muted)
                    };
                    if ui
                        .small_button(RichText::new(lsp_text).small().color(lsp_color))
                        .clicked()
                    {
                        toggle_lsp = true;
                    }
                    ui.label(
                        RichText::new(tab.language.display_name())
                            .small()
                            .color(to_color(tab.language.badge_color())),
                    );
                });
            });
        });
    toggle_lsp
}

fn sample_head_lines(editor: &TextEditor, max_lines: usize) -> String {
    let mut out = String::new();
    let count = editor.len_lines().min(max_lines);
    for idx in 0..count {
        let line = editor.buffer().line_text_without_newline(idx);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

pub fn render_conflict_banner(
    ui: &mut egui::Ui,
    tab: &mut OpenTab,
    palette: ThemePalette,
) -> Option<String> {
    if !tab.external_conflict {
        return None;
    }
    let mut notice = None;
    Frame::new()
        .fill(to_color(palette.warning).linear_multiply(0.18))
        .stroke(Stroke::new(1.0, to_color(palette.warning)))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        "Conflito externo: este arquivo foi alterado no disco por outro processo.",
                    )
                    .strong()
                    .color(to_color(palette.text_primary)),
                );
                if ui.button("Recarregar do disco").clicked() {
                    match tab.reload_from_disk() {
                        Ok(()) => notice = Some("Arquivo recarregado do disco.".to_owned()),
                        Err(err) => notice = Some(format!("Erro ao recarregar: {err}")),
                    }
                }
                if ui.button("Sobrescrever disco").clicked() {
                    match tab.try_save_checked(true) {
                        Ok(SaveOutcome::Saved) => {
                            notice = Some("Arquivo sobrescrito no disco com segurança.".to_owned());
                        }
                        Ok(_) => {}
                        Err(err) => notice = Some(format!("Erro ao salvar: {err}")),
                    }
                }
            });
        });
    notice
}

pub fn handle_editor_events(
    ui: &mut egui::Ui,
    tab: &mut OpenTab,
    cfg: &EditorSettings,
) -> Option<String> {
    if ui.ctx().egui_wants_keyboard_input() {
        return None;
    }

    let events = ui.input(|i| i.events.clone());
    let mut clipboard_out: Option<String> = None;
    let mut notice: Option<String> = None;

    for event in events {
        match event {
            Event::Text(text) => {
                if !text.chars().all(char::is_control) {
                    tab.editor.insert_text(&text);
                }
            }
            Event::Paste(text) => tab.editor.insert_text(&text),
            Event::Copy => {
                let selected = tab.editor.selected_text();
                if !selected.is_empty() {
                    clipboard_out = Some(selected);
                }
            }
            Event::Cut => {
                if let Some(cut) = tab.editor.cut_selected() {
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
                        tab.editor.redo();
                    }
                    Key::Z if cmd => {
                        tab.editor.undo();
                    }
                    Key::Y if cmd => {
                        tab.editor.redo();
                    }
                    Key::A if cmd => {
                        tab.editor.select_all();
                    }
                    Key::S if cmd => match tab.try_save_checked(false) {
                        Ok(SaveOutcome::Saved) => {
                            notice = Some("Arquivo salvo com segurança.".to_owned());
                        }
                        Ok(SaveOutcome::ExternalConflict) => {
                            notice = Some(
                                "Conflito detectado: escolha Recarregar ou Sobrescrever."
                                    .to_owned(),
                            );
                        }
                        Ok(SaveOutcome::NoPath) => {
                            notice = Some("Buffer sem caminho em disco.".to_owned());
                        }
                        Err(err) => notice = Some(format!("Erro ao salvar: {err}")),
                    },
                    Key::Enter => tab.editor.insert_newline_with_indent(),
                    Key::Tab => tab.editor.insert_tab(cfg.tab_size, cfg.insert_spaces),
                    Key::Backspace => tab.editor.backspace(),
                    Key::Delete => tab.editor.delete_forward(),
                    Key::ArrowLeft => tab.editor.move_left(modifiers.shift),
                    Key::ArrowRight => tab.editor.move_right(modifiers.shift),
                    Key::ArrowUp => tab.editor.move_up(1, modifiers.shift),
                    Key::ArrowDown => tab.editor.move_down(1, modifiers.shift),
                    Key::PageUp => tab.editor.move_up(25, modifiers.shift),
                    Key::PageDown => tab.editor.move_down(25, modifiers.shift),
                    Key::Home => tab.editor.move_line_start(modifiers.shift),
                    Key::End => tab.editor.move_line_end(modifiers.shift),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    if let Some(text) = clipboard_out {
        ui.ctx().copy_text(text);
    }
    notice
}

pub fn paint_virtualized_rows(
    ui: &mut egui::Ui,
    active_idx: usize,
    editor: &mut TextEditor,
    language: LanguageId,
    theme: ThemeKind,
    cfg: &EditorSettings,
    palette: ThemePalette,
) {
    let font_id = FontId::monospace(cfg.font_size);
    let row_height = (cfg.font_size * 1.48).round().max(18.0);
    let total_lines = editor.len_lines();
    let gutter_digits = total_lines.to_string().len().max(3);
    let char_width = ui.fonts_mut(|f| f.glyph_width(&font_id, '0'));
    let gutter_width = if cfg.show_line_numbers {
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
            let mut lex_state = LexerState::default();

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

                if cfg.show_line_numbers {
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

                let (spans, next_state) = highlight_line(language, &line.text, lex_state);
                lex_state = next_state;
                paint_highlighted_line(
                    ui,
                    &painter,
                    text_origin_x,
                    rect,
                    &line.text,
                    &spans,
                    theme,
                    &font_id,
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

#[allow(clippy::too_many_arguments)]
fn paint_highlighted_line(
    ui: &egui::Ui,
    painter: &egui::Painter,
    text_origin_x: f32,
    rect: Rect,
    text: &str,
    spans: &[creatingj_syntax::HighlightSpan],
    theme: ThemeKind,
    font_id: &FontId,
) {
    if text.is_empty() {
        return;
    }
    let mut job = LayoutJob::default();
    for span in spans {
        if let Some(slice) = text.get(span.start..span.end) {
            let color = to_color(token_color(theme, span.kind));
            job.append(slice, 0.0, TextFormat::simple(font_id.clone(), color));
        }
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let text_y = rect.center().y - (galley.size().y * 0.5);
    painter.galley(Pos2::new(text_origin_x, text_y), galley, Color32::WHITE);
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
    palette: ThemePalette,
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
