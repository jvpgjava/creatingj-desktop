use crate::design_system::{
    SmallIcon, ds_panel_tab, ds_primary_button, ds_secondary_button, ds_small_icon_button,
};
use crate::to_color;
use creatingj_dev_suite::discover_code_routes;
use creatingj_http_client::{
    ApiEnvironment, ApiRequest, AuthConfig, BodyKind, BruAssertion, CollectionRunOptions,
    CollectionRunReport, CookieEntry, CookieJar, HttpExecutionResponse, HttpMethod, KeyValueItem,
    MultipartField, OAuth2GrantType, OpenApiImportResult, PostResponseCapture, PreRequestAction,
    PreRequestOp, RealtimeDirection, RealtimeEvent, RealtimeHandle, RealtimeMessage,
    RealtimeProtocol, SnippetLang, connect_sse, connect_websocket, delete_request_file,
    discover_workspace_collection, execute_request_with_cookies, export_openapi_spec,
    export_postman_collection, fetch_oauth2_token, format_run_report_markdown,
    import_openapi_from_url, import_openapi_spec, import_postman_collection, interpolate_vars,
    parse_curl_command, query_json_body, run_collection_with_options, save_environment,
    save_request, to_code_snippet,
};
use creatingj_settings::ThemePalette;
use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit,
};
use std::collections::{BTreeMap, BTreeSet};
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
    PreRequest,
    Asserts,
    Captures,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseViewerTab {
    #[default]
    Body,
    Headers,
    Cookies,
    Tests,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApiSidebarMode {
    #[default]
    Collection,
    Environments,
    Cookies,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkbenchMode {
    #[default]
    Http,
    Realtime,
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
    pub response_pretty: bool,
    pub response_filter: String,
}

#[allow(clippy::enum_variant_names)]
enum ApiWorkerEvent {
    SingleDone {
        tab_id: u64,
        request: Box<ApiRequest>,
        updated_jar: CookieJar,
        result: Result<HttpExecutionResponse, String>,
    },
    CollectionDone {
        report: CollectionRunReport,
        updated_jar: CookieJar,
    },
    OAuth2Done {
        tab_id: u64,
        result: Result<String, String>,
    },
    OpenApiUrlDone(Result<OpenApiImportResult, String>),
}

#[allow(clippy::struct_excessive_bools)]
pub struct HttpClientState {
    pub workbench_open: bool,
    pub workbench_mode: WorkbenchMode,
    pub sidebar_mode: ApiSidebarMode,
    pub search_filter: String,
    pub collection_requests: Vec<ApiRequest>,
    pub environments: Vec<ApiEnvironment>,
    pub selected_env_idx: Option<usize>,
    pub custom_vars: BTreeMap<String, String>,
    pub cookie_jar: CookieJar,
    pub new_cookie_domain: String,
    pub new_cookie_name: String,
    pub new_cookie_val: String,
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
    pub show_openapi_import: bool,
    pub openapi_url_input: String,
    pub runner_folder_filter: String,
    pub runner_delay_ms: u64,
    pub runner_stop_on_error: bool,
    pub runner_report: Option<CollectionRunReport>,
    pub busy: bool,
    rx: Option<Receiver<ApiWorkerEvent>>,
    // Realtime WebSocket / SSE client state
    pub rt_protocol: RealtimeProtocol,
    pub rt_url: String,
    pub rt_headers: Vec<KeyValueItem>,
    pub rt_draft_message: String,
    pub rt_connected: bool,
    pub rt_status: String,
    pub rt_messages: Vec<RealtimeMessage>,
    rt_handle: Option<RealtimeHandle>,
    rt_rx: Option<Receiver<RealtimeEvent>>,
}

impl Default for HttpClientState {
    fn default() -> Self {
        Self {
            workbench_open: false,
            workbench_mode: WorkbenchMode::Http,
            sidebar_mode: ApiSidebarMode::Collection,
            search_filter: String::new(),
            collection_requests: Vec::new(),
            environments: Vec::new(),
            selected_env_idx: None,
            custom_vars: BTreeMap::new(),
            cookie_jar: CookieJar::default(),
            new_cookie_domain: "localhost".to_owned(),
            new_cookie_name: String::new(),
            new_cookie_val: String::new(),
            new_env_name: String::new(),
            new_var_key: String::new(),
            new_var_val: String::new(),
            new_var_secret: false,
            open_tabs: vec![new_open_tab(1, ApiRequest::default())],
            active_tab: 0,
            next_tab_id: 2,
            history: Vec::new(),
            show_curl_import: false,
            curl_import_text: String::new(),
            show_openapi_import: false,
            openapi_url_input: "http://localhost:8080/v3/api-docs".to_owned(),
            runner_folder_filter: String::new(),
            runner_delay_ms: 0,
            runner_stop_on_error: false,
            runner_report: None,
            busy: false,
            rx: None,
            rt_protocol: RealtimeProtocol::WebSocket,
            rt_url: "wss://echo.websocket.events".to_owned(),
            rt_headers: Vec::new(),
            rt_draft_message: "{\"hello\":\"creatingj\"}".to_owned(),
            rt_connected: false,
            rt_status: "Desconectado".to_owned(),
            rt_messages: Vec::new(),
            rt_handle: None,
            rt_rx: None,
        }
    }
}

fn new_open_tab(id: u64, request: ApiRequest) -> OpenRequestTab {
    OpenRequestTab {
        id,
        request,
        response: None,
        error: None,
        req_tab: RequestEditorTab::Body,
        resp_tab: ResponseViewerTab::Body,
        snippet_lang: SnippetLang::Curl,
        response_pretty: true,
        response_filter: String::new(),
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
        self.workbench_mode = WorkbenchMode::Http;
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
        self.open_tabs.push(new_open_tab(id, req));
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

    fn apply_imported_openapi(&mut self, imported: OpenApiImportResult) -> String {
        let count = imported.requests.len();
        if let Some(base) = imported.base_url {
            self.apply_captured_vars(&[("baseUrl".to_owned(), base)]);
        }
        if let Some(first) = imported.requests.first().cloned() {
            self.open_request_in_tab(first);
        }
        for req in imported.requests {
            self.collection_requests.push(req);
        }
        format!(
            "OpenAPI '{}' importada: {count} endpoint(s) prontos (salve ou use no workspace).",
            imported.title
        )
    }

    pub fn import_routes_from_workspace(&mut self, root: &Path) -> String {
        let discovered = discover_code_routes(root);
        if discovered.is_empty() {
            return "Nenhuma rota HTTP detectada automaticamente neste workspace.".to_owned();
        }
        let mut fws = BTreeSet::new();
        let mut reqs = Vec::with_capacity(discovered.len());
        for (idx, r) in discovered.into_iter().enumerate() {
            fws.insert(r.framework.clone());
            reqs.push(r.to_api_request(idx + 1));
        }
        let count = reqs.len();
        if !self.merged_env_vars().contains_key("baseUrl") {
            self.apply_captured_vars(&[("baseUrl".to_owned(), "http://localhost:8080".to_owned())]);
        }
        for mut req in reqs {
            let _ = save_request(root, &mut req);
        }
        self.refresh_workspace(root);
        if let Some(first) = self.collection_requests.first().cloned() {
            self.open_request_in_tab(first);
        }
        let fw_list: Vec<String> = fws.into_iter().collect();
        format!(
            "{count} rota(s) descobertas no código ({}) e importadas para o API Client!",
            fw_list.join(", ")
        )
    }

    #[allow(clippy::too_many_lines)]
    pub fn poll_response(&mut self) -> Option<String> {
        let mut out_msg = None;

        // Poll Realtime WebSocket / SSE events without busy-waiting
        if let Some(rt_rx) = &self.rt_rx {
            let mut disconnected = false;
            while let Ok(ev) = rt_rx.try_recv() {
                match ev {
                    RealtimeEvent::Connected(msg) => {
                        self.rt_connected = true;
                        self.rt_status.clone_from(&msg);
                        self.rt_messages.push(RealtimeMessage {
                            timestamp_ms: 0,
                            direction: RealtimeDirection::System,
                            event_name: Some("connected".to_owned()),
                            payload: msg,
                        });
                    }
                    RealtimeEvent::Message(msg) => {
                        self.rt_messages.push(msg);
                        if self.rt_messages.len() > 500 {
                            let drop_n = self.rt_messages.len() - 500;
                            self.rt_messages.drain(..drop_n);
                        }
                    }
                    RealtimeEvent::Closed(msg) => {
                        self.rt_connected = false;
                        self.rt_status.clone_from(&msg);
                        self.rt_messages.push(RealtimeMessage {
                            timestamp_ms: 0,
                            direction: RealtimeDirection::System,
                            event_name: Some("closed".to_owned()),
                            payload: msg,
                        });
                        disconnected = true;
                    }
                    RealtimeEvent::Error(err) => {
                        self.rt_connected = false;
                        self.rt_status = format!("Erro: {err}");
                        self.rt_messages.push(RealtimeMessage {
                            timestamp_ms: 0,
                            direction: RealtimeDirection::System,
                            event_name: Some("error".to_owned()),
                            payload: err,
                        });
                        disconnected = true;
                    }
                }
            }
            if disconnected {
                self.rt_rx = None;
                self.rt_handle = None;
            }
        }

        let Some(rx) = self.rx.as_ref() else {
            return out_msg;
        };
        match rx.try_recv() {
            Ok(ApiWorkerEvent::SingleDone {
                tab_id,
                request,
                updated_jar,
                result,
            }) => {
                self.rx = None;
                self.busy = false;
                self.cookie_jar = updated_jar;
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
                        self.history.truncate(40);
                        let cap_note = if captured.is_empty() {
                            String::new()
                        } else {
                            format!(" · {} var capturada(s)", captured.len())
                        };
                        let cookie_note = if resp.set_cookies.is_empty() {
                            String::new()
                        } else {
                            format!(" · {} cookie(s)", resp.set_cookies.len())
                        };
                        let msg = format!(
                            "HTTP {} {} ({} ms · {} B){cap_note}{cookie_note}",
                            resp.status, resp.status_text, resp.elapsed_ms, resp.size_bytes
                        );
                        if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.response = Some(resp);
                            tab.error = None;
                        }
                        out_msg = Some(msg);
                    }
                    Err(err) => {
                        if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.error = Some(err.clone());
                        }
                        out_msg = Some(format!("Erro HTTP: {err}"));
                    }
                }
            }
            Ok(ApiWorkerEvent::CollectionDone {
                report,
                updated_jar,
            }) => {
                self.rx = None;
                self.busy = false;
                self.cookie_jar = updated_jar;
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
                out_msg = Some(format!(
                    "Coleção executada: {ok_count}/{total} OK ({} ms).",
                    report.total_ms
                ));
                self.runner_report = Some(report);
            }
            Ok(ApiWorkerEvent::OAuth2Done { tab_id, result }) => {
                self.rx = None;
                self.busy = false;
                match result {
                    Ok(token) => {
                        if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.id == tab_id)
                            && let AuthConfig::OAuth2 { access_token, .. } = &mut tab.request.auth
                        {
                            access_token.clone_from(&token);
                        }
                        self.apply_captured_vars(&[("oauth_token".to_owned(), token)]);
                        out_msg = Some(
                            "Token OAuth 2.0 obtido e salvo em {{oauth_token}}!".to_owned(),
                        );
                    }
                    Err(err) => {
                        out_msg = Some(format!("Erro OAuth 2.0: {err}"));
                    }
                }
            }
            Ok(ApiWorkerEvent::OpenApiUrlDone(result)) => {
                self.rx = None;
                self.busy = false;
                match result {
                    Ok(imported) => {
                        out_msg = Some(self.apply_imported_openapi(imported));
                        self.show_openapi_import = false;
                    }
                    Err(err) => {
                        out_msg = Some(format!("Erro ao importar OpenAPI: {err}"));
                    }
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        out_msg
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
        let mut jar = self.cookie_jar.clone();

        self.busy = true;
        self.runner_report = None;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let result = execute_request_with_cookies(&req, &vars, &mut jar)
                .map_err(|e| e.to_string());
            let _ = tx.send(ApiWorkerEvent::SingleDone {
                tab_id,
                request: Box::new(req),
                updated_jar: jar,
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
        self.workbench_mode = WorkbenchMode::Http;
        let reqs = self.collection_requests.clone();
        let vars = self.merged_env_vars();
        let mut jar = self.cookie_jar.clone();
        let opts = CollectionRunOptions {
            folder_filter: if self.runner_folder_filter.trim().is_empty() {
                None
            } else {
                Some(self.runner_folder_filter.clone())
            },
            delay_ms: self.runner_delay_ms,
            stop_on_error: self.runner_stop_on_error,
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let report = run_collection_with_options(&reqs, &vars, &mut jar, &opts);
            let _ = tx.send(ApiWorkerEvent::CollectionDone {
                report,
                updated_jar: jar,
            });
            ctx.request_repaint();
        });
    }

    pub fn trigger_oauth2_fetch(&mut self, ctx: egui::Context) {
        if self.busy {
            return;
        }
        let idx = self.active_tab.min(self.open_tabs.len().saturating_sub(1));
        let Some(tab) = self.open_tabs.get(idx) else {
            return;
        };
        let AuthConfig::OAuth2 {
            grant_type,
            token_url,
            client_id,
            client_secret,
            username,
            password,
            scope,
            ..
        } = &tab.request.auth
        else {
            return;
        };
        let tab_id = tab.id;
        let grant_type = *grant_type;
        let token_url = token_url.clone();
        let client_id = client_id.clone();
        let client_secret = client_secret.clone();
        let username = username.clone();
        let password = password.clone();
        let scope = scope.clone();
        let vars = self.merged_env_vars();

        self.busy = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = fetch_oauth2_token(
                grant_type,
                &token_url,
                &client_id,
                &client_secret,
                &username,
                &password,
                &scope,
                &vars,
            )
            .map(|r| r.access_token)
            .map_err(|e| e.to_string());
            let _ = tx.send(ApiWorkerEvent::OAuth2Done {
                tab_id,
                result: res,
            });
            ctx.request_repaint();
        });
    }

    pub fn trigger_openapi_url_import(&mut self, ctx: egui::Context) {
        if self.busy {
            return;
        }
        let url = self.openapi_url_input.trim().to_owned();
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = import_openapi_from_url(&url).map_err(|e| e.to_string());
            let _ = tx.send(ApiWorkerEvent::OpenApiUrlDone(res));
            ctx.request_repaint();
        });
    }

    pub fn trigger_realtime_connect(&mut self, ctx: egui::Context) {
        self.trigger_realtime_disconnect();
        let vars = self.merged_env_vars();
        let url = interpolate_vars(self.rt_url.trim(), &vars);
        let headers: Vec<(String, String)> = self
            .rt_headers
            .iter()
            .filter(|h| h.enabled && !h.key.trim().is_empty())
            .map(|h| {
                (
                    interpolate_vars(h.key.trim(), &vars),
                    interpolate_vars(h.value.trim(), &vars),
                )
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        self.rt_rx = Some(rx);
        "Conectando...".clone_into(&mut self.rt_status);
        let handle = match self.rt_protocol {
            RealtimeProtocol::WebSocket => connect_websocket(url, headers, move |ev| {
                let _ = tx.send(ev);
                ctx.request_repaint();
            }),
            RealtimeProtocol::Sse => connect_sse(url, headers, move |ev| {
                let _ = tx.send(ev);
                ctx.request_repaint();
            }),
        };
        self.rt_handle = Some(handle);
    }

    pub fn trigger_realtime_disconnect(&mut self) {
        if let Some(h) = self.rt_handle.take() {
            h.close();
        }
        self.rt_connected = false;
        "Desconectado".clone_into(&mut self.rt_status);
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

/// Renders the `CreatingJ` API Client left sidebar (Collections, Environments, Cookies, History, Importers/Exporters).
#[allow(clippy::too_many_lines)]
pub fn render_http_sidebar(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("API CLIENT")
                .small()
                .strong()
                .color(to_color(palette.accent)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ds_small_icon_button(ui, SmallIcon::Refresh, "Recarregar coleção do projeto", palette)
                .clicked()
                && let Some(root) = workspace_root
            {
                state.refresh_workspace(root);
                notice = Some(format!(
                    "API Client: {} requisição(ões) e {} ambiente(s).",
                    state.collection_requests.len(),
                    state.environments.len()
                ));
            }
            if ui
                .small_button(if state.workbench_mode == WorkbenchMode::Realtime && state.workbench_open {
                    "HTTP"
                } else {
                    "WS/SSE"
                })
                .on_hover_text("Alternar entre Cliente HTTP/REST e Tempo Real (WebSocket / SSE)")
                .clicked()
            {
                state.workbench_open = true;
                state.workbench_mode = if state.workbench_mode == WorkbenchMode::Realtime {
                    WorkbenchMode::Http
                } else {
                    WorkbenchMode::Realtime
                };
            }
        });
    });

    ui.add_space(4.0);
    // Primary action row: New / cURL / Postman / OpenAPI
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui
            .small_button("+ Nova")
            .on_hover_text("Criar nova requisição em aba")
            .clicked()
        {
            state.open_request_in_tab(ApiRequest::default());
        }
        if ui
            .small_button("cURL")
            .on_hover_text("Importar comando cURL")
            .clicked()
        {
            state.show_curl_import = !state.show_curl_import;
            state.show_openapi_import = false;
        }
        if ui
            .small_button("Postman")
            .on_hover_text("Importar coleção Postman v2.1 (.json)")
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Postman JSON", &["json"])
                .pick_file()
        {
            match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| {
                import_postman_collection(&raw).map_err(|e| e.to_string())
            }) {
                Ok(reqs) => {
                    let count = reqs.len();
                    if let Some(root) = workspace_root {
                        for mut r in reqs {
                            let _ = save_request(root, &mut r);
                        }
                        state.refresh_workspace(root);
                        if let Some(first) = state.collection_requests.first().cloned() {
                            state.open_request_in_tab(first);
                        }
                    } else if let Some(first) = reqs.into_iter().next() {
                        state.open_request_in_tab(first);
                    }
                    notice = Some(format!("Coleção Postman importada ({count} requisições)!"));
                }
                Err(err) => notice = Some(format!("Erro ao importar Postman: {err}")),
            }
        }
        if ui
            .small_button("OpenAPI")
            .on_hover_text("Importar especificação OpenAPI / Swagger (JSON, YAML ou URL)")
            .clicked()
        {
            state.show_openapi_import = !state.show_openapi_import;
            state.show_curl_import = false;
        }
        if ui
            .add_enabled(
                workspace_root.is_some(),
                egui::Button::new(
                    RichText::new("Escanear Código")
                        .small()
                        .color(to_color(palette.success)),
                ),
            )
            .on_hover_text(
                "Auto-descobrir rotas HTTP direto do código (Spring, Django, FastAPI, Express, NestJS, Next.js, Axum, Go, ASP.NET, Laravel, Rails...)",
            )
            .clicked()
            && let Some(root) = workspace_root
        {
            notice = Some(state.import_routes_from_workspace(root));
        }
    });

    if !state.collection_requests.is_empty() {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .small_button("Exp. Postman")
                .on_hover_text("Exportar coleção como Postman v2.1 JSON")
                .clicked()
                && let Some(dest) = rfd::FileDialog::new()
                    .set_file_name("creatingj-collection.postman.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
            {
                let json = export_postman_collection("CreatingJ Collection", &state.collection_requests);
                match fs::write(&dest, json) {
                    Ok(()) => notice = Some(format!("Exportado Postman em {}", dest.display())),
                    Err(err) => notice = Some(format!("Erro ao exportar: {err}")),
                }
            }
            if ui
                .small_button("Exp. OpenAPI")
                .on_hover_text("Exportar coleção como OpenAPI 3.0.3 JSON")
                .clicked()
                && let Some(dest) = rfd::FileDialog::new()
                    .set_file_name("openapi.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
            {
                let json = export_openapi_spec("CreatingJ API", &state.collection_requests);
                match fs::write(&dest, json) {
                    Ok(()) => notice = Some(format!("Exportado OpenAPI em {}", dest.display())),
                    Err(err) => notice = Some(format!("Erro ao exportar: {err}")),
                }
            }
        });
    }

    if state.show_curl_import {
        render_curl_import_box(ui, state, palette, &mut notice);
    }
    if state.show_openapi_import {
        render_openapi_import_box(ui, state, workspace_root, palette, &mut notice);
    }

    ui.add_space(4.0);
    // Environment selector bar
    let env_label = state
        .selected_env_idx
        .and_then(|i| state.environments.get(i))
        .map_or_else(|| "Sem ambiente".to_owned(), |e| e.name.clone());
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Amb:")
                .small()
                .color(to_color(palette.text_muted)),
        );
        egui::ComboBox::from_id_salt("cj_api_env_combo")
            .width((ui.available_width() - 6.0).max(100.0))
            .selected_text(env_label)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(state.selected_env_idx.is_none(), "Sem ambiente")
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
    let cookie_lbl = if state.cookie_jar.entries.is_empty() {
        "Cookies".to_owned()
    } else {
        format!("Cookies ({})", state.cookie_jar.entries.len())
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ds_panel_tab(
            ui,
            state.sidebar_mode == ApiSidebarMode::Collection,
            "Coleção",
            palette,
        )
        .clicked()
        {
            state.sidebar_mode = ApiSidebarMode::Collection;
        }
        if ds_panel_tab(
            ui,
            state.sidebar_mode == ApiSidebarMode::Environments,
            "Amb.",
            palette,
        )
        .clicked()
        {
            state.sidebar_mode = ApiSidebarMode::Environments;
        }
        if ds_panel_tab(
            ui,
            state.sidebar_mode == ApiSidebarMode::Cookies,
            &cookie_lbl,
            palette,
        )
        .clicked()
        {
            state.sidebar_mode = ApiSidebarMode::Cookies;
        }
        if ds_panel_tab(
            ui,
            state.sidebar_mode == ApiSidebarMode::History,
            "Hist.",
            palette,
        )
        .clicked()
        {
            state.sidebar_mode = ApiSidebarMode::History;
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
        ApiSidebarMode::Cookies => {
            render_cookie_jar_sidebar(ui, state, palette, &mut notice);
        }
        ApiSidebarMode::History => render_history_list(ui, state, palette),
    }

    notice
}

