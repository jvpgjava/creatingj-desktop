pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_owned();
    out = redact_prefixed(&out, "Bearer ");
    out = redact_prefixed(&out, "bearer ");
    out = redact_prefixed(&out, "sk-");
    out = redact_prefixed(&out, "ghp_");
    out = redact_prefixed(&out, "gho_");
    out = redact_kv(&out, "api_key=");
    out = redact_kv(&out, "API_KEY=");
    out = redact_kv(&out, "password=");
    out = redact_kv(&out, "secret=");
    out = redact_kv(&out, "token=");
    out
}

fn redact_prefixed(input: &str, prefix: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(prefix) {
        result.push_str(&rest[..pos]);
        let after = &rest[pos + prefix.len()..];
        let token_len = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}'))
            .unwrap_or(after.len());
        if token_len >= 8 {
            if prefix.ends_with(' ') {
                result.push_str(prefix);
            }
            result.push_str("[REDACTED]");
            rest = &after[token_len..];
        } else {
            result.push_str(prefix);
            rest = after;
        }
    }
    result.push_str(rest);
    result
}

fn redact_kv(input: &str, key_eq: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(key_eq) {
        result.push_str(&rest[..pos + key_eq.len()]);
        let after = &rest[pos + key_eq.len()..];
        let val_len = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';'))
            .unwrap_or(after.len());
        if val_len >= 6 {
            result.push_str("[REDACTED]");
            rest = &after[val_len..];
        } else {
            rest = after;
        }
    }
    result.push_str(rest);
    result
}
