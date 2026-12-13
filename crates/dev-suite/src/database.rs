use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DbEngine {
    #[default]
    PostgreSql,
    Sqlite,
    Redis,
    MySql,
}

impl DbEngine {
    pub const ALL: [Self; 4] = [Self::PostgreSql, Self::Sqlite, Self::Redis, Self::MySql];

    pub fn label(self) -> &'static str {
        match self {
            Self::PostgreSql => "PostgreSQL",
            Self::Sqlite => "SQLite",
            Self::Redis => "Redis",
            Self::MySql => "MySQL",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::PostgreSql => 5432,
            Self::Sqlite => 0,
            Self::Redis => 6379,
            Self::MySql => 3306,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DbConnection {
    pub name: String,
    pub engine: DbEngine,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    pub sqlite_path: String,
}

impl Default for DbConnection {
    fn default() -> Self {
        Self {
            name: "Local Postgres".to_owned(),
            engine: DbEngine::PostgreSql,
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "postgres".to_owned(),
            username: "postgres".to_owned(),
            password: String::new(),
            sqlite_path: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DbTableInfo {
    pub schema: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub elapsed_ms: u128,
    pub notice: String,
}

fn spawn_quiet(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Lists tables/keys in the configured database connection.
pub fn list_tables(conn: &DbConnection) -> Result<Vec<DbTableInfo>, String> {
    let sql = match conn.engine {
        DbEngine::PostgreSql => {
            "SELECT table_schema, table_name, table_type FROM information_schema.tables \
             WHERE table_schema NOT IN ('pg_catalog','information_schema') \
             ORDER BY table_schema, table_name LIMIT 300;"
        }
        DbEngine::Sqlite => {
            "SELECT 'main' AS schema, name, type FROM sqlite_master \
             WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name LIMIT 300;"
        }
        DbEngine::MySql => {
            "SELECT table_schema, table_name, table_type FROM information_schema.tables \
             WHERE table_schema = DATABASE() ORDER BY table_name LIMIT 300;"
        }
        DbEngine::Redis => "KEYS *",
    };
    let res = execute_query(conn, sql)?;
    let mut out = Vec::new();
    if conn.engine == DbEngine::Redis {
        for row in res.rows {
            if let Some(key) = row.first() {
                out.push(DbTableInfo {
                    schema: "db0".to_owned(),
                    name: key.clone(),
                    kind: "KEY".to_owned(),
                });
            }
        }
        return Ok(out);
    }
    for row in res.rows {
        let schema = row.first().cloned().unwrap_or_default();
        let name = row.get(1).cloned().unwrap_or_default();
        let kind = row.get(2).cloned().unwrap_or_else(|| "TABLE".to_owned());
        if !name.is_empty() {
            out.push(DbTableInfo { schema, name, kind });
        }
    }
    Ok(out)
}

/// Executes a SQL query or Redis command and returns tabular results.
pub fn execute_query(conn: &DbConnection, query: &str) -> Result<QueryResult, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Informe uma query SQL ou comando para executar.".to_owned());
    }
    let started = Instant::now();
    let mut result = match conn.engine {
        DbEngine::PostgreSql => execute_postgres_wire(conn, trimmed).or_else(|wire_err| {
            execute_psql_cli(conn, trimmed)
                .map_err(|cli_err| format!("{wire_err} (fallback psql: {cli_err})"))
        })?,
        DbEngine::Sqlite => execute_sqlite(conn, trimmed)?,
        DbEngine::Redis => execute_redis_resp(conn, trimmed)?,
        DbEngine::MySql => execute_mysql_cli(conn, trimmed)?,
    };
    result.elapsed_ms = started.elapsed().as_millis();
    Ok(result)
}

/// Exports a `QueryResult` to RFC 4180 CSV text.
pub fn export_result_csv(result: &QueryResult) -> String {
    fn esc(s: &str) -> String {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_owned()
        }
    }
    let mut out = String::new();
    if !result.columns.is_empty() {
        let hdr: Vec<String> = result.columns.iter().map(|c| esc(c)).collect();
        out.push_str(&hdr.join(","));
        out.push('\n');
    }
    for row in &result.rows {
        let line: Vec<String> = row.iter().map(|v| esc(v)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

/// Exports a `QueryResult` to pretty JSON array of objects.
pub fn export_result_json(result: &QueryResult) -> String {
    let items: Vec<serde_json::Value> = result
        .rows
        .iter()
        .map(|row| {
            let mut obj = serde_json::Map::new();
            for (i, col) in result.columns.iter().enumerate() {
                let val = row.get(i).cloned().unwrap_or_default();
                obj.insert(col.clone(), serde_json::Value::String(val));
            }
            serde_json::Value::Object(obj)
        })
        .collect();
    serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_owned())
}

/// Builds a concise prompt for the `CreatingJ` AI assistant to write or optimize a SQL query.
pub fn build_ai_sql_prompt(
    engine: DbEngine,
    tables: &[DbTableInfo],
    current_sql: &str,
    goal: &str,
) -> String {
    let table_names: Vec<String> = tables
        .iter()
        .take(40)
        .map(|t| format!("{}.{}", t.schema, t.name))
        .collect();
    let schema_ctx = if table_names.is_empty() {
        "(nenhuma tabela listada ainda)".to_owned()
    } else {
        table_names.join(", ")
    };
    format!(
        "Atue como DBA especialista em {}.\nTabelas conhecidas: {schema_ctx}\nQuery atual:\n```sql\n{current_sql}\n```\nObjetivo: {goal}\nRetorne uma query otimizada, segura e explique brevemente índices ou pontos de atenção.",
        engine.label()
    )
}

// ---------------------------------------------------------------------------
// Pure-Rust PostgreSQL Wire Protocol v3.0 (cleartext & SCRAM-SHA-256)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn execute_postgres_wire(conn: &DbConnection, sql: &str) -> Result<QueryResult, String> {
    let port = if conn.port == 0 { 5432 } else { conn.port };
    let mut stream = TcpStream::connect((conn.host.as_str(), port))
        .map_err(|e| format!("Falha ao conectar PostgreSQL em {}:{port}: {e}", conn.host))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    // StartupMessage (protocol 3.0 = 196608)
    let mut params = Vec::new();
    params.extend_from_slice(&196_608_u32.to_be_bytes());
    for (k, v) in [
        ("user", conn.username.as_str()),
        ("database", conn.database.as_str()),
        ("client_encoding", "UTF8"),
    ] {
        params.extend_from_slice(k.as_bytes());
        params.push(0);
        params.extend_from_slice(v.as_bytes());
        params.push(0);
    }
    params.push(0);
    let total_len = (params.len() + 4) as u32;
    stream
        .write_all(&total_len.to_be_bytes())
        .and_then(|()| stream.write_all(&params))
        .and_then(|()| stream.flush())
        .map_err(|e| format!("Erro startup PostgreSQL: {e}"))?;

    // Authentication loop until ReadyForQuery ('Z')
    let mut scram_client_nonce = String::new();
    let mut scram_client_first_bare = String::new();
    let mut scram_expected_server_sig: Option<Vec<u8>> = None;

    loop {
        let (tag, payload) = pg_read_msg(&mut stream)?;
        match tag {
            b'R' => {
                if payload.len() < 4 {
                    return Err("Mensagem Auth inválida do PostgreSQL.".to_owned());
                }
                let code = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                match code {
                    0 => {} // AuthenticationOk
                    3 => {
                        // CleartextPassword
                        let mut p = conn.password.as_bytes().to_vec();
                        p.push(0);
                        pg_write_msg(&mut stream, b'p', &p)?;
                    }
                    5 => {
                        return Err("PostgreSQL solicitou autenticação MD5 (usando psql CLI).".to_owned());
                    }
                    10 => {
                        // AuthenticationSASL -> SCRAM-SHA-256
                        let mechs = String::from_utf8_lossy(&payload[4..]);
                        if !mechs.contains("SCRAM-SHA-256") {
                            return Err(format!("Mecanismo SASL não suportado: {mechs}"));
                        }
                        let mut nonce_raw = [0u8; 18];
                        let _ = getrandom::fill(&mut nonce_raw);
                        scram_client_nonce = STANDARD.encode(nonce_raw);
                        scram_client_first_bare = format!("n=,r={scram_client_nonce}");
                        let client_first = format!("n,,{scram_client_first_bare}");
                        let mut body = Vec::new();
                        body.extend_from_slice(b"SCRAM-SHA-256\0");
                        body.extend_from_slice(&(client_first.len() as u32).to_be_bytes());
                        body.extend_from_slice(client_first.as_bytes());
                        pg_write_msg(&mut stream, b'p', &body)?;
                    }
                    11 => {
                        // AuthenticationSASLContinue
                        let server_first = String::from_utf8_lossy(&payload[4..]).into_owned();
                        let (client_final, server_sig) = build_scram_client_final(
                            &conn.password,
                            &scram_client_nonce,
                            &scram_client_first_bare,
                            &server_first,
                        )?;
                        scram_expected_server_sig = Some(server_sig);
                        pg_write_msg(&mut stream, b'p', client_final.as_bytes())?;
                    }
                    12 => {
                        // AuthenticationSASLFinal
                        let server_final = String::from_utf8_lossy(&payload[4..]);
                        if let Some(expected) = &scram_expected_server_sig {
                            let expected_b64 = STANDARD.encode(expected);
                            if !server_final.contains(&format!("v={expected_b64}")) {
                                return Err("Assinatura SCRAM-SHA-256 do servidor inválida.".to_owned());
                            }
                        }
                    }
                    other => {
                        return Err(format!("Auth PostgreSQL código {other} não suportado diretamente."));
                    }
                }
            }
            b'E' => return Err(parse_pg_error(&payload)),
            b'Z' => break,
            _ => {}
        }
    }

    // Simple Query ('Q')
    let mut q_payload = sql.as_bytes().to_vec();
    q_payload.push(0);
    pg_write_msg(&mut stream, b'Q', &q_payload)?;

    let mut columns = Vec::new();
    let mut rows = Vec::new();
    let mut notice = String::new();

    loop {
        let (tag, payload) = pg_read_msg(&mut stream)?;
        match tag {
            b'T' => {
                columns = parse_pg_row_description(&payload);
            }
            b'D' => {
                if rows.len() < 2_000 {
                    rows.push(parse_pg_data_row(&payload));
                }
            }
            b'C' => {
                let tag_str = String::from_utf8_lossy(&payload)
                    .trim_end_matches('\0')
                    .to_owned();
                if !tag_str.is_empty() {
                    notice = tag_str;
                }
            }
            b'E' => return Err(parse_pg_error(&payload)),
            b'Z' => break,
            _ => {}
        }
    }
    let _ = pg_write_msg(&mut stream, b'X', &[]);

    if notice.is_empty() {
        notice = format!("{} linha(s) retornada(s).", rows.len());
    }
    Ok(QueryResult {
        columns,
        rows,
        elapsed_ms: 0,
        notice,
    })
}

fn pg_write_msg(stream: &mut TcpStream, tag: u8, payload: &[u8]) -> Result<(), String> {
    let len = (payload.len() + 4) as u32;
    let mut buf = Vec::with_capacity(5 + payload.len());
    buf.push(tag);
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(payload);
    stream
        .write_all(&buf)
        .and_then(|()| stream.flush())
        .map_err(|e| format!("Erro de escrita PostgreSQL: {e}"))
}

fn pg_read_msg(stream: &mut TcpStream) -> Result<(u8, Vec<u8>), String> {
    let mut head = [0u8; 5];
    stream
        .read_exact(&mut head)
        .map_err(|e| format!("Erro de leitura PostgreSQL: {e}"))?;
    let tag = head[0];
    let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]);
    if !(4..=16 * 1024 * 1024).contains(&len) {
        return Err("Tamanho de mensagem PostgreSQL inválido.".to_owned());
    }
    let mut payload = vec![0u8; (len - 4) as usize];
    if !payload.is_empty() {
        stream
            .read_exact(&mut payload)
            .map_err(|e| format!("Erro ao ler payload PostgreSQL: {e}"))?;
    }
    Ok((tag, payload))
}

fn parse_pg_error(payload: &[u8]) -> String {
    let mut msg = String::new();
    let mut i = 0;
    while i < payload.len() {
        let code = payload[i];
        if code == 0 {
            break;
        }
        i += 1;
        let start = i;
        while i < payload.len() && payload[i] != 0 {
            i += 1;
        }
        let val = String::from_utf8_lossy(&payload[start..i]);
        if code == b'M' {
            msg = val.into_owned();
        }
        i += 1;
    }
    if msg.is_empty() {
        "Erro retornado pelo PostgreSQL.".to_owned()
    } else {
        msg
    }
}

fn parse_pg_row_description(payload: &[u8]) -> Vec<String> {
    if payload.len() < 2 {
        return Vec::new();
    }
    let count = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    let mut cols = Vec::with_capacity(count);
    let mut i = 2usize;
    for _ in 0..count {
        let start = i;
        while i < payload.len() && payload[i] != 0 {
            i += 1;
        }
        cols.push(String::from_utf8_lossy(&payload[start..i]).into_owned());
        i += 1 + 18; // null terminator + 18 bytes field metadata
        if i > payload.len() {
            break;
        }
    }
    cols
}

fn parse_pg_data_row(payload: &[u8]) -> Vec<String> {
    if payload.len() < 2 {
        return Vec::new();
    }
    let count = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    let mut row = Vec::with_capacity(count);
    let mut i = 2usize;
    for _ in 0..count {
        if i + 4 > payload.len() {
            break;
        }
        let raw_len = i32::from_be_bytes([payload[i], payload[i + 1], payload[i + 2], payload[i + 3]]);
        i += 4;
        if raw_len < 0 {
            row.push("NULL".to_owned());
        } else {
            let n = raw_len as usize;
            if i + n > payload.len() {
                break;
            }
            row.push(String::from_utf8_lossy(&payload[i..i + n]).into_owned());
            i += n;
        }
    }
    row
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let h = Sha256::digest(key);
        k_block[..32].copy_from_slice(&h);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let mut out = [0u8; 32];
    out.copy_from_slice(&outer.finalize());
    out
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut salt_block = Vec::with_capacity(salt.len() + 4);
    salt_block.extend_from_slice(salt);
    salt_block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(password, &salt_block);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        for (o, b) in out.iter_mut().zip(u.iter()) {
            *o ^= *b;
        }
    }
    out
}

fn build_scram_client_final(
    password: &str,
    client_nonce: &str,
    client_first_bare: &str,
    server_first: &str,
) -> Result<(String, Vec<u8>), String> {
    let mut nonce = "";
    let mut salt_b64 = "";
    let mut iters: u32 = 4096;
    for part in server_first.split(',') {
        if let Some(v) = part.strip_prefix("r=") {
            nonce = v;
        } else if let Some(v) = part.strip_prefix("s=") {
            salt_b64 = v;
        } else if let Some(v) = part.strip_prefix("i=") {
            iters = v.parse().unwrap_or(4096);
        }
    }
    if !nonce.starts_with(client_nonce) {
        return Err("Nonce SCRAM-SHA-256 inválido.".to_owned());
    }
    let salt = STANDARD
        .decode(salt_b64)
        .map_err(|e| format!("Salt SCRAM inválido: {e}"))?;
    let salted_pw = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iters);
    let client_key = hmac_sha256(&salted_pw, b"Client Key");
    let stored_key = Sha256::digest(client_key);
    let client_final_no_proof = format!("c=biws,r={nonce}");
    let auth_msg = format!("{client_first_bare},{server_first},{client_final_no_proof}");
    let client_sig = hmac_sha256(&stored_key, auth_msg.as_bytes());
    let mut proof = [0u8; 32];
    for i in 0..32 {
        proof[i] = client_key[i] ^ client_sig[i];
    }
    let server_key = hmac_sha256(&salted_pw, b"Server Key");
    let server_sig = hmac_sha256(&server_key, auth_msg.as_bytes()).to_vec();
    let client_final = format!("{client_final_no_proof},p={}", STANDARD.encode(proof));
    Ok((client_final, server_sig))
}