fn render_curl_import_box(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.add_space(4.0);
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Colar comando cURL:")
                    .small()
                    .strong()
                    .color(to_color(palette.text_primary)),
            );
            ui.add(
                TextEdit::multiline(&mut state.curl_import_text)
                    .code_editor()
                    .desired_rows(3)
                    .desired_width(ui.available_width())
                    .hint_text("curl -X POST https://... -H 'Authorization: Bearer ...'"),
            );
            ui.horizontal(|ui| {
                if ds_primary_button(ui, "Importar", true, false, palette).clicked() {
                    match parse_curl_command(&state.curl_import_text) {
                        Ok(req) => {
                            state.open_request_in_tab(req);
                            state.curl_import_text.clear();
                            state.show_curl_import = false;
                            *notice = Some("Requisição cURL importada!".to_owned());
                        }
                        Err(err) => *notice = Some(format!("Erro cURL: {err}")),
                    }
                }
                if ds_secondary_button(ui, "Cancelar", true, palette).clicked() {
                    state.show_curl_import = false;
                }
            });
        });
}

fn render_openapi_import_box(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.add_space(4.0);
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Importar OpenAPI / Swagger (JSON ou YAML)")
                    .small()
                    .strong()
                    .color(to_color(palette.text_primary)),
            );
            ui.add(
                TextEdit::singleline(&mut state.openapi_url_input)
                    .desired_width(ui.available_width())
                    .hint_text("https://.../openapi.json ou /v3/api-docs"),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!state.busy, egui::Button::new("Da URL"))
                    .clicked()
                {
                    state.trigger_openapi_url_import(ui.ctx().clone());
                }
                if ui.button("Arquivo...").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("OpenAPI JSON/YAML", &["json", "yaml", "yml"])
                        .pick_file()
                {
                    match fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|raw| import_openapi_spec(&raw).map_err(|e| e.to_string()))
                    {
                        Ok(imported) => {
                            if let Some(root) = workspace_root {
                                let count = imported.requests.len();
                                if let Some(base) = &imported.base_url {
                                    state.apply_captured_vars(&[("baseUrl".to_owned(), base.clone())]);
                                }
                                for mut r in imported.requests {
                                    let _ = save_request(root, &mut r);
                                }
                                state.refresh_workspace(root);
                                if let Some(first) = state.collection_requests.first().cloned() {
                                    state.open_request_in_tab(first);
                                }
                                *notice = Some(format!(
                                    "OpenAPI '{}' salva no workspace ({count} endpoints)!",
                                    imported.title
                                ));
                            } else {
                                *notice = Some(state.apply_imported_openapi(imported));
                            }
                            state.show_openapi_import = false;
                        }
                        Err(err) => *notice = Some(format!("Erro OpenAPI: {err}")),
                    }
                }
                if ui.small_button("Fechar").clicked() {
                    state.show_openapi_import = false;
                }
            });
        });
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
                egui::Button::new(
                    RichText::new("Rodar Tudo")
                        .small()
                        .color(to_color(palette.success)),
                ),
            )
            .on_hover_text("Executar requisições em sequência (Collection Runner)")
            .clicked()
        {
            state.trigger_run_collection(ui.ctx().clone());
        }
    });

    // Runner options compact row (folder filter + delay + stop on error)
    let folders: BTreeSet<String> = state
        .collection_requests
        .iter()
        .filter(|r| !r.folder.is_empty())
        .map(|r| r.folder.clone())
        .collect();
    if !folders.is_empty() {
        ui.horizontal(|ui| {
            let sel_txt = if state.runner_folder_filter.is_empty() {
                "Pasta: Todas".to_owned()
            } else {
                format!("Pasta: {}", state.runner_folder_filter)
            };
            egui::ComboBox::from_id_salt("cj_runner_folder_combo")
                .width(120.0)
                .selected_text(sel_txt)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(state.runner_folder_filter.is_empty(), "Todas")
                        .clicked()
                    {
                        state.runner_folder_filter.clear();
                    }
                    for f in &folders {
                        if ui
                            .selectable_label(state.runner_folder_filter == *f, f)
                            .clicked()
                        {
                            state.runner_folder_filter.clone_from(f);
                        }
                    }
                });
            ui.checkbox(&mut state.runner_stop_on_error, "Parar erro");
        });
    }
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
                        "Nenhuma requisição salva ainda. Clique em '+ Nova', importe cURL, Postman ou OpenAPI/Swagger.",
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
                                .button(
                                    RichText::new("Excluir arquivo")
                                        .color(to_color(palette.danger)),
                                )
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

