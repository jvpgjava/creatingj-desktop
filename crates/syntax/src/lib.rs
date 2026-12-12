use creatingj_settings::{Rgb, ThemeKind};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanguageId {
    Rust,
    Java,
    Kotlin,
    Scala,
    Groovy,
    TypeScript,
    JavaScript,
    Tsx,
    Jsx,
    Html,
    Css,
    Scss,
    Vue,
    Svelte,
    Astro,
    Python,
    Go,
    C,
    Cpp,
    CSharp,
    FSharp,
    Swift,
    ObjectiveC,
    Dart,
    Php,
    Ruby,
    Elixir,
    Erlang,
    Haskell,
    Lua,
    Zig,
    Nim,
    OCaml,
    Perl,
    R,
    Julia,
    Shell,
    PowerShell,
    Batch,
    Sql,
    GraphQl,
    Protobuf,
    Json,
    Yaml,
    Toml,
    Xml,
    Ini,
    Markdown,
    Dockerfile,
    Makefile,
    CMake,
    Terraform,
    Nix,
    Prisma,
    Nginx,
    Diff,
    Assembly,
    #[default]
    PlainText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameworkId {
    SpringBoot,
    Quarkus,
    Micronaut,
    Angular,
    React,
    NextJs,
    Vue,
    Nuxt,
    SvelteKit,
    Astro,
    NestJs,
    Express,
    FastApi,
    Django,
    Flask,
    Rails,
    Laravel,
    DotNet,
    Flutter,
    ComposeMultiplatform,
    Android,
    SwiftUi,
    Tauri,
    CargoRust,
    GoModule,
    Docker,
    Kubernetes,
    Terraform,
    Jenkins,
    Maven,
    Gradle,
    Prisma,
}

impl FrameworkId {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::SpringBoot => "Spring Boot",
            Self::Quarkus => "Quarkus",
            Self::Micronaut => "Micronaut",
            Self::Angular => "Angular",
            Self::React => "React",
            Self::NextJs => "Next.js",
            Self::Vue => "Vue",
            Self::Nuxt => "Nuxt",
            Self::SvelteKit => "SvelteKit",
            Self::Astro => "Astro",
            Self::NestJs => "NestJS",
            Self::Express => "Express",
            Self::FastApi => "FastAPI",
            Self::Django => "Django",
            Self::Flask => "Flask",
            Self::Rails => "Rails",
            Self::Laravel => "Laravel",
            Self::DotNet => ".NET",
            Self::Flutter => "Flutter",
            Self::ComposeMultiplatform => "Compose MP",
            Self::Android => "Android",
            Self::SwiftUi => "SwiftUI",
            Self::Tauri => "Tauri",
            Self::CargoRust => "Cargo",
            Self::GoModule => "Go Mod",
            Self::Docker => "Docker",
            Self::Kubernetes => "Kubernetes",
            Self::Terraform => "Terraform",
            Self::Jenkins => "Jenkins",
            Self::Maven => "Maven",
            Self::Gradle => "Gradle",
            Self::Prisma => "Prisma",
        }
    }
}

impl LanguageId {
    pub fn from_path(path: Option<&Path>) -> Self {
        Self::detect(path, None)
    }

