use creatingj_text_buffer::{BufferError, LineEnding, Point, TextBuffer, TextRange};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }

    pub fn range(self) -> TextRange {
        TextRange::normalized(self.anchor, self.head)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewportLine {
    pub line_idx: usize,
    pub text: String,
    pub is_cursor_line: bool,
}

#[derive(Debug, Clone)]
pub struct TextEditor {
    buffer: TextBuffer,
    file_path: Option<PathBuf>,
    selection: Selection,
    extra_selections: Vec<Selection>,
    preferred_col: Option<usize>,
}

impl Default for TextEditor {
    fn default() -> Self {
        Self::new_untitled()
    }
}

impl TextEditor {
    pub fn new_untitled() -> Self {
        Self {
            buffer: TextBuffer::new(),
            file_path: None,
            selection: Selection::caret(0),
            extra_selections: Vec::new(),
            preferred_col: None,
        }
    }

    pub fn from_text(text: &str, file_path: Option<PathBuf>) -> Self {
        Self {
            buffer: TextBuffer::from_raw_text(text),
            file_path,
            selection: Selection::caret(0),
            extra_selections: Vec::new(),
            preferred_col: None,
        }
    }

    pub fn open_file(path: PathBuf) -> Result<Self, BufferError> {
        let buffer = TextBuffer::from_file(&path)?;
        Ok(Self {
            buffer,
            file_path: Some(path),
            selection: Selection::caret(0),
            extra_selections: Vec::new(),
            preferred_col: None,
        })
    }

    pub fn save(&mut self) -> Result<bool, BufferError> {
        let Some(path) = self.file_path.clone() else {
            return Ok(false);
        };
        self.buffer.save_atomic(&path)?;
        Ok(true)
    }

    pub fn save_as(&mut self, path: PathBuf) -> Result<(), BufferError> {
        self.buffer.save_atomic(&path)?;
        self.file_path = Some(path);
        Ok(())
    }

    pub fn title(&self) -> String {
        self.file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map_or_else(|| "sem-titulo.txt".to_owned(), ToOwned::to_owned)
    }

    pub fn file_path(&self) -> Option<&Path> {
        self.file_path.as_deref()
    }

    pub fn buffer(&self) -> &TextBuffer {
        &self.buffer
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    pub fn extra_selections(&self) -> &[Selection] {
        &self.extra_selections
    }

    pub fn has_multi_cursor(&self) -> bool {
        !self.extra_selections.is_empty()
    }

    pub fn clear_extra_cursors(&mut self) {
        self.extra_selections.clear();
    }

    pub fn add_cursor_at_point(&mut self, point: Point) {
        let pos = self.buffer.point_to_char(point).min(self.buffer.len_chars());
        let sel = Selection::caret(pos);
        if sel != self.selection && !self.extra_selections.contains(&sel) && self.extra_selections.len() < 64 {
            self.extra_selections.push(sel);
        }
    }

    pub fn add_next_occurrence(&mut self) -> usize {
        if self.selection.is_empty() {
            let _ = self.select_current_word_or_next();
            return 1;
        }
        let needle = self.selected_text();
        if needle.is_empty() {
            return 1;
        }
        let full = self.buffer.to_lf_string();
        let last_end = self
            .extra_selections
            .iter()
            .map(|s| s.range().end)
            .max()
            .unwrap_or(self.selection.range().end)
            .max(self.selection.range().end);
        let after_byte = char_index_to_byte(&full, last_end);
        let found_byte = full[after_byte..]
            .find(&needle)
            .map(|rel| after_byte + rel)
            .or_else(|| full[..after_byte].find(&needle));
        if let Some(byte_pos) = found_byte {
            let char_start = full[..byte_pos].chars().count();
            let char_end = char_start + needle.chars().count();
            let next = Selection {
                anchor: char_start,
                head: char_end,
            };
            if next != self.selection
                && !self.extra_selections.contains(&next)
                && self.extra_selections.len() < 64
            {
                self.extra_selections.push(next);
            }
        }
        1 + self.extra_selections.len()
    }

    pub fn select_all_occurrences(&mut self) -> usize {
        if self.selection.is_empty() && !self.select_current_word_or_next() {
            return 0;
        }
        let needle = self.selected_text();
        if needle.is_empty() {
            return 0;
        }
        let full = self.buffer.to_lf_string();
        self.extra_selections.clear();
        let mut byte_off = 0;
        while let Some(rel) = full[byte_off..].find(&needle) {
            let abs = byte_off + rel;
            let c_start = full[..abs].chars().count();
            let c_end = c_start + needle.chars().count();
            let cand = Selection {
                anchor: c_start,
                head: c_end,
            };
            if cand != self.selection && self.extra_selections.len() < 64 {
                self.extra_selections.push(cand);
            }
            byte_off = abs + needle.len().max(1);
        }
        1 + self.extra_selections.len()
    }

    pub fn find_fold_end_line(&self, start_line: usize) -> Option<usize> {
        let total = self.buffer.len_lines();
        if start_line + 1 >= total {
            return None;
        }
        let line = self.buffer.line_text_without_newline(start_line);
        let trimmed = line.trim_end();
        if trimmed.ends_with('{') || trimmed.ends_with('(') || trimmed.ends_with('[') {
            let (open, close) = if trimmed.ends_with('{') {
                ('{', '}')
            } else if trimmed.ends_with('(') {
                ('(', ')')
            } else {
                ('[', ']')
            };
            let mut depth = 0i32;
            for ln in start_line..total.min(start_line + 400) {
                let text = self.buffer.line_text_without_newline(ln);
                for ch in text.chars() {
                    if ch == open {
                        depth += 1;
                    } else if ch == close {
                        depth -= 1;
                        if depth == 0 && ln > start_line {
                            return Some(ln);
                        }
                    }
                }
            }
            return None;
        }
        if trimmed.ends_with(':') {
            let base_indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let mut end_line = start_line;
            for ln in (start_line + 1)..total.min(start_line + 250) {
                let text = self.buffer.line_text_without_newline(ln);
                if text.trim().is_empty() {
                    continue;
                }
                let ind = text.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                if ind > base_indent {
                    end_line = ln;
                } else {
                    break;
                }
            }
            if end_line > start_line {
                return Some(end_line);
            }
        }
        None
    }

    pub fn is_dirty(&self) -> bool {
        self.buffer.is_dirty()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.buffer.line_ending()
    }

    pub fn toggle_line_ending(&mut self) -> LineEnding {
        let next = match self.buffer.line_ending() {
            LineEnding::Lf => LineEnding::CrLf,
            LineEnding::CrLf => LineEnding::Lf,
        };
        self.buffer.set_line_ending(next);
        next
    }

    pub fn len_lines(&self) -> usize {
        self.buffer.len_lines()
    }

    pub fn cursor_point(&self) -> Point {
        self.buffer.char_to_point(self.selection.head)
    }

    pub fn set_cursor_point(&mut self, point: Point, extend: bool) {
        let pos = self.buffer.point_to_char(point);
        self.set_cursor_char(pos, extend);
    }

    pub fn set_cursor_char(&mut self, pos: usize, extend: bool) {
        let clamped = pos.min(self.buffer.len_chars());
        if extend {
            self.selection.head = clamped;
        } else {
            self.selection = Selection::caret(clamped);
        }
        self.preferred_col = None;
    }

    pub fn select_all(&mut self) {
        self.selection = Selection {
            anchor: 0,
            head: self.buffer.len_chars(),
        };
        self.preferred_col = None;
    }

    pub fn selected_text(&self) -> String {
        if self.selection.is_empty() {
            return String::new();
        }
        self.buffer.slice_chars(self.selection.range())
    }

    pub fn insert_text(&mut self, text: &str) {
        if self.extra_selections.is_empty() {
            if let Ok(new_pos) = self.buffer.replace(self.selection.range(), text) {
                self.selection = Selection::caret(new_pos);
                self.preferred_col = None;
            }
            return;
        }
        let mut all: Vec<(bool, Selection)> = Vec::with_capacity(1 + self.extra_selections.len());
        all.push((true, self.selection));
        for &s in &self.extra_selections {
            all.push((false, s));
        }
        all.sort_by_key(|(_, s)| s.range().start);
        let text_len = text.chars().count();
        let mut updated = Vec::with_capacity(all.len());
        let mut delta: isize = 0;
        for (is_primary, sel) in all {
            let r = sel.range();
            let adj_start = r.start.saturating_add_signed(delta);
            let adj_end = r.end.saturating_add_signed(delta);
            let removed_len = adj_end.saturating_sub(adj_start);
            if let Ok(new_pos) = self
                .buffer
                .replace(TextRange::normalized(adj_start, adj_end), text)
            {
                delta += isize::try_from(text_len).unwrap_or(0)
                    - isize::try_from(removed_len).unwrap_or(0);
                updated.push((is_primary, Selection::caret(new_pos)));
            }
        }
        self.extra_selections.clear();
        for (is_primary, sel) in updated {
            if is_primary {
                self.selection = sel;
            } else {
                self.extra_selections.push(sel);
            }
        }
        self.preferred_col = None;
    }

    /// Inserts text with VS Code / `IntelliJ`-style auto-closing pairs & selection surround.
    pub fn insert_text_smart(&mut self, text: &str, auto_close_pairs: bool) {
        if !auto_close_pairs || !self.extra_selections.is_empty() || text.chars().count() != 1 {
            self.insert_text(text);
            return;
        }
        let Some(ch) = text.chars().next() else {
            return;
        };
        let closing_for = |c: char| match c {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            '"' => Some('"'),
            '\'' => Some('\''),
            '`' => Some('`'),
            _ => None,
        };

        if !self.selection.is_empty()
            && let Some(close) = closing_for(ch)
        {
            let selected = self.selected_text();
            let r = self.selection.range();
            let wrapped = format!("{ch}{selected}{close}");
            if self.buffer.replace(r, &wrapped).is_ok() {
                let inner_start = r.start + 1;
                let inner_end = inner_start + selected.chars().count();
                self.selection = Selection {
                    anchor: inner_start,
                    head: inner_end,
                };
                self.preferred_col = None;
            }
            return;
        }

        if matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`') {
            let pos = self.selection.head;
            if pos < self.buffer.len_chars()
                && self.buffer.slice_chars(TextRange::normalized(pos, pos + 1)) == ch.to_string()
            {
                self.selection = Selection::caret(pos + 1);
                self.preferred_col = None;
                return;
            }
        }

        if let Some(close) = closing_for(ch) {
            let pos = self.selection.head;
            let next_ch = if pos < self.buffer.len_chars() {
                self.buffer
                    .slice_chars(TextRange::normalized(pos, pos + 1))
                    .chars()
                    .next()
            } else {
                None
            };
            let allow_close = next_ch.is_none_or(|n| {
                n.is_whitespace() || matches!(n, ')' | ']' | '}' | ',' | ';' | ':')
            });
            if allow_close {
                let pair = format!("{ch}{close}");
                if let Ok(new_pos) = self.buffer.replace(self.selection.range(), &pair) {
                    self.selection = Selection::caret(new_pos.saturating_sub(1));
                    self.preferred_col = None;
                }
                return;
            }
        }

        self.insert_text(text);
    }

    /// Backspace that also removes matching auto-closed delimiter when deleting an empty pair.
    pub fn backspace_smart(&mut self, auto_close_pairs: bool) {
        if auto_close_pairs && self.extra_selections.is_empty() && self.selection.is_empty() {
            let pos = self.selection.head;
            if pos > 0 && pos < self.buffer.len_chars() {
                let pair = self
                    .buffer
                    .slice_chars(TextRange::normalized(pos - 1, pos + 1));
                if matches!(pair.as_str(), "()" | "[]" | "{}" | "\"\"" | "''" | "``") {
                    if self.buffer.delete(TextRange::normalized(pos - 1, pos + 1)).is_ok() {
                        self.selection = Selection::caret(pos - 1);
                        self.preferred_col = None;
                    }
                    return;
                }
            }
        }
        self.backspace();
    }

    pub fn insert_newline_with_indent(&mut self, tab_size: usize, insert_spaces: bool) {
        let pt = self.cursor_point();
        let current_line_text = self.buffer.line_text_without_newline(pt.line);
        let indent: String = current_line_text
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let before_cursor: String = current_line_text.chars().take(pt.col).collect();
        let trimmed_before = before_cursor.trim_end();
        let extra = trimmed_before.ends_with('{')
            || trimmed_before.ends_with(':')
            || trimmed_before.ends_with('(')
            || trimmed_before.ends_with('[');
        let mut insertion = String::with_capacity(1 + indent.len() + tab_size);
        insertion.push('\n');
        insertion.push_str(&indent);
        if extra {
            if insert_spaces {
                insertion.push_str(&" ".repeat(tab_size.clamp(1, 8)));
            } else {
                insertion.push('\t');
            }
        }
        self.insert_text(&insertion);
    }

    pub fn outdent_current_line(&mut self, tab_size: usize) {
        let line = self.cursor_point().line;
        let text = self.buffer.line_text_without_newline(line);
        let remove = if text.starts_with('\t') {
            1
        } else {
            text.chars()
                .take(tab_size.clamp(1, 8))
                .take_while(|&c| c == ' ')
                .count()
        };
        if remove == 0 {
            return;
        }
        let line_start = self.buffer.line_to_char(line);
        let old_head = self.selection.head;
        if self
            .buffer
            .delete(TextRange::normalized(line_start, line_start + remove))
            .is_ok()
        {
            let next_head = old_head.saturating_sub(remove).max(line_start);
            self.selection = Selection::caret(next_head.min(self.buffer.len_chars()));
            self.preferred_col = None;
        }
    }

    pub fn move_word_left(&mut self, extend: bool) {
        let mut pos = self.selection.head;
        if pos == 0 {
            return;
        }
        let text: Vec<char> = self.buffer.to_lf_string().chars().collect();
        pos = pos.min(text.len());
        while pos > 0 && !is_word_char(text[pos - 1]) {
            pos -= 1;
        }
        while pos > 0 && is_word_char(text[pos - 1]) {
            pos -= 1;
        }
        self.set_cursor_char(pos, extend);
    }

    pub fn move_word_right(&mut self, extend: bool) {
        let text: Vec<char> = self.buffer.to_lf_string().chars().collect();
        let mut pos = self.selection.head.min(text.len());
        while pos < text.len() && is_word_char(text[pos]) {
            pos += 1;
        }
        while pos < text.len() && !is_word_char(text[pos]) {
            pos += 1;
        }
        self.set_cursor_char(pos, extend);
    }

    pub fn delete_word_backward(&mut self) {
        if !self.selection.is_empty() {
            self.backspace();
            return;
        }
        let end = self.selection.head;
        self.move_word_left(false);
        let start = self.selection.head;
        if end > start
            && let Ok(pos) = self.buffer.delete(TextRange::normalized(start, end))
        {
            self.selection = Selection::caret(pos);
            self.preferred_col = None;
        }
    }

    pub fn move_doc_start(&mut self, extend: bool) {
        self.set_cursor_char(0, extend);
    }

    pub fn move_doc_end(&mut self, extend: bool) {
        let end = self.buffer.len_chars();
        self.set_cursor_char(end, extend);
    }

    pub fn duplicate_current_line(&mut self) {
        let pt = self.cursor_point();
        let line_text = self.buffer.line_text_without_newline(pt.line);
        let line_end = self.buffer.line_to_char(pt.line) + line_text.chars().count();
        let insert = format!("\n{line_text}");
        if self
            .buffer
            .replace(TextRange::normalized(line_end, line_end), &insert)
            .is_ok()
        {
            self.set_cursor_point(
                Point {
                    line: pt.line + 1,
                    col: pt.col,
                },
                false,
            );
        }
    }

    pub fn delete_current_line(&mut self) {
        let pt = self.cursor_point();
        let line_start = self.buffer.line_to_char(pt.line);
        let total = self.buffer.len_lines();
        let del_end = if pt.line + 1 < total {
            self.buffer.line_to_char(pt.line + 1)
        } else {
            self.buffer.len_chars()
        };
        let del_start = if pt.line + 1 == total && pt.line > 0 {
            line_start.saturating_sub(1)
        } else {
            line_start
        };
        if let Ok(pos) = self.buffer.delete(TextRange::normalized(del_start, del_end)) {
            self.selection = Selection::caret(pos.min(self.buffer.len_chars()));
            self.preferred_col = None;
        }
    }

    pub fn move_current_line_up(&mut self) {
        let pt = self.cursor_point();
        if pt.line == 0 {
            return;
        }
        let prev = self.buffer.line_text_without_newline(pt.line - 1);
        let curr = self.buffer.line_text_without_newline(pt.line);
        let start = self.buffer.line_to_char(pt.line - 1);
        let end = self.buffer.line_to_char(pt.line) + curr.chars().count();
        let swapped = format!("{curr}\n{prev}");
        if self
            .buffer
            .replace(TextRange::normalized(start, end), &swapped)
            .is_ok()
        {
            self.set_cursor_point(
                Point {
                    line: pt.line - 1,
                    col: pt.col,
                },
                false,
            );
        }
    }

    pub fn move_current_line_down(&mut self) {
        let pt = self.cursor_point();
        if pt.line + 1 >= self.buffer.len_lines() {
            return;
        }
        let curr = self.buffer.line_text_without_newline(pt.line);
        let next = self.buffer.line_text_without_newline(pt.line + 1);
        let start = self.buffer.line_to_char(pt.line);
        let end = self.buffer.line_to_char(pt.line + 1) + next.chars().count();
        let swapped = format!("{next}\n{curr}");
        if self
            .buffer
            .replace(TextRange::normalized(start, end), &swapped)
            .is_ok()
        {
            self.set_cursor_point(
                Point {
                    line: pt.line + 1,
                    col: pt.col,
                },
                false,
            );
        }
    }

    pub fn toggle_line_comment(&mut self, prefix: &str) {
        let range = self.selection.range();
        let start_line = self.buffer.char_to_point(range.start).line;
        let end_line = self.buffer.char_to_point(range.end).line;
        let with_space = format!("{prefix} ");
        let mut all_commented = true;
        for line_idx in start_line..=end_line {
            let text = self.buffer.line_text_without_newline(line_idx);
            let trimmed = text.trim_start();
            if !trimmed.is_empty() && !trimmed.starts_with(prefix) {
                all_commented = false;
                break;
            }
        }
        for line_idx in (start_line..=end_line).rev() {
            let text = self.buffer.line_text_without_newline(line_idx);
            let indent_chars = text.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let line_start = self.buffer.line_to_char(line_idx);
            let trimmed = text.trim_start();
            if trimmed.is_empty() {
                continue;
            }
            if all_commented {
                let remove_len = if trimmed.starts_with(&with_space) {
                    with_space.chars().count()
                } else {
                    prefix.chars().count()
                };
                let from = line_start + indent_chars;
                let _ = self.buffer.delete(TextRange::normalized(from, from + remove_len));
            } else {
                let at = line_start + indent_chars;
                let _ = self.buffer.replace(TextRange::normalized(at, at), &with_space);
            }
        }
        self.selection = Selection::caret(self.selection.head.min(self.buffer.len_chars()));
        self.preferred_col = None;
    }

    pub fn select_current_word_or_next(&mut self) -> bool {
        if self.selection.is_empty() {
            let pt = self.cursor_point();
            let line = self.buffer.line_text_without_newline(pt.line);
            let chars: Vec<char> = line.chars().collect();
            if chars.is_empty() {
                return false;
            }
            let idx = pt.col.min(chars.len().saturating_sub(1));
            if !is_word_char(chars[idx]) {
                return false;
            }
            let mut start = idx;
            while start > 0 && is_word_char(chars[start - 1]) {
                start -= 1;
            }
            let mut end = idx + 1;
            while end < chars.len() && is_word_char(chars[end]) {
                end += 1;
            }
            self.set_cursor_point(Point { line: pt.line, col: start }, false);
            self.set_cursor_point(Point { line: pt.line, col: end }, true);
            return true;
        }

        let needle = self.selected_text();
        if needle.is_empty() {
            return false;
        }
        let full = self.buffer.to_lf_string();
        let after_char = self.selection.range().end;
        let after_byte = char_index_to_byte(&full, after_char);
        let found_byte = full[after_byte..]
            .find(&needle)
            .map(|rel| after_byte + rel)
            .or_else(|| full[..after_byte].find(&needle));
        if let Some(byte_pos) = found_byte {
            let char_start = full[..byte_pos].chars().count();
            let char_end = char_start + needle.chars().count();
            self.selection = Selection {
                anchor: char_start,
                head: char_end,
            };
            self.preferred_col = None;
            true
        } else {
            false
        }
    }

    pub fn replace_all_occurrences(&mut self, query: &str, replacement: &str, case_sensitive: bool) -> usize {
        if query.is_empty() {
            return 0;
        }
        let full = self.buffer.to_lf_string();
        let (haystack, needle) = if case_sensitive {
            (full.clone(), query.to_owned())
        } else {
            (full.to_ascii_lowercase(), query.to_ascii_lowercase())
        };
        let mut ranges = Vec::new();
        let mut byte_off = 0;
        while let Some(rel) = haystack[byte_off..].find(&needle) {
            let abs = byte_off + rel;
            let c_start = haystack[..abs].chars().count();
            let c_end = c_start + query.chars().count();
            ranges.push(TextRange::normalized(c_start, c_end));
            byte_off = abs + needle.len().max(1);
        }
        let count = ranges.len();
        for r in ranges.into_iter().rev() {
            let _ = self.buffer.replace(r, replacement);
        }
        if count > 0 {
            self.selection = Selection::caret(self.selection.head.min(self.buffer.len_chars()));
            self.preferred_col = None;
        }
        count
    }

    pub fn matching_bracket_pair(&self) -> Option<(Point, Point)> {
        let full = self.buffer.to_lf_string();
        let chars: Vec<char> = full.chars().collect();
        if chars.is_empty() {
            return None;
        }
        let head = self.selection.head.min(chars.len());
        let candidates = [
            (head < chars.len()).then_some(head),
            (head > 0).then_some(head - 1),
        ];
        for cand in candidates.into_iter().flatten() {
            let ch = chars[cand];
            let (open, close, forward) = match ch {
                '(' => ('(', ')', true),
                '[' => ('[', ']', true),
                '{' => ('{', '}', true),
                ')' => ('(', ')', false),
                ']' => ('[', ']', false),
                '}' => ('{', '}', false),
                _ => continue,
            };
            let mut depth = 0i32;
            let limit = 8_000usize;
            if forward {
                for (steps, &c) in chars[cand..].iter().enumerate().take(limit) {
                    if c == open {
                        depth += 1;
                    } else if c == close {
                        depth -= 1;
                        if depth == 0 {
                            let target = cand + steps;
                            return Some((
                                self.buffer.char_to_point(cand),
                                self.buffer.char_to_point(target),
                            ));
                        }
                    }
                }
            } else {
                let start = cand.saturating_sub(limit);
                for idx in (start..=cand).rev() {
                    if chars[idx] == close {
                        depth += 1;
                    } else if chars[idx] == open {
                        depth -= 1;
                        if depth == 0 {
                            return Some((
                                self.buffer.char_to_point(cand),
                                self.buffer.char_to_point(idx),
                            ));
                        }
                    }
                }
            }
        }
        None
    }

    pub fn insert_tab(&mut self, tab_size: usize, insert_spaces: bool) {
        if insert_spaces {
            let spaces = " ".repeat(tab_size.clamp(1, 8));
            self.insert_text(&spaces);
        } else {
            self.insert_text("\t");
        }
    }

    pub fn backspace(&mut self) {
        if !self.extra_selections.is_empty() {
            let mut all: Vec<(bool, Selection)> =
                Vec::with_capacity(1 + self.extra_selections.len());
            all.push((true, self.selection));
            for &s in &self.extra_selections {
                all.push((false, s));
            }
            all.sort_by_key(|(_, s)| s.range().start);
            let mut delta: isize = 0;
            let mut updated = Vec::with_capacity(all.len());
            for (is_primary, sel) in all {
                let r = sel.range();
                let start = r.start.saturating_add_signed(delta);
                let end = r.end.saturating_add_signed(delta);
                let (del_start, del_end) = if start == end {
                    if start == 0 {
                        updated.push((is_primary, Selection::caret(0)));
                        continue;
                    }
                    (start - 1, start)
                } else {
                    (start, end)
                };
                let removed = del_end.saturating_sub(del_start);
                if let Ok(pos) = self.buffer.delete(TextRange::normalized(del_start, del_end)) {
                    delta -= isize::try_from(removed).unwrap_or(0);
                    updated.push((is_primary, Selection::caret(pos)));
                }
            }
            self.extra_selections.clear();
            for (is_primary, sel) in updated {
                if is_primary {
                    self.selection = sel;
                } else {
                    self.extra_selections.push(sel);
                }
            }
            self.preferred_col = None;
            return;
        }
        if !self.selection.is_empty() {
            if let Ok(pos) = self.buffer.delete(self.selection.range()) {
                self.selection = Selection::caret(pos);
            }
            self.preferred_col = None;
            return;
        }
        if self.selection.head == 0 {
            return;
        }
        let range = TextRange::normalized(self.selection.head - 1, self.selection.head);
        if let Ok(pos) = self.buffer.delete(range) {
            self.selection = Selection::caret(pos);
        }
        self.preferred_col = None;
    }

    pub fn delete_forward(&mut self) {
        if !self.selection.is_empty() {
            if let Ok(pos) = self.buffer.delete(self.selection.range()) {
                self.selection = Selection::caret(pos);
            }
            self.preferred_col = None;
            return;
        }
        if self.selection.head >= self.buffer.len_chars() {
            return;
        }
        let range = TextRange::normalized(self.selection.head, self.selection.head + 1);
        if let Ok(pos) = self.buffer.delete(range) {
            self.selection = Selection::caret(pos);
        }
        self.preferred_col = None;
    }

    pub fn cut_selected(&mut self) -> Option<String> {
        if self.selection.is_empty() {
            return None;
        }
        let text = self.selected_text();
        if let Ok(pos) = self.buffer.delete(self.selection.range()) {
            self.selection = Selection::caret(pos);
        }
        self.preferred_col = None;
        Some(text)
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend && !self.selection.is_empty() {
            let start = self.selection.range().start;
            self.selection = Selection::caret(start);
            self.preferred_col = None;
            return;
        }
        let next = self.selection.head.saturating_sub(1);
        self.set_cursor_char(next, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend && !self.selection.is_empty() {
            let end = self.selection.range().end;
            self.selection = Selection::caret(end);
            self.preferred_col = None;
            return;
        }
        let next = (self.selection.head + 1).min(self.buffer.len_chars());
        self.set_cursor_char(next, extend);
    }

    pub fn move_up(&mut self, lines: usize, extend: bool) {
        let current = self.cursor_point();
        let target_col = self.preferred_col.unwrap_or(current.col);
        let target_line = current.line.saturating_sub(lines);
        let next = self.buffer.point_to_char(Point {
            line: target_line,
            col: target_col,
        });
        if extend {
            self.selection.head = next;
        } else {
            self.selection = Selection::caret(next);
        }
        self.preferred_col = Some(target_col);
    }

    pub fn move_down(&mut self, lines: usize, extend: bool) {
        let current = self.cursor_point();
        let target_col = self.preferred_col.unwrap_or(current.col);
        let max_line = self.buffer.len_lines().saturating_sub(1);
        let target_line = current.line.saturating_add(lines).min(max_line);
        let next = self.buffer.point_to_char(Point {
            line: target_line,
            col: target_col,
        });
        if extend {
            self.selection.head = next;
        } else {
            self.selection = Selection::caret(next);
        }
        self.preferred_col = Some(target_col);
    }

    pub fn move_line_start(&mut self, extend: bool) {
        let line = self.cursor_point().line;
        let pos = self.buffer.line_to_char(line);
        self.set_cursor_char(pos, extend);
    }

    pub fn move_line_end(&mut self, extend: bool) {
        let line = self.cursor_point().line;
        let line_len = self.buffer.line_len_chars_without_newline(line);
        let pos = self.buffer.line_to_char(line) + line_len;
        self.set_cursor_char(pos, extend);
    }

    pub fn undo(&mut self) -> bool {
        if let Some(cursor) = self.buffer.undo() {
            self.selection = Selection::caret(cursor.min(self.buffer.len_chars()));
            self.preferred_col = None;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(cursor) = self.buffer.redo() {
            self.selection = Selection::caret(cursor.min(self.buffer.len_chars()));
            self.preferred_col = None;
            true
        } else {
            false
        }
    }

    pub fn viewport_lines(&self, start_line: usize, count: usize) -> Vec<ViewportLine> {
        let cursor_line = self.cursor_point().line;
        self.buffer
            .visible_lines(start_line, count)
            .into_iter()
            .map(|(line_idx, text)| ViewportLine {
                line_idx,
                text,
                is_cursor_line: line_idx == cursor_line,
            })
            .collect()
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn char_index_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map_or(s.len(), |(byte_idx, _)| byte_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_insert_selection_cut_undo_redo_and_auto_indent() {
        let mut editor = TextEditor::from_text("fn main() {\n    let x = 1;\n}", None);
        editor.set_cursor_point(Point { line: 1, col: 14 }, false);
        editor.insert_newline_with_indent(4, true);
        editor.insert_text("let y = 2;");

        assert_eq!(
            editor.buffer().to_lf_string(),
            "fn main() {\n    let x = 1;\n    let y = 2;\n}"
        );

        editor.move_line_start(true);
        let cut = editor.cut_selected().expect("should cut line");
        assert_eq!(cut, "    let y = 2;");

        assert!(editor.undo());
        assert_eq!(
            editor.buffer().to_lf_string(),
            "fn main() {\n    let x = 1;\n    let y = 2;\n}"
        );

        assert!(editor.redo());
        assert_eq!(
            editor.buffer().to_lf_string(),
            "fn main() {\n    let x = 1;\n\n}"
        );
    }

    #[test]
    fn supports_comment_toggle_line_move_duplicate_replace_and_brackets() {
        let mut editor = TextEditor::from_text("fn a() {\n    let x = 1;\n    let y = x;\n}", None);
        editor.set_cursor_point(Point { line: 1, col: 4 }, false);
        editor.toggle_line_comment("//");
        assert!(editor.buffer().line_text_without_newline(1).contains("// let x = 1;"));
        editor.toggle_line_comment("//");
        assert_eq!(editor.buffer().line_text_without_newline(1), "    let x = 1;");

        editor.move_current_line_down();
        assert_eq!(editor.buffer().line_text_without_newline(1), "    let y = x;");
        assert_eq!(editor.buffer().line_text_without_newline(2), "    let x = 1;");

        editor.duplicate_current_line();
        assert_eq!(editor.len_lines(), 5);

        let replaced = editor.replace_all_occurrences("let", "const", true);
        assert_eq!(replaced, 3);

        editor.set_cursor_point(Point { line: 0, col: 7 }, false);
        let pair = editor.matching_bracket_pair().expect("should match braces");
        assert_eq!(pair.0, Point { line: 0, col: 7 });
        assert_eq!(pair.1, Point { line: 4, col: 0 });
    }

    #[test]
    fn supports_real_multi_cursor_editing_and_code_folding() {
        let mut editor = TextEditor::from_text("fn f() {\n    let foo = 1;\n    let bar = foo + foo;\n}", None);
        editor.set_cursor_point(Point { line: 1, col: 9 }, false);
        assert_eq!(editor.select_all_occurrences(), 3);
        editor.insert_text("val");
        assert_eq!(
            editor.buffer().to_lf_string(),
            "fn f() {\n    let val = 1;\n    let bar = val + val;\n}"
        );
        assert_eq!(editor.find_fold_end_line(0), Some(3));
    }

    #[test]
    fn supports_auto_close_pairs_surround_and_smart_backspace() {
        let mut editor = TextEditor::from_text("hello", None);
        editor.select_all();
        editor.insert_text_smart("(", true);
        assert_eq!(editor.buffer().to_lf_string(), "(hello)");
        assert_eq!(editor.selected_text(), "hello");

        let mut ed2 = TextEditor::from_text("", None);
        ed2.insert_text_smart("{", true);
        assert_eq!(ed2.buffer().to_lf_string(), "{}");
        assert_eq!(ed2.cursor_point().col, 1);
        ed2.insert_text_smart("}", true);
        assert_eq!(ed2.buffer().to_lf_string(), "{}");
        assert_eq!(ed2.cursor_point().col, 2);

        ed2.set_cursor_point(Point { line: 0, col: 1 }, false);
        ed2.backspace_smart(true);
        assert_eq!(ed2.buffer().to_lf_string(), "");
    }

    #[test]
    fn sticky_column_preserved_across_short_middle_line() {
        let mut editor = TextEditor::from_text("abcdefghij\nxy\n0123456789", None);
        editor.set_cursor_point(Point { line: 0, col: 8 }, false);

        editor.move_down(1, false);
        assert_eq!(editor.cursor_point(), Point { line: 1, col: 2 });

        editor.move_down(1, false);
        assert_eq!(editor.cursor_point(), Point { line: 2, col: 8 });

        editor.move_up(2, false);
        assert_eq!(editor.cursor_point(), Point { line: 0, col: 8 });
    }
}
