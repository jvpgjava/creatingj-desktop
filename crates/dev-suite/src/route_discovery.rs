use creatingj_http_client::{ApiRequest, BodyKind, BruAssertion, HttpMethod, KeyValueItem};
use regex::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DiscoveredRoute {
    pub method: HttpMethod,
    pub path: String,
    pub framework: String,
    pub folder: String,
    pub name: String,
    pub source_file: PathBuf,
    pub rel_path: String,
    pub line: usize,
}

impl DiscoveredRoute {
    /// Converts a discovered code route into a ready-to-send `CreatingJ` `ApiRequest`.
    pub fn to_api_request(&self, seq: usize) -> ApiRequest {
        let normalized = normalize_path_params(&self.path);
        let url = format!("{{{{baseUrl}}}}{normalized}");
        let needs_body = matches!(
            self.method,
            HttpMethod::Post | HttpMethod::Put | HttpMethod::Patch
        );
        ApiRequest {
            name: self.name.clone(),
            folder: self.folder.clone(),
            seq,
            method: self.method,
            url,
            headers: vec![KeyValueItem {
                enabled: true,
                key: "Accept".to_owned(),
                value: "application/json".to_owned(),
            }],
            body_kind: if needs_body {
                BodyKind::Json
            } else {
                BodyKind::None
            },
            body_text: if needs_body {
                "{\n  \n}".to_owned()
            } else {
                String::new()
            },
            assertions: vec![BruAssertion {
                expr: "res.status".to_owned(),
                expectation: "lt 400".to_owned(),
            }],
            ..ApiRequest::default()
        }
    }
}

struct RouteMatchers {
    // Java / Kotlin (Spring Boot, JAX-RS, Quarkus, Micronaut)
    spring_class_prefix: Regex,
    spring_shorthand: Regex,
    spring_req_mapping: Regex,
    jaxrs_method: Regex,
    jaxrs_path: Regex,
    // Python (FastAPI, Flask, Django, DRF)
    py_decorator: Regex,
    py_route_methods: Regex,
    py_router_prefix: Regex,
    django_path: Regex,
    drf_register: Regex,
    // JS / TS (Express, Fastify, Hono, Koa, NestJS)
    js_router: Regex,
    nest_controller: Regex,
    nest_method: Regex,
    next_export_fn: Regex,
    // Rust (Axum, Actix-Web, Rocket)
    axum_route: Regex,
    rust_attr_route: Regex,
    // Go (Gin, Echo, Fiber, Chi, net/http)
    go_framework: Regex,
    go_handle_func: Regex,
    go_group: Regex,
    // C# / ASP.NET Core
    aspnet_class_route: Regex,
    aspnet_attr: Regex,
    aspnet_minimal: Regex,
    // PHP (Laravel, Symfony)
    laravel_route: Regex,
    laravel_resource: Regex,
    symfony_route: Regex,
    // Ruby (Rails, Sinatra) & Elixir (Phoenix)
    ruby_elixir_route: Regex,
    rails_resources: Regex,
}