    #[allow(clippy::too_many_lines)]
    pub fn detect(path: Option<&Path>, first_line: Option<&str>) -> Self {
        if let Some(p) = path {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                let lower_name = name.to_ascii_lowercase();
                match lower_name.as_str() {
                    "dockerfile" | "containerfile" => return Self::Dockerfile,
                    "makefile" | "gnumakefile" | "justfile" => return Self::Makefile,
                    "cmakelists.txt" => return Self::CMake,
                    "jenkinsfile" => return Self::Groovy,
                    "gemfile" | "rakefile" | "vagrantfile" | "podfile" | "fastfile" => {
                        return Self::Ruby;
                    }
                    "nginx.conf" => return Self::Nginx,
                    ".gitignore" | ".dockerignore" | ".editorconfig" | ".npmrc" | ".env"
                    | ".env.example" | "procfile" => return Self::Ini,
                    "cargo.lock" => return Self::Toml,
                    "package.json" | "tsconfig.json" | "angular.json" => return Self::Json,
                    _ => {}
                }
                if lower_name.starts_with("dockerfile.") || lower_name.ends_with(".dockerfile") {
                    return Self::Dockerfile;
                }
                if lower_name.starts_with(".env.") {
                    return Self::Ini;
                }
                if lower_name.ends_with(".nginx.conf") || lower_name.ends_with(".service") {
                    return if lower_name.ends_with(".service") {
                        Self::Ini
                    } else {
                        Self::Nginx
                    };
                }
            }

            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                let detected = match ext.to_ascii_lowercase().as_str() {
                    "rs" => Self::Rust,
                    "java" => Self::Java,
                    "kt" | "kts" => Self::Kotlin,
                    "scala" | "sc" => Self::Scala,
                    "groovy" | "gradle" => Self::Groovy,
                    "ts" | "mts" | "cts" => Self::TypeScript,
                    "tsx" => Self::Tsx,
                    "js" | "mjs" | "cjs" => Self::JavaScript,
                    "jsx" => Self::Jsx,
                    "html" | "htm" | "xhtml" | "ejs" | "hbs" | "twig" => Self::Html,
                    "css" => Self::Css,
                    "scss" | "sass" | "less" => Self::Scss,
                    "vue" => Self::Vue,
                    "svelte" => Self::Svelte,
                    "astro" => Self::Astro,
                    "py" | "pyi" | "pyw" => Self::Python,
                    "go" => Self::Go,
                    "c" | "h" => Self::C,
                    "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "inl" => Self::Cpp,
                    "cs" | "csx" => Self::CSharp,
                    "fs" | "fsi" | "fsx" => Self::FSharp,
                    "swift" => Self::Swift,
                    "m" | "mm" => Self::ObjectiveC,
                    "dart" => Self::Dart,
                    "php" | "phtml" => Self::Php,
                    "rb" | "gemspec" => Self::Ruby,
                    "ex" | "exs" => Self::Elixir,
                    "erl" | "hrl" => Self::Erlang,
                    "hs" | "lhs" => Self::Haskell,
                    "lua" => Self::Lua,
                    "zig" => Self::Zig,
                    "nim" => Self::Nim,
                    "ml" | "mli" => Self::OCaml,
                    "pl" | "pm" => Self::Perl,
                    "r" => Self::R,
                    "jl" => Self::Julia,
                    "sh" | "bash" | "zsh" | "fish" | "ksh" => Self::Shell,
                    "ps1" | "psm1" | "psd1" => Self::PowerShell,
                    "bat" | "cmd" => Self::Batch,
                    "sql" | "ddl" | "dml" | "psql" => Self::Sql,
                    "graphql" | "gql" => Self::GraphQl,
                    "proto" => Self::Protobuf,
                    "json" | "jsonc" | "json5" | "geojson" => Self::Json,
                    "yml" | "yaml" => Self::Yaml,
                    "toml" => Self::Toml,
                    "xml" | "xsd" | "xsl" | "svg" | "csproj" | "fsproj" | "vbproj" | "plist"
                    | "pom" | "xaml" | "fxml" => Self::Xml,
                    "ini" | "cfg" | "conf" | "properties" | "env" | "toml.example" | "service"
                    | "socket" | "timer" => Self::Ini,
                    "md" | "markdown" | "mdx" | "rst" => Self::Markdown,
                    "cmake" => Self::CMake,
                    "tf" | "tfvars" | "hcl" => Self::Terraform,
                    "nix" => Self::Nix,
                    "prisma" => Self::Prisma,
                    "diff" | "patch" => Self::Diff,
                    "asm" | "s" | "nasm" => Self::Assembly,
                    _ => Self::PlainText,
                };
                if detected != Self::PlainText {
                    return detected;
                }
            }
        }

        if let Some(line) = first_line
            && let Some(shebang) = line.strip_prefix("#!")
        {
            let lower = shebang.to_ascii_lowercase();
            if lower.contains("python") {
                return Self::Python;
            }
            if lower.contains("node") || lower.contains("deno") || lower.contains("bun") {
                return Self::JavaScript;
            }
            if lower.contains("bash") || lower.contains("/sh") || lower.contains("zsh") {
                return Self::Shell;
            }
            if lower.contains("ruby") {
                return Self::Ruby;
            }
            if lower.contains("php") {
                return Self::Php;
            }
            if lower.contains("perl") {
                return Self::Perl;
            }
            if lower.contains("lua") {
                return Self::Lua;
            }
            if lower.contains("pwsh") {
                return Self::PowerShell;
            }
        }

        Self::PlainText
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::Scala => "Scala",
            Self::Groovy => "Groovy",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Tsx => "TSX",
            Self::Jsx => "JSX",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Scss => "SCSS",
            Self::Vue => "Vue",
            Self::Svelte => "Svelte",
            Self::Astro => "Astro",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::CSharp => "C#",
            Self::FSharp => "F#",
            Self::Swift => "Swift",
            Self::ObjectiveC => "Objective-C",
            Self::Dart => "Dart",
            Self::Php => "PHP",
            Self::Ruby => "Ruby",
            Self::Elixir => "Elixir",
            Self::Erlang => "Erlang",
            Self::Haskell => "Haskell",
            Self::Lua => "Lua",
            Self::Zig => "Zig",
            Self::Nim => "Nim",
            Self::OCaml => "OCaml",
            Self::Perl => "Perl",
            Self::R => "R",
            Self::Julia => "Julia",
            Self::Shell => "Shell",
            Self::PowerShell => "PowerShell",
            Self::Batch => "Batch",
            Self::Sql => "SQL",
            Self::GraphQl => "GraphQL",
            Self::Protobuf => "Protobuf",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Xml => "XML",
            Self::Ini => "Config",
            Self::Markdown => "Markdown",
            Self::Dockerfile => "Dockerfile",
            Self::Makefile => "Makefile",
            Self::CMake => "CMake",
            Self::Terraform => "Terraform",
            Self::Nix => "Nix",
            Self::Prisma => "Prisma",
            Self::Nginx => "Nginx",
            Self::Diff => "Diff",
            Self::Assembly => "Assembly",
            Self::PlainText => "Texto",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Rust,
            Self::Java,
            Self::Kotlin,
            Self::Scala,
            Self::Groovy,
            Self::TypeScript,
            Self::JavaScript,
            Self::Tsx,
            Self::Jsx,
            Self::Html,
            Self::Css,
            Self::Scss,
            Self::Vue,
            Self::Svelte,
            Self::Astro,
            Self::Python,
            Self::Go,
            Self::C,
            Self::Cpp,
            Self::CSharp,
            Self::FSharp,
            Self::Swift,
            Self::ObjectiveC,
            Self::Dart,
            Self::Php,
            Self::Ruby,
            Self::Elixir,
            Self::Erlang,
            Self::Haskell,
            Self::Lua,
            Self::Zig,
            Self::Nim,
            Self::OCaml,
            Self::Perl,
            Self::R,
            Self::Julia,
            Self::Shell,
            Self::PowerShell,
            Self::Batch,
            Self::Sql,
            Self::GraphQl,
            Self::Protobuf,
            Self::Json,
            Self::Yaml,
            Self::Toml,
            Self::Xml,
            Self::Ini,
            Self::Markdown,
            Self::Dockerfile,
            Self::Makefile,
            Self::CMake,
            Self::Terraform,
            Self::Nix,
            Self::Prisma,
            Self::Nginx,
            Self::Diff,
            Self::Assembly,
            Self::PlainText,
        ]
    }

    pub fn line_comment_prefix(self) -> &'static str {
        match self {
            Self::Python
            | Self::Ruby
            | Self::Elixir
            | Self::Perl
            | Self::R
            | Self::Julia
            | Self::Shell
            | Self::PowerShell
            | Self::Yaml
            | Self::Toml
            | Self::Dockerfile
            | Self::Makefile
            | Self::CMake
            | Self::Terraform
            | Self::Nix
            | Self::Nginx
            | Self::GraphQl
            | Self::Nim
            | Self::Ini => "#",
            Self::Sql | Self::Haskell | Self::Lua => "--",
            Self::Assembly => ";",
            Self::Erlang => "%",
            Self::Batch => "REM",
            _ => "//",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            Self::Rust => "RS",
            Self::Java => "JV",
            Self::Kotlin => "KT",
            Self::Scala => "SL",
            Self::Groovy => "GV",
            Self::TypeScript => "TS",
            Self::JavaScript => "JS",
            Self::Tsx => "TX",
            Self::Jsx => "JX",
            Self::Html => "HT",
            Self::Css => "CS",
            Self::Scss => "SC",
            Self::Vue => "VU",
            Self::Svelte => "SV",
            Self::Astro => "AT",
            Self::Python => "PY",
            Self::Go => "GO",
            Self::C => "C",
            Self::Cpp => "C+",
            Self::CSharp => "C#",
            Self::FSharp => "F#",
            Self::Swift => "SW",
            Self::ObjectiveC => "OC",
            Self::Dart => "DT",
            Self::Php => "PH",
            Self::Ruby => "RB",
            Self::Elixir => "EX",
            Self::Erlang => "ER",
            Self::Haskell => "HS",
            Self::Lua => "LU",
            Self::Zig => "ZG",
            Self::Nim => "NM",
            Self::OCaml => "ML",
            Self::Perl => "PL",
            Self::R => "R",
            Self::Julia => "JL",
            Self::Shell => "SH",
            Self::PowerShell => "PS",
            Self::Batch => "BT",
            Self::Sql => "SQ",
            Self::GraphQl => "GQ",
            Self::Protobuf => "PB",
            Self::Json => "{}",
            Self::Yaml => "YM",
            Self::Toml => "TM",
            Self::Xml => "<>",
            Self::Ini => "CF",
            Self::Markdown => "MD",
            Self::Dockerfile => "DK",
            Self::Makefile => "MK",
            Self::CMake => "CM",
            Self::Terraform => "TF",
            Self::Nix => "NX",
            Self::Prisma => "PR",
            Self::Nginx => "NG",
            Self::Diff => "DF",
            Self::Assembly => "AS",
            Self::PlainText => "TT",
        }
    }

    pub fn badge_color(self) -> Rgb {
        match self {
            Self::Rust | Self::Swift | Self::Zig => Rgb(224, 130, 88),
            Self::Java | Self::Groovy | Self::Scala => Rgb(229, 165, 92),
            Self::Kotlin | Self::Elixir | Self::Haskell | Self::Php => Rgb(179, 136, 255),
            Self::TypeScript
            | Self::Tsx
            | Self::Go
            | Self::Dart
            | Self::Css
            | Self::Dockerfile => Rgb(97, 175, 239),
            Self::JavaScript | Self::Jsx | Self::Json | Self::Python => Rgb(229, 192, 123),
            Self::Vue | Self::Shell | Self::Nginx | Self::Prisma | Self::Yaml => Rgb(152, 195, 121),
            Self::Html | Self::Svelte | Self::Astro | Self::Ruby | Self::Scss => Rgb(224, 108, 117),
            Self::Sql | Self::GraphQl | Self::Protobuf | Self::Terraform => Rgb(86, 182, 194),
            _ => Rgb(142, 152, 171),
        }
    }

    fn supports_c_comments(self) -> bool {
        matches!(
            self,
            Self::Rust
                | Self::Java
                | Self::Kotlin
                | Self::Scala
                | Self::Groovy
                | Self::TypeScript
                | Self::JavaScript
                | Self::Tsx
                | Self::Jsx
                | Self::Go
                | Self::C
                | Self::Cpp
                | Self::CSharp
                | Self::Swift
                | Self::ObjectiveC
                | Self::Dart
                | Self::Php
                | Self::Zig
                | Self::Protobuf
                | Self::Css
                | Self::Scss
                | Self::Prisma
                | Self::Terraform
                | Self::Json
        )
    }

    fn supports_hash_comments(self) -> bool {
        matches!(
            self,
            Self::Python
                | Self::Ruby
                | Self::Elixir
                | Self::Perl
                | Self::R
                | Self::Julia
                | Self::Nim
                | Self::Shell
                | Self::PowerShell
                | Self::Yaml
                | Self::Toml
                | Self::Ini
                | Self::Dockerfile
                | Self::Makefile
                | Self::CMake
                | Self::Terraform
                | Self::Nix
                | Self::Nginx
                | Self::GraphQl
                | Self::Php
        )
    }

    fn supports_dash_comments(self) -> bool {
        matches!(self, Self::Sql | Self::Lua | Self::Haskell)
    }

    fn supports_nested_block_comments(self) -> bool {
        matches!(self, Self::Rust | Self::Kotlin | Self::Swift | Self::Scala)
    }

    fn is_markup(self) -> bool {
        matches!(
            self,
            Self::Html | Self::Xml | Self::Vue | Self::Svelte | Self::Astro
        )
    }
}

