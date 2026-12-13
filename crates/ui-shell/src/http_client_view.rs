use crate::design_system::{
    SmallIcon, ds_panel_tab, ds_primary_button, ds_secondary_button, ds_small_icon_button,
};
use crate::to_color;
use creatingj_http_client::{
    AuthConfig, BodyKind, BruAssertion, BruEnvironment, BruRequest, HttpExecutionResponse,
    HttpMethod, KeyValueItem, discover_workspace_bru, execute_bru_request, save_bru_request,
    to_curl,
};
use creatingj_settings::ThemePalette;
use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RequestEditorTab {
    #[default]
    Body,
    Params,
    Headers,
    Auth,
    Asserts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseViewerTab {
    #[default]
    Body,
    Headers,
    Tests,
    Curl,
}

pub struct HttpClientState {
    pub workbench_open: bool,
    pub collection_requests: Vec<BruRequest>,
    pub environments: Vec<BruEnvironment>,
    pub selected_env_idx: Option<usize>,
    pub custom_vars: BTreeMap<String, String>,
    pub new_var_key: String,
    pub new_var_val: String,
    pub active_request: BruRequest,
    pub selected_collection_idx: Option<usize>,
    pub req_tab: RequestEditorTab,
    pub resp_tab: ResponseViewerTab,
    pub response: Option<HttpExecutionResponse>,
    pub error: Option<String>,
    pub busy: bool,
    rx: Option<Receiver<Result<HttpExecutionResponse, String>>>,
}

impl Default for HttpClientState {
    fn default() -> Self {
        Self {
            workbench_open: false,
            collection_requests: Vec::new(),
            environments: Vec::new(),
            selected_env_idx: None,
            custom_vars: BTreeMap::new(),
            new_var_key: String::new(),
            new_var_val: String::new(),
            active_request: BruRequest::default(),
            selected_collection_idx: None,
            req_tab: RequestEditorTab::Body,
            resp_tab: ResponseViewerTab::Body,
            response: None,
            error: None,
            busy: false,
            rx: None,
        }
    }
}

impl HttpClientState {
    pub fn refresh_workspace(&mut self, root: &Path) {
        let col = discover_workspace_bru(root);
        self.collection_requests = col.requests;
        self.environments = col.environments;
        if self.selected_env_idx.is_some_and(|i| i >= self.environments.len()) {
            self.selected_env_idx = None;
        }
        if self.selected_env_idx.is_none() && !self.environments.is_empty() {
            self.selected_env_idx = Some(0);
        }
    }

    pub fn merged_env_vars(&self) -> BTreeMap<String, String> {
        let mut vars = self
            .selected_env_idx
            .and_then(|i| self.environments.get(i))
            .map_or_else(BTreeMap::new, |e| e.vars.clone());
        for (k, v) in &self.custom_vars {
            vars.insert(k.clone(), v.clone());
        }
        vars
    }

    pub fn poll_response(&mut self) -> Option<String> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(Ok(resp)) => {
                self.rx = None;
                self.busy = false;
                self.error = None;
                let msg = format!(
                    "HTTP {} {} ({} ms · {} B)",
                    resp.status, resp.status_text, resp.elapsed_ms, resp.size_bytes
                );
                self.response = Some(resp);
                Some(msg)
            }
            Ok(Err(err)) => {
                self.rx = None;
                self.busy = false;
                self.error = Some(err.clone());
                Some(format!("Erro HTTP: {err}"))
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    pub fn trigger_send(&mut self, ctx: egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let req = self.active_request.clone();
        let vars = self.merged_env_vars();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = execute_bru_request(&req, &vars).map_err(|e| e.to_string());
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }
}

pub fn method_color(method: HttpMethod, palette: ThemePalette) -> Color32 {
    match method {
        HttpMethod::Get => to_color(palette.success),
        HttpMethod::Post => to_color(palette.accent_secondary),
        HttpMethod::Put => to_color(palette.accent),
        HttpMethod::Patch => Color32::from_rgb(186, 134, 245),
        HttpMethod::Delete => to_color(palette.danger),
        HttpMethod::Head | HttpMethod::Options => to_color(palette.text_muted),
    }
}

/// Renders the Bruno-compatible Collections & Environments sidebar.
#[allow(clippy::too_many_lines)]
pub fn render_http_sidebar(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;

    ui.horizontal(|ui| {
        if ds_primary_button(ui, "+ Requisição", true, false, palette).clicked() {
            state.active_request = BruRequest {
                name: format!("Request {}", state.collection_requests.len() + 1),
                seq: state.collection_requests.len() + 1,
                ..BruRequest::default()
            };
            state.selected_collection_idx = None;
            state.response = None;
            state.error = None;
            state.workbench_open = true;
        }
        if ds_secondary_button(
            ui,
            if state.workbench_open { "Editor" } else { "Abrir" },
            true,
            palette,
        )
        .clicked()
        {
            state.workbench_open = !state.workbench_open;
        }
        if let Some(root) = workspace_root
            && ds_small_icon_button(ui, SmallIcon::Refresh, "Recarregar coleção .bru", palette)
                .clicked()
        {
            state.refresh_workspace(root);
            notice = Some(format!(
                "{} requisição(ões) .bru carregadas.",
                state.collection_requests.len()
            ));
        }
    });

    ui.add_space(6.0);
    // Bruno Environments selector
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Ambiente:")
                .small()
                .color(to_color(palette.text_muted)),
        );
        let env_label = state
            .selected_env_idx
            .and_then(|i| state.environments.get(i))
            .map_or("Local / Nenhum", |e| e.name.as_str())
            .to_owned();
        egui::ComboBox::from_id_salt("cj_bru_env_select")
            .selected_text(RichText::new(env_label).small())
            .width((ui.available_width() - 68.0).max(95.0))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(state.selected_env_idx.is_none(), "Local / Nenhum")
                    .clicked()
                {
                    state.selected_env_idx = None;
                }
                for (i, env) in state.environments.iter().enumerate() {
                    if ui
                        .selectable_label(state.selected_env_idx == Some(i), &env.name)
                        .clicked()
                    {
                        state.selected_env_idx = Some(i);
                    }
                }
            });
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new("COLEÇÕES BRUNO (.bru)")
            .font(egui::FontId::proportional(10.5))
            .strong()
            .color(to_color(palette.text_muted)),
    );
    ui.add_space(3.0);

    ScrollArea::vertical()
        .id_salt("cj_bru_requests_list")
        .max_height((ui.available_height() - 140.0).max(120.0))
        .show(ui, |ui| {
            if state.collection_requests.is_empty() {
                ui.label(
                    RichText::new(
                        "Nenhum arquivo .bru encontrado no projeto. Clique em '+ Requisição' e salve para criar sua coleção Git-friendly.",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
            }
            for (idx, req) in state.collection_requests.iter().enumerate() {
                let selected = state.selected_collection_idx == Some(idx);
                let m_col = method_color(req.method, palette);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:<4}", &req.method.as_str()[..req.method.as_str().len().min(4)]))
                            .monospace()
                            .small()
                            .strong()
                            .color(m_col),
                    );
                    if ui
                        .selectable_label(
                            selected,
                            RichText::new(&req.name)
                                .small()
                                .color(to_color(palette.text_primary)),
                        )
                        .clicked()
                    {
                        state.active_request = req.clone();
                        state.selected_collection_idx = Some(idx);
                        state.response = None;
                        state.error = None;
                        state.workbench_open = true;
                    }
                });
            }
        });

    ui.separator();
    ui.label(
        RichText::new("VARIÁVEIS ({{var}})")
            .font(egui::FontId::proportional(10.5))
            .strong()
            .color(to_color(palette.text_muted)),
    );
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.new_var_key)
                .desired_width(72.0)
                .hint_text("chave"),
        );
        ui.add(
            TextEdit::singleline(&mut state.new_var_val)
                .desired_width((ui.available_width() - 108.0).max(60.0))
                .hint_text("valor"),
        );
        if ui.small_button("+").clicked() {
            let k = state.new_var_key.trim().to_owned();
            if !k.is_empty() {
                state
                    .custom_vars
                    .insert(k, state.new_var_val.trim().to_owned());
                state.new_var_key.clear();
                state.new_var_val.clear();
            }
        }
    });
    let merged = state.merged_env_vars();
    let mut remove_key = None;
    for (k, v) in &merged {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{{{{{k}}}}}"))
                    .monospace()
                    .small()
                    .color(to_color(palette.accent)),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(v)
                        .small()
                        .monospace()
                        .color(to_color(palette.text_muted)),
                )
                .truncate(),
            );
            if state.custom_vars.contains_key(k) && ui.small_button("x").clicked() {
                remove_key = Some(k.clone());
            }
        });
    }
    if let Some(k) = remove_key {
        state.custom_vars.remove(&k);
    }

    notice
}

