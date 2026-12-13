use crate::design_system::{
    SmallIcon, ds_panel_tab, ds_primary_button, ds_secondary_button, ds_small_icon_button,
};
use crate::to_color;
use creatingj_http_client::{
    ApiEnvironment, ApiRequest, AuthConfig, BodyKind, BruAssertion, CollectionRunReport,
    HttpExecutionResponse, HttpMethod, KeyValueItem, MultipartField, PostResponseCapture,
    SnippetLang, delete_request_file, discover_workspace_collection, execute_request,
    import_postman_collection, parse_curl_command, run_collection_sequence, save_environment,
    save_request, to_code_snippet,
};
use creatingj_settings::ThemePalette;
use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit,
};
use std::collections::BTreeMap;
use std::fs;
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
    Captures,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseViewerTab {
    #[default]
    Body,
    Headers,
    Tests,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApiSidebarMode {
    #[default]
    Collection,
    Environments,
    History,
}

#[derive(Debug, Clone)]
pub struct ApiHistoryItem {
    pub request: ApiRequest,
    pub status: u16,
    pub elapsed_ms: u128,
}

pub struct OpenRequestTab {
    pub id: u64,
    pub request: ApiRequest,
    pub response: Option<HttpExecutionResponse>,
    pub error: Option<String>,
    pub req_tab: RequestEditorTab,
    pub resp_tab: ResponseViewerTab,
    pub snippet_lang: SnippetLang,
}

enum ApiWorkerEvent {
    SingleDone {
        tab_id: u64,
        request: Box<ApiRequest>,
        result: Result<HttpExecutionResponse, String>,
    },
    CollectionDone(CollectionRunReport),
}

#[allow(clippy::struct_excessive_bools)]
pub struct HttpClientState {
    pub workbench_open: bool,
    pub sidebar_mode: ApiSidebarMode,
    pub search_filter: String,
    pub collection_requests: Vec<ApiRequest>,
    pub environments: Vec<ApiEnvironment>,
    pub selected_env_idx: Option<usize>,
    pub custom_vars: BTreeMap<String, String>,
    pub new_env_name: String,
    pub new_var_key: String,
    pub new_var_val: String,
    pub new_var_secret: bool,
    pub open_tabs: Vec<OpenRequestTab>,
    pub active_tab: usize,
    pub next_tab_id: u64,
    pub history: Vec<ApiHistoryItem>,
    pub show_curl_import: bool,
    pub curl_import_text: String,
    pub runner_report: Option<CollectionRunReport>,
    pub busy: bool,
    rx: Option<Receiver<ApiWorkerEvent>>,
}

impl Default for HttpClientState {
    fn default() -> Self {
        Self {
            workbench_open: false,
            sidebar_mode: ApiSidebarMode::Collection,
            search_filter: String::new(),
            collection_requests: Vec::new(),
            environments: Vec::new(),
            selected_env_idx: None,
            custom_vars: BTreeMap::new(),
            new_env_name: String::new(),
            new_var_key: String::new(),
            new_var_val: String::new(),
            new_var_secret: false,
            open_tabs: vec![OpenRequestTab {
                id: 1,
                request: ApiRequest::default(),
                response: None,
                error: None,
                req_tab: RequestEditorTab::Body,
                resp_tab: ResponseViewerTab::Body,
                snippet_lang: SnippetLang::Curl,
            }],
            active_tab: 0,
            next_tab_id: 2,
            history: Vec::new(),
            show_curl_import: false,
            curl_import_text: String::new(),
            runner_report: None,
            busy: false,
            rx: None,
        }
    }
}

impl HttpClientState {
    pub fn refresh_workspace(&mut self, root: &Path) {
        let col = discover_workspace_collection(root);
        self.collection_requests = col.requests;
        self.environments = col.environments;
        if self
            .selected_env_idx
            .is_some_and(|i| i >= self.environments.len())
        {
            self.selected_env_idx = None;
        }
        if self.selected_env_idx.is_none() && !self.environments.is_empty() {
            self.selected_env_idx = Some(0);
        }
    }

    pub fn open_request_in_tab(&mut self, req: ApiRequest) {
        if let Some(existing_path) = &req.file_path
            && let Some(pos) = self
                .open_tabs
                .iter()
                .position(|t| t.request.file_path.as_ref() == Some(existing_path))
        {
            self.active_tab = pos;
            self.runner_report = None;
            self.workbench_open = true;
            return;
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.open_tabs.push(OpenRequestTab {
            id,
            request: req,
            response: None,
            error: None,
            req_tab: RequestEditorTab::Body,
            resp_tab: ResponseViewerTab::Body,
            snippet_lang: SnippetLang::Curl,
        });
        self.active_tab = self.open_tabs.len() - 1;
        self.runner_report = None;
        self.workbench_open = true;
    }

    fn close_tab(&mut self, idx: usize) {
        if self.open_tabs.len() <= 1 || idx >= self.open_tabs.len() {
            return;
        }
        self.open_tabs.remove(idx);
        if self.active_tab >= self.open_tabs.len() {
            self.active_tab = self.open_tabs.len() - 1;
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

    fn apply_captured_vars(&mut self, captured: &[(String, String)]) {
        if captured.is_empty() {
            return;
        }
        if let Some(env) = self
            .selected_env_idx
            .and_then(|i| self.environments.get_mut(i))
        {
            for (k, v) in captured {
                env.vars.insert(k.clone(), v.clone());
            }
        } else {
            for (k, v) in captured {
                self.custom_vars.insert(k.clone(), v.clone());
            }
        }
    }

    pub fn poll_response(&mut self) -> Option<String> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(ApiWorkerEvent::SingleDone {
                tab_id,
                request,
                result,
            }) => {
                self.rx = None;
                self.busy = false;
                match result {
                    Ok(resp) => {
                        let captured = resp.captured_vars.clone();
                        self.apply_captured_vars(&captured);
                        self.history.insert(
                            0,
                            ApiHistoryItem {
                                request: *request,
                                status: resp.status,
                                elapsed_ms: resp.elapsed_ms,
                            },
                        );
                        self.history.truncate(30);
                        let cap_note = if captured.is_empty() {
                            String::new()
                        } else {
                            format!(" · {} var capturada(s)", captured.len())
                        };
                        let msg = format!(
                            "HTTP {} {} ({} ms · {} B){cap_note}",
                            resp.status, resp.status_text, resp.elapsed_ms, resp.size_bytes
                        );
                        if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.response = Some(resp);
                            tab.error = None;
                        }
                        Some(msg)
                    }
                    Err(err) => {
                        if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.error = Some(err.clone());
                        }
                        Some(format!("Erro HTTP: {err}"))
                    }
                }
            }
            Ok(ApiWorkerEvent::CollectionDone(report)) => {
                self.rx = None;
                self.busy = false;
                let updated: Vec<(String, String)> = report
                    .updated_vars
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                self.apply_captured_vars(&updated);
                let total = report.items.len();
                let ok_count = report
                    .items
                    .iter()
                    .filter(|i| i.error.is_none() && i.assertions_passed == i.assertions_total)
                    .count();
                let msg = format!(
                    "Coleção executada: {ok_count}/{total} OK ({} ms).",
                    report.total_ms
                );
                self.runner_report = Some(report);
                Some(msg)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    pub fn trigger_send_active(&mut self, ctx: egui::Context) {
        if self.busy {
            return;
        }
        let idx = self.active_tab.min(self.open_tabs.len().saturating_sub(1));
        let Some(tab) = self.open_tabs.get_mut(idx) else {
            return;
        };
        tab.error = None;
        let tab_id = tab.id;
        let req = tab.request.clone();
        let vars = self.merged_env_vars();

        self.busy = true;
        self.runner_report = None;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let result = execute_request(&req, &vars).map_err(|e| e.to_string());
            let _ = tx.send(ApiWorkerEvent::SingleDone {
                tab_id,
                request: Box::new(req),
                result,
            });
            ctx.request_repaint();
        });
    }

    pub fn trigger_run_collection(&mut self, ctx: egui::Context) {
        if self.busy || self.collection_requests.is_empty() {
            return;
        }
        self.busy = true;
        self.workbench_open = true;
        let reqs = self.collection_requests.clone();
        let vars = self.merged_env_vars();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let report = run_collection_sequence(&reqs, &vars);
            let _ = tx.send(ApiWorkerEvent::CollectionDone(report));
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

/// Renders the `CreatingJ` API Client left sidebar (Collections, Environments, History, Importers).
#[allow(clippy::too_many_lines)]
pub fn render_http_sidebar(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;

    ui.horizontal_wrapped(|ui| {
        if ds_primary_button(ui, "+ Nova", true, false, palette).clicked() {
            let next_num = state.collection_requests.len() + 1;
            state.open_request_in_tab(ApiRequest {
                name: format!("Requisição {next_num}"),
                seq: next_num,
                ..ApiRequest::default()
            });
        }
        if ds_secondary_button(ui, "cURL", true, palette)
            .on_hover_text("Importar comando cURL")
            .clicked()
        {
            state.show_curl_import = !state.show_curl_import;
        }
        if ds_secondary_button(ui, "Postman", true, palette)
            .on_hover_text("Importar coleção Postman v2.1 (.json)")
            .clicked()
            && let Some(file) = rfd::FileDialog::new()
                .set_title("Importar Coleção Postman (.json)")
                .add_filter("Postman JSON", &["json"])
                .pick_file()
        {
            match fs::read_to_string(&file)
                .map_err(|e| e.to_string())
                .and_then(|raw| import_postman_collection(&raw).map_err(|e| e.to_string()))
            {
                Ok(mut imported) => {
                    let count = imported.len();
                    if let Some(root) = workspace_root {
                        for req in &mut imported {
                            let _ = save_request(root, req);
                        }
                        state.refresh_workspace(root);
                    }
                    if let Some(first) = imported.into_iter().next() {
                        state.open_request_in_tab(first);
                    }
                    notice = Some(format!("{count} requisição(ões) importadas com sucesso."));
                }
                Err(err) => notice = Some(format!("Erro ao importar Postman: {err}")),
            }
        }
        if let Some(root) = workspace_root
            && ds_small_icon_button(ui, SmallIcon::Refresh, "Recarregar coleção", palette)
                .clicked()
        {
            state.refresh_workspace(root);
        }
    });

    if state.show_curl_import {
        ui.add_space(4.0);
        Frame::new()
            .fill(to_color(palette.bg_elevated))
            .stroke(Stroke::new(1.0, to_color(palette.border)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.label(RichText::new("Colar comando cURL:").small().strong());
                ui.add(
                    TextEdit::multiline(&mut state.curl_import_text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("curl -X POST https://... -H \"Authorization: Bearer ...\""),
                );
                ui.horizontal(|ui| {
                    if ds_primary_button(ui, "Importar", true, false, palette).clicked() {
                        match parse_curl_command(&state.curl_import_text) {
                            Ok(req) => {
                                state.open_request_in_tab(req);
                                state.curl_import_text.clear();
                                state.show_curl_import = false;
                                notice = Some("Comando cURL importado para nova aba.".to_owned());
                            }
                            Err(err) => notice = Some(err.to_string()),
                        }
                    }
                    if ds_secondary_button(ui, "Fechar", true, palette).clicked() {
                        state.show_curl_import = false;
                    }
                });
            });
    }

    ui.add_space(6.0);
    // Environment selector
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Ambiente:")
                .small()
                .color(to_color(palette.text_muted)),
        );
        let env_label = state
            .selected_env_idx
            .and_then(|i| state.environments.get(i))
            .map_or("Padrão", |e| e.name.as_str())
            .to_owned();
        egui::ComboBox::from_id_salt("cj_api_env_select")
            .selected_text(RichText::new(env_label).small())
            .width((ui.available_width() - 68.0).max(95.0))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(state.selected_env_idx.is_none(), "Padrão")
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

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for (mode, label) in [
            (ApiSidebarMode::Collection, "Coleção"),
            (ApiSidebarMode::Environments, "Ambientes"),
            (ApiSidebarMode::History, "Histórico"),
        ] {
            if ds_panel_tab(ui, state.sidebar_mode == mode, label, palette).clicked() {
                state.sidebar_mode = mode;
            }
        }
    });
    ui.separator();

    match state.sidebar_mode {
        ApiSidebarMode::Collection => {
            render_collection_list(ui, state, workspace_root, palette, &mut notice);
        }
        ApiSidebarMode::Environments => {
            render_environments_editor(ui, state, workspace_root, palette, &mut notice);
        }
        ApiSidebarMode::History => {
            render_history_list(ui, state, palette);
        }
    }

    notice
}

#[allow(clippy::too_many_lines)]
fn render_collection_list(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.search_filter)
                .desired_width((ui.available_width() - 78.0).max(95.0))
                .hint_text("Filtrar endpoints..."),
        );
        if ui
            .add_enabled(
                !state.busy && !state.collection_requests.is_empty(),
                egui::Button::new(RichText::new("Rodar Tudo").small().color(to_color(palette.success))),
            )
            .on_hover_text("Executar todas as requisições em sequência (Collection Runner)")
            .clicked()
        {
            state.trigger_run_collection(ui.ctx().clone());
        }
    });
    ui.add_space(4.0);

    let q = state.search_filter.trim().to_ascii_lowercase();
    let requests = state.collection_requests.clone();
    let mut to_open: Option<ApiRequest> = None;
    let mut to_duplicate: Option<ApiRequest> = None;
    let mut to_delete: Option<std::path::PathBuf> = None;

    ScrollArea::vertical()
        .id_salt("cj_api_collection_scroll")
        .show(ui, |ui| {
            if requests.is_empty() {
                ui.label(
                    RichText::new(
                        "Nenhuma requisição salva ainda. Clique em '+ Nova', importe um cURL ou uma coleção Postman.",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
                return;
            }
            let mut last_folder = String::new();
            for req in requests {
                if !q.is_empty()
                    && !req.name.to_ascii_lowercase().contains(&q)
                    && !req.url.to_ascii_lowercase().contains(&q)
                    && !req.folder.to_ascii_lowercase().contains(&q)
                {
                    continue;
                }
                if !req.folder.is_empty() && req.folder != last_folder {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&req.folder)
                            .small()
                            .strong()
                            .color(to_color(palette.text_muted)),
                    );
                    last_folder.clone_from(&req.folder);
                }
                let m_col = method_color(req.method, palette);
                let short_m = &req.method.as_str()[..req.method.as_str().len().min(4)];
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{short_m:<4}"))
                            .monospace()
                            .small()
                            .strong()
                            .color(m_col),
                    );
                    let resp = ui.selectable_label(
                        false,
                        RichText::new(&req.name)
                            .small()
                            .color(to_color(palette.text_primary)),
                    );
                    if resp.clicked() {
                        to_open = Some(req.clone());
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Duplicar requisição").clicked() {
                            to_duplicate = Some(req.clone());
                            ui.close();
                        }
                        if let Some(p) = &req.file_path
                            && ui
                                .button(RichText::new("Excluir arquivo").color(to_color(palette.danger)))
                                .clicked()
                            {
                                to_delete = Some(p.clone());
                                ui.close();
                            }
                    });
                });
            }
        });

    if let Some(req) = to_open {
        state.open_request_in_tab(req);
    }
    if let Some(mut dup) = to_duplicate {
        dup.name = format!("{} (cópia)", dup.name);
        dup.file_path = None;
        if let Some(root) = workspace_root {
            let _ = save_request(root, &mut dup);
            state.refresh_workspace(root);
        }
        state.open_request_in_tab(dup);
        *notice = Some("Requisição duplicada.".to_owned());
    }
    if let Some(path) = to_delete {
        match delete_request_file(&path) {
            Ok(()) => {
                if let Some(root) = workspace_root {
                    state.refresh_workspace(root);
                }
                *notice = Some("Requisição removida da coleção.".to_owned());
            }
            Err(err) => *notice = Some(format!("Erro ao excluir: {err}")),
        }
    }
}

