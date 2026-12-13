use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::ServerName;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RealtimeProtocol {
    #[default]
    WebSocket,
    Sse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealtimeDirection {
    Incoming,
    Outgoing,
    System,
}

#[derive(Debug, Clone)]
pub struct RealtimeMessage {
    pub timestamp_ms: u128,
    pub direction: RealtimeDirection,
    pub event_name: Option<String>,
    pub payload: String,
}

#[derive(Debug, Clone)]
pub enum RealtimeEvent {
    Connected(String),
    Message(RealtimeMessage),
    Closed(String),
    Error(String),
}

/// Handle to control a live WebSocket or SSE connection.
/// Drops/closes cleanly with zero busy-waiting when disconnected.
pub struct RealtimeHandle {
    stop: Arc<AtomicBool>,
    tx_out: Option<Sender<String>>,
}

impl RealtimeHandle {
    pub fn send_text(&self, text: &str) -> Result<(), String> {
        let Some(tx) = &self.tx_out else {
            return Err("Conexão SSE é somente leitura (use WebSocket para enviar).".to_owned());
        };
        tx.send(text.to_owned())
            .map_err(|_| "Conexão WebSocket já encerrada.".to_owned())
    }

    pub fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// Connects to an SSE (`text/event-stream`) endpoint in a background thread.
pub fn connect_sse<F>(url: String, headers: Vec<(String, String)>, on_event: F) -> RealtimeHandle
where
    F: Fn(RealtimeEvent) + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);

    thread::spawn(move || {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(12)))
            .http_status_as_error(false)
            .build();
        let agent: ureq::Agent = config.into();
        let mut req = agent
            .get(&url)
            .header("Accept", "text/event-stream")
            .header("Cache-Control", "no-cache");
        for (k, v) in &headers {
            if !k.trim().is_empty() {
                req = req.header(k.trim(), v.trim());
            }
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(e) => {
                on_event(RealtimeEvent::Error(format!("Falha ao conectar SSE: {e}")));
                return;
            }
        };
        let status = resp.status().as_u16();
        if status >= 400 {
            on_event(RealtimeEvent::Error(format!("SSE retornou HTTP {status}")));
            return;
        }
        on_event(RealtimeEvent::Connected(format!(
            "SSE conectado (HTTP {status})"
        )));

        let mut reader = BufReader::new(resp.into_body().into_reader());
        let mut line = String::new();
        let mut event_name: Option<String> = None;
        let mut data_buf = Vec::new();

        while !stop_bg.load(Ordering::Relaxed) {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    if trimmed.is_empty() {
                        if !data_buf.is_empty() {
                            on_event(RealtimeEvent::Message(RealtimeMessage {
                                timestamp_ms: now_ms(),
                                direction: RealtimeDirection::Incoming,
                                event_name: event_name.take(),
                                payload: data_buf.join("\n"),
                            }));
                            data_buf.clear();
                        }
                        continue;
                    }
                    if let Some(ev) = trimmed.strip_prefix("event:") {
                        event_name = Some(ev.trim().to_owned());
                    } else if let Some(d) = trimmed.strip_prefix("data:") {
                        data_buf.push(d.trim_start().to_owned());
                    }
                }
                Err(err) => {
                    if !stop_bg.load(Ordering::Relaxed) {
                        on_event(RealtimeEvent::Error(format!("Erro de leitura SSE: {err}")));
                    }
                    return;
                }
            }
        }
        on_event(RealtimeEvent::Closed("Conexão SSE encerrada.".to_owned()));
    });

    RealtimeHandle { stop, tx_out: None }
}

enum WsTransport {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for WsTransport {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsTransport {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

/// Connects to a WebSocket (`ws://` or `wss://`) endpoint using pure Rust RFC 6455.
pub fn connect_websocket<F>(
    url: String,
    headers: Vec<(String, String)>,
    on_event: F,
) -> RealtimeHandle
where
    F: Fn(RealtimeEvent) + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let (tx_out, rx_out) = mpsc::channel::<String>();

