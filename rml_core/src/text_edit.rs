//! Editing a text of several lines: the text, the cursor and the selection, the moves by
//! character, word, line and page, typing and deleting, cut and paste, undo and redo.
//!
//! The text is a list of lines ([`Lines`]): those of a model of the application, or the
//! TextEdit's own. Every change replaces some lines by others ([`Lines::splice`]), and undo
//! puts the old ones back. The moves that depend on how the lines are laid out (up and down,
//! the start and end of a line as shown, a page) are made by the TextEdit, which places the
//! cursor with [`Editor::set_cursor`].

use std::time::{Duration, Instant};

/// A place in the text: a line, and a character in it (counted in characters, not bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(line: usize, col: usize) -> Self {
        Pos { line, col }
    }
}

/// The lines of a text.
pub trait Lines {
    fn line_count(&self) -> usize;
    fn line(&self, index: usize) -> String;
    /// Replace the lines from `start` to `end` (excluded) by `lines`: false when it can't be
    /// done (the text is read only), nothing changed.
    fn splice(&mut self, start: usize, end: usize, lines: Vec<String>) -> bool;
}

impl Lines for Vec<String> {
    fn line_count(&self) -> usize {
        self.len()
    }
    fn line(&self, index: usize) -> String {
        self.get(index).cloned().unwrap_or_default()
    }
    fn splice(&mut self, start: usize, end: usize, lines: Vec<String>) -> bool {
        let end = end.min(self.len());
        self.splice(start.min(end)..end, lines);
        true
    }
}

/// The lines of `text`, at its line breaks (`\n`, `\r\n`): one at least.
pub fn split_lines(text: &str) -> Vec<String> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect()
}

/// The number of characters of `line`.
fn len(line: &str) -> usize {
    line.chars().count()
}

/// The byte where character `col` of `line` starts (its end past it).
fn byte(line: &str, col: usize) -> usize {
    line.char_indices().nth(col).map_or(line.len(), |(b, _)| b)
}

/// What a character is, for the moves by word: a word is a run of letters and digits, or of
/// other signs; spaces separate them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Space,
    Word,
    Sign,
}

fn kind(c: char) -> Kind {
    if c.is_whitespace() {
        Kind::Space
    } else if c.is_alphanumeric() || c == '_' {
        Kind::Word
    } else {
        Kind::Sign
    }
}

/// What an edit is, for grouping them: typed characters go together, deleted ones too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    /// Pasting, cutting, replacing: one edit each.
    Other,
}

/// One replacement of lines: undone by putting `old` back in place of `new`.
#[derive(Clone, Debug)]
struct Splice {
    start: usize,
    old: Vec<String>,
    new: Vec<String>,
}

/// Edits undone together, with the selection before and after them.
#[derive(Clone, Debug)]
struct Group {
    splices: Vec<Splice>,
    before: (Pos, Pos),
    after: (Pos, Pos),
    kind: EditKind,
    /// The last typed character was a space: the next word starts another group.
    after_space: bool,
    at: Instant,
}

/// The cursor, the selection and the history of a text being edited.
#[derive(Debug, Default)]
pub struct Editor {
    /// Where the cursor is, and where the selection starts (the cursor without one).
    pub cursor: Pos,
    pub anchor: Pos,
    /// The x the cursor keeps going up and down, from where it was put by another move.
    pub goal_x: Option<f32>,
    /// One line only: the line breaks inserted become spaces.
    pub single_line: bool,
    undo: Vec<Group>,
    redo: Vec<Group>,
    /// The next edit doesn't join the last group (the cursor was moved since).
    break_group: bool,
}

/// A pause longer than this between two edits starts another group.
const GROUP_PAUSE: Duration = Duration::from_secs(1);
/// How many groups undo keeps.
const UNDO_LIMIT: usize = 1000;

impl Editor {
    pub fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    /// The selection, its start first.
    pub fn selection(&self) -> (Pos, Pos) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    /// `pos` within `lines`.
    pub fn clamp(lines: &dyn Lines, pos: Pos) -> Pos {
        let last = lines.line_count().saturating_sub(1);
        let line = pos.line.min(last);
        Pos { line, col: pos.col.min(len(&lines.line(line))) }
    }

    /// Put the cursor at `pos`, extending the selection from where it starts (`extend`) or
    /// not. The x kept for up and down is forgotten (see [`Self::goal_x`]).
    pub fn set_cursor(&mut self, lines: &dyn Lines, pos: Pos, extend: bool) {
        self.cursor = Self::clamp(lines, pos);
        if !extend {
            self.anchor = self.cursor;
        }
        self.goal_x = None;
        self.break_group = true;
    }

