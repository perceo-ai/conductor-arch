//! The part of a message body a person should see.
//!
//! Messages carry blocks written for the agent or for Archductor itself.
//! They are removed here, when a row is decoded, so no view has to.
//! CLEANUP.md §5 asks the daemon to leave them out of the projection.

/// Paired tags whose whole block is hidden.
const HIDDEN_BLOCKS: [&str; 3] = [
    "archductor_metadata",
    "archductor_hidden_instruction",
    "tools-used-before-summary",
];

/// A self-closing tag that is hidden.
const ATTACHMENT_TAG: &str = "<archductor_attachment";

/// `body` without hidden blocks, with runs of blank lines collapsed and the
/// ends trimmed.
#[must_use]
pub fn visible(body: &str) -> String {
    let mut text = body.to_owned();
    for tag in HIDDEN_BLOCKS {
        text = without_blocks(&text, tag);
    }
    text = without_attachments(&text);
    collapse_blank_lines(text.trim())
}

/// Remove every `<tag ...>...</tag>`. An opening tag with no close is left
/// as written: half a block is more likely prose than metadata.
fn without_blocks(text: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let (before, from_open) = rest.split_at(start);
        let Some(end) = from_open.find(&close) else {
            break;
        };
        kept.push_str(before);
        rest = from_open.get(end + close.len()..).unwrap_or_default();
    }
    kept.push_str(rest);
    kept
}

fn without_attachments(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(ATTACHMENT_TAG) {
        let (before, from_open) = rest.split_at(start);
        let Some(end) = from_open.find("/>") else {
            break;
        };
        kept.push_str(before);
        rest = from_open.get(end + 2..).unwrap_or_default();
    }
    kept.push_str(rest);
    kept
}

/// At most one blank line between paragraphs.
fn collapse_blank_lines(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut newlines = 0;
    for character in text.chars() {
        if character == '\n' {
            newlines += 1;
            if newlines > 2 {
                continue;
            }
        } else {
            newlines = 0;
        }
        kept.push(character);
    }
    kept
}

/// One line of `body` for a tooltip or a screen reader: whitespace runs
/// become single spaces, and anything past `limit` characters is cut with an
/// ellipsis.
#[must_use]
pub fn preview(body: &str, limit: usize) -> String {
    let line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= limit {
        return line;
    }
    let kept: String = line.chars().take(limit.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::{preview, visible};

    #[test]
    fn hidden_blocks_are_removed() {
        let body = "Fix the test\n<archductor_metadata>{\"a\":1}</archductor_metadata>\n\n\n\nThanks\n<archductor_attachment path=\"a.png\" />";
        assert_eq!(visible(body), "Fix the test\n\nThanks");
    }

    #[test]
    fn every_hidden_tag_is_known() {
        for tag in [
            "archductor_metadata",
            "archductor_hidden_instruction",
            "tools-used-before-summary",
        ] {
            let body = format!("a<{tag}>secret</{tag}>b");
            assert_eq!(visible(&body), "ab", "{tag}");
        }
    }

    #[test]
    fn an_unclosed_block_is_left_alone() {
        assert_eq!(
            visible("why does <archductor_metadata> appear"),
            "why does <archductor_metadata> appear"
        );
    }

    #[test]
    fn preview_is_one_line_and_cut_with_an_ellipsis() {
        assert_eq!(preview("  one\n\ntwo   three ", 40), "one two three");
        assert_eq!(preview("alpha beta gamma", 10), "alpha bet…");
        assert_eq!(preview("alpha beta gamma", 10).chars().count(), 10);
        assert_eq!(preview("", 10), "");
        assert_eq!(preview("é".repeat(20).as_str(), 5), "éééé…");
    }
}
