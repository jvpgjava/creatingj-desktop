use ropey::Rope;
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use thiserror::Error;

const MAX_HISTORY_ENTRIES: usize = 512;

#[derive(Debug, Error)]
pub enum BufferError {
    #[error("Erro de I/O no buffer: {0}")]
    Io(#[from] std::io::Error),
    #[error("Índice de caractere fora dos limites: {index} (len = {len})")]
    OutOfBounds { index: usize, len: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn as_label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }

    pub fn detect(raw: &str) -> Self {
        if raw.contains("\r\n") {
            Self::CrLf
        } else {
            Self::Lf
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

impl TextRange {
    pub fn normalized(a: usize, b: usize) -> Self {
        if a <= b {
            Self { start: a, end: b }
        } else {
            Self { start: b, end: a }
        }
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }

    pub fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

#[derive(Debug, Clone)]
struct EditRecord {
    start_char: usize,
    removed_text: String,
    inserted_text: String,
}

#[derive(Debug, Clone)]
pub struct TextBuffer {
    rope: Rope,
    line_ending: LineEnding,
    undo_stack: VecDeque<EditRecord>,
    redo_stack: Vec<EditRecord>,
    version: u64,
    saved_version: u64,
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextBuffer {
    pub fn new() -> Self {
        Self {
            rope: Rope::new(),
            line_ending: LineEnding::Lf,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            version: 0,
            saved_version: 0,
        }
    }

    pub fn from_raw_text(raw: &str) -> Self {
        let line_ending = LineEnding::detect(raw);
        let normalized = normalize_to_lf(raw);
        Self {
            rope: Rope::from_str(&normalized),
            line_ending,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            version: 0,
            saved_version: 0,
        }
    }

    pub fn from_file(path: &Path) -> Result<Self, BufferError> {
        let raw = fs::read_to_string(path)?;
        Ok(Self::from_raw_text(&raw))
    }

    pub fn save_atomic(&mut self, path: &Path) -> Result<(), BufferError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let disk_text = self.to_disk_string();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("buffer");
        let tmp_path = path.with_file_name(format!(".{file_name}.creatingj.tmp"));
        fs::write(&tmp_path, disk_text.as_bytes())?;
        fs::rename(&tmp_path, path)?;
        self.saved_version = self.version;
        Ok(())
    }

    pub fn to_disk_string(&self) -> String {
        let lf = self.rope.to_string();
        match self.line_ending {
            LineEnding::Lf => lf,
            LineEnding::CrLf => lf.replace('\n', "\r\n"),
        }
    }

    pub fn to_lf_string(&self) -> String {
        self.rope.to_string()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn set_line_ending(&mut self, ending: LineEnding) {
        if self.line_ending != ending {
            self.line_ending = ending;
            self.version = self.version.saturating_add(1);
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    pub fn mark_clean(&mut self) {
        self.saved_version = self.version;
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn len_lines(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }

    pub fn line_text_without_newline(&self, line_idx: usize) -> String {
        if line_idx >= self.rope.len_lines() {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let mut s = slice.to_string();
        if s.ends_with('\n') {
            s.pop();
        }
        if s.ends_with('\r') {
            s.pop();
        }
        s
    }

    pub fn line_len_chars_without_newline(&self, line_idx: usize) -> usize {
        if line_idx >= self.rope.len_lines() {
            return 0;
        }
        let slice = self.rope.line(line_idx);
        let mut len = slice.len_chars();
        if len > 0 && slice.char(len - 1) == '\n' {
            len -= 1;
        }
        if len > 0 && slice.char(len - 1) == '\r' {
            len -= 1;
        }
        len
    }

    pub fn visible_lines(&self, start_line: usize, count: usize) -> Vec<(usize, String)> {
        let total = self.len_lines();
        if start_line >= total || count == 0 {
            return Vec::new();
        }
        let end = start_line.saturating_add(count).min(total);
        let mut out = Vec::with_capacity(end - start_line);
        for idx in start_line..end {
            out.push((idx, self.line_text_without_newline(idx)));
        }
        out
    }

    pub fn slice_chars(&self, range: TextRange) -> String {
        let len = self.len_chars();
        let start = range.start.min(len);
        let end = range.end.min(len);
        if start >= end {
            return String::new();
        }
        self.rope.slice(start..end).to_string()
    }

    pub fn char_to_point(&self, char_idx: usize) -> Point {
        let clamped = char_idx.min(self.len_chars());
        let line = self.rope.char_to_line(clamped);
        let line_start = self.rope.line_to_char(line);
        Point {
            line,
            col: clamped.saturating_sub(line_start),
        }
    }

    pub fn point_to_char(&self, point: Point) -> usize {
        let max_line = self.len_lines().saturating_sub(1);
        let line = point.line.min(max_line);
        let line_start = self.rope.line_to_char(line);
        let line_len = self.line_len_chars_without_newline(line);
        line_start + point.col.min(line_len)
    }

    pub fn line_to_char(&self, line_idx: usize) -> usize {
        let clamped = line_idx.min(self.len_lines().saturating_sub(1));
        self.rope.line_to_char(clamped)
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) -> Result<usize, BufferError> {
        self.replace(TextRange::normalized(char_idx, char_idx), text)
    }

    pub fn delete(&mut self, range: TextRange) -> Result<usize, BufferError> {
        self.replace(range, "")
    }

    pub fn replace(&mut self, range: TextRange, text: &str) -> Result<usize, BufferError> {
        let len = self.len_chars();
        if range.start > len || range.end > len || range.start > range.end {
            return Err(BufferError::OutOfBounds {
                index: range.end.max(range.start),
                len,
            });
        }

        let normalized = normalize_to_lf(text);
        if range.is_empty() && normalized.is_empty() {
            return Ok(range.start);
        }

        let removed = if range.is_empty() {
            String::new()
        } else {
            self.rope.slice(range.start..range.end).to_string()
        };

        if !range.is_empty() {
            self.rope.remove(range.start..range.end);
        }
        if !normalized.is_empty() {
            self.rope.insert(range.start, &normalized);
        }

        let new_cursor = range.start + normalized.chars().count();
        self.push_undo(EditRecord {
            start_char: range.start,
            removed_text: removed,
            inserted_text: normalized,
        });
        self.redo_stack.clear();
        self.version = self.version.saturating_add(1);
        Ok(new_cursor)
    }

    pub fn undo(&mut self) -> Option<usize> {
        let record = self.undo_stack.pop_back()?;
        let inserted_len = record.inserted_text.chars().count();
        if inserted_len > 0 {
            self.rope
                .remove(record.start_char..record.start_char + inserted_len);
        }
        if !record.removed_text.is_empty() {
            self.rope.insert(record.start_char, &record.removed_text);
        }
        let cursor = record.start_char + record.removed_text.chars().count();
        self.redo_stack.push(record);
        self.version = self.version.saturating_add(1);
        Some(cursor)
    }

    pub fn redo(&mut self) -> Option<usize> {
        let record = self.redo_stack.pop()?;
        let removed_len = record.removed_text.chars().count();
        if removed_len > 0 {
            self.rope
                .remove(record.start_char..record.start_char + removed_len);
        }
        if !record.inserted_text.is_empty() {
            self.rope.insert(record.start_char, &record.inserted_text);
        }
        let cursor = record.start_char + record.inserted_text.chars().count();
        self.push_undo(record);
        self.version = self.version.saturating_add(1);
        Some(cursor)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn push_undo(&mut self, record: EditRecord) {
        if self.undo_stack.len() == MAX_HISTORY_ENTRIES {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(record);
    }
}

fn normalize_to_lf(raw: &str) -> String {
    if raw.contains('\r') {
        raw.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        raw.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::time::Instant;

    #[test]
    fn preserves_crlf_line_endings_across_atomic_save_and_reload() {
        let dir = std::env::temp_dir().join(format!("creatingj-buf-{}", std::process::id()));
        let path = dir.join("sample.txt");

        let mut buf = TextBuffer::from_raw_text("linha 1\r\nlinha 2\r\n");
        assert_eq!(buf.line_ending(), LineEnding::CrLf);
        buf.insert(buf.len_chars(), "ação final\r\n")
            .expect("insert should succeed");
        assert!(buf.is_dirty());

        buf.save_atomic(&path).expect("atomic save should succeed");
        assert!(!buf.is_dirty());

        let raw_on_disk = fs::read_to_string(&path).expect("read should succeed");
        assert_eq!(raw_on_disk, "linha 1\r\nlinha 2\r\nação final\r\n");

        let reloaded = TextBuffer::from_file(&path).expect("reload should succeed");
        assert_eq!(reloaded.line_ending(), LineEnding::CrLf);
        assert_eq!(reloaded.to_disk_string(), raw_on_disk);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn handles_unicode_empty_and_very_long_lines() {
        let mut buf = TextBuffer::new();
        assert!(buf.is_empty());
        assert_eq!(buf.len_lines(), 1);
        assert_eq!(buf.char_to_point(0), Point { line: 0, col: 0 });

        let long_line = "ação日本語".repeat(500);
        buf.insert(0, &long_line).expect("insert long line");
        assert_eq!(buf.len_lines(), 1);
        assert_eq!(
            buf.line_len_chars_without_newline(0),
            long_line.chars().count()
        );

        let mid = long_line.chars().count() / 2;
        buf.insert(mid, "\n").expect("split long line");
        assert_eq!(buf.len_lines(), 2);

        buf.undo();
        assert_eq!(buf.to_lf_string(), long_line);
        buf.redo();
        assert_eq!(buf.len_lines(), 2);
    }

    #[test]
    fn viewport_slice_on_100k_lines_remains_fast() {
        let mut raw = String::with_capacity(2_400_000);
        for i in 0..100_000 {
            raw.push_str("fn line_");
            raw.push_str(&i.to_string());
            raw.push_str("() { let x = 42; }\n");
        }
        let mut buf = TextBuffer::from_raw_text(&raw);
        let start = Instant::now();
        let slice = buf.visible_lines(50_000, 40);
        let mid_char = buf.line_to_char(50_000);
        buf.insert(mid_char, "// edited\n").expect("mid insert");
        let elapsed = start.elapsed();

        assert_eq!(slice.len(), 40);
        assert!(slice[0].1.contains("line_50000"));
        assert!(
            elapsed.as_millis() < 250,
            "viewport + mid insert took too long: {elapsed:?}"
        );
    }

    proptest! {
        #[test]
        fn random_edits_undo_and_redo_match_reference_string(
            initial in "[a-zA-Z0-9 áéíóúç\n]{0,64}",
            ops in proptest::collection::vec((0usize..128, 0usize..16, "[a-zçã\n]{0,12}"), 1..40)
        ) {
            let mut buf = TextBuffer::from_raw_text(&initial);
            let mut reference: Vec<char> = buf.to_lf_string().chars().collect();
            let original = buf.to_lf_string();
            let mut applied = 0usize;

            for (raw_pos, raw_del, insert_str) in ops {
                let len = reference.len();
                let start = raw_pos % (len + 1);
                let end = (start + (raw_del % (len - start + 1))).min(len);
                let range = TextRange::normalized(start, end);
                if range.is_empty() && insert_str.is_empty() {
                    continue;
                }

                buf.replace(range, &insert_str).expect("replace valid");
                reference.splice(start..end, insert_str.chars());
                applied += 1;

                let expected: String = reference.iter().collect();
                prop_assert_eq!(buf.to_lf_string(), expected);
            }

            let final_text = buf.to_lf_string();
            for _ in 0..applied {
                prop_assert!(buf.undo().is_some());
            }
            prop_assert_eq!(buf.to_lf_string(), original);

            for _ in 0..applied {
                prop_assert!(buf.redo().is_some());
            }
            prop_assert_eq!(buf.to_lf_string(), final_text);
        }
    }
}
