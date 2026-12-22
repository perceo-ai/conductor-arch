use crate::settings::ensure_repository_config;
use anyhow::{Context, Result};
use rusqlite::{params, Connection};
#[cfg(unix)]
use std::ffi::OsString;
#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub id: i64,
    pub name: String,
    pub root_path: PathBuf,
    pub default_branch: String,
    pub remote_name: String,
    pub workspace_parent_path: PathBuf,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddRepository {
    pub name: Option<String>,
    pub root_path: PathBuf,
    pub default_branch: Option<String>,
    pub remote_name: String,
    pub workspace_parent_path: Option<PathBuf>,
}

pub struct RepositoryStore {
    conn: Connection,
}

fn max_time(left: SystemTime, right: SystemTime) -> SystemTime {
    if left >= right {
        left
    } else {
        right
    }
}

fn gitdir_from_file(root_path: &Path, git_file: &Path) -> Option<PathBuf> {
    let content = std::fs::read_to_string(git_file).ok()?;
    let raw = content.trim().strip_prefix("gitdir:")?.trim();
    let path = PathBuf::from(raw);
    Some(if path.is_absolute() {
        path
    } else {
        root_path.join(path)
    })
}

fn common_git_config_for_gitdir(gitdir: &Path) -> Option<PathBuf> {
    if gitdir
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        == Some("worktrees")
    {
        return gitdir
            .parent()?
            .parent()
            .map(|common| common.join("config"));
    }
    Some(gitdir.join("config"))
}

fn git_config_stamp(root_path: &Path) -> Option<SystemTime> {
    let git = root_path.join(".git");
    let meta = std::fs::metadata(&git).ok()?;
    if meta.is_dir() {
        return std::fs::metadata(git.join("config"))
            .and_then(|meta| meta.modified())
            .ok();
    }
    let git_file_modified = meta.modified().ok()?;
    let gitdir = gitdir_from_file(root_path, &git)?;
    let config_modified = std::fs::metadata(common_git_config_for_gitdir(&gitdir)?)
        .and_then(|meta| meta.modified())
        .ok()?;
    Some(max_time(git_file_modified, config_modified))
}

/// `git remote get-url`, remembered until the repository's git config changes.
///
/// The inventory asks for every repository's remote on every snapshot, and
/// the desktop takes a snapshot at startup and on every refresh: one git
/// subprocess per repository each time, most of the snapshot's cost, for an
/// answer that only changes when the config file does.
fn cached_repository_remote_url(root_path: &Path, remote_name: &str) -> Option<String> {
    type Key = (std::path::PathBuf, String);
    type Entry = (std::time::SystemTime, Option<String>);
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<Key, Entry>>> =
        std::sync::OnceLock::new();
    let Some(modified) = git_config_stamp(root_path) else {
        return crate::workspace::repository_remote_url(root_path, remote_name);
    };
    let cache = CACHE.get_or_init(Default::default);
    let key = (root_path.to_path_buf(), remote_name.to_owned());
    if let Some((seen, url)) = cache.lock().ok().and_then(|cache| cache.get(&key).cloned()) {
        if seen == modified {
            return url;
        }
    }
    let url = crate::workspace::repository_remote_url(root_path, remote_name);
    if let Ok(mut cache) = cache.lock() {
        cache.insert(key, (modified, url.clone()));
    }
    url
}

pub(crate) fn repository_remote_urls(remotes: &[(&Path, &str)]) -> Vec<Option<String>> {
    let mut urls = Vec::with_capacity(remotes.len());
    for batch in remotes.chunks(8) {
        std::thread::scope(|scope| {
            let handles: Vec<_> = batch
                .iter()
                .map(|&(path, name)| scope.spawn(move || cached_repository_remote_url(path, name)))
                .collect();
            urls.extend(handles.into_iter().map(|handle| handle.join().unwrap()));
        });
    }
    urls
}

