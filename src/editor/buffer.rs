use regex::RegexBuilder;
use ropey::Rope;
use similar::{ChangeTag, TextDiff};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

impl Position {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    pub const fn caret(pos: Position) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub const fn new(anchor: Position, head: Position) -> Self {
        Self { anchor, head }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn ordered(&self) -> (Position, Position) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineDiffKind {
    Unchanged,
    Added,
    Modified,
    DeletedBelow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
    PageUp(usize),
    PageDown(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditGroup {
    Insert,
    Delete,
    Other,
}

#[derive(Clone)]
struct UndoState {
    rope: Rope,
    cursors: Vec<Selection>,
    group: EditGroup,
    time: Instant,
}

pub struct TextBuffer {
    pub rope: Rope,
    pub cursors: Vec<Selection>,
    pub path: Option<PathBuf>,
    pub title: String,
    pub line_ending: LineEnding,
    pub dirty: bool,
    pub version: u64,
    saved_rope: Rope,
    pub git_head_text: Option<String>,
    undo_stack: Vec<UndoState>,
    redo_stack: Vec<UndoState>,
    pub preferred_cols: Vec<Option<usize>>,
}

impl TextBuffer {
    pub fn new_untitled(index: usize) -> Self {
        let rope = Rope::new();
        Self {
            saved_rope: rope.clone(),
            rope,
            cursors: vec![Selection::caret(Position::new(0, 0))],
            path: None,
            title: if index <= 1 {
                "Untitled-1".to_string()
            } else {
                format!("Untitled-{index}")
            },
            line_ending: LineEnding::Crlf,
            dirty: false,
            version: 1,
            git_head_text: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferred_cols: vec![None],
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn from_str_with_title(title: impl Into<String>, content: &str) -> Self {
        let (normalized, line_ending) = normalize_newlines(content);
        let rope = Rope::from_str(&normalized);
        Self {
            saved_rope: rope.clone(),
            rope,
            cursors: vec![Selection::caret(Position::new(0, 0))],
            path: None,
            title: title.into(),
            line_ending,
            dirty: false,
            version: 1,
            git_head_text: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferred_cols: vec![None],
        }
    }

    pub fn from_file(path: &Path) -> io::Result<Self> {
        let meta = fs::metadata(path)?;
        if meta.len() > 24 * 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "File exceeds 24 MB editor limit",
            ));
        }
        let bytes = fs::read(path)?;
        let probe = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            &bytes[3..]
        } else {
            &bytes[..]
        };
        if probe.iter().take(4096).any(|&b| b == 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Binary file cannot be opened in text editor",
            ));
        }
        let raw = String::from_utf8_lossy(probe);
        let (normalized, line_ending) = normalize_newlines(&raw);
        let rope = Rope::from_str(&normalized);
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        Ok(Self {
            saved_rope: rope.clone(),
            rope,
            cursors: vec![Selection::caret(Position::new(0, 0))],
            path: Some(path.to_path_buf()),
            title,
            line_ending,
            dirty: false,
            version: 1,
            git_head_text: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferred_cols: vec![None],
        })
    }

    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Buffer has no file path",
            ));
        };
        self.save_to_path(&path)
    }

    pub fn save_to_path(&mut self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = Vec::with_capacity(self.rope.len_bytes() + self.line_count());
        let crlf = self.line_ending == LineEnding::Crlf;
        for chunk in self.rope.chunks() {
            if crlf {
                for b in chunk.bytes() {
                    if b == b'\n' {
                        out.extend_from_slice(b"\r\n");
                    } else {
                        out.push(b);
                    }
                }
            } else {
                out.extend_from_slice(chunk.as_bytes());
            }
        }
        fs::write(path, &out)?;
        self.path = Some(path.to_path_buf());
        self.title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        self.saved_rope = self.rope.clone();
        self.dirty = false;
        Ok(())
    }

    pub fn reload_from_disk(&mut self) -> io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let bytes = fs::read(&path)?;
        let raw = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            String::from_utf8_lossy(&bytes[3..])
        } else {
            String::from_utf8_lossy(&bytes)
        };
        let (normalized, line_ending) = normalize_newlines(&raw);
        self.rope = Rope::from_str(&normalized);
        self.saved_rope = self.rope.clone();
        self.line_ending = line_ending;
        self.dirty = false;
        self.version += 1;
        self.clamp_all_cursors();
        Ok(())
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn line_text(&self, line_idx: usize) -> String {
        if line_idx >= self.rope.len_lines() {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let mut s = slice.to_string();
        while s.ends_with('\n') || s.ends_with('\r') {
            s.pop();
        }
        s
    }

    pub fn line_len(&self, line_idx: usize) -> usize {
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

    pub fn primary_cursor(&self) -> Selection {
        self.cursors
            .first()
            .copied()
            .unwrap_or_else(|| Selection::caret(Position::new(0, 0)))
    }

    pub fn set_single_cursor(&mut self, sel: Selection) {
        self.cursors.clear();
        self.cursors.push(self.clamp_selection(sel));
        self.preferred_cols = vec![None];
    }

    pub fn line_char_col_to_visual(&self, line: usize, char_col: usize, tab_size: usize) -> usize {
        if line >= self.rope.len_lines() {
            return 0;
        }
        let tab = tab_size.max(1);
        let mut vis = 0usize;
        for ch in self.rope.line(line).chars().take(char_col) {
            if ch == '\n' || ch == '\r' {
                break;
            }
            if ch == '\t' {
                vis += tab - (vis % tab);
            } else {
                vis += 1;
            }
        }
        vis
    }

    pub fn line_visual_to_char_col(
        &self,
        line: usize,
        target_vis: usize,
        tab_size: usize,
    ) -> usize {
        let text = self.line_text(line);
        let tab = tab_size.max(1);
        let mut vis = 0usize;
        for (idx, ch) in text.chars().enumerate() {
            if vis >= target_vis {
                return idx;
            }
            let w = if ch == '\t' { tab - (vis % tab) } else { 1 };
            if vis + w > target_vis {
                if target_vis - vis < vis + w - target_vis {
                    return idx;
                } else {
                    return idx + 1;
                }
            }
            vis += w;
        }
        text.chars().count()
    }

    pub fn clamp_pos(&self, pos: Position) -> Position {
        let max_line = self.line_count().saturating_sub(1);
        let line = pos.line.min(max_line);
        let col = pos.col.min(self.line_len(line));
        Position::new(line, col)
    }

    pub fn clamp_selection(&self, sel: Selection) -> Selection {
        Selection::new(self.clamp_pos(sel.anchor), self.clamp_pos(sel.head))
    }

    pub fn pos_to_char(&self, pos: Position) -> usize {
        let pos = self.clamp_pos(pos);
        self.rope.line_to_char(pos.line) + pos.col
    }

    pub fn char_to_pos(&self, char_idx: usize) -> Position {
        let clamped = char_idx.min(self.rope.len_chars());
        let line = self.rope.char_to_line(clamped);
        let line_start = self.rope.line_to_char(line);
        let col = (clamped - line_start).min(self.line_len(line));
        Position::new(line, col)
    }

    fn clamp_all_cursors(&mut self) {
        for i in 0..self.cursors.len() {
            self.cursors[i] = self.clamp_selection(self.cursors[i]);
        }
        if self.cursors.is_empty() {
            self.cursors.push(Selection::caret(Position::new(0, 0)));
        }
        self.preferred_cols.resize(self.cursors.len(), None);
    }

    fn normalize_cursors(&mut self) {
        if self.cursors.is_empty() {
            self.cursors.push(Selection::caret(Position::new(0, 0)));
            self.preferred_cols = vec![None];
            return;
        }
        let primary_head = self.cursors[0].head;
        let mut items: Vec<(Selection, Option<usize>, bool)> = self
            .cursors
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let pref = self.preferred_cols.get(i).copied().flatten();
                (self.clamp_selection(*s), pref, i == 0)
            })
            .collect();

        items.sort_by_key(|(s, _, _)| s.ordered());

        let mut merged: Vec<(Selection, Option<usize>, bool)> = Vec::with_capacity(items.len());
        for item in items {
            if let Some(last) = merged.last_mut() {
                let (l_start, l_end) = last.0.ordered();
                let (c_start, c_end) = item.0.ordered();
                let overlaps = if last.0.is_empty() && item.0.is_empty() {
                    l_start == c_start
                } else {
                    c_start < l_end
                        || (c_start == l_end && (last.0.is_empty() || item.0.is_empty()))
                };
                if overlaps {
                    let min_start = l_start.min(c_start);
                    let max_end = l_end.max(c_end);
                    let reverse = last.0.head < last.0.anchor;
                    last.0 = if reverse {
                        Selection::new(max_end, min_start)
                    } else {
                        Selection::new(min_start, max_end)
                    };
                    last.2 |= item.2;
                    continue;
                }
            }
            merged.push(item);
        }

        // Keep primary cursor at index 0 if found
        if let Some(prim_idx) = merged
            .iter()
            .position(|(s, _, is_prim)| *is_prim || s.head == primary_head)
            && prim_idx != 0
        {
            merged.swap(0, prim_idx);
        }

        self.cursors = merged.iter().map(|(s, _, _)| *s).collect();
        self.preferred_cols = merged.iter().map(|(_, p, _)| *p).collect();
    }

    fn push_undo(&mut self, group: EditGroup) {
        let now = Instant::now();
        let should_coalesce = if let Some(last) = self.undo_stack.last() {
            group != EditGroup::Other
                && last.group == group
                && now.duration_since(last.time) < Duration::from_millis(650)
                && last.cursors.len() == self.cursors.len()
        } else {
            false
        };

        if !should_coalesce {
            self.undo_stack.push(UndoState {
                rope: self.rope.clone(),
                cursors: self.cursors.clone(),
                group,
                time: now,
            });
            if self.undo_stack.len() > 96 {
                let excess = self.undo_stack.len() - 96;
                self.undo_stack.drain(0..excess);
            }
        }
        self.redo_stack.clear();
    }

    pub fn trim_memory(&mut self) {
        if self.undo_stack.len() > 24 {
            let excess = self.undo_stack.len() - 24;
            self.undo_stack.drain(0..excess);
        }
        if self.redo_stack.len() > 12 {
            let excess = self.redo_stack.len() - 12;
            self.redo_stack.drain(0..excess);
        }
        self.undo_stack.shrink_to_fit();
        self.redo_stack.shrink_to_fit();
        self.preferred_cols.shrink_to_fit();
    }

    fn mark_modified(&mut self) {
        self.version += 1;
        self.dirty = self.rope != self.saved_rope;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(UndoState {
            rope: self.rope.clone(),
            cursors: self.cursors.clone(),
            group: EditGroup::Other,
            time: Instant::now(),
        });
        self.rope = prev.rope;
        self.cursors = prev.cursors;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.mark_modified();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(UndoState {
            rope: self.rope.clone(),
            cursors: self.cursors.clone(),
            group: EditGroup::Other,
            time: Instant::now(),
        });
        self.rope = next.rope;
        self.cursors = next.cursors;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.mark_modified();
        true
    }

    pub fn insert_text(&mut self, text: &str, auto_close_pairs: bool) {
        let (normalized, _) = normalize_newlines(text);
        if normalized.is_empty() {
            return;
        }

        // Handle single-char auto-closing & closing overtype
        if auto_close_pairs
            && normalized.chars().count() == 1
            && let Some(ch) = normalized.chars().next()
        {
            let is_quote = matches!(ch, '"' | '\'' | '`');
            if let Some(close) = matching_close_char(ch) {
                let all_empty = self.cursors.iter().all(|s| s.is_empty());
                if all_empty {
                    // Overtype existing unescaped closing quote if it matches
                    if is_quote
                        && self.cursors.iter().all(|s| {
                            let idx = self.pos_to_char(s.head);
                            let escaped = idx > 0 && self.rope.char(idx - 1) == '\\';
                            !escaped && idx < self.rope.len_chars() && self.rope.char(idx) == ch
                        })
                    {
                        self.move_cursors(Motion::Right, false);
                        return;
                    }

                    let skip_auto_close = self.cursors.iter().any(|s| {
                        let idx = self.pos_to_char(s.head);
                        let prev = if idx > 0 {
                            Some(self.rope.char(idx - 1))
                        } else {
                            None
                        };
                        let next = if idx < self.rope.len_chars() {
                            Some(self.rope.char(idx))
                        } else {
                            None
                        };
                        if prev == Some('\\') {
                            return true;
                        }
                        if is_quote && prev.is_some_and(is_word_char) {
                            return true;
                        }
                        // If line before cursor already has an odd count of unescaped quotes, user is closing it
                        if is_quote {
                            let line_text = self.line_text(s.head.line);
                            let mut unescaped = 0usize;
                            let mut prev_bs = false;
                            for c in line_text.chars().take(s.head.col) {
                                if prev_bs {
                                    prev_bs = false;
                                    continue;
                                }
                                if c == '\\' {
                                    prev_bs = true;
                                } else if c == ch {
                                    unescaped += 1;
                                }
                            }
                            if unescaped % 2 == 1 {
                                return true;
                            }
                        }
                        if next.is_some_and(|n| {
                            is_word_char(n) || (!is_quote && matches!(n, '(' | '[' | '{'))
                        }) {
                            return true;
                        }
                        is_quote && next.is_some_and(|n| matches!(n, '"' | '\'' | '`'))
                    });

                    if !skip_auto_close {
                        self.push_undo(EditGroup::Other);
                        let pair = format!("{ch}{close}");
                        self.apply_per_cursor_edits(EditAction::InsertPair(pair));
                        self.mark_modified();
                        return;
                    }
                } else {
                    // Wrap non-empty selection with opening + closing pair
                    self.push_undo(EditGroup::Other);
                    self.apply_per_cursor_edits(EditAction::WrapPair(ch, close));
                    self.mark_modified();
                    return;
                }
            } else if is_closing_pair_char(ch) {
                let all_empty_and_matching = self.cursors.iter().all(|s| {
                    if !s.is_empty() {
                        return false;
                    }
                    let idx = self.pos_to_char(s.head);
                    let escaped = idx > 0 && self.rope.char(idx - 1) == '\\';
                    !escaped && idx < self.rope.len_chars() && self.rope.char(idx) == ch
                });
                if all_empty_and_matching {
                    self.move_cursors(Motion::Right, false);
                    return;
                }
            }
        }

        let group = if normalized.contains('\n') {
            EditGroup::Other
        } else {
            EditGroup::Insert
        };
        self.push_undo(group);
        self.apply_per_cursor_edits(EditAction::Insert(normalized));
        self.mark_modified();
    }

    pub fn insert_newline(&mut self, tab_size: usize, insert_spaces: bool) {
        self.push_undo(EditGroup::Other);
        let indent_unit = if insert_spaces {
            " ".repeat(tab_size.max(1))
        } else {
            "\t".to_string()
        };

        let mut indexed: Vec<(usize, Selection)> =
            self.cursors.iter().copied().enumerate().collect();
        indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));

        let mut new_positions = vec![Selection::caret(Position::new(0, 0)); indexed.len()];

        for (orig_idx, sel) in indexed {
            let (start, end) = sel.ordered();
            let start_c = self.pos_to_char(start);
            let end_c = self.pos_to_char(end);
            if start_c != end_c {
                self.rope.remove(start_c..end_c);
            }
            let line_str = self.line_text(start.line);
            let before_cursor: String = line_str.chars().take(start.col).collect();
            let after_cursor: String = line_str.chars().skip(start.col).collect();
            let base_indent: String = before_cursor
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();

            let before_trimmed = before_cursor.trim();
            let prev_non_ws = before_cursor.trim_end().chars().last();
            let next_non_ws = after_cursor.trim_start().chars().next();

            let colon_block = prev_non_ws == Some(':')
                && !before_trimmed.starts_with("//")
                && !before_trimmed.starts_with('#')
                && !before_trimmed.starts_with("/*")
                && !before_trimmed.starts_with('*')
                && !before_cursor.trim_end().ends_with("::")
                && (before_trimmed.ends_with("):")
                    || matches!(
                        before_trimmed,
                        "else:" | "try:" | "finally:" | "do:" | "default:"
                    )
                    || before_trimmed.starts_with("def ")
                    || before_trimmed.starts_with("class ")
                    || before_trimmed.starts_with("if ")
                    || before_trimmed.starts_with("elif ")
                    || before_trimmed.starts_with("for ")
                    || before_trimmed.starts_with("while ")
                    || before_trimmed.starts_with("with ")
                    || before_trimmed.starts_with("match ")
                    || before_trimmed.starts_with("case "));

            let closes_immediately = matches!(
                (prev_non_ws, next_non_ws),
                (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
            );
            let opens_block = prev_non_ws == Some('{')
                || prev_non_ws == Some('[')
                || prev_non_ws == Some('(')
                || colon_block;

            let insert_str = if closes_immediately {
                format!("\n{base_indent}{indent_unit}\n{base_indent}")
            } else if opens_block {
                format!("\n{base_indent}{indent_unit}")
            } else {
                format!("\n{base_indent}")
            };

            self.rope.insert(start_c, &insert_str);
            let cursor_offset = if closes_immediately {
                1 + base_indent.chars().count() + indent_unit.chars().count()
            } else {
                insert_str.chars().count()
            };
            let pos = self.char_to_pos(start_c + cursor_offset);
            new_positions[orig_idx] = Selection::caret(pos);
        }

        self.cursors = new_positions;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn insert_line_below(&mut self, tab_size: usize, insert_spaces: bool) {
        let mut next = Vec::with_capacity(self.cursors.len());
        for sel in &self.cursors {
            let line = sel.head.line.min(self.line_count().saturating_sub(1));
            next.push(Selection::caret(Position::new(line, self.line_len(line))));
        }
        self.cursors = next;
        self.normalize_cursors();
        self.insert_newline(tab_size, insert_spaces);
    }

    pub fn insert_line_above(&mut self, tab_size: usize, insert_spaces: bool) {
        let _ = (tab_size, insert_spaces);
        self.push_undo(EditGroup::Other);
        let head = self.primary_cursor().head;
        let line = head.line.min(self.line_count().saturating_sub(1));
        let text = self.line_text(line);
        let indent: String = text
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let line_start = self.rope.line_to_char(line);
        let inserted = format!("{indent}\n");
        self.rope.insert(line_start, &inserted);
        let pos = Position::new(line, indent.chars().count());
        self.set_single_cursor(Selection::caret(pos));
        self.mark_modified();
    }

    #[allow(dead_code)]
    pub fn backspace(&mut self) {
        self.backspace_with_tab(4, false);
    }

    pub fn backspace_with_tab(&mut self, tab_size: usize, insert_spaces: bool) {
        self.push_undo(EditGroup::Delete);
        let mut indexed: Vec<(usize, Selection)> =
            self.cursors.iter().copied().enumerate().collect();
        indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));
        let mut next_sels = vec![Selection::caret(Position::new(0, 0)); indexed.len()];
        let tab = tab_size.max(1);

        for (orig_idx, sel) in indexed {
            let (start, end) = sel.ordered();
            let start_c = self.pos_to_char(start);
            let end_c = self.pos_to_char(end);
            if start_c != end_c {
                self.rope.remove(start_c..end_c);
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c));
            } else if start_c > 0 {
                // Delete matching empty pair `( | )` -> ``
                let prev_ch = self.rope.char(start_c - 1);
                let next_ch = if start_c < self.rope.len_chars() {
                    Some(self.rope.char(start_c))
                } else {
                    None
                };
                let prev_escaped = start_c >= 2 && self.rope.char(start_c - 2) == '\\';
                if !prev_escaped && matching_close_char(prev_ch) == next_ch && next_ch.is_some() {
                    self.rope.remove((start_c - 1)..(start_c + 1));
                    next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c - 1));
                } else if insert_spaces && prev_ch == ' ' && start.col > 1 {
                    let line_str = self.line_text(start.line);
                    let only_spaces_before = line_str.chars().take(start.col).all(|c| c == ' ');
                    if only_spaces_before {
                        let del_count = (((start.col - 1) % tab) + 1).min(start.col);
                        self.rope.remove((start_c - del_count)..start_c);
                        next_sels[orig_idx] =
                            Selection::caret(self.char_to_pos(start_c - del_count));
                    } else {
                        self.rope.remove((start_c - 1)..start_c);
                        next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c - 1));
                    }
                } else {
                    // Handle CRLF safeguard (internal buffer only has \n, just delete 1 char)
                    self.rope.remove((start_c - 1)..start_c);
                    next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c - 1));
                }
            } else {
                next_sels[orig_idx] = Selection::caret(start);
            }
        }
        self.cursors = next_sels;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn delete(&mut self) {
        self.push_undo(EditGroup::Delete);
        let mut indexed: Vec<(usize, Selection)> =
            self.cursors.iter().copied().enumerate().collect();
        indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));
        let mut next_sels = vec![Selection::caret(Position::new(0, 0)); indexed.len()];

        for (orig_idx, sel) in indexed {
            let (start, end) = sel.ordered();
            let start_c = self.pos_to_char(start);
            let end_c = self.pos_to_char(end);
            if start_c != end_c {
                self.rope.remove(start_c..end_c);
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c));
            } else if start_c < self.rope.len_chars() {
                self.rope.remove(start_c..(start_c + 1));
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c));
            } else {
                next_sels[orig_idx] = Selection::caret(start);
            }
        }
        self.cursors = next_sels;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn delete_word_left(&mut self) {
        self.push_undo(EditGroup::Delete);
        let mut indexed: Vec<(usize, Selection)> =
            self.cursors.iter().copied().enumerate().collect();
        indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));
        let mut next_sels = vec![Selection::caret(Position::new(0, 0)); indexed.len()];

        for (orig_idx, sel) in indexed {
            let (start, end) = sel.ordered();
            let start_c = self.pos_to_char(start);
            let end_c = self.pos_to_char(end);
            if start_c != end_c {
                self.rope.remove(start_c..end_c);
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c));
            } else {
                let target_pos = self.word_left_pos(start);
                let target_c = self.pos_to_char(target_pos);
                if target_c < start_c {
                    self.rope.remove(target_c..start_c);
                }
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(target_c));
            }
        }
        self.cursors = next_sels;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn delete_word_right(&mut self) {
        self.push_undo(EditGroup::Delete);
        let mut indexed: Vec<(usize, Selection)> =
            self.cursors.iter().copied().enumerate().collect();
        indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));
        let mut next_sels = vec![Selection::caret(Position::new(0, 0)); indexed.len()];

        for (orig_idx, sel) in indexed {
            let (start, end) = sel.ordered();
            let start_c = self.pos_to_char(start);
            let end_c = self.pos_to_char(end);
            if start_c != end_c {
                self.rope.remove(start_c..end_c);
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c));
            } else {
                let target_pos = self.word_right_pos(start);
                let target_c = self.pos_to_char(target_pos);
                if target_c > start_c {
                    self.rope.remove(start_c..target_c);
                }
                next_sels[orig_idx] = Selection::caret(self.char_to_pos(start_c));
            }
        }
        self.cursors = next_sels;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn indent(&mut self, tab_size: usize, insert_spaces: bool) {
        let should_indent_lines = self.cursors.iter().any(|s| {
            if s.is_empty() {
                return false;
            }
            let (st, en) = s.ordered();
            st.line != en.line || (st.col == 0 && en.col == self.line_len(st.line))
        });
        let tab = tab_size.max(1);
        let unit = if insert_spaces {
            " ".repeat(tab)
        } else {
            "\t".to_string()
        };

        if !should_indent_lines {
            if insert_spaces {
                // Insert spaces up to next visual tab stop (replacing any partial single-line selection)
                self.push_undo(EditGroup::Insert);
                let mut indexed: Vec<(usize, Selection)> =
                    self.cursors.iter().copied().enumerate().collect();
                indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));
                let mut next = vec![Selection::caret(Position::new(0, 0)); indexed.len()];
                for (orig, sel) in indexed {
                    let (start, end) = sel.ordered();
                    let start_c = self.pos_to_char(start);
                    let end_c = self.pos_to_char(end);
                    if start_c != end_c {
                        self.rope.remove(start_c..end_c);
                    }
                    let vis_col = self.line_char_col_to_visual(start.line, start.col, tab);
                    let spaces = tab - (vis_col % tab);
                    let pad = " ".repeat(spaces);
                    self.rope.insert(start_c, &pad);
                    next[orig] = Selection::caret(self.char_to_pos(start_c + spaces));
                }
                self.cursors = next;
                self.preferred_cols = vec![None; self.cursors.len()];
                self.normalize_cursors();
                self.mark_modified();
            } else {
                self.insert_text("\t", false);
            }
            return;
        }

        self.push_undo(EditGroup::Other);
        let lines = self.selected_line_set();
        let unit_chars = unit.chars().count();
        for &line in lines.iter().rev() {
            let line_start = self.rope.line_to_char(line);
            self.rope.insert(line_start, &unit);
        }
        for sel in &mut self.cursors {
            if lines.contains(&sel.anchor.line) {
                sel.anchor.col += unit_chars;
            }
            if lines.contains(&sel.head.line) {
                sel.head.col += unit_chars;
            }
        }
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn outdent(&mut self, tab_size: usize) {
        self.push_undo(EditGroup::Other);
        let lines = self.selected_line_set();
        let mut removed_per_line: Vec<(usize, usize)> = Vec::new();
        for &line in lines.iter().rev() {
            let text = self.line_text(line);
            let remove_count = if text.starts_with('\t') {
                1
            } else {
                text.chars()
                    .take(tab_size.max(1))
                    .take_while(|c| *c == ' ')
                    .count()
            };
            if remove_count > 0 {
                let start = self.rope.line_to_char(line);
                self.rope.remove(start..(start + remove_count));
                removed_per_line.push((line, remove_count));
            }
        }
        for sel in &mut self.cursors {
            if let Some((_, rem)) = removed_per_line.iter().find(|(l, _)| *l == sel.anchor.line) {
                sel.anchor.col = sel.anchor.col.saturating_sub(*rem);
            }
            if let Some((_, rem)) = removed_per_line.iter().find(|(l, _)| *l == sel.head.line) {
                sel.head.col = sel.head.col.saturating_sub(*rem);
            }
        }
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn toggle_line_comment(&mut self, prefix: &str) {
        if prefix.is_empty() {
            return;
        }
        self.push_undo(EditGroup::Other);
        let lines = self.selected_line_set();
        let non_empty_lines: Vec<usize> = lines
            .iter()
            .copied()
            .filter(|&l| !self.line_text(l).trim().is_empty())
            .collect();
        let targets = if non_empty_lines.is_empty() {
            lines.iter().copied().collect::<Vec<_>>()
        } else {
            non_empty_lines
        };

        let all_commented = targets
            .iter()
            .all(|&l| self.line_text(l).trim_start().starts_with(prefix));

        let min_indent = targets
            .iter()
            .map(|&l| {
                self.line_text(l)
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .count()
            })
            .min()
            .unwrap_or(0);

        let prefix_with_space = format!("{prefix} ");
        let p_len = prefix_with_space.chars().count();

        for &line in targets.iter().rev() {
            let text = self.line_text(line);
            let line_start = self.rope.line_to_char(line);
            if all_commented {
                let ws_len = text.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                let after = &text[char_byte_offset(&text, ws_len)..];
                let del_len = if after.starts_with(&prefix_with_space) {
                    p_len
                } else if after.starts_with(prefix) {
                    prefix.chars().count()
                } else {
                    0
                };
                if del_len > 0 {
                    self.rope
                        .remove((line_start + ws_len)..(line_start + ws_len + del_len));
                    for sel in &mut self.cursors {
                        if sel.anchor.line == line && sel.anchor.col > ws_len {
                            sel.anchor.col = sel.anchor.col.saturating_sub(del_len);
                        }
                        if sel.head.line == line && sel.head.col > ws_len {
                            sel.head.col = sel.head.col.saturating_sub(del_len);
                        }
                    }
                }
            } else {
                let insert_col = min_indent.min(self.line_len(line));
                self.rope
                    .insert(line_start + insert_col, &prefix_with_space);
                for sel in &mut self.cursors {
                    if sel.anchor.line == line && sel.anchor.col >= insert_col {
                        sel.anchor.col += p_len;
                    }
                    if sel.head.line == line && sel.head.col >= insert_col {
                        sel.head.col += p_len;
                    }
                }
            }
        }
        self.normalize_cursors();
        self.mark_modified();
    }

    pub fn move_lines_up(&mut self) {
        let (start_line, end_line) = self.primary_line_span();
        if start_line == 0 {
            return;
        }
        self.push_undo(EditGroup::Other);
        let moved_text = self.line_text(start_line - 1);
        let rem_start = self.rope.line_to_char(start_line - 1);
        let rem_end = self.rope.line_to_char(start_line);
        self.rope.remove(rem_start..rem_end);

        let target_line = end_line;
        if target_line + 1 < self.rope.len_lines() {
            let ins_pos = self.rope.line_to_char(target_line);
            self.rope.insert(ins_pos, &format!("{moved_text}\n"));
        } else {
            let ins_pos = self.rope.len_chars();
            let prefix = if ins_pos > 0 && self.rope.char(ins_pos - 1) != '\n' {
                "\n"
            } else {
                ""
            };
            self.rope.insert(ins_pos, &format!("{prefix}{moved_text}"));
        }
        for sel in &mut self.cursors {
            sel.anchor.line = sel.anchor.line.saturating_sub(1);
            sel.head.line = sel.head.line.saturating_sub(1);
        }
        self.clamp_all_cursors();
        self.mark_modified();
    }

    pub fn move_lines_down(&mut self) {
        let (start_line, end_line) = self.primary_line_span();
        if end_line + 1 >= self.line_count() {
            return;
        }
        self.push_undo(EditGroup::Other);
        let moved_text = self.line_text(end_line + 1);
        let prev_end_has_nl = end_line + 2 < self.rope.len_lines()
            || (self.rope.len_chars() > 0 && self.rope.char(self.rope.len_chars() - 1) == '\n');
        let line_start = self.rope.line_to_char(end_line + 1);
        let rem_start = if !prev_end_has_nl && line_start > 0 {
            line_start - 1
        } else {
            line_start
        };
        let rem_end = if end_line + 2 < self.rope.len_lines() {
            self.rope.line_to_char(end_line + 2)
        } else {
            self.rope.len_chars()
        };
        self.rope.remove(rem_start..rem_end);

        let ins_pos = self.rope.line_to_char(start_line);
        self.rope.insert(ins_pos, &format!("{moved_text}\n"));
        for sel in &mut self.cursors {
            sel.anchor.line += 1;
            sel.head.line += 1;
        }
        self.clamp_all_cursors();
        self.mark_modified();
    }

    pub fn duplicate_lines_down(&mut self) {
        let (start_line, end_line) = self.primary_line_span();
        self.push_undo(EditGroup::Other);
        let mut block = String::new();
        for l in start_line..=end_line {
            if l > start_line {
                block.push('\n');
            }
            block.push_str(&self.line_text(l));
        }
        let count = end_line - start_line + 1;
        if end_line + 1 < self.rope.len_lines() {
            let ins_pos = self.rope.line_to_char(end_line + 1);
            self.rope.insert(ins_pos, &format!("{block}\n"));
        } else {
            let ins_pos = self.rope.len_chars();
            let prefix = if ins_pos > 0 && self.rope.char(ins_pos - 1) != '\n' {
                "\n"
            } else {
                ""
            };
            self.rope.insert(ins_pos, &format!("{prefix}{block}"));
        }
        for sel in &mut self.cursors {
            sel.anchor.line += count;
            sel.head.line += count;
        }
        self.clamp_all_cursors();
        self.mark_modified();
    }

    pub fn delete_lines(&mut self) {
        let (start_line, end_line) = self.primary_line_span();
        self.push_undo(EditGroup::Other);
        let start_c = self.rope.line_to_char(start_line);
        let end_c = if end_line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(end_line + 1)
        } else {
            self.rope.len_chars()
        };
        let adj_start = if end_line + 1 >= self.rope.len_lines() && start_c > 0 {
            start_c - 1
        } else {
            start_c
        };
        if adj_start < end_c {
            self.rope.remove(adj_start..end_c);
        }
        let target_line = start_line.min(self.line_count().saturating_sub(1));
        self.set_single_cursor(Selection::caret(Position::new(target_line, 0)));
        self.mark_modified();
    }

    pub fn move_cursors(&mut self, motion: Motion, extend_selection: bool) {
        self.move_cursors_with_tab(motion, extend_selection, 4);
    }

    pub fn move_cursors_with_tab(
        &mut self,
        motion: Motion,
        extend_selection: bool,
        tab_size: usize,
    ) {
        let len = self.cursors.len();
        self.preferred_cols.resize(len, None);

        for i in 0..len {
            let sel = self.cursors[i];
            if !extend_selection && !sel.is_empty() {
                let (s, e) = sel.ordered();
                let next_head = match motion {
                    Motion::Left => s,
                    Motion::Right => e,
                    Motion::Up | Motion::Down => self.step_pos(sel.head, motion, i, tab_size),
                    _ => self.step_pos(sel.head, motion, i, tab_size),
                };
                self.cursors[i] = Selection::caret(next_head);
                if !matches!(
                    motion,
                    Motion::Up | Motion::Down | Motion::PageUp(_) | Motion::PageDown(_)
                ) {
                    self.preferred_cols[i] = None;
                }
                continue;
            }

            let next_head = self.step_pos(sel.head, motion, i, tab_size);
            self.cursors[i] = if extend_selection {
                Selection::new(sel.anchor, next_head)
            } else {
                Selection::caret(next_head)
            };
            if !matches!(
                motion,
                Motion::Up | Motion::Down | Motion::PageUp(_) | Motion::PageDown(_)
            ) {
                self.preferred_cols[i] = None;
            }
        }
        self.normalize_cursors();
    }

    fn step_pos(
        &mut self,
        pos: Position,
        motion: Motion,
        cursor_idx: usize,
        tab_size: usize,
    ) -> Position {
        match motion {
            Motion::Left => {
                if pos.col > 0 {
                    Position::new(pos.line, pos.col - 1)
                } else if pos.line > 0 {
                    let prev_line = pos.line - 1;
                    Position::new(prev_line, self.line_len(prev_line))
                } else {
                    pos
                }
            }
            Motion::Right => {
                let len = self.line_len(pos.line);
                if pos.col < len {
                    Position::new(pos.line, pos.col + 1)
                } else if pos.line + 1 < self.line_count() {
                    Position::new(pos.line + 1, 0)
                } else {
                    pos
                }
            }
            Motion::Up => {
                let cur_vis = self.line_char_col_to_visual(pos.line, pos.col, tab_size);
                let pref_vis = *self.preferred_cols[cursor_idx].get_or_insert(cur_vis);
                if pos.line > 0 {
                    let nl = pos.line - 1;
                    Position::new(nl, self.line_visual_to_char_col(nl, pref_vis, tab_size))
                } else {
                    pos
                }
            }
            Motion::Down => {
                let cur_vis = self.line_char_col_to_visual(pos.line, pos.col, tab_size);
                let pref_vis = *self.preferred_cols[cursor_idx].get_or_insert(cur_vis);
                if pos.line + 1 < self.line_count() {
                    let nl = pos.line + 1;
                    Position::new(nl, self.line_visual_to_char_col(nl, pref_vis, tab_size))
                } else {
                    pos
                }
            }
            Motion::PageUp(rows) => {
                let cur_vis = self.line_char_col_to_visual(pos.line, pos.col, tab_size);
                let pref_vis = *self.preferred_cols[cursor_idx].get_or_insert(cur_vis);
                let nl = pos.line.saturating_sub(rows.max(1));
                Position::new(nl, self.line_visual_to_char_col(nl, pref_vis, tab_size))
            }
            Motion::PageDown(rows) => {
                let cur_vis = self.line_char_col_to_visual(pos.line, pos.col, tab_size);
                let pref_vis = *self.preferred_cols[cursor_idx].get_or_insert(cur_vis);
                let last = self.line_count().saturating_sub(1);
                let nl = (pos.line + rows.max(1)).min(last);
                Position::new(nl, self.line_visual_to_char_col(nl, pref_vis, tab_size))
            }
            Motion::WordLeft => self.word_left_pos(pos),
            Motion::WordRight => self.word_right_pos(pos),
            Motion::LineStart => {
                // VS Code Smart Home: toggles between first non-whitespace and col 0
                let line = self.line_text(pos.line);
                let first_non_ws = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                if pos.col == first_non_ws || first_non_ws >= line.chars().count() {
                    Position::new(pos.line, 0)
                } else {
                    Position::new(pos.line, first_non_ws)
                }
            }
            Motion::LineEnd => Position::new(pos.line, self.line_len(pos.line)),
            Motion::DocStart => Position::new(0, 0),
            Motion::DocEnd => {
                let last = self.line_count().saturating_sub(1);
                Position::new(last, self.line_len(last))
            }
        }
    }

    fn word_left_pos(&self, pos: Position) -> Position {
        let idx = self.pos_to_char(pos);
        if idx == 0 {
            return Position::new(0, 0);
        }
        let mut cur = idx - 1;
        while cur > 0 && self.rope.char(cur).is_whitespace() && self.rope.char(cur) != '\n' {
            cur -= 1;
        }
        let ch = self.rope.char(cur);
        if is_word_char(ch) {
            while cur > 0 && is_word_char(self.rope.char(cur - 1)) {
                cur -= 1;
            }
        } else if ch != '\n' {
            while cur > 0 {
                let p = self.rope.char(cur - 1);
                if p.is_whitespace() || is_word_char(p) {
                    break;
                }
                cur -= 1;
            }
        }
        self.char_to_pos(cur)
    }

    fn word_right_pos(&self, pos: Position) -> Position {
        let idx = self.pos_to_char(pos);
        let max = self.rope.len_chars();
        if idx >= max {
            return self.char_to_pos(max);
        }
        let mut cur = idx;
        let ch = self.rope.char(cur);
        if ch == '\n' {
            cur += 1;
        } else if is_word_char(ch) {
            while cur < max && is_word_char(self.rope.char(cur)) {
                cur += 1;
            }
        } else if !ch.is_whitespace() {
            while cur < max {
                let c = self.rope.char(cur);
                if c.is_whitespace() || is_word_char(c) {
                    break;
                }
                cur += 1;
            }
        }
        while cur < max && self.rope.char(cur).is_whitespace() && self.rope.char(cur) != '\n' {
            cur += 1;
        }
        self.char_to_pos(cur)
    }

    pub fn select_all(&mut self) {
        let last = self.line_count().saturating_sub(1);
        let end = Position::new(last, self.line_len(last));
        self.set_single_cursor(Selection::new(Position::new(0, 0), end));
    }

    pub fn select_word_at(&mut self, pos: Position) {
        let pos = self.clamp_pos(pos);
        let line = self.line_text(pos.line);
        let chars: Vec<char> = line.chars().collect();
        if chars.is_empty() {
            self.set_single_cursor(Selection::caret(pos));
            return;
        }
        let col = pos.col.min(chars.len().saturating_sub(1));
        let target = chars[col];
        let pred: fn(char) -> bool = if is_word_char(target) {
            is_word_char
        } else if target.is_whitespace() {
            |c| c.is_whitespace()
        } else {
            |c| !is_word_char(c) && !c.is_whitespace()
        };
        let mut start = col;
        while start > 0 && pred(chars[start - 1]) {
            start -= 1;
        }
        let mut end = col + 1;
        while end < chars.len() && pred(chars[end]) {
            end += 1;
        }
        self.set_single_cursor(Selection::new(
            Position::new(pos.line, start),
            Position::new(pos.line, end),
        ));
    }

    pub fn select_line(&mut self, line: usize) {
        let line = line.min(self.line_count().saturating_sub(1));
        if line + 1 < self.line_count() {
            self.set_single_cursor(Selection::new(
                Position::new(line, 0),
                Position::new(line + 1, 0),
            ));
        } else {
            self.set_single_cursor(Selection::new(
                Position::new(line, 0),
                Position::new(line, self.line_len(line)),
            ));
        }
    }

    /// VS Code `Ctrl+D`: select word under cursor, or add next occurrence.
    pub fn add_next_occurrence(&mut self) -> bool {
        let primary = self.primary_cursor();
        if primary.is_empty() {
            self.select_word_at(primary.head);
            return !self.primary_cursor().is_empty();
        }
        let (s, e) = primary.ordered();
        let needle = self
            .rope
            .slice(self.pos_to_char(s)..self.pos_to_char(e))
            .to_string();
        if needle.is_empty() {
            return false;
        }

        let last_end = self
            .cursors
            .iter()
            .map(|c| self.pos_to_char(c.ordered().1))
            .max()
            .unwrap_or(0);

        let full = self.rope.to_string();
        let byte_start = full
            .char_indices()
            .nth(last_end)
            .map(|(b, _)| b)
            .unwrap_or(full.len());

        let found_byte = full[byte_start..]
            .find(&needle)
            .map(|rel| byte_start + rel)
            .or_else(|| full[..byte_start].find(&needle));

        if let Some(b_idx) = found_byte {
            let c_start = full[..b_idx].chars().count();
            let c_end = c_start + needle.chars().count();
            let new_sel = Selection::new(self.char_to_pos(c_start), self.char_to_pos(c_end));
            if !self.cursors.contains(&new_sel) {
                self.cursors.push(new_sel);
                self.preferred_cols.push(None);
                self.normalize_cursors();
                return true;
            }
        }
        false
    }

    pub fn add_cursor_at(&mut self, pos: Position) {
        let pos = self.clamp_pos(pos);
        self.cursors.push(Selection::caret(pos));
        self.preferred_cols.push(None);
        self.normalize_cursors();
    }

    pub fn selected_text(&self) -> String {
        let mut out = Vec::with_capacity(self.cursors.len());
        for sel in &self.cursors {
            let (s, e) = sel.ordered();
            let sc = self.pos_to_char(s);
            let ec = self.pos_to_char(e);
            if sc != ec {
                out.push(self.rope.slice(sc..ec).to_string());
            } else {
                out.push(self.line_text(s.line));
            }
        }
        out.join("\n")
    }

    pub fn has_non_empty_selection(&self) -> bool {
        self.cursors.iter().any(|s| !s.is_empty())
    }

    pub fn find_matches(
        &self,
        query: &str,
        case_sensitive: bool,
        whole_word: bool,
        use_regex: bool,
    ) -> Vec<(Position, Position)> {
        if query.is_empty() {
            return Vec::new();
        }
        let pattern = if use_regex {
            if whole_word {
                format!(r"\b(?:{query})\b")
            } else {
                query.to_string()
            }
        } else {
            let esc = regex::escape(query);
            if whole_word {
                format!(r"\b{esc}\b")
            } else {
                esc
            }
        };

        let Ok(re) = RegexBuilder::new(&pattern)
            .case_insensitive(!case_sensitive)
            .multi_line(true)
            .build()
        else {
            return Vec::new();
        };

        let text = self.rope.to_string();
        let mut results = Vec::new();
        for m in re.find_iter(&text) {
            if m.start() == m.end() {
                continue;
            }
            let c_start = text[..m.start()].chars().count();
            let c_end = c_start + m.as_str().chars().count();
            results.push((self.char_to_pos(c_start), self.char_to_pos(c_end)));
            if results.len() >= 10_000 {
                break;
            }
        }
        results
    }

    pub fn replace_range(&mut self, start: Position, end: Position, replacement: &str) {
        self.push_undo(EditGroup::Other);
        let sc = self.pos_to_char(start);
        let ec = self.pos_to_char(end);
        self.rope.remove(sc..ec);
        self.rope.insert(sc, replacement);
        let end_pos = self.char_to_pos(sc + replacement.chars().count());
        self.set_single_cursor(Selection::new(self.char_to_pos(sc), end_pos));
        self.mark_modified();
    }

    pub fn replace_all(
        &mut self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
        whole_word: bool,
        use_regex: bool,
    ) -> usize {
        let matches = self.find_matches(query, case_sensitive, whole_word, use_regex);
        if matches.is_empty() {
            return 0;
        }
        self.push_undo(EditGroup::Other);
        let count = matches.len();
        for (start, end) in matches.into_iter().rev() {
            let sc = self.pos_to_char(start);
            let ec = self.pos_to_char(end);
            self.rope.remove(sc..ec);
            self.rope.insert(sc, replacement);
        }
        self.clamp_all_cursors();
        self.mark_modified();
        count
    }

    pub fn matching_bracket(&self) -> Option<(Position, Position)> {
        let pos = self.primary_cursor().head;
        let idx = self.pos_to_char(pos);
        let len = self.rope.len_chars();
        let candidates = [idx, idx.saturating_sub(1)];

        for &c_idx in &candidates {
            if c_idx >= len {
                continue;
            }
            let ch = self.rope.char(c_idx);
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
            if forward {
                for j in c_idx..len.min(c_idx + 20_000) {
                    let cur = self.rope.char(j);
                    if cur == open {
                        depth += 1;
                    } else if cur == close {
                        depth -= 1;
                        if depth == 0 {
                            return Some((self.char_to_pos(c_idx), self.char_to_pos(j)));
                        }
                    }
                }
            } else {
                let min_j = c_idx.saturating_sub(20_000);
                for j in (min_j..=c_idx).rev() {
                    let cur = self.rope.char(j);
                    if cur == close {
                        depth += 1;
                    } else if cur == open {
                        depth -= 1;
                        if depth == 0 {
                            return Some((self.char_to_pos(j), self.char_to_pos(c_idx)));
                        }
                    }
                }
            }
        }
        None
    }

    /// Zero-allocation compact `(indent_cols, visible_len)` metrics for Minimap rendering.
    pub fn compute_minimap_metrics(&self, max_lines: usize) -> Vec<(u16, u16)> {
        let count = self.line_count().min(max_lines);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let slice = self.rope.line(i);
            let mut indent = 0u16;
            let mut in_lead = true;
            let mut last_non_ws = 0u16;
            let mut col = 0u16;
            for ch in slice.chars() {
                if ch == '\n' || ch == '\r' {
                    break;
                }
                if in_lead && (ch == ' ' || ch == '\t') {
                    indent = indent.saturating_add(if ch == '\t' { 4 } else { 1 });
                } else {
                    in_lead = false;
                }
                col = col.saturating_add(1);
                if !ch.is_whitespace() {
                    last_non_ws = col;
                }
            }
            let len = last_non_ws.saturating_sub(indent.min(last_non_ws));
            out.push((indent, len));
        }
        out
    }

    pub fn clone_for_split(&self) -> Self {
        Self {
            rope: self.rope.clone(),
            cursors: self.cursors.clone(),
            path: self.path.clone(),
            title: self.title.clone(),
            line_ending: self.line_ending,
            dirty: self.dirty,
            version: self.version,
            saved_rope: self.saved_rope.clone(),
            git_head_text: self.git_head_text.clone(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferred_cols: self.preferred_cols.clone(),
        }
    }

    /// Computes line diff markers against `git_head_text` (or `saved_rope` if modified).
    pub fn line_diff_marks(&self) -> Vec<LineDiffKind> {
        let count = self.line_count();
        let mut marks = vec![LineDiffKind::Unchanged; count];
        if self.git_head_text.is_none() && !self.dirty {
            return marks;
        }
        if count > 12_000 {
            return marks;
        }
        let saved_owned;
        let baseline = if let Some(head) = self.git_head_text.as_deref() {
            head
        } else {
            saved_owned = self.saved_rope.to_string();
            &saved_owned
        };
        let current = self.rope.to_string();
        if baseline == current {
            return marks;
        }
        let diff = TextDiff::from_lines(baseline, &current);
        let mut saw_delete = false;
        let mut cur_new_line = 0usize;
        for change in diff.iter_all_changes() {
            match change.tag() {
                ChangeTag::Equal => {
                    if saw_delete
                        && cur_new_line > 0
                        && cur_new_line <= count
                        && marks[cur_new_line - 1] == LineDiffKind::Unchanged
                    {
                        marks[cur_new_line - 1] = LineDiffKind::DeletedBelow;
                    }
                    saw_delete = false;
                    cur_new_line += 1;
                }
                ChangeTag::Delete => {
                    saw_delete = true;
                }
                ChangeTag::Insert => {
                    if cur_new_line < count {
                        marks[cur_new_line] = if saw_delete {
                            LineDiffKind::Modified
                        } else {
                            LineDiffKind::Added
                        };
                    }
                    cur_new_line += 1;
                }
            }
        }
        if saw_delete && count > 0 && marks[count - 1] == LineDiffKind::Unchanged {
            marks[count - 1] = LineDiffKind::DeletedBelow;
        }
        marks
    }

    pub fn current_word_prefix(&self) -> (Position, String) {
        let pos = self.primary_cursor().head;
        let line = self.line_text(pos.line);
        let chars: Vec<char> = line.chars().collect();
        let mut start = pos.col.min(chars.len());
        while start > 0 && is_word_char(chars[start - 1]) {
            start -= 1;
        }
        let prefix: String = chars[start..pos.col.min(chars.len())].iter().collect();
        (Position::new(pos.line, start), prefix)
    }

    pub fn collect_identifiers(&self, max_items: usize) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let text = self.rope.to_string();
        let mut word = String::new();
        for ch in text.chars() {
            if is_word_char(ch) {
                word.push(ch);
            } else {
                if word.len() >= 2 && !word.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    seen.insert(word.clone());
                    if seen.len() >= max_items {
                        break;
                    }
                }
                word.clear();
            }
        }
        if word.len() >= 2 && !word.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            seen.insert(word);
        }
        seen.into_iter().collect()
    }

    fn apply_per_cursor_edits(&mut self, action: EditAction) {
        let mut indexed: Vec<(usize, Selection)> =
            self.cursors.iter().copied().enumerate().collect();
        indexed.sort_by_key(|a| std::cmp::Reverse(a.1.ordered()));
        let mut next_sels = vec![Selection::caret(Position::new(0, 0)); indexed.len()];

        for (orig_idx, sel) in indexed {
            let (start, end) = sel.ordered();
            let start_c = self.pos_to_char(start);
            let end_c = self.pos_to_char(end);

            match &action {
                EditAction::Insert(text) => {
                    if start_c != end_c {
                        self.rope.remove(start_c..end_c);
                    }
                    self.rope.insert(start_c, text);
                    let pos = self.char_to_pos(start_c + text.chars().count());
                    next_sels[orig_idx] = Selection::caret(pos);
                }
                EditAction::InsertPair(pair) => {
                    if start_c != end_c {
                        self.rope.remove(start_c..end_c);
                    }
                    self.rope.insert(start_c, pair);
                    let pos = self.char_to_pos(start_c + 1);
                    next_sels[orig_idx] = Selection::caret(pos);
                }
                EditAction::WrapPair(open, close) => {
                    let selected = self.rope.slice(start_c..end_c).to_string();
                    self.rope.remove(start_c..end_c);
                    let wrapped = format!("{open}{selected}{close}");
                    self.rope.insert(start_c, &wrapped);
                    let p1 = self.char_to_pos(start_c + 1);
                    let p2 = self.char_to_pos(start_c + 1 + selected.chars().count());
                    next_sels[orig_idx] = Selection::new(p1, p2);
                }
            }
        }

        self.cursors = next_sels;
        self.preferred_cols = vec![None; self.cursors.len()];
        self.normalize_cursors();
    }

    fn selected_line_set(&self) -> BTreeSet<usize> {
        let mut set = BTreeSet::new();
        for sel in &self.cursors {
            let (start, end) = sel.ordered();
            let last_line = if end.line > start.line && end.col == 0 {
                end.line - 1
            } else {
                end.line
            };
            for l in start.line..=last_line.min(self.line_count().saturating_sub(1)) {
                set.insert(l);
            }
        }
        set
    }

    fn primary_line_span(&self) -> (usize, usize) {
        let (start, end) = self.primary_cursor().ordered();
        let last = if end.line > start.line && end.col == 0 {
            end.line - 1
        } else {
            end.line
        };
        (start.line, last.min(self.line_count().saturating_sub(1)))
    }
}

