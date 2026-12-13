use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct JwtDecodeResult {
    pub header_pretty: String,
    pub payload_pretty: String,
    pub status_summary: String,
    pub is_expired: bool,
}

/// Decodes a JWT (`header.payload.signature`) completely offline without leaking secrets.
pub fn decode_jwt(raw: &str) -> Result<JwtDecodeResult, String> {
    let cleaned = raw
        .trim()
        .strip_prefix("Bearer ")
        .or_else(|| raw.trim().strip_prefix("bearer "))
        .unwrap_or_else(|| raw.trim());
    let parts: Vec<&str> = cleaned.split('.').collect();
    if parts.len() < 2 {
        return Err("JWT inválido: esperado formato header.payload.signature".to_owned());
    }
    let hdr_bytes = decode_b64_url_flex(parts[0])?;
    let pay_bytes = decode_b64_url_flex(parts[1])?;
    let hdr_json: Value =
        serde_json::from_slice(&hdr_bytes).map_err(|e| format!("Header JWT inválido: {e}"))?;
    let pay_json: Value =
        serde_json::from_slice(&pay_bytes).map_err(|e| format!("Payload JWT inválido: {e}"))?;

    let now = unix_now_secs().cast_signed();
    let (status_summary, is_expired) = if let Some(exp) = pay_json.get("exp").and_then(Value::as_i64)
    {
        let diff = exp - now;
        if diff < 0 {
            let mins = (-diff) / 60;
            (format!("EXPIRADO há {mins} min ({})", format_unix_iso(exp.unsigned_abs())), true)
        } else {
            let mins = diff / 60;
            (format!("Válido — expira em {mins} min ({})", format_unix_iso(exp.unsigned_abs())), false)
        }
    } else {
        ("Sem claim 'exp' definida.".to_owned(), false)
    };

    Ok(JwtDecodeResult {
        header_pretty: serde_json::to_string_pretty(&hdr_json).unwrap_or_default(),
        payload_pretty: serde_json::to_string_pretty(&pay_json).unwrap_or_default(),
        status_summary,
        is_expired,
    })
}

fn decode_b64_url_flex(part: &str) -> Result<Vec<u8>, String> {
    let trimmed = part.trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(trimmed)
        .map_err(|e| format!("Base64URL inválido: {e}"))
}

#[derive(Debug, Clone)]
pub struct RegexMatchInfo {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub groups: Vec<String>,
}

/// Evaluates a Rust `Regex` against input text and returns all matches & capture groups.
pub fn test_regex(pattern: &str, input: &str) -> Result<Vec<RegexMatchInfo>, String> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let re = Regex::new(pattern).map_err(|e| format!("Regex inválida: {e}"))?;
    let mut out = Vec::new();
    for caps in re.captures_iter(input).take(200) {
        if let Some(m) = caps.get(0) {
            let groups: Vec<String> = caps
                .iter()
                .skip(1)
                .map(|g| g.map_or_else(|| "<vazio>".to_owned(), |x| x.as_str().to_owned()))
                .collect();
            out.push(RegexMatchInfo {
                start: m.start(),
                end: m.end(),
                text: m.as_str().to_owned(),
                groups,
            });
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreeDiffKind {
    Same,
    Removed,
    Added,
}

#[derive(Debug, Clone)]
pub struct FreeDiffRow {
    pub kind: FreeDiffKind,
    pub line_no: usize,
    pub text: String,
}

/// Computes a clean line-based diff between two free-form texts or JSON payloads.
pub fn compute_free_diff(left: &str, right: &str, normalize_json: bool) -> Vec<FreeDiffRow> {
    let l_norm = if normalize_json {
        serde_json::from_str::<Value>(left)
            .and_then(|v| serde_json::to_string_pretty(&v))
            .unwrap_or_else(|_| left.to_owned())
    } else {
        left.to_owned()
    };
    let r_norm = if normalize_json {
        serde_json::from_str::<Value>(right)
            .and_then(|v| serde_json::to_string_pretty(&v))
            .unwrap_or_else(|_| right.to_owned())
    } else {
        right.to_owned()
    };

    let a: Vec<&str> = l_norm.lines().collect();
    let b: Vec<&str> = r_norm.lines().collect();
    let max_len = a.len().max(b.len());
    let mut rows = Vec::with_capacity(max_len);
    for i in 0..max_len {
        match (a.get(i), b.get(i)) {
            (Some(la), Some(lb)) if la == lb => rows.push(FreeDiffRow {
                kind: FreeDiffKind::Same,
                line_no: i + 1,
                text: (*la).to_owned(),
            }),
            (Some(la), Some(lb)) => {
                rows.push(FreeDiffRow {
                    kind: FreeDiffKind::Removed,
                    line_no: i + 1,
                    text: (*la).to_owned(),
                });
                rows.push(FreeDiffRow {
                    kind: FreeDiffKind::Added,
                    line_no: i + 1,
                    text: (*lb).to_owned(),
                });
            }
            (Some(la), None) => rows.push(FreeDiffRow {
                kind: FreeDiffKind::Removed,
                line_no: i + 1,
                text: (*la).to_owned(),
            }),
            (None, Some(lb)) => rows.push(FreeDiffRow {
                kind: FreeDiffKind::Added,
                line_no: i + 1,
                text: (*lb).to_owned(),
            }),
            (None, None) => {}
        }
    }
    rows
}

pub fn base64_encode(input: &str) -> String {
    STANDARD.encode(input.as_bytes())
}

pub fn base64_decode(input: &str) -> Result<String, String> {
    let bytes = STANDARD
        .decode(input.trim())
        .map_err(|e| format!("Base64 inválido: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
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

pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

pub fn new_uuid_v4() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15]
    )
}

pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn format_unix_iso(secs: u64) -> String {
    let days = (secs / 86_400).cast_signed();
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Explains a standard 5-field cron expression in Portuguese.
pub fn explain_cron(expr: &str) -> String {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return "Formato esperado: 5 campos (minuto hora dia-do-mês mês dia-da-semana), ex: */5 * * * *".to_owned();
    }
    let (min, hour, dom, mon, dow) = (fields[0], fields[1], fields[2], fields[3], fields[4]);
    let minute_desc = if min == "*" {
        "a cada minuto".to_owned()
    } else if let Some(step) = min.strip_prefix("*/") {
        format!("a cada {step} minuto(s)")
    } else {
        format!("no minuto {min}")
    };
    let hour_desc = if hour == "*" {
        "de todas as horas".to_owned()
    } else if let Some(step) = hour.strip_prefix("*/") {
        format!("a cada {step} hora(s)")
    } else {
        format!("às {hour}h")
    };
    let day_of_month_desc = if dom == "*" {
        String::new()
    } else {
        format!(", no dia {dom} do mês")
    };
    let month_desc = if mon == "*" {
        String::new()
    } else {
        format!(", no mês {mon}")
    };
    let weekday_desc = match dow {
        "*" => String::new(),
        "1-5" => ", de segunda a sexta".to_owned(),
        "0" | "7" => ", aos domingos".to_owned(),
        "6" => ", aos sábados".to_owned(),
        other => format!(", dia(s) da semana {other}"),
    };
    format!("Executa {minute_desc} {hour_desc}{day_of_month_desc}{month_desc}{weekday_desc}.")
}