impl RouteMatchers {
    fn compile() -> Self {
        Self {
            spring_class_prefix: Regex::new(
                r#"@(?:RequestMapping|Path|Controller)\s*\(\s*(?:(?:value|path)\s*=\s*)?["']([^"']+)["']"#,
            )
            .expect("regex"),
            spring_shorthand: Regex::new(
                r#"@(Get|Post|Put|Patch|Delete)Mapping(?:\s*\(\s*(?:(?:value|path)\s*=\s*)?(?:\{\s*)?["']([^"']*)["'])?"#,
            )
            .expect("regex"),
            spring_req_mapping: Regex::new(
                r#"@RequestMapping\s*\([^)]*(?:value|path)\s*=\s*["']([^"']+)["'][^)]*RequestMethod\.(GET|POST|PUT|PATCH|DELETE)"#,
            )
            .expect("regex"),
            jaxrs_method: Regex::new(r"@(GET|POST|PUT|PATCH|DELETE)\b").expect("regex"),
            jaxrs_path: Regex::new(r#"@Path\s*\(\s*["']([^"']+)["']\s*\)"#).expect("regex"),
            py_decorator: Regex::new(
                r#"@\w+\.(get|post|put|patch|delete|head|options)\s*\(\s*["']([^"']+)["']"#,
            )
            .expect("regex"),
            py_route_methods: Regex::new(
                r#"@\w+\.route\s*\(\s*["']([^"']+)["'](?:[^)]*methods\s*=\s*\[([^\]]+)\])?"#,
            )
            .expect("regex"),
            py_router_prefix: Regex::new(
                r#"APIRouter\s*\([^)]*prefix\s*=\s*["']([^"']+)["']"#,
            )
            .expect("regex"),
            django_path: Regex::new(r#"\b(?:re_)?path\s*\(\s*r?["']([^"']+)["']"#)
                .expect("regex"),
            drf_register: Regex::new(r#"\.register\s*\(\s*r?["']([^"']+)["']"#).expect("regex"),
            js_router: Regex::new(
                r#"\b(?:app|router|server|fastify|api|hono|v1|routes)\.(get|post|put|patch|delete|head|options)\s*\(\s*[`"']([^`"']+)[`"']"#,
            )
            .expect("regex"),
            nest_controller: Regex::new(r#"@Controller\s*\(\s*["']([^"']*)["']\s*\)"#)
                .expect("regex"),
            nest_method: Regex::new(
                r#"@(Get|Post|Put|Patch|Delete|Head|Options)\s*\(\s*(?:["']([^"']*)["'])?\s*\)"#,
            )
            .expect("regex"),
            next_export_fn: Regex::new(
                r"\bexport\s+(?:async\s+)?(?:function|const)\s+(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\b",
            )
            .expect("regex"),
            axum_route: Regex::new(r#"\.route\s*\(\s*"([^"]+)"\s*,\s*([^\n;]+)"#).expect("regex"),
            rust_attr_route: Regex::new(
                r#"#\[(?:[a-zA-Z0-9_]+::)?(get|post|put|patch|delete|head|options)\s*\(\s*"([^"]+)"#,
            )
            .expect("regex"),
            go_framework: Regex::new(
                r#"\.\s*(GET|POST|PUT|PATCH|DELETE|Get|Post|Put|Patch|Delete)\s*\(\s*"([^"]+)""#,
            )
            .expect("regex"),
            go_handle_func: Regex::new(
                r#"HandleFunc\s*\(\s*"(?:(GET|POST|PUT|PATCH|DELETE)\s+)?([^"]+)""#,
            )
            .expect("regex"),
            go_group: Regex::new(r#"\.Group\s*\(\s*"([^"]+)""#).expect("regex"),
            aspnet_class_route: Regex::new(r#"\[Route\s*\(\s*"([^"]+)"\s*\)\]"#).expect("regex"),
            aspnet_attr: Regex::new(
                r#"\[Http(Get|Post|Put|Patch|Delete)(?:\s*\(\s*"([^"]*)"\s*\))?\]"#,
            )
            .expect("regex"),
            aspnet_minimal: Regex::new(
                r#"\.Map(Get|Post|Put|Patch|Delete)\s*\(\s*"([^"]+)""#,
            )
            .expect("regex"),
            laravel_route: Regex::new(
                r#"Route::(get|post|put|patch|delete|options)\s*\(\s*['"]([^'"]+)['"]"#,
            )
            .expect("regex"),
            laravel_resource: Regex::new(
                r#"Route::(?:api)?[Rr]esource\s*\(\s*['"]([^'"]+)['"]"#,
            )
            .expect("regex"),
            symfony_route: Regex::new(
                r#"#\[Route\s*\(\s*['"]([^'"]+)['"](?:[^\]]*methods:\s*\[([^\]]+)\])?"#,
            )
            .expect("regex"),
            ruby_elixir_route: Regex::new(
                r#"^\s*(get|post|put|patch|delete)\s+['"]([^'"]+)['"]"#,
            )
            .expect("regex"),
            rails_resources: Regex::new(r#"^\s*resources\s+(?::(\w+)|"([^"]+)")"#)
                .expect("regex"),
        }
    }
}

/// Scans a workspace across all major backend languages & frameworks and discovers HTTP endpoints.
pub fn discover_code_routes(root: &Path) -> Vec<DiscoveredRoute> {
    let m = RouteMatchers::compile();
    let mut routes = Vec::new();
    let mut visited = 0usize;
    scan_routes_dir(root, root, &m, &mut routes, &mut visited, 0);

    // Deduplicate by (method, normalized_path)
    let mut seen = BTreeSet::new();
    routes.retain(|r| {
        let key = (
            r.method.as_str().to_owned(),
            normalize_path_params(&r.path),
        );
        seen.insert(key)
    });
    routes.sort_by(|a, b| {
        a.folder
            .cmp(&b.folder)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.method.as_str().cmp(b.method.as_str()))
    });
    routes
}

fn scan_routes_dir(
    root: &Path,
    dir: &Path,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
    visited: &mut usize,
    depth: usize,
) {
    if depth > 8 || *visited > 4_000 || out.len() >= 600 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        *visited += 1;
        if *visited > 4_000 || out.len() >= 600 {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                ".git"
                    | "target"
                    | "node_modules"
                    | "dist"
                    | "build"
                    | ".venv"
                    | "venv"
                    | "__pycache__"
                    | ".next"
                    | ".nuxt"
                    | "vendor"
                    | "bin"
                    | "obj"
                    | "out"
                    | "migrations"
            ) {
                continue;
            }
            scan_routes_dir(root, &path, m, out, visited, depth + 1);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "java" | "kt" | "py" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "rs" | "go" | "cs"
                | "php" | "rb" | "ex" | "exs" | "dart"
        ) {
            continue;
        }
        // Skip test files so mock/test routes don't pollute real collections
        let lower_name = name.to_ascii_lowercase();
        if lower_name.contains(".test.")
            || lower_name.contains(".spec.")
            || lower_name.ends_with("_test.go")
            || lower_name.ends_with("test.java")
            || lower_name.starts_with("test_")
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > 256 * 1024 {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        extract_routes_from_file(&ext, &path, &rel, &raw, m, out);
    }
}

#[allow(clippy::too_many_lines)]
fn extract_routes_from_file(
    ext: &str,
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    match ext {
        "java" | "kt" => extract_jvm_routes(path, rel, raw, m, out),
        "py" => extract_python_routes(path, rel, raw, m, out),
        "ts" | "tsx" | "js" | "jsx" | "mjs" => extract_js_ts_routes(path, rel, raw, m, out),
        "rs" => extract_rust_routes(path, rel, raw, m, out),
        "go" => extract_go_routes(path, rel, raw, m, out),
        "cs" => extract_csharp_routes(path, rel, raw, m, out),
        "php" => extract_php_routes(path, rel, raw, m, out),
        "rb" | "ex" | "exs" => extract_ruby_elixir_routes(ext, path, rel, raw, m, out),
        "dart" => extract_dart_routes(path, rel, raw, m, out),
        _ => {}
    }
}

fn push_route(
    out: &mut Vec<DiscoveredRoute>,
    method: HttpMethod,
    raw_path: &str,
    framework: &str,
    path: &Path,
    rel: &str,
    line: usize,
) {
    let clean = join_paths("", raw_path);
    if clean.is_empty() || clean.len() > 200 || clean.contains(' ') {
        return;
    }
    let folder = derive_folder(&clean, rel);
    let name = format!("{} {clean}", method.as_str());
    out.push(DiscoveredRoute {
        method,
        path: clean,
        framework: framework.to_owned(),
        folder,
        name,
        source_file: path.to_path_buf(),
        rel_path: rel.to_owned(),
        line,
    });
}

fn extract_jvm_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    let mut class_prefix = String::new();
    let mut seen_class = false;
    let mut pending_jaxrs_method: Option<(HttpMethod, usize)> = None;

    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if !seen_class
            && let Some(cap) = m.spring_class_prefix.captures(trimmed)
        {
            cap[1].clone_into(&mut class_prefix);
        }
        if trimmed.contains("class ") || trimmed.contains("interface ") {
            seen_class = true;
        }
        if let Some(cap) = m.spring_shorthand.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let sub = cap.get(2).map_or("", |g| g.as_str());
            let full = join_paths(&class_prefix, sub);
            push_route(out, method, &full, "Spring Boot", path, rel, lno);
            continue;
        }
        if let Some(cap) = m.spring_req_mapping.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[2])
        {
            let full = join_paths(&class_prefix, &cap[1]);
            push_route(out, method, &full, "Spring Boot", path, rel, lno);
            continue;
        }
        if let Some(cap) = m.jaxrs_method.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            pending_jaxrs_method = Some((method, lno));
        }
        if seen_class
            && let Some(cap) = m.jaxrs_path.captures(trimmed)
            && let Some((method, mlno)) = pending_jaxrs_method.take()
        {
            let full = join_paths(&class_prefix, &cap[1]);
            push_route(out, method, &full, "JAX-RS / Quarkus", path, rel, mlno);
        } else if seen_class
            && (trimmed.contains('(') && trimmed.contains(')'))
            && !trimmed.starts_with('@')
            && let Some((method, mlno)) = pending_jaxrs_method.take()
            && !class_prefix.is_empty()
        {
            push_route(out, method, &class_prefix, "JAX-RS / Quarkus", path, rel, mlno);
        }
    }
}

fn extract_python_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    let prefix = m
        .py_router_prefix
        .captures(raw)
        .map_or_else(String::new, |c| c[1].to_owned());
    let is_urls_py = rel.ends_with("urls.py");

    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(cap) = m.py_decorator.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let full = join_paths(&prefix, &cap[2]);
            let fw = if raw.contains("fastapi") || raw.contains("APIRouter") {
                "FastAPI"
            } else {
                "Flask / Python"
            };
            push_route(out, method, &full, fw, path, rel, lno);
            continue;
        }
        if let Some(cap) = m.py_route_methods.captures(trimmed) {
            let full = join_paths(&prefix, &cap[1]);
            let methods = cap
                .get(2)
                .map_or_else(|| vec![HttpMethod::Get], |g| parse_method_list(g.as_str()));
            for method in methods {
                push_route(out, method, &full, "Flask", path, rel, lno);
            }
            continue;
        }
        if let Some(cap) = m.drf_register.captures(trimmed) {
            let base = cap[1].trim_matches('^').trim_matches('$');
            let base_p = join_paths("", base);
            let item_p = join_paths(&base_p, "{id}");
            for (method, p) in [
                (HttpMethod::Get, base_p.as_str()),
                (HttpMethod::Post, base_p.as_str()),
                (HttpMethod::Get, item_p.as_str()),
                (HttpMethod::Put, item_p.as_str()),
                (HttpMethod::Delete, item_p.as_str()),
            ] {
                push_route(out, method, p, "Django DRF", path, rel, lno);
            }
            continue;
        }
        if is_urls_py
            && !trimmed.contains("include(")
            && let Some(cap) = m.django_path.captures(trimmed)
        {
            let cleaned = cap[1]
                .trim_start_matches('^')
                .trim_end_matches('$')
                .replace("?P<", "<");
            if !cleaned.is_empty() && cleaned != "admin/" {
                push_route(out, HttpMethod::Get, &cleaned, "Django", path, rel, lno);
            }
        }
    }
}