impl RepositoryStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create data directory {}", parent.display()))?;
        }

        let conn = Connection::open(path.as_ref())
            .with_context(|| format!("open database {}", path.as_ref().display()))?;
        crate::storage::configure_workspace_db(&conn)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn add(&self, input: AddRepository) -> Result<Repository> {
        let input_path = input.root_path.canonicalize().map_err(|err| {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                anyhow::anyhow!("{}", permission_hint(&input.root_path))
            } else {
                anyhow::Error::new(err).context(format!(
                    "resolve repository path {}",
                    input.root_path.display()
                ))
            }
        })?;
        let root_path = resolve_git_repository_root(&input_path)?;
        ensure_repository_config(&root_path)?;

        let name = input.name.unwrap_or_else(|| {
            root_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("repository")
                .to_owned()
        });
        let default_branch = input
            .default_branch
            .unwrap_or_else(|| detect_default_branch(&root_path, &input.remote_name));
        let workspace_parent_path = input
            .workspace_parent_path
            .unwrap_or_else(|| default_workspace_parent(&name));
        let root_path_value = root_path.to_string_lossy().to_string();
        let workspace_parent_path_value = workspace_parent_path.to_string_lossy().to_string();
        let now = timestamp();

        self.conn.execute(
            "INSERT INTO repositories (
                name, root_path, default_branch, remote_name, workspace_parent_path, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(root_path) DO UPDATE SET
                name = excluded.name,
                default_branch = excluded.default_branch,
                remote_name = excluded.remote_name,
                workspace_parent_path = excluded.workspace_parent_path,
                updated_at = excluded.updated_at",
            params![
                name,
                root_path_value,
                default_branch,
                input.remote_name,
                workspace_parent_path_value,
                now,
                now,
            ],
        )?;

        self.get_by_path(&root_path)
    }

    pub fn list(&self) -> Result<Vec<Repository>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, root_path, default_branch, remote_name, workspace_parent_path, created_at, updated_at
             FROM repositories WHERE kind <> 'archductor_home' ORDER BY name",
        )?;
        let repositories = stmt
            .query_map([], row_to_repository)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(repositories)
    }

    pub fn list_with_workspace_counts(&self) -> Result<Vec<(Repository, usize, usize)>> {
        let repos = self.list()?;
        let mut result = Vec::with_capacity(repos.len());
        for repo in repos {
            let active = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM workspaces WHERE repository_id = ?1 AND status = 'active'",
                    [repo.id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(0);
            let total = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM workspaces WHERE repository_id = ?1",
                    [repo.id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(0);
            result.push((repo, active as usize, total as usize));
        }
        Ok(result)
    }

    pub fn update(&self, name: &str) -> Result<Repository> {
        let repo = self.get_by_name(name)?;
        let remote_exists = Command::new("git")
            .arg("-C")
            .arg(&repo.root_path)
            .args(["remote", "get-url", &repo.remote_name])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);

        if remote_exists {
            Command::new("git")
                .arg("-C")
                .arg(&repo.root_path)
                .args(["fetch", &repo.remote_name, "--prune"])
                .output()
                .with_context(|| format!("fetch {}", repo.remote_name))?;
        }

        let default_branch = detect_default_branch(&repo.root_path, &repo.remote_name);
        let now = timestamp();
        self.conn.execute(
            "UPDATE repositories SET default_branch = ?1, updated_at = ?2 WHERE name = ?3",
            rusqlite::params![default_branch, now, name],
        )?;
        self.get_by_name(name)
    }

    pub fn get_by_name(&self, name: &str) -> Result<Repository> {
        self.conn
            .query_row(
                "SELECT id, name, root_path, default_branch, remote_name, workspace_parent_path, created_at, updated_at
                 FROM repositories WHERE name = ?1",
                [name],
                row_to_repository,
            )
            .with_context(|| format!("load repository {name}"))
    }

    fn get_by_path(&self, root_path: &Path) -> Result<Repository> {
        self.conn
            .query_row(
                "SELECT id, name, root_path, default_branch, remote_name, workspace_parent_path, created_at, updated_at
                 FROM repositories WHERE root_path = ?1",
                [root_path.to_string_lossy().to_string()],
                row_to_repository,
            )
            .context("load repository")
    }

    fn migrate(&self) -> Result<()> {
        // Once per process per database: `open` runs on every request, and
        // re-running the DDL to find it already done is pure overhead.
        crate::storage::migrate_once(&self.conn, "repository", "repositories", |conn| {
            conn.execute_batch(
                "
            CREATE TABLE IF NOT EXISTS repositories (
              id INTEGER PRIMARY KEY,
              name TEXT NOT NULL,
              root_path TEXT NOT NULL UNIQUE,
              default_branch TEXT NOT NULL,
              remote_name TEXT NOT NULL DEFAULT 'origin',
              workspace_parent_path TEXT NOT NULL,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL,
              kind TEXT NOT NULL DEFAULT 'git'
            );
            ",
            )?;
            // Listings filter on `kind` (the hidden Archductor home), and this
            // store can be the first to open a database, so it adds the column
            // itself rather than relying on the workspace migration.
            crate::storage::ensure_column(
                conn,
                "repositories",
                "kind",
                "ALTER TABLE repositories ADD COLUMN kind TEXT NOT NULL DEFAULT 'git'",
            )?;
            Ok(())
        })?;
        Ok(())
    }
}