fn render_cookie_jar_sidebar(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Cookie Jar automático")
                .small()
                .strong()
                .color(to_color(palette.text_primary)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !state.cookie_jar.entries.is_empty() && ui.small_button("Limpar").clicked() {
                state.cookie_jar.clear();
                *notice = Some("Cookie Jar limpo.".to_owned());
            }
        });
    });
    ui.add(
        TextEdit::singleline(&mut state.new_cookie_domain)
            .desired_width(ui.available_width())
            .hint_text("Domínio (ex: localhost)"),
    );
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.new_cookie_name)
                .desired_width(72.0)
                .hint_text("nome"),
        );
        ui.add(
            TextEdit::singleline(&mut state.new_cookie_val)
                .desired_width((ui.available_width() - 106.0).max(55.0))
                .hint_text("valor"),
        );
        if ui.small_button("+").clicked()
            && !state.new_cookie_name.trim().is_empty()
            && !state.new_cookie_domain.trim().is_empty()
        {
            state.cookie_jar.set_cookie(CookieEntry {
                domain: state.new_cookie_domain.trim().to_owned(),
                path: "/".to_owned(),
                name: state.new_cookie_name.trim().to_owned(),
                value: state.new_cookie_val.trim().to_owned(),
                secure: false,
                http_only: false,
            });
            state.new_cookie_name.clear();
            state.new_cookie_val.clear();
        }
    });
    ui.add_space(4.0);
    let mut to_remove: Option<(String, String)> = None;
    ScrollArea::vertical()
        .id_salt("cj_api_cookies_scroll")
        .show(ui, |ui| {
            if state.cookie_jar.entries.is_empty() {
                ui.label(
                    RichText::new(
                        "Cookies Set-Cookie das respostas são armazenados e reenviados automaticamente por domínio.",
                    )
                    .small()
                    .color(to_color(palette.text_muted)),
                );
                return;
            }
            for c in &state.cookie_jar.entries {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&c.domain)
                            .small()
                            .color(to_color(palette.accent_secondary)),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{}={}", c.name, c.value))
                                .monospace()
                                .small()
                                .color(to_color(palette.text_primary)),
                        )
                        .truncate(),
                    );
                    if ui.small_button("x").clicked() {
                        to_remove = Some((c.domain.clone(), c.name.clone()));
                    }
                });
            }
        });
    if let Some((dom, name)) = to_remove {
        state.cookie_jar.remove(&dom, &name);
    }
}