#[allow(clippy::too_many_lines)]
fn render_environments_editor(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.new_env_name)
                .desired_width((ui.available_width() - 74.0).max(90.0))
                .hint_text("Novo ambiente (ex: Dev, Prod)"),
        );
        if ui.small_button("+ Criar").clicked() {
            let name = state.new_env_name.trim().to_owned();
            if !name.is_empty() {
                let mut env = ApiEnvironment {
                    name,
                    vars: BTreeMap::new(),
                    secret_keys: Vec::new(),
                    file_path: None,
                };
                if let Some(root) = workspace_root {
                    let _ = save_environment(root, &mut env);
                }
                state.environments.push(env);
                state.selected_env_idx = Some(state.environments.len() - 1);
                state.new_env_name.clear();
                *notice = Some("Ambiente criado.".to_owned());
            }
        }
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new("Adicionar variável ({{chave}}):")
            .small()
            .color(to_color(palette.text_muted)),
    );
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.new_var_key)
                .desired_width(78.0)
                .hint_text("baseUrl"),
        );
        ui.add(
            TextEdit::singleline(&mut state.new_var_val)
                .password(state.new_var_secret)
                .desired_width((ui.available_width() - 115.0).max(60.0))
                .hint_text("valor"),
        );
        if ui.small_button("+").clicked() {
            let k = state.new_var_key.trim().to_owned();
            let v = state.new_var_val.trim().to_owned();
            if !k.is_empty() {
                if let Some(env) = state
                    .selected_env_idx
                    .and_then(|i| state.environments.get_mut(i))
                {
                    env.vars.insert(k.clone(), v);
                    if state.new_var_secret && !env.secret_keys.contains(&k) {
                        env.secret_keys.push(k);
                    }
                    if let Some(root) = workspace_root {
                        let _ = save_environment(root, env);
                    }
                } else {
                    state.custom_vars.insert(k, v);
                }
                state.new_var_key.clear();
                state.new_var_val.clear();
            }
        }
    });
    ui.checkbox(&mut state.new_var_secret, "Marcar como segredo (mascarar)");
    ui.add_space(4.0);

    let secret_keys: Vec<String> = state
        .selected_env_idx
        .and_then(|i| state.environments.get(i))
        .map_or_else(Vec::new, |e| e.secret_keys.clone());
    let merged = state.merged_env_vars();
    let mut remove_key = None;
    ScrollArea::vertical()
        .id_salt("cj_api_env_vars_scroll")
        .show(ui, |ui| {
            for (k, v) in &merged {
                let is_secret = secret_keys.contains(k)
                    || k.to_ascii_lowercase().contains("token")
                    || k.to_ascii_lowercase().contains("secret")
                    || k.to_ascii_lowercase().contains("pass");
                let shown = if is_secret { "••••••••" } else { v.as_str() };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{{{{{k}}}}}"))
                            .monospace()
                            .small()
                            .color(to_color(palette.accent)),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(shown)
                                .monospace()
                                .small()
                                .color(to_color(palette.text_muted)),
                        )
                        .truncate(),
                    );
                    if ui.small_button("x").clicked() {
                        remove_key = Some(k.clone());
                    }
                });
            }
        });

    if let Some(k) = remove_key {
        state.custom_vars.remove(&k);
        if let Some(env) = state
            .selected_env_idx
            .and_then(|i| state.environments.get_mut(i))
        {
            env.vars.remove(&k);
            if let Some(root) = workspace_root {
                let _ = save_environment(root, env);
            }
        }
    }
}