/// Renders the full Bruno-style HTTP/REST Workbench inside the Central Island.
#[allow(clippy::too_many_lines)]
pub fn render_http_workbench(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;

    // Header bar
    Frame::new()
        .fill(to_color(palette.bg_panel))
        .corner_radius(CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        })
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("API Client · Bruno (.bru)")
                        .small()
                        .strong()
                        .color(to_color(palette.accent)),
                );
                ui.add(
                    TextEdit::singleline(&mut state.active_request.name)
                        .desired_width(180.0)
                        .hint_text("Nome da requisição"),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ds_secondary_button(ui, "Voltar ao Editor", true, palette).clicked() {
                        state.workbench_open = false;
                    }
                    if ds_secondary_button(ui, "Copiar cURL", true, palette).clicked() {
                        let curl = to_curl(&state.active_request, &state.merged_env_vars());
                        ui.ctx().copy_text(curl);
                        notice = Some("Comando cURL copiado para a área de transferência.".to_owned());
                    }
                    if let Some(root) = workspace_root
                        && ds_secondary_button(ui, "Salvar .bru", true, palette).clicked()
                    {
                        match save_bru_request(root, &mut state.active_request) {
                            Ok(saved) => {
                                state.refresh_workspace(root);
                                notice = Some(format!(
                                    "Salvo em {}.",
                                    saved.strip_prefix(root).unwrap_or(&saved).display()
                                ));
                            }
                            Err(err) => {
                                notice = Some(format!("Erro ao salvar .bru: {err}"));
                            }
                        }
                    }
                });
            });
        });

    ui.separator();

    Frame::new()
        .fill(to_color(palette.bg_editor))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            // URL + Method + Send bar
            ui.horizontal(|ui| {
                let m_col = method_color(state.active_request.method, palette);
                egui::ComboBox::from_id_salt("cj_http_method")
                    .selected_text(
                        RichText::new(state.active_request.method.as_str())
                            .monospace()
                            .strong()
                            .color(m_col),
                    )
                    .width(86.0)
                    .show_ui(ui, |ui| {
                        for m in HttpMethod::ALL {
                            ui.selectable_value(
                                &mut state.active_request.method,
                                m,
                                RichText::new(m.as_str())
                                    .monospace()
                                    .color(method_color(m, palette)),
                            );
                        }
                    });

                let url_resp = ui.add(
                    TextEdit::singleline(&mut state.active_request.url)
                        .desired_width((ui.available_width() - 102.0).max(160.0))
                        .hint_text("https://api.exemplo.com/v1/recurso ou {{host}}/ping"),
                );
                let enter = url_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let send_lbl = if state.busy { "Enviando..." } else { "Enviar" };
                if (ds_primary_button(ui, send_lbl, !state.busy, false, palette).clicked()
                    || (enter && !state.busy))
                    && !state.active_request.url.trim().is_empty()
                {
                    state.trigger_send(ui.ctx().clone());
                }
            });

            ui.add_space(10.0);

            // Request tabs
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (RequestEditorTab::Body, "Body"),
                    (RequestEditorTab::Params, "Params"),
                    (RequestEditorTab::Headers, "Headers"),
                    (RequestEditorTab::Auth, "Auth"),
                    (RequestEditorTab::Asserts, "Asserts"),
                ] {
                    if ds_panel_tab(ui, state.req_tab == tab, label, palette).clicked() {
                        state.req_tab = tab;
                    }
                }
            });
            ui.separator();

            let req_pane_h = (ui.available_height() * 0.40).clamp(115.0, 230.0);
            ScrollArea::vertical()
                .id_salt("cj_http_req_pane")
                .max_height(req_pane_h)
                .show(ui, |ui| {
                    render_request_tab_content(ui, state, palette);
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Response section
            render_response_section(ui, state, palette, &mut notice);
        });

    notice
}

