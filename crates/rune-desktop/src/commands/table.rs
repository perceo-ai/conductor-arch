//! The command table: every command, its label, its default shortcuts.
//!
//! Shortcuts are written the way Rune's keymap reads them: `mod` is Command
//! on macOS and Ctrl elsewhere, a comma separates alternatives, and an empty
//! string means the command has no default shortcut.

use super::CommandId;
use crate::strings::commands as copy;

/// Where a command is listed: its heading in the shortcut list and the
/// palette, and its menu in the macOS menu bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    General,
    Go,
    View,
    Workspace,
    PullRequest,
    Chat,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Go,
        Self::View,
        Self::Workspace,
        Self::PullRequest,
        Self::Chat,
    ];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => copy::GROUP_GENERAL,
            Self::Go => copy::GROUP_GO,
            Self::View => copy::GROUP_VIEW,
            Self::Workspace => copy::GROUP_WORKSPACE,
            Self::PullRequest => copy::GROUP_PULL_REQUEST,
            Self::Chat => copy::GROUP_CHAT,
        }
    }
}

/// One command, as declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    pub group: Group,
    pub label: &'static str,
    /// Default shortcuts, in Rune's keymap syntax.
    pub keys: &'static str,
    /// Whether the shortcut works while the caret is in a text field. Off
    /// for commands whose keys a text editor also uses, and for anything
    /// that should not happen from a slip while typing.
    pub while_typing: bool,
    /// Whether running it asks first. On for anything that is hard to undo
    /// or leaves this computer.
    pub confirms: bool,
}

impl Command {
    const fn new(id: CommandId, group: Group, label: &'static str, keys: &'static str) -> Self {
        Self {
            id,
            group,
            label,
            keys,
            while_typing: true,
            confirms: false,
        }
    }

    const fn not_while_typing(mut self) -> Self {
        self.while_typing = false;
        self
    }

    const fn confirms(mut self) -> Self {
        self.confirms = true;
        self.while_typing = false;
        self
    }
}

use CommandId as Id;
use Group as G;

/// One table row: id, group, label constant, default keys.
macro_rules! row {
    ($id:ident, $group:ident, $label:ident, $keys:literal) => {
        Command::new(Id::$id, G::$group, copy::$label, $keys)
    };
}

