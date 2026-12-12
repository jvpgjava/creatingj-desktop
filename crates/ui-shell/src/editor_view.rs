use crate::to_color;
use creatingj_lsp_client::{Diagnostic, DiagnosticSeverity};
use creatingj_settings::{EditorSettings, ThemeKind, ThemePalette};
use creatingj_syntax::{
    FrameworkId, HighlightSpan, LanguageId, LexerState, OutlineSymbol, detect_file_framework,
    extract_outline_symbols, highlight_line, token_color,
};
use creatingj_text_buffer::Point;
use creatingj_text_editor::TextEditor;
use creatingj_workspace::FileStamp;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Event, FontId, Frame, Key, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, Vec2,
};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Default)]
struct LineHighlightCache {
    buffer_version: u64,
    language: Option<LanguageId>,
    start_line: usize,
    spans_by_row: Vec<Vec<HighlightSpan>>,
}

#[derive(Default)]
struct OutlineCache {
    buffer_version: u64,
    language: Option<LanguageId>,
    symbols: Vec<OutlineSymbol>,
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct BufferFindState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replace_with: String,
    pub case_sensitive: bool,
    pub active_match: usize,
    cached_version: u64,
    cached_query: String,
    cached_case: bool,
    matches: Vec<FindMatch>,
}

#[derive(Debug, Clone, Copy)]
pub struct FindMatch {
    pub line: usize,
    pub col_start: usize,
    pub col_end: usize,
}

impl BufferFindState {
    pub fn open_bar(&mut self, seed: Option<String>, with_replace: bool) {
        self.open = true;
        self.show_replace = with_replace;
        if let Some(text) = seed
            && !text.is_empty()
            && !text.contains('\n')
        {
            self.query = text;
        }
    }

    pub fn close_bar(&mut self) {
        self.open = false;
        self.show_replace = false;
    }

    pub fn ensure_matches(&mut self, editor: &TextEditor) -> &[FindMatch] {
        let ver = editor.buffer().version();
        if self.cached_version == ver
            && self.cached_query == self.query
            && self.cached_case == self.case_sensitive
        {
            return &self.matches;
        }
        self.cached_version = ver;
        self.cached_query.clone_from(&self.query);
        self.cached_case = self.case_sensitive;
        self.matches.clear();

        if self.query.is_empty() {
            self.active_match = 0;
            return &self.matches;
        }

        let needle = if self.case_sensitive {
            self.query.clone()
        } else {
            self.query.to_ascii_lowercase()
        };
        let needle_chars = needle.chars().count();
        let total = editor.len_lines().min(20_000);
        for line_idx in 0..total {
            let line = editor.buffer().line_text_without_newline(line_idx);
            let haystack = if self.case_sensitive {
                line.clone()
            } else {
                line.to_ascii_lowercase()
            };
            let mut byte_offset = 0;
            while let Some(pos) = haystack[byte_offset..].find(&needle) {
                let abs_byte = byte_offset + pos;
                let col_start = haystack[..abs_byte].chars().count();
                self.matches.push(FindMatch {
                    line: line_idx,
                    col_start,
                    col_end: col_start + needle_chars,
                });
                if self.matches.len() >= 2_000 {
                    break;
                }
                byte_offset = abs_byte + needle.len().max(1);
            }
            if self.matches.len() >= 2_000 {
                break;
            }
        }
        if self.active_match >= self.matches.len() {
            self.active_match = 0;
        }
        &self.matches
    }

    pub fn matches_slice(&self) -> &[FindMatch] {
        &self.matches
    }
}