fn extract_js_ts_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    // 1. File-based routers (Next.js App Router, Pages API, SvelteKit, Nuxt)
    if let Some(api_path) = detect_file_based_js_route(rel) {
        let mut found_exported = false;
        for (idx, line) in raw.lines().enumerate() {
            if let Some(cap) = m.next_export_fn.captures(line)
                && let Some(method) = HttpMethod::from_name(&cap[1])
            {
                found_exported = true;
                let fw = if rel.contains("+server.") {
                    "SvelteKit"
                } else {
                    "Next.js"
                };
                push_route(out, method, &api_path, fw, path, rel, idx + 1);
            }
        }
        if !found_exported {
            let method = infer_nuxt_filename_method(rel).unwrap_or(HttpMethod::Get);
            let fw = if rel.contains("server/api/") {
                "Nuxt"
            } else {
                "Next.js API"
            };
            push_route(out, method, &api_path, fw, path, rel, 1);
        }
        return;
    }

    // 2. NestJS controllers & Express / Fastify / Hono / Koa routers
    let nest_prefix = m
        .nest_controller
        .captures(raw)
        .map_or_else(String::new, |c| c[1].to_owned());
    let is_nest = raw.contains("@Controller") || raw.contains("@nestjs/");

    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if is_nest
            && let Some(cap) = m.nest_method.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let sub = cap.get(2).map_or("", |g| g.as_str());
            let full = join_paths(&nest_prefix, sub);
            push_route(out, method, &full, "NestJS", path, rel, lno);
            continue;
        }
        if let Some(cap) = m.js_router.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let fw = if raw.contains("fastify") {
                "Fastify"
            } else if raw.contains("hono") {
                "Hono"
            } else {
                "Express / Node"
            };
            push_route(out, method, &cap[2], fw, path, rel, lno);
        }
    }
}

