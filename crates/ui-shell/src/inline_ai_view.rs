use crate::to_color;
use creatingj_ai_client::CreatingJApiClient;
use creatingj_ai_client::redact::redact_secrets;
use creatingj_ai_client::storage::StoredSession;
use creatingj_git_client::{DiffSideKind, SideBySideRow};
use creatingj_lsp_client::CompletionItem;
use creatingj_settings::{PlatformSettings, ThemePalette};
use eframe::egui::{self, CornerRadius, Frame, Key, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::sync::mpsc::{self, Receiver};
use std::thread;

enum InlineAiEvent {
    Ready(String),
    Error(String),
}

#[derive(Default)]
pub struct InlineAiState {
    pub open: bool,
    pub instruction: String,
    pub original_snippet: String,
    pub proposed_snippet: Option<String>,
    pub language_name: String,
    pub busy: bool,
    pub error: Option<String>,
    rx: Option<Receiver<InlineAiEvent>>,
}

pub enum InlineAiAction {
    AcceptReplacement(String),
}

impl InlineAiState {
    pub fn open_for_snippet(&mut self, snippet: String, language_name: &str) {
        self.open = true;
        self.instruction.clear();
        self.original_snippet = snippet;
        self.proposed_snippet = None;
        language_name.clone_into(&mut self.language_name);
        self.busy = false;
        self.error = None;
        self.rx = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.busy = false;
        self.proposed_snippet = None;
        self.error = None;
        self.rx = None;
    }

    pub fn poll_events(&mut self) {
        if let Some(rx) = &self.rx
            && let Ok(ev) = rx.try_recv()
        {
            self.rx = None;
            self.busy = false;
            match ev {
                InlineAiEvent::Ready(code) => {
                    self.proposed_snippet = Some(strip_markdown_fences(&code));
                    self.error = None;
                }
                InlineAiEvent::Error(err) => {
                    self.error = Some(redact_secrets(&err));
                }
            }
        }
    }

    pub fn submit(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        let instr = self.instruction.trim().to_owned();
        if instr.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.proposed_snippet = None;

        let safe_code = redact_secrets(&self.original_snippet);
        let lang = self.language_name.clone();
        let prompt = format!(
            "Edite o trecho de código {lang} abaixo seguindo exatamente esta instrução: {instr}\n\
             Responda APENAS com o código final substituído, sem explicações extras.\n\
             ```{lang}\n{safe_code}\n```"
        );
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url)
                .and_then(|api| api.ask_one_shot(&token, "Inline Edit (Ctrl+K)", &prompt));
            match res {
                Ok(text) => {
                    let _ = tx.send(InlineAiEvent::Ready(text));
                }
                Err(err) => {
                    let _ = tx.send(InlineAiEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }
}

fn strip_markdown_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let without_lang = after_open
            .find('\n')
            .map_or(after_open, |idx| &after_open[idx + 1..]);
        if let Some(inner) = without_lang.strip_suffix("```") {
            return inner.trim_end_matches('\n').to_owned();
        }
        return without_lang.trim_end_matches('\n').to_owned();
    }
    trimmed.to_owned()
}

pub fn render_inline_ai_bar(
    ui: &mut egui::Ui,
    state: &mut InlineAiState,
    session: Option<&StoredSession>,
    cfg: &PlatformSettings,
    palette: ThemePalette,
) -> Option<InlineAiAction> {
    if !state.open {
        return None;
    }
    let mut action = None;

    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .stroke(Stroke::new(1.0, to_color(palette.accent)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Inline IA (Ctrl+K)")
                        .small()
                        .strong()
                        .color(to_color(palette.accent)),
                );
                let resp = ui.add_enabled(
                    !state.busy,
                    TextEdit::singleline(&mut state.instruction)
                        .desired_width((ui.available_width() - 180.0).max(160.0))
                        .hint_text("O que deseja refatorar ou gerar neste trecho?"),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if let Some(sess) = session {
                    if (ui.add_enabled(!state.busy, egui::Button::new("Gerar").small()).clicked()
                        || (enter && !state.busy))
                        && !state.instruction.trim().is_empty()
                    {
                        state.submit(cfg, sess, ui.ctx().clone());
                    }
                } else {
                    ui.label(
                        RichText::new("(faça login na aba Chat IA)")
                            .small()
                            .color(to_color(palette.warning)),
                    );
                }
                if ui.small_button("Esc").clicked() {
                    state.close();
                }
            });

            if state.busy {
                ui.label(
                    RichText::new("Gerando edição inline com CreatingJ...")
                        .small()
                        .color(to_color(palette.accent_secondary)),
                );
            }
            if let Some(err) = &state.error {
                ui.label(RichText::new(err).small().color(to_color(palette.danger)));
            }
            if let Some(proposed) = state.proposed_snippet.clone() {
                ui.add_space(6.0);
                Frame::new()
                    .fill(to_color(palette.bg_editor))
                    .stroke(Stroke::new(0.5, to_color(palette.success)))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("creatingj_inline_ai_preview")
                            .max_height(150.0)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&proposed)
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.success)),
                                );
                            });
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(
                            RichText::new("Aceitar Alteração")
                                .small()
                                .strong()
                                .color(to_color(palette.success)),
                        )
                        .clicked()
                    {
                        action = Some(InlineAiAction::AcceptReplacement(proposed));
                        state.close();
                    }
                    if ui.small_button("Rejeitar").clicked() {
                        state.close();
                    }
                });
            }
        });

    action
}