pub struct OpenTab {
    pub editor: TextEditor,
    pub language: LanguageId,
    pub framework: Option<FrameworkId>,
    pub disk_stamp: Option<FileStamp>,
    pub external_conflict: bool,
    pub bookmarks: BTreeSet<usize>,
    pub breakpoints: BTreeSet<usize>,
    pub markdown_preview: bool,
    highlight_cache: LineHighlightCache,
    outline_cache: OutlineCache,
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
            bookmarks: BTreeSet::new(),
            breakpoints: BTreeSet::new(),
            markdown_preview: false,
            highlight_cache: LineHighlightCache::default(),
            outline_cache: OutlineCache::default(),
        }
    }

    pub fn from_editor_with_language(editor: TextEditor, language: LanguageId) -> Self {
        let mut tab = Self::from_editor(editor);
        tab.language = language;
        tab
    }

    pub fn set_language(&mut self, language: LanguageId) {
        self.language = language;
        self.highlight_cache = LineHighlightCache::default();
        self.outline_cache = OutlineCache::default();
    }

    pub fn toggle_breakpoint_at(&mut self, line: usize) -> bool {
        if self.breakpoints.contains(&line) {
            self.breakpoints.remove(&line);
            false
        } else {
            self.breakpoints.insert(line);
            true
        }
    }

    pub fn toggle_bookmark_at_cursor(&mut self) -> bool {
        let line = self.editor.cursor_point().line;
        if self.bookmarks.contains(&line) {
            self.bookmarks.remove(&line);
            false
        } else {
            self.bookmarks.insert(line);
            true
        }
    }

    pub fn jump_next_bookmark(&mut self) -> Option<usize> {
        if self.bookmarks.is_empty() {
            return None;
        }
        let curr = self.editor.cursor_point().line;
        let next = self
            .bookmarks
            .range((curr + 1)..)
            .next()
            .or_else(|| self.bookmarks.iter().next())
            .copied()?;
        self.editor
            .set_cursor_point(Point { line: next, col: 0 }, false);
        Some(next)
    }

    pub fn outline_symbols(&mut self) -> &[OutlineSymbol] {
        let ver = self.editor.buffer().version();
        if self.outline_cache.buffer_version != ver
            || self.outline_cache.language != Some(self.language)
        {
            let text = self.editor.buffer().to_lf_string();
            self.outline_cache.symbols = extract_outline_symbols(self.language, &text);
            self.outline_cache.buffer_version = ver;
            self.outline_cache.language = Some(self.language);
        }
        &self.outline_cache.symbols
    }

    pub fn active_symbol_name(&mut self) -> Option<String> {
        let cursor_line = self.editor.cursor_point().line;
        let symbols = self.outline_symbols();
        symbols
            .iter()
            .rev()
            .find(|s| s.line <= cursor_line)
            .map(|s| s.name.clone())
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

    pub fn save_as_path(&mut self, path: &Path) -> Result<(), String> {
        self.editor
            .save_as(path.to_path_buf())
            .map_err(|e| e.to_string())?;
        self.disk_stamp = FileStamp::capture(path).ok();
        self.external_conflict = false;
        let first_line = self.editor.buffer().line_text_without_newline(0);
        let first_opt = (!first_line.is_empty()).then_some(first_line.as_str());
        self.set_language(LanguageId::detect(Some(path), first_opt));
        Ok(())
    }

    pub fn reload_from_disk(&mut self) -> Result<(), String> {
        let Some(path) = self.editor.file_path().map(ToOwned::to_owned) else {
            return Ok(());
        };
        let reloaded = TextEditor::open_file(path.clone()).map_err(|e| e.to_string())?;
        self.editor = reloaded;
        self.disk_stamp = FileStamp::capture(&path).ok();
        self.external_conflict = false;
        self.highlight_cache = LineHighlightCache::default();
        self.outline_cache = OutlineCache::default();
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    NoPath,
    ExternalConflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreadcrumbAction {
    ToggleLsp,
    OpenSymbols,
    ToggleFind,
    ToggleSplit,
    ToggleMarkdownPreview,
    OpenLanguagePicker,
}

#[allow(clippy::too_many_lines)]
pub fn render_breadcrumb_bar(
    ui: &mut egui::Ui,
    tab: &mut OpenTab,
    workspace_root: Option<&Path>,
    lsp_active: Option<&str>,
    split_active: bool,
    palette: ThemePalette,
) -> Option<BreadcrumbAction> {
    let mut action = None;
    let active_symbol = tab.active_symbol_name();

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

                if let Some(sym) = active_symbol {
                    ui.label(RichText::new("›").small().color(to_color(palette.text_muted)));
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(sym)
                                .small()
                                .strong()
                                .color(to_color(palette.accent_secondary)),
                        )
                        .clicked()
                    {
                        action = Some(BreadcrumbAction::OpenSymbols);
                    }
                }

                if let Some(fw) = tab.framework {
                    ui.add_space(4.0);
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
                    let split_label = if split_active { "Split: on" } else { "Split" };
                    if ui.small_button(split_label).clicked() {
                        action = Some(BreadcrumbAction::ToggleSplit);
                    }
                    if tab.language == LanguageId::Markdown {
                        let md_label = if tab.markdown_preview {
                            "Preview: on"
                        } else {
                            "Preview MD"
                        };
                        if ui.small_button(md_label).clicked() {
                            action = Some(BreadcrumbAction::ToggleMarkdownPreview);
                        }
                    }
                    if ui.small_button("Buscar").clicked() {
                        action = Some(BreadcrumbAction::ToggleFind);
                    }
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
                        action = Some(BreadcrumbAction::ToggleLsp);
                    }
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(tab.language.display_name())
                                .small()
                                .color(to_color(tab.language.badge_color())),
                        )
                        .on_hover_text("Trocar linguagem do arquivo")
                        .clicked()
                    {
                        action = Some(BreadcrumbAction::OpenLanguagePicker);
                    }
                });
            });
        });
    action
}