#[allow(clippy::too_many_lines)]
fn render_request_tab_content(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
) {
    match state.req_tab {
        RequestEditorTab::Body => {
            ui.horizontal(|ui| {
                for kind in [
                    BodyKind::None,
                    BodyKind::Json,
                    BodyKind::Text,
                    BodyKind::FormUrlEncoded,
                ] {
                    ui.selectable_value(
                        &mut state.active_request.body_kind,
                        kind,
                        kind.display_name(),
                    );
                }
                if state.active_request.body_kind == BodyKind::Json
                    && ui.small_button("Formatar JSON").clicked()
                    && let Ok(val) =
                        serde_json::from_str::<serde_json::Value>(&state.active_request.body_text)
                    && let Ok(pretty) = serde_json::to_string_pretty(&val)
                {
                    state.active_request.body_text = pretty;
                }
            });
            if state.active_request.body_kind != BodyKind::None {
                ui.add_space(4.0);
                ui.add(
                    TextEdit::multiline(&mut state.active_request.body_text)
                        .code_editor()
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
            }
        }
        RequestEditorTab::Params => {
            render_kv_editor(ui, &mut state.active_request.query_params, "param", "valor");
        }
        RequestEditorTab::Headers => {
            render_kv_editor(ui, &mut state.active_request.headers, "Header", "Valor");
        }
        RequestEditorTab::Auth => {
            let mut mode = match state.active_request.auth {
                AuthConfig::None => 0,
                AuthConfig::Bearer { .. } => 1,
                AuthConfig::Basic { .. } => 2,
            };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut mode, 0, "Sem Auth");
                ui.selectable_value(&mut mode, 1, "Bearer Token");
                ui.selectable_value(&mut mode, 2, "Basic Auth");
            });
            match (mode, &state.active_request.auth) {
                (0, AuthConfig::None)
                | (1, AuthConfig::Bearer { .. })
                | (2, AuthConfig::Basic { .. }) => {}
                (0, _) => state.active_request.auth = AuthConfig::None,
                (1, _) => {
                    state.active_request.auth = AuthConfig::Bearer {
                        token: "{{token}}".to_owned(),
                    };
                }
                _ => {
                    state.active_request.auth = AuthConfig::Basic {
                        username: String::new(),
                        password: String::new(),
                    };
                }
            }
            ui.add_space(6.0);
            match &mut state.active_request.auth {
                AuthConfig::None => {
                    ui.label(
                        RichText::new("Nenhum cabeçalho Authorization será enviado.")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                }
                AuthConfig::Bearer { token } => {
                    ui.label(RichText::new("Bearer Token (aceita {{variavel}}):").small());
                    ui.add(TextEdit::singleline(token).desired_width(f32::INFINITY));
                }
                AuthConfig::Basic { username, password } => {
                    ui.label(RichText::new("Usuário:").small());
                    ui.add(TextEdit::singleline(username).desired_width(260.0));
                    ui.label(RichText::new("Senha:").small());
                    ui.add(
                        TextEdit::singleline(password)
                            .password(true)
                            .desired_width(260.0),
                    );
                }
            }
        }
        RequestEditorTab::Asserts => {
            let mut remove_idx = None;
            for (i, a) in state.active_request.assertions.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut a.expr)
                            .desired_width(190.0)
                            .hint_text("res.status ou res.body.id"),
                    );
                    ui.add(
                        TextEdit::singleline(&mut a.expectation)
                            .desired_width(180.0)
                            .hint_text("eq 200 / contains ok / isDefined"),
                    );
                    if ui.small_button("x").clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                state.active_request.assertions.remove(i);
            }
            if ui.small_button("+ Adicionar Assert").clicked() {
                state.active_request.assertions.push(BruAssertion {
                    expr: "res.status".to_owned(),
                    expectation: "eq 200".to_owned(),
                });
            }
        }
    }
}

