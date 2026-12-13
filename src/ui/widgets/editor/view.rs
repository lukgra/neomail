//! Soft-wrapping layout: mapping the document to visual lines and the visible window.

use unicode_width::UnicodeWidthChar;

use super::Editor;

/// What to draw: the visible lines and where the cursor is inside the area.
pub struct View {
    pub lines: Vec<String>,
    pub cursor: (u16, u16),
}

impl Editor {
    pub(super) fn visual(&self) -> Vec<(usize, usize, usize)> {
        let width = if self.multiline {
            self.width
        } else {
            usize::MAX / 2
        };
        self.lines
            .iter()
            .enumerate()
            .flat_map(|(row, line)| {
                segments(line, width)
                    .into_iter()
                    .map(move |(start, end)| (row, start, end))
            })
            .collect()
    }

    /// Index of the visual line holding the cursor and the cursor's x within it.
    pub(super) fn cursor_visual(&self, visual_rows: &[(usize, usize, usize)]) -> (usize, usize) {
        let index = visual_rows
            .iter()
            .rposition(|&(line_row, segment_start, _)| {
                line_row == self.row && segment_start <= self.col
            })
            .unwrap_or(0);
        let start = visual_rows[index].1;
        let chars = self.line_chars();
        (index, text_width(&chars[start..self.col.min(chars.len())]))
    }

    /// Rightmost cursor column on a visual line: before the break, except on a line's last row.
    pub(super) fn max_col(visual_rows: &[(usize, usize, usize)], index: usize) -> usize {
        let (row, start, end) = visual_rows[index];
        let last = visual_rows.get(index + 1).is_none_or(|next| next.0 != row);
        if last {
            end
        } else {
            end.saturating_sub(1).max(start)
        }
    }

    pub(super) fn col_for_x(
        &self,
        visual_rows: &[(usize, usize, usize)],
        index: usize,
        target_x: usize,
    ) -> usize {
        let (row, start, _) = visual_rows[index];
        let chars: Vec<char> = self.lines[row].chars().collect();
        let max = Self::max_col(visual_rows, index);
        let mut col = start;
        let mut used_width = 0;
        while col < max {
            let character_width = char_width(chars[col]);
            if used_width + character_width > target_x {
                break;
            }
            used_width += character_width;
            col += 1;
        }
        col
    }

    /// Lays the text out for `width` x `height` cells and keeps the cursor visible.
    pub fn view(&mut self, width: u16, height: u16) -> View {
        let (width, height) = (usize::from(width.max(1)), usize::from(height.max(1)));
        if !self.multiline {
            return self.view_single(width);
        }
        self.width = width;
        let visual_rows = self.visual();
        let (index, cursor_x) = self.cursor_visual(&visual_rows);
        if index < self.scroll {
            self.scroll = index;
        } else if index >= self.scroll + height {
            self.scroll = index + 1 - height;
        }
        self.scroll = self.scroll.min(visual_rows.len().saturating_sub(1));
        let lines = visual_rows
            .iter()
            .skip(self.scroll)
            .take(height)
            .map(|&(line_row, start, end)| {
                self.lines[line_row]
                    .chars()
                    .skip(start)
                    .take(end - start)
                    .collect()
            })
            .collect();
        View {
            lines,
            cursor: (cursor_x.min(width - 1) as u16, (index - self.scroll) as u16),
        }
    }

    pub(super) fn view_single(&mut self, width: usize) -> View {
        let chars = self.line_chars();
        if self.col < self.scroll {
            self.scroll = self.col;
        }
        // Slide right until the cursor fits (keeping one cell free for it).
        while self.scroll < self.col && text_width(&chars[self.scroll..self.col]) >= width {
            self.scroll += 1;
        }
        let mut shown = String::new();
        let mut used_width = 0;
        for &character in &chars[self.scroll.min(chars.len())..] {
            if used_width + char_width(character) > width {
                break;
            }
            used_width += char_width(character);
            shown.push(character);
        }
        let cursor_x = text_width(&chars[self.scroll.min(self.col)..self.col]);
        View {
            lines: vec![shown],
            cursor: (cursor_x.min(width - 1) as u16, 0),
        }
    }
}

pub(super) fn char_width(character: char) -> usize {
    character.width().unwrap_or(0)
}

pub(super) fn text_width(chars: &[char]) -> usize {
    chars.iter().map(|&character| char_width(character)).sum()
}

pub(super) fn byte_index(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map_or(line.len(), |(byte_offset, _)| byte_offset)
}

/// Splits a line into display rows as character ranges, breaking after spaces.
pub(super) fn segments(line: &str, width: usize) -> Vec<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let width = width.max(2);
    let mut segs = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let (mut used_width, mut position, mut last_space) = (0, start, None);
        while position < chars.len() {
            let character_width = char_width(chars[position]);
            if used_width + character_width > width {
                break;
            }
            used_width += character_width;
            if chars[position] == ' ' {
                last_space = Some(position);
            }
            position += 1;
        }
        if position >= chars.len() {
            segs.push((start, chars.len()));
            return segs;
        }
        let brk = match last_space {
            Some(space) if space + 1 > start => space + 1,
            _ if position == start => position + 1,
            _ => position,
        };
        segs.push((start, brk));
        start = brk;
    }
    if segs.is_empty() {
        segs.push((0, 0));
    }
    segs
}