fn execute_psql_cli(conn: &DbConnection, sql: &str) -> Result<QueryResult, String> {
    let port = if conn.port == 0 { 5432 } else { conn.port };
    let mut cmd = spawn_quiet("psql");
    cmd.args([
        "-h",
        &conn.host,
        "-p",
        &port.to_string(),
        "-U",
        &conn.username,
        "-d",
        &conn.database,
        "-A",
        "-F",
        "\t",
        "--pset=footer=off",
        "-c",
        sql,
    ]);
    if !conn.password.is_empty() {
        cmd.env("PGPASSWORD", &conn.password);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("psql não disponível: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(parse_tsv_output(&String::from_utf8_lossy(&out.stdout)))
}

// ---------------------------------------------------------------------------
// SQLite (sqlite3 CLI or Python stdlib sqlite3 — zero C build overhead)
// ---------------------------------------------------------------------------

fn execute_sqlite(conn: &DbConnection, sql: &str) -> Result<QueryResult, String> {
    let path = conn.sqlite_path.trim();
    if path.is_empty() {
        return Err("Informe o caminho do arquivo .db / .sqlite.".to_owned());
    }
    if let Ok(out) = spawn_quiet("sqlite3")
        .args(["-header", "-separator", "\t", path, sql])
        .output()
        && out.status.success()
    {
        return Ok(parse_tsv_output(&String::from_utf8_lossy(&out.stdout)));
    }
    // Fallback to Python stdlib sqlite3 (zero extra deps)
    let py_script = r"
import json, sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
cur = conn.cursor()
cur.execute(sys.argv[2])
if cur.description:
    cols = [d[0] for d in cur.description]
    rows = [[('NULL' if v is None else str(v)) for v in r] for r in cur.fetchmany(2000)]
    print(json.dumps({'columns': cols, 'rows': rows, 'notice': f'{len(rows)} linha(s)'}))
else:
    conn.commit()
    print(json.dumps({'columns': [], 'rows': [], 'notice': f'OK ({cur.rowcount} linha(s) afetada(s))'}))
";
    for py in ["python", "python3"] {
        if let Ok(out) = spawn_quiet(py).args(["-c", py_script, path, sql]).output() {
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
            }
            let raw = String::from_utf8_lossy(&out.stdout);
            let val: serde_json::Value = serde_json::from_str(raw.trim())
                .map_err(|e| format!("Resposta SQLite inválida: {e}"))?;
            let columns = val
                .get("columns")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                });
            let rows = val
                .get("rows")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(|r| {
                            r.as_array().map(|cells| {
                                cells
                                    .iter()
                                    .map(|c| c.as_str().unwrap_or("").to_owned())
                                    .collect()
                            })
                        })
                        .collect()
                });
            let notice = val
                .get("notice")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("OK")
                .to_owned();
            return Ok(QueryResult {
                columns,
                rows,
                elapsed_ms: 0,
                notice,
            });
        }
    }
    Err("Instale 'sqlite3' ou Python no PATH para consultar arquivos SQLite.".to_owned())
}

