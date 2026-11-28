use crate::AiClientError;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use creatingj_settings::validate_transport_url;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

pub const CLIENT_ID: &str = "creatingj-desktop";

#[derive(Debug, Clone)]
pub struct PkceChallenge {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
}

impl PkceChallenge {
    pub fn generate() -> Result<Self, AiClientError> {
        let mut verifier_bytes = [0u8; 48];
        getrandom::fill(&mut verifier_bytes)
            .map_err(|e| AiClientError::Auth(format!("Falha na entropia PKCE: {e}")))?;
        let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

        let digest = Sha256::digest(code_verifier.as_bytes());
        let code_challenge = URL_SAFE_NO_PAD.encode(digest);

        let mut state_bytes = [0u8; 24];
        getrandom::fill(&mut state_bytes)
            .map_err(|e| AiClientError::Auth(format!("Falha na entropia state: {e}")))?;
        let state = URL_SAFE_NO_PAD.encode(state_bytes);

        Ok(Self {
            code_verifier,
            code_challenge,
            state,
        })
    }
}

pub fn build_authorize_url(
    web_app_url: &str,
    redirect_uri: &str,
    challenge: &PkceChallenge,
) -> Result<String, AiClientError> {
    let base = validate_transport_url(web_app_url)
        .map_err(|e| AiClientError::InvalidUrl(e.to_string()))?;
    Ok(format!(
        "{base}/auth/pkce?client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}",
        percent_encode(CLIENT_ID),
        percent_encode(redirect_uri),
        percent_encode(&challenge.code_challenge),
        percent_encode(&challenge.state),
    ))
}

pub struct LoopbackCallbackServer {
    listener: TcpListener,
    expected_state: String,
    redirect_uri: String,
}

impl LoopbackCallbackServer {
    pub fn bind(expected_state: String) -> Result<Self, AiClientError> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| AiClientError::Auth(format!("Falha ao abrir callback loopback: {e}")))?;
        listener.set_nonblocking(true).map_err(|e| {
            AiClientError::Auth(format!("Falha ao configurar socket loopback: {e}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| AiClientError::Auth(e.to_string()))?
            .port();
        Ok(Self {
            listener,
            expected_state,
            redirect_uri: format!("http://127.0.0.1:{port}/callback"),
        })
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn wait_for_code(&self, timeout: Duration) -> Result<String, AiClientError> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut reader = BufReader::new(&stream);
                    let mut req_line = String::new();
                    let _ = reader.read_line(&mut req_line);

                    let path_and_query = req_line.split_whitespace().nth(1).unwrap_or("");
                    if !path_and_query.starts_with("/callback") {
                        send_html(&mut stream, 404, "Não encontrado", "Endpoint inválido.");
                        continue;
                    }

                    let params = parse_query(path_and_query);
                    let state = params.get("state").map_or("", String::as_str);
                    if !constant_time_eq(self.expected_state.as_bytes(), state.as_bytes()) {
                        send_html(
                            &mut stream,
                            400,
                            "Falha na validação",
                            "Estado OAuth inválido. Reinicie o login no CreatingJ Studio.",
                        );
                        return Err(AiClientError::Auth("PKCE_STATE_MISMATCH".to_owned()));
                    }

                    if let Some(err) = params.get("error").filter(|s| !s.is_empty()) {
                        send_html(
                            &mut stream,
                            400,
                            "Autorização cancelada",
                            "O login foi recusado no navegador.",
                        );
                        return Err(AiClientError::Auth(format!("PKCE_DENIED: {err}")));
                    }

                    let code = params.get("code").cloned().unwrap_or_default();
                    if code.is_empty() {
                        send_html(
                            &mut stream,
                            400,
                            "Código ausente",
                            "Nenhum código PKCE recebido.",
                        );
                        return Err(AiClientError::Auth("PKCE_CODE_MISSING".to_owned()));
                    }

                    send_html(
                        &mut stream,
                        200,
                        "Login concluído",
                        "Autenticação efetuada com sucesso no CreatingJ Studio. Você pode fechar esta aba.",
                    );
                    return Ok(code);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(AiClientError::Auth("PKCE_TIMEOUT".to_owned()));
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(err) => {
                    return Err(AiClientError::Auth(format!(
                        "Erro no callback loopback: {err}"
                    )));
                }
            }
        }
    }
}

fn send_html(stream: &mut std::net::TcpStream, status: u16, title: &str, message: &str) {
    let body = format!(
        "<!DOCTYPE html><html lang=\"pt-BR\"><head><meta charset=\"UTF-8\"><title>CreatingJ — {title}</title>\
         <style>body{{font-family:system-ui,sans-serif;background:#0f1115;color:#f3f4f6;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;}}\
         .c{{max-width:440px;background:#161922;border:1px solid #262b38;border-radius:12px;padding:24px;}}\
         h1{{font-size:18px;margin:0 0 8px 0;}}p{{font-size:14px;color:#cbd5e1;}}.t{{font-size:12px;color:#94a3b8;border-top:1px solid #262b38;padding-top:12px;margin-top:14px;}}</style>\
         </head><body><div class=\"c\"><h1>{title}</h1><p>{message}</p><div class=\"t\">CreatingJ Studio — Não existe limite para sua imaginação.</div></div></body></html>"
    );
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=UTF-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn parse_query(path_and_query: &str) -> HashMap<String, String> {
    let Some((_, query)) = path_and_query.split_once('?') else {
        return HashMap::new();
    };
    query
        .split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            Some((percent_decode(k), percent_decode(v)))
        })
        .collect()
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
