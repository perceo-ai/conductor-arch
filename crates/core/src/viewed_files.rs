//! Reviewing a workspace's changed files: which ones someone has already
//! looked at, and a diff without the changes that are only whitespace.
//!
//! A mark is kept with a digest of the file as it was then. When the file
//! changes the digest no longer matches and the mark is gone, so "viewed"
//! always means this text and not an earlier one.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path};

use anyhow::{ensure, Context, Result};
use rusqlite::params;
use sha2::{Digest, Sha256};

use crate::archcar::protocol::WorkspaceChangeScope;
use crate::workspace::{
    git_output_dynamic, git_worktree_diff_output, untracked_patch, validate_commit_ref,
    workspace_diff_base_ref, DiffFileSummary, WorkspaceStore,
};

impl WorkspaceStore {
    /// Mark `path` as viewed as it is now, or take the mark back.
    pub fn set_file_viewed(&self, name: &str, path: &str, viewed: bool) -> Result<()> {
        let workspace = self.get_by_name(name)?;
        if viewed {
            let digest = digest(&workspace.path, path)?;
            self.conn.execute(
                "INSERT INTO viewed_files (workspace_id, path, digest) VALUES (?1, ?2, ?3)
                 ON CONFLICT(workspace_id, path) DO UPDATE SET digest = excluded.digest",
                params![workspace.id, path, digest],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM viewed_files WHERE workspace_id = ?1 AND path = ?2",
                params![workspace.id, path],
            )?;
        }
        Ok(())
    }

