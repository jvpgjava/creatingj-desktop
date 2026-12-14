pub mod models;
pub mod pkce;
pub mod redact;
pub mod storage;

use creatingj_settings::validate_transport_url;
use models::{
    AgentRunDetail, ConversationHistory, ConversationSummary, ConversationsPage,
    CreateAgentRunRequest, CreateConversationRequest, CreateProjectRuleRequest,
    CreateUserMemoryRequest, CurrentUser, DecisionRequest, ImportUserMemoriesRequest,
    ImportUserMemoriesResponse, PasswordLoginRequest, PasswordLoginResponse, PkceTokenRequest,
    ProblemDetail, ProjectRuleDto, ProjectsPage, RefreshTokenRequest, RemoteTaskDetail,
    RemoteTasksResponse, SendMessageRequest, SseGenerationEvent, TokenPairResponse,
    UpdateProjectRuleRequest, UpdateUserMemoryRequest, UserMemoriesResponse, UserMemoryDto,
};
use pkce::{CLIENT_ID, LoopbackCallbackServer, PkceChallenge, build_authorize_url};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use storage::{CredentialStore, StoredSession};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AiClientError {
    #[error("URL inválida ou HTTP remoto inseguro: {0}")]
    InvalidUrl(String),
    #[error("Erro HTTP ({status} {code}): {message}")]
    Api {
        status: u16,
        code: String,
        message: String,
    },
    #[error("Servidor CreatingJ indisponível: {0}")]
    Network(String),
    #[error("Falha de autenticação: {0}")]
    Auth(String),
    #[error("Erro no cofre de credenciais: {0}")]
    Storage(String),
    #[error("Erro ao decodificar resposta: {0}")]
    Decode(String),
}

#[derive(Clone)]
pub struct CreatingJApiClient {
    base_url: String,
    agent: ureq::Agent,
}