fn render_history_list(ui: &mut egui::Ui, state: &mut HttpClientState, palette: ThemePalette) {
    let mut reopen: Option<ApiRequest> = None;
    ScrollArea::vertical()
        .id_salt("cj_api_history_scroll")
        .show(ui, |ui| {
            if state.history.is_empty() {
                ui.label(
                    RichText::new("Nenhuma requisição enviada nesta sessão.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }
            for item in &state.history {
                let m_col = method_color(item.request.method, palette);
                let s_col = if item.status < 300 {
                    to_color(palette.success)
                } else if item.status < 400 {
                    to_color(palette.accent)
                } else {
                    to_color(palette.danger)
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(item.request.method.as_str())
                            .monospace()
                            .small()
                            .strong()
                            .color(m_col),
                    );
                    ui.label(
                        RichText::new(format!("{}", item.status))
                            .monospace()
                            .small()
                            .color(s_col),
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

/// Renders the multi-tab `CreatingJ` API Client Workbench (HTTP/REST + WebSocket/SSE) inside the Central Island.
#[allow(clippy::too_many_lines)]
pub fn render_http_workbench(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    workspace_root: Option<&Path>,
    palette: ThemePalette,
) -> Option<String> {
    let mut notice = None;

    // Top Workbench Strip: Mode switcher + HTTP tabs
    let mut close_tab_idx = None;
    let mut new_tab_clicked = false;
    Frame::new()
        .fill(to_color(palette.bg_panel))
        .inner_margin(Margin::symmetric(8, 4))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ds_panel_tab(
                    ui,
                    state.workbench_mode == WorkbenchMode::Http,
                    "HTTP / REST",
                    palette,
                )
                .clicked()
                {
                    state.workbench_mode = WorkbenchMode::Http;
                }
                let rt_label = if state.rt_connected {
                    "● Tempo Real (WS/SSE)"
                } else {
                    "Tempo Real (WS/SSE)"
                };
                if ds_panel_tab(
                    ui,
                    state.workbench_mode == WorkbenchMode::Realtime,
                    rt_label,
                    palette,
                )
                .clicked()
                {
                    state.workbench_mode = WorkbenchMode::Realtime;
                }
                ui.separator();

                if state.workbench_mode == WorkbenchMode::Http {
                    ScrollArea::horizontal()
                        .id_salt("cj_api_tabs_scroll")
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (idx, tab) in state.open_tabs.iter().enumerate() {
                                    let active =
                                        idx == state.active_tab && state.runner_report.is_none();
                                    let m_col = method_color(tab.request.method, palette);
                                    let bg = if active {
                                        to_color(palette.bg_elevated)
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    Frame::new()
                                        .fill(bg)
                                        .corner_radius(CornerRadius::same(5))
                                        .inner_margin(Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                ui.label(
                                                    RichText::new(tab.request.method.as_str())
                                                        .monospace()
                                                        .small()
                                                        .strong()
                                                        .color(m_col),
                                                );
                                                if ui
                                                    .selectable_label(
                                                        active,
                                                        RichText::new(&tab.request.name).small(),
                                                    )
                                                    .clicked()
                                                {
                                                    state.active_tab = idx;
                                                    state.runner_report = None;
                                                }
                                                if state.open_tabs.len() > 1
                                                    && ui.small_button("×").clicked()
                                                {
                                                    close_tab_idx = Some(idx);
                                                }
                                            });
                                        });
                                }
                                if ui
                                    .small_button("+")
                                    .on_hover_text("Nova aba de requisição")
                                    .clicked()
                                {
                                    new_tab_clicked = true;
                                }
                            });
                        });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Voltar ao Editor").clicked() {
                        state.workbench_open = false;
                    }
                });
            });
        });

    if let Some(idx) = close_tab_idx {
        state.close_tab(idx);
    }
    if new_tab_clicked {
        state.open_request_in_tab(ApiRequest::default());
    }

    if state.workbench_mode == WorkbenchMode::Realtime {
        render_realtime_workbench(ui, state, palette, &mut notice);
        return notice;
    }

    if state.runner_report.is_some() {
        render_collection_runner_report(ui, state, palette, &mut notice);
        return notice;
    }

    let env_vars = state.merged_env_vars();
    let active_idx = state
        .active_tab
        .min(state.open_tabs.len().saturating_sub(1));
    let mut send_now = false;
    let mut save_now = false;
    let mut fetch_oauth2_now = false;

    let Some(tab) = state.open_tabs.get_mut(active_idx) else {
        return notice;
    };

    ui.add_space(6.0);
    // Request meta row: Name, Folder, Save, Copy cURL
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut tab.request.name)
                .desired_width(180.0)
                .hint_text("Nome da requisição"),
        );
        ui.add(
            TextEdit::singleline(&mut tab.request.folder)
                .desired_width(120.0)
                .hint_text("Pasta (ex: Auth)"),
        );
        if ds_secondary_button(ui, "Salvar", true, palette).clicked() {
            save_now = true;
        }
        if ui
            .small_button("Copiar cURL")
            .on_hover_text("Copiar como comando cURL")
            .clicked()
        {
            let curl = to_code_snippet(&tab.request, &env_vars, SnippetLang::Curl);
            ui.ctx().copy_text(curl);
            notice = Some("Comando cURL copiado.".to_owned());
        }
    });

    ui.add_space(4.0);
    // Method + URL + Send bar
    ui.horizontal(|ui| {
        let m_col = method_color(tab.request.method, palette);
        egui::ComboBox::from_id_salt("cj_api_method_combo")
            .width(86.0)
            .selected_text(
                RichText::new(tab.request.method.as_str())
                    .strong()
                    .color(m_col),
            )
            .show_ui(ui, |ui| {
                for m in HttpMethod::ALL {
                    let c = method_color(m, palette);
                    if ui
                        .selectable_label(
                            tab.request.method == m,
                            RichText::new(m.as_str()).strong().color(c),
                        )
                        .clicked()
                    {
                        tab.request.method = m;
                    }
                }
            });

        let url_resp = ui.add(
            TextEdit::singleline(&mut tab.request.url)
                .desired_width((ui.available_width() - 98.0).max(160.0))
                .hint_text("https://api.exemplo.com/v1/recurso ou {{baseUrl}}/rota"),
        );
        if url_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            send_now = true;
        }
        let send_lbl = if state.busy { "Enviando..." } else { "Enviar" };
        if ui
            .add_enabled(
                !state.busy,
                egui::Button::new(
                    RichText::new(send_lbl)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(to_color(palette.accent))
                .corner_radius(CornerRadius::same(6)),
            )
            .clicked()
        {
            send_now = true;
        }
    });

    ui.add_space(6.0);
    // Request editor tabs
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let tabs = [
            (RequestEditorTab::Body, "Body".to_owned()),
            (
                RequestEditorTab::Params,
                format!("Params ({})", tab.request.query_params.len()),
            ),
            (
                RequestEditorTab::Headers,
                format!("Headers ({})", tab.request.headers.len()),
            ),
            (RequestEditorTab::Auth, "Auth".to_owned()),
            (
                RequestEditorTab::PreRequest,
                format!("Pré-Req ({})", tab.request.pre_actions.len()),
            ),
            (
                RequestEditorTab::Asserts,
                format!("Asserts ({})", tab.request.assertions.len()),
            ),
            (
                RequestEditorTab::Captures,
                format!("Capturar ({})", tab.request.captures.len()),
            ),
            (RequestEditorTab::Settings, "Opções".to_owned()),
        ];
        for (kind, label) in tabs {
            if ds_panel_tab(ui, tab.req_tab == kind, &label, palette).clicked() {
                tab.req_tab = kind;
            }
        }
    });
    ui.separator();

    Frame::new()
        .fill(to_color(palette.bg_panel))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .show(ui, |ui| match tab.req_tab {
            RequestEditorTab::Body => render_body_editor(ui, &mut tab.request, palette, &mut notice),
            RequestEditorTab::Params => {
                render_kv_editor(ui, &mut tab.request.query_params, "param", "valor");
            }
            RequestEditorTab::Headers => {
                render_kv_editor(ui, &mut tab.request.headers, "Header", "Valor");
            }
            RequestEditorTab::Auth => {
                render_auth_editor(
                    ui,
                    &mut tab.request.auth,
                    state.busy,
                    palette,
                    &mut fetch_oauth2_now,
                );
            }
            RequestEditorTab::PreRequest => {
                render_pre_request_editor(ui, &mut tab.request.pre_actions, palette, &mut notice);
            }
            RequestEditorTab::Asserts => {
                render_asserts_editor(ui, &mut tab.request.assertions, palette);
            }
            RequestEditorTab::Captures => {
                render_captures_editor(ui, &mut tab.request.captures, palette);
            }
            RequestEditorTab::Settings => {
                render_request_settings(ui, &mut tab.request, palette);
            }
        });

    ui.add_space(8.0);
    render_response_panel(ui, tab, &env_vars, palette, &mut notice);

    if save_now {
        if let Some(root) = workspace_root {
            let mut req_clone = state.open_tabs[active_idx].request.clone();
            match save_request(root, &mut req_clone) {
                Ok(saved_path) => {
                    state.open_tabs[active_idx].request.file_path = Some(saved_path.clone());
                    state.refresh_workspace(root);
                    notice = Some(format!("Salvo em {}", saved_path.display()));
                }
                Err(err) => notice = Some(format!("Erro ao salvar: {err}")),
            }
        } else {
            notice = Some("Abra uma pasta/workspace para salvar requisições no Git.".to_owned());
        }
    }

    if fetch_oauth2_now {
        state.trigger_oauth2_fetch(ui.ctx().clone());
    }
    if send_now {
        state.trigger_send_active(ui.ctx().clone());
    }

    notice
}