    /// Select from `from` to `to` (the cursor there).
    pub fn select(&mut self, lines: &dyn Lines, from: Pos, to: Pos) {
        self.anchor = Self::clamp(lines, from);
        self.cursor = Self::clamp(lines, to);
        self.goal_x = None;
        self.break_group = true;
    }

    pub fn select_all(&mut self, lines: &dyn Lines) {
        let last = lines.line_count().saturating_sub(1);
        self.select(lines, Pos::default(), Pos::new(last, len(&lines.line(last))));
    }

    /// The text from `start` to `end`, its lines joined by `\n`.
    pub fn text_between(lines: &dyn Lines, start: Pos, end: Pos) -> String {
        if start.line == end.line {
            let line = lines.line(start.line);
            return line[byte(&line, start.col)..byte(&line, end.col)].to_string();
        }
        let first = lines.line(start.line);
        let mut text = first[byte(&first, start.col)..].to_string();
        for i in start.line + 1..end.line {
            text.push('\n');
            text.push_str(&lines.line(i));
        }
        let last = lines.line(end.line);
        text.push('\n');
        text.push_str(&last[..byte(&last, end.col)]);
        text
    }

    pub fn selected_text(&self, lines: &dyn Lines) -> String {
        let (start, end) = self.selection();
        Self::text_between(lines, start, end)
    }

    // ── Moves ──────────────────────────────────────────────────────────────

    /// The place one character before `pos` (the end of the line before, at the start of a
    /// line).
    pub fn prev_char(lines: &dyn Lines, pos: Pos) -> Pos {
        if pos.col > 0 {
            Pos::new(pos.line, pos.col - 1)
        } else if pos.line > 0 {
            Pos::new(pos.line - 1, len(&lines.line(pos.line - 1)))
        } else {
            pos
        }
    }

    /// The place one character after `pos`.
    pub fn next_char(lines: &dyn Lines, pos: Pos) -> Pos {
        if pos.col < len(&lines.line(pos.line)) {
            Pos::new(pos.line, pos.col + 1)
        } else if pos.line + 1 < lines.line_count() {
            Pos::new(pos.line + 1, 0)
        } else {
            pos
        }
    }

    /// The start of the word before `pos`: past the spaces, then the run of characters of a
    /// kind (letters and digits, or signs). At the start of a line, the end of the line
    /// before.
    pub fn prev_word(lines: &dyn Lines, pos: Pos) -> Pos {
        if pos.col == 0 {
            return Self::prev_char(lines, pos);
        }
        let chars: Vec<char> = lines.line(pos.line).chars().collect();
        let mut col = pos.col;
        while col > 0 && kind(chars[col - 1]) == Kind::Space {
            col -= 1;
        }
        if col > 0 {
            let k = kind(chars[col - 1]);
            while col > 0 && kind(chars[col - 1]) == k {
                col -= 1;
            }
        }
        Pos::new(pos.line, col)
    }

    /// The end of the word after `pos`: past the spaces, then the run of characters of a
    /// kind. At the end of a line, the start of the next one.
    pub fn next_word(lines: &dyn Lines, pos: Pos) -> Pos {
        let chars: Vec<char> = lines.line(pos.line).chars().collect();
        if pos.col >= chars.len() {
            return Self::next_char(lines, pos);
        }
        let mut col = pos.col;
        while col < chars.len() && kind(chars[col]) == Kind::Space {
            col += 1;
        }
        if col < chars.len() {
            let k = kind(chars[col]);
            while col < chars.len() && kind(chars[col]) == k {
                col += 1;
            }
        }
        Pos::new(pos.line, col)
    }

    /// The word around `pos` (the characters of its kind on each side), for a double click.
    pub fn word_at(lines: &dyn Lines, pos: Pos) -> (Pos, Pos) {
        let chars: Vec<char> = lines.line(pos.line).chars().collect();
        if chars.is_empty() {
            return (pos, pos);
        }
        let at = pos.col.min(chars.len() - 1);
        // Just after a word, at the end of the line or before a space: that word.
        let at = if (pos.col >= chars.len() || kind(chars[at]) == Kind::Space) && at > 0 && kind(chars[at - 1]) != Kind::Space && pos.col > 0 {
            pos.col - 1
        } else {
            at
        };
        let k = kind(chars[at]);
        let (mut start, mut end) = (at, at + 1);
        while start > 0 && kind(chars[start - 1]) == k {
            start -= 1;
        }
        while end < chars.len() && kind(chars[end]) == k {
            end += 1;
        }
        (Pos::new(pos.line, start), Pos::new(pos.line, end))
    }