fn detect_file_based_js_route(rel: &str) -> Option<String> {
    if let Some(pos) = rel.find("app/")
        && (rel.ends_with("/route.ts") || rel.ends_with("/route.js"))
    {
        let mid = &rel[pos + 4..rel.rfind("/route.")?];
        return Some(normalize_nextjs_segments(mid));
    }
    if let Some(pos) = rel.find("pages/api/") {
        let mid = &rel[pos + 6..];
        let no_ext = mid.rsplit_once('.').map_or(mid, |(s, _)| s);
        let clean = no_ext.trim_end_matches("/index");
        return Some(normalize_nextjs_segments(clean));
    }
    if let Some(pos) = rel.find("src/routes/")
        && (rel.ends_with("/+server.ts") || rel.ends_with("/+server.js"))
    {
        let mid = &rel[pos + 11..rel.rfind("/+server.")?];
        return Some(normalize_nextjs_segments(mid));
    }
    if let Some(pos) = rel.find("server/api/") {
        let mid = &rel[pos + 7..];
        let no_ext = mid.rsplit_once('.').map_or(mid, |(s, _)| s);
        let no_method = no_ext
            .trim_end_matches(".get")
            .trim_end_matches(".post")
            .trim_end_matches(".put")
            .trim_end_matches(".patch")
            .trim_end_matches(".delete");
        return Some(normalize_nextjs_segments(no_method));
    }
    None
}