#[allow(clippy::too_many_lines)]
pub fn detect_workspace_frameworks(root: &Path) -> Vec<FrameworkId> {
    let mut found = Vec::new();
    let push_unique = |list: &mut Vec<FrameworkId>, fw: FrameworkId| {
        if !list.contains(&fw) {
            list.push(fw);
        }
    };

    if root.join("Cargo.toml").is_file() {
        push_unique(&mut found, FrameworkId::CargoRust);
        if root.join("src-tauri").is_dir() {
            push_unique(&mut found, FrameworkId::Tauri);
        }
    }
    if root.join("go.mod").is_file() {
        push_unique(&mut found, FrameworkId::GoModule);
    }
    if root.join("pom.xml").is_file() {
        push_unique(&mut found, FrameworkId::Maven);
        if let Ok(pom) = read_head(&root.join("pom.xml"), 16_384) {
            let lower = pom.to_ascii_lowercase();
            if lower.contains("spring-boot") {
                push_unique(&mut found, FrameworkId::SpringBoot);
            }
            if lower.contains("quarkus") {
                push_unique(&mut found, FrameworkId::Quarkus);
            }
            if lower.contains("micronaut") {
                push_unique(&mut found, FrameworkId::Micronaut);
            }
        }
    }
    if root.join("build.gradle.kts").is_file() || root.join("build.gradle").is_file() {
        push_unique(&mut found, FrameworkId::Gradle);
        let gradle_file = if root.join("build.gradle.kts").is_file() {
            root.join("build.gradle.kts")
        } else {
            root.join("build.gradle")
        };
        if let Ok(text) = read_head(&gradle_file, 16_384) {
            let lower = text.to_ascii_lowercase();
            if lower.contains("spring-boot") || lower.contains("org.springframework.boot") {
                push_unique(&mut found, FrameworkId::SpringBoot);
            }
            if lower.contains("compose") && lower.contains("multiplatform") {
                push_unique(&mut found, FrameworkId::ComposeMultiplatform);
            }
            if lower.contains("com.android") || root.join("androidApp").is_dir() {
                push_unique(&mut found, FrameworkId::Android);
            }
        }
    }
    if root.join("package.json").is_file()
        && let Ok(pkg) = read_head(&root.join("package.json"), 24_576)
    {
        let lower = pkg.to_ascii_lowercase();
        if lower.contains("\"@angular/core\"") || root.join("angular.json").is_file() {
            push_unique(&mut found, FrameworkId::Angular);
        }
        if lower.contains("\"next\"") {
            push_unique(&mut found, FrameworkId::NextJs);
        }
        if lower.contains("\"react\"") {
            push_unique(&mut found, FrameworkId::React);
        }
        if lower.contains("\"nuxt\"") {
            push_unique(&mut found, FrameworkId::Nuxt);
        }
        if lower.contains("\"vue\"") {
            push_unique(&mut found, FrameworkId::Vue);
        }
        if lower.contains("\"@sveltejs/kit\"") || lower.contains("\"svelte\"") {
            push_unique(&mut found, FrameworkId::SvelteKit);
        }
        if lower.contains("\"astro\"") {
            push_unique(&mut found, FrameworkId::Astro);
        }
        if lower.contains("\"@nestjs/core\"") {
            push_unique(&mut found, FrameworkId::NestJs);
        }
        if lower.contains("\"express\"") {
            push_unique(&mut found, FrameworkId::Express);
        }
        if lower.contains("\"prisma\"") || root.join("prisma").is_dir() {
            push_unique(&mut found, FrameworkId::Prisma);
        }
    }
    if root.join("pubspec.yaml").is_file() {
        push_unique(&mut found, FrameworkId::Flutter);
    }
    if root.join("manage.py").is_file() {
        push_unique(&mut found, FrameworkId::Django);
    }
    if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
        let py_file = if root.join("pyproject.toml").is_file() {
            root.join("pyproject.toml")
        } else {
            root.join("requirements.txt")
        };
        if let Ok(text) = read_head(&py_file, 16_384) {
            let lower = text.to_ascii_lowercase();
            if lower.contains("fastapi") {
                push_unique(&mut found, FrameworkId::FastApi);
            }
            if lower.contains("django") {
                push_unique(&mut found, FrameworkId::Django);
            }
            if lower.contains("flask") {
                push_unique(&mut found, FrameworkId::Flask);
            }
        }
    }
    if root.join("artisan").is_file() {
        push_unique(&mut found, FrameworkId::Laravel);
    }
    if root.join("Gemfile").is_file()
        && read_head(&root.join("Gemfile"), 8_192)
            .is_ok_and(|g| g.to_ascii_lowercase().contains("rails"))
    {
        push_unique(&mut found, FrameworkId::Rails);
    }
    if root.join("Dockerfile").is_file() || root.join("docker-compose.yml").is_file() {
        push_unique(&mut found, FrameworkId::Docker);
    }
    if root.join("Jenkinsfile").is_file() {
        push_unique(&mut found, FrameworkId::Jenkins);
    }
    if root.join("k8s").is_dir() || root.join("helm").is_dir() {
        push_unique(&mut found, FrameworkId::Kubernetes);
    }
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten().take(64) {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.ends_with(".csproj") || s.ends_with(".sln") {
                push_unique(&mut found, FrameworkId::DotNet);
            } else if s.ends_with(".tf") {
                push_unique(&mut found, FrameworkId::Terraform);
            } else if s == "Package.swift" {
                push_unique(&mut found, FrameworkId::SwiftUi);
            }
        }
    }
    found
}