enum EditAction {
    Insert(String),
    InsertPair(String),
    WrapPair(char, char),
}

pub fn normalize_newlines(input: &str) -> (String, LineEnding) {
    let has_crlf = input.contains("\r\n");
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let ending = if has_crlf || !input.contains('\n') {
        LineEnding::Crlf
    } else {
        LineEnding::Lf
    };
    (normalized, ending)
}

#[inline]
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn matching_close_char(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

fn is_closing_pair_char(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '"' | '\'' | '`')
}

fn char_byte_offset(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_cursor_ctrl_d_and_undo() {
        let mut buf = TextBuffer::from_str_with_title("t.rs", "let foo = 1;\nlet foo = 2;\n");
        buf.set_single_cursor(Selection::caret(Position::new(0, 5)));
        assert!(buf.add_next_occurrence());
        assert_eq!(buf.cursors.len(), 1);
        assert_eq!(buf.selected_text(), "foo");

        assert!(buf.add_next_occurrence());
        assert_eq!(buf.cursors.len(), 2);

        buf.insert_text("bar", true);
        assert_eq!(buf.rope.to_string(), "let bar = 1;\nlet bar = 2;\n");
        assert!(buf.dirty);

        assert!(buf.undo());
        assert_eq!(buf.rope.to_string(), "let foo = 1;\nlet foo = 2;\n");
        assert!(!buf.dirty);
    }

    #[test]
    fn smart_home_and_indent_comment() {
        let mut buf = TextBuffer::from_str_with_title("a.rs", "    fn main() {}");
        buf.set_single_cursor(Selection::caret(Position::new(0, 10)));
        buf.move_cursors(Motion::LineStart, false);
        assert_eq!(buf.primary_cursor().head, Position::new(0, 4));
        buf.move_cursors(Motion::LineStart, false);
        assert_eq!(buf.primary_cursor().head, Position::new(0, 0));

        buf.toggle_line_comment("//");
        assert_eq!(buf.rope.to_string(), "    // fn main() {}");
        buf.toggle_line_comment("//");
        assert_eq!(buf.rope.to_string(), "    fn main() {}");
    }

    #[test]
    fn find_and_replace_all() {
        let mut buf = TextBuffer::from_str_with_title("a.txt", "alpha beta alpha ALPHA");
        let hits = buf.find_matches("alpha", false, true, false);
        assert_eq!(hits.len(), 3);
        let replaced = buf.replace_all("alpha", "omega", true, true, false);
        assert_eq!(replaced, 2);
        assert_eq!(buf.rope.to_string(), "omega beta omega ALPHA");
    }

    #[test]
    fn auto_close_and_newline_expansion() {
        let mut buf = TextBuffer::new_untitled(1);
        buf.insert_text("{", true);
        assert_eq!(buf.rope.to_string(), "{}");
        assert_eq!(buf.primary_cursor().head, Position::new(0, 1));
        buf.insert_newline(4, true);
        assert_eq!(buf.rope.to_string(), "{\n    \n}");
        assert_eq!(buf.primary_cursor().head, Position::new(1, 4));
    }

    #[test]
    fn visual_tab_stops_line_switching_and_parens_newline() {
        let mut buf = TextBuffer::from_str_with_title("main.cpp", "\tfoo();\n    bar();");
        // Tab stop after literal '\t' (visual col 4 -> tab adds 4 spaces to vis col 8)
        buf.set_single_cursor(Selection::caret(Position::new(0, 1)));
        buf.indent(4, true);
        assert_eq!(buf.line_text(0), "\t    foo();");
        assert_eq!(buf.primary_cursor().head, Position::new(0, 5));

        // Vertical arrow preserves visual column across tab- vs space-indented lines
        buf.set_single_cursor(Selection::caret(Position::new(0, 5))); // vis col 8
        buf.move_cursors_with_tab(Motion::Down, false, 4);
        assert_eq!(buf.primary_cursor().head, Position::new(1, 8)); // "    bar(|);" -> vis col 8
        assert_eq!(buf.line_char_col_to_visual(1, 8, 4), 8);

        // Pressing Enter inside `func(|)` keeps closing `)` intact and expands cleanly
        let mut fn_buf = TextBuffer::from_str_with_title("main.cpp", "func");
        fn_buf.set_single_cursor(Selection::caret(Position::new(0, 4)));
        fn_buf.insert_text("(", true);
        assert_eq!(fn_buf.rope.to_string(), "func()");
        fn_buf.insert_newline(4, true);
        assert_eq!(fn_buf.rope.to_string(), "func(\n    \n)");
        assert_eq!(fn_buf.primary_cursor().head, Position::new(1, 4));

        // Closing an open quote after punctuation skips extra auto-close pair
        let mut q_buf = TextBuffer::from_str_with_title("main.cpp", "cout << \"Sum: !");
        let end_col = q_buf.line_len(0);
        q_buf.set_single_cursor(Selection::caret(Position::new(0, end_col)));
        q_buf.insert_text("\"", true);
        assert_eq!(q_buf.rope.to_string(), "cout << \"Sum: !\"");

        // Ctrl+Enter / Ctrl+Shift+Enter insert lines cleanly
        let mut ln_buf = TextBuffer::from_str_with_title("a.cpp", "    int x = 1;");
        ln_buf.set_single_cursor(Selection::caret(Position::new(0, 6)));
        ln_buf.insert_line_below(4, true);
        assert_eq!(ln_buf.rope.to_string(), "    int x = 1;\n    ");
        ln_buf.set_single_cursor(Selection::caret(Position::new(0, 6)));
        ln_buf.insert_line_above(4, true);
        assert_eq!(ln_buf.rope.to_string(), "    \n    int x = 1;\n    ");

        // Auto-close skips before existing identifier
        let mut id_buf = TextBuffer::from_str_with_title("a.rs", "foo");
        id_buf.set_single_cursor(Selection::caret(Position::new(0, 0)));
        id_buf.insert_text("(", true);
        assert_eq!(id_buf.rope.to_string(), "(foo");

        // Smart tab-stop backspace deletes back one tab stop in leading spaces, 1 space after code
        let mut sp_buf = TextBuffer::from_str_with_title("a.rs", "        foo");
        sp_buf.set_single_cursor(Selection::caret(Position::new(0, 8)));
        sp_buf.backspace_with_tab(4, true);
        assert_eq!(sp_buf.rope.to_string(), "    foo");
        assert_eq!(sp_buf.primary_cursor().head, Position::new(0, 4));
        sp_buf.set_single_cursor(Selection::caret(Position::new(0, 7)));
        sp_buf.backspace_with_tab(4, true);
        assert_eq!(sp_buf.rope.to_string(), "    fo");
    }
}