fn normalize_nextjs_segments(raw: &str) -> String {
    let segs: Vec<String> = raw
        .split('/')
        .filter(|s| !(s.is_empty() || s.starts_with('(') && s.ends_with(')')))
        .map(|s| {
            if let Some(inner) = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
                format!("{{{}}}", inner.trim_start_matches("..."))
            } else {
                s.to_owned()
            }
        })
        .collect();
    format!("/{}", segs.join("/"))
}

fn infer_nuxt_filename_method(rel: &str) -> Option<HttpMethod> {
    let low = rel.to_ascii_lowercase();
    if low.contains(".post.") {
        Some(HttpMethod::Post)
    } else if low.contains(".put.") {
        Some(HttpMethod::Put)
    } else if low.contains(".patch.") {
        Some(HttpMethod::Patch)
    } else if low.contains(".delete.") {
        Some(HttpMethod::Delete)
    } else {
        None
    }
}

fn extract_rust_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if let Some(cap) = m.axum_route.captures(trimmed) {
            let route_path = &cap[1];
            let handlers = &cap[2];
            let mut matched = false;
            for (kw, method) in [
                ("get(", HttpMethod::Get),
                ("post(", HttpMethod::Post),
                ("put(", HttpMethod::Put),
                ("patch(", HttpMethod::Patch),
                ("delete(", HttpMethod::Delete),
            ] {
                if handlers.contains(kw) {
                    matched = true;
                    push_route(out, method, route_path, "Axum", path, rel, lno);
                }
            }
            if !matched {
                push_route(out, HttpMethod::Get, route_path, "Axum", path, rel, lno);
            }
            continue;
        }
        if let Some(cap) = m.rust_attr_route.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let fw = if raw.contains("rocket") {
                "Rocket"
            } else {
                "Actix-Web"
            };
            push_route(out, method, &cap[2], fw, path, rel, lno);
        }
    }
}

