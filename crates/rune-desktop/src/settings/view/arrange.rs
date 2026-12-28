//! How the person arranged the workspaces in the sidebar: sections of their
//! own, which workspace is filed in which, and the order they dragged rows
//! into.

use serde::{Deserialize, Serialize};

use super::DaemonView;
use crate::domain::WorkspaceId;

/// Names a section for as long as it exists; its title can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SectionId(pub u32);

/// A section the person made for workspaces from any repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub id: SectionId,
    pub name: String,
}

impl DaemonView {
    /// Make a section below the ones there are.
    pub fn add_section(&mut self, name: String) -> SectionId {
        let last = self.sections.iter().map(|section| section.id.0).max();
        let id = SectionId(last.map_or(1, |last| last.saturating_add(1)));
        self.sections.push(Section { id, name });
        id
    }

    pub fn rename_section(&mut self, id: SectionId, name: String) {
        if let Some(section) = self.sections.iter_mut().find(|section| section.id == id) {
            section.name = name;
        }
    }

    /// Remove a section. Its workspaces go back under their repositories.
    pub fn remove_section(&mut self, id: SectionId) {
        self.sections.retain(|section| section.id != id);
        self.filed.retain(|_, filed| *filed != id);
    }

    /// Swap a section with the one above it, or below it.
    pub fn move_section(&mut self, id: SectionId, up: bool) {
        let Some(from) = self.sections.iter().position(|section| section.id == id) else {
            return;
        };
        let to = if up {
            from.checked_sub(1)
        } else {
            Some(from + 1)
        };
        if let Some(to) = to.filter(|to| *to < self.sections.len()) {
            self.sections.swap(from, to);
        }
    }

    /// The section `workspace` is filed in. `None` under its repository.
    #[must_use]
    pub fn section_of(&self, workspace: WorkspaceId) -> Option<SectionId> {
        let filed = *self.filed.get(&workspace)?;
        // A file written by hand may name a section that is not there.
        let exists = self.sections.iter().any(|section| section.id == filed);
        exists.then_some(filed)
    }

    /// File `workspaces` in `section`, or with `None` put them back under
    /// their repositories.
    pub fn file(&mut self, workspaces: &[WorkspaceId], section: Option<SectionId>) {
        for workspace in workspaces {
            match section {
                Some(section) => {
                    self.filed.insert(*workspace, section);
                }
                None => {
                    self.filed.remove(workspace);
                }
            }
        }
    }

    /// Put `moved` at place `at` of the group that reads `rows` from top to
    /// bottom, and keep the rest of that group as it reads. The order only
    /// ever compares rows of one group, so other groups are not affected.
    pub fn place(&mut self, rows: &[WorkspaceId], moved: &[WorkspaceId], at: usize) {
        let stays = |id: &&WorkspaceId| !moved.contains(id);
        let (above, below) = rows.split_at(at.min(rows.len()));
        let group: Vec<WorkspaceId> = above
            .iter()
            .filter(stays)
            .chain(moved)
            .chain(below.iter().filter(stays))
            .copied()
            .collect();
        self.order.retain(|id| !group.contains(id));
        self.order.extend(group);
    }

    /// Where `workspace` sorts among the rows of its group. One the person
    /// has not placed comes first: it is newer than the arrangement.
    #[must_use]
    pub fn place_of(&self, workspace: WorkspaceId) -> Option<usize> {
        self.order.iter().position(|placed| *placed == workspace)
    }
}

#[cfg(test)]
mod tests {
    use super::{DaemonView, SectionId};
    use crate::domain::WorkspaceId;

    const A: WorkspaceId = WorkspaceId(1);
    const B: WorkspaceId = WorkspaceId(2);
    const C: WorkspaceId = WorkspaceId(3);
    const OTHER: WorkspaceId = WorkspaceId(9);

    #[test]
    fn rows_are_placed_among_the_rest_of_their_group() {
        let mut view = DaemonView::default();
        view.place(&[OTHER], &[OTHER], 0);
        view.place(&[A, B, C], &[C], 0);
        assert_eq!(view.order, [OTHER, C, A, B]);
        // Place 3 is the end, counted with the moved row still in it.
        view.place(&[C, A, B], &[C, A], 3);
        assert_eq!(view.order, [OTHER, B, C, A]);
        view.place(&[B, C, A], &[A], 99);
        assert_eq!(view.order, [OTHER, B, C, A]);
    }

    #[test]
    fn a_removed_section_gives_its_workspaces_back() {
        let mut view = DaemonView::default();
        let first = view.add_section("Review".into());
        let second = view.add_section("Later".into());
        assert_ne!(first, second);
        view.file(&[A, B], Some(first));
        view.file(&[C], Some(second));
        view.move_section(second, true);
        assert_eq!(view.sections[0].id, second);
        view.remove_section(first);
        assert_eq!(view.section_of(A), None);
        assert_eq!(view.section_of(C), Some(second));
        view.file(&[C], None);
        assert_eq!(view.section_of(C), None);
    }

    #[test]
    fn a_section_that_is_not_there_holds_nothing() {
        let mut view = DaemonView::default();
        view.file(&[A], Some(SectionId(4)));
        assert_eq!(view.section_of(A), None);
    }

    #[test]
    fn an_arrangement_is_written_and_read_back() {
        let mut view = DaemonView::default();
        let section = view.add_section("Review".into());
        assert!(!view.is_empty());
        view.file(&[A], Some(section));
        view.place(&[A], &[A], 0);
        let text = serde_json::to_string(&view).unwrap();
        assert_eq!(serde_json::from_str::<DaemonView>(&text).unwrap(), view);
    }
}