pub fn detect_file_framework(path: Option<&Path>, head_sample: &str) -> Option<FrameworkId> {
    if let Some(p) = path
        && let Some(name) = p.file_name().and_then(|n| n.to_str())
    {
        let lower = name.to_ascii_lowercase();
        if lower == "jenkinsfile" {
            return Some(FrameworkId::Jenkins);
        }
        if lower == "dockerfile" || lower.starts_with("dockerfile.") {
            return Some(FrameworkId::Docker);
        }
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if ext.eq_ignore_ascii_case("vue") {
                return Some(FrameworkId::Vue);
            }
            if ext.eq_ignore_ascii_case("svelte") {
                return Some(FrameworkId::SvelteKit);
            }
            if ext.eq_ignore_ascii_case("astro") {
                return Some(FrameworkId::Astro);
            }
            if ext.eq_ignore_ascii_case("prisma") {
                return Some(FrameworkId::Prisma);
            }
            if ext.eq_ignore_ascii_case("tf") {
                return Some(FrameworkId::Terraform);
            }
        }
    }

    if head_sample.contains("@SpringBootApplication")
        || head_sample.contains("org.springframework.")
    {
        return Some(FrameworkId::SpringBoot);
    }
    if head_sample.contains("@angular/core") {
        return Some(FrameworkId::Angular);
    }
    if head_sample.contains("from 'next/") || head_sample.contains("from \"next/") {
        return Some(FrameworkId::NextJs);
    }
    if head_sample.contains("from 'react'") || head_sample.contains("from \"react\"") {
        return Some(FrameworkId::React);
    }
    if head_sample.contains("@nestjs/") {
        return Some(FrameworkId::NestJs);
    }
    if head_sample.contains("from fastapi") || head_sample.contains("import fastapi") {
        return Some(FrameworkId::FastApi);
    }
    if head_sample.contains("from django") {
        return Some(FrameworkId::Django);
    }
    if head_sample.contains("package:flutter/") {
        return Some(FrameworkId::Flutter);
    }
    if head_sample.contains("@Composable") {
        return Some(FrameworkId::ComposeMultiplatform);
    }
    if head_sample.contains("import SwiftUI") {
        return Some(FrameworkId::SwiftUi);
    }
    None
}

fn read_head(path: &Path, max_bytes: usize) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = fs::File::open(path)?;
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf)?;
    buf.truncate(n);
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    ControlFlow,
    TypeName,
    Function,
    StringLit,
    Number,
    Comment,
    Attribute,
    Constant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LexerState {
    pub block_comment_depth: usize,
}

