use crate::{
    ApiRequest, AuthConfig, BodyKind, HttpClientError, HttpMethod, KeyValueItem,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

const MAX_SPEC_BYTES: u64 = 6 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct OpenApiImportResult {
    pub title: String,
    pub base_url: Option<String>,
    pub requests: Vec<ApiRequest>,
}

/// Fetches an `OpenAPI` / Swagger JSON or YAML specification from a live URL and imports it.
pub fn import_openapi_from_url(url: &str) -> Result<OpenApiImportResult, HttpClientError> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || (!trimmed.starts_with("http://") && !trimmed.starts_with("https://"))
    {
        return Err(HttpClientError::InvalidUrl(
            "Informe uma URL http:// ou https:// para o OpenAPI/Swagger.".to_owned(),
        ));
    }
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build();
    let agent: ureq::Agent = config.into();
    let resp = agent
        .get(trimmed)
        .header("Accept", "application/json, application/yaml, text/yaml, */*")
        .call()
        .map_err(|e| HttpClientError::Network(e.to_string()))?;
    let bytes = resp
        .into_body()
        .with_config()
        .limit(MAX_SPEC_BYTES)
        .read_to_vec()
        .map_err(|e| HttpClientError::Network(e.to_string()))?;
    let raw = String::from_utf8_lossy(&bytes);
    let mut imported = import_openapi_spec(&raw)?;
    if imported.base_url.is_none()
        && let Some(origin) = extract_origin(trimmed)
    {
        imported.base_url = Some(origin);
    }
    Ok(imported)
}