impl CreatingJApiClient {
    pub fn new(raw_base_url: &str) -> Result<Self, AiClientError> {
        let base_url = validate_transport_url(raw_base_url)
            .map_err(|e| AiClientError::InvalidUrl(e.to_string()))?;
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build();
        Ok(Self {
            base_url,
            agent: config.into(),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn exchange_pkce_token(
        &self,
        req: &PkceTokenRequest,
    ) -> Result<TokenPairResponse, AiClientError> {
        self.post_json("/api/v1/auth/pkce/token", None, req)
    }

    pub fn login_with_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<PasswordLoginResponse, AiClientError> {
        self.post_json(
            "/api/v1/auth/login",
            None,
            &PasswordLoginRequest {
                email: email.trim().to_owned(),
                password: password.to_owned(),
            },
        )
    }

    pub fn refresh_token(&self, refresh_token: &str) -> Result<TokenPairResponse, AiClientError> {
        self.post_json(
            "/api/v1/auth/token/refresh",
            None,
            &RefreshTokenRequest {
                refresh_token: refresh_token.to_owned(),
            },
        )
    }

    pub fn logout(&self, access_token: &str) -> Result<(), AiClientError> {
        self.post_empty("/api/v1/auth/logout", Some(access_token))
    }

    pub fn me(&self, access_token: &str) -> Result<CurrentUser, AiClientError> {
        self.get_json("/api/v1/auth/me", access_token)
    }

    pub fn list_conversations(
        &self,
        access_token: &str,
    ) -> Result<ConversationsPage, AiClientError> {
        self.get_json("/api/v1/conversations?page=0&size=30", access_token)
    }

    pub fn create_conversation(
        &self,
        access_token: &str,
        title: &str,
    ) -> Result<ConversationSummary, AiClientError> {
        self.post_json(
            "/api/v1/conversations",
            Some(access_token),
            &CreateConversationRequest {
                title: title.to_owned(),
                model_id: None,
            },
        )
    }

    pub fn get_conversation(
        &self,
        access_token: &str,
        conversation_id: &str,
    ) -> Result<ConversationHistory, AiClientError> {
        self.get_json(
            &format!("/api/v1/conversations/{conversation_id}"),
            access_token,
        )
    }

    pub fn cancel_generation(
        &self,
        access_token: &str,
        conversation_id: &str,
        generation_id: &str,
    ) -> Result<(), AiClientError> {
        self.post_empty(
            &format!("/api/v1/conversations/{conversation_id}/generations/{generation_id}/cancel"),
            Some(access_token),
        )
    }

    pub fn stream_message<F>(
        &self,
        access_token: &str,
        conversation_id: &str,
        content: &str,
        cancelled: &AtomicBool,
        on_event: F,
    ) -> Result<(), AiClientError>
    where
        F: FnMut(SseGenerationEvent),
    {
        self.stream_message_with_options(
            access_token,
            conversation_id,
            content,
            None,
            None,
            cancelled,
            on_event,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stream_message_with_options<F>(
        &self,
        access_token: &str,
        conversation_id: &str,
        content: &str,
        project_id: Option<&str>,
        assistant_mode: Option<&str>,
        cancelled: &AtomicBool,
        mut on_event: F,
    ) -> Result<(), AiClientError>
    where
        F: FnMut(SseGenerationEvent),
    {
        let stream_agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_global(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .build()
            .into();

        let url = format!(
            "{}/api/v1/conversations/{conversation_id}/messages/stream",
            self.base_url
        );
        let response = stream_agent
            .post(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .header("Accept", "text/event-stream")
            .send_json(&SendMessageRequest {
                content: content.to_owned(),
                project_id: project_id.map(str::to_owned),
                assistant_mode: assistant_mode.map(str::to_owned),
            })
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;

        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let body = response.into_body().read_to_string().unwrap_or_default();
            return Err(parse_api_error(status, &body));
        }

        let reader = BufReader::new(response.into_body().into_reader());
        let mut data_lines = Vec::new();

        for line_res in reader.lines() {
            if cancelled.load(Ordering::SeqCst) {
                break;
            }
            let Ok(line) = line_res else {
                break;
            };
            if line.is_empty() {
                if !data_lines.is_empty() {
                    let joined = data_lines.join("\n");
                    data_lines.clear();
                    if let Ok(event) = serde_json::from_str::<SseGenerationEvent>(&joined) {
                        on_event(event);
                    }
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                data_lines.push(rest.trim_start().to_owned());
            }
        }
        Ok(())
    }

    pub fn list_projects(&self, access_token: &str) -> Result<ProjectsPage, AiClientError> {
        self.get_json("/api/v1/projects?page=0&size=50", access_token)
    }

    pub fn list_project_rules(
        &self,
        access_token: &str,
        project_id: &str,
    ) -> Result<Vec<ProjectRuleDto>, AiClientError> {
        self.get_json(&format!("/api/v1/projects/{project_id}/rules"), access_token)
    }

    pub fn create_project_rule(
        &self,
        access_token: &str,
        project_id: &str,
        req: &CreateProjectRuleRequest,
    ) -> Result<ProjectRuleDto, AiClientError> {
        self.post_json(
            &format!("/api/v1/projects/{project_id}/rules"),
            Some(access_token),
            req,
        )
    }

    pub fn update_project_rule(
        &self,
        access_token: &str,
        project_id: &str,
        rule_id: &str,
        req: &UpdateProjectRuleRequest,
    ) -> Result<ProjectRuleDto, AiClientError> {
        let url = format!("{}/api/v1/projects/{project_id}/rules/{rule_id}", self.base_url);
        let response = self
            .agent
            .patch(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .header("Accept", "application/json")
            .send_json(req)
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        decode_response(response)
    }

    pub fn delete_project_rule(
        &self,
        access_token: &str,
        project_id: &str,
        rule_id: &str,
    ) -> Result<(), AiClientError> {
        let url = format!("{}/api/v1/projects/{project_id}/rules/{rule_id}", self.base_url);
        let response = self
            .agent
            .delete(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .call()
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        let body = response.into_body().read_to_string().unwrap_or_default();
        Err(parse_api_error(status, &body))
    }

    pub fn create_agent_run(
        &self,
        access_token: &str,
        project_id: &str,
        req: &CreateAgentRunRequest,
    ) -> Result<AgentRunDetail, AiClientError> {
        self.post_json(
            &format!("/api/v1/projects/{project_id}/agent/runs"),
            Some(access_token),
            req,
        )
    }

    pub fn decide_agent_proposal(
        &self,
        access_token: &str,
        project_id: &str,
        run_id: &str,
        proposal_id: &str,
        action: &str,
    ) -> Result<(), AiClientError> {
        self.post_json_void(
            &format!(
                "/api/v1/projects/{project_id}/agent/runs/{run_id}/proposals/{proposal_id}/decision"
            ),
            Some(access_token),
            &DecisionRequest {
                action: action.to_owned(),
            },
        )
    }

    pub fn list_tasks(
        &self,
        access_token: &str,
        limit: usize,
    ) -> Result<RemoteTasksResponse, AiClientError> {
        self.get_json(&format!("/api/v1/tasks?limit={limit}"), access_token)
    }

    pub fn get_task_detail(
        &self,
        access_token: &str,
        task_id: &str,
    ) -> Result<RemoteTaskDetail, AiClientError> {
        self.get_json(&format!("/api/v1/tasks/{task_id}"), access_token)
    }

    pub fn decide_task_approval(
        &self,
        access_token: &str,
        task_id: &str,
        approval_id: &str,
        action: &str,
    ) -> Result<(), AiClientError> {
        self.post_json_void(
            &format!("/api/v1/tasks/{task_id}/approvals/{approval_id}/decision"),
            Some(access_token),
            &DecisionRequest {
                action: action.to_owned(),
            },
        )
    }

    pub fn list_memories(&self, access_token: &str) -> Result<UserMemoriesResponse, AiClientError> {
        self.get_json("/api/v1/memories", access_token)
    }

    pub fn create_memory(
        &self,
        access_token: &str,
        req: &CreateUserMemoryRequest,
    ) -> Result<UserMemoryDto, AiClientError> {
        self.post_json("/api/v1/memories", Some(access_token), req)
    }

    pub fn update_memory(
        &self,
        access_token: &str,
        memory_id: &str,
        req: &UpdateUserMemoryRequest,
    ) -> Result<UserMemoryDto, AiClientError> {
        let url = format!("{}/api/v1/memories/{memory_id}", self.base_url);
        let response = self
            .agent
            .patch(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .header("Accept", "application/json")
            .send_json(req)
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        decode_response(response)
    }

    pub fn delete_memory(&self, access_token: &str, memory_id: &str) -> Result<(), AiClientError> {
        let url = format!("{}/api/v1/memories/{memory_id}", self.base_url);
        let response = self
            .agent
            .delete(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .header("Accept", "application/json")
            .call()
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            Ok(())
        } else {
            let body = response
                .into_body()
                .read_to_string()
                .unwrap_or_default();
            Err(parse_api_error(status, &body))
        }
    }

    pub fn import_memories(
        &self,
        access_token: &str,
        req: &ImportUserMemoriesRequest,
    ) -> Result<ImportUserMemoriesResponse, AiClientError> {
        self.post_json("/api/v1/memories/import", Some(access_token), req)
    }

    pub fn ask_one_shot(
        &self,
        access_token: &str,
        title: &str,
        prompt: &str,
    ) -> Result<String, AiClientError> {
        self.ask_one_shot_with_options(access_token, title, prompt, None, None)
    }

    pub fn ask_one_shot_with_options(
        &self,
        access_token: &str,
        title: &str,
        prompt: &str,
        project_id: Option<&str>,
        assistant_mode: Option<&str>,
    ) -> Result<String, AiClientError> {
        let conv = self.create_conversation(access_token, title)?;
        let cancel = AtomicBool::new(false);
        let mut collected = String::new();
        self.stream_message_with_options(
            access_token,
            &conv.id,
            prompt,
            project_id,
            assistant_mode,
            &cancel,
            |ev| {
                if let Some(delta) = ev.delta {
                    collected.push_str(&delta);
                }
            },
        )?;
        Ok(collected)
    }

    fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        access_token: &str,
    ) -> Result<T, AiClientError> {
        let url = format!("{}{path}", self.base_url);
        let response = self
            .agent
            .get(&url)
            .header("Authorization", &format!("Bearer {access_token}"))
            .header("Accept", "application/json")
            .call()
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        decode_response(response)
    }

    fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        access_token: Option<&str>,
        body: &B,
    ) -> Result<T, AiClientError> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self.agent.post(&url).header("Accept", "application/json");
        if let Some(tok) = access_token {
            req = req.header("Authorization", &format!("Bearer {tok}"));
        }
        let response = req
            .send_json(body)
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        decode_response(response)
    }

    fn post_json_void<B: Serialize>(
        &self,
        path: &str,
        access_token: Option<&str>,
        body: &B,
    ) -> Result<(), AiClientError> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self.agent.post(&url).header("Accept", "application/json");
        if let Some(tok) = access_token {
            req = req.header("Authorization", &format!("Bearer {tok}"));
        }
        let response = req
            .send_json(body)
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let text = response.into_body().read_to_string().unwrap_or_default();
            return Err(parse_api_error(status, &text));
        }
        Ok(())
    }

    fn post_empty(&self, path: &str, access_token: Option<&str>) -> Result<(), AiClientError> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self.agent.post(&url).header("Accept", "application/json");
        if let Some(tok) = access_token {
            req = req.header("Authorization", &format!("Bearer {tok}"));
        }
        let response = req
            .send_empty()
            .map_err(|e| AiClientError::Network(redact::redact_secrets(&e.to_string())))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let text = response.into_body().read_to_string().unwrap_or_default();
            return Err(parse_api_error(status, &text));
        }
        Ok(())
    }
}

pub fn login_via_pkce<F>(
    api: &CreatingJApiClient,
    web_app_url: &str,
    store: &dyn CredentialStore,
    open_browser: F,
    timeout: Duration,
) -> Result<(StoredSession, CurrentUser), AiClientError>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    let challenge = PkceChallenge::generate()?;
    let callback = LoopbackCallbackServer::bind(challenge.state.clone())?;
    let auth_url = build_authorize_url(web_app_url, callback.redirect_uri(), &challenge)?;
    open_browser(&auth_url).map_err(AiClientError::Auth)?;
    let code = callback.wait_for_code(timeout)?;

    let tokens = api.exchange_pkce_token(&PkceTokenRequest {
        code,
        client_id: CLIENT_ID.to_owned(),
        redirect_uri: callback.redirect_uri().to_owned(),
        code_verifier: challenge.code_verifier,
    })?;
    let session = StoredSession::from_token_pair(tokens);
    store.save(&session)?;
    let user = api.me(&session.access_token)?;
    Ok((session, user))
}

pub fn login_via_password(
    api: &CreatingJApiClient,
    email: &str,
    password: &str,
    store: &dyn CredentialStore,
) -> Result<(StoredSession, CurrentUser), AiClientError> {
    let resp = api.login_with_password(email, password)?;
    let session = StoredSession::from_password_login(resp);
    store.save(&session)?;
    let user = api.me(&session.access_token)?;
    Ok((session, user))
}

pub fn restore_or_refresh_session(
    api: &CreatingJApiClient,
    store: &dyn CredentialStore,
) -> Result<Option<(StoredSession, CurrentUser)>, AiClientError> {
    let Some(session) = store.load()? else {
        return Ok(None);
    };
    match api.me(&session.access_token) {
        Ok(user) => Ok(Some((session, user))),
        Err(AiClientError::Api { status: 401, .. }) => {
            if !session.refresh_token.is_empty()
                && let Ok(rotated) = api.refresh_token(&session.refresh_token)
            {
                let updated = StoredSession::from_token_pair(rotated);
                store.save(&updated)?;
                let user = api.me(&updated.access_token)?;
                Ok(Some((updated, user)))
            } else {
                let _ = store.clear();
                Ok(None)
            }
        }
        Err(err) => Err(err),
    }
}

fn decode_response<T: DeserializeOwned>(
    response: ureq::http::Response<ureq::Body>,
) -> Result<T, AiClientError> {
    let status = response.status().as_u16();
    let body = response
        .into_body()
        .read_to_string()
        .map_err(|e| AiClientError::Decode(e.to_string()))?;
    if !(200..300).contains(&status) {
        return Err(parse_api_error(status, &body));
    }
    serde_json::from_str(&body).map_err(|e| AiClientError::Decode(e.to_string()))
}

fn parse_api_error(status: u16, body: &str) -> AiClientError {
    if let Ok(problem) = serde_json::from_str::<ProblemDetail>(body) {
        let code = problem
            .error_code
            .unwrap_or_else(|| format!("HTTP_{status}"));
        let message = problem
            .detail
            .or(problem.title)
            .unwrap_or_else(|| format!("Erro HTTP {status}"));
        return AiClientError::Api {
            status,
            code,
            message: redact::redact_secrets(&message),
        };
    }
    AiClientError::Api {
        status,
        code: format!("HTTP_{status}"),
        message: match status {
            401 => "Sessão expirada ou não autenticado.".to_owned(),
            403 => "Acesso negado.".to_owned(),
            429 => "Limite de requisições atingido.".to_owned(),
            _ => format!("Erro HTTP {status}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;
    use storage::InMemoryCredentialStore;

    #[test]
    fn redacts_tokens_and_keys() {
        let raw = "Authorization: Bearer tok_1234567890abcdef api_key=sk-1234567890abcdef";
        let clean = redact::redact_secrets(raw);
        assert!(!clean.contains("tok_1234567890abcdef"));
        assert!(!clean.contains("sk-1234567890abcdef"));
        assert!(clean.contains("[REDACTED]"));
    }

    #[test]
    fn generates_valid_s256_pkce_and_rejects_mismatched_state() {
        let ch = PkceChallenge::generate().expect("pkce");
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(ch.code_verifier.as_bytes()));
        assert_eq!(expected, ch.code_challenge);

        let cb = LoopbackCallbackServer::bind(ch.state.clone()).expect("bind");
        let url = cb.redirect_uri().to_owned();
        thread::spawn(move || {
            let _ = ureq::get(&format!("{url}?code=abc&state=wrong")).call();
        });
        let err = cb
            .wait_for_code(Duration::from_secs(3))
            .expect_err("must reject wrong state");
        assert!(err.to_string().contains("PKCE_STATE_MISMATCH"));
    }

    #[test]
    fn streams_utf8_sse_deltas_from_mock_backend() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();

        let srv = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    line.clear();
                }
                let sse = "event: generation.delta\ndata: {\"generationId\":\"g1\",\"status\":\"DELTA\",\"delta\":\"ação \"}\n\n\
                           event: generation.done\ndata: {\"generationId\":\"g1\",\"status\":\"COMPLETED\",\"delta\":\"ok\",\"totalTokens\":12}\n\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                    sse.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        let client = CreatingJApiClient::new(&format!("http://127.0.0.1:{port}")).expect("client");
        let cancelled = AtomicBool::new(false);
        let mut combined = String::new();
        let mut tokens = None;
        client
            .stream_message("tok", "c1", "oi", &cancelled, |ev| {
                if let Some(d) = ev.delta {
                    combined.push_str(&d);
                }
                if ev.total_tokens.is_some() {
                    tokens = ev.total_tokens;
                }
            })
            .expect("stream ok");

        let _ = srv.join();
        assert_eq!(combined, "ação ok");
        assert_eq!(tokens, Some(12));

        let store = InMemoryCredentialStore::default();
        assert!(store.load().expect("load").is_none());
    }
}
