//! Which commit a new workspace branches from.
//!
//! A new workspace should start from the remote's latest base branch, not from
//! whatever the local clone last saw. Local `main` in a long-lived checkout is
//! routinely months behind, and nothing else in Archductor moves it, so
//! branching from it starts an agent on stale code without anyone noticing.
//!
//! Resolution fetches just the base branch from the remote (bounded by a
//! timeout), then picks the remote-tracking ref. It never moves or rewrites a
//! local branch. When the fetch fails it falls back to the last-fetched
//! remote-tracking ref, and the caller gets a warning to show the user rather
//! than a silent stale base.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Long enough for a slow network, short enough that an unreachable remote
/// does not stall workspace creation. Overridable for tests and slow links
/// with `ARCHDUCTOR_BASE_FETCH_TIMEOUT_SECS`.
const DEFAULT_BASE_FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// Timeline event kind recorded when a workspace was created from a base that
/// could not be refreshed from the remote.
pub const BASE_FALLBACK_EVENT: &str = "workspace.base_fallback";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedBase {
    pub base_ref: String,
    /// Set when the base could not be refreshed from the remote; the base may
    /// be behind. Meant for the user, as written.
    pub warning: Option<String>,
    /// The remote answered and no longer has the branch. A copy fetched
    /// earlier may still be here, and `base_ref` may name it.
    pub missing_on_remote: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BaseFetch {
    Fetched,
    /// The remote answered and does not have the branch.
    MissingOnRemote,
    /// The remote could not be reached (offline, auth, timeout).
    Failed(String),
}

pub(crate) fn base_fetch_timeout() -> Duration {
    std::env::var("ARCHDUCTOR_BASE_FETCH_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_BASE_FETCH_TIMEOUT)
}

/// Resolve the start point for a new workspace.
///
/// - `requested` is the base the caller asked for (`--base`, the desktop
///   field, a duplicate's source branch); `None` or blank means the default.
/// - `default_branch` is the configured workspace base branch, or the
///   repository's default branch.
///
/// Rules, applied after a scoped fetch of the branch:
/// - `refs/...` refs, tags and commit ids are taken as given (PR heads are
///   fetched by their caller).
/// - No requested base, a remote-qualified one (`origin/main`), or the default
///   branch by name (`main`) resolves to `<remote>/<branch>`: a workspace
///   starts from the remote's latest default branch whatever state local
///   `main` is in — stale, or ahead with commits the remote lacks.
/// - Another requested bare branch (`release`) resolves to
///   `<remote>/<branch>` when there is no local branch of that name or the
///   remote one already contains it. A local non-default branch with commits
///   the remote lacks is the user's own work, asked for by name, and is used
///   as given.
/// - Without a reachable remote ref the requested name is used as given.
pub(crate) fn resolve_create_base(
    root_path: &Path,
    remote_name: &str,
    requested: Option<&str>,
    default_branch: &str,
    remote_available: bool,
    timeout: Duration,
) -> ResolvedBase {
    let requested = requested.map(str::trim).filter(|base| !base.is_empty());
    let base = requested.unwrap_or_else(|| default_branch.trim());
    let as_given = || ResolvedBase {
        base_ref: base.to_owned(),
        warning: None,
        missing_on_remote: false,
    };
    if !remote_available || base.starts_with("refs/") || base.is_empty() {
        return as_given();
    }

    let remote_prefix = format!("{remote_name}/");
    let (branch, qualified) = match base.strip_prefix(&remote_prefix) {
        Some(branch) => (branch, true),
        None => (base, false),
    };
    let default_bare = default_branch
        .trim()
        .strip_prefix(&remote_prefix)
        .unwrap_or(default_branch.trim());
    let is_default = branch == default_bare;
    let implicit = requested.is_none();
    // Not a branch name git would accept (`HEAD~3`, `@{-1}`, …): nothing to fetch.
    if !is_fetchable_branch_name(root_path, branch) {
        return as_given();
    }

    let remote_ref = format!("{remote_name}/{branch}");
    let tracking_ref = format!("refs/remotes/{remote_name}/{branch}");
    let local_branch_ref = format!("refs/heads/{branch}");
    // A tag or commit id that is no branch here or on the last-fetched
    // remote: it names a fixed commit, so there is nothing to refresh.
    if !qualified
        && !is_default
        && !ref_exists(root_path, &local_branch_ref)
        && !ref_exists(root_path, &tracking_ref)
        && ref_exists(root_path, base)
    {
        return as_given();
    }

    let fetch = fetch_base_branch(root_path, remote_name, branch, timeout);
    let remote_known = fetch != BaseFetch::MissingOnRemote && ref_exists(root_path, &tracking_ref);

    let use_remote = remote_known
        && (qualified
            || implicit
            || is_default
            || !ref_exists(root_path, &local_branch_ref)
            || local_contained_in(root_path, &local_branch_ref, &tracking_ref));
    let chosen = if use_remote {
        remote_ref.clone()
    } else {
        base.to_owned()
    };

    let warning = match &fetch {
        BaseFetch::Fetched => None,
        BaseFetch::MissingOnRemote if qualified || is_default => Some(format!(
            "{remote_name} has no branch {branch}; created from {chosen}, which may be stale."
        )),
        BaseFetch::MissingOnRemote => None,
        BaseFetch::Failed(reason) if use_remote => Some(format!(
            "Could not fetch {branch} from {remote_name} ({reason}); created from the \
             last-fetched {remote_ref}{}, which may be behind.",
            short_commit(root_path, &tracking_ref)
                .map(|sha| format!(" at {sha}"))
                .unwrap_or_default()
        )),
        BaseFetch::Failed(reason) if remote_known => Some(format!(
            "Could not fetch {branch} from {remote_name} ({reason}); created from local \
             {chosen}, which has commits the last-fetched {remote_ref} lacks."
        )),
        BaseFetch::Failed(reason) => Some(format!(
            "Could not fetch {branch} from {remote_name} ({reason}) and there is no \
             earlier copy of {remote_ref}; created from local {chosen}, which may be stale."
        )),
    };

    ResolvedBase {
        base_ref: chosen,
        warning,
        missing_on_remote: fetch == BaseFetch::MissingOnRemote,
    }
}

fn is_fetchable_branch_name(root_path: &Path, branch: &str) -> bool {
    !branch.starts_with('-')
        && Command::new("git")
            .arg("-C")
            .arg(root_path)
            .args(["check-ref-format", "--branch", branch])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        // `check-ref-format --branch` accepts `@{-1}`-style shorthands; a
        // real branch name has no `@{`.
        && !branch.contains("@{")
}

/// Fetch one branch into its remote-tracking ref. Scoped (one refspec, no
/// tags) so it is quick, non-interactive so it cannot hang on a credential
/// prompt, and killed after `timeout`. Only `refs/remotes/...` is written.
fn fetch_base_branch(
    root_path: &Path,
    remote_name: &str,
    branch: &str,
    timeout: Duration,
) -> BaseFetch {
    let refspec = format!("+refs/heads/{branch}:refs/remotes/{remote_name}/{branch}");
    let child = Command::new("git")
        .arg("-C")
        .arg(root_path)
        .args([
            "-c",
            "credential.interactive=false",
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            remote_name,
            refspec.as_str(),
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => return BaseFetch::Failed(format!("could not run git: {err}")),
    };

    // Drain stderr on its own thread so a chatty failure cannot block the
    // child on a full pipe while we wait for it.
    let mut stderr_pipe = child.stderr.take();
    let stderr_reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break None,
        }
    };
    let Some(status) = status else {
        // The reader may still hold a pipe a grandchild (ssh) keeps open;
        // do not wait on it.
        return BaseFetch::Failed(format!("timed out after {}s", timeout.as_secs()));
    };
    let stderr = stderr_reader.join().unwrap_or_default();
    if status.success() {
        return BaseFetch::Fetched;
    }
    if stderr.contains("couldn't find remote ref") {
        return BaseFetch::MissingOnRemote;
    }
    BaseFetch::Failed(first_error_line(&stderr))
}

fn first_error_line(stderr: &str) -> String {
    stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            let line = line.strip_prefix("fatal: ").unwrap_or(line);
            line.chars().take(160).collect::<String>()
        })
        .unwrap_or_else(|| "git fetch failed".to_owned())
}

