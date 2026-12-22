//! Watch workspace worktrees so git facts are re-derived when something moved,
//! not on a timer.
//!
//! Before this, the daemon re-derived every active workspace's git facts (six
//! git subprocesses each) every 15 seconds whether or not anything had
//! changed, and still showed an edit up to 15 seconds late. Watching inverts
//! that: an idle workspace costs nothing, and a write is noticed within a
//! debounce window.
//!
//! What is watched, per workspace:
//!
//! - the worktree, minus anything `.gitignore` excludes, so a build writing
//!   thousands of files under `target/` or `node_modules/` costs nothing;
//! - the worktree's own git dir (`HEAD`, `index`), for commits, checkouts and
//!   staging;
//! - the repository's shared refs, for a fetch that moves the upstream (and
//!   so ahead/behind) or a commit on the base branch.
//!
//! The watcher only records activity. [`GitActivity`] debounces it into
//! settled bursts and the daemon's refresher thread decides what to re-derive,
//! so git never runs on the notification thread and never runs twice at once
//! for one worktree.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::Match;
use tracing::{debug, warn};

/// How long a worktree must be quiet before a burst of writes counts as
/// settled. Short enough that a single save feels immediate, long enough that
/// an agent writing a dozen files in a row costs one refresh.
pub const SETTLE_QUIET: Duration = Duration::from_millis(250);

/// The longest a continuous stream of writes can postpone a refresh. Without
/// it an agent writing steadily would keep the badge frozen until it stopped.
pub const SETTLE_MAX_WAIT: Duration = Duration::from_millis(1_500);

/// How long after a client last read a workspace's changes it still counts as
/// on screen, and so jumps the refresh queue.
pub const VIEWED_WINDOW: Duration = Duration::from_secs(60);

/// Directories watched one by one on Linux before giving up and leaving the
/// workspace to the periodic refresh. inotify needs a watch per directory,
/// and the per-user limit is shared with every other program on the machine.
#[cfg(target_os = "linux")]
const LINUX_DIR_WATCH_CAP: usize = 20_000;

#[derive(Debug, Clone, Copy)]
struct Burst {
    first: Instant,
    last: Instant,
}

#[derive(Debug, Default)]
struct ActivityInner {
    bursts: HashMap<String, Burst>,
    viewed: HashMap<String, Instant>,
    watched: HashSet<String>,
    /// Set when something wants the refresher to look again now.
    nudged: bool,
}

/// Debounced filesystem activity, plus which workspaces are on screen and
/// which are being watched at all.
///
/// Shared between the watcher's notification thread (which records), request
/// handlers (which note what a client is looking at), and the refresher
/// (which waits on it and takes settled bursts).
#[derive(Debug, Default)]
pub struct GitActivity {
    inner: Mutex<ActivityInner>,
    wake: Condvar,
}

