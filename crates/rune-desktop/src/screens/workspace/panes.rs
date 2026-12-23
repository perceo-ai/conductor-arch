//! The rules for workspace panes, as plain functions over [`PaneLayout`].
//!
//! A pane shows exactly one workspace, and a workspace is never in two panes
//! at once: side by side with itself it would fight over one chat selection.
//! There are never more than [`MAX_PANES`]: a third would leave each
//! workspace too narrow to read, and two keeps "which pane has focus"
//! obvious.
//!
//! No pane is ever empty. With nothing open the layout has no panes, and the
//! app is on another page.

use crate::domain::WorkspaceId;
use crate::settings::{PaneLayout, SplitDirection};

pub const MAX_PANES: usize = PaneLayout::MAX;

/// Which pane shows `workspace`.
#[must_use]
pub fn index_of(layout: &PaneLayout, workspace: WorkspaceId) -> Option<usize> {
    layout.workspaces.iter().position(|open| *open == workspace)
}

/// The workspace in the pane with focus: the one the sidebar, the toolbar
/// title and the shortcuts are about.
#[must_use]
pub fn focused(layout: &PaneLayout) -> Option<WorkspaceId> {
    layout.workspaces.get(layout.focused).copied()
}

#[must_use]
pub fn is_split(layout: &PaneLayout) -> bool {
    layout.workspaces.len() > 1
}

/// Show `workspace` where the person is looking: focus the pane that already
/// has it, or put it in the pane with focus.
pub fn open(layout: &mut PaneLayout, workspace: WorkspaceId) {
    if let Some(at) = index_of(layout, workspace) {
        layout.focused = at;
    } else if let Some(pane) = layout.workspaces.get_mut(layout.focused) {
        *pane = workspace;
    } else {
        layout.workspaces.push(workspace);
        layout.focused = layout.workspaces.len() - 1;
    }
}

/// Show `workspace` in pane `index` and focus it there. When it is in the
/// other pane the two trade places, so neither is lost.
pub fn open_in(layout: &mut PaneLayout, workspace: WorkspaceId, index: usize) {
    if index >= layout.workspaces.len() {
        return;
    }
    match index_of(layout, workspace) {
        Some(from) => layout.workspaces.swap(from, index),
        None => {
            if let Some(pane) = layout.workspaces.get_mut(index) {
                *pane = workspace;
            }
        }
    }
    layout.focused = index;
}

/// Open `workspace` beside what is showing. With two panes open there is no
/// room for a third, so it takes the pane without focus; with nothing else
/// open there is nothing to split from, so it simply opens.
pub fn split(layout: &mut PaneLayout, workspace: WorkspaceId, direction: SplitDirection) {
    let at = index_of(layout, workspace);
    if layout.workspaces.len() >= MAX_PANES {
        match at {
            Some(at) => layout.focused = at,
            None => open_in(layout, workspace, other(layout.focused)),
        }
        return;
    }
    layout.direction = direction;
    if layout.workspaces.is_empty() || at.is_some() {
        open(layout, workspace);
    } else {
        layout.workspaces.push(workspace);
        layout.focused = layout.workspaces.len() - 1;
    }
}

pub fn focus(layout: &mut PaneLayout, index: usize) {
    if index < layout.workspaces.len() {
        layout.focused = index;
    }
}

/// Close pane `index`. Focus stays on the workspace that had it when that
/// pane survives, and moves to the remaining pane otherwise.
pub fn close(layout: &mut PaneLayout, index: usize) {
    if index >= layout.workspaces.len() {
        return;
    }
    layout.workspaces.remove(index);
    if layout.focused > index {
        layout.focused -= 1;
    }
    layout.focused = layout
        .focused
        .min(layout.workspaces.len().saturating_sub(1));
}

/// Trade the two panes' places. Focus follows its workspace to the other
/// side. This is what dragging a pane onto the other does, for the keyboard.
pub fn swap(layout: &mut PaneLayout) {
    if layout.workspaces.len() == MAX_PANES {
        layout.workspaces.swap(0, 1);
        layout.focused = other(layout.focused);
    }
}