#[allow(clippy::too_many_lines)]
pub fn render_buffer_find_bar(
    ui: &mut egui::Ui,
    find: &mut BufferFindState,
    editor: &mut TextEditor,
    palette: ThemePalette,
) -> Option<String> {
    if !find.open {
        return None;
    }
    let count = find.ensure_matches(editor).len();
    let mut jump: Option<usize> = None;
    let mut notice = None;

    Frame::new()
        .fill(to_color(palette.bg_panel))
        .stroke(Stroke::new(0.5, to_color(palette.border)))
        .inner_margin(Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Buscar:")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut find.query)
                        .desired_width(210.0)
                        .hint_text("Localizar no arquivo..."),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && count > 0 {
                    find.active_match = (find.active_match + 1) % count;
                    jump = Some(find.active_match);
                }
                ui.toggle_value(&mut find.case_sensitive, "Aa");
                ui.toggle_value(&mut find.show_replace, "Substituir");

                let counter = if find.query.is_empty() {
                    String::new()
                } else if count == 0 {
                    "0 resultados".to_owned()
                } else {
                    format!("{} / {count}", find.active_match + 1)
                };
                ui.label(
                    RichText::new(counter)
                        .small()
                        .monospace()
                        .color(to_color(palette.text_muted)),
                );

                if ui.small_button("Ant").clicked() && count > 0 {
                    find.active_match = if find.active_match == 0 {
                        count - 1
                    } else {
                        find.active_match - 1
                    };
                    jump = Some(find.active_match);
                }
                if ui.small_button("Próx").clicked() && count > 0 {
                    find.active_match = (find.active_match + 1) % count;
                    jump = Some(find.active_match);
                }
                if ui.small_button("×").clicked() {
                    find.close_bar();
                }
            });

            if find.show_replace {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Trocar:")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut find.replace_with)
                            .desired_width(210.0)
                            .hint_text("Novo texto..."),
                    );
                    if ui.small_button("Substituir 1").clicked()
                        && let Some(m) = find.matches_slice().get(find.active_match).copied()
                    {
                        editor.set_cursor_point(
                            Point {
                                line: m.line,
                                col: m.col_start,
                            },
                            false,
                        );
                        editor.set_cursor_point(
                            Point {
                                line: m.line,
                                col: m.col_end,
                            },
                            true,
                        );
                        editor.insert_text(&find.replace_with);
                        notice = Some("1 ocorrência substituída.".to_owned());
                    }
                    if ui.small_button("Substituir Todos").clicked() && !find.query.is_empty() {
                        let replaced = editor.replace_all_occurrences(
                            &find.query,
                            &find.replace_with,
                            find.case_sensitive,
                        );
                        notice = Some(format!("{replaced} ocorrência(s) substituída(s)."));
                    }
                });
            }
        });

    if let Some(idx) = jump
        && let Some(m) = find.matches_slice().get(idx)
    {
        editor.set_cursor_point(
            Point {
                line: m.line,
                col: m.col_start,
            },
            false,
        );
        editor.set_cursor_point(
            Point {
                line: m.line,
                col: m.col_end,
            },
            true,
        );
    }
    notice
}