pub fn token_color(theme: ThemeKind, kind: TokenKind) -> Rgb {
    match (theme, kind) {
        (ThemeKind::Dark, TokenKind::Plain) => Rgb(230, 234, 242),
        (ThemeKind::Dark, TokenKind::Keyword) => Rgb(199, 134, 234),
        (ThemeKind::Dark, TokenKind::ControlFlow) => Rgb(238, 120, 132),
        (ThemeKind::Dark, TokenKind::TypeName) => Rgb(240, 180, 76),
        (ThemeKind::Dark, TokenKind::Function) => Rgb(96, 184, 244),
        (ThemeKind::Dark, TokenKind::StringLit) => Rgb(134, 210, 152),
        (ThemeKind::Dark, TokenKind::Number | TokenKind::Constant) => Rgb(232, 162, 104),
        (ThemeKind::Dark, TokenKind::Comment) => Rgb(110, 122, 144),
        (ThemeKind::Dark, TokenKind::Attribute) => Rgb(86, 198, 208),

        (ThemeKind::Midnight, TokenKind::Plain) => Rgb(226, 233, 246),
        (ThemeKind::Midnight, TokenKind::Keyword) => Rgb(186, 148, 255),
        (ThemeKind::Midnight, TokenKind::ControlFlow) => Rgb(248, 130, 148),
        (ThemeKind::Midnight, TokenKind::TypeName) => Rgb(251, 198, 92),
        (ThemeKind::Midnight, TokenKind::Function) => Rgb(103, 183, 255),
        (ThemeKind::Midnight, TokenKind::StringLit) => Rgb(110, 231, 183),
        (ThemeKind::Midnight, TokenKind::Number | TokenKind::Constant) => Rgb(244, 166, 114),
        (ThemeKind::Midnight, TokenKind::Comment) => Rgb(106, 122, 152),
        (ThemeKind::Midnight, TokenKind::Attribute) => Rgb(94, 220, 232),

        (ThemeKind::Light, TokenKind::Plain) => Rgb(24, 29, 38),
        (ThemeKind::Light, TokenKind::Keyword) => Rgb(147, 51, 234),
        (ThemeKind::Light, TokenKind::ControlFlow) => Rgb(207, 34, 46),
        (ThemeKind::Light, TokenKind::TypeName) => Rgb(166, 98, 0),
        (ThemeKind::Light, TokenKind::Function) => Rgb(9, 105, 218),
        (ThemeKind::Light, TokenKind::StringLit) => Rgb(17, 99, 41),
        (ThemeKind::Light, TokenKind::Number | TokenKind::Constant) => Rgb(180, 83, 9),
        (ThemeKind::Light, TokenKind::Comment) => Rgb(110, 119, 129),
        (ThemeKind::Light, TokenKind::Attribute) => Rgb(15, 118, 110),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Type,
    Section,
    Constant,
}

impl SymbolKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Type => "ty",
            Self::Section => "##",
            Self::Constant => "ct",
        }
    }

    pub fn color(self) -> Rgb {
        match self {
            Self::Function => Rgb(96, 184, 244),
            Self::Type => Rgb(240, 180, 76),
            Self::Section => Rgb(134, 210, 152),
            Self::Constant => Rgb(199, 134, 234),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineSymbol {
    pub kind: SymbolKind,
    pub name: String,
    pub line: usize,
}

pub fn extract_outline_symbols(lang: LanguageId, text: &str) -> Vec<OutlineSymbol> {
    const MAX_SYMBOLS: usize = 500;
    let mut out = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        if out.len() >= MAX_SYMBOLS {
            break;
        }
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with("/*")
            || trimmed.starts_with('*')
        {
            continue;
        }
        if let Some((kind, name)) = parse_symbol_line(lang, raw_line, trimmed) {
            out.push(OutlineSymbol {
                kind,
                name,
                line: idx,
            });
        }
    }
    out
}

fn parse_symbol_line(lang: LanguageId, raw: &str, trimmed: &str) -> Option<(SymbolKind, String)> {
    if lang == LanguageId::Markdown {
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=4).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            let title = trimmed[hashes..].trim();
            if !title.is_empty() {
                return Some((SymbolKind::Section, title.to_owned()));
            }
        }
        return None;
    }
    if matches!(lang, LanguageId::Toml | LanguageId::Ini) {
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
            return Some((SymbolKind::Section, trimmed[1..trimmed.len() - 1].to_owned()));
        }
        return None;
    }
    if lang == LanguageId::Yaml {
        if !raw.starts_with(' ')
            && !raw.starts_with('\t')
            && !trimmed.starts_with('#')
            && let Some((key, _)) = trimmed.split_once(':')
            && !key.is_empty()
            && key.len() <= 48
        {
            return Some((SymbolKind::Section, key.trim().to_owned()));
        }
        return None;
    }
    if lang == LanguageId::Dockerfile {
        if let Some(rest) = trimmed.strip_prefix("FROM ") {
            return Some((SymbolKind::Section, format!("FROM {}", rest.trim())));
        }
        return None;
    }
    parse_code_symbol(trimmed)
}

