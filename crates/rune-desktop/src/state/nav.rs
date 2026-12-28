//! Where the user is, and the back/forward history of how they got there.

/// One place in the app. Each route is drawn by one screen (see
/// `screens::registry`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum Route {
    #[default]
    Dashboard,
    Attention,
    History,
    Settings,
    Achievements,
    Usage,
    Schedules,
    /// A workspace, by name. Workspaces are addressed by name on the wire.
    Workspace {
        name: String,
    },
    /// An Archductor, by id.
    Archductor {
        id: i64,
    },
    /// The component gallery: a developer page, not in the sidebar.
    Gallery,
    /// Host setup (WP-27): a stand-in home for its cards until the settings
    /// screen hosts them. Not in the sidebar.
    HostSetup,
}

/// Where history starts, and where a route that stops existing falls back to.
const HOME: Route = Route::Dashboard;

/// Browser-style history over [`Route`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nav {
    entries: Vec<Route>,
    index: usize,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            entries: vec![Route::default()],
            index: 0,
        }
    }
}

impl Nav {
    #[must_use]
    pub fn current(&self) -> &Route {
        // `entries` is never empty and `index` always points inside it; the
        // fallback keeps that an invariant rather than a way to crash.
        self.entries.get(self.index).unwrap_or(&HOME)
    }

    /// Go somewhere new, dropping any forward history. Going to the current
    /// route is a no-op, so repeated clicks do not pad the history.
    pub fn go(&mut self, route: Route) {
        if *self.current() == route {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(route);
        self.index += 1;
    }

    /// Point the current entry somewhere else without adding to the history.
    /// For when what is on show changes by itself: focus moved to the other
    /// workspace pane, or the pane on show closed. A neighbour that would
    /// repeat the new route is folded into it, so Back never lands on the
    /// place it left.
    pub fn replace(&mut self, route: Route) {
        let Some(current) = self.entries.get_mut(self.index) else {
            return;
        };
        *current = route;
        if self.entries.get(self.index + 1) == self.entries.get(self.index) {
            self.entries.remove(self.index + 1);
        }
        let before = self.index.checked_sub(1);
        if before.is_some_and(|before| self.entries.get(before) == self.entries.get(self.index)) {
            self.entries.remove(self.index);
            self.index -= 1;
        }
    }

    /// Whether nothing has been visited yet: the app is where it opened.
    #[must_use]
    pub fn is_untouched(&self) -> bool {
        self.entries.len() == 1 && *self.current() == HOME
    }

    #[must_use]
    pub const fn can_go_back(&self) -> bool {
        self.index > 0
    }

    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }

    pub fn back(&mut self) {
        self.index = self.index.saturating_sub(1);
    }

    pub fn forward(&mut self) {
        if self.can_go_forward() {
            self.index += 1;
        }
    }

    /// The selected workspace, when the current route is one.
    #[must_use]
    pub fn workspace(&self) -> Option<&str> {
        match self.current() {
            Route::Workspace { name } => Some(name),
            _ => None,
        }
    }

    /// Re-point every history entry at a renamed workspace.
    pub fn rename_workspace(&mut self, old_name: &str, new_name: &str) {
        for entry in &mut self.entries {
            if let Route::Workspace { name } = entry
                && name == old_name
            {
                new_name.clone_into(name);
            }
        }
    }

    /// Replace routes that no longer exist (a deleted workspace or Archductor)
    /// with the dashboard, so back and forward never land on nothing.
    pub fn retain(&mut self, mut exists: impl FnMut(&Route) -> bool) {
        for entry in &mut self.entries {
            if !exists(entry) {
                *entry = Route::Dashboard;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Nav, Route};

    fn workspace(name: &str) -> Route {
        Route::Workspace { name: name.into() }
    }

    #[test]
    fn going_somewhere_new_drops_forward_history() {
        let mut nav = Nav::default();
        nav.go(workspace("a"));
        nav.go(workspace("b"));
        nav.back();
        assert_eq!(nav.current(), &workspace("a"));
        assert!(nav.can_go_forward());
        nav.go(Route::Settings);
        assert!(!nav.can_go_forward());
        nav.back();
        nav.back();
        assert_eq!(nav.current(), &Route::Dashboard);
        assert!(!nav.can_go_back());
        nav.back();
        assert_eq!(nav.current(), &Route::Dashboard);
    }

    #[test]
    fn going_to_the_current_route_does_not_pad_history() {
        let mut nav = Nav::default();
        nav.go(workspace("a"));
        nav.go(workspace("a"));
        nav.back();
        assert!(!nav.can_go_back());
    }

    #[test]
    fn replacing_the_current_route_adds_no_history() {
        let mut nav = Nav::default();
        assert!(nav.is_untouched());
        nav.go(workspace("a"));
        nav.go(Route::Settings);
        nav.back();
        nav.replace(workspace("b"));
        assert_eq!(nav.current(), &workspace("b"));
        assert!(nav.can_go_forward(), "forward history is kept");
        assert!(!nav.is_untouched());
        nav.back();
        assert_eq!(nav.current(), &Route::Dashboard);
        assert!(!nav.can_go_back());
    }

    #[test]
    fn a_replacement_that_repeats_a_neighbour_folds_into_it() {
        let mut nav = Nav::default();
        nav.go(workspace("a"));
        nav.go(workspace("b"));
        nav.replace(workspace("a"));
        assert_eq!(nav.current(), &workspace("a"));
        nav.back();
        assert_eq!(nav.current(), &Route::Dashboard, "not a second stop on a");

        let mut nav = Nav::default();
        nav.go(workspace("a"));
        nav.go(Route::Settings);
        nav.back();
        nav.replace(Route::Settings);
        assert!(!nav.can_go_forward(), "the entry ahead was the same place");
        nav.back();
        assert_eq!(nav.current(), &Route::Dashboard);
    }

    #[test]
    fn renames_and_deletions_are_followed_through_history() {
        let mut nav = Nav::default();
        nav.go(workspace("old"));
        nav.go(Route::Archductor { id: 3 });
        nav.rename_workspace("old", "new");
        nav.retain(|route| !matches!(route, Route::Archductor { .. }));
        assert_eq!(nav.current(), &Route::Dashboard);
        nav.back();
        assert_eq!(nav.workspace(), Some("new"));
    }
}
