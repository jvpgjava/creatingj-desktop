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
            preferred_col: None,
        }
    }

    pub fn from_text(text: &str, file_path: Option<PathBuf>) -> Self {
        Self {
            buffer: TextBuffer::from_raw_text(text),
            file_path,
            selection: Selection::caret(0),
            preferred_col: None,
        }
    }

    pub fn open_file(path: PathBuf) -> Result<Self, BufferError> {
        let buffer = TextBuffer::from_file(&path)?;
        Ok(Self {
            buffer,
            file_path: Some(path),
            selection: Selection::caret(0),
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

    pub fn is_dirty(&self) -> bool {
        self.buffer.is_dirty()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.buffer.line_ending()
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
        if let Ok(new_pos) = self.buffer.replace(self.selection.range(), text) {
            self.selection = Selection::caret(new_pos);
            self.preferred_col = None;
        }
    }

    pub fn insert_newline_with_indent(&mut self) {
        let cursor_line = self.cursor_point().line;
        let current_line_text = self.buffer.line_text_without_newline(cursor_line);
        let indent: String = current_line_text
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let mut insertion = String::with_capacity(1 + indent.len());
        insertion.push('\n');
        insertion.push_str(&indent);
        self.insert_text(&insertion);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_insert_selection_cut_undo_redo_and_auto_indent() {
        let mut editor = TextEditor::from_text("fn main() {\n    let x = 1;\n}", None);
        editor.set_cursor_point(Point { line: 1, col: 14 }, false);
        editor.insert_newline_with_indent();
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