fn execute_mysql_cli(conn: &DbConnection, sql: &str) -> Result<QueryResult, String> {
    let port = if conn.port == 0 { 3306 } else { conn.port };
    let mut cmd = spawn_quiet("mysql");
    cmd.args([
        "-h",
        &conn.host,
        "-P",
        &port.to_string(),
        "-u",
        &conn.username,
        &conn.database,
        "-e",
        sql,
    ]);
    if !conn.password.is_empty() {
        cmd.env("MYSQL_PWD", &conn.password);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("CLI 'mysql' não encontrado no PATH: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(parse_tsv_output(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_tsv_output(raw: &str) -> QueryResult {
    let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            elapsed_ms: 0,
            notice: "Comando executado com sucesso.".to_owned(),
        };
    };
    let columns: Vec<String> = header_line.split('\t').map(str::to_owned).collect();
    let rows: Vec<Vec<String>> = lines
        .take(2_000)
        .map(|l| l.split('\t').map(str::to_owned).collect())
        .collect();
    let notice = format!("{} linha(s) retornada(s).", rows.len());
    QueryResult {
        columns,
        rows,
        elapsed_ms: 0,
        notice,
    }
}

// ---------------------------------------------------------------------------
// Pure-Rust Redis RESP2 Client (zero external crates)
// ---------------------------------------------------------------------------

