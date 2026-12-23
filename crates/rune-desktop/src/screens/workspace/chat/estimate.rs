//! A guess at a row's height before it has been laid out, so the scroll
//! bar is nearly right for rows nobody has seen. Rune replaces each guess
//! with the measured height the first time the row is drawn.

use crate::domain::chat::{Row, RowShape};
use crate::theme::{TextStyle, size, space, typography};

/// The estimated height of `row`, without the spacing above it.
#[must_use]
pub fn height(row: &Row) -> f32 {
    match row.kind.shape() {
        Some(RowShape::UserMessage) => {
            text(&row.body, typography::BODY, size::CHAT_BUBBLE) + space::MD + space::MD
        }
        Some(RowShape::AssistantMessage) => text(&row.body, typography::BODY, size::CHAT_MEASURE),
        Some(RowShape::Reasoning) => text(&row.body, typography::SMALL, size::CHAT_MEASURE_QUIET),
        Some(RowShape::Event) | None => size::CHAT_EVENT_ROW,
    }
}

/// The height of `body` wrapped at `width`.
fn text(body: &str, style: TextStyle, width: f32) -> f32 {
    let per_line = style.characters_in(width);
    let lines: usize = body
        .lines()
        .map(|line| line.chars().count().div_ceil(per_line).max(1))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let lines = lines.max(1) as f32;
    lines * style.line()
}

#[cfg(test)]
mod tests {
    use super::height;
    use crate::domain::chat::Row;
    use crate::theme::size;

    #[test]
    fn longer_messages_are_estimated_taller() {
        let short = Row::local("a".to_owned(), "hi");
        let long = Row::local("b".to_owned(), &"word ".repeat(400));
        let lines = Row::local("c".to_owned(), "one\ntwo\nthree");
        assert!(height(&long) > height(&short) * 4.0);
        assert!(height(&lines) > height(&short));
        assert!(height(&short) >= size::CHAT_EVENT_ROW);
    }
}