    thread::spawn(move || {
        let parsed = match parse_ws_url(&url) {
            Ok(p) => p,
            Err(err) => {
                on_event(RealtimeEvent::Error(err));
                return;
            }
        };

        let mut transport = match open_ws_transport(&parsed) {
            Ok(t) => t,
            Err(err) => {
                on_event(RealtimeEvent::Error(err));
                return;
            }
        };

        if let Err(err) = perform_ws_handshake(&mut transport, &parsed, &headers) {
            on_event(RealtimeEvent::Error(err));
            return;
        }

        on_event(RealtimeEvent::Connected(format!(
            "WebSocket conectado em {url}"
        )));

        run_ws_loop(&mut transport, &stop_bg, &rx_out, &on_event);
        let _ = send_ws_frame(&mut transport, 0x8, &[]);
        on_event(RealtimeEvent::Closed(
            "Conexão WebSocket encerrada.".to_owned(),
        ));
    });

    RealtimeHandle {
        stop,
        tx_out: Some(tx_out),
    }
}

struct ParsedWsUrl {
    tls: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_ws_url(url: &str) -> Result<ParsedWsUrl, String> {
    let trimmed = url.trim();
    let (tls, rest) = if let Some(r) = trimmed.strip_prefix("wss://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("ws://") {
        (false, r)
    } else {
        return Err("URL WebSocket deve iniciar com ws:// ou wss://".to_owned());
    };
    let (authority, path) = rest
        .find('/')
        .map_or((rest, "/"), |idx| (&rest[..idx], &rest[idx..]));
    if authority.is_empty() {
        return Err("Host WebSocket inválido.".to_owned());
    }
    let default_port = if tls { 443 } else { 80 };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':')
        && let Ok(port_num) = p.parse::<u16>()
    {
        (h.to_owned(), port_num)
    } else {
        (authority.to_owned(), default_port)
    };
    Ok(ParsedWsUrl {
        tls,
        host,
        port,
        path: path.to_owned(),
    })
}

fn open_ws_transport(parsed: &ParsedWsUrl) -> Result<WsTransport, String> {
    let tcp = TcpStream::connect((parsed.host.as_str(), parsed.port))
        .map_err(|e| format!("Falha TCP em {}:{}: {e}", parsed.host, parsed.port))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(80)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));

    if !parsed.tls {
        return Ok(WsTransport::Plain(tcp));
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    let server_name = ServerName::try_from(parsed.host.clone())
        .map_err(|_| format!("Host TLS inválido: {}", parsed.host))?;
    let conn = rustls::ClientConnection::new(config, server_name)
        .map_err(|e| format!("Erro TLS WebSocket: {e}"))?;
    Ok(WsTransport::Tls(Box::new(rustls::StreamOwned::new(
        conn, tcp,
    ))))
}

fn perform_ws_handshake(
    transport: &mut WsTransport,
    parsed: &ParsedWsUrl,
    headers: &[(String, String)],
) -> Result<(), String> {
    let mut key_bytes = [0u8; 16];
    let _ = getrandom::fill(&mut key_bytes);
    let ws_key = STANDARD.encode(key_bytes);

    let host_header = if (parsed.tls && parsed.port == 443) || (!parsed.tls && parsed.port == 80) {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };

    let mut req = format!(
        "GET {} HTTP/1.1\r\nHost: {host_header}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\n",
        parsed.path
    );
    for (k, v) in headers {
        if !k.trim().is_empty() {
            req.push_str(k.trim());
            req.push_str(": ");
            req.push_str(v.trim());
            req.push_str("\r\n");
        }
    }
    req.push_str("\r\n");
    transport
        .write_all(req.as_bytes())
        .map_err(|e| format!("Falha ao enviar handshake WebSocket: {e}"))?;
    transport
        .flush()
        .map_err(|e| format!("Falha flush WebSocket: {e}"))?;

    let mut header_buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    let mut attempts = 0usize;
    while !header_buf.ends_with(b"\r\n\r\n") && header_buf.len() < 8192 {
        match transport.read(&mut byte) {
            Ok(0) => return Err("Servidor encerrou durante handshake WebSocket.".to_owned()),
            Ok(_) => header_buf.push(byte[0]),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                attempts += 1;
                if attempts > 120 {
                    return Err("Timeout no handshake WebSocket.".to_owned());
                }
            }
            Err(e) => return Err(format!("Erro no handshake WebSocket: {e}")),
        }
    }
    let resp_str = String::from_utf8_lossy(&header_buf);
    let first_line = resp_str.lines().next().unwrap_or("");
    if !first_line.contains(" 101 ") {
        return Err(format!("Handshake WebSocket recusado: {first_line}"));
    }
    Ok(())
}

