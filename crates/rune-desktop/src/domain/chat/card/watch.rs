//! An Archductor watch digest: the note the background service posts into
//! an Archductor's chat when something it watches changes.
//!
//! It arrives as a message of the reader's, in prose. CLEANUP.md §5 asks
//! for a structured digest; until then this is the one reader of that
//! prose.

/// Every digest starts with this.
pub const PREFIX: &str = "[Archductor watch]";

const STOPPED: &str = "no longer monitoring";
const TARGETS_CHANGED: &str = "targets changed";
const BULLET: &str = "- ";
/// Between the workspace and the chat in a change line.
const CHAT_MARK: &str = " · chat";

/// How a change reads at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    /// The chat is waiting for the reader.
    Waiting,
    /// The chat stalled or failed.
    Trouble,
    Finished,
    Quiet,
}

/// What the daemon says about a chat, by how the sentence starts.
const TONES: [(&str, Tone); 4] = [
    ("is waiting for input", Tone::Waiting),
    ("looks stalled", Tone::Trouble),
    ("failed", Tone::Trouble),
    ("finished", Tone::Finished),
];

/// One watched chat that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub workspace: String,
    /// The chat's title, when it has one.
    pub chat: Option<String>,
    pub chat_id: i64,
    /// What happened, as the daemon put it.
    pub what: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Digest {
    /// Watched chats changed state.
    Changes(Vec<Change>),
    /// The list of what is watched changed; these are the new entries.
    Targets(Vec<String>),
    /// Nothing is watched any more.
    Stopped,
    /// A digest in a shape this build does not know, shown as its text.
    Note(String),
}

/// Read `body` as a digest, or `None` when it is an ordinary message.
#[must_use]
pub fn parse(body: &str) -> Option<Digest> {
    let text = body.trim().strip_prefix(PREFIX)?;
    let mut lines = text.lines();
    let head = lines.next().unwrap_or_default().trim();
    let bullets: Vec<&str> = lines
        .filter_map(|line| line.trim().strip_prefix(BULLET))
        .map(str::trim)
        .collect();
    let note = || Digest::Note(if head.is_empty() { text.trim() } else { head }.to_owned());
    let lower = head.to_lowercase();
    if lower.contains(STOPPED) {
        return Some(Digest::Stopped);
    }
    if lower.contains(TARGETS_CHANGED) {
        return Some(if bullets.is_empty() {
            note()
        } else {
            Digest::Targets(bullets.into_iter().map(str::to_owned).collect())
        });
    }
    let changes: Vec<Change> = bullets.into_iter().filter_map(change).collect();
    Some(if changes.is_empty() {
        note()
    } else {
        Digest::Changes(changes)
    })
}

/// `berlin · chat "Fix the parser" (#12) is waiting for input`. The title
/// is optional and may itself hold a quote: the anchor is the last
/// `(#<id>) ` in the line.
fn change(line: &str) -> Option<Change> {
    let (workspace, rest) = line.split_once(CHAT_MARK)?;
    let id_at = rest.rfind(" (#")?;
    let (title, after) = rest.split_at(id_at);
    let (id, what) = after.strip_prefix(" (#")?.split_once(") ")?;
    let title = title.trim();
    let chat = match title.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(title) if !title.is_empty() => Some(title.to_owned()),
        Some(_) => None,
        None if title.is_empty() => None,
        None => return None,
    };
    Some(Change {
        workspace: workspace.trim().to_owned(),
        chat,
        chat_id: id.parse().ok()?,
        what: what.trim().to_owned(),
        tone: tone(what),
    })
}

fn tone(what: &str) -> Tone {
    let what = what.trim().to_lowercase();
    TONES
        .iter()
        .find(|(start, _)| what.starts_with(start))
        .map_or(Tone::Quiet, |(_, tone)| *tone)
}