    /// The end of the text.
    pub fn end(lines: &dyn Lines) -> Pos {
        let last = lines.line_count().saturating_sub(1);
        Pos::new(last, len(&lines.line(last)))
    }

    /// Move the cursor to `pos` from a move that is not up or down: the selection collapses
    /// unless `extend`, the x kept is forgotten.
    pub fn move_to(&mut self, lines: &dyn Lines, pos: Pos, extend: bool) {
        self.set_cursor(lines, pos, extend);
    }

    /// ← (by word with `word`): without `extend`, a selection collapses to its start.
    pub fn left(&mut self, lines: &dyn Lines, word: bool, extend: bool) {
        if self.has_selection() && !extend && !word {
            let start = self.selection().0;
            return self.set_cursor(lines, start, false);
        }
        let pos = if word { Self::prev_word(lines, self.cursor) } else { Self::prev_char(lines, self.cursor) };
        self.set_cursor(lines, pos, extend);
    }

    /// →, as [`Self::left`].
    pub fn right(&mut self, lines: &dyn Lines, word: bool, extend: bool) {
        if self.has_selection() && !extend && !word {
            let end = self.selection().1;
            return self.set_cursor(lines, end, false);
        }
        let pos = if word { Self::next_word(lines, self.cursor) } else { Self::next_char(lines, self.cursor) };
        self.set_cursor(lines, pos, extend);
    }

    // ── Edits ──────────────────────────────────────────────────────────────

    /// Replace the text from `start` to `end` by `text` (its line breaks start lines; spaces
    /// on one line only): the cursor after it, no selection. False when the lines can't be
    /// changed. `kind` groups the edits for undo.
    pub fn replace(&mut self, lines: &mut dyn Lines, start: Pos, end: Pos, text: &str, kind: EditKind) -> bool {
        let (start, end) = (Self::clamp(lines, start.min(end)), Self::clamp(lines, start.max(end)));
        let text = if self.single_line { text.replace("\r\n", " ").replace(['\n', '\r'], " ") } else { text.replace("\r\n", "\n") };
        let first = lines.line(start.line);
        let last = if end.line == start.line { first.clone() } else { lines.line(end.line) };
        let prefix = &first[..byte(&first, start.col)];
        let suffix = &last[byte(&last, end.col)..];
        let mut new = split_lines(&text);
        let inserted_last = new.len() - 1;
        let cursor_col = len(&new[inserted_last]) + if inserted_last == 0 { start.col } else { 0 };
        new[0] = format!("{prefix}{}", new[0]);
        new[inserted_last].push_str(suffix);
        let old: Vec<String> = (start.line..=end.line).map(|i| lines.line(i)).collect();
        if old == new {
            self.set_cursor(lines, Pos::new(start.line + inserted_last, cursor_col), false);
            return true;
        }
        if !lines.splice(start.line, end.line + 1, new.clone()) {
            return false;
        }
        let before = (self.anchor, self.cursor);
        self.cursor = Pos::new(start.line + inserted_last, cursor_col);
        self.anchor = self.cursor;
        self.goal_x = None;
        self.remember(Splice { start: start.line, old, new }, before, kind, &text);
        true
    }