fn render_history_list(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
) {
    let mut reopen: Option<ApiRequest> = None;
    ScrollArea::vertical()
        .id_salt("cj_api_history_scroll")
        .show(ui, |ui| {
            if state.history.is_empty() {
                ui.label(
                    RichText::new("Nenhuma requisição executada nesta sessão.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }
            for item in &state.history {
                let s_col = if (200..300).contains(&item.status) {
                    to_color(palette.success)
                } else {
                    to_color(palette.warning)
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(item.status.to_string())
                            .monospace()
                            .small()
                            .strong()
                            .color(s_col),
                    );
                    ui.label(
                        RichText::new(item.request.method.as_str())
                            .monospace()
                            .small()
                            .color(method_color(item.request.method, palette)),
                    );
                    if ui
                        .selectable_label(false, RichText::new(&item.request.name).small())
                        .on_hover_text(format!("{} ({} ms)", item.request.url, item.elapsed_ms))
                        .clicked()
                    {
                        reopen = Some(item.request.clone());
                    }
                });
            }
        });
    if let Some(req) = reopen {
        state.open_request_in_tab(req);
    }
}

/// Renders the multi-tab `CreatingJ` API Client Workbench inside the Central Island.
#[allow(clippy::too_many_lines)]
pub fn render_http_workbench(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;

    // Multi-tab request strip
    let mut close_tab_idx = None;
    let mut new_tab_clicked = false;
    Frame::new()
        .fill(to_color(palette.bg_panel))
        .corner_radius(CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        })
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, tab) in state.open_tabs.iter().enumerate() {
                    let is_active = i == state.active_tab && state.runner_report.is_none();
                    let label = format!("{} {}", tab.request.method.as_str(), tab.request.name);
                    if ds_panel_tab(ui, is_active, &label, palette).clicked() {
                        state.active_tab = i;
                        state.runner_report = None;
                    }
                    if state.open_tabs.len() > 1 && ui.small_button("x").clicked() {
                        close_tab_idx = Some(i);
                    }
                }
                if ui.small_button("+").on_hover_text("Nova aba HTTP").clicked() {
                    new_tab_clicked = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ds_secondary_button(ui, "Voltar ao Editor", true, palette).clicked() {
                        state.workbench_open = false;
                    }
                });
            });
        });

    if let Some(i) = close_tab_idx {
        state.close_tab(i);
    }
    if new_tab_clicked {
        state.open_request_in_tab(ApiRequest::default());
    }
    ui.separator();

    if let Some(report) = state.runner_report.clone() {
        render_collection_runner_report(ui, &report, state, palette);
        return notice;
    }

    let env_vars = state.merged_env_vars();
    let busy = state.busy;
    let active_idx = state.active_tab.min(state.open_tabs.len().saturating_sub(1));
    let mut trigger_send = false;
    let mut save_now = false;

    Frame::new()
        .fill(to_color(palette.bg_editor))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let Some(tab) = state.open_tabs.get_mut(active_idx) else {
                return;
            };

            // Request name, folder & save bar
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut tab.request.name)
                        .desired_width(180.0)
                        .hint_text("Nome da requisição"),
                );
                ui.add(
                    TextEdit::singleline(&mut tab.request.folder)
                        .desired_width(120.0)
                        .hint_text("Pasta (opcional)"),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ds_secondary_button(ui, "Copiar cURL", true, palette).clicked() {
                        let curl = to_code_snippet(&tab.request, &env_vars, SnippetLang::Curl);
                        ui.ctx().copy_text(curl);
                        notice = Some("Comando cURL copiado.".to_owned());
                    }
                    if workspace_root.is_some()
                        && ds_secondary_button(ui, "Salvar", true, palette).clicked()
                    {
                        save_now = true;
                    }
                });
            });

            ui.add_space(6.0);
            // URL bar
            ui.horizontal(|ui| {
                let m_col = method_color(tab.request.method, palette);
                egui::ComboBox::from_id_salt(("cj_http_method", tab.id))
                    .selected_text(
                        RichText::new(tab.request.method.as_str())
                            .monospace()
                            .strong()
                            .color(m_col),
                    )
                    .width(86.0)
                    .show_ui(ui, |ui| {
                        for m in HttpMethod::ALL {
                            ui.selectable_value(
                                &mut tab.request.method,
                                m,
                                RichText::new(m.as_str())
                                    .monospace()
                                    .color(method_color(m, palette)),
                            );
                        }
                    });

                let url_resp = ui.add(
                    TextEdit::singleline(&mut tab.request.url)
                        .desired_width((ui.available_width() - 102.0).max(160.0))
                        .hint_text("https://api.exemplo.com/v1/recurso ou {{baseUrl}}/endpoint"),
                );
                let enter = url_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let send_lbl = if busy { "Enviando..." } else { "Enviar" };
                if (ds_primary_button(ui, send_lbl, !busy, false, palette).clicked()
                    || (enter && !busy))
                    && !tab.request.url.trim().is_empty()
                {
                    trigger_send = true;
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (rtab, label) in [
                    (RequestEditorTab::Body, "Body"),
                    (RequestEditorTab::Params, "Params"),
                    (RequestEditorTab::Headers, "Headers"),
                    (RequestEditorTab::Auth, "Auth"),
                    (RequestEditorTab::Asserts, "Asserts"),
                    (RequestEditorTab::Captures, "Capturar Vars"),
                ] {
                    if ds_panel_tab(ui, tab.req_tab == rtab, label, palette).clicked() {
                        tab.req_tab = rtab;
                    }
                }
            });
            ui.separator();

            let req_pane_h = (ui.available_height() * 0.40).clamp(115.0, 230.0);
            ScrollArea::vertical()
                .id_salt(("cj_http_req_pane", tab.id))
                .max_height(req_pane_h)
                .show(ui, |ui| {
                    render_request_tab_content(ui, tab, palette);
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            render_response_section(ui, tab, &env_vars, busy, palette, &mut notice);
        });

    if save_now
        && let Some(root) = workspace_root
        && let Some(tab) = state.open_tabs.get_mut(active_idx)
    {
        match save_request(root, &mut tab.request) {
            Ok(saved) => {
                state.refresh_workspace(root);
                notice = Some(format!(
                    "Requisição salva em {}.",
                    saved.strip_prefix(root).unwrap_or(&saved).display()
                ));
            }
            Err(err) => notice = Some(format!("Erro ao salvar: {err}")),
        }
    }
    if trigger_send {
        state.trigger_send_active(ui.ctx().clone());
    }

    notice
}

