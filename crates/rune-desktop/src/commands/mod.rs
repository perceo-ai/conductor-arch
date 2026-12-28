//! Commands: everything a person can ask the app to do from the keyboard,
//! the command palette or the menu bar.
//!
//! A command is one row of [`table::COMMANDS`]: an id, a label, its default
//! shortcuts and two flags. The keymap, the palette, the shortcut list and
//! the macOS menu are all drawn from that one table, so a command cannot be
//! in one and missing from another.
//!
//! To add a command: add a [`CommandId`] variant and a row in `table.rs`.
//! Then either handle it in `run.rs` (it works everywhere), or answer for it
//! in your screen's `Screen::can_run` and `Screen::run_command` (it works
//! while your screen is showing).

mod actions;
pub mod keymap;
pub mod menu;
#[cfg(test)]
mod parity;
mod run;
mod table;
#[cfg(test)]
mod tests;
mod workspace;

pub use run::{
    Confirmation, attach, available, cancel_confirmation, confirm, confirmation, invoke,
    workspace_order,
};
pub use table::{COMMANDS, Command, Group};

/// Declares [`CommandId`] and its stable string ids in one list.
macro_rules! command_ids {
    ($($variant:ident => $id:literal,)*) => {
        /// One command. The string id is what the keymap, the saved shortcuts
        /// and the menu bar know it by, so it must never change.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum CommandId {
            $($variant,)*
        }

        impl CommandId {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            #[must_use]
            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id,)*
                }
            }

            /// The id the saved keymap files this command under.
            #[must_use]
            pub fn saved(self) -> Option<crate::settings::CommandId> {
                crate::settings::CommandId::new(self.id())
            }

            /// The command with this id. `None` for an id this build does
            /// not know, such as one saved by a newer build.
            #[must_use]
            pub fn parse(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

command_ids! {
    OpenPalette => "palette-open",
    ShowShortcuts => "help-shortcuts",

    NavigateBack => "go-back",
    NavigateForward => "go-forward",
    GoToDashboard => "go-dashboard",
    GoToAttention => "go-attention",
    GoToHistory => "go-history",
    GoToSchedules => "go-schedules",
    GoToUsage => "go-usage",
    GoToAchievements => "go-achievements",
    GoToSettings => "go-settings",

    NextWorkspace => "workspace-next",
    PreviousWorkspace => "workspace-previous",
    NextWaitingChat => "chat-next-waiting",
    SwitchToWorkspace1 => "workspace-switch-1",
    SwitchToWorkspace2 => "workspace-switch-2",
    SwitchToWorkspace3 => "workspace-switch-3",
    SwitchToWorkspace4 => "workspace-switch-4",
    SwitchToWorkspace5 => "workspace-switch-5",
    SwitchToWorkspace6 => "workspace-switch-6",
    SwitchToWorkspace7 => "workspace-switch-7",
    SwitchToWorkspace8 => "workspace-switch-8",
    SwitchToWorkspace9 => "workspace-switch-9",

    ToggleSidebar => "view-toggle-sidebar",
    FilterSidebar => "view-filter-sidebar",
    ToggleRightPanel => "view-toggle-right-panel",
    ToggleTerminal => "view-toggle-terminal",
    EditLayout => "view-edit-layout",
    SaveLayoutAsNew => "view-save-layout-as-new",
    RenameLayout => "view-rename-layout",
    DeleteLayout => "view-delete-layout",
    SetDefaultLayout => "view-set-default-layout",
    NextPanel => "view-next-panel",
    PreviousPanel => "view-previous-panel",
    ShowChanges => "view-show-changes",
    ShowFiles => "view-show-files",
    ShowSearch => "view-show-search",
    ShowChecks => "view-show-checks",
    ShowSummary => "view-show-summary",
    ShowTodos => "view-show-todos",
    ShowCheckpoints => "view-show-checkpoints",
    ShowProcesses => "view-show-processes",
    ShowTimeline => "view-show-timeline",
    ShowContext => "view-show-context",
    SwitchTheme => "view-switch-theme",
    NextAccent => "view-next-accent",
    FocusWorkspace => "view-focus-workspace",

    AddRepository => "repository-add",
    NewArchductor => "archductor-new",
    NewWorkspace => "workspace-new",
    WorkspaceActions => "workspace-actions",
    ArchiveWorkspace => "workspace-archive",
    OpenWorkspaceFolder => "workspace-open-folder",
    OpenWorkspaceIn => "workspace-open-in",
    CopyWorkspaceLink => "workspace-copy-link",

    CreatePullRequest => "pull-request-create",
    RefreshPullRequest => "pull-request-refresh",
    MergePullRequest => "pull-request-merge",
    OpenPullRequest => "pull-request-open",
    PushBranch => "branch-push",
    StartReview => "review-start",

    NewChat => "chat-new",
    CloseChat => "chat-close",
    FocusComposer => "chat-focus-composer",
    FindInChat => "chat-find",
    SendImmediately => "chat-send-immediately",
    TogglePlanMode => "chat-toggle-plan-mode",
    ApprovePlan => "chat-approve-plan",

    SaveFile => "file-save",
}

impl CommandId {
    /// This command's row in the table.
    #[must_use]
    pub fn spec(self) -> &'static Command {
        table::spec(self)
    }

    /// Which numbered sidebar slot a "switch to workspace N" command means,
    /// counting from zero.
    #[must_use]
    pub const fn workspace_slot(self) -> Option<usize> {
        Some(match self {
            Self::SwitchToWorkspace1 => 0,
            Self::SwitchToWorkspace2 => 1,
            Self::SwitchToWorkspace3 => 2,
            Self::SwitchToWorkspace4 => 3,
            Self::SwitchToWorkspace5 => 4,
            Self::SwitchToWorkspace6 => 5,
            Self::SwitchToWorkspace7 => 6,
            Self::SwitchToWorkspace8 => 7,
            Self::SwitchToWorkspace9 => 8,
            _ => return None,
        })
    }

    /// The "switch to workspace N" command for a sidebar slot, from zero.
    #[must_use]
    pub fn for_workspace_slot(slot: usize) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|command| command.workspace_slot() == Some(slot))
    }
}