impl GitActivity {
    /// Something in this workspace's worktree or git dir changed.
    ///
    /// Only the first event of a burst wakes the refresher: it then sleeps
    /// until the burst could settle, and an event extending the burst only
    /// moves that moment later. A build writing thousands of tracked files
    /// would otherwise wake it thousands of times.
    pub fn record(&self, workspace: &str, now: Instant) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        if let Some(burst) = inner.bursts.get_mut(workspace) {
            burst.last = now;
            return;
        }
        inner.bursts.insert(
            workspace.to_owned(),
            Burst {
                first: now,
                last: now,
            },
        );
        inner.nudged = true;
        drop(inner);
        self.wake.notify_all();
    }

    /// Take the workspaces whose burst of activity has settled.
    ///
    /// Settled means quiet for [`SETTLE_QUIET`], or active for longer than
    /// [`SETTLE_MAX_WAIT`] in total. A burst still going is left in place.
    pub fn take_settled(&self, now: Instant) -> Vec<String> {
        let Ok(mut inner) = self.inner.lock() else {
            return Vec::new();
        };
        let settled: Vec<String> = inner
            .bursts
            .iter()
            .filter(|(_, burst)| {
                now.saturating_duration_since(burst.last) >= SETTLE_QUIET
                    || now.saturating_duration_since(burst.first) >= SETTLE_MAX_WAIT
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in &settled {
            inner.bursts.remove(name);
        }
        settled
    }

    /// When the earliest burst still in progress will settle, if any is.
    pub fn next_settle(&self) -> Option<Instant> {
        let inner = self.inner.lock().ok()?;
        inner
            .bursts
            .values()
            .map(|burst| (burst.last + SETTLE_QUIET).min(burst.first + SETTLE_MAX_WAIT))
            .min()
    }

    /// A client just read this workspace's changes or diff: it is on screen.
    pub fn note_viewed(&self, workspace: &str, now: Instant) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.viewed.insert(workspace.to_owned(), now);
        }
    }

    /// Whether a client read this workspace within [`VIEWED_WINDOW`].
    pub fn is_viewed(&self, workspace: &str, now: Instant) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.viewed.get(workspace).copied())
            .is_some_and(|at| now.saturating_duration_since(at) < VIEWED_WINDOW)
    }

    /// Whether this workspace's worktree is under a live watch. A workspace
    /// that is not falls back to being re-derived on a timer.
    pub fn is_watched(&self, workspace: &str) -> bool {
        self.inner
            .lock()
            .map(|inner| inner.watched.contains(workspace))
            .unwrap_or(false)
    }

    fn set_watched(&self, workspace: &str, watched: bool) {
        if let Ok(mut inner) = self.inner.lock() {
            if watched {
                inner.watched.insert(workspace.to_owned());
            } else {
                inner.watched.remove(workspace);
            }
        }
    }

    /// Forget everything about a workspace that went away or was renamed.
    pub fn forget(&self, workspace: &str) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.bursts.remove(workspace);
            inner.viewed.remove(workspace);
            inner.watched.remove(workspace);
        }
    }

    /// Wake the refresher now rather than at its next tick.
    pub fn nudge(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.nudged = true;
        }
        self.wake.notify_all();
    }

    /// Sleep until `timeout` passes or something records activity or nudges.
    pub fn wait(&self, timeout: Duration) {
        let Ok(mut inner) = self.inner.lock() else {
            std::thread::sleep(timeout);
            return;
        };
        if !inner.nudged {
            inner = match self.wake.wait_timeout(inner, timeout) {
                Ok((guard, _)) => guard,
                Err(_) => return,
            };
        }
        inner.nudged = false;
    }
}

/// One workspace the watcher should cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchTarget {
    pub workspace: String,
    pub worktree: PathBuf,
    pub branch: String,
    pub base_ref: String,
}

/// Where a workspace's git state lives on disk, resolved without running git.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GitDirs {
    /// The worktree's private git dir: `HEAD` and `index` live here.
    git_dir: PathBuf,
    /// The repository's shared git dir: `refs/` and `packed-refs` live here.
    common_dir: PathBuf,
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Resolve a worktree's git dirs by reading `.git` and `commondir`.
///
/// A linked worktree's `.git` is a file naming its private git dir, and that
/// dir's `commondir` names the shared one. A main checkout's `.git` is both.
fn resolve_git_dirs(worktree: &Path) -> Option<GitDirs> {
    let dot_git = worktree.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let contents = std::fs::read_to_string(&dot_git).ok()?;
        let target = contents.trim().strip_prefix("gitdir:")?.trim();
        let target = PathBuf::from(target);
        if target.is_absolute() {
            target
        } else {
            worktree.join(target)
        }
    };
    let common_dir = match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(contents) => {
            let target = PathBuf::from(contents.trim());
            if target.is_absolute() {
                target
            } else {
                git_dir.join(target)
            }
        }
        Err(_) => git_dir.clone(),
    };
    Some(GitDirs {
        git_dir: canonical(&git_dir),
        common_dir: canonical(&common_dir),
    })
}

/// `.gitignore` evaluation for one worktree, cached per directory.
///
/// Follows git's precedence: the global excludes file, then
/// `info/exclude`, then each `.gitignore` from the root down, with a deeper
/// file overriding a shallower one and a later rule overriding an earlier.
/// Once a directory is ignored nothing beneath it can be re-included, which
/// is also what makes the per-directory cache sound.
struct IgnoreRules {
    root: PathBuf,
    global: Gitignore,
    exclude: Gitignore,
    per_dir: HashMap<PathBuf, Option<Gitignore>>,
    dir_ignored: HashMap<PathBuf, bool>,
}