fn extract_go_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    let prefix = m
        .go_group
        .captures(raw)
        .map_or_else(String::new, |c| c[1].to_owned());
    let fw = if raw.contains("gin-gonic") {
        "Go Gin"
    } else if raw.contains("labstack/echo") {
        "Go Echo"
    } else if raw.contains("gofiber") {
        "Go Fiber"
    } else if raw.contains("go-chi") {
        "Go Chi"
    } else {
        "Go net/http"
    };
    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if let Some(cap) = m.go_framework.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let full = join_paths(&prefix, &cap[2]);
            push_route(out, method, &full, fw, path, rel, lno);
            continue;
        }
        if let Some(cap) = m.go_handle_func.captures(trimmed) {
            let method = cap
                .get(1)
                .and_then(|g| HttpMethod::from_name(g.as_str()))
                .unwrap_or(HttpMethod::Get);
            push_route(out, method, &cap[2], fw, path, rel, lno);
        }
    }
}

fn extract_csharp_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    let ctrl_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("api")
        .trim_end_matches("Controller")
        .to_ascii_lowercase();
    let class_prefix = m
        .aspnet_class_route
        .captures(raw)
        .map_or_else(String::new, |c| c[1].replace("[controller]", &ctrl_name));
    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if let Some(cap) = m.aspnet_attr.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            let sub = cap.get(2).map_or("", |g| g.as_str());
            let full = join_paths(&class_prefix, sub);
            push_route(out, method, &full, "ASP.NET Core", path, rel, lno);
            continue;
        }
        if let Some(cap) = m.aspnet_minimal.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            push_route(out, method, &cap[2], "ASP.NET Minimal API", path, rel, lno);
        }
    }
}

fn extract_php_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        let trimmed = line.trim();
        if let Some(cap) = m.laravel_route.captures(trimmed)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            push_route(out, method, &cap[2], "Laravel", path, rel, lno);
            continue;
        }
        if let Some(cap) = m.laravel_resource.captures(trimmed) {
            let base = join_paths("", &cap[1]);
            let item = join_paths(&base, "{id}");
            for (method, p) in [
                (HttpMethod::Get, base.as_str()),
                (HttpMethod::Post, base.as_str()),
                (HttpMethod::Get, item.as_str()),
                (HttpMethod::Put, item.as_str()),
                (HttpMethod::Delete, item.as_str()),
            ] {
                push_route(out, method, p, "Laravel", path, rel, lno);
            }
            continue;
        }
        if let Some(cap) = m.symfony_route.captures(trimmed) {
            let methods = cap
                .get(2)
                .map_or_else(|| vec![HttpMethod::Get], |g| parse_method_list(g.as_str()));
            for method in methods {
                push_route(out, method, &cap[1], "Symfony", path, rel, lno);
            }
        }
    }
}