    /// Note an edit for undo: with the group before it when it continues it.
    fn remember(&mut self, splice: Splice, before: (Pos, Pos), kind: EditKind, text: &str) {
        self.redo.clear();
        let now = Instant::now();
        let space = text.chars().all(char::is_whitespace) && !text.is_empty();
        let joins = self.undo.last().is_some_and(|last| {
            !self.break_group
                && kind != EditKind::Other
                && last.kind == kind
                && now.duration_since(last.at) < GROUP_PAUSE
                && last.after == before
                // A word typed after a space starts another group.
                && !(kind == EditKind::Typing && last.after_space && !space)
                && !text.contains('\n')
        });
        let after = (self.anchor, self.cursor);
        if joins {
            let last = self.undo.last_mut().unwrap();
            last.splices.push(splice);
            last.after = after;
            last.after_space = space;
            last.at = now;
        } else {
            self.undo.push(Group { splices: vec![splice], before, after, kind, after_space: space, at: now });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.break_group = false;
    }

    /// Type `text` in place of the selection.
    pub fn insert(&mut self, lines: &mut dyn Lines, text: &str, kind: EditKind) -> bool {
        let (start, end) = self.selection();
        self.replace(lines, start, end, text, kind)
    }

    /// Delete the selection, else the character (the word with `word`) before the cursor.
    pub fn backspace(&mut self, lines: &mut dyn Lines, word: bool) -> bool {
        let (start, end) = if self.has_selection() {
            self.selection()
        } else if word {
            (Self::prev_word(lines, self.cursor), self.cursor)
        } else {
            (Self::prev_char(lines, self.cursor), self.cursor)
        };
        start != end && self.replace(lines, start, end, "", EditKind::Deleting)
    }

    /// Delete the selection, else the character (the word with `word`) after the cursor.
    pub fn delete(&mut self, lines: &mut dyn Lines, word: bool) -> bool {
        let (start, end) = if self.has_selection() {
            self.selection()
        } else if word {
            (self.cursor, Self::next_word(lines, self.cursor))
        } else {
            (self.cursor, Self::next_char(lines, self.cursor))
        };
        start != end && self.replace(lines, start, end, "", EditKind::Deleting)
    }

    /// Remove the selection and give its text (empty without one).
    pub fn cut(&mut self, lines: &mut dyn Lines) -> String {
        if !self.has_selection() {
            return String::new();
        }
        let text = self.selected_text(lines);
        let (start, end) = self.selection();
        if self.replace(lines, start, end, "", EditKind::Other) {
            text
        } else {
            String::new()
        }
    }

    // ── Undo ───────────────────────────────────────────────────────────────

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undo the last group of edits: its lines put back, the selection as it was before.
    pub fn undo(&mut self, lines: &mut dyn Lines) -> bool {
        let Some(group) = self.undo.pop() else {
            return false;
        };
        for splice in group.splices.iter().rev() {
            lines.splice(splice.start, splice.start + splice.new.len(), splice.old.clone());
        }
        (self.anchor, self.cursor) = group.before;
        self.goal_x = None;
        self.break_group = true;
        self.redo.push(group);
        true
    }

    /// Make again the last group undone.
    pub fn redo(&mut self, lines: &mut dyn Lines) -> bool {
        let Some(group) = self.redo.pop() else {
            return false;
        };
        for splice in &group.splices {
            lines.splice(splice.start, splice.start + splice.old.len(), splice.new.clone());
        }
        (self.anchor, self.cursor) = group.after;
        self.goal_x = None;
        self.break_group = true;
        self.undo.push(group);
        true
    }

    /// Forget the history (the text was changed by someone else).
    pub fn forget(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Start another group: the next edit is undone on its own.
    pub fn break_group(&mut self) {
        self.break_group = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    fn editor(t: &str) -> (Editor, Vec<String>) {
        (Editor::default(), split_lines(t))
    }

    #[test]
    fn typing_and_deleting_change_the_lines() {
        let (mut e, mut lines) = editor("hello");
        e.set_cursor(&lines, Pos::new(0, 5), false);
        e.insert(&mut lines, " world", EditKind::Typing);
        assert_eq!(text(&lines), "hello world");
        // A line break splits the line; the cursor after it.
        e.set_cursor(&lines, Pos::new(0, 5), false);
        e.insert(&mut lines, "\n", EditKind::Typing);
        assert_eq!(lines, ["hello", " world"]);
        assert_eq!(e.cursor, Pos::new(1, 0));
        // Backspace at the start of a line joins it to the one before.
        e.backspace(&mut lines, false);
        assert_eq!(lines, ["hello world"]);
        assert_eq!(e.cursor, Pos::new(0, 5));
        // A selection over lines replaced.
        let (mut e, mut lines) = editor("abc\ndef\nghi");
        e.select(&lines, Pos::new(0, 1), Pos::new(2, 2));
        assert_eq!(e.selected_text(&lines), "bc\ndef\ngh");
        e.insert(&mut lines, "X\nY", EditKind::Other);
        assert_eq!(lines, ["aX", "Yi"]);
        assert_eq!(e.cursor, Pos::new(1, 1));
        // Characters, not bytes.
        let (mut e, mut lines) = editor("été");
        e.set_cursor(&lines, Pos::new(0, 1), false);
        e.delete(&mut lines, false);
        assert_eq!(lines, ["éé"]);
    }

    #[test]
    fn one_line_keeps_one_line() {
        let (mut e, mut lines) = editor("ab");
        e.single_line = true;
        e.set_cursor(&lines, Pos::new(0, 1), false);
        e.insert(&mut lines, "x\ny\r\nz", EditKind::Other);
        assert_eq!(lines, ["ax y zb"]);
    }

    #[test]
    fn words_are_runs_of_a_kind() {
        let lines = split_lines("let x = foo.bar(1);  \nnext");
        let at = |col| Pos::new(0, col);
        assert_eq!(Editor::next_word(&lines, at(0)), at(3));
        assert_eq!(Editor::next_word(&lines, at(3)), at(5));
        assert_eq!(Editor::next_word(&lines, at(7)), at(11));
        assert_eq!(Editor::next_word(&lines, at(11)), at(12));
        assert_eq!(Editor::prev_word(&lines, at(15)), at(12));
        assert_eq!(Editor::prev_word(&lines, at(4)), at(0));
        // Past the end of a line, the next one; before its start, the one before.
        assert_eq!(Editor::next_word(&lines, at(21)), Pos::new(1, 0));
        assert_eq!(Editor::prev_word(&lines, Pos::new(1, 0)), at(21));
        assert_eq!(Editor::word_at(&lines, at(9)), (at(8), at(11)));
        // On a sign, that sign; at the end of a line, the word before.
        assert_eq!(Editor::word_at(&lines, at(11)), (at(11), at(12)));
        assert_eq!(Editor::word_at(&lines, Pos::new(1, 4)), (Pos::new(1, 0), Pos::new(1, 4)));
    }

    #[test]
    fn undo_puts_back_a_group_at_a_time() {
        let (mut e, mut lines) = editor("");
        for c in "hello world".chars() {
            e.insert(&mut lines, &c.to_string(), EditKind::Typing);
        }
        assert_eq!(text(&lines), "hello world");
        // The word typed after the space, then the first word with its space.
        e.undo(&mut lines);
        assert_eq!(text(&lines), "hello ");
        e.undo(&mut lines);
        assert_eq!(text(&lines), "");
        assert!(!e.can_undo());
        e.redo(&mut lines);
        assert_eq!(text(&lines), "hello ");
        assert_eq!(e.cursor, Pos::new(0, 6));
        e.redo(&mut lines);
        assert_eq!(text(&lines), "hello world");
        // Deleting is another group; moving the cursor too.
        e.backspace(&mut lines, false);
        e.backspace(&mut lines, false);
        e.set_cursor(&lines, Pos::new(0, 0), false);
        e.insert(&mut lines, ">", EditKind::Typing);
        assert_eq!(text(&lines), ">hello wor");
        e.undo(&mut lines);
        assert_eq!(text(&lines), "hello wor");
        e.undo(&mut lines);
        assert_eq!(text(&lines), "hello world");
        assert_eq!(e.cursor, Pos::new(0, 11));
        // An edit after undo forgets what could be redone.
        e.insert(&mut lines, "!", EditKind::Other);
        assert!(!e.can_redo());
    }

    #[test]
    fn a_selection_collapses_with_the_arrows() {
        let (mut e, lines) = editor("abcdef");
        e.select(&lines, Pos::new(0, 1), Pos::new(0, 4));
        e.left(&lines, false, false);
        assert_eq!((e.cursor, e.has_selection()), (Pos::new(0, 1), false));
        e.right(&lines, false, true);
        e.right(&lines, false, true);
        assert_eq!(e.selection(), (Pos::new(0, 1), Pos::new(0, 3)));
        e.select_all(&lines);
        assert_eq!(e.selected_text(&lines), "abcdef");
    }

    #[test]
    fn read_only_lines_change_nothing() {
        struct ReadOnly(Vec<String>);
        impl Lines for ReadOnly {
            fn line_count(&self) -> usize {
                self.0.len()
            }
            fn line(&self, i: usize) -> String {
                self.0[i].clone()
            }
            fn splice(&mut self, _: usize, _: usize, _: Vec<String>) -> bool {
                false
            }
        }
        let mut lines = ReadOnly(vec!["abc".into()]);
        let mut e = Editor::default();
        e.set_cursor(&lines, Pos::new(0, 1), false);
        assert!(!e.insert(&mut lines, "x", EditKind::Typing));
        assert_eq!((lines.0[0].as_str(), e.cursor, e.can_undo()), ("abc", Pos::new(0, 1), false));
    }
}