fn row_to_repository(row: &rusqlite::Row<'_>) -> rusqlite::Result<Repository> {
    Ok(Repository {
        id: row.get(0)?,
        name: row.get(1)?,
        root_path: PathBuf::from(row.get::<_, String>(2)?),
        default_branch: row.get(3)?,
        remote_name: row.get(4)?,
        workspace_parent_path: PathBuf::from(row.get::<_, String>(5)?),
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

/// The sentence every surface shows when the daemon is refused a path.
///
/// Shared so the desktop can match on it and swap in its own card: the CLI
/// prints it verbatim, and the renderer keys off "Full Disk Access".
pub fn permission_hint(path: &Path) -> String {
    permission_hint_for(path, cfg!(target_os = "macos"))
}

/// The wording, with the platform passed in so both branches stay testable on
/// any host.
///
/// Only macOS has TCC and a Full Disk Access pane. Saying "macOS" to a Linux
/// user sends them looking for a setting that does not exist — and the desktop
/// keys its permission card off that exact phrase, so the wrong sentence would
/// also pop a macOS-only card on Linux.
fn permission_hint_for(path: &Path, macos: bool) -> String {
    if macos {
        return format!(
            "macOS is denying the archcar daemon access to {}. Grant Full Disk Access to the archcar binary, then restart the daemon.",
            path.display()
        );
    }
    format!(
        "{} cannot be read by the archcar daemon (permission denied).",
        path.display()
    )
}

/// True when a git failure (or an io error) is macOS refusing the daemon.
fn is_permission_denied(stderr: &str) -> bool {
    stderr.contains("Operation not permitted") || stderr.contains("Permission denied")
}

/// Build the error text for a `git` invocation that exited non-zero.
///
/// Separated from the call so the mapping is testable without arranging a real
/// TCC denial, which no test can do.
fn git_failure_message(path: &Path, stderr: &str) -> String {
    let stderr = stderr.trim();
    if is_permission_denied(stderr) {
        return permission_hint(path);
    }
    if stderr.is_empty() {
        return format!("{} is not a Git repository", path.display());
    }
    format!("{} is not a Git repository (git: {stderr})", path.display())
}

fn resolve_git_repository_root(path: &Path) -> Result<PathBuf> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("run git rev-parse")?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        git_failure_message(path, &String::from_utf8_lossy(&output.stderr))
    );
    let root = path_from_git_stdout(output.stdout)?;
    root.canonicalize()
        .with_context(|| format!("resolve repository root {}", root.display()))
}

fn path_from_git_stdout(stdout: Vec<u8>) -> Result<PathBuf> {
    let stdout = stdout
        .strip_suffix(b"\r\n")
        .or_else(|| stdout.strip_suffix(b"\n"))
        .unwrap_or(&stdout);
    #[cfg(unix)]
    {
        Ok(PathBuf::from(OsString::from_vec(stdout.to_vec())))
    }
    #[cfg(not(unix))]
    {
        let root = String::from_utf8(stdout.to_vec()).context("parse git repository root")?;
        Ok(PathBuf::from(root.trim()))
    }
}

fn detect_default_branch(root_path: &Path, remote_name: &str) -> String {
    let remote_head = format!("refs/remotes/{remote_name}/HEAD");
    let output = Command::new("git")
        .arg("-C")
        .arg(root_path)
        .args(["symbolic-ref", "--short", &remote_head])
        .output();

    output
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|branch| {
            branch
                .trim()
                .strip_prefix(&format!("{remote_name}/"))
                .map(str::to_owned)
        })
        .filter(|branch| !branch.is_empty())
        .unwrap_or_else(|| "main".to_owned())
}

fn default_workspace_parent(repo_name: &str) -> PathBuf {
    crate::platform::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("archductor")
        .join("workspaces")
        .join(repo_name)
}

