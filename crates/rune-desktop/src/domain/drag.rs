//! What travels with a drag inside the app.

/// A workspace being dragged: from its sidebar row, or by a pane's grip.
/// Dropped on a workspace pane it opens there, or beside what is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDrag {
    /// The workspace's name, as the daemon knows it.
    pub name: String,
}