fn execute_redis_resp(conn: &DbConnection, command: &str) -> Result<QueryResult, String> {
    let port = if conn.port == 0 { 6379 } else { conn.port };
    let mut stream = TcpStream::connect((conn.host.as_str(), port))
        .map_err(|e| format!("Falha ao conectar Redis em {}:{port}: {e}", conn.host))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|e| format!("Erro clone socket Redis: {e}"))?,
    );

    if !conn.password.is_empty() {
        send_resp_cmd(&mut stream, &["AUTH", &conn.password])?;
        let _ = read_resp_value(&mut reader)?;
    }

    let tokens: Vec<String> = split_command_tokens(command);
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    send_resp_cmd(&mut stream, &refs)?;
    let vals = read_resp_value(&mut reader)?;
    let rows: Vec<Vec<String>> = vals.into_iter().map(|v| vec![v]).collect();
    let notice = format!("Redis: {} item(ns).", rows.len());
    Ok(QueryResult {
        columns: vec!["valor".to_owned()],
        rows,
        elapsed_ms: 0,
        notice,
    })
}

fn send_resp_cmd(stream: &mut TcpStream, args: &[&str]) -> Result<(), String> {
    let mut frame = format!("*{}\r\n", args.len());
    for a in args {
        let _ = write!(frame, "${}\r\n{a}\r\n", a.len());
    }
    stream
        .write_all(frame.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|e| format!("Erro envio Redis: {e}"))
}

