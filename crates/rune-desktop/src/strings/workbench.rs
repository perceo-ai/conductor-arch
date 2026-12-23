//! Copy for the workbench: panel titles, the layout menu, edit mode.
//!
//! Two verbs, one per thing: a panel is hidden and shown; a group of tabs is
//! collapsed and expanded.

/// The built-in layouts. Names of things, so they keep their capital.
pub const PRESET_CODE: &str = "Code";
pub const PRESET_WIDE: &str = "Wide";
pub const PRESET_REVIEW: &str = "Review";
pub const PRESET_WATCH: &str = "Watch";

/// Panel titles.
pub const CHAT: &str = "Chat";
pub const PULL_REQUEST: &str = "Pull request";
pub const SUMMARY: &str = "Summary";
pub const FILES: &str = "Files";
pub const CHANGES: &str = "Changes";
pub const CHECKS: &str = "Checks";
pub const TERMINAL: &str = "Terminal";
pub const TODOS: &str = "Todos";
pub const CHECKPOINTS: &str = "Checkpoints";
pub const PROCESSES: &str = "Processes";
pub const TIMELINE: &str = "Timeline";
pub const CONTEXT: &str = "Context";

/// What a screen reader calls a group's row of tabs.
pub const PANELS: &str = "Workbench panels";
/// The badge on the checks tab while the run script is running.
pub const RUNNING: &str = "Running";

/// What a tab with a badge is called: both, as both are on screen.
#[must_use]
pub fn tab_with_badge(title: &str, badge: &str) -> String {
    format!("{title}, {badge}")
}

pub const LAYOUT: &str = "Layout";
pub const EDIT_LAYOUT: &str = "Edit layout";
pub const BUILT_IN: &str = "Built in";
pub const SAVED: &str = "Saved";
pub const SAVE_AS_NEW: &str = "Save as new…";
pub const RENAME: &str = "Rename…";
pub const DELETE: &str = "Delete…";
pub const SET_DEFAULT: &str = "Set as repository default";
pub const HIDDEN_PANELS: &str = "Hidden panels";
/// The menu item that goes back to the built-in layout called `name`.
#[must_use]
pub fn reset_to(name: &str) -> String {
    format!("Reset to {name}")
}
pub const COLLAPSE_SIDE: &str = "Collapse side panel";
pub const EXPAND_SIDE: &str = "Expand side panel";

pub const SAVE_TITLE: &str = "Save layout as new";
pub const LAYOUT_NAME: &str = "Layout name";
pub const SAVE_LAYOUT: &str = "Save layout";
pub const RENAME_CONFIRM: &str = "Rename";
pub const DELETE_LAYOUT: &str = "Delete layout";

pub const EDITING: &str = "Editing layout";
pub const ADD_PANEL: &str = "Add panel";
pub const REVERT: &str = "Revert changes";
pub const DONE: &str = "Done";

pub const COLLAPSE: &str = "Collapse group";
pub const EXPAND: &str = "Expand group";
pub const MOVE_EARLIER: &str = "Move left";
pub const MOVE_LATER: &str = "Move right";
pub const MOVE_PREVIOUS_GROUP: &str = "Move to previous group";
pub const MOVE_NEXT_GROUP: &str = "Move to next group";
pub const SPLIT_LEFT: &str = "Move to a new group on the left";
pub const SPLIT_RIGHT: &str = "Move to a new group on the right";
pub const SPLIT_UP: &str = "Move to a new group above";
pub const SPLIT_DOWN: &str = "Move to a new group below";
pub const RESIZE_COLUMNS: &str = "Resize columns";
pub const RESIZE_ROWS: &str = "Resize rows";
pub const DROP_HERE: &str = "Drop here";

pub const NOT_SAVED: &str = "Layout kept here, but could not be saved";
pub const TRY_AGAIN: &str = "Try again";
pub const NOT_DELETED: &str = "Layout could not be deleted";
pub const NOT_LOADED: &str = "Saved layouts could not be loaded";
pub const REVERTED: &str = "Layout changes reverted.";
#[must_use]
pub fn reset_done(name: &str) -> String {
    format!("Layout reset to {name}.")
}
pub const EDITING_ON: &str = "Editing layout. Escape finishes.";
pub const EDITING_OFF: &str = "Finished editing layout.";

/// A name made unlike its namesakes: `Code (edited) 2`.
#[must_use]
pub fn numbered(name: &str, number: usize) -> String {
    format!("{name} {number}")
}

/// What a changed built-in layout is saved as.
#[must_use]
pub fn edited(name: &str) -> String {
    format!("{name} (edited)")
}

/// The name offered for a copy of a layout.
#[must_use]
pub fn copy_of(name: &str) -> String {
    format!("{name} copy")
}

/// The layout button's tooltip and spoken name.
#[must_use]
pub fn layout_button(name: &str) -> String {
    format!("Layout: {name}")
}

/// A preset in the menu that is also its repository's default.
#[must_use]
pub fn default_preset(name: &str) -> String {
    format!("{name} (repository default)")
}

#[must_use]
pub fn show(title: &str) -> String {
    format!("Show {title}")
}

#[must_use]
pub fn hide(title: &str) -> String {
    format!("Hide {title}")
}

/// What a screen reader calls the menu of ways to move a panel.
#[must_use]
pub fn move_panel(title: &str) -> String {
    format!("Move {title}")
}

#[must_use]
pub fn rename_title(name: &str) -> String {
    format!("Rename {name}")
}

#[must_use]
pub fn delete_title(name: &str) -> String {
    format!("Delete {name}")
}

#[must_use]
pub fn delete_message(name: &str) -> String {
    format!(
        "Delete the saved layout “{name}”? This removes it from every app connected to this machine."
    )
}

/// Shown when an edit to a built-in layout made a copy of it.
#[must_use]
pub fn forked(builtin: &str, copy: &str) -> String {
    format!("{builtin} is built in, so your changes are saved as “{copy}”.")
}

#[must_use]
pub fn invalid(name: &str) -> String {
    format!("The saved layout “{name}” could not be read. It shows as Code until you change it.")
}

#[must_use]
pub fn selected(name: &str) -> String {
    format!("{name} layout selected.")
}

#[must_use]
pub fn saved(name: &str) -> String {
    format!("{name} layout saved.")
}

#[must_use]
pub fn renamed(name: &str) -> String {
    format!("Layout renamed to {name}.")
}

#[must_use]
pub fn deleted(name: &str) -> String {
    format!("{name} layout deleted.")
}

#[must_use]
pub fn default_set(name: &str, repository: &str) -> String {
    format!("{name} is now the default layout for {repository}.")
}

#[must_use]
pub fn default_not_set(repository: &str) -> String {
    format!("The default layout for {repository} could not be changed")
}

#[must_use]
pub fn shown(title: &str) -> String {
    format!("{title} shown.")
}

#[must_use]
pub fn hidden(title: &str) -> String {
    format!("{title} hidden.")
}

#[must_use]
pub fn moved(title: &str) -> String {
    format!("{title} moved.")
}

/// The body of a panel whose package has not landed.
#[must_use]
pub fn panel_pending(title: &str) -> String {
    format!("{title} will show here.")
}
