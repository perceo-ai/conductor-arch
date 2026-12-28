//! Parity with the Electron app's shortcut table (PARITY.md A2 §6.2): every
//! one of its 57 rows has a command here with the same keys, or a reason it
//! was dropped, and every command the shell owns does what its row says
//! when its keys are pressed.
//!
//! Commands a screen owns (panels, chat, files) are pressed here only to
//! show the keys reach them; what each then does is tested beside its
//! screen.

use rune::{Chord, KeySequence, Mods};

use super::{CommandId, keymap};
use crate::screens::dialogs::{self, Dialog};
use crate::state::Route;
use crate::testing::Harness;

mod go;
mod workspace;

use CommandId as Id;

const MOD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const MOD_SHIFT: Mods = Mods { shift: true, ..MOD };
const MOD_ALT: Mods = Mods { alt: true, ..MOD };
const MOD_SHIFT_ALT: Mods = Mods {
    alt: true,
    ..MOD_SHIFT
};

/// What became of one row of the Electron table.
enum Now {
    /// The command that has these keys today.
    Is(CommandId),
    /// The row had no keys and still has none.
    Unbound(CommandId),
    /// The row is gone, and why.
    Dropped(&'static str),
}

/// The Electron table, row for row: its action id, its keys in this app's
/// notation, and what the row is now.
const ELECTRON: &[(&str, &str, Now)] = &[
    ("open-palette", "mod+k", Now::Is(Id::OpenPalette)),
    ("quick-open", "mod+p", Now::Is(Id::OpenPalette)),
    (
        "toggle-theme",
        "mod+alt+t",
        Now::Dropped("it changed a value nothing read; the look is set in Settings"),
    ),
    ("new-workspace", "mod+n", Now::Is(Id::NewWorkspace)),
    ("new-workspace", "mod+shift+n", Now::Is(Id::NewWorkspace)),
    ("show-changes", "mod+shift+d", Now::Is(Id::ShowChanges)),
    ("create-pr", "mod+shift+p", Now::Is(Id::CreatePullRequest)),
    (
        "archive-workspace",
        "mod+shift+a",
        Now::Is(Id::ArchiveWorkspace),
    ),
    ("merge-pr", "mod+shift+m", Now::Is(Id::MergePullRequest)),
    ("push-branch", "mod+shift+y", Now::Is(Id::PushBranch)),
    (
        "open-pr-github",
        "mod+shift+g",
        Now::Is(Id::OpenPullRequest),
    ),
    ("start-review", "mod+shift+r", Now::Is(Id::StartReview)),
    ("edit-layout", "mod+shift+l", Now::Is(Id::EditLayout)),
    ("focus-composer", "mod+l", Now::Is(Id::FocusComposer)),
    ("focus-workspace", "mod+alt+l", Now::Is(Id::FocusWorkspace)),
    ("find-in-chat", "mod+f", Now::Is(Id::FindInChat)),
    ("focus-search", "mod+shift+f", Now::Is(Id::ShowSearch)),
    ("next-panel", "mod+shift+]", Now::Is(Id::NextPanel)),
    ("next-panel", "mod+alt+right", Now::Is(Id::NextPanel)),
    ("prev-panel", "mod+shift+[", Now::Is(Id::PreviousPanel)),
    ("prev-panel", "mod+alt+left", Now::Is(Id::PreviousPanel)),
    ("next-workspace", "mod+alt+down", Now::Is(Id::NextWorkspace)),
    (
        "prev-workspace",
        "mod+alt+up",
        Now::Is(Id::PreviousWorkspace),
    ),
    (
        "workspace-actions",
        "mod+shift+alt+a",
        Now::Is(Id::WorkspaceActions),
    ),
    ("add-project", "mod+alt+a", Now::Is(Id::AddRepository)),
    ("new-chat", "mod+t", Now::Is(Id::NewChat)),
    ("close-active-chat", "mod+w", Now::Is(Id::CloseChat)),
    ("toggle-terminal", "mod+j", Now::Is(Id::ToggleTerminal)),
    ("toggle-sidebar", "mod+b", Now::Is(Id::ToggleSidebar)),
    (
        "toggle-right-panel",
        "mod+alt+b",
        Now::Is(Id::ToggleRightPanel),
    ),
    ("nav-back", "mod+[", Now::Is(Id::NavigateBack)),
    ("nav-forward", "mod+]", Now::Is(Id::NavigateForward)),
    (
        "switch-workspace-1",
        "mod+1",
        Now::Is(Id::SwitchToWorkspace1),
    ),
    (
        "switch-workspace-2",
        "mod+2",
        Now::Is(Id::SwitchToWorkspace2),
    ),
    (
        "switch-workspace-3",
        "mod+3",
        Now::Is(Id::SwitchToWorkspace3),
    ),
    (
        "switch-workspace-4",
        "mod+4",
        Now::Is(Id::SwitchToWorkspace4),
    ),
    (
        "switch-workspace-5",
        "mod+5",
        Now::Is(Id::SwitchToWorkspace5),
    ),
    (
        "switch-workspace-6",
        "mod+6",
        Now::Is(Id::SwitchToWorkspace6),
    ),
    (
        "switch-workspace-7",
        "mod+7",
        Now::Is(Id::SwitchToWorkspace7),
    ),
    (
        "switch-workspace-8",
        "mod+8",
        Now::Is(Id::SwitchToWorkspace8),
    ),
    (
        "switch-workspace-9",
        "mod+9",
        Now::Is(Id::SwitchToWorkspace9),
    ),
    ("goto-dashboard", "", Now::Unbound(Id::GoToDashboard)),
    ("goto-history", "", Now::Unbound(Id::GoToHistory)),
    (
        "goto-settings",
        "",
        Now::Dropped("a second, keyless row for the command below"),
    ),
    ("goto-settings", "mod+comma", Now::Is(Id::GoToSettings)),
    ("show-help", "mod+/", Now::Is(Id::ShowShortcuts)),
    ("open-in-app", "mod+o", Now::Is(Id::OpenWorkspaceFolder)),
    ("open-menu", "mod+shift+o", Now::Is(Id::OpenWorkspaceIn)),
    ("copy-link", "mod+shift+c", Now::Is(Id::CopyWorkspaceLink)),
    (
        "show-uncommitted",
        "mod+alt+c",
        Now::Dropped("it did exactly what show-changes does"),
    ),
    ("show-files", "mod+alt+f", Now::Is(Id::ShowFiles)),
    ("show-checks", "mod+shift+alt+c", Now::Is(Id::ShowChecks)),
    ("show-summary", "mod+alt+n", Now::Is(Id::ShowSummary)),
    (
        "toggle-plan-mode",
        "mod+shift+tab",
        Now::Is(Id::TogglePlanMode),
    ),
    ("approve-plan", "mod+shift+enter", Now::Is(Id::ApprovePlan)),
    ("save", "mod+s", Now::Is(Id::SaveFile)),
    ("send-immediate", "mod+enter", Now::Is(Id::SendImmediately)),
];

/// Default keys the Electron app never had, added since.
const NEW: &[(CommandId, &str)] = &[(Id::NextWaitingChat, "mod+shift+u")];

fn label(keys: &str) -> String {
    let chord: Chord = keys.parse().unwrap();
    KeySequence::single(chord).label()
}

fn default_labels(id: CommandId) -> Vec<String> {
    let defaults = keymap::defaults(id);
    defaults.iter().map(KeySequence::label).collect()
}

fn on(name: &str) -> Harness {
    Harness::builder()
        .route(Route::Workspace {
            name: name.to_owned(),
        })
        .start()
}

fn invoke(harness: &mut Harness, id: CommandId) -> bool {
    let mut ran = false;
    harness.change_with(|app, tx| ran = super::invoke(app, tx, id));
    ran
}

/// Whether `dialog` is the one open, about the same thing, and on show.
fn open_dialog(harness: &Harness, dialog: &Dialog) -> bool {
    dialogs::on_show(harness.state()).as_ref() == Some(dialog)
}

/// Whether the keyboard focus is on the element keyed `key` or inside it.
fn focus_is_in(harness: &Harness, key: &str) -> bool {
    let tree = harness.tree();
    tree.find(key)
        .is_some_and(|within| within.walk().any(|node| node.has_state("focused")))
}

#[test]
fn every_electron_shortcut_row_is_a_command_with_the_same_keys_or_a_reason() {
    assert_eq!(ELECTRON.len(), 57, "the Electron table has 57 rows");
    let mut dropped = 0;
    for (action, keys, now) in ELECTRON {
        match now {
            Now::Is(id) => {
                let have = default_labels(*id);
                assert!(
                    have.contains(&label(keys)),
                    "{action} ({keys}) is {id:?}, whose keys are {have:?}"
                );
            }
            Now::Unbound(id) => {
                assert_eq!(default_labels(*id), Vec::<String>::new(), "{action}");
            }
            Now::Dropped(reason) => {
                assert!(!reason.is_empty(), "{action} was dropped without a reason");
                dropped += 1;
            }
        }
    }
    assert_eq!(dropped, 3, "only the three rows the cleanup list names");
    // And nothing here has keys the Electron table did not, unless it is
    // written down as new.
    for &id in CommandId::ALL {
        for have in default_labels(id) {
            let known = ELECTRON.iter().any(|(_, keys, now)| {
                matches!(now, Now::Is(is) if *is == id) && label(keys) == have
            });
            let new = NEW
                .iter()
                .any(|(is, keys)| *is == id && label(keys) == have);
            assert!(known || new, "{id:?} has {have}, which neither table lists");
        }
    }
}