fn extract_ruby_elixir_routes(
    ext: &str,
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    let fw = if ext == "rb" {
        "Rails / Sinatra"
    } else {
        "Phoenix (Elixir)"
    };
    for (idx, line) in raw.lines().enumerate() {
        let lno = idx + 1;
        if let Some(cap) = m.ruby_elixir_route.captures(line)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            push_route(out, method, &cap[2], fw, path, rel, lno);
            continue;
        }
        if let Some(cap) = m.rails_resources.captures(line) {
            let res = cap
                .get(1)
                .or_else(|| cap.get(2))
                .map_or("", |g| g.as_str());
            if !res.is_empty() {
                let base = join_paths("", res);
                let item = join_paths(&base, "{id}");
                for (method, p) in [
                    (HttpMethod::Get, base.as_str()),
                    (HttpMethod::Post, base.as_str()),
                    (HttpMethod::Get, item.as_str()),
                    (HttpMethod::Patch, item.as_str()),
                    (HttpMethod::Delete, item.as_str()),
                ] {
                    push_route(out, method, p, fw, path, rel, lno);
                }
            }
        }
    }
}

fn extract_dart_routes(
    path: &Path,
    rel: &str,
    raw: &str,
    m: &RouteMatchers,
    out: &mut Vec<DiscoveredRoute>,
) {
    for (idx, line) in raw.lines().enumerate() {
        if let Some(cap) = m.js_router.captures(line)
            && let Some(method) = HttpMethod::from_name(&cap[1])
        {
            push_route(out, method, &cap[2], "Dart Shelf", path, rel, idx + 1);
        }
    }
}

fn parse_method_list(raw: &str) -> Vec<HttpMethod> {
    let list: Vec<HttpMethod> = raw
        .split(',')
        .filter_map(|t| {
            let clean = t.trim().trim_matches(['"', '\'']);
            HttpMethod::from_name(clean)
        })
        .collect();
    if list.is_empty() {
        vec![HttpMethod::Get]
    } else {
        list
    }
}

fn join_paths(prefix: &str, sub: &str) -> String {
    let p = prefix.trim().trim_matches('/');
    let s = sub.trim().trim_matches('/');
    match (p.is_empty(), s.is_empty()) {
        (true, true) => "/".to_owned(),
        (false, true) => format!("/{p}"),
        (true, false) => format!("/{s}"),
        (false, false) => format!("/{p}/{s}"),
    }
}

fn normalize_path_params(path: &str) -> String {
    let segs: Vec<String> = path
        .split('/')
        .map(|seg| {
            if let Some(name) = seg.strip_prefix(':') {
                format!("{{{{{name}}}}}")
            } else if let Some(inner) = seg.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
                let key = inner.split(':').next().unwrap_or(inner).trim();
                format!("{{{{{key}}}}}")
            } else if let Some(inner) = seg.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
                let key = inner.rsplit(':').next().unwrap_or(inner).trim();
                format!("{{{{{key}}}}}")
            } else {
                seg.to_owned()
            }
        })
        .collect();
    let joined = segs.join("/");
    if joined.starts_with('/') {
        joined
    } else {
        format!("/{joined}")
    }
}

fn derive_folder(route_path: &str, rel_file: &str) -> String {
    let mut segs = route_path
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty());
    let first = segs.next().unwrap_or("");
    let chosen = if matches!(first, "api" | "v1" | "v2" | "v3") {
        segs.next()
            .filter(|s| !matches!(*s, "v1" | "v2" | "v3"))
            .or_else(|| segs.next())
            .unwrap_or(first)
    } else {
        first
    };
    let clean = chosen
        .trim_matches(['{', '}', ':', '<', '>'])
        .trim();
    if clean.is_empty() {
        Path::new(rel_file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Geral")
            .to_owned()
    } else {
        clean.to_owned()
    }
}