    /// Fill in which of `files` are viewed. Only marked files are read.
    pub fn note_viewed(&self, name: &str, files: &mut [DiffFileSummary]) -> Result<()> {
        let workspace = self.get_by_name(name)?;
        let marks = self
            .conn
            .prepare("SELECT path, digest FROM viewed_files WHERE workspace_id = ?1")?
            .query_map([workspace.id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<HashMap<String, String>>>()?;
        for file in files {
            // A file that cannot be read now is one nobody can have viewed
            // as it is; the list is still worth having.
            file.viewed = marks.get(&file.path).is_some_and(|marked| {
                digest(&workspace.path, &file.path).is_ok_and(|now| now == *marked)
            });
        }
        Ok(())
    }

    /// The patch of `scope`, without lines that differ only in whitespace.
    pub fn diff_without_whitespace(
        &self,
        name: &str,
        path: Option<&Path>,
        scope: &WorkspaceChangeScope,
    ) -> Result<String> {
        let workspace = self.get_by_name(name)?;
        let cwd = &workspace.path;
        let path_value = path.map(|path| path.to_string_lossy().into_owned());
        let with_path = |mut args: Vec<&'static str>, base: &str| {
            args.push("-w");
            let mut args: Vec<String> = args.into_iter().map(str::to_owned).collect();
            args.push(base.to_owned());
            args.push("--".to_owned());
            args.extend(path_value.clone());
            args
        };
        let base = match scope {
            WorkspaceChangeScope::All => workspace_diff_base_ref(&workspace),
            WorkspaceChangeScope::Uncommitted => "HEAD".to_owned(),
            WorkspaceChangeScope::Commit { sha } => {
                let commit = validate_commit_ref(cwd, sha)?;
                let args = with_path(vec!["show", "--format="], &commit);
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                return git_output_dynamic(cwd, &args);
            }
        };
        let args = with_path(vec!["diff"], &base);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut diff = git_worktree_diff_output(cwd, &args)?;
        // A new file is new whatever it is made of.
        diff.push_str(&untracked_patch(cwd, path)?);
        Ok(diff)
    }
}

/// What tells one state of a file from another. A link is its target and is
/// not followed; a file that was deleted has a state of its own.
fn digest(root: &Path, relative: &str) -> Result<String> {
    let inside = Path::new(relative)
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    ensure!(
        inside && !relative.is_empty(),
        "path escapes workspace: {relative}"
    );
    let path = root.join(relative);
    let kind = match fs::symlink_metadata(&path) {
        Ok(found) => found.file_type(),
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok("deleted".to_owned()),
        Err(err) => return Err(err).with_context(|| format!("read {}", path.display())),
    };
    if kind.is_symlink() {
        let target = fs::read_link(&path)?;
        return Ok(format!("link:{}", target.display()));
    }
    ensure!(kind.is_file(), "not a file: {relative}");
    let mut hasher = Sha256::new();
    std::io::copy(&mut fs::File::open(&path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use crate::archcar::protocol::WorkspaceChangeScope;
    use crate::repository::{AddRepository, RepositoryStore};
    use crate::workspace::{CreateWorkspace, WorkspaceStore};

    fn git(cwd: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }

    /// A workspace whose `a.txt` has one real change and one in spaces only.
    fn workspace() -> (tempfile::TempDir, WorkspaceStore, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("demo");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        fs::write(repo.join("b.txt"), "spaces\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "first"]);
        let db = temp.path().join("state.db");
        RepositoryStore::open(&db)
            .unwrap()
            .add(AddRepository {
                name: Some("demo".to_owned()),
                root_path: repo,
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.path().join("workspaces")),
            })
            .unwrap();
        let store = WorkspaceStore::open(&db).unwrap();
        let created = store
            .create(CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: "berlin".to_owned(),
                branch: "berlin".to_owned(),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
        fs::write(created.path.join("a.txt"), "one\n  two\nthree\n").unwrap();
        fs::write(created.path.join("b.txt"), "  spaces\n").unwrap();
        (temp, store, created.path)
    }

    fn viewed(store: &WorkspaceStore) -> Vec<String> {
        let mut files = store.all_file_change_summaries("berlin").unwrap();
        store.note_viewed("berlin", &mut files).unwrap();
        files
            .into_iter()
            .filter(|file| file.viewed)
            .map(|file| file.path)
            .collect()
    }

    #[test]
    fn a_mark_lasts_until_the_file_changes() {
        let (_temp, store, path) = workspace();
        assert!(viewed(&store).is_empty());
        store.set_file_viewed("berlin", "a.txt", true).unwrap();
        store.set_file_viewed("berlin", "b.txt", true).unwrap();
        assert_eq!(viewed(&store), ["a.txt", "b.txt"]);

        fs::write(path.join("a.txt"), "one\n  two\nTHREE\n").unwrap();
        assert_eq!(viewed(&store), ["b.txt"], "same counts, other text");

        fs::remove_file(path.join("b.txt")).unwrap();
        assert!(viewed(&store).is_empty(), "deleting it is a change too");
        store.set_file_viewed("berlin", "b.txt", true).unwrap();
        assert_eq!(viewed(&store), ["b.txt"], "a deletion can be viewed");
        store.set_file_viewed("berlin", "b.txt", false).unwrap();
        assert!(viewed(&store).is_empty());
    }

    #[test]
    fn only_a_path_inside_the_workspace_can_be_marked() {
        let (_temp, store, _path) = workspace();
        for path in ["../state.db", "/etc/hosts", ""] {
            let refused = store.set_file_viewed("berlin", path, true).unwrap_err();
            assert!(refused.to_string().contains("path escapes workspace"));
        }
    }

    #[test]
    fn whitespace_can_be_left_out_in_every_scope() {
        let (_temp, store, path) = workspace();
        let diff = |scope: &WorkspaceChangeScope, path: Option<&str>| {
            store
                .diff_without_whitespace("berlin", path.map(Path::new), scope)
                .unwrap()
        };
        for scope in [WorkspaceChangeScope::All, WorkspaceChangeScope::Uncommitted] {
            let all = diff(&scope, None);
            assert!(all.contains("+three"), "{all}");
            assert!(!all.contains("+  two") && !all.contains("spaces"), "{all}");
            assert!(diff(&scope, Some("b.txt")).is_empty());
        }
        fs::write(path.join("new.txt"), "  \n").unwrap();
        let new = diff(&WorkspaceChangeScope::All, Some("new.txt"));
        assert!(new.contains("new.txt"), "a new file is always shown: {new}");

        git(&path, &["add", "."]);
        git(&path, &["commit", "-qm", "second"]);
        let commit = WorkspaceChangeScope::Commit { sha: "HEAD".into() };
        let committed = diff(&commit, Some("a.txt"));
        assert!(committed.contains("+three") && !committed.contains("+  two"));
    }
}