fn render_collection_runner_report(
    ui: &mut egui::Ui,
    report: &CollectionRunReport,
    state: &mut HttpClientState,
    palette: ThemePalette,
) {
    Frame::new()
        .fill(to_color(palette.bg_editor))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            let total = report.items.len();
            let ok = report
                .items
                .iter()
                .filter(|i| i.error.is_none() && i.assertions_passed == i.assertions_total)
                .count();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Resultado da Coleção: {ok}/{total} passaram · {} ms",
                        report.total_ms
                    ))
                    .strong()
                    .color(to_color(if ok == total {
                        palette.success
                    } else {
                        palette.warning
                    })),
                );
                if ds_secondary_button(ui, "Fechar Relatório", true, palette).clicked() {
                    state.runner_report = None;
                }
            });
            ui.add_space(8.0);
            ScrollArea::vertical()
                .id_salt("cj_runner_report_scroll")
                .show(ui, |ui| {
                    for item in &report.items {
                        let passed = item.error.is_none()
                            && item.assertions_passed == item.assertions_total;
                        let col = to_color(if passed {
                            palette.success
                        } else {
                            palette.danger
                        });
                        Frame::new()
                            .fill(to_color(palette.bg_panel))
                            .stroke(Stroke::new(0.5, to_color(palette.border)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(if passed { "[OK]" } else { "[FAIL]" })
                                            .monospace()
                                            .small()
                                            .strong()
                                            .color(col),
                                    );
                                    ui.label(
                                        RichText::new(item.method.as_str())
                                            .monospace()
                                            .small()
                                            .color(method_color(item.method, palette)),
                                    );
                                    ui.label(RichText::new(&item.request_name).strong().small());
                                    if let Some(st) = item.status {
                                        ui.label(
                                            RichText::new(format!(
                                                "HTTP {st} · {} ms · asserts {}/{}",
                                                item.elapsed_ms,
                                                item.assertions_passed,
                                                item.assertions_total
                                            ))
                                            .small()
                                            .monospace()
                                            .color(to_color(palette.text_muted)),
                                        );
                                    }
                                });
                                if let Some(err) = &item.error {
                                    ui.label(
                                        RichText::new(err)
                                            .small()
                                            .color(to_color(palette.danger)),
                                    );
                                }
                            });
                        ui.add_space(4.0);
                    }
                });
        });
}