pub fn render_markdown_preview(ui: &mut egui::Ui, markdown: &str, palette: ThemePalette) {
    ScrollArea::vertical()
        .id_salt("creatingj_md_preview")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .fill(to_color(palette.bg_panel))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    let mut in_code = false;
                    let mut code_buf = String::new();
                    for line in markdown.lines() {
                        let trimmed = line.trim();
                        if trimmed.starts_with("```") {
                            if in_code {
                                Frame::new()
                                    .fill(to_color(palette.bg_editor))
                                    .stroke(Stroke::new(0.5, to_color(palette.border)))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(code_buf.trim_end())
                                                .monospace()
                                                .small()
                                                .color(to_color(palette.accent_secondary)),
                                        );
                                    });
                                code_buf.clear();
                                ui.add_space(6.0);
                            }
                            in_code = !in_code;
                            continue;
                        }
                        if in_code {
                            code_buf.push_str(line);
                            code_buf.push('\n');
                            continue;
                        }
                        if let Some(h1) = trimmed.strip_prefix("# ") {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(h1)
                                    .font(FontId::proportional(20.0))
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                            ui.separator();
                        } else if let Some(h2) = trimmed.strip_prefix("## ") {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(h2)
                                    .font(FontId::proportional(16.0))
                                    .strong()
                                    .color(to_color(palette.text_primary)),
                            );
                        } else if let Some(h3) = trimmed.strip_prefix("### ") {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(h3)
                                    .font(FontId::proportional(14.0))
                                    .strong()
                                    .color(to_color(palette.accent_secondary)),
                            );
                        } else if let Some(quote) = trimmed.strip_prefix("> ") {
                            Frame::new()
                                .fill(to_color(palette.bg_elevated).linear_multiply(0.5))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(quote)
                                            .italics()
                                            .color(to_color(palette.text_muted)),
                                    );
                                });
                        } else if let Some(item) =
                            trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* "))
                        {
                            ui.label(
                                RichText::new(format!("  •  {item}"))
                                    .color(to_color(palette.text_primary)),
                            );
                        } else if trimmed == "---" {
                            ui.separator();
                        } else if trimmed.is_empty() {
                            ui.add_space(4.0);
                        } else {
                            ui.label(RichText::new(line).color(to_color(palette.text_primary)));
                        }
                    }
                });
        });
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