/// Imports an `OpenAPI` 3.x or Swagger 2.0 specification (JSON or YAML) into `ApiRequest`s.
pub fn import_openapi_spec(raw: &str) -> Result<OpenApiImportResult, HttpClientError> {
    let root: Value = serde_json::from_str(raw)
        .or_else(|_| parse_yaml_to_json(raw))
        .map_err(|e| HttpClientError::InvalidImport(format!("Spec OpenAPI/YAML inválida: {e}")))?;

    let paths = root
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            HttpClientError::InvalidImport(
                "Campo 'paths' ausente na especificação OpenAPI/Swagger.".to_owned(),
            )
        })?;

    let title = root
        .get("info")
        .and_then(|i| i.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("API Importada")
        .to_owned();

    let base_url = extract_openapi_base_url(&root);
    let has_bearer = detect_bearer_security(&root);
    let mut requests = Vec::new();

    for (path_str, path_item) in paths {
        let Some(path_obj) = path_item.as_object() else {
            continue;
        };
        let path_params = path_obj
            .get("parameters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        for (method_key, op_val) in path_obj {
            let Some(method) = HttpMethod::from_name(method_key) else {
                continue;
            };
            let Some(op) = op_val.as_object() else {
                continue;
            };
            let req = build_request_from_operation(
                &root,
                path_str,
                method,
                op,
                &path_params,
                base_url.is_some(),
                has_bearer,
                requests.len() + 1,
            );
            requests.push(req);
        }
    }

    if requests.is_empty() {
        return Err(HttpClientError::InvalidImport(
            "Nenhum endpoint HTTP encontrado em 'paths'.".to_owned(),
        ));
    }

    Ok(OpenApiImportResult {
        title,
        base_url,
        requests,
    })
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_request_from_operation(
    root: &Value,
    path_str: &str,
    method: HttpMethod,
    op: &Map<String, Value>,
    path_params: &[Value],
    has_base_url: bool,
    global_bearer: bool,
    seq: usize,
) -> ApiRequest {
    let summary = op
        .get("summary")
        .or_else(|| op.get("operationId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| format!("{} {path_str}", method.as_str()), str::to_owned);

    let folder = op
        .get("tags")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || {
                path_str
                    .trim_start_matches('/')
                    .split('/')
                    .next()
                    .unwrap_or("Geral")
                    .to_owned()
            },
            str::to_owned,
        );

    let normalized_path = convert_path_params_to_vars(path_str);
    let url = if has_base_url {
        format!("{{{{baseUrl}}}}{normalized_path}")
    } else {
        format!("http://localhost:8080{normalized_path}")
    };

    let mut query_params = Vec::new();
    let mut headers = Vec::new();
    let mut body_kind = BodyKind::None;
    let mut body_text = String::new();

    let mut all_params: Vec<&Value> = path_params.iter().collect();
    if let Some(op_params) = op.get("parameters").and_then(Value::as_array) {
        all_params.extend(op_params.iter());
    }

    for raw_param in all_params {
        let param = resolve_ref(root, raw_param, 0);
        let location = param.get("in").and_then(Value::as_str).unwrap_or("");
        let p_name = param.get("name").and_then(Value::as_str).unwrap_or("");
        if p_name.is_empty() && location != "body" {
            continue;
        }
        let example_val = param
            .get("example")
            .or_else(|| param.get("default"))
            .or_else(|| param.get("schema").and_then(|s| s.get("example").or_else(|| s.get("default"))))
            .map_or_default(value_to_inline_string);

        match location {
            "query" => query_params.push(KeyValueItem {
                enabled: param.get("required").and_then(Value::as_bool).unwrap_or(false),
                key: p_name.to_owned(),
                value: example_val,
            }),
            "header" => headers.push(KeyValueItem {
                enabled: true,
                key: p_name.to_owned(),
                value: example_val,
            }),
            "body" => {
                if let Some(schema) = param.get("schema") {
                    let sample = synthesize_example(root, schema, 0);
                    body_kind = BodyKind::Json;
                    body_text =
                        serde_json::to_string_pretty(&sample).unwrap_or_else(|_| "{}".to_owned());
                }
            }
            _ => {}
        }
    }

    if body_kind == BodyKind::None
        && let Some(req_body) = op.get("requestBody")
    {
        let resolved_rb = resolve_ref(root, req_body, 0);
        if let Some(content) = resolved_rb.get("content").and_then(Value::as_object)
            && let Some(json_mt) = content
                .get("application/json")
                .or_else(|| content.values().next())
        {
            let sample = json_mt
                .get("example")
                .cloned()
                .or_else(|| {
                    json_mt
                        .get("schema")
                        .map(|s| synthesize_example(root, s, 0))
                })
                .unwrap_or_else(|| json!({}));
            body_kind = BodyKind::Json;
            body_text =
                serde_json::to_string_pretty(&sample).unwrap_or_else(|_| "{}".to_owned());
        }
    }

    let op_requires_auth = op
        .get("security")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    let auth = if op_requires_auth || global_bearer {
        AuthConfig::Bearer {
            token: "{{token}}".to_owned(),
        }
    } else {
        AuthConfig::None
    };

    ApiRequest {
        name: summary,
        folder,
        seq,
        method,
        url,
        query_params,
        headers,
        body_kind,
        body_text,
        auth,
        ..ApiRequest::default()
    }
}

fn convert_path_params_to_vars(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    let mut chars = path.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' && chars.peek() != Some(&'{') {
            out.push_str("{{");
            for inner in chars.by_ref() {
                if inner == '}' {
                    out.push_str("}}");
                    break;
                }
                out.push(inner);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn extract_openapi_base_url(root: &Value) -> Option<String> {
    if let Some(servers) = root.get("servers").and_then(Value::as_array)
        && let Some(url) = servers
            .first()
            .and_then(|s| s.get("url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|u| !u.is_empty())
    {
        return Some(url.trim_end_matches('/').to_owned());
    }
    if let Some(host) = root.get("host").and_then(Value::as_str) {
        let scheme = root
            .get("schemes")
            .and_then(Value::as_array)
            .and_then(|s| s.first())
            .and_then(Value::as_str)
            .unwrap_or("https");
        let base_path = root.get("basePath").and_then(Value::as_str).unwrap_or("");
        return Some(format!(
            "{scheme}://{}{}",
            host.trim_end_matches('/'),
            base_path.trim_end_matches('/')
        ));
    }
    None
}

fn detect_bearer_security(root: &Value) -> bool {
    if let Some(schemes) = root
        .get("components")
        .and_then(|c| c.get("securitySchemes"))
        .and_then(Value::as_object)
    {
        for scheme in schemes.values() {
            if scheme
                .get("scheme")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("bearer"))
            {
                return true;
            }
        }
    }
    false
}

fn extract_origin(url: &str) -> Option<String> {
    let scheme_end = url.find("://")?;
    let rest = &url[scheme_end + 3..];
    let host_end = rest.find('/').unwrap_or(rest.len());
    Some(url[..scheme_end + 3 + host_end].to_owned())
}

fn resolve_ref<'a>(root: &'a Value, val: &'a Value, depth: usize) -> &'a Value {
    if depth >= 6 {
        return val;
    }
    if let Some(ref_str) = val.get("$ref").and_then(Value::as_str)
        && let Some(pointer) = ref_str.strip_prefix('#')
        && let Some(target) = root.pointer(pointer)
    {
        return resolve_ref(root, target, depth + 1);
    }
    val
}

fn synthesize_example(root: &Value, schema: &Value, depth: usize) -> Value {
    if depth >= 5 {
        return Value::Object(Map::new());
    }
    let resolved = resolve_ref(root, schema, 0);
    if let Some(ex) = resolved.get("example").or_else(|| resolved.get("default")) {
        return ex.clone();
    }
    if let Some(en) = resolved.get("enum").and_then(Value::as_array)
        && let Some(first) = en.first()
    {
        return first.clone();
    }
    let kind = resolved
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            if resolved.get("properties").is_some() {
                "object"
            } else {
                "string"
            }
        });
    match kind {
        "object" => {
            let mut obj = Map::new();
            if let Some(props) = resolved.get("properties").and_then(Value::as_object) {
                for (k, v) in props {
                    obj.insert(k.clone(), synthesize_example(root, v, depth + 1));
                }
            }
            Value::Object(obj)
        }
        "array" => {
            let item = resolved
                .get("items")
                .map_or(Value::String("item".to_owned()), |i| {
                    synthesize_example(root, i, depth + 1)
                });
            Value::Array(vec![item])
        }
        "integer" => json!(0),
        "number" => json!(0.0),
        "boolean" => json!(true),
        _ => {
            let fmt = resolved.get("format").and_then(Value::as_str).unwrap_or("");
            match fmt {
                "email" => json!("user@example.com"),
                "uuid" => json!("{{$uuid}}"),
                "date-time" => json!("{{$isoTimestamp}}"),
                _ => json!("string"),
            }
        }
    }
}

fn value_to_inline_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Exports a `CreatingJ` collection as a Postman Collection v2.1 JSON document.
pub fn export_postman_collection(collection_name: &str, requests: &[ApiRequest]) -> String {
    let mut by_folder: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for req in requests {
        let headers: Vec<Value> = req
            .headers
            .iter()
            .map(|h| {
                json!({
                    "key": h.key,
                    "value": h.value,
                    "disabled": !h.enabled
                })
            })
            .collect();
        let query: Vec<Value> = req
            .query_params
            .iter()
            .map(|q| {
                json!({
                    "key": q.key,
                    "value": q.value,
                    "disabled": !q.enabled
                })
            })
            .collect();
        let mut req_obj = json!({
            "method": req.method.as_str(),
            "header": headers,
            "url": {
                "raw": req.url,
                "query": query
            }
        });
        if matches!(req.body_kind, BodyKind::Json | BodyKind::Text) && !req.body_text.is_empty() {
            req_obj["body"] = json!({
                "mode": "raw",
                "raw": req.body_text
            });
        } else if req.body_kind == BodyKind::FormUrlEncoded {
            let fields: Vec<Value> = req
                .form_fields
                .iter()
                .map(|f| json!({"key": f.key, "value": f.value, "disabled": !f.enabled}))
                .collect();
            req_obj["body"] = json!({
                "mode": "urlencoded",
                "urlencoded": fields
            });
        } else if req.body_kind == BodyKind::GraphQl {
            req_obj["body"] = json!({
                "mode": "graphql",
                "graphql": {
                    "query": req.body_text,
                    "variables": req.graphql_variables
                }
            });
        }
        let item = json!({
            "name": req.name,
            "request": req_obj
        });
        by_folder.entry(req.folder.clone()).or_default().push(item);
    }

    let mut top_items = Vec::new();
    for (folder, mut items) in by_folder {
        if folder.is_empty() {
            top_items.append(&mut items);
        } else {
            top_items.push(json!({
                "name": folder,
                "item": items
            }));
        }
    }

    let doc = json!({
        "info": {
            "name": collection_name,
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
        },
        "item": top_items
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_owned())
}

/// Exports a `CreatingJ` collection as an `OpenAPI` 3.0.3 JSON specification.
pub fn export_openapi_spec(title: &str, requests: &[ApiRequest]) -> String {
    let mut paths = Map::new();
    for req in requests {
        let raw_path = extract_path_for_openapi(&req.url);
        let entry = paths
            .entry(raw_path)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(path_obj) = entry.as_object_mut() {
            let params: Vec<Value> = req
                .query_params
                .iter()
                .filter(|q| !q.key.trim().is_empty())
                .map(|q| {
                    json!({
                        "name": q.key,
                        "in": "query",
                        "required": q.enabled,
                        "schema": { "type": "string", "example": q.value }
                    })
                })
                .collect();
            let mut op = json!({
                "summary": req.name,
                "tags": if req.folder.is_empty() { vec!["Geral"] } else { vec![req.folder.as_str()] },
                "parameters": params,
                "responses": {
                    "200": { "description": "OK" }
                }
            });
            if req.body_kind == BodyKind::Json && !req.body_text.trim().is_empty() {
                let example: Value =
                    serde_json::from_str(&req.body_text).unwrap_or_else(|_| json!({}));
                op["requestBody"] = json!({
                    "content": {
                        "application/json": {
                            "example": example
                        }
                    }
                });
            }
            path_obj.insert(req.method.bru_block_name().to_owned(), op);
        }
    }

    let doc = json!({
        "openapi": "3.0.3",
        "info": {
            "title": title,
            "version": "1.0.0"
        },
        "paths": Value::Object(paths)
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_owned())
}

fn extract_path_for_openapi(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    let stripped = if let Some(idx) = without_query.find("://") {
        let rest = &without_query[idx + 3..];
        rest.find('/').map_or("/", |slash| &rest[slash..])
    } else if let Some(rest) = without_query.strip_prefix("{{baseUrl}}") {
        if rest.is_empty() { "/" } else { rest }
    } else if without_query.starts_with('/') {
        without_query
    } else {
        "/"
    };
    stripped.replace("{{", "{").replace("}}", "}")
}

// ---------------------------------------------------------------------------
// Ultra-lightweight pure-Rust YAML -> serde_json::Value parser (zero extra crates)
// ---------------------------------------------------------------------------

struct YamlLine<'a> {
    indent: usize,
    text: &'a str,
}

/// Parses a subset of YAML (sufficient for `OpenAPI` 3.x / Swagger 2.0 specs) into `serde_json::Value`.
pub fn parse_yaml_to_json(raw: &str) -> Result<Value, String> {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let stripped = strip_yaml_comment(line);
        let trimmed = stripped.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = stripped.bytes().take_while(|b| *b == b' ').count();
        lines.push(YamlLine {
            indent,
            text: trimmed,
        });
    }
    if lines.is_empty() {
        return Err("Documento YAML vazio.".to_owned());
    }
    let mut idx = 0usize;
    let base_indent = lines[0].indent;
    Ok(parse_yaml_node(&lines, &mut idx, base_indent))
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'#' if !in_single && !in_double && (i == 0 || bytes[i - 1].is_ascii_whitespace()) => {
                return &line[..i];
            }
            _ => {}
        }
    }
    line
}

fn parse_yaml_node(lines: &[YamlLine<'_>], idx: &mut usize, min_indent: usize) -> Value {
    if *idx >= lines.len() {
        return Value::Null;
    }
    if lines[*idx].text == "-" || lines[*idx].text.starts_with("- ") {
        parse_yaml_seq(lines, idx, min_indent)
    } else {
        parse_yaml_map(lines, idx, min_indent)
    }
}

fn parse_yaml_seq(lines: &[YamlLine<'_>], idx: &mut usize, seq_indent: usize) -> Value {
    let mut arr = Vec::new();
    while *idx < lines.len() {
        let line = &lines[*idx];
        if line.indent < seq_indent {
            break;
        }
        if line.indent > seq_indent {
            *idx += 1;
            continue;
        }
        let Some(rest) = line
            .text
            .strip_prefix("- ")
            .or_else(|| (line.text == "-").then_some(""))
        else {
            break;
        };
        let rest_trimmed = rest.trim();
        *idx += 1;
        if rest_trimmed.is_empty() {
            if *idx < lines.len() && lines[*idx].indent > seq_indent {
                let child_indent = lines[*idx].indent;
                arr.push(parse_yaml_node(lines, idx, child_indent));
            } else {
                arr.push(Value::Null);
            }
        } else if let Some((k, v)) = split_yaml_key_val(rest_trimmed) {
            let mut obj = Map::new();
            let first_val = if v.is_empty() {
                if *idx < lines.len() && lines[*idx].indent > seq_indent + 2 {
                    let ci = lines[*idx].indent;
                    parse_yaml_node(lines, idx, ci)
                } else {
                    Value::Null
                }
            } else {
                parse_yaml_scalar(v)
            };
            obj.insert(unquote_yaml(k), first_val);
            if *idx < lines.len() && lines[*idx].indent > seq_indent {
                let child_indent = lines[*idx].indent;
                if let Value::Object(more) = parse_yaml_map(lines, idx, child_indent) {
                    for (mk, mv) in more {
                        obj.insert(mk, mv);
                    }
                }
            }
            arr.push(Value::Object(obj));
        } else {
            arr.push(parse_yaml_scalar(rest_trimmed));
        }
    }
    Value::Array(arr)
}

fn parse_yaml_map(lines: &[YamlLine<'_>], idx: &mut usize, map_indent: usize) -> Value {
    let mut obj = Map::new();
    while *idx < lines.len() {
        let line = &lines[*idx];
        if line.indent < map_indent {
            break;
        }
        if line.indent > map_indent || line.text == "-" || line.text.starts_with("- ") {
            break;
        }
        let Some((key, val_part)) = split_yaml_key_val(line.text) else {
            *idx += 1;
            continue;
        };
        *idx += 1;
        let value = if val_part.is_empty() || val_part == "|" || val_part == ">" {
            if *idx < lines.len() && lines[*idx].indent > map_indent {
                let child_indent = lines[*idx].indent;
                if val_part == "|" || val_part == ">" {
                    let mut block = Vec::new();
                    while *idx < lines.len() && lines[*idx].indent >= child_indent {
                        block.push(lines[*idx].text);
                        *idx += 1;
                    }
                    Value::String(block.join(if val_part == "|" { "\n" } else { " " }))
                } else {
                    parse_yaml_node(lines, idx, child_indent)
                }
            } else {
                Value::Null
            }
        } else {
            parse_yaml_scalar(val_part)
        };
        obj.insert(unquote_yaml(key), value);
    }
    Value::Object(obj)
}

fn split_yaml_key_val(text: &str) -> Option<(&str, &str)> {
    let mut in_single = false;
    let mut in_double = false;
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b':' if !in_single
                && !in_double
                && (i + 1 == bytes.len() || bytes[i + 1].is_ascii_whitespace()) =>
            {
                return Some((text[..i].trim(), text[i + 1..].trim()));
            }
            _ => {}
        }
    }
    None
}

fn parse_yaml_scalar(raw: &str) -> Value {
    let s = raw.trim();
    if s == "null" || s == "~" {
        return Value::Null;
    }
    if s == "true" {
        return Value::Bool(true);
    }
    if s == "false" {
        return Value::Bool(false);
    }
    if (s.starts_with('[') && s.ends_with(']')) || (s.starts_with('{') && s.ends_with('}')) {
        if let Ok(v) = serde_json::from_str::<Value>(s) {
            return v;
        }
        if let Some(inner) = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            let items: Vec<Value> = inner
                .split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(parse_yaml_scalar)
                .collect();
            return Value::Array(items);
        }
    }
    if !s.starts_with('"') && !s.starts_with('\'') {
        if let Ok(i) = s.parse::<i64>() {
            return json!(i);
        }
        if let Ok(f) = s.parse::<f64>() {
            return json!(f);
        }
    }
    Value::String(unquote_yaml(s))
}

fn unquote_yaml(s: &str) -> String {
    let t = s.trim();
    t.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(t)
        .to_owned()
}