#[allow(clippy::too_many_lines)]
fn render_request_tab_content(
    ui: &mut egui::Ui,
    tab: &mut OpenRequestTab,
    palette: ThemePalette,
) {
    match tab.req_tab {
        RequestEditorTab::Body => {
            ui.horizontal_wrapped(|ui| {
                for kind in BodyKind::ALL {
                    ui.selectable_value(&mut tab.request.body_kind, kind, kind.display_name());
                }
                if tab.request.body_kind == BodyKind::Json
                    && ui.small_button("Formatar JSON").clicked()
                    && let Ok(val) =
                        serde_json::from_str::<serde_json::Value>(&tab.request.body_text)
                    && let Ok(pretty) = serde_json::to_string_pretty(&val)
                {
                    tab.request.body_text = pretty;
                }
            });
            ui.add_space(4.0);
            match tab.request.body_kind {
                BodyKind::None => {
                    ui.label(
                        RichText::new("Esta requisição não envia corpo (body).")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                }
                BodyKind::Json | BodyKind::Text => {
                    ui.add(
                        TextEdit::multiline(&mut tab.request.body_text)
                            .code_editor()
                            .desired_rows(6)
                            .desired_width(f32::INFINITY),
                    );
                }
                BodyKind::FormUrlEncoded => {
                    render_kv_editor(ui, &mut tab.request.form_fields, "campo", "valor");
                }
                BodyKind::Multipart => {
                    let mut remove_idx = None;
                    for (i, f) in tab.request.multipart_fields.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut f.enabled, "");
                            ui.add(
                                TextEdit::singleline(&mut f.key)
                                    .desired_width(120.0)
                                    .hint_text("campo"),
                            );
                            ui.checkbox(&mut f.is_file, "Arq");
                            ui.add(
                                TextEdit::singleline(&mut f.value)
                                    .desired_width((ui.available_width() - 260.0).max(110.0))
                                    .hint_text(if f.is_file {
                                        "Caminho do arquivo"
                                    } else {
                                        "valor"
                                    }),
                            );
                            if f.is_file
                                && ui.small_button("...").clicked()
                                && let Some(picked) = rfd::FileDialog::new().pick_file()
                            {
                                f.value = picked.display().to_string();
                            }
                            if ui.small_button("x").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove_idx {
                        tab.request.multipart_fields.remove(i);
                    }
                    if ui.small_button("+ Campo Multipart").clicked() {
                        tab.request.multipart_fields.push(MultipartField {
                            enabled: true,
                            key: String::new(),
                            value: String::new(),
                            is_file: false,
                        });
                    }
                }
                BodyKind::GraphQl => {
                    ui.label(RichText::new("Query GraphQL:").small());
                    ui.add(
                        TextEdit::multiline(&mut tab.request.body_text)
                            .code_editor()
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .hint_text("query { viewer { id name } }"),
                    );
                    ui.label(RichText::new("Variables (JSON):").small());
                    ui.add(
                        TextEdit::multiline(&mut tab.request.graphql_variables)
                            .code_editor()
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                }
            }
        }
        RequestEditorTab::Params => {
            render_kv_editor(ui, &mut tab.request.query_params, "param", "valor");
        }
        RequestEditorTab::Headers => {
            render_kv_editor(ui, &mut tab.request.headers, "Header", "Valor");
        }
        RequestEditorTab::Auth => {
            let mut mode = match tab.request.auth {
                AuthConfig::None => 0,
                AuthConfig::Bearer { .. } => 1,
                AuthConfig::Basic { .. } => 2,
                AuthConfig::ApiKey { .. } => 3,
            };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut mode, 0, "Sem Auth");
                ui.selectable_value(&mut mode, 1, "Bearer Token");
                ui.selectable_value(&mut mode, 2, "Basic Auth");
                ui.selectable_value(&mut mode, 3, "API Key");
            });
            match (mode, &tab.request.auth) {
                (0, AuthConfig::None)
                | (1, AuthConfig::Bearer { .. })
                | (2, AuthConfig::Basic { .. })
                | (3, AuthConfig::ApiKey { .. }) => {}
                (0, _) => tab.request.auth = AuthConfig::None,
                (1, _) => {
                    tab.request.auth = AuthConfig::Bearer {
                        token: "{{token}}".to_owned(),
                    };
                }
                (2, _) => {
                    tab.request.auth = AuthConfig::Basic {
                        username: String::new(),
                        password: String::new(),
                    };
                }
                _ => {
                    tab.request.auth = AuthConfig::ApiKey {
                        key: "X-API-Key".to_owned(),
                        value: "{{apiKey}}".to_owned(),
                        in_query: false,
                    };
                }
            }
            ui.add_space(6.0);
            match &mut tab.request.auth {
                AuthConfig::None => {
                    ui.label(
                        RichText::new("Nenhum cabeçalho de autenticação será enviado.")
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
                AuthConfig::ApiKey {
                    key,
                    value,
                    in_query,
                } => {
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(key).desired_width(160.0).hint_text("X-API-Key"));
                        ui.add(TextEdit::singleline(value).desired_width(220.0).hint_text("Valor"));
                        ui.checkbox(in_query, "Enviar na Query");
                    });
                }
            }
        }
        RequestEditorTab::Asserts => {
            let mut remove_idx = None;
            for (i, a) in tab.request.assertions.iter_mut().enumerate() {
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
                tab.request.assertions.remove(i);
            }
            if ui.small_button("+ Adicionar Assert").clicked() {
                tab.request.assertions.push(BruAssertion {
                    expr: "res.status".to_owned(),
                    expectation: "eq 200".to_owned(),
                });
            }
        }
        RequestEditorTab::Captures => {
            ui.label(
                RichText::new(
                    "Extraia valores da resposta JSON automaticamente para variáveis do ambiente (ex.: token <- res.body.accessToken).",
                )
                .small()
                .color(to_color(palette.text_muted)),
            );
            let mut remove_idx = None;
            for (i, cap) in tab.request.captures.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut cap.var_name)
                            .desired_width(140.0)
                            .hint_text("token"),
                    );
                    ui.label("<-");
                    ui.add(
                        TextEdit::singleline(&mut cap.expr)
                            .desired_width(220.0)
                            .hint_text("res.body.accessToken"),
                    );
                    if ui.small_button("x").clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                tab.request.captures.remove(i);
            }
            if ui.small_button("+ Capturar Variável").clicked() {
                tab.request.captures.push(PostResponseCapture {
                    var_name: "token".to_owned(),
                    expr: "res.body.accessToken".to_owned(),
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
    tab: &mut OpenRequestTab,
    env_vars: &BTreeMap<String, String>,
    busy: bool,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    if let Some(err) = &tab.error {
        ui.label(
            RichText::new(format!("Erro na requisição: {err}"))
                .small()
                .color(to_color(palette.danger)),
        );
    }

    let Some(resp) = &tab.response else {
        ui.label(
            RichText::new(if busy {
                "Executando requisição HTTP..."
            } else {
                "Clique em 'Enviar' para testar o endpoint e inspecionar resposta, headers, asserts e código gerado."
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
        if !resp.captured_vars.is_empty() {
            ui.label(
                RichText::new(format!("+{} var salva(s)", resp.captured_vars.len()))
                    .small()
                    .color(to_color(palette.accent)),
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
        for (rtab, label) in [
            (ResponseViewerTab::Body, "Resposta"),
            (ResponseViewerTab::Headers, "Headers"),
            (ResponseViewerTab::Tests, "Asserts"),
            (ResponseViewerTab::Code, "Gerar Código"),
        ] {
            if ds_panel_tab(ui, tab.resp_tab == rtab, label, palette).clicked() {
                tab.resp_tab = rtab;
            }
        }
    });
    ui.separator();

    ScrollArea::both()
        .id_salt(("cj_http_resp_scroll", tab.id))
        .auto_shrink([false, false])
        .show(ui, |ui| match tab.resp_tab {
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
            ResponseViewerTab::Code => {
                ui.horizontal(|ui| {
                    for lang in SnippetLang::ALL {
                        ui.selectable_value(&mut tab.snippet_lang, lang, lang.label());
                    }
                    let snippet = to_code_snippet(&tab.request, env_vars, tab.snippet_lang);
                    if ui.small_button("Copiar").clicked() {
                        ui.ctx().copy_text(snippet.clone());
                        *notice = Some("Código copiado.".to_owned());
                    }
                });
                ui.add_space(4.0);
                let snippet = to_code_snippet(&tab.request, env_vars, tab.snippet_lang);
                ui.label(
                    RichText::new(snippet)
                        .monospace()
                        .small()
                        .color(to_color(palette.text_primary)),
                );
            }
        });
}
