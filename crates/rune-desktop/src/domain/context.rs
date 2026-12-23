//! What a workspace keeps for its agents to read: notes and files, the
//! summary's author, the current chat's context, and the timeline's areas.
//!
//! Each of these arrives as a free string or as prose; each is read into a
//! typed value here, once (`docs/rune/CLEANUP.md` §5).

use archductor_core::workspace_intel::{
    Summary, summary_is_agent_authored, summary_is_refresh_authored,
};

/// What a summary saved from this app is marked with, so the daemon's own
/// refresh leaves it alone. Shared with the Electron app.
pub const PERSON_SOURCE_REF: &str = "human:desktop";

/// The scope of the one summary a workspace panel shows.
pub const WORKSPACE_SCOPE: &str = "workspace";

/// Who wrote a summary, which is how far to trust it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryAuthor {
    /// An agent's own handoff note.
    Agent,
    /// A person's edit.
    Person,
    /// The daemon's mechanical first draft.
    Draft,
}

impl SummaryAuthor {
    #[must_use]
    pub fn of(summary: &Summary) -> Self {
        if summary_is_agent_authored(summary) {
            Self::Agent
        } else if summary_is_refresh_authored(summary) {
            Self::Draft
        } else {
            Self::Person
        }
    }
}

/// What a context attachment is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextKind {
    Note,
    File,
    Summary,
    ContextPack,
    Memory,
    /// A kind this build does not know, kept as the daemon sent it.
    Unknown(String),
}

impl ContextKind {
    /// The kinds a person can add, most used first.
    pub const CHOICES: [Self; 5] = [
        Self::Note,
        Self::File,
        Self::Summary,
        Self::ContextPack,
        Self::Memory,
    ];

    #[must_use]
    pub fn parse(wire: &str) -> Self {
        match wire {
            "note" => Self::Note,
            "file" => Self::File,
            "summary" => Self::Summary,
            "context_pack" => Self::ContextPack,
            "memory" => Self::Memory,
            other => Self::Unknown(other.to_owned()),
        }
    }

    #[must_use]
    pub fn wire(&self) -> &str {
        match self {
            Self::Note => "note",
            Self::File => "file",
            Self::Summary => "summary",
            Self::ContextPack => "context_pack",
            Self::Memory => "memory",
            Self::Unknown(other) => other,
        }
    }
}

/// Where a context attachment came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextSource {
    /// Added in this workspace.
    Local,
    /// Anything else: the suite's memory service, or a source this build
    /// does not know. Not shown yet.
    Elsewhere,
}

impl ContextSource {
    pub const LOCAL: &str = "local";

    #[must_use]
    pub fn parse(wire: &str) -> Self {
        if wire == Self::LOCAL {
            Self::Local
        } else {
            Self::Elsewhere
        }
    }
}

/// The heading the daemon writes above a chat's maintained context in a
/// briefing (`context_briefing` in core).
const CURRENT_CHAT_HEADING: &str = "## Current chat";

/// The current chat's part of a context briefing: what follows its heading,
/// up to the next heading of the same level. `None` when there is none.
#[must_use]
pub fn current_chat_section(briefing: &str) -> Option<String> {
    let mut lines = briefing
        .lines()
        .skip_while(|line| line.trim_end() != CURRENT_CHAT_HEADING);
    lines.next()?;
    let section: Vec<&str> = lines.take_while(|line| !line.starts_with("## ")).collect();
    let section = section.join("\n");
    let section = section.trim();
    (!section.is_empty()).then(|| section.to_owned())
}

/// What part of a workspace a timeline event is about. The daemon names
/// events `<area>.<what happened>`; the set is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineArea {
    Workspace,
    Session,
    Task,
    PullRequest,
    Branch,
    Commit,
    Changes,
    Checks,
    Checkpoint,
    Other,
}

impl TimelineArea {
    #[must_use]
    pub fn of(kind: &str) -> Self {
        match kind.split_once('.').map_or(kind, |(area, _)| area) {
            "workspace" => Self::Workspace,
            "session" => Self::Session,
            "task" | "background_task" => Self::Task,
            "pr" => Self::PullRequest,
            "branch" | "base_ref" => Self::Branch,
            "commit" => Self::Commit,
            "git" | "file" => Self::Changes,
            "checks" => Self::Checks,
            "checkpoint" => Self::Checkpoint,
            _ => Self::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kinds_offered_are_the_ones_core_and_the_cli_accept() {
        let mut offered: Vec<&str> = ContextKind::CHOICES.iter().map(ContextKind::wire).collect();
        let mut accepted = archductor_core::workspace_intel::CONTEXT_KINDS.to_vec();
        offered.sort_unstable();
        accepted.sort_unstable();
        assert_eq!(offered, accepted);
        for kind in accepted {
            assert!(!matches!(ContextKind::parse(kind), ContextKind::Unknown(_)));
        }
    }

    fn summary(source_refs: &[&str]) -> Summary {
        Summary {
            id: 1,
            workspace_id: 1,
            scope_type: WORKSPACE_SCOPE.to_owned(),
            scope_id: 0,
            body_markdown: String::new(),
            source_refs: source_refs
                .iter()
                .map(|&source| source.to_owned())
                .collect(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn a_summary_names_its_author() {
        assert_eq!(
            SummaryAuthor::of(&summary(&["archductor:agent"])),
            SummaryAuthor::Agent
        );
        assert_eq!(
            SummaryAuthor::of(&summary(&[PERSON_SOURCE_REF])),
            SummaryAuthor::Person
        );
        assert_eq!(
            SummaryAuthor::of(&summary(&["archductor:refresh"])),
            SummaryAuthor::Draft
        );
        assert_eq!(SummaryAuthor::of(&summary(&[])), SummaryAuthor::Draft);
    }

    #[test]
    fn the_current_chat_is_cut_out_of_a_briefing() {
        let briefing = "# Briefing\n\n## Workspace\n\nGoal.\n\n## Current chat\n\nAsked to add \
                        retries.\n\n### Files\n- a.rs\n\n## Tasks\n\n- one\n";
        assert_eq!(
            current_chat_section(briefing).as_deref(),
            Some("Asked to add retries.\n\n### Files\n- a.rs")
        );
        assert_eq!(
            current_chat_section("## Current chat\n\n\n## Tasks\n"),
            None
        );
        assert_eq!(current_chat_section("## Workspace\n\nGoal.\n"), None);
        assert_eq!(
            current_chat_section("## Current chat\nlast section").as_deref(),
            Some("last section")
        );
    }

    #[test]
    fn kinds_and_areas_from_a_newer_daemon_are_kept() {
        for kind in ContextKind::CHOICES {
            assert_eq!(ContextKind::parse(kind.wire()), kind);
        }
        assert_eq!(ContextKind::parse("link").wire(), "link");
        assert_eq!(ContextSource::parse("archivum"), ContextSource::Elsewhere);
        assert_eq!(TimelineArea::of("branch.pushed"), TimelineArea::Branch);
        assert_eq!(TimelineArea::of("pr.created"), TimelineArea::PullRequest);
        assert_eq!(TimelineArea::of("deploy.started"), TimelineArea::Other);
        assert_eq!(TimelineArea::of("odd"), TimelineArea::Other);
    }
}