/// Cached directory verdicts kept before the cache is simply dropped. A build
/// creating tens of thousands of directories should not grow it without
/// bound; refilling it is cheap.
const IGNORE_CACHE_CAP: usize = 8_192;

impl IgnoreRules {
    fn new(root: PathBuf, common_dir: &Path) -> Self {
        // `build_global` reads `core.excludesFile` (or its XDG default)
        // itself, without running git.
        let (global, _) = GitignoreBuilder::new(&root).build_global();
        let mut exclude = GitignoreBuilder::new(&root);
        let _ = exclude.add(common_dir.join("info").join("exclude"));
        let exclude = exclude.build().unwrap_or_else(|_| Gitignore::empty());
        Self {
            root,
            global,
            exclude,
            per_dir: HashMap::new(),
            dir_ignored: HashMap::new(),
        }
    }

    fn clear(&mut self) {
        self.per_dir.clear();
        self.dir_ignored.clear();
    }

    fn matcher_for(&mut self, dir: &Path) -> Option<&Gitignore> {
        self.per_dir
            .entry(dir.to_path_buf())
            .or_insert_with(|| {
                let file = dir.join(".gitignore");
                file.is_file().then(|| Gitignore::new(&file).0)
            })
            .as_ref()
    }

    /// Whether `path` (absolute, under the root) is ignored.
    fn is_ignored(&mut self, path: &Path, is_dir: bool) -> bool {
        let Some(parent) = path.parent() else {
            return false;
        };
        if parent != self.root && parent.starts_with(&self.root) && self.dir_is_ignored(parent) {
            return true;
        }
        self.verdict(path, is_dir)
    }

    fn dir_is_ignored(&mut self, dir: &Path) -> bool {
        if let Some(known) = self.dir_ignored.get(dir) {
            return *known;
        }
        let ignored = match dir.parent() {
            Some(parent) if parent != self.root && parent.starts_with(&self.root) => {
                self.dir_is_ignored(parent) || self.verdict(dir, true)
            }
            _ => self.verdict(dir, true),
        };
        if self.dir_ignored.len() >= IGNORE_CACHE_CAP {
            self.dir_ignored.clear();
        }
        self.dir_ignored.insert(dir.to_path_buf(), ignored);
        ignored
    }

    /// The verdict of the rules for `path` itself, assuming no ancestor
    /// directory is ignored.
    fn verdict(&mut self, path: &Path, is_dir: bool) -> bool {
        let mut ignored = false;
        let mut apply = |m: Match<&ignore::gitignore::Glob>| match m {
            Match::Ignore(_) => ignored = true,
            Match::Whitelist(_) => ignored = false,
            Match::None => {}
        };
        apply(self.global.matched(path, is_dir));
        apply(self.exclude.matched(path, is_dir));
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return false;
        };
        let mut dir = self.root.clone();
        let mut dirs = vec![dir.clone()];
        let components: Vec<_> = relative.components().collect();
        for component in components.iter().take(components.len().saturating_sub(1)) {
            dir.push(component);
            dirs.push(dir.clone());
        }
        for dir in dirs {
            if let Some(matcher) = self.matcher_for(&dir) {
                apply(matcher.matched(path, is_dir));
            }
        }
        ignored
    }
}

struct RoutedWorkspace {
    target: WatchTarget,
    worktree: PathBuf,
    dirs: Option<GitDirs>,
    ignore: IgnoreRules,
}

/// Maps a changed path to the workspaces whose git facts it can move.
///
/// Kept apart from the notify plumbing so the rules can be tested with plain
/// paths.
#[derive(Default)]
pub struct Router {
    workspaces: HashMap<String, RoutedWorkspace>,
}

/// Whether a path under a worktree's private git dir is part of the state
/// `git status` and ahead/behind read: `HEAD`, `index`, and the markers of a
/// merge, cherry-pick, revert or rebase in progress.
///
/// An allowlist on purpose. The daemon's own reads write scratch files there
/// (`archductor-read-index-*`, a throwaway index copy that keeps `git diff`
/// off the live index), and counting those would make every refresh schedule
/// the next one.
fn is_worktree_state(relative: &Path) -> bool {
    let mut components = relative.components();
    let Some(Component::Normal(first)) = components.next() else {
        return false;
    };
    let Some(first) = first.to_str() else {
        return false;
    };
    if first.starts_with("rebase-") {
        return true;
    }
    components.next().is_none()
        && (first == "HEAD"
            || first == "index"
            || (first.ends_with("_HEAD") && first != "FETCH_HEAD"))
}