#[allow(clippy::too_many_lines)]
fn render_realtime_workbench(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.selectable_value(
            &mut state.rt_protocol,
            RealtimeProtocol::WebSocket,
            "WebSocket (ws/wss)",
        );
        ui.selectable_value(
            &mut state.rt_protocol,
            RealtimeProtocol::Sse,
            "SSE (EventSource)",
        );
        ui.separator();
        let status_col = if state.rt_connected {
            to_color(palette.success)
        } else {
            to_color(palette.text_muted)
        };
        ui.label(
            RichText::new(format!("● {}", state.rt_status))
                .small()
                .strong()
                .color(status_col),
        );
    });

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let hint = if state.rt_protocol == RealtimeProtocol::WebSocket {
            "wss://echo.websocket.events ou ws://localhost:8080/ws"
        } else {
            "https://api.exemplo.com/v1/events (text/event-stream)"
        };
        ui.add(
            TextEdit::singleline(&mut state.rt_url)
                .desired_width((ui.available_width() - 120.0).max(180.0))
                .hint_text(hint),
        );
        if state.rt_connected {
            if ui
                .add(
                    egui::Button::new(RichText::new("Desconectar").color(Color32::WHITE))
                        .fill(to_color(palette.danger))
                        .corner_radius(CornerRadius::same(6)),
                )
                .clicked()
            {
                state.trigger_realtime_disconnect();
            }
        } else if ds_primary_button(ui, "Conectar", true, false, palette).clicked() {
            state.trigger_realtime_connect(ui.ctx().clone());
        }
    });

    ui.add_space(4.0);
    egui::CollapsingHeader::new(format!("Headers customizados ({})", state.rt_headers.len()))
        .default_open(false)
        .show(ui, |ui| {
            render_kv_editor(ui, &mut state.rt_headers, "Authorization", "Bearer {{token}}");
        });

    if state.rt_protocol == RealtimeProtocol::WebSocket {
        ui.add_space(6.0);
        Frame::new()
            .fill(to_color(palette.bg_panel))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(8))
            .stroke(Stroke::new(1.0, to_color(palette.border)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Enviar mensagem WebSocket:")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(state.rt_connected, egui::Button::new("Enviar Frame"))
                            .clicked()
                            && let Some(h) = &state.rt_handle
                        {
                            let vars = state.merged_env_vars();
                            let payload = interpolate_vars(&state.rt_draft_message, &vars);
                            if let Err(err) = h.send_text(&payload) {
                                *notice = Some(err);
                            }
                        }
                    });
                });
                ui.add(
                    TextEdit::multiline(&mut state.rt_draft_message)
                        .code_editor()
                        .desired_rows(3)
                        .desired_width(ui.available_width()),
                );
            });
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Stream de Eventos ({})", state.rt_messages.len()))
                .small()
                .strong()
                .color(to_color(palette.text_primary)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Limpar").clicked() {
                state.rt_messages.clear();
            }
            if ui.small_button("Copiar Log").clicked() {
                let text = state
                    .rt_messages
                    .iter()
                    .map(|m| {
                        let dir = match m.direction {
                            RealtimeDirection::Incoming => "IN ",
                            RealtimeDirection::Outgoing => "OUT",
                            RealtimeDirection::System => "SYS",
                        };
                        format!("[{dir}] {}", m.payload)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.ctx().copy_text(text);
                *notice = Some("Log em tempo real copiado.".to_owned());
            }
        });
    });
    ui.separator();

    ScrollArea::vertical()
        .id_salt("cj_realtime_stream_scroll")
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if state.rt_messages.is_empty() {
                ui.label(
                    RichText::new("Conecte em um servidor WebSocket (ws/wss) ou SSE para acompanhar mensagens ao vivo com 0% CPU em repouso.")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                return;
            }
            for msg in &state.rt_messages {
                let (badge, col) = match msg.direction {
                    RealtimeDirection::Incoming => ("↓ IN", to_color(palette.success)),
                    RealtimeDirection::Outgoing => ("↑ OUT", to_color(palette.accent)),
                    RealtimeDirection::System => ("• SYS", to_color(palette.text_muted)),
                };
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(badge).monospace().small().strong().color(col));
                            if let Some(ev) = &msg.event_name {
                                ui.label(
                                    RichText::new(format!("[{ev}]"))
                                        .monospace()
                                        .small()
                                        .color(to_color(palette.accent_secondary)),
                                );
                            }
                        });
                        ui.label(
                            RichText::new(&msg.payload)
                                .monospace()
                                .small()
                                .color(to_color(palette.text_primary)),
                        );
                    });
                ui.add_space(3.0);
            }
        });
}