fn timestamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn cached_remote_urls_follow_a_changed_git_config() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "-q"]);
        assert_eq!(super::cached_repository_remote_url(repo, "origin"), None);
        git(&["remote", "add", "origin", "https://example.com/one.git"]);
        assert_eq!(
            super::cached_repository_remote_url(repo, "origin").as_deref(),
            Some("https://example.com/one.git")
        );
        // Same mtime granularity guard: make sure the rewrite lands later.
        std::thread::sleep(std::time::Duration::from_millis(20));
        git(&["remote", "set-url", "origin", "https://example.com/two.git"]);
        assert_eq!(
            super::cached_repository_remote_url(repo, "origin").as_deref(),
            Some("https://example.com/two.git")
        );
    }

    use super::*;
    use std::fs;

    #[test]
    fn remote_urls_preserve_order_and_track_changes_across_batches() {
        let temp = tempfile::tempdir().unwrap();
        let repo_path = temp.path().join("demo");
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&repo_path)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo_path)
            .args(["remote", "add", "origin", "https://example.invalid/one.git"])
            .status()
            .unwrap()
            .success());
        let mut inputs = vec![(repo_path.as_path(), "origin"); 9];
        inputs[4] = (repo_path.as_path(), "missing");
        let urls = repository_remote_urls(&inputs);
        assert_eq!(urls.len(), inputs.len());
        assert_eq!(urls[4], None);
        assert!(urls
            .iter()
            .enumerate()
            .all(|(index, url)| index == 4
                || url.as_deref() == Some("https://example.invalid/one.git")));

        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo_path)
            .args([
                "remote",
                "set-url",
                "origin",
                "https://example.invalid/two.git"
            ])
            .status()
            .unwrap()
            .success());
        assert_eq!(
            repository_remote_urls(&inputs)[0].as_deref(),
            Some("https://example.invalid/two.git")
        );
    }

    #[test]
    fn worktree_git_config_stamp_tracks_the_common_config() {
        let temp = tempfile::tempdir().unwrap();
        let repo_path = temp.path().join("demo");
        let worktree_path = temp.path().join("demo-worktree");
        let git = |dir: &Path, args: &[&str]| {
            assert!(Command::new("git")
                .arg("-C")
                .arg(dir)
                .args([
                    "-c",
                    "user.name=Archductor",
                    "-c",
                    "user.email=archductor@example.test",
                ])
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        assert!(Command::new("git")
            .args(["init", "--initial-branch", "main"])
            .arg(&repo_path)
            .status()
            .unwrap()
            .success());
        fs::write(repo_path.join("README.md"), "demo\n").unwrap();
        git(&repo_path, &["add", "README.md"]);
        git(&repo_path, &["commit", "-m", "initial"]);
        git(
            &repo_path,
            &["remote", "add", "origin", "https://example.invalid/one.git"],
        );
        git(
            &repo_path,
            &[
                "worktree",
                "add",
                worktree_path.to_str().unwrap(),
                "-b",
                "feature",
            ],
        );

        let before = git_config_stamp(&worktree_path).expect("worktree config stamp");
        std::thread::sleep(std::time::Duration::from_millis(20));
        git(
            &repo_path,
            &[
                "remote",
                "set-url",
                "origin",
                "https://example.invalid/two.git",
            ],
        );
        let after = git_config_stamp(&worktree_path).expect("worktree config stamp after change");

        assert!(after > before);
        assert_eq!(
            cached_repository_remote_url(&worktree_path, "origin").as_deref(),
            Some("https://example.invalid/two.git")
        );
    }

    #[test]
    fn add_repository_persists_metadata_and_lists_by_name() {
        let temp = tempfile::tempdir().unwrap();
        let repo_path = temp.path().join("demo");
        fs::create_dir(&repo_path).unwrap();
        Command::new("git")
            .args(["init", "--initial-branch", "main"])
            .arg(&repo_path)
            .status()
            .unwrap();

        let store = RepositoryStore::open(temp.path().join("state.db")).unwrap();
        let saved = store
            .add(AddRepository {
                name: Some("demo-app".to_owned()),
                root_path: repo_path.clone(),
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.path().join("workspaces/demo-app")),
            })
            .unwrap();

        assert_eq!(saved.name, "demo-app");
        assert_eq!(saved.default_branch, "main");
        assert_eq!(saved.remote_name, "origin");
        assert_eq!(saved.root_path, repo_path.canonicalize().unwrap());

        let repositories = store.list().unwrap();
        assert_eq!(repositories, vec![saved]);
    }

    #[test]
    fn add_repository_bootstraps_repository_config() {
        let temp = tempfile::tempdir().unwrap();
        let repo_path = temp.path().join("demo");
        fs::create_dir(&repo_path).unwrap();
        Command::new("git")
            .args(["init", "--initial-branch", "main"])
            .arg(&repo_path)
            .status()
            .unwrap();

        RepositoryStore::open(temp.path().join("state.db"))
            .unwrap()
            .add(AddRepository {
                name: Some("demo-app".to_owned()),
                root_path: repo_path.clone(),
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.path().join("workspaces/demo-app")),
            })
            .unwrap();

        assert!(repo_path.join(".archductor/settings.toml").exists());
    }

    #[test]
    fn add_repository_from_subdirectory_uses_git_root() {
        let temp = tempfile::tempdir().unwrap();
        let repo_path = temp.path().join("demo");
        let subdir = repo_path.join("apps/web");
        fs::create_dir_all(&subdir).unwrap();
        Command::new("git")
            .args(["init", "--initial-branch", "main"])
            .arg(&repo_path)
            .status()
            .unwrap();

        let store = RepositoryStore::open(temp.path().join("state.db")).unwrap();
        let saved = store
            .add(AddRepository {
                name: Some("demo-app".to_owned()),
                root_path: subdir.clone(),
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.path().join("workspaces/demo-app")),
            })
            .unwrap();

        assert_eq!(saved.root_path, repo_path.canonicalize().unwrap());
        assert!(repo_path.join(".archductor/settings.toml").exists());
        assert!(!subdir.join(".archductor/settings.toml").exists());
    }

    #[test]
    fn path_from_git_stdout_strips_crlf_as_one_suffix() {
        let path = path_from_git_stdout(b"/tmp/demo\r\n".to_vec()).unwrap();

        assert_eq!(path, PathBuf::from("/tmp/demo"));
    }

    #[test]
    fn a_plain_directory_still_reports_not_a_git_repository() {
        let dir = tempfile::tempdir().unwrap();
        let err = resolve_git_repository_root(dir.path()).unwrap_err();
        let message = format!("{err:#}");
        assert!(
            message.contains("is not a Git repository"),
            "unexpected message: {message}"
        );
        assert!(
            !message.contains("Full Disk Access"),
            "an ordinary non-repository must not mention permissions: {message}"
        );
    }

    #[test]
    fn git_stderr_travels_with_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = resolve_git_repository_root(dir.path()).unwrap_err();
        let message = format!("{err:#}");
        // git's own words, whatever they are on this host, must be present.
        assert!(
            message.contains("git:"),
            "git's stderr should be quoted: {message}"
        );
    }

    #[test]
    fn a_permission_denial_names_the_fix_instead() {
        let message = git_failure_message(
            Path::new("/Users/someone/Documents/repo"),
            "fatal: cannot change to '/Users/someone/Documents/repo': Operation not permitted",
        );
        assert!(
            message.contains("archcar daemon"),
            "unexpected message: {message}"
        );
        assert!(
            !message.contains("is not a Git repository"),
            "a denial is not a missing repository: {message}"
        );
    }

    // Review Focus 3: no dangling "(git: )" when git said nothing.
    #[test]
    fn an_empty_stderr_leaves_the_plain_message() {
        let message = git_failure_message(Path::new("/tmp/x"), "  \n");
        assert_eq!(message, "/tmp/x is not a Git repository");
    }

    #[test]
    fn off_macos_a_denial_does_not_invoke_full_disk_access() {
        // There is no TCC here. Telling a Linux user to grant Full Disk Access
        // sends them looking for a System Settings pane that does not exist —
        // and the desktop keys its macOS permission card off that exact phrase.
        let hint = permission_hint_for(Path::new("/srv/locked-repo"), false);
        assert!(hint.contains("/srv/locked-repo"));
        assert!(hint.contains("archcar"));
        assert!(
            !hint.contains("Full Disk Access"),
            "unexpected hint: {hint}"
        );
        assert!(!hint.contains("macOS"), "unexpected hint: {hint}");
    }

    #[test]
    fn on_macos_the_hint_names_the_path_the_daemon_and_the_pane() {
        let hint = permission_hint_for(Path::new("/Users/someone/Documents/repo"), true);
        assert!(hint.contains("/Users/someone/Documents/repo"));
        assert!(hint.contains("archcar"));
        assert!(hint.contains("Full Disk Access"));
    }
}
