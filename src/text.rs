//! Lines and positions of a source text, shared by the GDScript, resource
//! and shader trees.

use crate::Position;

/// Where each line of a source starts, to turn byte offsets into positions
/// and back without scanning the file.
#[derive(Debug, Clone)]
pub(crate) struct LineIndex {
    /// The byte offset where each line starts; the first is 0.
    starts: Vec<usize>,
}

impl LineIndex {
    pub(crate) fn new(source: &str) -> LineIndex {
        LineIndex {
            starts: std::iter::once(0)
                .chain(source.match_indices('\n').map(|(index, _)| index + 1))
                .collect(),
        }
    }

    /// The position of a byte offset. An offset past the end is the end of
    /// the source, and one inside a multi-byte character is that character.
    pub(crate) fn position(&self, source: &str, byte: usize) -> Position {
        let mut byte = byte.min(source.len());
        while !source.is_char_boundary(byte) {
            byte -= 1;
        }
        let line = self.starts.partition_point(|&start| start <= byte);
        let line_start = self.starts[line - 1];
        Position {
            line,
            column: source[line_start..byte].chars().count() + 1,
        }
    }

    /// The byte offset of a position, the inverse of [`LineIndex::position`].
    /// The column may be one past the line's last character.
    pub(crate) fn offset(&self, source: &str, position: Position) -> Option<usize> {
        let start = *self.starts.get(position.line.checked_sub(1)?)?;
        // The line up to its `\n`; a `\r` before it counts as a character,
        // as in `position`.
        let end = self
            .starts
            .get(position.line)
            .map_or(source.len(), |next| next - 1);
        let text = &source[start..end];
        let column = position.column.checked_sub(1)?;
        if column == text.chars().count() {
            return Some(start + text.len());
        }
        text.char_indices()
            .nth(column)
            .map(|(index, _)| start + index)
    }

    /// How many lines the source has, counted as [`str::lines`] does.
    pub(crate) fn line_count(&self, source: &str) -> usize {
        let last = self.starts.len();
        if self.starts[last - 1] == source.len() {
            last - 1
        } else {
            last
        }
    }

    /// The byte range of a line (1-based), without its `\n` or `\r\n`.
    pub(crate) fn line_range(&self, source: &str, line: usize) -> Option<std::ops::Range<usize>> {
        if line == 0 || line > self.line_count(source) {
            return None;
        }
        let start = self.starts[line - 1];
        let mut end = self.starts.get(line).map_or(source.len(), |next| next - 1);
        if end > start && source.as_bytes()[end - 1] == b'\r' && end < source.len() {
            end -= 1;
        }
        Some(start..end)
    }
}

/// The line helpers every tree offers, written once. `$tree` must have
/// `source: String` and `lines: LineIndex` fields.
macro_rules! line_methods {
    ($tree:ty) => {
        impl $tree {
            pub fn source(&self) -> &str {
                &self.source
            }

            /// The position of a byte offset in the source. An offset past the
            /// end is the end of the source, and one inside a multi-byte
            /// character is that character.
            pub fn position(&self, byte: usize) -> $crate::Position {
                self.lines.position(&self.source, byte)
            }

            /// The byte offset of a position: the inverse of `position`. The
            /// column may be one past the line's last character, for the end
            /// of the line. `None` for a position outside the source.
            pub fn offset(&self, position: $crate::Position) -> Option<usize> {
                self.lines.offset(&self.source, position)
            }

            /// How many lines the source has, counted as [`str::lines`] does:
            /// a final line break does not start another line, and an empty
            /// source has none.
            pub fn line_count(&self) -> usize {
                self.lines.line_count(&self.source)
            }

            /// The byte range of a line (1-based), without its `\n` or `\r\n`.
            pub fn line_range(&self, line: usize) -> Option<std::ops::Range<usize>> {
                self.lines.line_range(&self.source, line)
            }

            /// The text of a line (1-based), without its `\n` or `\r\n`.
            pub fn line_text(&self, line: usize) -> Option<&str> {
                self.line_range(line).map(|range| &self.source[range])
            }

            /// Every line with its 1-based number, as [`str::lines`] gives them.
            pub fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
                (1..=self.line_count()).map(|line| (line, self.line_text(line).unwrap_or("")))
            }

            fn syntax_error(&self, start: usize, end: usize, message: &str) -> $crate::SyntaxError {
                $crate::SyntaxError {
                    start: self.position(start),
                    end: self.position(end),
                    range: start..end,
                    message: message.to_string(),
                }
            }
        }
    };
}

pub(crate) use line_methods;