fn render_collection_runner_report(
    ui: &mut egui::Ui,
    state: &mut HttpClientState,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    let Some(report) = &state.runner_report else {
        return;
    };
    let ok = report
        .items
        .iter()
        .filter(|i| i.error.is_none() && i.assertions_passed == i.assertions_total)
        .count();
    let total = report.items.len();

    let mut close_report = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Collection Runner: {ok}/{total} passaram · {} ms total",
                report.total_ms
            ))
            .strong()
            .color(if ok == total {
                to_color(palette.success)
            } else {
                to_color(palette.danger)
            }),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Fechar Relatório").clicked() {
                close_report = true;
            }
            if ui.small_button("Copiar Markdown").clicked() {
                ui.ctx().copy_text(format_run_report_markdown(report));
                *notice = Some("Relatório Markdown copiado para a área de transferência.".to_owned());
            }
        });
    });
    if close_report {
        state.runner_report = None;
        return;
    }
    ui.separator();

    let Some(report) = &state.runner_report else {
        return;
    };
    ScrollArea::vertical()
        .id_salt("cj_api_runner_report")
        .show(ui, |ui| {
            for item in &report.items {
                let passed = item.error.is_none() && item.assertions_passed == item.assertions_total;
                let badge_col = if passed {
                    to_color(palette.success)
                } else {
                    to_color(palette.danger)
                };
                Frame::new()
                    .fill(to_color(palette.bg_panel))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if passed { "PASS" } else { "FAIL" })
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(badge_col),
                            );
                            ui.label(
                                RichText::new(item.method.as_str())
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(method_color(item.method, palette)),
                            );
                            ui.label(RichText::new(&item.request_name).strong());
                            if let Some(st) = item.status {
                                ui.label(
                                    RichText::new(format!("HTTP {st} · {} ms", item.elapsed_ms))
                                        .small()
                                        .color(to_color(palette.text_muted)),
                                );
                            }
                            if item.assertions_total > 0 {
                                ui.label(
                                    RichText::new(format!(
                                        "Asserts {}/{}",
                                        item.assertions_passed, item.assertions_total
                                    ))
                                    .small()
                                    .color(badge_col),
                                );
                            }
                        });
                        if let Some(err) = &item.error {
                            ui.label(RichText::new(err).small().color(to_color(palette.danger)));
                        }
                    });
                ui.add_space(4.0);
            }
        });
}

