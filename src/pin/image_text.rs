use eframe::egui::{Pos2, Rect};
use std::{
    ops::Range,
    sync::{Arc, Weak},
};
use unicode_segmentation::UnicodeSegmentation;

/// Bounds use the unflipped image's fractions from its top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    pub bytes: Range<usize>,
    pub bounds: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub bounds: Rect,
    pub spans: Vec<TextSpan>,
}

impl TextLine {
    fn right_to_left(&self) -> bool {
        self.spans
            .first()
            .zip(self.spans.last())
            .is_some_and(|(first, last)| first.bounds.center().x > last.bounds.center().x)
    }

    /// Keep measured glyph bounds and subdivide OCR boxes that cover several
    /// graphemes. A grapheme may also cover several overlapping scalar boxes.
    pub(crate) fn grapheme_bounds(&self) -> Vec<TextSpan> {
        let mut characters = self
            .text
            .grapheme_indices(true)
            .map(|(start, text)| TextSpan {
                bytes: start..start + text.len(),
                bounds: Rect::NOTHING,
            })
            .collect::<Vec<_>>();
        let right_to_left = self.right_to_left();
        for span in &self.spans {
            if span.bytes.is_empty() || !span.bounds.is_positive() {
                continue;
            }
            let from = characters.partition_point(|cell| cell.bytes.end <= span.bytes.start);
            let to = characters.partition_point(|cell| cell.bytes.start < span.bytes.end);
            subdivide(&mut characters[from..to], span.bounds, right_to_left);
        }
        if !characters.iter().any(|cell| cell.bounds.is_positive()) {
            subdivide(&mut characters, self.bounds, right_to_left);
        }
        characters.retain(|cell| cell.bounds.is_positive());
        characters
    }

    fn nearest_character(&self, point: Pos2) -> Option<TextSpan> {
        self.grapheme_bounds().into_iter().min_by(|a, b| {
            let distance = |span: &TextSpan| {
                (point.x - point.x.clamp(span.bounds.left(), span.bounds.right())).abs()
            };
            distance(a).total_cmp(&distance(b)).then_with(|| {
                (point.x - a.bounds.center().x)
                    .abs()
                    .total_cmp(&(point.x - b.bounds.center().x).abs())
            })
        })
    }
}

fn subdivide(spans: &mut [TextSpan], bounds: Rect, right_to_left: bool) {
    let count = spans.len();
    for (index, span) in spans.iter_mut().enumerate() {
        let index = if right_to_left {
            count - 1 - index
        } else {
            index
        };
        let x = |step| bounds.left() + bounds.width() * step as f32 / count as f32;
        let cell = Rect::from_min_max(
            Pos2::new(x(index), bounds.top()),
            Pos2::new(x(index + 1), bounds.bottom()),
        );
        span.bounds = span.bounds.union(cell);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextCursor {
    line: usize,
    byte: usize,
}

/// A queued copy can only resolve against the OCR result it was selected from.
#[derive(Clone, Debug)]
pub struct ImageTextSelection {
    source: Weak<ImageText>,
    anchor: TextCursor,
    head: TextCursor,
}

impl PartialEq for ImageTextSelection {
    fn eq(&self, other: &Self) -> bool {
        self.source.ptr_eq(&other.source) && self.anchor == other.anchor && self.head == other.head
    }
}

impl ImageTextSelection {
    pub fn new(source: Weak<ImageText>, anchor: TextCursor, head: TextCursor) -> Option<Self> {
        (anchor != head).then_some(Self {
            source,
            anchor,
            head,
        })
    }

    pub(crate) fn copy_from(&self, current: &Arc<ImageText>) -> Option<String> {
        std::ptr::eq(self.source.as_ptr(), Arc::as_ptr(current))
            .then(|| current.selection_text(self.anchor, self.head))
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct ImageText(pub Vec<TextLine>);

impl ImageText {
    pub fn hit(&self, point: Pos2) -> bool {
        self.0.iter().any(|line| line.bounds.contains(point))
    }

    pub fn cursor(&self, point: Pos2) -> Option<TextCursor> {
        let (index, line) = self.nearest_line(point)?;
        let byte = if let Some(span) = line.nearest_character(point) {
            if (point.x < span.bounds.center().x) ^ line.right_to_left() {
                span.bytes.start
            } else {
                span.bytes.end
            }
        } else if point.x < line.bounds.center().x {
            0
        } else {
            line.text.len()
        };
        Some(TextCursor { line: index, byte })
    }

    pub fn word_at(&self, point: Pos2) -> Option<(TextCursor, TextCursor)> {
        let (index, line) = self.nearest_line(point)?;
        let character = line.nearest_character(point)?;
        let (start, word) = line
            .text
            .split_word_bound_indices()
            .find(|(start, word)| (*start..*start + word.len()).contains(&character.bytes.start))?;
        Some(Self::range(index, start..start + word.len()))
    }

    pub fn line_at(&self, point: Pos2) -> Option<(TextCursor, TextCursor)> {
        let (index, line) = self.nearest_line(point)?;
        Some(Self::range(index, 0..line.text.len()))
    }

    fn nearest_line(&self, point: Pos2) -> Option<(usize, &TextLine)> {
        self.0.iter().enumerate().min_by(|(_, a), (_, b)| {
            a.bounds
                .distance_sq_to_pos(point)
                .total_cmp(&b.bounds.distance_sq_to_pos(point))
        })
    }

    fn range(line: usize, bytes: Range<usize>) -> (TextCursor, TextCursor) {
        (
            TextCursor {
                line,
                byte: bytes.start,
            },
            TextCursor {
                line,
                byte: bytes.end,
            },
        )
    }

    pub fn all_text(&self) -> String {
        self.0
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn selection_text(&self, anchor: TextCursor, head: TextCursor) -> String {
        if anchor == head {
            return String::new();
        }
        self.selection(anchor, head)
            .map(|(line, bytes)| &line.text[bytes])
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn selection_bounds(
        &self,
        anchor: TextCursor,
        head: TextCursor,
    ) -> impl Iterator<Item = Rect> + '_ {
        self.selection(anchor, head).filter_map(|(line, bytes)| {
            if bytes.is_empty() {
                return None;
            }
            let bounds = line
                .grapheme_bounds()
                .into_iter()
                .filter(|span| span.bytes.start < bytes.end && span.bytes.end > bytes.start)
                .fold(Rect::NOTHING, |bounds, span| bounds.union(span.bounds));
            Some(if bounds.is_positive() {
                bounds
            } else {
                line.bounds
            })
        })
    }

    fn selection(
        &self,
        a: TextCursor,
        b: TextCursor,
    ) -> impl Iterator<Item = (&TextLine, Range<usize>)> + '_ {
        let (start, end) = (a.min(b), a.max(b));
        self.0[start.line..=end.line]
            .iter()
            .enumerate()
            .map(move |(index, line)| {
                let index = start.line + index;
                let from = if index == start.line { start.byte } else { 0 };
                let to = if index == end.line {
                    end.byte
                } else {
                    line.text.len()
                };
                (line, from..to)
            })
    }
}