fn parse_code_symbol(trimmed: &str) -> Option<(SymbolKind, String)> {
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    for (i, &w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied();
        match w {
            "fn" | "def" | "func" | "fun" | "function" => {
                if let Some(raw_name) = next {
                    let clean = clean_ident(raw_name);
                    if !clean.is_empty() {
                        return Some((SymbolKind::Function, clean));
                    }
                }
            }
            "struct" | "enum" | "trait" | "class" | "interface" | "record" | "protocol"
            | "object" | "type" => {
                if let Some(raw_name) = next {
                    let clean = clean_ident(raw_name);
                    if !clean.is_empty() && clean.chars().next().is_some_and(char::is_alphabetic) {
                        return Some((SymbolKind::Type, clean));
                    }
                }
            }
            "impl" | "mod" | "module" | "namespace" => {
                if let Some(raw_name) = next {
                    let clean = clean_ident(raw_name);
                    if !clean.is_empty() {
                        return Some((SymbolKind::Type, format!("{w} {clean}")));
                    }
                }
            }
            "const" | "static" => {
                if i <= 2
                    && let Some(raw_name) = next
                {
                    let clean = clean_ident(raw_name);
                    if !clean.is_empty() {
                        return Some((SymbolKind::Constant, clean));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn clean_ident(token: &str) -> String {
    token
        .trim_start_matches('&')
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
        .collect()
}

#[allow(clippy::too_many_lines)]
pub fn highlight_line(
    lang: LanguageId,
    line: &str,
    mut state: LexerState,
) -> (Vec<HighlightSpan>, LexerState) {
    if line.is_empty() {
        return (Vec::new(), state);
    }
    if lang == LanguageId::PlainText {
        return (
            vec![HighlightSpan {
                start: 0,
                end: line.len(),
                kind: TokenKind::Plain,
            }],
            state,
        );
    }
    if lang == LanguageId::Markdown {
        return (highlight_markdown_line(line), LexerState::default());
    }
    if lang == LanguageId::Diff {
        return (highlight_diff_line(line), LexerState::default());
    }

    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut spans = Vec::with_capacity(16);

    while i < len {
        if state.block_comment_depth > 0 {
            let start = i;
            i = scan_block_comment(lang, line, i, &mut state);
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        if is_line_comment_start(lang, bytes, i) {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }
        if lang.supports_c_comments() && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            state.block_comment_depth = 1;
            let start = i;
            i = scan_block_comment(lang, line, i + 2, &mut state);
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }
        if lang.is_markup() && line[i..].starts_with("<!--") {
            let end = line[i + 4..]
                .find("-->")
                .map_or(len, |pos| i + 4 + pos + 3);
            push_span(&mut spans, i, end, TokenKind::Comment);
            i = end;
            continue;
        }
        if lang.is_markup() && bytes[i] == b'<' {
            let start = i;
            i += 1;
            if i < len && (bytes[i] == b'/' || bytes[i] == b'!' || bytes[i] == b'?') {
                i += 1;
            }
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b':')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Keyword);
            continue;
        }
        if let Some((next_i, kind)) = scan_attribute(lang, line, bytes, i) {
            push_span(&mut spans, i, next_i, kind);
            i = next_i;
            continue;
        }
        if bytes[i] == b'"'
            || bytes[i] == b'`'
            || (bytes[i] == b'\'' && !matches!(lang, LanguageId::Rust | LanguageId::OCaml))
        {
            let next_i = scan_string(line, bytes, i);
            let kind = if lang == LanguageId::Json
                && bytes[next_i..]
                    .iter()
                    .find(|b| !b.is_ascii_whitespace())
                    == Some(&b':')
            {
                TokenKind::Attribute
            } else {
                TokenKind::StringLit
            };
            push_span(&mut spans, i, next_i, kind);
            i = next_i;
            continue;
        }
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }
        if is_ident_start(bytes[i]) {
            let (next_i, kind) = scan_ident(lang, line, bytes, i);
            push_span(&mut spans, i, next_i, kind);
            i = next_i;
            continue;
        }

        let start = i;
        i += next_char_len(line, i);
        push_span(&mut spans, start, i, TokenKind::Plain);
    }

    (spans, state)
}

fn is_line_comment_start(lang: LanguageId, bytes: &[u8], i: usize) -> bool {
    let len = bytes.len();
    (lang.supports_c_comments() && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/')
        || (lang.supports_hash_comments() && bytes[i] == b'#')
        || (lang.supports_dash_comments() && i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-')
        || (matches!(lang, LanguageId::Ini | LanguageId::Assembly | LanguageId::Erlang)
            && (bytes[i] == b';' || bytes[i] == b'%'))
}

fn scan_block_comment(lang: LanguageId, line: &str, mut i: usize, state: &mut LexerState) -> usize {
    let bytes = line.as_bytes();
    let len = bytes.len();
    while i < len && state.block_comment_depth > 0 {
        if lang.supports_nested_block_comments()
            && i + 1 < len
            && bytes[i] == b'/'
            && bytes[i + 1] == b'*'
        {
            state.block_comment_depth += 1;
            i += 2;
        } else if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
            state.block_comment_depth -= 1;
            i += 2;
        } else {
            i += next_char_len(line, i);
        }
    }
    i
}

fn scan_attribute(
    lang: LanguageId,
    line: &str,
    bytes: &[u8],
    mut i: usize,
) -> Option<(usize, TokenKind)> {
    let len = bytes.len();
    if lang == LanguageId::Rust
        && bytes[i] == b'#'
        && i + 1 < len
        && (bytes[i + 1] == b'[' || bytes[i + 1] == b'!')
    {
        while i < len && bytes[i] != b']' {
            i += next_char_len(line, i);
        }
        if i < len {
            i += 1;
        }
        return Some((i, TokenKind::Attribute));
    }
    if matches!(lang, LanguageId::C | LanguageId::Cpp | LanguageId::ObjectiveC)
        && bytes[i] == b'#'
        && line[..i].trim().is_empty()
    {
        i += 1;
        while i < len && (is_ident_continue(bytes[i]) || bytes[i] == b' ') {
            i += 1;
            if bytes[i - 1] == b' ' {
                break;
            }
        }
        return Some((i, TokenKind::Attribute));
    }
    if matches!(
        lang,
        LanguageId::Java
            | LanguageId::Kotlin
            | LanguageId::Scala
            | LanguageId::Groovy
            | LanguageId::Python
            | LanguageId::TypeScript
            | LanguageId::Tsx
            | LanguageId::Dart
            | LanguageId::Swift
            | LanguageId::Prisma
            | LanguageId::Css
            | LanguageId::Scss
    ) && bytes[i] == b'@'
    {
        i += 1;
        while i < len && is_ident_continue(bytes[i]) {
            i += 1;
        }
        return Some((i, TokenKind::Attribute));
    }
    if matches!(lang, LanguageId::Php | LanguageId::Shell | LanguageId::PowerShell)
        && bytes[i] == b'$'
        && i + 1 < len
        && is_ident_start(bytes[i + 1])
    {
        i += 1;
        while i < len && is_ident_continue(bytes[i]) {
            i += 1;
        }
        return Some((i, TokenKind::Attribute));
    }
    None
}

fn scan_string(line: &str, bytes: &[u8], start: usize) -> usize {
    let len = bytes.len();
    let quote = bytes[start];
    let mut i = start + 1;
    while i < len {
        if bytes[i] == b'\\' && i + 1 < len {
            i += 1;
            i += next_char_len(line, i);
        } else if bytes[i] == quote {
            i += 1;
            break;
        } else {
            i += next_char_len(line, i);
        }
    }
    i
}

fn scan_ident(lang: LanguageId, line: &str, bytes: &[u8], start: usize) -> (usize, TokenKind) {
    let len = bytes.len();
    let mut i = start;
    while i < len && is_ident_continue(bytes[i]) {
        i += 1;
    }
    let word = &line[start..i];
    let next_non_ws = bytes[i..]
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .copied();
    let is_macro = lang == LanguageId::Rust && next_non_ws == Some(b'!');
    let is_call = next_non_ws == Some(b'(');
    let is_key = matches!(
        lang,
        LanguageId::Yaml | LanguageId::Toml | LanguageId::Ini | LanguageId::Css | LanguageId::Scss
    ) && matches!(next_non_ws, Some(b':' | b'='));
    let kind = if is_key {
        TokenKind::Attribute
    } else {
        classify_word(lang, word, is_call, is_macro)
    };
    if is_macro && i < len && bytes[i] == b'!' {
        i += 1;
    }
    (i, kind)
}

fn highlight_markdown_line(line: &str) -> Vec<HighlightSpan> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return vec![HighlightSpan {
            start: 0,
            end: line.len(),
            kind: TokenKind::Keyword,
        }];
    }
    if trimmed.starts_with("```") {
        return vec![HighlightSpan {
            start: 0,
            end: line.len(),
            kind: TokenKind::Attribute,
        }];
    }
    if trimmed.starts_with('>') {
        return vec![HighlightSpan {
            start: 0,
            end: line.len(),
            kind: TokenKind::Comment,
        }];
    }
    vec![HighlightSpan {
        start: 0,
        end: line.len(),
        kind: TokenKind::Plain,
    }]
}

fn highlight_diff_line(line: &str) -> Vec<HighlightSpan> {
    let kind = if line.starts_with("@@") {
        TokenKind::Attribute
    } else if line.starts_with('+') {
        TokenKind::StringLit
    } else if line.starts_with('-') {
        TokenKind::ControlFlow
    } else {
        TokenKind::Plain
    };
    vec![HighlightSpan {
        start: 0,
        end: line.len(),
        kind,
    }]
}

fn classify_word(lang: LanguageId, word: &str, is_call: bool, is_macro: bool) -> TokenKind {
    if is_macro {
        return TokenKind::Attribute;
    }
    if matches!(
        word,
        "true" | "false" | "null" | "None" | "True" | "False" | "nil" | "undefined" | "NaN"
    ) {
        return TokenKind::Constant;
    }
    if is_control_flow(lang, word) {
        return TokenKind::ControlFlow;
    }
    if is_keyword(lang, word) {
        return TokenKind::Keyword;
    }
    if is_builtin_type(lang, word) {
        return TokenKind::TypeName;
    }
    if is_call {
        return TokenKind::Function;
    }
    if word.chars().next().is_some_and(char::is_uppercase) && word.chars().any(char::is_lowercase) {
        return TokenKind::TypeName;
    }
    if word.len() > 1
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return TokenKind::Constant;
    }
    TokenKind::Plain
}

fn is_control_flow(lang: LanguageId, word: &str) -> bool {
    match lang {
        LanguageId::Sql => matches!(
            word.to_ascii_uppercase().as_str(),
            "WHERE" | "WHEN" | "THEN" | "ELSE" | "CASE" | "END" | "RETURN"
        ),
        LanguageId::Dockerfile => matches!(
            word.to_ascii_uppercase().as_str(),
            "FROM" | "RUN" | "CMD" | "ENTRYPOINT" | "COPY" | "ADD" | "WORKDIR" | "ENV" | "ARG"
                | "EXPOSE" | "USER" | "HEALTHCHECK" | "LABEL" | "VOLUME"
        ),
        _ => matches!(
            word,
            "if" | "else"
                | "match"
                | "switch"
                | "case"
                | "when"
                | "for"
                | "while"
                | "loop"
                | "break"
                | "continue"
                | "return"
                | "yield"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "throws"
                | "raise"
                | "await"
                | "async"
                | "elif"
                | "defer"
                | "go"
                | "select"
                | "do"
                | "done"
                | "fi"
                | "then"
                | "elsif"
                | "unless"
                | "rescue"
                | "ensure"
        ),
    }
}

const UNIVERSAL_CODE_KEYWORDS: &[&str] = &[
    "fn", "func", "function", "def", "class", "struct", "enum", "trait", "impl", "interface",
    "record", "object", "type", "let", "mut", "const", "var", "val", "static", "pub", "public",
    "private", "protected", "internal", "package", "import", "export", "from", "use", "mod",
    "module", "namespace", "using", "extends", "implements", "new", "this", "self", "Self",
    "super", "where", "in", "of", "as", "is", "final", "abstract", "override", "virtual", "sealed",
    "data", "fun", "suspend", "inline", "extern", "unsafe", "readonly", "default", "void", "auto",
    "template", "typename", "constexpr", "sizeof", "typedef", "union", "end", "begin", "require",
    "include", "echo", "local", "export", "resource", "provider", "variable", "output", "locals",
    "model", "datasource", "generator", "service", "rpc", "message", "syntax", "option", "query",
    "mutation", "subscription", "schema", "fragment", "server", "location", "upstream", "proxy_pass",
    "pipeline", "agent", "stages", "stage", "steps", "post", "environment", "with", "lambda",
    "pass", "del", "global", "nonlocal", "and", "or", "not", "chan", "map", "range", "fallthrough",
    "comptime", "errdefer", "orelse", "actor", "protocol", "extension", "guard", "inout", "ref",
    "move", "dyn", "crate", "companion", "open", "late", "mixin", "typedef", "part", "library",
];

const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE",
    "INDEX", "ALTER", "DROP", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "ON", "GROUP", "ORDER",
    "BY", "LIMIT", "OFFSET", "HAVING", "DISTINCT", "AS", "AND", "OR", "NOT", "NULL", "PRIMARY",
    "FOREIGN", "REFERENCES", "KEY", "UNIQUE", "DEFAULT", "CONSTRAINT", "EXTENSION", "EXISTS",
    "CASCADE", "RETURNING", "WITH", "UNION", "ALL",
];

