use std::collections::BTreeMap;

use rune_kit::{FileNode, FileTree, TreeModel};

use super::super::Fetch;

/// The tree's element key. Its rows are keyed by path inside it.
pub const TREE_KEY: &str = "files-tree";

pub type Tree = TreeModel<FileNode<()>>;

/// One workspace's file list.
pub struct Listing {
    /// Whether the list has arrived; the files themselves are in `tree`.
    pub load: Fetch<()>,
    /// The files, with which folders are open and where the cursor is.
    pub tree: Tree,
    /// The files changed while this workspace was not on screen, so the
    /// list is read again the next time it is.
    pub stale: bool,
}

impl Default for Listing {
    fn default() -> Self {
        Self {
            load: Fetch::Loading,
            tree: build(&[]),
            stale: false,
        }
    }
}

impl Listing {
    /// Take a fresh list of paths. Folders that were open stay open and the
    /// cursor stays where it was, as long as they are still there.
    pub(super) fn replace(&mut self, files: &[String]) {
        let mut tree = build(files);
        for folder in open_folders(&self.tree) {
            if tree.is_branch(&folder) {
                tree.set_expanded(&folder, true);
            }
        }
        let selected: Vec<String> = self.tree.selected().map(str::to_owned).collect();
        for path in selected {
            if tree.contains(&path) {
                tree.select(&path);
            }
        }
        self.tree = tree;
    }

    /// The first `limit` file paths, top to bottom, whether or not their
    /// folders are open. The palette searches these.
    pub fn paths(&self, limit: usize) -> Vec<String> {
        let tree = &self.tree;
        let mut paths = Vec::new();
        let mut pending: Vec<String> = tree.children(None).map(str::to_owned).collect();
        pending.reverse();
        while let Some(id) = pending.pop() {
            if paths.len() >= limit {
                break;
            }
            if tree.is_branch(&id) {
                let mut inside: Vec<String> =
                    tree.children(Some(&id)).map(str::to_owned).collect();
                inside.reverse();
                pending.append(&mut inside);
            } else {
                paths.push(id);
            }
        }
        paths
    }
}

/// Every folder starts closed. Folders sort before files, and names sort as
/// people read them (`file2` before `file10`).
fn build(files: &[String]) -> Tree {
    FileTree::new()
        .compact_folders(false)
        .key(TREE_KEY)
        .build_paths(files.iter().map(|path| (path.as_str(), false)))
}

fn open_folders(tree: &Tree) -> Vec<String> {
    let mut open = Vec::new();
    let mut pending: Vec<String> = tree.children(None).map(str::to_owned).collect();
    while let Some(id) = pending.pop() {
        if tree.is_branch(&id) && tree.is_expanded(&id) {
            pending.extend(tree.children(Some(&id)).map(str::to_owned));
            open.push(id);
        }
    }
    open
}

#[derive(Default)]
pub struct State {
    listings: BTreeMap<String, Listing>,
    /// What a workspace that has never been shown reads as.
    blank: Listing,
}

impl State {
    #[must_use]
    pub fn listing(&self, workspace: &str) -> &Listing {
        self.listings.get(workspace).unwrap_or(&self.blank)
    }

    pub(in crate::screens::workspace) fn listing_mut(&mut self, workspace: &str) -> &mut Listing {
        self.listings.entry(workspace.to_owned()).or_default()
    }

    pub(super) fn has(&self, workspace: &str) -> bool {
        self.listings.contains_key(workspace)
    }

    pub(in crate::screens::workspace) fn rename(&mut self, from: &str, to: &str) {
        if let Some(listing) = self.listings.remove(from) {
            self.listings.insert(to.to_owned(), listing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Listing;

    fn paths(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn rows(listing: &Listing) -> Vec<String> {
        (0..listing.tree.visible_len())
            .filter_map(|row| listing.tree.visible_id(row).map(str::to_owned))
            .collect()
    }

    #[test]
    fn folders_start_closed_and_sort_before_files() {
        let mut listing = Listing::default();
        listing.replace(&paths(&[
            "README.md",
            "src/main.rs",
            "src/ui/view.rs",
            "Cargo.toml",
            "docs/guide.md",
        ]));
        assert_eq!(rows(&listing), ["docs", "src", "Cargo.toml", "README.md"]);
        listing.tree.set_expanded("src", true);
        assert_eq!(
            rows(&listing),
            ["docs", "src", "src/ui", "src/main.rs", "Cargo.toml", "README.md"],
            "a folder inside a folder is its own row, not folded into its parent"
        );
    }

    #[test]
    fn a_new_list_keeps_open_folders_and_the_cursor() {
        let mut listing = Listing::default();
        listing.replace(&paths(&["src/main.rs", "src/ui/view.rs", "old/gone.rs"]));
        listing.tree.set_expanded("src", true);
        listing.tree.set_expanded("src/ui", true);
        listing.tree.set_expanded("old", true);
        listing.tree.select("src/ui/view.rs");

        listing.replace(&paths(&["src/main.rs", "src/new.rs", "src/ui/view.rs"]));
        assert_eq!(
            rows(&listing),
            ["src", "src/ui", "src/ui/view.rs", "src/main.rs", "src/new.rs"]
        );
        assert!(listing.tree.is_selected("src/ui/view.rs"));
        assert!(!listing.tree.contains("old"));
    }
}