fn render_body_editor(
    ui: &mut egui::Ui,
    req: &mut ApiRequest,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.horizontal_wrapped(|ui| {
        for kind in BodyKind::ALL {
            ui.selectable_value(&mut req.body_kind, kind, kind.display_name());
        }
        if req.body_kind == BodyKind::Json && ui.small_button("Formatar JSON").clicked() {
            match serde_json::from_str::<serde_json::Value>(&req.body_text)
                .and_then(|v| serde_json::to_string_pretty(&v))
            {
                Ok(pretty) => req.body_text = pretty,
                Err(err) => *notice = Some(format!("JSON inválido: {err}")),
            }
        }
    });
    ui.add_space(4.0);
    match req.body_kind {
        BodyKind::None => {
            ui.label(
                RichText::new("Esta requisição não envia corpo (Body).")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
        }
        BodyKind::Json | BodyKind::Text => {
            ScrollArea::vertical()
                .id_salt("cj_api_body_scroll")
                .max_height(150.0)
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut req.body_text)
                            .code_editor()
                            .desired_rows(6)
                            .desired_width(ui.available_width()),
                    );
                });
        }
        BodyKind::FormUrlEncoded => {
            render_kv_editor(ui, &mut req.form_fields, "campo", "valor");
        }
        BodyKind::Multipart => {
            render_multipart_editor(ui, &mut req.multipart_fields);
        }
        BodyKind::GraphQl => {
            ui.label(
                RichText::new("Query GraphQL:")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
            ui.add(
                TextEdit::multiline(&mut req.body_text)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(ui.available_width())
                    .hint_text("query { viewer { id email } }"),
            );
            ui.label(
                RichText::new("Variables (JSON):")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
            ui.add(
                TextEdit::multiline(&mut req.graphql_variables)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(ui.available_width()),
            );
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
                    .desired_width(135.0)
                    .hint_text(key_hint),
            );
            ui.add(
                TextEdit::singleline(&mut item.value)
                    .desired_width((ui.available_width() - 195.0).max(100.0))
                    .hint_text(val_hint),
            );
            if ui.small_button("×").clicked() {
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

fn render_multipart_editor(ui: &mut egui::Ui, fields: &mut Vec<MultipartField>) {
    let mut remove_idx = None;
    for (i, field) in fields.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut field.enabled, "");
            ui.add(
                TextEdit::singleline(&mut field.key)
                    .desired_width(110.0)
                    .hint_text("campo"),
            );
            ui.checkbox(&mut field.is_file, "Arquivo");
            ui.add(
                TextEdit::singleline(&mut field.value)
                    .desired_width((ui.available_width() - 250.0).max(90.0))
                    .hint_text(if field.is_file {
                        "Caminho do arquivo..."
                    } else {
                        "valor"
                    }),
            );
            if field.is_file
                && ui.small_button("Escolher...").clicked()
                && let Some(p) = rfd::FileDialog::new().pick_file()
            {
                field.value = p.display().to_string();
            }
            if ui.small_button("×").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        fields.remove(i);
    }
    if ui.small_button("+ Campo Multipart").clicked() {
        fields.push(MultipartField {
            enabled: true,
            key: "file".to_owned(),
            value: String::new(),
            is_file: true,
        });
    }
}

#[allow(clippy::too_many_lines)]
fn render_auth_editor(
    ui: &mut egui::Ui,
    auth: &mut AuthConfig,
    busy: bool,
    palette: ThemePalette,
    fetch_oauth2_now: &mut bool,
) {
    let kind_idx = match auth {
        AuthConfig::None => 0,
        AuthConfig::Bearer { .. } => 1,
        AuthConfig::Basic { .. } => 2,
        AuthConfig::ApiKey { .. } => 3,
        AuthConfig::OAuth2 { .. } => 4,
    };
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(kind_idx == 0, "Nenhuma").clicked() && kind_idx != 0 {
            *auth = AuthConfig::None;
        }
        if ui.selectable_label(kind_idx == 1, "Bearer").clicked() && kind_idx != 1 {
            *auth = AuthConfig::Bearer {
                token: "{{token}}".to_owned(),
            };
        }
        if ui.selectable_label(kind_idx == 2, "Basic").clicked() && kind_idx != 2 {
            *auth = AuthConfig::Basic {
                username: String::new(),
                password: String::new(),
            };
        }
        if ui.selectable_label(kind_idx == 3, "API Key").clicked() && kind_idx != 3 {
            *auth = AuthConfig::ApiKey {
                key: "X-API-Key".to_owned(),
                value: "{{apiKey}}".to_owned(),
                in_query: false,
            };
        }
        if ui.selectable_label(kind_idx == 4, "OAuth 2.0").clicked() && kind_idx != 4 {
            *auth = AuthConfig::OAuth2 {
                grant_type: OAuth2GrantType::ClientCredentials,
                token_url: "{{baseUrl}}/oauth/token".to_owned(),
                client_id: String::new(),
                client_secret: String::new(),
                username: String::new(),
                password: String::new(),
                scope: String::new(),
                access_token: "{{oauth_token}}".to_owned(),
            };
        }
    });
    ui.add_space(4.0);
    match auth {
        AuthConfig::None => {}
        AuthConfig::Bearer { token } => {
            ui.horizontal(|ui| {
                ui.label("Token:");
                ui.add(
                    TextEdit::singleline(token)
                        .desired_width((ui.available_width() - 60.0).max(160.0))
                        .hint_text("{{token}} ou JWT"),
                );
            });
        }
        AuthConfig::Basic { username, password } => {
            ui.horizontal(|ui| {
                ui.label("Usuário:");
                ui.add(TextEdit::singleline(username).desired_width(140.0));
                ui.label("Senha:");
                ui.add(TextEdit::singleline(password).password(true).desired_width(140.0));
            });
        }
        AuthConfig::ApiKey {
            key,
            value,
            in_query,
        } => {
            ui.horizontal(|ui| {
                ui.label("Chave:");
                ui.add(TextEdit::singleline(key).desired_width(120.0));
                ui.label("Valor:");
                ui.add(TextEdit::singleline(value).desired_width(150.0));
                ui.checkbox(in_query, "Enviar na Query");
            });
        }
        AuthConfig::OAuth2 {
            grant_type,
            token_url,
            client_id,
            client_secret,
            username,
            password,
            scope,
            access_token,
        } => {
            ui.horizontal(|ui| {
                ui.label("Grant:");
                egui::ComboBox::from_id_salt("cj_oauth2_grant")
                    .selected_text(grant_type.label())
                    .show_ui(ui, |ui| {
                        for g in OAuth2GrantType::ALL {
                            ui.selectable_value(grant_type, g, g.label());
                        }
                    });
                ui.label("Token URL:");
                ui.add(
                    TextEdit::singleline(token_url)
                        .desired_width((ui.available_width() - 10.0).max(140.0)),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Client ID:");
                ui.add(TextEdit::singleline(client_id).desired_width(120.0));
                ui.label("Secret:");
                ui.add(
                    TextEdit::singleline(client_secret)
                        .password(true)
                        .desired_width(120.0),
                );
                ui.label("Scope:");
                ui.add(TextEdit::singleline(scope).desired_width(100.0));
            });
            if *grant_type == OAuth2GrantType::Password {
                ui.horizontal(|ui| {
                    ui.label("Usuário:");
                    ui.add(TextEdit::singleline(username).desired_width(140.0));
                    ui.label("Senha:");
                    ui.add(
                        TextEdit::singleline(password)
                            .password(true)
                            .desired_width(140.0),
                    );
                });
            } else if *grant_type == OAuth2GrantType::RefreshToken {
                ui.horizontal(|ui| {
                    ui.label("Refresh Token:");
                    ui.add(TextEdit::singleline(password).desired_width(240.0));
                });
            }
            ui.horizontal(|ui| {
                ui.label("Access Token:");
                ui.add(
                    TextEdit::singleline(access_token)
                        .desired_width((ui.available_width() - 190.0).max(120.0)),
                );
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(
                            RichText::new("Obter Token")
                                .small()
                                .color(to_color(palette.success)),
                        ),
                    )
                    .clicked()
                {
                    *fetch_oauth2_now = true;
                }
            });
        }
    }
}

fn render_pre_request_editor(
    ui: &mut egui::Ui,
    actions: &mut Vec<PreRequestAction>,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Variáveis dinâmicas (clique p/ copiar):")
                .small()
                .color(to_color(palette.text_muted)),
        );
        for tok in [
            "{{$uuid}}",
            "{{$timestamp}}",
            "{{$isoTimestamp}}",
            "{{$randomInt}}",
            "{{$randomEmail}}",
        ] {
            if ui.small_button(tok).clicked() {
                ui.ctx().copy_text(tok.to_owned());
                *notice = Some(format!("Copiado: {tok}"));
            }
        }
    });
    ui.add_space(4.0);
    let mut remove_idx = None;
    for (i, act) in actions.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut act.var_name)
                    .desired_width(105.0)
                    .hint_text("nome_var"),
            );
            egui::ComboBox::from_id_salt(("cj_pre_op", i))
                .width(100.0)
                .selected_text(act.op.label())
                .show_ui(ui, |ui| {
                    for op in PreRequestOp::ALL {
                        ui.selectable_value(&mut act.op, op, op.label());
                    }
                });
            ui.add(
                TextEdit::singleline(&mut act.expr)
                    .desired_width((ui.available_width() - 255.0).max(110.0))
                    .hint_text("{{$uuid}} ou {{secret}}:{{$timestamp}}"),
            );
            if ui.small_button("×").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        actions.remove(i);
    }
    if ui.small_button("+ Ação Pré-Request").clicked() {
        actions.push(PreRequestAction {
            var_name: "reqId".to_owned(),
            op: PreRequestOp::SetVar,
            expr: "{{$uuid}}".to_owned(),
        });
    }
}

fn render_asserts_editor(
    ui: &mut egui::Ui,
    assertions: &mut Vec<BruAssertion>,
    palette: ThemePalette,
) {
    ui.label(
        RichText::new("Ex.: res.status, res.time, res.body.items[0].id, res.headers.content-type | eq, neq, contains, gt, lt, gte, lte, isDefined")
            .small()
            .color(to_color(palette.text_muted)),
    );
    let mut remove_idx = None;
    for (i, a) in assertions.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut a.expr)
                    .desired_width(180.0)
                    .hint_text("res.status"),
            );
            ui.add(
                TextEdit::singleline(&mut a.expectation)
                    .desired_width((ui.available_width() - 220.0).max(100.0))
                    .hint_text("eq 200"),
            );
            if ui.small_button("×").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        assertions.remove(i);
    }
    if ui.small_button("+ Assert").clicked() {
        assertions.push(BruAssertion {
            expr: "res.status".to_owned(),
            expectation: "eq 200".to_owned(),
        });
    }
}

fn render_captures_editor(
    ui: &mut egui::Ui,
    captures: &mut Vec<PostResponseCapture>,
    palette: ThemePalette,
) {
    ui.label(
        RichText::new("Salva campos da resposta no ambiente (ex.: token <- res.body.accessToken ou sid <- res.cookies.JSESSIONID):")
            .small()
            .color(to_color(palette.text_muted)),
    );
    let mut remove_idx = None;
    for (i, cap) in captures.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut cap.var_name)
                    .desired_width(120.0)
                    .hint_text("token"),
            );
            ui.label("←");
            ui.add(
                TextEdit::singleline(&mut cap.expr)
                    .desired_width((ui.available_width() - 180.0).max(120.0))
                    .hint_text("res.body.accessToken"),
            );
            if ui.small_button("×").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        captures.remove(i);
    }
    if ui.small_button("+ Capturar Variável").clicked() {
        captures.push(PostResponseCapture {
            var_name: "token".to_owned(),
            expr: "res.body.accessToken".to_owned(),
        });
    }
}