/// Lock files and other transient names git writes beside refs.
fn is_git_noise(relative: &Path) -> bool {
    let name = relative.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with(".lock")
}

impl Router {
    fn add(&mut self, target: WatchTarget) {
        let worktree = canonical(&target.worktree);
        let dirs = resolve_git_dirs(&worktree);
        let common = dirs
            .as_ref()
            .map(|d| d.common_dir.clone())
            .unwrap_or_else(|| worktree.join(".git"));
        let ignore = IgnoreRules::new(worktree.clone(), &common);
        self.workspaces.insert(
            target.workspace.clone(),
            RoutedWorkspace {
                target,
                worktree,
                dirs,
                ignore,
            },
        );
    }

    fn remove(&mut self, workspace: &str) -> Option<RoutedWorkspace> {
        self.workspaces.remove(workspace)
    }

    /// The workspaces a change at `path` affects.
    pub fn route(&mut self, path: &Path, out: &mut BTreeSet<String>) {
        let is_dir = path.is_dir();
        for (name, ws) in self.workspaces.iter_mut() {
            if let Some(dirs) = &ws.dirs {
                // The private git dir first: for the main checkout it is also
                // the common dir, and for a linked worktree it sits inside it.
                if let Ok(relative) = path.strip_prefix(&dirs.git_dir) {
                    if is_worktree_state(relative) {
                        out.insert(name.clone());
                        continue;
                    }
                }
                if let Ok(relative) = path.strip_prefix(&dirs.common_dir) {
                    if routes_shared_ref(relative, &ws.target) {
                        out.insert(name.clone());
                    }
                    continue;
                }
            }
            let Ok(relative) = path.strip_prefix(&ws.worktree) else {
                continue;
            };
            if relative.as_os_str().is_empty() {
                continue;
            }
            if relative.components().next() == Some(Component::Normal(".git".as_ref())) {
                // A linked worktree's `.git` file: never interesting. A main
                // checkout's `.git` dir is handled above.
                continue;
            }
            if relative.file_name() == Some(".gitignore".as_ref()) {
                // The rules moved. Forget every cached verdict, and count the
                // change itself: `.gitignore` is usually tracked.
                ws.ignore.clear();
                out.insert(name.clone());
                continue;
            }
            if !ws.ignore.is_ignored(path, is_dir) {
                out.insert(name.clone());
            }
        }
    }
}

/// Whether a change under the shared git dir moves this workspace's facts.
///
/// Its own branch moving (a commit from another worktree, a reset), its base
/// branch moving, or any remote-tracking ref moving (a fetch, which is what
/// changes ahead/behind). `packed-refs` can hold any of those.
fn routes_shared_ref(relative: &Path, target: &WatchTarget) -> bool {
    if relative == Path::new("packed-refs") {
        return true;
    }
    let Ok(under_refs) = relative.strip_prefix("refs") else {
        return false;
    };
    if is_git_noise(relative) {
        return false;
    }
    if under_refs.starts_with("remotes") {
        return true;
    }
    if let Ok(branch) = under_refs.strip_prefix("heads") {
        let branch = branch.to_string_lossy().replace('\\', "/");
        let base = target.base_ref.trim_start_matches("refs/heads/");
        return branch == target.branch || branch == base;
    }
    false
}

/// The filesystem watcher for every active workspace.
pub struct GitWorkspaceWatcher {
    router: Arc<Mutex<Router>>,
    watcher: notify::RecommendedWatcher,
    activity: Arc<GitActivity>,
    /// Paths handed to `watch`, per workspace, so they can be unwatched.
    watching: HashMap<String, Vec<PathBuf>>,
    /// How many workspaces share each common dir's refs watch.
    shared: HashMap<PathBuf, usize>,
    /// Directories created since the last reconcile that need their own
    /// watch on platforms without recursive watching.
    #[cfg(target_os = "linux")]
    new_dirs: Arc<Mutex<Vec<(String, PathBuf)>>>,
}

