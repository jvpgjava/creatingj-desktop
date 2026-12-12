use crate::to_color;
use creatingj_ai_client::CreatingJApiClient;
use creatingj_ai_client::models::{
    CreateUserMemoryRequest, ImportUserMemoriesRequest, UpdateUserMemoryRequest, UserMemoryDto,
};
use creatingj_ai_client::redact::redact_secrets;
use creatingj_ai_client::storage::StoredSession;
use creatingj_settings::{PlatformSettings, ThemePalette};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::sync::mpsc::{self, Receiver};
use std::thread;

enum MemoryEvent {
    Loaded {
        items: Vec<UserMemoryDto>,
        enabled_count: i32,
        max_allowed: i32,
    },
    Notice(String),
    Error(String),
}

pub struct MemoriesPanelState {
    pub items: Vec<UserMemoryDto>,
    pub enabled_count: i32,
    pub max_allowed: i32,
    pub loading: bool,
    pub new_category: String,
    pub new_title: String,
    pub new_content: String,
    pub show_import: bool,
    pub import_source: String,
    pub import_raw: String,
    pub status_line: Option<String>,
    pub error_line: Option<String>,
    rx: Option<Receiver<MemoryEvent>>,
}

impl Default for MemoriesPanelState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            enabled_count: 0,
            max_allowed: 200,
            loading: false,
            new_category: "STACK".to_owned(),
            new_title: String::new(),
            new_content: String::new(),
            show_import: false,
            import_source: "IMPORTED_CHATGPT".to_owned(),
            import_raw: String::new(),
            status_line: None,
            error_line: None,
            rx: None,
        }
    }
}

