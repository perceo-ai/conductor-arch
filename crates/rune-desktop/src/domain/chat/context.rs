//! Background a new chat can start with: past chats (what was said, not the
//! tool calls), plans saved in the workspace, and saved summaries.
//!
//! A person picks these on a chat's empty screen. They ride on the next
//! message only: the agent gets [`preamble`] in front of what was typed, and
//! the message as shown gets [`markers`] after it, so the reader can see what
//! went along without reading it all again.

use archductor_core::archcar::protocol::ArchcarChatTranscriptMessage;

/// The wire values of the two roles a transcript carries.
const USER: &str = "user";
const AGENT: &str = "agent";

/// What the agent is told the attached blocks are. Part of the prompt, so
/// it is not interface copy and is not translated.
const PREAMBLE: &str = "Context attached from Archductor (background only — do not act on it yet):";

/// Which thing was picked. Also what makes two picks the same pick.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PickId {
    /// A past chat, by its id.
    Transcript(i64),
    /// A plan file, by its path in the workspace.
    Plan(String),
    /// A saved summary, by its id.
    Summary(i64),
}

/// One thing attached to the next message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub id: PickId,
    /// What the chip and the marker in the sent message say.
    pub label: String,
    /// The markdown block handed to the agent.
    pub body: String,
}

impl Pick {
    #[must_use]
    pub fn transcript(
        thread_id: i64,
        title: &str,
        messages: &[ArchcarChatTranscriptMessage],
    ) -> Self {
        let lines = messages
            .iter()
            .filter(|message| !message.content.trim().is_empty())
            .map(|message| format!("{}: {}", speaker(&message.role), message.content.trim()));
        let body = std::iter::once(format!("### Chat transcript — {title}"))
            .chain(std::iter::once(String::new()))
            .chain(lines)
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            id: PickId::Transcript(thread_id),
            label: title.to_owned(),
            body,
        }
    }

    #[must_use]
    pub fn plan(title: &str, path: &str, text: &str) -> Self {
        Self {
            id: PickId::Plan(path.to_owned()),
            label: title.to_owned(),
            body: format!("### Plan — {title} ({path})\n\n{}", text.trim()),
        }
    }

    #[must_use]
    pub fn summary(id: i64, label: &str, text: &str) -> Self {
        Self {
            id: PickId::Summary(id),
            label: label.to_owned(),
            body: format!("### Summary — {label}\n\n{}", text.trim()),
        }
    }
}

/// A transcript names who spoke. A role this build does not know is kept
/// as sent rather than dropped.
fn speaker(role: &str) -> &str {
    match role {
        USER => "User",
        AGENT => "Agent",
        other => other,
    }
}

/// What goes in front of the message the agent receives. Empty when nothing
/// is attached, so an ordinary message is sent untouched.
#[must_use]
pub fn preamble(picks: &[Pick]) -> String {
    let blocks: Vec<&str> = picks
        .iter()
        .map(|pick| pick.body.trim())
        .filter(|body| !body.is_empty())
        .collect();
    if blocks.is_empty() {
        return String::new();
    }
    format!("{PREAMBLE}\n\n{}", blocks.join("\n\n"))
}

/// What goes after the message as the reader sees it: one `{label}` per
/// pick, which the timeline draws as a chip.
#[must_use]
pub fn markers(picks: &[Pick]) -> String {
    picks
        .iter()
        .map(|pick| format!("{{{}}}", pick.label))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first line of a summary that says something, without its markdown
/// heading marks: what a summary is called on its chip.
#[must_use]
pub fn summary_label(markdown: &str) -> Option<&str> {
    markdown
        .lines()
        .map(|line| line.trim_start_matches('#').trim())
        .find(|line| !line.is_empty())
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::ArchcarChatTranscriptMessage;

    use super::{Pick, markers, preamble, summary_label};

    fn said(role: &str, content: &str) -> ArchcarChatTranscriptMessage {
        ArchcarChatTranscriptMessage {
            role: role.to_owned(),
            content: content.to_owned(),
            created_at: String::new(),
        }
    }

    #[test]
    fn a_transcript_names_who_spoke_and_skips_empty_lines() {
        let pick = Pick::transcript(
            4,
            "Retry queue",
            &[
                said("user", " Why? "),
                said("agent", "  "),
                said("agent", "Because."),
            ],
        );
        assert_eq!(
            pick.body,
            "### Chat transcript — Retry queue\n\nUser: Why?\nAgent: Because."
        );
    }

    #[test]
    fn nothing_attached_sends_the_message_untouched() {
        assert_eq!(preamble(&[]), "");
        assert_eq!(markers(&[]), "");
    }

    #[test]
    fn picks_are_joined_under_one_heading_in_the_order_picked() {
        let picks = [
            Pick::plan("Ship it", ".context/plans/ship.md", "1. Ship\n"),
            Pick::summary(2, "Where we are", "Half way."),
        ];
        let text = preamble(&picks);
        assert!(text.starts_with("Context attached from Archductor"));
        assert!(text.contains(
            "### Plan — Ship it (.context/plans/ship.md)\n\n1. Ship\n\n### Summary — Where we are"
        ));
        assert_eq!(markers(&picks), "{Ship it} {Where we are}");
    }

    #[test]
    fn a_summary_is_called_by_its_first_line() {
        assert_eq!(
            summary_label("\n## Where we are\nHalf way."),
            Some("Where we are")
        );
        assert_eq!(summary_label("  \n"), None);
    }
}