impl GitWorkspaceWatcher {
    /// Start a watcher that records into `activity`. Fails only when the
    /// platform has no watcher to give, in which case the caller keeps the
    /// periodic refresh for everything.
    pub fn start(activity: Arc<GitActivity>) -> notify::Result<Self> {
        let router = Arc::new(Mutex::new(Router::default()));
        let handler_router = Arc::clone(&router);
        let handler_activity = Arc::clone(&activity);
        #[cfg(target_os = "linux")]
        let new_dirs: Arc<Mutex<Vec<(String, PathBuf)>>> = Arc::default();
        #[cfg(target_os = "linux")]
        let handler_new_dirs = Arc::clone(&new_dirs);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // An error or a rescan flag (inotify queue overflow, FSEvents
            // dropping history) means writes were lost with no event for
            // them. Treat every watched workspace as moved rather than wait
            // out the safety net.
            let lost = match &event {
                Ok(event) => event.need_rescan(),
                Err(err) => {
                    debug!(error = %err, "git watch event error");
                    true
                }
            };
            if lost {
                let names: Vec<String> = handler_router
                    .lock()
                    .map(|router| router.workspaces.keys().cloned().collect())
                    .unwrap_or_default();
                let now = Instant::now();
                for name in names {
                    handler_activity.record(&name, now);
                }
            }
            let Ok(event) = event else {
                return;
            };
            if matches!(event.kind, notify::EventKind::Access(_)) {
                return;
            }
            let mut touched = BTreeSet::new();
            if let Ok(mut router) = handler_router.lock() {
                for path in &event.paths {
                    router.route(path, &mut touched);
                    #[cfg(target_os = "linux")]
                    if matches!(event.kind, notify::EventKind::Create(_)) && path.is_dir() {
                        for (name, ws) in router.workspaces.iter_mut() {
                            if path.starts_with(&ws.worktree) && !ws.ignore.is_ignored(path, true) {
                                if let Ok(mut dirs) = handler_new_dirs.lock() {
                                    dirs.push((name.clone(), path.clone()));
                                }
                            }
                        }
                    }
                }
            }
            let now = Instant::now();
            for workspace in touched {
                handler_activity.record(&workspace, now);
            }
        })?;
        Ok(Self {
            router,
            watcher,
            activity,
            watching: HashMap::new(),
            shared: HashMap::new(),
            #[cfg(target_os = "linux")]
            new_dirs,
        })
    }

    /// Bring the watch set in line with the active workspaces.
    pub fn reconcile(&mut self, targets: &[WatchTarget]) {
        let wanted: HashMap<&str, &WatchTarget> =
            targets.iter().map(|t| (t.workspace.as_str(), t)).collect();
        let stale: Vec<String> = {
            let router = self.router.lock().unwrap_or_else(|e| e.into_inner());
            router
                .workspaces
                .iter()
                .filter(|(name, ws)| wanted.get(name.as_str()) != Some(&&ws.target))
                .map(|(name, _)| name.clone())
                .collect()
        };
        for name in stale {
            self.unwatch(&name);
        }
        for target in targets {
            let known = self
                .router
                .lock()
                .map(|router| router.workspaces.contains_key(&target.workspace))
                .unwrap_or(true);
            if !known {
                self.watch(target.clone());
            }
        }
        #[cfg(target_os = "linux")]
        self.watch_new_dirs();
    }

    fn watch(&mut self, target: WatchTarget) {
        use notify::{RecursiveMode, Watcher};
        let name = target.workspace.clone();
        let worktree = canonical(&target.worktree);
        if !worktree.is_dir() {
            return;
        }
        let dirs = resolve_git_dirs(&worktree);
        if let Ok(mut router) = self.router.lock() {
            router.add(target);
        }
        let mut paths = Vec::new();
        let ok = match self.watch_worktree(&name, &worktree, &mut paths) {
            Ok(()) => true,
            Err(err) => {
                warn!(workspace = %name, error = %err, "git watch unavailable; falling back to periodic refresh");
                false
            }
        };
        if let Some(dirs) = dirs {
            if dirs.git_dir != dirs.common_dir
                && self
                    .watcher
                    .watch(&dirs.git_dir, RecursiveMode::NonRecursive)
                    .is_ok()
            {
                paths.push(dirs.git_dir.clone());
            }
            let count = self.shared.entry(dirs.common_dir.clone()).or_insert(0);
            if *count == 0 {
                // Refs only: the shared dir also holds `objects/`, which every
                // commit and fetch churns.
                let refs = dirs.common_dir.join("refs");
                let _ = self.watcher.watch(&refs, RecursiveMode::Recursive);
                let _ = self
                    .watcher
                    .watch(&dirs.common_dir, RecursiveMode::NonRecursive);
            }
            *count += 1;
        }
        self.watching.insert(name.clone(), paths);
        self.activity.set_watched(&name, ok);
    }

    #[cfg(not(target_os = "linux"))]
    fn watch_worktree(
        &mut self,
        _name: &str,
        worktree: &Path,
        paths: &mut Vec<PathBuf>,
    ) -> notify::Result<()> {
        use notify::{RecursiveMode, Watcher};
        // FSEvents and ReadDirectoryChangesW watch a whole tree with one
        // handle; ignored paths are filtered as events arrive.
        self.watcher.watch(worktree, RecursiveMode::Recursive)?;
        paths.push(worktree.to_path_buf());
        Ok(())
    }

    /// inotify has no recursive watch: one watch per directory, and a
    /// recursive helper would also watch every ignored directory —
    /// `node_modules` alone can exhaust the per-user limit. Walk only the
    /// directories `.gitignore` keeps.
    #[cfg(target_os = "linux")]
    fn watch_worktree(
        &mut self,
        name: &str,
        worktree: &Path,
        paths: &mut Vec<PathBuf>,
    ) -> notify::Result<()> {
        use notify::{RecursiveMode, Watcher};
        let dirs = walk_kept_dirs(worktree, LINUX_DIR_WATCH_CAP).ok_or_else(|| {
            notify::Error::generic(&format!(
                "more than {LINUX_DIR_WATCH_CAP} directories in {name}"
            ))
        })?;
        for dir in dirs {
            if let Err(err) = self.watcher.watch(&dir, RecursiveMode::NonRecursive) {
                for path in paths.drain(..) {
                    let _ = self.watcher.unwatch(&path);
                }
                return Err(err);
            }
            paths.push(dir);
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn watch_new_dirs(&mut self) {
        use notify::{RecursiveMode, Watcher};
        let created: Vec<(String, PathBuf)> = self
            .new_dirs
            .lock()
            .map(|mut dirs| std::mem::take(&mut *dirs))
            .unwrap_or_default();
        let now = Instant::now();
        for (name, dir) in created {
            let Some(paths) = self.watching.get_mut(&name) else {
                continue;
            };
            let budget = LINUX_DIR_WATCH_CAP.saturating_sub(paths.len());
            for sub in walk_kept_dirs(&dir, budget).unwrap_or_default() {
                if self
                    .watcher
                    .watch(&sub, RecursiveMode::NonRecursive)
                    .is_ok()
                {
                    paths.push(sub);
                }
            }
            // Files written into the new directory before its watch existed
            // produced no event. Re-derive once now that it is watched.
            self.activity.record(&name, now);
        }
    }

    fn unwatch(&mut self, name: &str) {
        use notify::Watcher;
        if let Some(paths) = self.watching.remove(name) {
            for path in paths {
                let _ = self.watcher.unwatch(&path);
            }
        }
        let removed = self.router.lock().ok().and_then(|mut r| r.remove(name));
        if let Some(dirs) = removed.and_then(|ws| ws.dirs) {
            if let Some(count) = self.shared.get_mut(&dirs.common_dir) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.shared.remove(&dirs.common_dir);
                    let _ = self.watcher.unwatch(&dirs.common_dir.join("refs"));
                    let _ = self.watcher.unwatch(&dirs.common_dir);
                }
            }
        }
        self.activity.set_watched(name, false);
    }
}