pub struct SideBySideDiffState {
    pub title: String,
    pub rows: Vec<SideBySideRow>,
}

pub fn render_side_by_side_diff(
    ui: &mut egui::Ui,
    diff: &SideBySideDiffState,
    palette: ThemePalette,
) -> bool {
    let mut close = false;
    Frame::new()
        .fill(to_color(palette.bg_panel))
        .stroke(Stroke::new(0.5, to_color(palette.border)))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Diff Side-by-Side: {}", diff.title))
                        .strong()
                        .small()
                        .color(to_color(palette.accent)),
                );
                if ui.small_button("Voltar ao Editor").clicked() {
                    close = true;
                }
            });
        });

    if diff.rows.is_empty() {
        ui.add_space(16.0);
        ui.label(
            RichText::new("Nenhuma diferença textual encontrada neste arquivo.")
                .color(to_color(palette.text_muted)),
        );
        return close;
    }

    let half_w = (ui.available_width() * 0.5 - 12.0).max(200.0);
    ScrollArea::vertical()
        .id_salt("creatingj_sbs_diff_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for row in &diff.rows {
                let (l_color, r_color) = match row.kind {
                    DiffSideKind::Context => (
                        to_color(palette.text_muted),
                        to_color(palette.text_primary),
                    ),
                    DiffSideKind::Added => {
                        (to_color(palette.text_muted), to_color(palette.success))
                    }
                    DiffSideKind::Removed => {
                        (to_color(palette.danger), to_color(palette.text_muted))
                    }
                    DiffSideKind::Changed => {
                        (to_color(palette.warning), to_color(palette.success))
                    }
                };
                ui.horizontal(|ui| {
                    let l_num = row
                        .left_line
                        .map_or_else(|| "    ".to_owned(), |n| format!("{n:>4}"));
                    let r_num = row
                        .right_line
                        .map_or_else(|| "    ".to_owned(), |n| format!("{n:>4}"));
                    ui.allocate_ui(egui::Vec2::new(half_w, 17.0), |ui| {
                        ui.label(
                            RichText::new(format!("{l_num} │ {}", row.left_text))
                                .monospace()
                                .small()
                                .color(l_color),
                        );
                    });
                    ui.separator();
                    ui.allocate_ui(egui::Vec2::new(half_w, 17.0), |ui| {
                        ui.label(
                            RichText::new(format!("{r_num} │ {}", row.right_text))
                                .monospace()
                                .small()
                                .color(r_color),
                        );
                    });
                });
            }
        });
    close
}

#[derive(Default)]
pub struct LspPopupState {
    pub completions: Vec<CompletionItem>,
    pub hover_text: Option<String>,
}

impl LspPopupState {
    pub fn clear(&mut self) {
        self.completions.clear();
        self.hover_text = None;
    }

    pub fn is_open(&self) -> bool {
        !self.completions.is_empty() || self.hover_text.is_some()
    }
}

pub fn render_lsp_popup(
    ctx: &egui::Context,
    state: &mut LspPopupState,
    palette: ThemePalette,
) -> Option<String> {
    if !state.is_open() {
        return None;
    }
    let mut insert_text = None;
    let mut close = false;

    egui::Window::new("LSP Assist")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -48.0])
        .default_width(460.0)
        .frame(
            Frame::new()
                .fill(to_color(palette.bg_panel))
                .stroke(Stroke::new(1.0, to_color(palette.accent_secondary)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10)),
        )
        .show(ctx, |ui| {
            if let Some(hover) = &state.hover_text {
                ui.label(
                    RichText::new(hover)
                        .monospace()
                        .small()
                        .color(to_color(palette.text_primary)),
                );
                if ui.small_button("Fechar").clicked() {
                    close = true;
                }
            }
            if !state.completions.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Sugestões LSP (clique para inserir):")
                            .small()
                            .strong()
                            .color(to_color(palette.accent_secondary)),
                    );
                    if ui.small_button("Esc").clicked() {
                        close = true;
                    }
                });
                ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for item in state.completions.iter().take(25) {
                            let detail = item
                                .detail
                                .as_deref()
                                .map_or(String::new(), |d| format!(" — {d}"));
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(format!("{}{detail}", item.label))
                                        .monospace()
                                        .small(),
                                )
                                .clicked()
                            {
                                insert_text = Some(item.label.clone());
                                close = true;
                            }
                        }
                    });
            }
        });

    if close {
        state.clear();
    }
    insert_text
}