fn read_resp_value(reader: &mut BufReader<TcpStream>) -> Result<Vec<String>, String> {
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("Erro leitura Redis: {e}"))?;
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let Some(first) = trimmed.as_bytes().first().copied() else {
        return Err("Resposta vazia do Redis.".to_owned());
    };
    let rest = &trimmed[1..];
    match first {
        b'+' | b':' => Ok(vec![rest.to_owned()]),
        b'-' => Err(format!("Redis erro: {rest}")),
        b'$' => {
            let len: isize = rest.parse().unwrap_or(-1);
            if len < 0 {
                return Ok(vec!["(nil)".to_owned()]);
            }
            let mut buf = vec![0u8; len as usize];
            reader
                .read_exact(&mut buf)
                .map_err(|e| format!("Erro bulk Redis: {e}"))?;
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf);
            Ok(vec![String::from_utf8_lossy(&buf).into_owned()])
        }
        b'*' => {
            let count: isize = rest.parse().unwrap_or(0);
            if count <= 0 {
                return Ok(Vec::new());
            }
            let mut items = Vec::with_capacity((count as usize).min(2_000));
            for _ in 0..count.min(2_000) {
                items.extend(read_resp_value(reader)?);
            }
            Ok(items)
        }
        _ => Ok(vec![trimmed.to_owned()]),
    }
}

fn split_command_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match (quote, ch) {
            (None, '"' | '\'') => quote = Some(ch),
            (Some(q), c) if q == c => quote = None,
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            (_, c) => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