#[allow(clippy::too_many_lines)]
pub fn handle_editor_events(
    ui: &mut egui::Ui,
    tab: &mut OpenTab,
    cfg: &EditorSettings,
) -> (Option<String>, bool) {
    if ui.ctx().egui_wants_keyboard_input() {
        return (None, false);
    }

    let events = ui.input(|i| i.events.clone());
    let mut clipboard_out: Option<String> = None;
    let mut notice: Option<String> = None;
    let mut request_save_as = false;

    for event in events {
        match event {
            Event::Text(text) => {
                if !text.chars().all(char::is_control) {
                    insert_with_smart_pairs(&mut tab.editor, &text);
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
                    Key::D if cmd && modifiers.shift => {
                        tab.editor.duplicate_current_line();
                    }
                    Key::D if cmd => {
                        tab.editor.select_current_word_or_next();
                    }
                    Key::K if cmd && modifiers.shift => {
                        tab.editor.delete_current_line();
                    }
                    Key::Slash if cmd => {
                        tab.editor
                            .toggle_line_comment(tab.language.line_comment_prefix());
                    }
                    Key::S if cmd && modifiers.shift => {
                        request_save_as = true;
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
                            request_save_as = true;
                        }
                        Err(err) => notice = Some(format!("Erro ao salvar: {err}")),
                    },
                    Key::F9 => {
                        let line = tab.editor.cursor_point().line;
                        let added = tab.toggle_breakpoint_at(line);
                        notice = Some(if added {
                            format!("Breakpoint adicionado na linha {}.", line + 1)
                        } else {
                            format!("Breakpoint removido da linha {}.", line + 1)
                        });
                    }
                    Key::F2 if cmd => {
                        let added = tab.toggle_bookmark_at_cursor();
                        notice = Some(if added {
                            "Marcador adicionado na linha.".to_owned()
                        } else {
                            "Marcador removido da linha.".to_owned()
                        });
                    }
                    Key::F2 => {
                        if let Some(line) = tab.jump_next_bookmark() {
                            notice = Some(format!("Pulou para marcador na linha {}.", line + 1));
                        }
                    }
                    Key::Enter => tab
                        .editor
                        .insert_newline_with_indent(cfg.tab_size, cfg.insert_spaces),
                    Key::Tab if modifiers.shift => tab.editor.outdent_current_line(cfg.tab_size),
                    Key::Tab => tab.editor.insert_tab(cfg.tab_size, cfg.insert_spaces),
                    Key::Backspace if cmd => tab.editor.delete_word_backward(),
                    Key::Backspace => tab.editor.backspace(),
                    Key::Delete => tab.editor.delete_forward(),
                    Key::ArrowLeft if cmd => tab.editor.move_word_left(modifiers.shift),
                    Key::ArrowRight if cmd => tab.editor.move_word_right(modifiers.shift),
                    Key::ArrowUp if modifiers.alt => tab.editor.move_current_line_up(),
                    Key::ArrowDown if modifiers.alt && modifiers.shift => {
                        tab.editor.duplicate_current_line();
                    }
                    Key::ArrowDown if modifiers.alt => tab.editor.move_current_line_down(),
                    Key::ArrowLeft => tab.editor.move_left(modifiers.shift),
                    Key::ArrowRight => tab.editor.move_right(modifiers.shift),
                    Key::ArrowUp => tab.editor.move_up(1, modifiers.shift),
                    Key::ArrowDown => tab.editor.move_down(1, modifiers.shift),
                    Key::PageUp => tab.editor.move_up(25, modifiers.shift),
                    Key::PageDown => tab.editor.move_down(25, modifiers.shift),
                    Key::Home if cmd => tab.editor.move_doc_start(modifiers.shift),
                    Key::End if cmd => tab.editor.move_doc_end(modifiers.shift),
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
    (notice, request_save_as)
}

fn insert_with_smart_pairs(editor: &mut TextEditor, text: &str) {
    if editor.selection().is_empty() {
        let pair = match text {
            "(" => Some("()"),
            "[" => Some("[]"),
            "{" => Some("{}"),
            "\"" => Some("\"\""),
            _ => None,
        };
        if let Some(both) = pair {
            editor.insert_text(both);
            editor.move_left(false);
            return;
        }
    }
    editor.insert_text(text);
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn paint_virtualized_rows(
    ui: &mut egui::Ui,
    pane_id: u8,
    active_idx: usize,
    tab: &mut OpenTab,
    find_matches: &[FindMatch],
    active_find_idx: Option<usize>,
    file_diagnostics: &[Diagnostic],
    theme: ThemeKind,
    cfg: &EditorSettings,
    palette: ThemePalette,
) {
    let font_id = FontId::monospace(cfg.font_size);
    let row_height = (cfg.font_size * 1.48).round().max(18.0);
    let total_lines = tab.editor.len_lines();
    let gutter_digits = total_lines.to_string().len().max(3);
    let char_width = ui.fonts_mut(|f| f.glyph_width(&font_id, '0'));
    let gutter_width = if cfg.show_line_numbers {
        (gutter_digits as f32 * char_width) + 28.0
    } else {
        12.0
    };
    let cursor_pt = tab.editor.cursor_point();
    let sel_range = tab.editor.selection().range();
    let sel_start_pt = tab.editor.buffer().char_to_point(sel_range.start);
    let sel_end_pt = tab.editor.buffer().char_to_point(sel_range.end);
    let has_selection = !sel_range.is_empty();
    let bracket_pair = tab.editor.matching_bracket_pair();
    let buf_version = tab.editor.buffer().version();
    let language = tab.language;
    let mut clicked_point: Option<(Point, bool)> = None;
    let mut word_select_at: Option<(usize, usize)> = None;
    let mut toggle_bp_line: Option<usize> = None;

    ScrollArea::both()
        .id_salt(("creatingj_editor_scroll", pane_id, active_idx))
        .auto_shrink([false, false])
        .show_rows(ui, row_height, total_lines, |ui, row_range| {
            let count = row_range.end.saturating_sub(row_range.start);
            let visible = tab.editor.viewport_lines(row_range.start, count);
            let avail_width = ui.available_width().max(480.0);

            let cache_hit = tab.highlight_cache.buffer_version == buf_version
                && tab.highlight_cache.language == Some(language)
                && tab.highlight_cache.start_line == row_range.start
                && tab.highlight_cache.spans_by_row.len() == visible.len();

            if !cache_hit {
                tab.highlight_cache.spans_by_row.clear();
                let mut lex_state = LexerState::default();
                for line in &visible {
                    let (spans, next_state) = highlight_line(language, &line.text, lex_state);
                    lex_state = next_state;
                    tab.highlight_cache.spans_by_row.push(spans);
                }
                tab.highlight_cache.buffer_version = buf_version;
                tab.highlight_cache.language = Some(language);
                tab.highlight_cache.start_line = row_range.start;
            }

            for (offset, line) in visible.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(avail_width, row_height), Sense::click());
                let painter = ui.painter_at(rect);

                let line_diag = file_diagnostics.iter().find(|d| d.line == line.line_idx);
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
                        tab.breakpoints.contains(&line.line_idx),
                        tab.bookmarks.contains(&line.line_idx),
                        line_diag.map(|d| d.severity),
                        &font_id,
                        palette,
                    );
                }

                let text_origin_x = rect.min.x + gutter_width + 10.0;
                paint_indent_guides(
                    &painter,
                    rect,
                    text_origin_x,
                    char_width,
                    &line.text,
                    cfg.tab_size.max(2),
                    palette,
                );

                if let Some(guide_col) = cfg.wrap_guide_column {
                    let gx = text_origin_x + (guide_col as f32 * char_width);
                    if gx < rect.max.x {
                        painter.line_segment(
                            [Pos2::new(gx, rect.min.y), Pos2::new(gx, rect.max.y)],
                            Stroke::new(0.5, to_color(palette.border).linear_multiply(0.5)),
                        );
                    }
                }

                if let Some((b1, b2)) = bracket_pair {
                    for b in [b1, b2] {
                        if b.line == line.line_idx {
                            let bx = text_origin_x + (b.col as f32 * char_width);
                            let brect = Rect::from_min_max(
                                Pos2::new(bx, rect.min.y + 1.0),
                                Pos2::new(bx + char_width, rect.max.y - 1.0),
                            );
                            painter.rect_filled(
                                brect,
                                CornerRadius::same(2),
                                to_color(palette.accent).linear_multiply(0.24),
                            );
                            painter.rect_stroke(
                                brect,
                                CornerRadius::same(2),
                                Stroke::new(1.0, to_color(palette.accent)),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                }

                if !find_matches.is_empty() {
                    paint_find_matches(
                        &painter,
                        rect,
                        text_origin_x,
                        char_width,
                        line.line_idx,
                        find_matches,
                        active_find_idx,
                        palette,
                    );
                }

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
                        to_color(palette.accent_secondary).linear_multiply(0.32),
                    );
                }

                if let Some(spans) = tab.highlight_cache.spans_by_row.get(offset) {
                    paint_highlighted_line(
                        ui,
                        &painter,
                        text_origin_x,
                        rect,
                        &line.text,
                        spans,
                        theme,
                        &font_id,
                    );
                }

                if let Some(diag) = line_diag {
                    let dcolor = match diag.severity {
                        DiagnosticSeverity::Error => to_color(palette.danger),
                        DiagnosticSeverity::Warning => to_color(palette.warning),
                        _ => to_color(palette.accent_secondary),
                    };
                    let dx1 = text_origin_x + (diag.character as f32 * char_width);
                    let dx2 = (dx1 + (char_width * 8.0)).min(rect.max.x - 4.0);
                    painter.line_segment(
                        [Pos2::new(dx1, rect.max.y - 2.0), Pos2::new(dx2, rect.max.y - 2.0)],
                        Stroke::new(1.5, dcolor),
                    );
                    if response.hovered() {
                        response.clone().on_hover_text(format!(
                            "[{}] {}",
                            diag.severity.label(),
                            diag.message
                        ));
                    }
                }

                if line.is_cursor_line {
                    let caret_x = text_origin_x + (cursor_pt.col as f32 * char_width);
                    paint_caret(&painter, caret_x, rect, to_color(palette.accent));
                }

                if response.double_clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let rel_x = (pos.x - text_origin_x).max(0.0);
                    let col = (rel_x / char_width.max(1.0)).round() as usize;
                    word_select_at = Some((line.line_idx, col));
                } else if response.clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    if cfg.show_line_numbers && pos.x <= rect.min.x + gutter_width {
                        toggle_bp_line = Some(line.line_idx);
                    } else {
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
            }
        });

    if let Some(bp_line) = toggle_bp_line {
        tab.toggle_breakpoint_at(bp_line);
    } else if let Some((line_idx, col)) = word_select_at {
        select_word_at(&mut tab.editor, line_idx, col);
    } else if let Some((pt, extend)) = clicked_point {
        tab.editor.set_cursor_point(pt, extend);
    }
}

fn paint_indent_guides(
    painter: &egui::Painter,
    rect: Rect,
    text_origin_x: f32,
    char_width: f32,
    line_text: &str,
    tab_size: usize,
    palette: ThemePalette,
) {
    let leading_spaces = line_text.chars().take_while(|&c| c == ' ').count();
    let levels = leading_spaces / tab_size;
    if levels == 0 {
        return;
    }
    let guide_color = to_color(palette.border).linear_multiply(0.45);
    for level in 1..=levels {
        let x = text_origin_x + ((level * tab_size) as f32 * char_width);
        painter.line_segment(
            [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
            Stroke::new(0.5, guide_color),
        );
    }
}

fn select_word_at(editor: &mut TextEditor, line_idx: usize, col: usize) {
    let text = editor.buffer().line_text_without_newline(line_idx);
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if !is_word(chars[idx]) {
        editor.set_cursor_point(Point { line: line_idx, col }, false);
        return;
    }
    let mut start = idx;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    editor.set_cursor_point(
        Point {
            line: line_idx,
            col: start,
        },
        false,
    );
    editor.set_cursor_point(
        Point {
            line: line_idx,
            col: end,
        },
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_find_matches(
    painter: &egui::Painter,
    rect: Rect,
    text_origin_x: f32,
    char_width: f32,
    line_idx: usize,
    matches: &[FindMatch],
    active_idx: Option<usize>,
    palette: ThemePalette,
) {
    for (idx, m) in matches.iter().enumerate() {
        if m.line != line_idx {
            continue;
        }
        let x1 = text_origin_x + (m.col_start as f32 * char_width);
        let x2 = text_origin_x + (m.col_end as f32 * char_width);
        let fill = if active_idx == Some(idx) {
            to_color(palette.accent).linear_multiply(0.55)
        } else {
            to_color(palette.accent_secondary).linear_multiply(0.28)
        };
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x1, rect.min.y + 1.0), Pos2::new(x2, rect.max.y - 1.0)),
            CornerRadius::same(2),
            fill,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_highlighted_line(
    ui: &egui::Ui,
    painter: &egui::Painter,
    text_origin_x: f32,
    rect: Rect,
    text: &str,
    spans: &[HighlightSpan],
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
        Stroke::new(2.0, color),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_gutter(
    painter: &egui::Painter,
    rect: Rect,
    gutter_width: f32,
    line_number: usize,
    is_cursor_line: bool,
    has_breakpoint: bool,
    has_bookmark: bool,
    diag_severity: Option<DiagnosticSeverity>,
    font_id: &FontId,
    palette: ThemePalette,
) {
    let gutter_rect =
        Rect::from_min_max(rect.min, Pos2::new(rect.min.x + gutter_width, rect.max.y));
    painter.rect_filled(gutter_rect, CornerRadius::ZERO, to_color(palette.bg_panel));
    if is_cursor_line {
        painter.rect_filled(
            Rect::from_min_max(rect.min, Pos2::new(rect.min.x + 2.5, rect.max.y)),
            CornerRadius::ZERO,
            to_color(palette.accent),
        );
    }
    if has_breakpoint {
        painter.circle_filled(
            Pos2::new(rect.min.x + 10.0, rect.center().y),
            4.5,
            to_color(palette.danger),
        );
    } else if let Some(sev) = diag_severity {
        let dot_color = match sev {
            DiagnosticSeverity::Error => to_color(palette.danger),
            DiagnosticSeverity::Warning => to_color(palette.warning),
            _ => to_color(palette.accent_secondary),
        };
        painter.circle_filled(Pos2::new(rect.min.x + 10.0, rect.center().y), 3.0, dot_color);
    } else if has_bookmark {
        painter.circle_filled(
            Pos2::new(rect.min.x + 10.0, rect.center().y),
            3.0,
            to_color(palette.accent_secondary),
        );
    }
    let line_num_color = if is_cursor_line {
        to_color(palette.accent)
    } else {
        to_color(palette.text_muted)
    };
    painter.text(
        Pos2::new(rect.min.x + gutter_width - 8.0, rect.center().y),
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
