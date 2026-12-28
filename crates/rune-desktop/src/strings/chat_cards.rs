//! Chat rows and cards: what each row says about itself.

use crate::domain::GitStateKind;
use crate::domain::chat::card::Verb;
use crate::domain::chat::card::todo::State as TodoState;
use crate::domain::chat::card::watch::Tone;
use crate::strings::chat::FAILED;

pub const SHOW_DETAILS: &str = "Show details";
pub const HIDE_DETAILS: &str = "Hide details";
pub const REPORT_LABEL: &str = "Subagent report";
pub const OUTPUT_LABEL: &str = "Command output";
pub const RESULT_LABEL: &str = "Result";
pub const TODO_LIST_LABEL: &str = "To-do list";
pub const NESTED_LABEL: &str = "Subagent activity";
pub const OPEN_IN_TAB: &str = "Open in a tab";
pub const SUBAGENT_GONE: &str = "This subagent's work is not loaded";
pub const SUBAGENT_GONE_DETAIL: &str = "Show earlier messages in the chat to bring it back.";
/// A subagent whose agent ended before it could report.
pub const SUBAGENT_CUT_OFF: &str = "Ended with the chat's agent, before it reported back.";
pub const NO_CHANGES: &str = "No changes.";
pub const IMAGE_LOADING: &str = "Loading image…";
pub const IMAGE_ENLARGE: &str = "Show larger";
pub const IMAGE_PREVIOUS: &str = "Previous image";
pub const IMAGE_NEXT: &str = "Next image";
pub const IMAGE_COPY: &str = "Copy image";
pub const IMAGE_SAVE: &str = "Save as…";
pub const IMAGE_COPIED: &str = "Image copied";
pub const IMAGE_SAVED: &str = "Image saved";
pub const IMAGE_NOT_COPIED: &str = "The image could not be copied";
pub const IMAGE_NOT_SAVED: &str = "The image could not be saved";

/// Where the picture on show is among all of the chat's.
#[must_use]
pub fn image_place(index: usize, total: usize) -> String {
    format!("{} of {total} in this chat", index + 1)
}

/// The name offered for a saved picture.
#[must_use]
pub fn image_file(extension: &str) -> String {
    format!("image.{extension}")
}
pub const OPEN_FILE: &str = "Open this file";

/// `#311 · checks failed`: what a link to a pull request says of it.
#[must_use]
pub fn pull_request(number: i64, standing: GitStateKind) -> String {
    let standing = match standing {
        GitStateKind::Merged => "merged",
        GitStateKind::Closed => "closed",
        GitStateKind::ChecksFailed => "checks failed",
        GitStateKind::ChecksRunning => "checks running",
        GitStateKind::Ready => "checks passed",
        _ => "open",
    };
    format!("#{number} \u{b7} {standing}")
}

pub const WATCH_TITLE: &str = "Watch update";
pub const WATCH_TARGETS: &str = "Targets changed";
pub const WATCH_STOPPED: &str = "No longer monitoring anything.";
pub const FILE_OPEN_FAILED: &str = "The file could not be opened";

/// The word in front of a card's target.
#[must_use]
pub const fn verb(verb: Verb) -> &'static str {
    match verb {
        Verb::Ran => "Ran",
        Verb::Read => "Read",
        Verb::Searched => "Searched",
        Verb::Wrote => "Wrote",
        Verb::Edited => "Edited",
        Verb::Asked => "Asked",
        Verb::Used => "Used",
        Verb::Opened => "Opened",
        Verb::Added => "Added",
        Verb::Deleted => "Deleted",
        Verb::Background => "Background",
        Verb::Error => "Error",
        Verb::Retrying => "Retrying the request",
        Verb::Hook => "Hook",
        Verb::Subagent => "Subagent",
        Verb::Todos => "To-dos",
    }
}

/// A card's title in one line: what a screen reader calls its expander.
#[must_use]
pub fn card_title(word: Verb, target: &str) -> String {
    if target.is_empty() {
        verb(word).to_owned()
    } else {
        format!("{} {target}", verb(word))
    }
}

/// A card's title with its state said in words, for a screen reader.
/// How far through its list a to-do card is.
#[must_use]
pub fn todo_progress(done: usize, total: usize) -> String {
    format!("{done} of {total} done")
}

#[must_use]
pub const fn todo_state(state: TodoState) -> &'static str {
    match state {
        TodoState::Done => "Done",
        TodoState::Active => "In progress",
        TodoState::Open => "Not started",
    }
}