/// The pane that is not `index`, of two.
const fn other(index: usize) -> usize {
    if index == 0 { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::{close, focus, focused, open, open_in, split, swap};
    use crate::domain::WorkspaceId;
    use crate::settings::{PaneLayout, SplitDirection};

    const A: WorkspaceId = WorkspaceId(1);
    const B: WorkspaceId = WorkspaceId(2);
    const C: WorkspaceId = WorkspaceId(3);

    fn layout(workspaces: &[WorkspaceId], focused: usize) -> PaneLayout {
        PaneLayout {
            workspaces: workspaces.to_vec(),
            focused,
            direction: SplitDirection::Right,
        }
    }

    #[test]
    fn opening_fills_the_focused_pane_or_focuses_the_one_that_has_it() {
        let mut panes = PaneLayout::default();
        open(&mut panes, A);
        assert_eq!(panes, layout(&[A], 0));
        open(&mut panes, B);
        assert_eq!(panes, layout(&[B], 0), "one pane: it shows the new one");

        let mut panes = layout(&[A, B], 1);
        open(&mut panes, A);
        assert_eq!(panes, layout(&[A, B], 0), "already open: only focus moves");
        open(&mut panes, C);
        assert_eq!(panes, layout(&[C, B], 0));
    }

    #[test]
    fn splitting_adds_a_pane_until_there_are_two() {
        let mut panes = PaneLayout::default();
        split(&mut panes, A, SplitDirection::Down);
        assert_eq!(panes.workspaces, [A], "nothing to split from: it opens");

        split(&mut panes, B, SplitDirection::Down);
        assert_eq!(panes.workspaces, [A, B]);
        assert_eq!(focused(&panes), Some(B), "the new pane takes focus");
        assert_eq!(panes.direction, SplitDirection::Down);

        split(&mut panes, C, SplitDirection::Right);
        assert_eq!(panes.workspaces, [C, B], "full: it takes the other pane");
        assert_eq!(focused(&panes), Some(C));
        assert_eq!(
            panes.direction,
            SplitDirection::Down,
            "a full split keeps its direction"
        );

        split(&mut panes, B, SplitDirection::Right);
        assert_eq!(panes.workspaces, [C, B]);
        assert_eq!(focused(&panes), Some(B), "already open: only focus moves");
    }

    #[test]
    fn splitting_with_the_workspace_on_show_only_sets_the_direction() {
        let mut panes = layout(&[A], 0);
        split(&mut panes, A, SplitDirection::Down);
        assert_eq!(panes.workspaces, [A], "never beside itself");
        assert_eq!(panes.direction, SplitDirection::Down);
    }

    #[test]
    fn dropping_on_a_pane_swaps_when_it_came_from_the_other() {
        let mut panes = layout(&[A, B], 0);
        open_in(&mut panes, A, 1);
        assert_eq!(panes, layout(&[B, A], 1), "neither workspace is lost");
        open_in(&mut panes, C, 0);
        assert_eq!(panes, layout(&[C, A], 0));
        open_in(&mut panes, C, 0);
        assert_eq!(panes, layout(&[C, A], 0), "onto itself: nothing changes");
        open_in(&mut panes, B, 5);
        assert_eq!(panes, layout(&[C, A], 0), "no such pane");
    }

    #[test]
    fn closing_keeps_focus_on_the_workspace_that_had_it() {
        let mut panes = layout(&[A, B], 1);
        close(&mut panes, 0);
        assert_eq!(panes, layout(&[B], 0));

        let mut panes = layout(&[A, B], 1);
        close(&mut panes, 1);
        assert_eq!(panes, layout(&[A], 0), "focus moves to what is left");

        close(&mut panes, 0);
        assert_eq!(focused(&panes), None);
        close(&mut panes, 0);
        assert_eq!(panes.workspaces, Vec::<WorkspaceId>::new());
    }

    #[test]
    fn swapping_moves_focus_with_its_workspace() {
        let mut panes = layout(&[A, B], 0);
        swap(&mut panes);
        assert_eq!(panes, layout(&[B, A], 1));
        let mut lone = layout(&[A], 0);
        swap(&mut lone);
        assert_eq!(lone, layout(&[A], 0));
    }

    #[test]
    fn focusing_a_pane_that_is_not_there_changes_nothing() {
        let mut panes = layout(&[A, B], 0);
        focus(&mut panes, 1);
        assert_eq!(focused(&panes), Some(B));
        focus(&mut panes, 2);
        assert_eq!(focused(&panes), Some(B));
    }
}