fn ref_exists(root_path: &Path, full_ref: &str) -> bool {
    git_quiet(
        root_path,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{full_ref}^{{commit}}"),
        ],
    )
}

/// True when `remote_ref` has every commit `local_ref` has (equal or ahead):
/// nothing local would be lost by starting from the remote.
fn local_contained_in(root_path: &Path, local_ref: &str, remote_ref: &str) -> bool {
    git_quiet(
        root_path,
        &["merge-base", "--is-ancestor", local_ref, remote_ref],
    )
}

fn rev_parse(root_path: &Path, rev: &str) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root_path)
        .args([
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|sha| !sha.is_empty())
}

fn short_commit(root_path: &Path, rev: &str) -> Option<String> {
    rev_parse(root_path, rev).map(|sha| sha.chars().take(7).collect())
}

fn git_quiet(root_path: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root_path)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git(cwd: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(cwd)
            .args([
                "-c",
                "user.name=Archductor",
                "-c",
                "user.email=archductor@example.test",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?} failed: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// A clone of a bare remote whose `main` then moved on.
    fn stale_clone(temp: &Path) -> (std::path::PathBuf, String, String) {
        let seed = temp.join("seed");
        fs::create_dir(&seed).unwrap();
        git(&seed, &["init", "-q", "--initial-branch", "main"]);
        fs::write(seed.join("a"), "a\n").unwrap();
        git(&seed, &["add", "a"]);
        git(&seed, &["commit", "-q", "-m", "a"]);
        git(
            temp,
            &[
                "init",
                "-q",
                "--bare",
                "--initial-branch",
                "main",
                "origin.git",
            ],
        );
        let remote = temp.join("origin.git");
        git(&seed, &["push", "-q", remote.to_str().unwrap(), "main"]);
        git(temp, &["clone", "-q", remote.to_str().unwrap(), "clone"]);
        let clone = temp.join("clone");
        let stale = git(&clone, &["rev-parse", "main"]);
        fs::write(seed.join("b"), "b\n").unwrap();
        git(&seed, &["add", "b"]);
        git(&seed, &["commit", "-q", "-m", "b"]);
        git(&seed, &["push", "-q", remote.to_str().unwrap(), "main"]);
        let fresh = git(&seed, &["rev-parse", "main"]);
        (clone, stale, fresh)
    }

    #[test]
    fn bare_default_resolves_to_freshly_fetched_remote_ref() {
        let temp = tempfile::tempdir().unwrap();
        let (clone, stale, fresh) = stale_clone(temp.path());

        let resolved = resolve_create_base(
            &clone,
            "origin",
            Some("main"),
            "main",
            true,
            Duration::from_secs(20),
        );

        assert_eq!(resolved.base_ref, "origin/main");
        assert_eq!(resolved.warning, None);
        assert_eq!(git(&clone, &["rev-parse", "origin/main"]), fresh);
        assert_eq!(git(&clone, &["rev-parse", "refs/heads/main"]), stale);
    }

    #[test]
    fn fetch_timeout_falls_back_to_last_fetched_remote_ref_with_warning() {
        let temp = tempfile::tempdir().unwrap();
        let (clone, stale, _fresh) = stale_clone(temp.path());
        // A remote that never answers: upload-pack hangs.
        git(
            &clone,
            &[
                "config",
                "remote.origin.uploadpack",
                "sleep 30; git-upload-pack",
            ],
        );

        let started = Instant::now();
        let resolved =
            resolve_create_base(&clone, "origin", None, "main", true, Duration::from_secs(1));

        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(resolved.base_ref, "origin/main");
        assert_eq!(git(&clone, &["rev-parse", "origin/main"]), stale);
        let warning = resolved.warning.unwrap();
        assert!(
            warning.starts_with("Could not fetch main from origin (timed out after 1s)"),
            "{warning}"
        );
    }

    #[test]
    fn refs_and_non_branch_bases_are_taken_as_given_without_fetching() {
        let temp = tempfile::tempdir().unwrap();
        let (clone, stale, _fresh) = stale_clone(temp.path());
        // Any fetch would fail loudly; none should be attempted.
        git(
            &clone,
            &["remote", "set-url", "origin", "/nonexistent/remote.git"],
        );

        for base in ["refs/archductor/pull-requests/7", &stale, "HEAD~0"] {
            let resolved = resolve_create_base(
                &clone,
                "origin",
                Some(base),
                "main",
                true,
                Duration::from_secs(5),
            );
            assert_eq!(
                resolved,
                ResolvedBase {
                    base_ref: base.to_owned(),
                    warning: None,
                    missing_on_remote: false,
                }
            );
        }
    }

    #[test]
    fn no_remote_uses_the_requested_base() {
        let temp = tempfile::tempdir().unwrap();
        let (clone, _stale, _fresh) = stale_clone(temp.path());

        let resolved = resolve_create_base(
            &clone,
            "origin",
            None,
            "main",
            false,
            Duration::from_secs(5),
        );

        assert_eq!(
            resolved,
            ResolvedBase {
                base_ref: "main".to_owned(),
                warning: None,
                missing_on_remote: false,
            }
        );
    }
}