/// One to-do item for a screen reader: its state, then its text.
#[must_use]
pub fn todo_item(state: TodoState, text: &str) -> String {
    format!("{}: {text}", todo_state(state))
}

/// What a failed card says beside its title. A command that says it failed
/// and ended with 0 was stopped by something other than itself.
#[must_use]
pub fn failed(exit_code: Option<i32>) -> String {
    match exit_code {
        Some(code) if code != 0 => format!("Exit code {code}"),
        _ => FAILED.to_owned(),
    }
}

/// The same for a screen reader, which has no colour to go by.
#[must_use]
pub fn failed_aloud(exit_code: Option<i32>) -> String {
    match exit_code {
        Some(code) if code != 0 => format!("{FAILED}, exit code {code}"),
        _ => FAILED.to_owned(),
    }
}

/// How many things a subagent did.
#[must_use]
pub fn action_count(count: usize) -> String {
    if count == 1 {
        "1 action".to_owned()
    } else {
        format!("{count} actions")
    }
}

/// The button that brings back a subagent's older rows.
#[must_use]
pub fn show_earlier_actions(hidden: usize) -> String {
    format!("Show earlier actions ({hidden})")
}

/// What a picture is, for someone who cannot see it.
#[must_use]
pub fn image_alt(index: usize, total: usize, card: &str) -> String {
    if total <= 1 {
        format!("Image from “{card}”")
    } else {
        format!("Image {} of {total} from “{card}”", index + 1)
    }
}

/// The button that loads a picture too large to load unasked.
/// A picture's button or its status: the picture, then what is said of it.
#[must_use]
pub fn image_action(alt: &str, action: &str) -> String {
    format!("{alt}. {action}")
}

#[must_use]
pub fn show_image(bytes: usize) -> String {
    format!("Show image ({})", byte_size(bytes))
}

#[must_use]
pub fn image_unavailable(reason: &str) -> String {
    format!("This image could not be shown. {reason}")
}

/// `1536` as `1.5 KB`.
#[must_use]
pub fn byte_size(bytes: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = KB * KB;
    #[allow(clippy::cast_precision_loss)]
    let scaled = |unit: usize| bytes as f64 / unit as f64;
    if bytes >= MB {
        format!("{:.1} MB", scaled(MB))
    } else if bytes >= KB {
        format!("{:.0} KB", scaled(KB))
    } else {
        format!("{bytes} B")
    }
}

/// A file chip whose file is not in the workspace.
#[must_use]
pub fn file_not_found(name: &str) -> String {
    format!("{name} was not found in this workspace")
}

/// A file name that matches more than one file.
#[must_use]
pub fn file_ambiguous(name: &str) -> String {
    format!("More than one file in this workspace is named {name}")
}

/// The heading of a digest that lists changes.
#[must_use]
pub fn watch_changes(count: usize) -> String {
    if count == 1 {
        "Watch update · 1 change".to_owned()
    } else {
        format!("Watch update · {count} changes")
    }
}

/// How a change reads at a glance, in a word: the text beside the dot.
#[must_use]
pub const fn watch_tone(tone: Tone) -> &'static str {
    match tone {
        Tone::Waiting => "Needs you",
        Tone::Trouble => "Problem",
        Tone::Finished => "Finished",
        Tone::Quiet => "Update",
    }
}

/// Which chat a change is about.
#[must_use]
pub fn watch_chat(title: Option<&str>, id: i64) -> String {
    title.map_or_else(|| format!("chat {id}"), str::to_owned)
}

/// One change for a screen reader.
#[must_use]
pub fn watch_change(tone: Tone, workspace: &str, chat: &str, what: &str) -> String {
    format!("{}: {workspace}, {chat} {what}", watch_tone(tone))
}

/// A card's row, as a screen reader names it: who, what, to what.
#[must_use]
pub fn event_label(word: Verb, target: &str) -> String {
    let who = super::chat::speaker(crate::domain::chat::Speaker::Agent);
    let did = verb(word).to_lowercase();
    if target.is_empty() {
        format!("{who}, {did}")
    } else {
        format!("{who}, {did}: {target}")
    }
}

/// What copying a to-do puts before it, as the agent wrote the list.
#[must_use]
pub const fn todo_copy_mark(state: TodoState) -> &'static str {
    match state {
        TodoState::Done => "[x] ",
        TodoState::Active => "[~] ",
        TodoState::Open => "[ ] ",
    }
}

/// Where a watched change happened and what it was.
#[must_use]
pub fn watch_where(workspace: &str, chat: &str, what: &str) -> String {
    format!("{workspace} · {chat} {what}")
}