/// Every command, in the order lists show them.
pub const COMMANDS: &[Command] = &[
    row!(OpenPalette, General, OPEN_PALETTE, "mod+k, mod+p"),
    row!(ShowShortcuts, General, SHOW_SHORTCUTS, "mod+/"),
    row!(GoToSettings, General, GO_TO_SETTINGS, "mod+comma"),
    row!(AddRepository, General, ADD_REPOSITORY, "mod+alt+a"),
    row!(NewArchductor, General, NEW_ARCHDUCTOR, ""),
    // Back and forward share their keys with indenting in a code editor.
    row!(NavigateBack, Go, NAVIGATE_BACK, "mod+[").not_while_typing(),
    row!(NavigateForward, Go, NAVIGATE_FORWARD, "mod+]").not_while_typing(),
    row!(GoToDashboard, Go, GO_TO_DASHBOARD, ""),
    row!(GoToAttention, Go, GO_TO_ATTENTION, ""),
    row!(GoToHistory, Go, GO_TO_HISTORY, ""),
    row!(GoToSchedules, Go, GO_TO_SCHEDULES, ""),
    row!(GoToUsage, Go, GO_TO_USAGE, ""),
    row!(GoToAchievements, Go, GO_TO_ACHIEVEMENTS, ""),
    row!(NextWorkspace, Go, NEXT_WORKSPACE, "mod+alt+down"),
    row!(PreviousWorkspace, Go, PREVIOUS_WORKSPACE, "mod+alt+up"),
    row!(NextWaitingChat, Go, NEXT_WAITING_CHAT, "mod+shift+u"),
    row!(SwitchToWorkspace1, Go, SWITCH_TO_WORKSPACE_1, "mod+1"),
    row!(SwitchToWorkspace2, Go, SWITCH_TO_WORKSPACE_2, "mod+2"),
    row!(SwitchToWorkspace3, Go, SWITCH_TO_WORKSPACE_3, "mod+3"),
    row!(SwitchToWorkspace4, Go, SWITCH_TO_WORKSPACE_4, "mod+4"),
    row!(SwitchToWorkspace5, Go, SWITCH_TO_WORKSPACE_5, "mod+5"),
    row!(SwitchToWorkspace6, Go, SWITCH_TO_WORKSPACE_6, "mod+6"),
    row!(SwitchToWorkspace7, Go, SWITCH_TO_WORKSPACE_7, "mod+7"),
    row!(SwitchToWorkspace8, Go, SWITCH_TO_WORKSPACE_8, "mod+8"),
    row!(SwitchToWorkspace9, Go, SWITCH_TO_WORKSPACE_9, "mod+9"),
    row!(ToggleSidebar, View, TOGGLE_SIDEBAR, "mod+b"),
    row!(FilterSidebar, View, SEARCH_WORKSPACES, ""),
    row!(ToggleRightPanel, View, TOGGLE_RIGHT_PANEL, "mod+alt+b"),
    row!(ToggleTerminal, View, TOGGLE_TERMINAL, "mod+j"),
    row!(EditLayout, View, EDIT_LAYOUT, "mod+shift+l"),
    // The layout menu's own items, for the layout on show. Deleting asks
    // first in its own dialog, as it does from the menu.
    row!(SaveLayoutAsNew, View, SAVE_LAYOUT_AS_NEW, ""),
    row!(RenameLayout, View, RENAME_LAYOUT, ""),
    row!(DeleteLayout, View, DELETE_LAYOUT, ""),
    row!(SetDefaultLayout, View, SET_DEFAULT_LAYOUT, ""),
    row!(NextPanel, View, NEXT_PANEL, "mod+shift+], mod+alt+right"),
    row!(
        PreviousPanel,
        View,
        PREVIOUS_PANEL,
        "mod+shift+[, mod+alt+left"
    ),
    row!(ShowChanges, View, SHOW_CHANGES, "mod+shift+d"),
    row!(ShowFiles, View, SHOW_FILES, "mod+alt+f"),
    row!(ShowSearch, View, SHOW_SEARCH, "mod+shift+f"),
    row!(ShowChecks, View, SHOW_CHECKS, "mod+shift+alt+c"),
    row!(ShowSummary, View, SHOW_SUMMARY, "mod+alt+n"),
    row!(ShowTodos, View, SHOW_TODOS, ""),
    row!(ShowCheckpoints, View, SHOW_CHECKPOINTS, ""),
    row!(ShowProcesses, View, SHOW_PROCESSES, ""),
    row!(ShowTimeline, View, SHOW_TIMELINE, ""),
    row!(ShowContext, View, SHOW_CONTEXT, ""),
    row!(SwitchTheme, View, SWITCH_THEME, ""),
    row!(NextAccent, View, NEXT_ACCENT, ""),
    row!(FocusWorkspace, View, FOCUS_WORKSPACE, "mod+alt+l"),
    row!(NewWorkspace, Workspace, NEW_WORKSPACE, "mod+n, mod+shift+n"),
    row!(
        WorkspaceActions,
        Workspace,
        WORKSPACE_ACTIONS,
        "mod+shift+alt+a"
    ),
    row!(
        ArchiveWorkspace,
        Workspace,
        ARCHIVE_WORKSPACE,
        "mod+shift+a"
    )
    .not_while_typing(),
    row!(
        OpenWorkspaceFolder,
        Workspace,
        OPEN_WORKSPACE_FOLDER,
        "mod+o"
    ),
    row!(OpenWorkspaceIn, Workspace, OPEN_WORKSPACE_IN, "mod+shift+o"),
    row!(
        CopyWorkspaceLink,
        Workspace,
        COPY_WORKSPACE_LINK,
        "mod+shift+c"
    ),
    row!(SaveFile, Workspace, SAVE_FILE, "mod+s"),
    row!(
        CreatePullRequest,
        PullRequest,
        CREATE_PULL_REQUEST,
        "mod+shift+p"
    )
    .not_while_typing(),
    row!(RefreshPullRequest, PullRequest, REFRESH_PULL_REQUEST, ""),
    row!(
        MergePullRequest,
        PullRequest,
        MERGE_PULL_REQUEST,
        "mod+shift+m"
    )
    .confirms(),
    row!(PushBranch, PullRequest, PUSH_BRANCH, "mod+shift+y").confirms(),
    row!(
        OpenPullRequest,
        PullRequest,
        OPEN_PULL_REQUEST,
        "mod+shift+g"
    ),
    row!(StartReview, PullRequest, START_REVIEW, "mod+shift+r"),
    row!(NewChat, Chat, NEW_CHAT, "mod+t"),
    row!(CloseChat, Chat, CLOSE_CHAT, "mod+w"),
    row!(FocusComposer, Chat, FOCUS_COMPOSER, "mod+l"),
    row!(FindInChat, Chat, FIND_IN_CHAT, "mod+f"),
    row!(SendImmediately, Chat, SEND_IMMEDIATELY, "mod+enter"),
    row!(TogglePlanMode, Chat, TOGGLE_PLAN_MODE, "mod+shift+tab"),
    row!(ApprovePlan, Chat, APPROVE_PLAN, "mod+shift+enter"),
];

/// The table row for `id`. Every id has exactly one, which a test checks;
/// the fallback keeps that an invariant rather than a way to crash.
pub(super) fn spec(id: CommandId) -> &'static Command {
    const FALLBACK: Command = row!(OpenPalette, General, OPEN_PALETTE, "");
    COMMANDS
        .iter()
        .find(|command| command.id == id)
        .unwrap_or(&FALLBACK)
}