fn render_request_settings(ui: &mut egui::Ui, req: &mut ApiRequest, palette: ThemePalette) {
    ui.horizontal(|ui| {
        ui.label("Timeout (segundos):");
        let mut t = req.timeout_secs.clamp(1, 300);
        if ui
            .add(egui::DragValue::new(&mut t).range(1..=300).suffix(" s"))
            .changed()
        {
            req.timeout_secs = t;
        }
        ui.separator();
        ui.checkbox(&mut req.follow_redirects, "Seguir redirecionamentos (3xx)");
    });
    ui.label(
        RichText::new("Cookies de sessão são gerenciados automaticamente pelo Cookie Jar do CreatingJ.")
            .small()
            .color(to_color(palette.text_muted)),
    );
}

#[allow(clippy::too_many_lines)]
fn render_response_panel(
    ui: &mut egui::Ui,
    tab: &mut OpenRequestTab,
    env_vars: &BTreeMap<String, String>,
    palette: ThemePalette,
    notice: &mut Option<String>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let headers_n = tab.response.as_ref().map_or(0, |r| r.headers.len());
        let cookies_n = tab.response.as_ref().map_or(0, |r| r.set_cookies.len());
        let tests_n = tab
            .response
            .as_ref()
            .map_or(0, |r| r.assertion_results.len());
        if ds_panel_tab(ui, tab.resp_tab == ResponseViewerTab::Body, "Resposta", palette).clicked()
        {
            tab.resp_tab = ResponseViewerTab::Body;
        }
        if ds_panel_tab(
            ui,
            tab.resp_tab == ResponseViewerTab::Headers,
            &format!("Headers ({headers_n})"),
            palette,
        )
        .clicked()
        {
            tab.resp_tab = ResponseViewerTab::Headers;
        }
        if ds_panel_tab(
            ui,
            tab.resp_tab == ResponseViewerTab::Cookies,
            &format!("Cookies ({cookies_n})"),
            palette,
        )
        .clicked()
        {
            tab.resp_tab = ResponseViewerTab::Cookies;
        }
        if ds_panel_tab(
            ui,
            tab.resp_tab == ResponseViewerTab::Tests,
            &format!("Asserts ({tests_n})"),
            palette,
        )
        .clicked()
        {
            tab.resp_tab = ResponseViewerTab::Tests;
        }
        if ds_panel_tab(ui, tab.resp_tab == ResponseViewerTab::Code, "Código", palette).clicked() {
            tab.resp_tab = ResponseViewerTab::Code;
        }

        if let Some(resp) = &tab.response {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s_col = if resp.status < 300 {
                    to_color(palette.success)
                } else if resp.status < 400 {
                    to_color(palette.accent)
                } else {
                    to_color(palette.danger)
                };
                ui.label(
                    RichText::new(format!(
                        "{} {} · {} ms · {} B",
                        resp.status, resp.status_text, resp.elapsed_ms, resp.size_bytes
                    ))
                    .monospace()
                    .small()
                    .strong()
                    .color(s_col),
                );
            });
        }
    });
    ui.separator();

    if let Some(err) = &tab.error {
        ui.label(RichText::new(err).color(to_color(palette.danger)));
    }

    if tab.resp_tab == ResponseViewerTab::Code {
        ui.horizontal_wrapped(|ui| {
            for lang in SnippetLang::ALL {
                ui.selectable_value(&mut tab.snippet_lang, lang, lang.label());
            }
            if ui.small_button("Copiar Código").clicked() {
                let code = to_code_snippet(&tab.request, env_vars, tab.snippet_lang);
                ui.ctx().copy_text(code);
                *notice = Some("Código copiado para a área de transferência.".to_owned());
            }
        });
        ui.add_space(4.0);
        let mut snippet = to_code_snippet(&tab.request, env_vars, tab.snippet_lang);
        ScrollArea::vertical()
            .id_salt("cj_api_snippet_scroll")
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut snippet)
                        .code_editor()
                        .desired_width(ui.available_width())
                        .interactive(false),
                );
            });
        return;
    }

    let Some(resp) = &tab.response else {
        ui.label(
            RichText::new("Clique em 'Enviar' para executar a requisição.")
                .small()
                .color(to_color(palette.text_muted)),
        );
        return;
    };
    match tab.resp_tab {
        ResponseViewerTab::Body => {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut tab.response_pretty, true, "Pretty");
                ui.selectable_value(&mut tab.response_pretty, false, "Raw");
                ui.add(
                    TextEdit::singleline(&mut tab.response_filter)
                        .desired_width((ui.available_width() - 250.0).max(120.0))
                        .hint_text("Filtrar JSONPath (ex: data.items[0]) ou texto..."),
                );
                if ui.small_button("Copiar").clicked() {
                    ui.ctx().copy_text(resp.pretty_body.clone());
                    *notice = Some("Resposta copiada.".to_owned());
                }
                if ui.small_button("Salvar...").clicked()
                    && let Some(dest) = rfd::FileDialog::new()
                        .set_file_name(if resp.is_json {
                            "response.json"
                        } else {
                            "response.txt"
                        })
                        .save_file()
                {
                    match fs::write(&dest, &resp.raw_body) {
                        Ok(()) => {
                            *notice = Some(format!("Resposta salva em {}", dest.display()));
                        }
                        Err(err) => *notice = Some(format!("Erro ao salvar: {err}")),
                    }
                }
            });
            ui.add_space(4.0);
            let mut display_body = if !tab.response_filter.trim().is_empty() {
                query_json_body(&resp.raw_body, &resp.pretty_body, &tab.response_filter)
            } else if tab.response_pretty {
                resp.pretty_body.clone()
            } else {
                resp.raw_body.clone()
            };
            ScrollArea::vertical()
                .id_salt("cj_api_resp_body")
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut display_body)
                            .code_editor()
                            .desired_width(ui.available_width())
                            .interactive(false),
                    );
                });
        }
        ResponseViewerTab::Headers => {
            ScrollArea::vertical()
                .id_salt("cj_api_resp_headers")
                .show(ui, |ui| {
                    for (k, v) in &resp.headers {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(k)
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                            ui.label(RichText::new(v).monospace().small());
                        });
                    }
                });
        }
        ResponseViewerTab::Cookies => {
            ScrollArea::vertical()
                .id_salt("cj_api_resp_cookies")
                .show(ui, |ui| {
                    if resp.set_cookies.is_empty() {
                        ui.label(
                            RichText::new("Nenhum Set-Cookie retornado nesta resposta.")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                        return;
                    }
                    for c in &resp.set_cookies {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&c.name)
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(to_color(palette.accent)),
                            );
                            ui.label(RichText::new(&c.value).monospace().small());
                            ui.label(
                                RichText::new(format!(
                                    "({}{} {})",
                                    c.domain,
                                    c.path,
                                    if c.http_only { "HttpOnly" } else { "" }
                                ))
                                .small()
                                .color(to_color(palette.text_muted)),
                            );
                        });
                    }
                });
        }
        ResponseViewerTab::Tests => {
            ScrollArea::vertical()
                .id_salt("cj_api_resp_tests")
                .show(ui, |ui| {
                    if resp.assertion_results.is_empty() {
                        ui.label(
                            RichText::new("Nenhum assert configurado nesta requisição.")
                                .small()
                                .color(to_color(palette.text_muted)),
                        );
                        return;
                    }
                    for a in &resp.assertion_results {
                        let col = if a.passed {
                            to_color(palette.success)
                        } else {
                            to_color(palette.danger)
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if a.passed { "PASS" } else { "FAIL" })
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(col),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} ({}) -> atual: {}",
                                    a.expr, a.expectation, a.actual
                                ))
                                .monospace()
                                .small(),
                            );
                        });
                    }
                });
        }
        ResponseViewerTab::Code => {}
    }
}