fn render_kv_editor(
    ui: &mut egui::Ui,
    items: &mut Vec<KeyValueItem>,
    key_hint: &str,
    val_hint: &str,
) {
    let mut remove_idx = None;
    for (i, item) in items.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut item.enabled, "");
            ui.add(
                TextEdit::singleline(&mut item.key)
                    .desired_width(160.0)
                    .hint_text(key_hint),
            );
            ui.add(
                TextEdit::singleline(&mut item.value)
                    .desired_width((ui.available_width() - 220.0).max(140.0))
                    .hint_text(val_hint),
            );
            if ui.small_button("x").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        items.remove(i);
    }
    if ui.small_button("+ Adicionar").clicked() {
        items.push(KeyValueItem {
            enabled: true,
            key: String::new(),
            value: String::new(),
        });
    }
}

#[allow(clippy::too_many_lines)]
fn render_response_section(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    if let Some(err) = &state.error {
        ui.label(
            RichText::new(format!("Erro na requisição: {err}"))
                .small()
                .color(to_color(palette.danger)),
        );
    }

    let Some(resp) = &state.response else {
        ui.label(
            RichText::new(if state.busy {
                "Aguardando resposta HTTP..."
            } else {
                "Clique em 'Enviar' para executar a requisição e ver status, tempo, JSON formatado e testes Bruno."
            })
            .small()
            .color(to_color(palette.text_muted)),
        );
        return;
    };

    let status_col = if (200..300).contains(&resp.status) {
        to_color(palette.success)
    } else if (300..500).contains(&resp.status) {
        to_color(palette.warning)
    } else {
        to_color(palette.danger)
    };

    let passed = resp.assertion_results.iter().filter(|a| a.passed).count();
    let total_asserts = resp.assertion_results.len();

    ui.horizontal(|ui| {
        Frame::new()
            .fill(status_col.linear_multiply(0.18))
            .stroke(Stroke::new(0.5, status_col))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{} {}", resp.status, resp.status_text))
                        .monospace()
                        .small()
                        .strong()
                        .color(status_col),
                );
            });
        ui.label(
            RichText::new(format!("{} ms · {} B", resp.elapsed_ms, resp.size_bytes))
                .monospace()
                .small()
                .color(to_color(palette.text_muted)),
        );
        if total_asserts > 0 {
            let a_col = if passed == total_asserts {
                to_color(palette.success)
            } else {
                to_color(palette.danger)
            };
            ui.label(
                RichText::new(format!("Asserts: {passed}/{total_asserts}"))
                    .small()
                    .strong()
                    .color(a_col),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Copiar Body").clicked() {
                ui.ctx().copy_text(resp.pretty_body.clone());
                *notice = Some("Resposta copiada.".to_owned());
            }
        });
    });

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for (tab, label) in [
            (ResponseViewerTab::Body, "Resposta"),
            (ResponseViewerTab::Headers, "Headers"),
            (ResponseViewerTab::Tests, "Asserts"),
            (ResponseViewerTab::Curl, "cURL"),
        ] {
            if ds_panel_tab(ui, state.resp_tab == tab, label, palette).clicked() {
                state.resp_tab = tab;
            }
        }
    });
    ui.separator();

    ScrollArea::both()
        .id_salt("cj_http_resp_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| match state.resp_tab {
            ResponseViewerTab::Body => {
                ui.label(
                    RichText::new(&resp.pretty_body)
                        .monospace()
                        .small()
                        .color(to_color(palette.text_primary)),
                );
            }
            ResponseViewerTab::Headers => {
                for (k, v) in &resp.headers {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{k}:"))
                                .monospace()
                                .small()
                                .strong()
                                .color(to_color(palette.accent)),
                        );
                        ui.label(
                            RichText::new(v)
                                .monospace()
                                .small()
                                .color(to_color(palette.text_primary)),
                        );
                    });
                }
            }
            ResponseViewerTab::Tests => {
                if resp.assertion_results.is_empty() {
                    ui.label(
                        RichText::new("Nenhum assert configurado nesta requisição.")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                }
                for a in &resp.assertion_results {
                    let (tag, col) = if a.passed {
                        ("[PASS]", to_color(palette.success))
                    } else {
                        ("[FAIL]", to_color(palette.danger))
                    };
                    ui.label(
                        RichText::new(format!(
                            "{tag} {}: {} (obtido: {})",
                            a.expr, a.expectation, a.actual
                        ))
                        .monospace()
                        .small()
                        .color(col),
                    );
                }
            }
            ResponseViewerTab::Curl => {
                let curl = to_curl(&state.active_request, &state.merged_env_vars());
                ui.label(
                    RichText::new(curl)
                        .monospace()
                        .small()
                        .color(to_color(palette.text_primary)),
                );
            }
        });
}