fn run_ws_loop<F>(
    transport: &mut WsTransport,
    stop: &AtomicBool,
    rx_out: &mpsc::Receiver<String>,
    on_event: &F,
) where
    F: Fn(RealtimeEvent),
{
    while !stop.load(Ordering::Relaxed) {
        while let Ok(msg) = rx_out.try_recv() {
            if let Err(err) = send_ws_frame(transport, 0x1, msg.as_bytes()) {
                on_event(RealtimeEvent::Error(format!(
                    "Erro ao enviar mensagem WS: {err}"
                )));
                return;
            }
            on_event(RealtimeEvent::Message(RealtimeMessage {
                timestamp_ms: now_ms(),
                direction: RealtimeDirection::Outgoing,
                event_name: None,
                payload: msg,
            }));
        }

        match read_ws_frame(transport) {
            Ok(Some((opcode, payload))) => match opcode {
                0x1 => {
                    on_event(RealtimeEvent::Message(RealtimeMessage {
                        timestamp_ms: now_ms(),
                        direction: RealtimeDirection::Incoming,
                        event_name: Some("text".to_owned()),
                        payload: String::from_utf8_lossy(&payload).into_owned(),
                    }));
                }
                0x2 => {
                    on_event(RealtimeEvent::Message(RealtimeMessage {
                        timestamp_ms: now_ms(),
                        direction: RealtimeDirection::Incoming,
                        event_name: Some("binary".to_owned()),
                        payload: format!("<{} bytes binários>", payload.len()),
                    }));
                }
                0x8 => break,
                0x9 => {
                    let _ = send_ws_frame(transport, 0xA, &payload);
                }
                _ => {}
            },
            Ok(None) => {}
            Err(err) => {
                if !stop.load(Ordering::Relaxed) {
                    on_event(RealtimeEvent::Error(err));
                }
                break;
            }
        }
    }
}

fn send_ws_frame(transport: &mut WsTransport, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        header.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        header.push(0x80 | 0x7E);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 0x7F);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    let _ = getrandom::fill(&mut mask);
    header.extend_from_slice(&mask);
    transport.write_all(&header)?;

    let mut masked = Vec::with_capacity(len);
    for (i, &b) in payload.iter().enumerate() {
        masked.push(b ^ mask[i % 4]);
    }
    transport.write_all(&masked)?;
    transport.flush()
}

fn read_ws_frame(transport: &mut WsTransport) -> Result<Option<(u8, Vec<u8>)>, String> {
    let mut head = [0u8; 2];
    match transport.read(&mut head[..1]) {
        Ok(0) => return Err("Servidor encerrou a conexão WebSocket.".to_owned()),
        Ok(_) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(format!("Erro de leitura WebSocket: {e}")),
    }
    read_exact_blocking(transport, &mut head[1..2])?;
    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let mut len = u64::from(head[1] & 0x7F);
    if len == 126 {
        let mut ext = [0u8; 2];
        read_exact_blocking(transport, &mut ext)?;
        len = u64::from(u16::from_be_bytes(ext));
    } else if len == 127 {
        let mut ext = [0u8; 8];
        read_exact_blocking(transport, &mut ext)?;
        len = u64::from_be_bytes(ext);
    }
    if len > 4 * 1024 * 1024 {
        return Err("Frame WebSocket excedeu o limite de 4 MB.".to_owned());
    }
    let mut mask = [0u8; 4];
    if masked {
        read_exact_blocking(transport, &mut mask)?;
    }
    let mut payload = vec![0u8; len as usize];
    if !payload.is_empty() {
        read_exact_blocking(transport, &mut payload)?;
    }
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Ok(Some((opcode, payload)))
}

fn read_exact_blocking(transport: &mut WsTransport, mut buf: &mut [u8]) -> Result<(), String> {
    let mut idle_ticks = 0usize;
    while !buf.is_empty() {
        match transport.read(buf) {
            Ok(0) => return Err("Conexão WebSocket encerrada inesperadamente.".to_owned()),
            Ok(n) => {
                idle_ticks = 0;
                buf = &mut buf[n..];
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                idle_ticks += 1;
                if idle_ticks > 120 {
                    return Err("Timeout aguardando restante do frame WebSocket.".to_owned());
                }
            }
            Err(e) => return Err(format!("Erro de leitura WebSocket: {e}")),
        }
    }
    Ok(())
}
