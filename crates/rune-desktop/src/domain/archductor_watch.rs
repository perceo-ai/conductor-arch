//! Watch updates: what the background service posts into an Archductor's
//! chat when something it watches changes.
//!
//! They arrive as ordinary messages from the reader, as prose written by
//! `archductor_core::archductors::digest_message`. This is the one place that
//! reads that prose back; `docs/rune/CLEANUP.md` asks the daemon for a
//! structured digest instead. A message in a shape this build does not know
//! is shown as its text.

/// What every watch update starts with.
const PREFIX: &str = "[Archductor watch]";
const NOTHING_WATCHED: &str = "no longer monitoring";
const WATCH_LIST_CHANGED: &str = "targets changed";

/// How a change reads at a glance. The daemon's words beside it say the
/// same thing, so the mark is never the only cue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// An agent is waiting for the reader.
    Waiting,
    /// Stalled or failed.
    Trouble,
    Finished,
    Other,
}

impl Tone {
    fn of(what: &str) -> Self {
        let what = what.trim().to_lowercase();
        if what.starts_with("is waiting for input") {
            Self::Waiting
        } else if what.starts_with("looks stalled") || what.starts_with("failed") {
            Self::Trouble
        } else if what.starts_with("finished") {
            Self::Finished
        } else {
            Self::Other
        }
    }
}

/// One watched chat that changed state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub workspace: String,
    /// The chat's title, when the daemon knew one.
    pub title: Option<String>,
    pub thread_id: i64,
    /// What happened, as the daemon phrased it: "is waiting for input".
    pub what: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Digest {
    /// Watched chats changed state.
    Changes(Vec<Change>),
    /// What it watches changed; each line is one thing it now watches, as
    /// the daemon named it.
    Watching(Vec<String>),
    /// It watches nothing now.
    Nothing,
    /// A watch update in a shape this build does not know.
    Text(String),
}

/// Read a watch update, or `None` when `body` is not one.
#[must_use]
pub fn parse(body: &str) -> Option<Digest> {
    let text = body.trim().strip_prefix(PREFIX)?;
    let mut lines = text.lines();
    let head = lines.next().unwrap_or_default().trim();
    let bullets: Vec<&str> = lines
        .filter_map(|line| line.trim().strip_prefix("- "))
        .collect();
    let plain = || Digest::Text(if head.is_empty() { text.trim() } else { head }.to_owned());

    let lowered = head.to_lowercase();
    if lowered.contains(NOTHING_WATCHED) {
        return Some(Digest::Nothing);
    }
    if lowered.contains(WATCH_LIST_CHANGED) {
        if bullets.is_empty() {
            return Some(plain());
        }
        let watching = bullets.iter().map(|line| line.trim().to_owned()).collect();
        return Some(Digest::Watching(watching));
    }
    let changes: Vec<Change> = bullets.iter().filter_map(|line| change(line)).collect();
    Some(if changes.is_empty() {
        plain()
    } else {
        Digest::Changes(changes)
    })
}

/// `berlin · chat "Fix the parser" (#12) is waiting for input`. The title is
/// optional and may itself hold a quote: it ends at the last `" (#`.
fn change(line: &str) -> Option<Change> {
    let (workspace, rest) = line.split_once(" \u{b7} chat")?;
    let (title, rest) = match rest.strip_prefix(" \"") {
        Some(quoted) => {
            let (title, rest) = quoted.rsplit_once("\" (#")?;
            (Some(title), rest)
        }
        None => (None, rest.strip_prefix(" (#")?),
    };
    let (id, what) = rest.split_once(") ")?;
    Some(Change {
        workspace: workspace.to_owned(),
        title: title.filter(|title| !title.is_empty()).map(str::to_owned),
        thread_id: id.parse().ok()?,
        what: what.trim().to_owned(),
        tone: Tone::of(what),
    })
}

#[cfg(test)]
mod tests {
    use super::{Change, Digest, Tone, parse};

    #[test]
    fn an_ordinary_message_is_not_a_watch_update() {
        assert_eq!(parse("Please check the release lanes"), None);
    }

    #[test]
    fn changes_name_each_chat_and_what_happened() {
        let body = "[Archductor watch] Your monitored chats changed:\n\
            - berlin \u{b7} chat \"Fix the \"parser\"\" (#12) is waiting for input\n\
            - berlin \u{b7} chat (#13) looks stalled (no progress for 10+ min, in Bash)\n\
            - tokyo \u{b7} chat \"Ship it\" (#2) finished its turn\n\
            - tokyo \u{b7} chat (#3) starting\n";
        let Some(Digest::Changes(changes)) = parse(body) else {
            panic!("not read as changes");
        };
        assert_eq!(
            changes[0],
            Change {
                workspace: "berlin".to_owned(),
                title: Some("Fix the \"parser\"".to_owned()),
                thread_id: 12,
                what: "is waiting for input".to_owned(),
                tone: Tone::Waiting,
            }
        );
        let tones: Vec<Tone> = changes.iter().map(|change| change.tone).collect();
        assert_eq!(
            tones,
            [Tone::Waiting, Tone::Trouble, Tone::Finished, Tone::Other]
        );
        assert_eq!(changes[1].title, None);
    }

    #[test]
    fn a_new_watch_list_is_listed_as_the_daemon_named_it() {
        let body = "[Archductor watch] Your targets changed. You now monitor:\n\
            - workspace berlin (all chats)\n\
            - chat \"Ship it\" (#2) in workspace tokyo\n\
            Take a quick look at their current state.";
        assert_eq!(
            parse(body),
            Some(Digest::Watching(vec![
                "workspace berlin (all chats)".to_owned(),
                "chat \"Ship it\" (#2) in workspace tokyo".to_owned(),
            ]))
        );
        assert_eq!(
            parse("[Archductor watch] You are no longer monitoring anything."),
            Some(Digest::Nothing)
        );
    }

    #[test]
    fn an_unknown_shape_is_shown_as_its_text() {
        assert_eq!(
            parse("  [Archductor watch] Something new happened"),
            Some(Digest::Text("Something new happened".to_owned()))
        );
        assert_eq!(
            parse("[Archductor watch]\n- not a change line"),
            Some(Digest::Text("- not a change line".to_owned()))
        );
    }
}