/// Every directory under `root` that `.gitignore` does not exclude, or `None`
/// past `cap`.
#[cfg(target_os = "linux")]
fn walk_kept_dirs(root: &Path, cap: usize) -> Option<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        // Only the worktree's own ignore files, as git reads them: a
        // `.gitignore` above the worktree must not prune real directories.
        .parents(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build();
    for entry in walker.flatten() {
        if entry.file_type().is_some_and(|t| t.is_dir()) {
            if dirs.len() >= cap {
                return None;
            }
            dirs.push(entry.into_path());
        }
    }
    Some(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(cwd: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(status.status.success(), "git {args:?}: {status:?}");
    }

    /// A repository with one commit and a linked worktree on `feature`.
    fn repo_with_worktree(root: &Path) -> (PathBuf, PathBuf) {
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "--initial-branch", "main"]);
        std::fs::write(repo.join(".gitignore"), "target/\n*.log\n").unwrap();
        std::fs::write(repo.join("README.md"), "hi\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "seed"]);
        let worktree = root.join("ws");
        git(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feature",
                worktree.to_str().unwrap(),
            ],
        );
        (canonical(&repo), canonical(&worktree))
    }

    fn router_for(worktree: &Path) -> Router {
        let mut router = Router::default();
        router.add(WatchTarget {
            workspace: "ws".to_owned(),
            worktree: worktree.to_path_buf(),
            branch: "feature".to_owned(),
            base_ref: "main".to_owned(),
        });
        router
    }

    fn routed(router: &mut Router, path: &Path) -> bool {
        let mut out = BTreeSet::new();
        router.route(path, &mut out);
        out.contains("ws")
    }

    #[test]
    fn a_tracked_or_new_file_in_the_worktree_routes_to_its_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let (_, worktree) = repo_with_worktree(temp.path());
        let mut router = router_for(&worktree);
        std::fs::create_dir_all(worktree.join("src")).unwrap();

        assert!(routed(&mut router, &worktree.join("README.md")));
        assert!(routed(&mut router, &worktree.join("src/new.rs")));
    }

    #[test]
    fn gitignored_build_output_is_dropped() {
        let temp = tempfile::tempdir().unwrap();
        let (_, worktree) = repo_with_worktree(temp.path());
        let mut router = router_for(&worktree);
        std::fs::create_dir_all(worktree.join("target/debug/deps")).unwrap();

        assert!(!routed(
            &mut router,
            &worktree.join("target/debug/deps/a.o")
        ));
        assert!(!routed(&mut router, &worktree.join("target")));
        assert!(!routed(&mut router, &worktree.join("build.log")));
    }

    #[test]
    fn a_nested_gitignore_and_its_negation_are_honoured() {
        let temp = tempfile::tempdir().unwrap();
        let (_, worktree) = repo_with_worktree(temp.path());
        std::fs::create_dir_all(worktree.join("pkg")).unwrap();
        std::fs::write(worktree.join("pkg/.gitignore"), "gen/\n!keep.log\n").unwrap();
        std::fs::create_dir_all(worktree.join("pkg/gen")).unwrap();
        let mut router = router_for(&worktree);

        assert!(!routed(&mut router, &worktree.join("pkg/gen/out.rs")));
        assert!(routed(&mut router, &worktree.join("pkg/keep.log")));
        assert!(!routed(&mut router, &worktree.join("pkg/other.log")));
    }

    #[test]
    fn editing_a_gitignore_counts_and_resets_the_cached_rules() {
        let temp = tempfile::tempdir().unwrap();
        let (_, worktree) = repo_with_worktree(temp.path());
        std::fs::create_dir_all(worktree.join("dist")).unwrap();
        let mut router = router_for(&worktree);
        assert!(routed(&mut router, &worktree.join("dist/app.js")));

        std::fs::write(worktree.join(".gitignore"), "target/\n*.log\ndist/\n").unwrap();
        assert!(routed(&mut router, &worktree.join(".gitignore")));

        assert!(!routed(&mut router, &worktree.join("dist/app.js")));
    }

    #[test]
    fn the_worktree_private_git_dir_routes_head_and_index_but_not_locks() {
        let temp = tempfile::tempdir().unwrap();
        let (repo, worktree) = repo_with_worktree(temp.path());
        let mut router = router_for(&worktree);
        let private = repo.join(".git/worktrees/ws");

        assert!(routed(&mut router, &private.join("HEAD")));
        assert!(routed(&mut router, &private.join("index")));
        assert!(!routed(&mut router, &private.join("index.lock")));
        assert!(!routed(&mut router, &private.join("logs/HEAD")));
        assert!(routed(&mut router, &private.join("MERGE_HEAD")));
        assert!(routed(&mut router, &private.join("rebase-merge/done")));
        // The daemon's own throwaway index copy: counting it would make each
        // refresh schedule the next.
        assert!(!routed(
            &mut router,
            &private.join("archductor-read-index-1-2-3")
        ));
        assert!(!routed(&mut router, &private.join("FETCH_HEAD")));
    }

    #[test]
    fn shared_refs_route_by_branch_base_and_remote() {
        let temp = tempfile::tempdir().unwrap();
        let (repo, worktree) = repo_with_worktree(temp.path());
        let mut router = router_for(&worktree);
        let common = repo.join(".git");

        assert!(routed(&mut router, &common.join("refs/heads/feature")));
        assert!(routed(&mut router, &common.join("refs/heads/main")));
        assert!(routed(
            &mut router,
            &common.join("refs/remotes/origin/feature")
        ));
        assert!(routed(&mut router, &common.join("packed-refs")));
        assert!(!routed(
            &mut router,
            &common.join("refs/heads/someone-else")
        ));
        assert!(!routed(&mut router, &common.join("objects/ab/cdef")));
        // The main checkout's own index is not this workspace's.
        assert!(!routed(&mut router, &common.join("index")));
        // Nor is a sibling worktree's private dir.
        assert!(!routed(&mut router, &common.join("worktrees/other/index")));
    }

    #[test]
    fn a_burst_settles_after_quiet_or_after_the_max_wait() {
        let activity = GitActivity::default();
        let start = Instant::now();
        activity.record("ws", start);

        assert!(activity
            .take_settled(start + Duration::from_millis(100))
            .is_empty());
        assert_eq!(
            activity.take_settled(start + SETTLE_QUIET),
            vec!["ws".to_owned()]
        );
        assert!(activity.take_settled(start + SETTLE_QUIET * 2).is_empty());

        // A steady stream never goes quiet, but still settles at the cap.
        let mut now = start;
        activity.record("ws", now);
        while now < start + SETTLE_MAX_WAIT {
            now += Duration::from_millis(100);
            activity.record("ws", now);
            if now < start + SETTLE_MAX_WAIT {
                assert!(activity.take_settled(now).is_empty());
            }
        }
        assert_eq!(activity.take_settled(now), vec!["ws".to_owned()]);
    }

    #[test]
    fn viewed_expires_and_forget_clears_it() {
        let activity = GitActivity::default();
        let now = Instant::now();
        activity.note_viewed("ws", now);
        assert!(activity.is_viewed("ws", now + Duration::from_secs(1)));
        assert!(!activity.is_viewed("ws", now + VIEWED_WINDOW));
        activity.forget("ws");
        assert!(!activity.is_viewed("ws", now));
    }

    #[test]
    fn the_live_watcher_reports_a_write_and_ignores_build_output() {
        let temp = tempfile::tempdir().unwrap();
        let (_, worktree) = repo_with_worktree(temp.path());
        std::fs::create_dir_all(worktree.join("target")).unwrap();
        let activity = Arc::new(GitActivity::default());
        let mut watcher = GitWorkspaceWatcher::start(Arc::clone(&activity)).unwrap();
        watcher.reconcile(&[WatchTarget {
            workspace: "ws".to_owned(),
            worktree: worktree.clone(),
            branch: "feature".to_owned(),
            base_ref: "main".to_owned(),
        }]);
        assert!(activity.is_watched("ws"));
        // FSEvents can replay a little history from just before the stream
        // started; let it drain.
        std::thread::sleep(Duration::from_millis(600));
        activity.take_settled(Instant::now() + SETTLE_MAX_WAIT);

        for i in 0..50 {
            std::fs::write(worktree.join(format!("target/o{i}.o")), "bin").unwrap();
        }
        std::thread::sleep(Duration::from_millis(800));
        assert!(
            activity
                .take_settled(Instant::now() + SETTLE_MAX_WAIT)
                .is_empty(),
            "ignored build output woke the refresher"
        );

        std::fs::write(worktree.join("notes.md"), "hello\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = false;
        while Instant::now() < deadline {
            if !activity
                .take_settled(Instant::now() + SETTLE_MAX_WAIT)
                .is_empty()
            {
                seen = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(seen, "a write in the worktree was not reported");

        watcher.reconcile(&[]);
        assert!(!activity.is_watched("ws"));
    }
}
