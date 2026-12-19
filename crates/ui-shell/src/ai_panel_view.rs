use crate::design_system::{
    ds_primary_button, ds_secondary_button, ds_semibold_font, ds_status_dot,
};
use crate::editor_view::OpenTab;
use crate::to_color;
use creatingj_ai_client::models::{
    ConversationSummary, CreateProjectRuleRequest, CreateUserMemoryRequest, CurrentUser,
    ProjectSummary,
};
use creatingj_ai_client::redact::redact_secrets;
use creatingj_ai_client::storage::{CredentialStore, OsKeyringStore, StoredSession};
use creatingj_ai_client::{
    CreatingJApiClient, login_via_password, login_via_pkce, restore_or_refresh_session,
};
use creatingj_dev_suite::{
    build_adr_from_turn, build_edu_onboarding_prompt, collect_onboarding_snapshot,
    next_adr_number, open_path_in_os, save_adr_markdown, save_adr_pdf, save_onboarding_markdown,
    save_onboarding_pdf,
};
use creatingj_settings::{PlatformSettings, ThemePalette};
use creatingj_workspace::is_sensitive_relative_path;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatAssistantMode {
    #[default]
    Default,
    Edu,
    Architect,
}

impl ChatAssistantMode {
    pub const ALL: [Self; 3] = [Self::Default, Self::Edu, Self::Architect];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Padrão",
            Self::Edu => "EDU",
            Self::Architect => "Arquiteto",
        }
    }

    pub fn api_code(self) -> &'static str {
        match self {
            Self::Default => "DEFAULT",
            Self::Edu => "EDU",
            Self::Architect => "ARCHITECT",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatMessageItem {
    pub role: String,
    pub content: String,
    pub tokens: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct LearnableChatSuggestion {
    pub is_project_rule: bool,
    pub label: String,
    pub title: String,
    pub content: String,
}

fn detect_learnable_suggestion(user_text: &str) -> Option<LearnableChatSuggestion> {
    let trimmed = user_text.trim();
    if trimmed.chars().count() < 18 {
        return None;
    }
    let low = trimmed.to_lowercase();
    let is_rule = [
        "regra de negocio:",
        "regra de negócio:",
        "regra do projeto:",
        "invariante:",
        "aqui nunca podemos",
        "nunca permita ",
        "padrao do projeto:",
        "padrão do projeto:",
        "toda api deve",
        "decisao arquitetural:",
        "decisão arquitetural:",
        "adr:",
    ]
    .iter()
    .any(|tok| low.contains(tok));
    let is_pref = [
        "sempre use ",
        "nunca use ",
        "aqui nos usamos ",
        "aqui nós usamos ",
        "prefiro que voce ",
        "prefiro que você ",
        "lembre que ",
        "a partir de agora ",
        "estou aprendendo ",
        "sou estagiario",
        "sou estagiário",
    ]
    .iter()
    .any(|tok| low.contains(tok));
    if !is_rule && !is_pref {
        return None;
    }
    let single: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = if single.chars().count() > 72 {
        format!("{}...", single.chars().take(69).collect::<String>())
    } else {
        single.clone()
    };
    let label = if is_rule {
        format!("+ Salvar Regra do Projeto: \"{title}\"")
    } else {
        format!("+ Salvar Memória Portátil: \"{title}\"")
    };
    Some(LearnableChatSuggestion {
        is_project_rule: is_rule,
        label,
        title,
        content: single,
    })
}

#[allow(clippy::large_enum_variant)]
enum AiWorkerEvent {
    AuthReady {
        session: StoredSession,
        user: CurrentUser,
        conversations: Vec<ConversationSummary>,
        projects: Vec<ProjectSummary>,
    },
    SignedOut,
    ConversationsLoaded(Vec<ConversationSummary>, Vec<ProjectSummary>),
    HistoryLoaded {
        conversation_id: String,
        messages: Vec<ChatMessageItem>,
    },
    ConversationCreated(ConversationSummary),
    GenerationStarted(String),
    Delta(String),
    StreamFinished {
        total_tokens: Option<i32>,
    },
    Notice(String),
    Error(String),
}

pub struct EditorContextPreview {
    pub label: String,
    pub payload: String,
}

pub enum AiPanelAction {
    OpenGeneratedFile(PathBuf),
    Notice(String),
}

pub struct AiPanelState {
    pub session: Option<StoredSession>,
    pub user: Option<CurrentUser>,
    pub conversations: Vec<ConversationSummary>,
    pub projects: Vec<ProjectSummary>,
    pub selected_project_id: Option<String>,
    pub active_conversation_id: Option<String>,
    pub messages: Vec<ChatMessageItem>,
    pub learnable_suggestion: Option<LearnableChatSuggestion>,
    pub prompt_input: String,
    pub email_input: String,
    pub password_input: String,
    pub include_editor_context: bool,
    pub assistant_mode: ChatAssistantMode,
    pub busy_auth: bool,
    pub streaming: bool,
    pub active_generation_id: Option<String>,
    pub status_line: String,
    pub error_line: Option<String>,
    cancel_flag: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<AiWorkerEvent>>,
}

impl Default for AiPanelState {
    fn default() -> Self {
        Self {
            session: None,
            user: None,
            conversations: Vec::new(),
            projects: Vec::new(),
            selected_project_id: None,
            active_conversation_id: None,
            messages: Vec::new(),
            learnable_suggestion: None,
            prompt_input: String::new(),
            email_input: String::new(),
            password_input: String::new(),
            include_editor_context: true,
            assistant_mode: ChatAssistantMode::Default,
            busy_auth: false,
            streaming: false,
            active_generation_id: None,
            status_line: "Offline — entre com email e senha ou PKCE.".to_owned(),
            error_line: None,
            cancel_flag: None,
            rx: None,
        }
    }
}

impl AiPanelState {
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
            self.busy_auth = false;
            self.streaming = false;
        }
        for ev in drained {
            self.apply_event(ev);
        }
    }

    fn apply_event(&mut self, event: AiWorkerEvent) {
        match event {
            AiWorkerEvent::AuthReady {
                session,
                user,
                conversations,
                projects,
            } => {
                self.status_line = format!("Conectado: {}", user.display_name);
                self.session = Some(session);
                self.user = Some(user);
                self.conversations = conversations;
                self.projects = projects;
                self.busy_auth = false;
                self.error_line = None;
            }
            AiWorkerEvent::SignedOut => {
                self.session = None;
                self.user = None;
                self.conversations.clear();
                self.projects.clear();
                self.selected_project_id = None;
                self.active_conversation_id = None;
                self.messages.clear();
                self.learnable_suggestion = None;
                self.busy_auth = false;
                self.streaming = false;
                "Desconectado.".clone_into(&mut self.status_line);
                self.error_line = None;
            }
            AiWorkerEvent::ConversationsLoaded(items, projects) => {
                self.conversations = items;
                self.projects = projects;
                "Conversas e projetos sincronizados.".clone_into(&mut self.status_line);
            }
            AiWorkerEvent::HistoryLoaded {
                conversation_id,
                messages,
            } => {
                self.active_conversation_id = Some(conversation_id);
                self.messages = messages;
                self.error_line = None;
            }
            AiWorkerEvent::ConversationCreated(conv) => {
                self.active_conversation_id = Some(conv.id.clone());
                self.conversations.insert(0, conv);
            }
            AiWorkerEvent::GenerationStarted(gen_id) => {
                self.active_generation_id = Some(gen_id);
            }
            AiWorkerEvent::Delta(chunk) => {
                if let Some(last) = self.messages.last_mut()
                    && last.role == "ASSISTANT"
                {
                    last.content.push_str(&chunk);
                }
            }
            AiWorkerEvent::StreamFinished { total_tokens } => {
                if let Some(last) = self.messages.last_mut()
                    && last.role == "ASSISTANT"
                {
                    last.tokens = total_tokens;
                }
                self.streaming = false;
                self.active_generation_id = None;
                self.cancel_flag = None;
                "Pronto.".clone_into(&mut self.status_line);
            }
            AiWorkerEvent::Notice(msg) => {
                self.status_line = msg;
                self.learnable_suggestion = None;
            }
            AiWorkerEvent::Error(msg) => {
                self.busy_auth = false;
                self.streaming = false;
                self.active_generation_id = None;
                self.cancel_flag = None;
                self.error_line = Some(redact_secrets(&msg));
            }
        }
    }

    pub fn trigger_password_login(&mut self, cfg: &PlatformSettings, ctx: egui::Context) {
        let email = self.email_input.trim().to_owned();
        let password = std::mem::take(&mut self.password_input);
        if email.is_empty() || password.is_empty() {
            self.error_line = Some("Informe email e senha para entrar.".to_owned());
            return;
        }
        self.busy_auth = true;
        self.error_line = None;
        "Autenticando no servidor CreatingJ...".clone_into(&mut self.status_line);
        let api_url = cfg.api_base_url.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let store = OsKeyringStore;
            let result = CreatingJApiClient::new(&api_url).and_then(|api| {
                let (session, user) = login_via_password(&api, &email, &password, &store)?;
                let convs = api
                    .list_conversations(&session.access_token)
                    .map_or_else(|_| Vec::new(), |p| p.items);
                let projs = api
                    .list_projects(&session.access_token)
                    .map_or_else(|_| Vec::new(), |p| p.items);
                Ok((session, user, convs, projs))
            });
            match result {
                Ok((session, user, conversations, projects)) => {
                    let _ = tx.send(AiWorkerEvent::AuthReady {
                        session,
                        user,
                        conversations,
                        projects,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn trigger_login(&mut self, cfg: &PlatformSettings, ctx: egui::Context) {
        self.busy_auth = true;
        self.error_line = None;
        "Aguardando confirmação PKCE no navegador...".clone_into(&mut self.status_line);
        let api_url = cfg.api_base_url.clone();
        let web_url = cfg.web_app_url.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let store = OsKeyringStore;
            let result = CreatingJApiClient::new(&api_url).and_then(|api| {
                let (session, user) = login_via_pkce(
                    &api,
                    &web_url,
                    &store,
                    |url| webbrowser::open(url).map_err(|e| e.to_string()),
                    Duration::from_secs(180),
                )?;
                let convs = api
                    .list_conversations(&session.access_token)
                    .map_or_else(|_| Vec::new(), |p| p.items);
                let projs = api
                    .list_projects(&session.access_token)
                    .map_or_else(|_| Vec::new(), |p| p.items);
                Ok((session, user, convs, projs))
            });
            match result {
                Ok((session, user, conversations, projects)) => {
                    let _ = tx.send(AiWorkerEvent::AuthReady {
                        session,
                        user,
                        conversations,
                        projects,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn trigger_restore(&mut self, cfg: &PlatformSettings, ctx: egui::Context) {
        self.busy_auth = true;
        self.error_line = None;
        "Verificando cofre do sistema...".clone_into(&mut self.status_line);
        let api_url = cfg.api_base_url.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let store = OsKeyringStore;
            let result = CreatingJApiClient::new(&api_url).and_then(|api| {
                if let Some((session, user)) = restore_or_refresh_session(&api, &store)? {
                    let convs = api
                        .list_conversations(&session.access_token)
                        .map_or_else(|_| Vec::new(), |p| p.items);
                    let projs = api
                        .list_projects(&session.access_token)
                        .map_or_else(|_| Vec::new(), |p| p.items);
                    Ok(Some((session, user, convs, projs)))
                } else {
                    Ok(None)
                }
            });
            match result {
                Ok(Some((session, user, conversations, projects))) => {
                    let _ = tx.send(AiWorkerEvent::AuthReady {
                        session,
                        user,
                        conversations,
                        projects,
                    });
                }
                Ok(None) => {
                    let _ = tx.send(AiWorkerEvent::SignedOut);
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn trigger_logout(&mut self, cfg: &PlatformSettings, ctx: egui::Context) {
        self.cancel_stream(cfg);
        let api_url = cfg.api_base_url.clone();
        let token = self.session.as_ref().map(|s| s.access_token.clone());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            if let Some(tok) = token
                && let Ok(api) = CreatingJApiClient::new(&api_url)
            {
                let _ = api.logout(&tok);
            }
            let _ = OsKeyringStore.clear();
            let _ = tx.send(AiWorkerEvent::SignedOut);
            ctx.request_repaint();
        });
    }

    pub fn trigger_send(
        &mut self,
        cfg: &PlatformSettings,
        context_prefix: Option<String>,
        ctx: egui::Context,
    ) {
        let prompt = self.prompt_input.trim().to_owned();
        if prompt.is_empty() || self.streaming {
            return;
        }
        let Some(session) = self.session.clone() else {
            self.error_line = Some("Faça login PKCE antes de enviar mensagens.".to_owned());
            return;
        };

        self.prompt_input.clear();
        self.error_line = None;
        self.streaming = true;
        self.learnable_suggestion = detect_learnable_suggestion(&prompt);
        "Recebendo resposta via SSE...".clone_into(&mut self.status_line);
        self.messages.push(ChatMessageItem {
            role: "USER".to_owned(),
            content: prompt.clone(),
            tokens: None,
        });
        self.messages.push(ChatMessageItem {
            role: "ASSISTANT".to_owned(),
            content: String::new(),
            tokens: None,
        });

        let effective = match context_prefix {
            Some(prefix) if !prefix.is_empty() => format!("{prefix}\n\n{prompt}"),
            _ => prompt.clone(),
        };

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel));
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        let api_url = cfg.api_base_url.clone();
        let existing_conv = self.active_conversation_id.clone();
        let mode_code = self.assistant_mode.api_code().to_owned();
        let project_id = self.selected_project_id.clone();

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                let conv_id = if let Some(id) = existing_conv {
                    id
                } else {
                    let title: String = prompt
                        .lines()
                        .next()
                        .unwrap_or("Nova conversa")
                        .chars()
                        .take(60)
                        .collect();
                    let created = api.create_conversation(&session.access_token, &title)?;
                    let id = created.id.clone();
                    let _ = tx.send(AiWorkerEvent::ConversationCreated(created));
                    ctx.request_repaint();
                    id
                };

                let mut total_tokens = None;
                let mut sent_gen = false;
                api.stream_message_with_options(
                    &session.access_token,
                    &conv_id,
                    &effective,
                    project_id.as_deref(),
                    Some(&mode_code),
                    &cancel,
                    |ev| {
                    if !sent_gen && !ev.generation_id.is_empty() {
                        sent_gen = true;
                        let _ = tx.send(AiWorkerEvent::GenerationStarted(ev.generation_id));
                    }
                    if let Some(delta) = ev.delta
                        && !delta.is_empty()
                    {
                        let _ = tx.send(AiWorkerEvent::Delta(delta));
                        ctx.request_repaint();
                    }
                    if ev.total_tokens.is_some() {
                        total_tokens = ev.total_tokens;
                    }
                })?;
                Ok(total_tokens)
            });

            match res {
                Ok(total_tokens) => {
                    let _ = tx.send(AiWorkerEvent::StreamFinished { total_tokens });
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn cancel_stream(&mut self, cfg: &PlatformSettings) {
        if let Some(flag) = &self.cancel_flag {
            flag.store(true, Ordering::SeqCst);
        }
        if let (Some(session), Some(conv_id), Some(gen_id)) = (
            self.session.clone(),
            self.active_conversation_id.clone(),
            self.active_generation_id.clone(),
        ) {
            let api_url = cfg.api_base_url.clone();
            thread::spawn(move || {
                if let Ok(api) = CreatingJApiClient::new(&api_url) {
                    let _ = api.cancel_generation(&session.access_token, &conv_id, &gen_id);
                }
            });
        }
        self.streaming = false;
        "Geração cancelada.".clone_into(&mut self.status_line);
    }

    pub fn load_conversation(
        &mut self,
        cfg: &PlatformSettings,
        conv_id: String,
        ctx: egui::Context,
    ) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let api_url = cfg.api_base_url.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url)
                .and_then(|api| api.get_conversation(&session.access_token, &conv_id));
            match res {
                Ok(hist) => {
                    let mut msgs = hist.messages;
                    msgs.sort_by_key(|m| m.sequence_num);
                    let mapped = msgs
                        .into_iter()
                        .map(|m| ChatMessageItem {
                            role: m.role.to_ascii_uppercase(),
                            content: m.content,
                            tokens: None,
                        })
                        .collect();
                    let _ = tx.send(AiWorkerEvent::HistoryLoaded {
                        conversation_id: hist.conversation.id,
                        messages: mapped,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn refresh_conversations(&mut self, cfg: &PlatformSettings, ctx: egui::Context) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let api_url = cfg.api_base_url.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                let convs = api.list_conversations(&session.access_token)?.items;
                let projs = api
                    .list_projects(&session.access_token)
                    .map_or_else(|_| Vec::new(), |p| p.items);
                Ok((convs, projs))
            });
            match res {
                Ok((convs, projs)) => {
                    let _ = tx.send(AiWorkerEvent::ConversationsLoaded(convs, projs));
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn save_learnable_suggestion(
        &mut self,
        cfg: &PlatformSettings,
        suggestion: LearnableChatSuggestion,
        ctx: egui::Context,
    ) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let api_url = cfg.api_base_url.clone();
        let project_id = self.selected_project_id.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                if suggestion.is_project_rule
                    && let Some(pid) = project_id.as_deref()
                {
                    api.create_project_rule(
                        &session.access_token,
                        pid,
                        &CreateProjectRuleRequest {
                            category: "BUSINESS_INVARIANT".to_owned(),
                            title: suggestion.title,
                            content: suggestion.content,
                            priority: Some(20),
                        },
                    )?;
                    Ok("Regra salva na Constituição do Projeto!".to_owned())
                } else {
                    api.create_memory(
                        &session.access_token,
                        &CreateUserMemoryRequest {
                            category: if suggestion.is_project_rule {
                                "PROJECT_FACT".to_owned()
                            } else {
                                "PREFERENCE".to_owned()
                            },
                            title: Some(suggestion.title),
                            content: suggestion.content,
                            source: "MANUAL".to_owned(),
                            enabled: true,
                        },
                    )?;
                    Ok("Salvo na Memória Portátil sincronizada!".to_owned())
                }
            });
            match res {
                Ok(msg) => {
                    let _ = tx.send(AiWorkerEvent::Notice(msg));
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn trigger_edu_onboarding_guide(
        &mut self,
        cfg: &PlatformSettings,
        workspace_root: PathBuf,
        frameworks: Vec<String>,
        ctx: egui::Context,
    ) {
        if self.streaming {
            return;
        }
        let Some(session) = self.session.clone() else {
            self.error_line = Some("Entre na conta CreatingJ para gerar o Guia de Onboarding.".to_owned());
            return;
        };

        self.assistant_mode = ChatAssistantMode::Edu;
        self.error_line = None;
        self.streaming = true;
        self.learnable_suggestion = None;
        let ws_name = workspace_root
            .file_name()
            .map_or_else(|| "Projeto".to_owned(), |n| n.to_string_lossy().into_owned());
        "Escaneando stack, rotas, grafo e regras para gerar Guia EDU...".clone_into(&mut self.status_line);
        self.messages.push(ChatMessageItem {
            role: "USER".to_owned(),
            content: format!(
                "Gerar Guia Interativo de Onboarding (Modo EDU) para o repositório `{ws_name}`."
            ),
            tokens: None,
        });
        self.messages.push(ChatMessageItem {
            role: "ASSISTANT".to_owned(),
            content: String::new(),
            tokens: None,
        });

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel));
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        let api_url = cfg.api_base_url.clone();
        let existing_conv = self.active_conversation_id.clone();
        let project_id = self.selected_project_id.clone();

        thread::spawn(move || {
            let res = CreatingJApiClient::new(&api_url).and_then(|api| {
                let rules: Vec<String> = project_id
                    .as_deref()
                    .and_then(|pid| api.list_project_rules(&session.access_token, pid).ok())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| r.enabled)
                    .map(|r| format!("[{}] {}: {}", r.category, r.title, r.content))
                    .collect();

                let snap = collect_onboarding_snapshot(&workspace_root, &frameworks, &rules);
                let prompt = build_edu_onboarding_prompt(&snap);

                let conv_id = if let Some(id) = existing_conv {
                    id
                } else {
                    let title = format!("Onboarding EDU — {ws_name}");
                    let created = api.create_conversation(&session.access_token, &title)?;
                    let id = created.id.clone();
                    let _ = tx.send(AiWorkerEvent::ConversationCreated(created));
                    ctx.request_repaint();
                    id
                };

                let mut total_tokens = None;
                let mut sent_gen = false;
                api.stream_message_with_options(
                    &session.access_token,
                    &conv_id,
                    &prompt,
                    project_id.as_deref(),
                    Some("EDU"),
                    &cancel,
                    |ev| {
                        if !sent_gen && !ev.generation_id.is_empty() {
                            sent_gen = true;
                            let _ = tx.send(AiWorkerEvent::GenerationStarted(ev.generation_id));
                        }
                        if let Some(delta) = ev.delta
                            && !delta.is_empty()
                        {
                            let _ = tx.send(AiWorkerEvent::Delta(delta));
                            ctx.request_repaint();
                        }
                        if ev.total_tokens.is_some() {
                            total_tokens = ev.total_tokens;
                        }
                    },
                )?;
                Ok(total_tokens)
            });

            match res {
                Ok(total_tokens) => {
                    let _ = tx.send(AiWorkerEvent::StreamFinished { total_tokens });
                }
                Err(err) => {
                    let _ = tx.send(AiWorkerEvent::Error(err.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn export_message_as_adr(
        &self,
        msg_idx: usize,
        as_pdf: bool,
        workspace_root: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let msg = self
            .messages
            .get(msg_idx)
            .ok_or_else(|| "Mensagem não encontrada para exportar ADR.".to_owned())?;
        let user_question = if msg_idx > 0 {
            self.messages[..msg_idx]
                .iter()
                .rev()
                .find(|m| m.role == "USER")
                .map(|m| m.content.as_str())
        } else {
            None
        };
        let conv_title = self
            .active_conversation_id
            .as_deref()
            .and_then(|id| self.conversations.iter().find(|c| c.id == id))
            .map_or("Decisão Arquitetural", |c| c.title.as_str());
        let project_name = self
            .selected_project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|p| p.id == id))
            .map(|p| p.name.clone())
            .or_else(|| {
                workspace_root
                    .and_then(|r| r.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "CreatingJ".to_owned());
        let author = self
            .user
            .as_ref()
            .map_or("Equipe CreatingJ", |u| u.display_name.as_str());

        let out_dir = workspace_root.map_or_else(
            || std::env::temp_dir().join("CreatingJ-ADRs"),
            |root| root.join("docs").join("adr"),
        );
        let num = next_adr_number(&out_dir);
        let adr = build_adr_from_turn(num, conv_title, user_question, &msg.content, &project_name, author);
        if as_pdf {
            let pdf = save_adr_pdf(&adr, &out_dir)?;
            let _ = open_path_in_os(&pdf);
            Ok(pdf)
        } else {
            save_adr_markdown(&adr, &out_dir)
        }
    }

    pub fn export_message_as_onboarding(
        &self,
        msg_idx: usize,
        as_pdf: bool,
        workspace_root: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let msg = self
            .messages
            .get(msg_idx)
            .ok_or_else(|| "Mensagem não encontrada para exportar guia.".to_owned())?;
        let project_name = self
            .selected_project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|p| p.id == id))
            .map(|p| p.name.clone())
            .or_else(|| {
                workspace_root
                    .and_then(|r| r.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Projeto".to_owned());
        let out_dir = workspace_root.map_or_else(
            || std::env::temp_dir().join("CreatingJ-Onboarding"),
            |root| root.join("docs"),
        );
        if as_pdf {
            let pdf = save_onboarding_pdf(&project_name, &msg.content, &out_dir)?;
            let _ = open_path_in_os(&pdf);
            Ok(pdf)
        } else {
            save_onboarding_markdown(&project_name, &msg.content, &out_dir)
        }
    }
}

pub fn build_editor_context_preview(
    tab: Option<&OpenTab>,
    max_bytes: usize,
) -> Result<Option<EditorContextPreview>, String> {
    let Some(tab) = tab else {
        return Ok(None);
    };
    let rel_name = tab.editor.title();
    if let Some(path) = tab.editor.file_path() {
        let s = path.to_string_lossy();
        if is_sensitive_relative_path(&s) {
            return Err(format!(
                "Arquivo sensível bloqueado para envio à IA: {rel_name}"
            ));
        }
    }
    let selected = tab.editor.selected_text();
    let (raw, label) = if selected.trim().is_empty() {
        (
            tab.editor.buffer().to_lf_string(),
            format!("Arquivo ativo: {rel_name}"),
        )
    } else {
        let r = tab.editor.selection().range();
        let p1 = tab.editor.buffer().char_to_point(r.start).line + 1;
        let p2 = tab.editor.buffer().char_to_point(r.end).line + 1;
        (selected, format!("Seleção em {rel_name} (L{p1}-L{p2})"))
    };

    let safe = redact_secrets(&raw);
    let clipped = if safe.len() <= max_bytes {
        safe
    } else {
        let mut end = max_bytes.max(512);
        while end > 0 && !safe.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}\n/* [truncado ao limite configurado] */", &safe[..end])
    };
    let bytes = clipped.len();
    let payload = format!(
        "Contexto do CreatingJ Studio ({label}):\n```{}\n{clipped}\n```",
        tab.language.display_name().to_ascii_lowercase()
    );
    Ok(Some(EditorContextPreview {
        label: format!("{label} ({bytes} bytes)"),
        payload,
    }))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn render_ai_sidebar(
    ui: &mut egui::Ui,
    state: &mut AiPanelState,
    platform_cfg: &PlatformSettings,
    active_tab: Option<&OpenTab>,
    workspace_root: Option<&Path>,
    workspace_frameworks: &[String],
    palette: ThemePalette,
) -> Option<AiPanelAction> {
    if state.user.is_none() {
        render_ai_login_card(ui, state, platform_cfg, palette);
        return None;
    }

    let mut action: Option<AiPanelAction> = None;
    render_ai_connected_header(ui, state, platform_cfg, palette);
    ui.add_space(4.0);

    if let Some(err) = &state.error_line {
        Frame::new()
            .fill(to_color(palette.danger).linear_multiply(0.14))
            .stroke(Stroke::new(0.5, to_color(palette.danger)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.label(RichText::new(err).small().color(to_color(palette.danger)));
            });
        ui.add_space(4.0);
    }

    let msg_height = (ui.available_height() - 180.0).max(110.0);
    let total_msgs = state.messages.len();
    let mut export_req: Option<(usize, bool, bool)> = None; // (idx, is_onboarding, as_pdf)
    ScrollArea::vertical()
        .id_salt("creatingj_ai_messages")
        .max_height(msg_height)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if state.messages.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Como posso ajudar no seu código?")
                            .strong()
                            .color(to_color(palette.text_primary)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Use Ctrl+K no editor para edição inline ou escolha um modo abaixo.")
                            .small()
                            .color(to_color(palette.text_muted)),
                    );
                });
            }
            for (idx, msg) in state.messages.iter().enumerate() {
                let is_streaming_this = state.streaming && idx + 1 == total_msgs;
                if let Some((is_onboard, as_pdf)) = render_chat_bubble(
                    ui,
                    msg,
                    state.assistant_mode,
                    !is_streaming_this,
                    palette,
                ) {
                    export_req = Some((idx, is_onboard, as_pdf));
                }
                ui.add_space(6.0);
            }
            if let Some(suggestion) = state.learnable_suggestion.clone() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ds_secondary_button(ui, &suggestion.label, !state.streaming, palette)
                        .clicked()
                    {
                        state.save_learnable_suggestion(platform_cfg, suggestion, ui.ctx().clone());
                    }
                    if ui.small_button("X").clicked() {
                        state.learnable_suggestion = None;
                    }
                });
            }
        });

    if let Some((idx, is_onboarding, as_pdf)) = export_req {
        let res = if is_onboarding {
            state.export_message_as_onboarding(idx, as_pdf, workspace_root)
        } else {
            state.export_message_as_adr(idx, as_pdf, workspace_root)
        };
        match res {
            Ok(path) => {
                if as_pdf {
                    action = Some(AiPanelAction::Notice(format!(
                        "PDF gerado e aberto: {}",
                        path.display()
                    )));
                } else {
                    action = Some(AiPanelAction::OpenGeneratedFile(path));
                }
            }
            Err(err) => {
                action = Some(AiPanelAction::Notice(err));
            }
        }
    }

    ui.add_space(6.0);
    render_ai_composer(
        ui,
        state,
        platform_cfg,
        active_tab,
        workspace_root,
        workspace_frameworks,
        palette,
    );
    action
}

#[allow(clippy::too_many_lines)]
fn render_ai_login_card(
    ui: &mut egui::Ui,
    state: &mut AiPanelState,
    cfg: &PlatformSettings,
    palette: ThemePalette,
) {
    ui.add_space(6.0);
    Frame::new()
        .fill(to_color(palette.bg_elevated))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Conta CreatingJ")
                    .strong()
                    .color(to_color(palette.text_primary)),
            );
            ui.add_space(3.0);
            ui.label(
                RichText::new("Conecte sua conta para usar Chat IA, Inline Edit (Ctrl+K), Agente e Memórias.")
                    .small()
                    .color(to_color(palette.text_muted)),
            );
            ui.add_space(12.0);

            let web_label = if state.busy_auth {
                "Conectando..."
            } else {
                "Entrar pelo navegador"
            };
            if ds_primary_button(ui, web_label, !state.busy_auth, true, palette).clicked() {
                state.trigger_login(cfg, ui.ctx().clone());
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("ou entrar com email e senha")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
            });
            ui.add_space(6.0);

            ui.add(
                TextEdit::singleline(&mut state.email_input)
                    .desired_width(f32::INFINITY)
                    .hint_text("Email"),
            );
            ui.add_space(5.0);

            let pass_resp = ui.add(
                TextEdit::singleline(&mut state.password_input)
                    .password(true)
                    .desired_width(f32::INFINITY)
                    .hint_text("Senha"),
            );
            let enter_pressed =
                pass_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            ui.add_space(8.0);
            let can_submit = !state.busy_auth
                && !state.email_input.trim().is_empty()
                && !state.password_input.is_empty();
            ui.horizontal(|ui| {
                if ds_secondary_button(ui, "Entrar", can_submit, palette).clicked()
                    || (enter_pressed && can_submit)
                {
                    state.trigger_password_login(cfg, ui.ctx().clone());
                }
                if ds_secondary_button(ui, "Restaurar sessão", !state.busy_auth, palette).clicked()
                {
                    state.trigger_restore(cfg, ui.ctx().clone());
                }
            });

            if let Some(err) = &state.error_line {
                ui.add_space(8.0);
                ui.label(RichText::new(err).small().color(to_color(palette.danger)));
            }
        });

    ui.add_space(10.0);
    ui.label(
        RichText::new("O editor, Git, terminal e debug funcionam 100% offline.")
            .small()
            .color(to_color(palette.text_muted)),
    );
}

fn render_ai_connected_header(
    ui: &mut egui::Ui,
    state: &mut AiPanelState,
    cfg: &PlatformSettings,
    palette: ThemePalette,
) {
    let mut selected_to_load: Option<String> = None;
    let user_name = state
        .user
        .as_ref()
        .map_or_else(|| "Conectado".to_owned(), |u| u.display_name.clone());

    ui.horizontal(|ui| {
        ds_status_dot(ui, to_color(palette.success));
        ui.label(
            RichText::new(user_name)
                .small()
                .strong()
                .color(to_color(palette.text_primary)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ds_secondary_button(ui, "Sair", true, palette).clicked() {
                state.trigger_logout(cfg, ui.ctx().clone());
            }
            if ds_secondary_button(ui, "+ Nova", true, palette).clicked() {
                state.active_conversation_id = None;
                state.messages.clear();
                "Nova conversa pronta.".clone_into(&mut state.status_line);
            }
        });
    });

    if !state.conversations.is_empty() {
        ui.add_space(4.0);
        let current_title = state
            .active_conversation_id
            .as_deref()
            .and_then(|id| state.conversations.iter().find(|c| c.id == id))
            .map_or_else(|| "Nova conversa".to_owned(), |c| c.title.clone());
        let mut trigger_sync = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("creatingj_conv_select")
                .selected_text(RichText::new(&current_title).small())
                .width((ui.available_width() - 78.0).max(120.0))
                .show_ui(ui, |ui| {
                    for conv in &state.conversations {
                        let is_sel =
                            state.active_conversation_id.as_deref() == Some(conv.id.as_str());
                        if ui.selectable_label(is_sel, &conv.title).clicked() && !is_sel {
                            selected_to_load = Some(conv.id.clone());
                        }
                    }
                });
            if ds_secondary_button(ui, "Sync", true, palette).clicked() {
                trigger_sync = true;
            }
        });
        if trigger_sync {
            state.refresh_conversations(cfg, ui.ctx().clone());
        }
    }
    if let Some(id) = selected_to_load {
        state.load_conversation(cfg, id, ui.ctx().clone());
    }
}

/// Returns `Some((is_onboarding, as_pdf))` when the user clicks an export button on an assistant bubble.
fn render_chat_bubble(
    ui: &mut egui::Ui,
    msg: &ChatMessageItem,
    mode: ChatAssistantMode,
    can_export: bool,
    palette: ThemePalette,
) -> Option<(bool, bool)> {
    let mut export_req = None;
    let is_user = msg.role == "USER";
    let (bg, stroke, margin) = if is_user {
        (
            to_color(palette.bg_elevated),
            Stroke::new(1.0, to_color(palette.border)),
            Margin::symmetric(10, 8),
        )
    } else {
        (
            to_color(palette.bg_panel),
            Stroke::NONE,
            Margin::symmetric(4, 6),
        )
    };
    Frame::new()
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let role_header = match (is_user, msg.tokens) {
                (true, _) => "Você".to_owned(),
                (false, Some(t)) => format!("CreatingJ · {t} tok"),
                (false, None) => "CreatingJ".to_owned(),
            };
            ui.label(
                RichText::new(role_header)
                    .font(ds_semibold_font(11.0))
                    .color(to_color(if is_user {
                        palette.text_muted
                    } else {
                        palette.accent
                    })),
            );
            ui.add_space(3.0);
            ui.label(
                RichText::new(&msg.content)
                    .size(12.2)
                    .color(to_color(palette.text_primary)),
            );

            if !is_user && can_export && msg.content.trim().len() >= 24 {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Copiar").clicked() {
                        ui.ctx().copy_text(msg.content.clone());
                    }
                    let adr_color = if mode == ChatAssistantMode::Architect {
                        to_color(palette.accent)
                    } else {
                        to_color(palette.text_muted)
                    };
                    if ui
                        .small_button(RichText::new("ADR .md").small().color(adr_color))
                        .on_hover_text("Exportar decisão arquitetural como ADR em Markdown (docs/adr/)")
                        .clicked()
                    {
                        export_req = Some((false, false));
                    }
                    if ui
                        .small_button(RichText::new("ADR .pdf").small().color(adr_color))
                        .on_hover_text("Exportar decisão arquitetural como ADR em PDF nativo")
                        .clicked()
                    {
                        export_req = Some((false, true));
                    }
                    if mode == ChatAssistantMode::Edu {
                        if ui
                            .small_button(
                                RichText::new("Guia .md")
                                    .small()
                                    .color(to_color(palette.accent)),
                            )
                            .on_hover_text("Salvar guia de onboarding em Markdown (docs/)")
                            .clicked()
                        {
                            export_req = Some((true, false));
                        }
                        if ui
                            .small_button(
                                RichText::new("Guia .pdf")
                                    .small()
                                    .color(to_color(palette.accent)),
                            )
                            .on_hover_text("Exportar guia de onboarding em PDF nativo")
                            .clicked()
                        {
                            export_req = Some((true, true));
                        }
                    }
                });
            }
        });
    export_req
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn render_ai_composer(
    ui: &mut egui::Ui,
    state: &mut AiPanelState,
    cfg: &PlatformSettings,
    active_tab: Option<&OpenTab>,
    workspace_root: Option<&Path>,
    workspace_frameworks: &[String],
    palette: ThemePalette,
) {
    let mut context_payload: Option<String> = None;
    let mut context_badge: Option<(String, egui::Color32)> = None;
    if state.include_editor_context {
        match build_editor_context_preview(active_tab, cfg.max_context_bytes) {
            Ok(Some(preview)) => {
                context_badge = Some((preview.label, to_color(palette.accent)));
                context_payload = Some(preview.payload);
            }
            Ok(None) => {}
            Err(blocked_msg) => {
                context_badge = Some((blocked_msg, to_color(palette.warning)));
            }
        }
    }

    Frame::new()
        .fill(to_color(palette.bg_app))
        .stroke(Stroke::new(1.0, to_color(palette.border)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some((badge, col)) = context_badge {
                ui.label(RichText::new(badge).small().color(col));
                ui.add_space(3.0);
            }

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Modo:")
                        .small()
                        .color(to_color(palette.text_muted)),
                );
                for mode in ChatAssistantMode::ALL {
                    let selected = state.assistant_mode == mode;
                    if ui
                        .selectable_label(selected, RichText::new(mode.label()).small())
                        .clicked()
                    {
                        state.assistant_mode = mode;
                    }
                }
            });
            if state.assistant_mode == ChatAssistantMode::Edu
                && let Some(root) = workspace_root
            {
                ui.add_space(3.0);
                if ds_secondary_button(
                    ui,
                    "Gerar Guia de Onboarding do Projeto",
                    !state.streaming,
                    palette,
                )
                .on_hover_text(
                    "Cruza stack, rotas descobertas, grafo de dependências e regras do projeto para gerar um guia didático",
                )
                .clicked()
                {
                    state.trigger_edu_onboarding_guide(
                        cfg,
                        root.to_path_buf(),
                        workspace_frameworks.to_vec(),
                        ui.ctx().clone(),
                    );
                }
            }
            if !state.projects.is_empty() {
                ui.add_space(2.0);
                let active_proj_label = state
                    .selected_project_id
                    .as_deref()
                    .and_then(|id| state.projects.iter().find(|p| p.id == id))
                    .map_or_else(|| "Projeto: Geral (sem RAG)".to_owned(), |p| {
                        format!("Projeto: {} (RAG+Regras)", p.name)
                    });
                egui::ComboBox::from_id_salt("cj_chat_project_select")
                    .selected_text(RichText::new(active_proj_label).small())
                    .width(ui.available_width().min(260.0))
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                state.selected_project_id.is_none(),
                                "Geral (sem projeto)",
                            )
                            .clicked()
                        {
                            state.selected_project_id = None;
                        }
                        for p in &state.projects {
                            let is_sel =
                                state.selected_project_id.as_deref() == Some(p.id.as_str());
                            if ui.selectable_label(is_sel, &p.name).clicked() {
                                state.selected_project_id = Some(p.id.clone());
                            }
                        }
                    });
            }
            ui.add_space(3.0);

            let hint = match state.assistant_mode {
                ChatAssistantMode::Default => "Pergunte ou peça uma refatoração...",
                ChatAssistantMode::Edu => "Modo EDU: pergunte sobre o produto, fluxo ou stack...",
                ChatAssistantMode::Architect => {
                    "Modo Arquiteto: peça arquitetura, Design Patterns ou Design System..."
                }
            };

            ui.add_enabled(
                !state.streaming,
                TextEdit::multiline(&mut state.prompt_input)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .frame(Frame::NONE)
                    .hint_text(hint),
            );

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut state.include_editor_context, "Anexar arquivo");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.streaming {
                        if ds_secondary_button(ui, "Parar", true, palette).clicked() {
                            state.cancel_stream(cfg);
                        }
                    } else {
                        let can_send = !state.prompt_input.trim().is_empty();
                        if ds_primary_button(ui, "Enviar", can_send, false, palette).clicked() {
                            state.trigger_send(cfg, context_payload, ui.ctx().clone());
                        }
                    }
                });
            });
        });
}