fn is_keyword(lang: LanguageId, word: &str) -> bool {
    match lang {
        LanguageId::Sql => SQL_KEYWORDS.contains(&word.to_ascii_uppercase().as_str()),
        LanguageId::Json | LanguageId::PlainText => false,
        _ => UNIVERSAL_CODE_KEYWORDS.contains(&word),
    }
}

fn is_builtin_type(lang: LanguageId, word: &str) -> bool {
    if lang == LanguageId::Json || lang == LanguageId::PlainText {
        return false;
    }
    matches!(
        word,
        "bool"
            | "boolean"
            | "Boolean"
            | "char"
            | "str"
            | "string"
            | "String"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "f32"
            | "f64"
            | "int"
            | "Int"
            | "long"
            | "Long"
            | "short"
            | "byte"
            | "float"
            | "Float"
            | "double"
            | "Double"
            | "number"
            | "any"
            | "unknown"
            | "never"
            | "void"
            | "Unit"
            | "Vec"
            | "Option"
            | "Result"
            | "List"
            | "Map"
            | "Set"
            | "Promise"
            | "Record"
            | "list"
            | "dict"
            | "set"
            | "tuple"
            | "bytes"
            | "error"
            | "rune"
            | "uint"
            | "int32"
            | "int64"
            | "uint32"
            | "uint64"
            | "float32"
            | "float64"
            | "UUID"
            | "TIMESTAMPTZ"
            | "VARCHAR"
            | "TEXT"
            | "INTEGER"
            | "BIGINT"
            | "BOOLEAN"
    )
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn next_char_len(s: &str, idx: usize) -> usize {
    s[idx..].chars().next().map_or(1, char::len_utf8)
}

fn push_span(spans: &mut Vec<HighlightSpan>, start: usize, end: usize, kind: TokenKind) {
    if start >= end {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.kind == kind
        && last.end == start
    {
        last.end = end;
        return;
    }
    spans.push(HighlightSpan { start, end, kind });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn detects_universal_languages_filenames_and_shebangs() {
        assert_eq!(LanguageId::from_path(Some(Path::new("main.rs"))), LanguageId::Rust);
        assert_eq!(LanguageId::from_path(Some(Path::new("App.java"))), LanguageId::Java);
        assert_eq!(LanguageId::from_path(Some(Path::new("Build.kt"))), LanguageId::Kotlin);
        assert_eq!(LanguageId::from_path(Some(Path::new("chat.ts"))), LanguageId::TypeScript);
        assert_eq!(LanguageId::from_path(Some(Path::new("App.tsx"))), LanguageId::Tsx);
        assert_eq!(LanguageId::from_path(Some(Path::new("App.vue"))), LanguageId::Vue);
        assert_eq!(LanguageId::from_path(Some(Path::new("Page.svelte"))), LanguageId::Svelte);
        assert_eq!(LanguageId::from_path(Some(Path::new("server.go"))), LanguageId::Go);
        assert_eq!(LanguageId::from_path(Some(Path::new("Program.cs"))), LanguageId::CSharp);
        assert_eq!(LanguageId::from_path(Some(Path::new("main.cpp"))), LanguageId::Cpp);
        assert_eq!(LanguageId::from_path(Some(Path::new("index.php"))), LanguageId::Php);
        assert_eq!(LanguageId::from_path(Some(Path::new("main.dart"))), LanguageId::Dart);
        assert_eq!(LanguageId::from_path(Some(Path::new("Dockerfile"))), LanguageId::Dockerfile);
        assert_eq!(LanguageId::from_path(Some(Path::new("Jenkinsfile"))), LanguageId::Groovy);
        assert_eq!(LanguageId::from_path(Some(Path::new("main.tf"))), LanguageId::Terraform);
        assert_eq!(LanguageId::from_path(Some(Path::new("schema.prisma"))), LanguageId::Prisma);
        assert_eq!(LanguageId::from_path(Some(Path::new("api.nginx.conf"))), LanguageId::Nginx);
        assert_eq!(
            LanguageId::detect(Some(Path::new("script")), Some("#!/usr/bin/env python3")),
            LanguageId::Python
        );
        assert_eq!(
            LanguageId::detect(Some(Path::new("run")), Some("#!/bin/bash")),
            LanguageId::Shell
        );
    }

    #[test]
    fn detects_frameworks_from_file_and_workspace_root() {
        assert_eq!(
            detect_file_framework(Some(Path::new("App.java")), "@SpringBootApplication\nclass App {}"),
            Some(FrameworkId::SpringBoot)
        );
        assert_eq!(
            detect_file_framework(Some(Path::new("app.ts")), "import { Component } from '@angular/core';"),
            Some(FrameworkId::Angular)
        );
        assert_eq!(
            detect_file_framework(Some(Path::new("api.py")), "from fastapi import FastAPI"),
            Some(FrameworkId::FastApi)
        );
        assert_eq!(
            detect_file_framework(Some(Path::new("Jenkinsfile")), "pipeline {}"),
            Some(FrameworkId::Jenkins)
        );
    }

    #[test]
    fn highlights_rust_keywords_macros_strings_and_nested_block_comments() {
        let line = "#[derive(Debug)] fn main() { println!(\"ação\"); /* a /* b */";
        let (spans, state) = highlight_line(LanguageId::Rust, line, LexerState::default());
        assert_eq!(state.block_comment_depth, 1);
        assert!(spans.iter().any(|s| s.kind == TokenKind::Attribute && &line[s.start..s.end] == "#[derive(Debug)]"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword && &line[s.start..s.end] == "fn"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Function && &line[s.start..s.end] == "main"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Attribute && &line[s.start..s.end] == "println!"));
        assert!(spans.iter().any(|s| s.kind == TokenKind::StringLit && &line[s.start..s.end] == "\"ação\""));

        let line2 = "still comment */ let x: usize = 42;";
        let (spans2, state2) = highlight_line(LanguageId::Rust, line2, state);
        assert_eq!(state2.block_comment_depth, 0);
        assert_eq!(spans2[0].kind, TokenKind::Comment);
        assert!(spans2.iter().any(|s| s.kind == TokenKind::TypeName && &line2[s.start..s.end] == "usize"));
        assert!(spans2.iter().any(|s| s.kind == TokenKind::Number && &line2[s.start..s.end] == "42"));
    }

    #[test]
    fn handles_unicode_safely_and_highlights_1000_lines_under_100ms() {
        let sample = "pub fn processar(texto: &str) -> Result<usize, String> { /* comentário ação */ Ok(texto.len()) }";
        let start = Instant::now();
        let mut total_spans = 0usize;
        for _ in 0..1_000 {
            let (spans, _) = highlight_line(LanguageId::Rust, sample, LexerState::default());
            for sp in &spans {
                assert!(sample.is_char_boundary(sp.start));
                assert!(sample.is_char_boundary(sp.end));
            }
            total_spans += spans.len();
        }
        let elapsed = start.elapsed();
        assert!(total_spans > 1_000);
        assert!(elapsed.as_millis() < 100, "1000-line highlight took too long: {elapsed:?}");
    }

    #[test]
    fn extracts_outline_symbols_for_code_and_markdown() {
        let rust_code = "pub struct Engine {}\nimpl Engine {\n    pub fn start() {}\n}\n";
        let syms = extract_outline_symbols(LanguageId::Rust, rust_code);
        assert!(syms.iter().any(|s| s.kind == SymbolKind::Type && s.name == "Engine"));
        assert!(syms.iter().any(|s| s.kind == SymbolKind::Function && s.name == "start"));

        let md = "# Guia\n## Instalacao\nTexto normal\n";
        let md_syms = extract_outline_symbols(LanguageId::Markdown, md);
        assert_eq!(md_syms.len(), 2);
        assert_eq!(md_syms[0].name, "Guia");
        assert_eq!(md_syms[1].name, "Instalacao");
    }
}