impl MemoriesPanelState {
    pub fn poll_events(&mut self) {
        let mut drained = Vec::new();
        let mut closed = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => drained.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
        }
        if closed {
            self.rx = None;
            self.loading = false;
        }
        for ev in drained {
            match ev {
                MemoryEvent::Loaded {
                    items,
                    enabled_count,
                    max_allowed,
                } => {
                    self.items = items;
                    self.enabled_count = enabled_count;
                    self.max_allowed = max_allowed;
                    self.loading = false;
                    self.error_line = None;
                }
                MemoryEvent::Notice(msg) => {
                    self.status_line = Some(msg);
                    self.error_line = None;
                }
                MemoryEvent::Error(err) => {
                    self.loading = false;
                    self.error_line = Some(redact_secrets(&err));
                }
            }
        }
    }

    pub fn load_memories(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        self.loading = true;
        self.error_line = None;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| api.list_memories(&token));
            match res {
                Ok(resp) => {
                    let _ = tx.send(MemoryEvent::Loaded {
                        items: resp.items,
                        enabled_count: resp.enabled_count,
                        max_allowed: resp.max_allowed,
                    });
                }
                Err(err) => {
                    let _ = tx.send(MemoryEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn create_and_reload(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        let content = self.new_content.trim().to_owned();
        if content.is_empty() {
            return;
        }
        let title_str = self.new_title.trim().to_owned();
        let req = CreateUserMemoryRequest {
            category: self.new_category.clone(),
            title: (!title_str.is_empty()).then_some(title_str),
            content,
            source: "MANUAL".to_owned(),
            enabled: true,
        };
        self.new_title.clear();
        self.new_content.clear();
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                api.create_memory(&token, &req)?;
                api.list_memories(&token)
            });
            match res {
                Ok(resp) => {
                    let _ = tx.send(MemoryEvent::Notice("Memória salva!".to_owned()));
                    let _ = tx.send(MemoryEvent::Loaded {
                        items: resp.items,
                        enabled_count: resp.enabled_count,
                        max_allowed: resp.max_allowed,
                    });
                }
                Err(err) => {
                    let _ = tx.send(MemoryEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn import_and_reload(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        ctx: egui::Context,
    ) {
        let raw_text = self.import_raw.trim().to_owned();
        if raw_text.is_empty() {
            return;
        }
        let req = ImportUserMemoriesRequest {
            source: self.import_source.clone(),
            default_category: "GENERAL".to_owned(),
            raw_text,
        };
        self.import_raw.clear();
        self.show_import = false;
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                let imp = api.import_memories(&token, &req)?;
                let list = api.list_memories(&token)?;
                Ok((imp, list))
            });
            match res {
                Ok((imp, list)) => {
                    let _ = tx.send(MemoryEvent::Notice(format!(
                        "{} importada(s) · {} duplicada(s).",
                        imp.imported_count, imp.skipped_duplicate_count
                    )));
                    let _ = tx.send(MemoryEvent::Loaded {
                        items: list.items,
                        enabled_count: list.enabled_count,
                        max_allowed: list.max_allowed,
                    });
                }
                Err(err) => {
                    let _ = tx.send(MemoryEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn toggle_and_reload(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        id: String,
        next_enabled: bool,
        ctx: egui::Context,
    ) {
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                api.update_memory(
                    &token,
                    &id,
                    &UpdateUserMemoryRequest {
                        category: None,
                        title: None,
                        content: None,
                        enabled: Some(next_enabled),
                    },
                )?;
                api.list_memories(&token)
            });
            match res {
                Ok(resp) => {
                    let _ = tx.send(MemoryEvent::Loaded {
                        items: resp.items,
                        enabled_count: resp.enabled_count,
                        max_allowed: resp.max_allowed,
                    });
                }
                Err(err) => {
                    let _ = tx.send(MemoryEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn delete_and_reload(
        &mut self,
        cfg: &PlatformSettings,
        session: &StoredSession,
        id: String,
        ctx: egui::Context,
    ) {
        self.loading = true;
        let api_url = cfg.api_base_url.clone();
        let token = session.access_token.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                api.delete_memory(&token, &id)?;
                api.list_memories(&token)
            });
            match res {
                Ok(resp) => {
                    let _ = tx.send(MemoryEvent::Notice("Memória excluída.".to_owned()));
                    let _ = tx.send(MemoryEvent::Loaded {
                        items: resp.items,
                        enabled_count: resp.enabled_count,
                        max_allowed: resp.max_allowed,
                    });
                }
                Err(err) => {
                    let _ = tx.send(MemoryEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }
}

#[allow(clippy::too_many_lines)]
pub fn render_memories_tab(
    ui: &mut egui::Ui,
    state: &mut MemoriesPanelState,
    session: Option<&StoredSession>,
    cfg: &PlatformSettings,
    palette: ThemePalette,
) {
    let Some(sess) = session else {
        ui.label(
            RichText::new("Entre na aba Chat IA para sincronizar suas Memórias Portáteis.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return;
    };

    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!state.loading, egui::Button::new("Sincronizar").small())
            .clicked()
        {
            state.load_memories(cfg, sess, ui.ctx().clone());
        }
        ui.toggle_value(&mut state.show_import, "Importar");
        ui.label(
            RichText::new(format!("{} ativas / {}", state.enabled_count, state.max_allowed))
                .small()
                .color(to_color(palette.text_muted)),
        );
    });

    if let Some(err) = &state.error_line {
        ui.label(RichText::new(err).small().color(to_color(palette.danger)));
    }
    if let Some(msg) = &state.status_line {
        ui.label(RichText::new(msg).small().color(to_color(palette.success)));
    }

    if state.show_import {
        ui.add_space(4.0);
        Frame::new()
            .fill(to_color(palette.bg_elevated))
            .stroke(Stroke::new(0.8, to_color(palette.accent)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Importar memórias (ChatGPT, Claude, Gemini, Markdown):")
                        .small()
                        .strong(),
                );
                egui::ComboBox::from_id_salt("creatingj_mem_import_src")
                    .selected_text(&state.import_source)
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for src in [
                            "IMPORTED_CHATGPT",
                            "IMPORTED_CLAUDE",
                            "IMPORTED_GEMINI",
                            "IMPORTED_MARKDOWN",
                            "IMPORTED_TEXT",
                        ] {
                            ui.selectable_value(&mut state.import_source, src.to_owned(), src);
                        }
                    });
                ui.add(
                    TextEdit::multiline(&mut state.import_raw)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("Cole suas memórias em texto ou Markdown..."),
                );
                if ui
                    .add_enabled(!state.loading, egui::Button::new("Importar Agora").small())
                    .clicked()
                {
                    state.import_and_reload(cfg, sess, ui.ctx().clone());
                }
            });
    } else {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("creatingj_mem_cat")
                .selected_text(&state.new_category)
                .width(105.0)
                .show_ui(ui, |ui| {
                    for cat in [
                        "STACK",
                        "PROFILE",
                        "PREFERENCE",
                        "PROJECT_FACT",
                        "WORKFLOW",
                        "GENERAL",
                    ] {
                        ui.selectable_value(&mut state.new_category, cat.to_owned(), cat);
                    }
                });
            ui.add(
                TextEdit::singleline(&mut state.new_title)
                    .desired_width(f32::INFINITY)
                    .hint_text("Título opcional"),
            );
        });
        ui.add(
            TextEdit::multiline(&mut state.new_content)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text("Nova memória portátil (ex.: Prefiro Java 25 e Rust sem Docker)..."),
        );
        if ui
            .add_enabled(
                !state.loading && !state.new_content.trim().is_empty(),
                egui::Button::new("Salvar Memória").small(),
            )
            .clicked()
        {
            state.create_and_reload(cfg, sess, ui.ctx().clone());
        }
    }

    ui.separator();
    let mut toggle_req: Option<(String, bool)> = None;
    let mut delete_req: Option<String> = None;

    ScrollArea::vertical()
        .id_salt("creatingj_memories_scroll")
        .show(ui, |ui| {
            if state.items.is_empty() {
                ui.label(
                    RichText::new("Clique em 'Sincronizar' para carregar suas memórias da conta.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            }
            for item in &state.items {
                Frame::new()
                    .fill(to_color(palette.bg_editor))
                    .stroke(Stroke::new(0.5, to_color(palette.border)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("[{}]", item.category))
                                    .monospace()
                                    .small()
                                    .color(to_color(palette.accent)),
                            );
                            ui.label(
                                RichText::new(&item.title)
                                    .small()
                                    .strong()
                                    .color(to_color(palette.text_primary)),
                            );
                        });
                        ui.label(
                            RichText::new(&item.content)
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                        ui.horizontal(|ui| {
                            let label = if item.enabled { "Ativa" } else { "Pausada" };
                            if ui.small_button(label).clicked() {
                                toggle_req = Some((item.id.clone(), !item.enabled));
                            }
                            if ui
                                .small_button(
                                    RichText::new("Excluir")
                                        .small()
                                        .color(to_color(palette.danger)),
                                )
                                .clicked()
                            {
                                delete_req = Some(item.id.clone());
                            }
                        });
                    });
                ui.add_space(5.0);
            }
        });

    if let Some((id, next)) = toggle_req {
        state.toggle_and_reload(cfg, sess, id, next, ui.ctx().clone());
    } else if let Some(id) = delete_req {
        state.delete_and_reload(cfg, sess, id, ui.ctx().clone());
    }
}
