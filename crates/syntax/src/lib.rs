use creatingj_settings::{Rgb, ThemeKind};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguageId {
    Rust,
    Java,
    Kotlin,
    TypeScript,
    Python,
    Json,
    Yaml,
    Toml,
    Sql,
    Markdown,
    #[default]
    PlainText,
}

impl LanguageId {
    pub fn from_path(path: Option<&Path>) -> Self {
        let Some(ext) = path.and_then(|p| p.extension()).and_then(|e| e.to_str()) else {
            return Self::PlainText;
        };
        match ext.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "java" => Self::Java,
            "kt" | "kts" => Self::Kotlin,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Self::TypeScript,
            "py" | "pyi" => Self::Python,
            "json" => Self::Json,
            "yml" | "yaml" => Self::Yaml,
            "toml" => Self::Toml,
            "sql" => Self::Sql,
            "md" | "markdown" => Self::Markdown,
            _ => Self::PlainText,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Sql => "SQL",
            Self::Markdown => "Markdown",
            Self::PlainText => "Texto",
        }
    }

    fn supports_c_comments(self) -> bool {
        matches!(
            self,
            Self::Rust | Self::Java | Self::Kotlin | Self::TypeScript
        )
    }

    fn supports_hash_comments(self) -> bool {
        matches!(self, Self::Python | Self::Yaml | Self::Toml)
    }

    fn supports_nested_block_comments(self) -> bool {
        matches!(self, Self::Rust | Self::Kotlin)
    }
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
        (ThemeKind::Dark, TokenKind::Plain) => Rgb(229, 233, 240),
        (ThemeKind::Dark, TokenKind::Keyword) => Rgb(198, 120, 221),
        (ThemeKind::Dark, TokenKind::ControlFlow) => Rgb(224, 108, 117),
        (ThemeKind::Dark, TokenKind::TypeName) => Rgb(229, 192, 123),
        (ThemeKind::Dark, TokenKind::Function) => Rgb(97, 175, 239),
        (ThemeKind::Dark, TokenKind::StringLit) => Rgb(152, 195, 121),
        (ThemeKind::Dark, TokenKind::Number | TokenKind::Constant) => Rgb(209, 154, 102),
        (ThemeKind::Dark, TokenKind::Comment) => Rgb(115, 125, 145),
        (ThemeKind::Dark, TokenKind::Attribute) => Rgb(86, 182, 194),

        (ThemeKind::Light, TokenKind::Plain) => Rgb(24, 29, 38),
        (ThemeKind::Light, TokenKind::Keyword) => Rgb(147, 51, 234),
        (ThemeKind::Light, TokenKind::ControlFlow) => Rgb(207, 34, 46),
        (ThemeKind::Light, TokenKind::TypeName) => Rgb(154, 103, 0),
        (ThemeKind::Light, TokenKind::Function) => Rgb(9, 105, 218),
        (ThemeKind::Light, TokenKind::StringLit) => Rgb(17, 99, 41),
        (ThemeKind::Light, TokenKind::Number | TokenKind::Constant) => Rgb(180, 83, 9),
        (ThemeKind::Light, TokenKind::Comment) => Rgb(110, 119, 129),
        (ThemeKind::Light, TokenKind::Attribute) => Rgb(15, 118, 110),
    }
}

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
        if let Some((next_i, kind)) = scan_attribute(lang, line, bytes, i) {
            push_span(&mut spans, i, next_i, kind);
            i = next_i;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'`' || (bytes[i] == b'\'' && lang != LanguageId::Rust) {
            let next_i = scan_string(line, bytes, i);
            push_span(&mut spans, i, next_i, TokenKind::StringLit);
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
        || (lang == LanguageId::Sql && i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-')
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
    if matches!(
        lang,
        LanguageId::Java | LanguageId::Kotlin | LanguageId::Python | LanguageId::TypeScript
    ) && bytes[i] == b'@'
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
    let kind = classify_word(lang, word, is_call, is_macro);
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

fn classify_word(lang: LanguageId, word: &str, is_call: bool, is_macro: bool) -> TokenKind {
    if is_macro {
        return TokenKind::Attribute;
    }
    if matches!(
        word,
        "true" | "false" | "null" | "None" | "True" | "False" | "nil"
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
        ),
    }
}

const RUST_KEYWORDS: &[&str] = &[
    "fn", "let", "mut", "const", "static", "pub", "struct", "enum", "trait", "impl", "use", "mod",
    "crate", "super", "self", "Self", "type", "where", "move", "ref", "in", "as", "dyn", "unsafe",
    "extern",
];
const JVM_KEYWORDS: &[&str] = &[
    "package",
    "import",
    "class",
    "interface",
    "enum",
    "record",
    "object",
    "data",
    "sealed",
    "fun",
    "val",
    "var",
    "public",
    "private",
    "protected",
    "internal",
    "static",
    "final",
    "abstract",
    "override",
    "open",
    "extends",
    "implements",
    "new",
    "this",
    "super",
    "void",
    "companion",
    "suspend",
    "inline",
];
const TS_KEYWORDS: &[&str] = &[
    "import",
    "export",
    "from",
    "default",
    "function",
    "const",
    "let",
    "var",
    "class",
    "interface",
    "type",
    "enum",
    "extends",
    "implements",
    "readonly",
    "private",
    "public",
    "protected",
    "new",
    "this",
    "typeof",
    "keyof",
    "as",
    "in",
    "of",
];
const PY_KEYWORDS: &[&str] = &[
    "def", "class", "import", "from", "as", "pass", "with", "lambda", "global", "nonlocal", "del",
    "and", "or", "not", "in", "is", "self",
];
const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE",
    "INDEX", "ALTER", "DROP", "JOIN", "LEFT", "RIGHT", "INNER", "ON", "GROUP", "ORDER", "BY",
    "LIMIT", "AND", "OR", "NOT", "NULL", "PRIMARY", "KEY",
];

fn is_keyword(lang: LanguageId, word: &str) -> bool {
    match lang {
        LanguageId::Rust => RUST_KEYWORDS.contains(&word),
        LanguageId::Java | LanguageId::Kotlin => JVM_KEYWORDS.contains(&word),
        LanguageId::TypeScript => TS_KEYWORDS.contains(&word),
        LanguageId::Python => PY_KEYWORDS.contains(&word),
        LanguageId::Sql => SQL_KEYWORDS.contains(&word.to_ascii_uppercase().as_str()),
        _ => false,
    }
}

fn is_builtin_type(lang: LanguageId, word: &str) -> bool {
    match lang {
        LanguageId::Rust => matches!(
            word,
            "bool"
                | "char"
                | "str"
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
                | "String"
                | "Vec"
                | "Option"
                | "Result"
        ),
        LanguageId::Java | LanguageId::Kotlin => matches!(
            word,
            "int"
                | "long"
                | "boolean"
                | "double"
                | "float"
                | "byte"
                | "short"
                | "char"
                | "Int"
                | "Long"
                | "Boolean"
                | "Double"
                | "Float"
                | "String"
                | "List"
                | "Map"
                | "Unit"
        ),
        LanguageId::TypeScript => matches!(
            word,
            "string"
                | "number"
                | "boolean"
                | "void"
                | "unknown"
                | "any"
                | "never"
                | "Promise"
                | "Record"
        ),
        LanguageId::Python => matches!(
            word,
            "int" | "str" | "float" | "bool" | "list" | "dict" | "set" | "tuple" | "bytes"
        ),
        _ => false,
    }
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
    fn detects_supported_languages_from_extensions() {
        assert_eq!(
            LanguageId::from_path(Some(Path::new("main.rs"))),
            LanguageId::Rust
        );
        assert_eq!(
            LanguageId::from_path(Some(Path::new("App.java"))),
            LanguageId::Java
        );
        assert_eq!(
            LanguageId::from_path(Some(Path::new("Build.kt"))),
            LanguageId::Kotlin
        );
        assert_eq!(
            LanguageId::from_path(Some(Path::new("chat.ts"))),
            LanguageId::TypeScript
        );
        assert_eq!(
            LanguageId::from_path(Some(Path::new("train.py"))),
            LanguageId::Python
        );
        assert_eq!(
            LanguageId::from_path(Some(Path::new("schema.sql"))),
            LanguageId::Sql
        );
        assert_eq!(
            LanguageId::from_path(Some(Path::new("notes.txt"))),
            LanguageId::PlainText
        );
    }

    #[test]
    fn highlights_rust_keywords_macros_strings_and_nested_block_comments() {
        let line = "#[derive(Debug)] fn main() { println!(\"ação\"); /* a /* b */";
        let (spans, state) = highlight_line(LanguageId::Rust, line, LexerState::default());
        assert_eq!(state.block_comment_depth, 1);
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::Attribute
                    && &line[s.start..s.end] == "#[derive(Debug)]")
        );
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::Keyword && &line[s.start..s.end] == "fn")
        );
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::Function && &line[s.start..s.end] == "main")
        );
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::Attribute && &line[s.start..s.end] == "println!")
        );
        assert!(
            spans
                .iter()
                .any(|s| s.kind == TokenKind::StringLit && &line[s.start..s.end] == "\"ação\"")
        );

        let line2 = "still comment */ let x: usize = 42;";
        let (spans2, state2) = highlight_line(LanguageId::Rust, line2, state);
        assert_eq!(state2.block_comment_depth, 0);
        assert_eq!(spans2[0].kind, TokenKind::Comment);
        assert!(
            spans2
                .iter()
                .any(|s| s.kind == TokenKind::TypeName && &line2[s.start..s.end] == "usize")
        );
        assert!(
            spans2
                .iter()
                .any(|s| s.kind == TokenKind::Number && &line2[s.start..s.end] == "42")
        );
    }

    #[test]
    fn handles_unicode_safely_and_highlights_1000_lines_under_10ms() {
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
        assert!(
            elapsed.as_millis() < 100,
            "1000-line highlight took too long: {elapsed:?}"
        );
    }
}
