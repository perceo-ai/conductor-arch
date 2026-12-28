//! Which GitHub repository a git remote is, as `owner/name`.
//!
//! The address alone does not always say. A remote cloned through an
//! `~/.ssh/config` nickname (`git@github-work:ada/engine.git`) names a host
//! only `ssh` on this machine can look up. That is why the service answers
//! this rather than each client.
//!
//! `ssh` can be slow to say: a `Match exec` line in the person's settings
//! runs a command of theirs. So nothing that answers a client waits for it.
//! [`HostNames::repository`] says what is known now, and
//! [`HostNames::look_up`] finds out the rest on a thread of its own.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::timed_output::{output_until, Ended};

/// How long `ssh` may take to read its configuration. Nobody waits for it, so
/// this leaves room for a busy computer.
const LOOKUP_TIME: Duration = Duration::from_secs(10);
/// How long an answer stands, also when it was none. `~/.ssh/config`
/// changing ends it sooner; a change in a file that one includes does not.
const ANSWER_STANDS: Duration = Duration::from_secs(60 * 60);

/// The hosts of this machine's remotes.
pub(crate) static HOST_NAMES: LazyLock<HostNames> =
    LazyLock::new(|| HostNames::new(|host| host_name(host, None)));

/// A remote address in parts.
struct Remote<'a> {
    host: &'a str,
    path: &'a str,
    over_ssh: bool,
}

/// `owner/name` when `remote_url` itself says it is on GitHub.
#[must_use]
pub fn parse(remote_url: &str) -> Option<String> {
    let remote = split(remote_url)?;
    is_github(remote.host).then(|| slug(remote.path))?
}

/// `ssh.github.com` is GitHub's `ssh` over the port for `https`.
fn is_github(host: &str) -> bool {
    ["github.com", "www.github.com", "ssh.github.com"]
        .iter()
        .any(|known| host.eq_ignore_ascii_case(known))
}

fn split(remote_url: &str) -> Option<Remote<'_>> {
    let url = remote_url.trim();
    let (host, path, over_ssh) = match url.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_once('/')?;
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            // A port is how to reach the host, not part of its name.
            let host = host.split_once(':').map_or(host, |(host, _)| host);
            let scheme = scheme.to_ascii_lowercase();
            (host, path, matches!(scheme.as_str(), "ssh" | "git+ssh"))
        }
        // `git@host:owner/name`. There is no port here: digits after the
        // colon are the owner.
        None => {
            let (authority, path) = url.split_once(':')?;
            // As git reads it, a slash before the colon makes it a folder.
            if authority.contains('/') {
                return None;
            }
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            (host, path, true)
        }
    };
    is_host(host).then_some(Remote {
        host,
        path,
        over_ssh,
    })
}

/// Whether `host` can be one. It is handed to `ssh`, whose settings may pass
/// it on to a shell, and one starting with `-` would be read as an option.
fn is_host(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn slug(path: &str) -> Option<String> {
    let mut parts = path.trim_matches('/').split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    // A longer path is a page on GitHub, or a folder on some other server.
    if parts.next().is_some() {
        return None;
    }
    let name = name.strip_suffix(".git").unwrap_or(name);
    // It goes into addresses, so only what GitHub allows in a name.
    let allowed = |part: &str| {
        !matches!(part, "" | "." | "..")
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (allowed(owner) && allowed(name)).then(|| format!("{owner}/{name}"))
}

type Lookup = dyn Fn(&str) -> Option<String> + Send + Sync;

/// What hosts are really called, as far as `ssh` has said.
pub(crate) struct HostNames {
    known: Arc<Mutex<Known>>,
    lookup: Arc<Lookup>,
}

#[derive(Default)]
struct Known {
    answers: HashMap<String, Answer>,
    /// Hosts to ask about.
    wanted: Vec<String>,
    /// Whether a thread is asking.
    asking: bool,
}

struct Answer {
    /// When the person's `ssh` settings last changed, before asking.
    config: Option<SystemTime>,
    at: Instant,
    host_name: Option<String>,
}

impl HostNames {
    fn new(lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self {
            known: Arc::default(),
            lookup: Arc::new(lookup),
        }
    }

    /// `owner/name` when `remote_url` is on GitHub, as far as is known.
    /// Never waits: a host not asked about yet is noted for
    /// [`Self::look_up`], and one whose answer is old keeps it until then.
    pub(crate) fn repository(&self, remote_url: &str) -> Option<String> {
        let remote = split(remote_url)?;
        if is_github(remote.host) {
            return slug(remote.path);
        }
        if !remote.over_ssh {
            return None;
        }
        // Not the path of a GitHub repository: no need to ask.
        let slug = slug(remote.path)?;
        let config = config_changed_at();
        let mut known = lock(&self.known);
        let answer = known.answers.get(remote.host);
        let on_github = answer
            .and_then(|answer| answer.host_name.as_deref())
            .is_some_and(is_github);
        let stands = answer
            .is_some_and(|answer| answer.config == config && answer.at.elapsed() < ANSWER_STANDS);
        if !stands && !known.wanted.iter().any(|host| host == remote.host) {
            known.wanted.push(remote.host.to_owned());
        }
        drop(known);
        on_github.then_some(slug)
    }

    /// Ask about the hosts noted, on a thread of its own, unless one is at
    /// it already. `changed` is called each time that makes a difference to
    /// what [`Self::repository`] says.
    pub(crate) fn look_up(&self, changed: impl Fn() + Send + 'static) {
        {
            let mut known = lock(&self.known);
            if known.asking || known.wanted.is_empty() {
                return;
            }
            known.asking = true;
        }
        let (known, lookup) = (Arc::clone(&self.known), Arc::clone(&self.lookup));
        let asking = std::thread::Builder::new()
            .name("ssh-host-names".to_owned())
            .spawn(move || ask(&known, &*lookup, &changed));
        if asking.is_err() {
            lock(&self.known).asking = false;
        }
    }
}

/// Ask until no host is wanted, calling `changed` after each one that moved
/// to or from GitHub.
fn ask(known: &Mutex<Known>, lookup: &Lookup, changed: &dyn Fn()) {
    loop {
        let host = {
            let mut known = lock(known);
            let Some(host) = known.wanted.first().cloned() else {
                known.asking = false;
                return;
            };
            host
        };
        let config = config_changed_at();
        // The lock is not held here: this is the slow part.
        let found = lookup(&host);
        let moved = {
            let mut known = lock(known);
            // Only now, so that a list read meanwhile does not ask again.
            known.wanted.retain(|wanted| *wanted != host);
            let before = known
                .answers
                .remove(&host)
                .and_then(|answer| answer.host_name);
            let was_github = before.as_deref().is_some_and(is_github);
            // No answer this time is no reason to forget the last one.
            let host_name = found.or(before);
            let is_github = host_name.as_deref().is_some_and(is_github);
            known.answers.insert(
                host,
                Answer {
                    config,
                    at: Instant::now(),
                    host_name,
                },
            );
            was_github != is_github
        };
        if moved {
            changed();
        }
    }
}

fn lock(known: &Mutex<Known>) -> MutexGuard<'_, Known> {
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

/// When the person's `ssh` settings last changed.
fn config_changed_at() -> Option<SystemTime> {
    let config = crate::platform::home_dir()?.join(".ssh").join("config");
    std::fs::metadata(config).ok()?.modified().ok()
}

/// The real name of `host`, from `ssh -G`, which prints the settings it
/// would connect with and does not connect. `config` stands in for the
/// person's own configuration.
fn host_name(host: &str, config: Option<&Path>) -> Option<String> {
    let mut command = Command::new("ssh");
    if let Some(config) = config {
        command.arg("-F").arg(config);
    }
    command.args(["-G", host]);
    let ended = output_until(
        &mut command,
        &std::env::temp_dir(),
        Instant::now() + LOOKUP_TIME,
        &AtomicBool::new(false),
    )
    .ok()?;
    let Ended::Exited { status, stdout, .. } = ended else {
        return None;
    };
    if !status.success() {
        return None;
    }
    String::from_utf8_lossy(&stdout)
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))
        .map(|name| name.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn an_address_on_github_names_its_repository() {
        for address in [
            "git@github.com:ada/engine.git\n",
            "https://github.com/ada/engine",
            "https://token@GitHub.com:443/ada/engine.git/",
            "ssh://git@github.com:22/ada/engine.git",
            "ssh://git@ssh.github.com:443/ada/engine.git",
        ] {
            assert_eq!(parse(address).as_deref(), Some("ada/engine"), "{address}");
        }
        assert_eq!(
            parse("git@github.com:1234/engine.git").as_deref(),
            Some("1234/engine")
        );
    }

    #[test]
    fn anything_else_names_none() {
        for address in [
            "https://gitlab.com/ada/engine",
            "https://example.com/github.com/ada/engine",
            "https://github.com.example.com/ada/engine",
            "https://github.com/ada",
            "https://github.com/ada/engine/tree",
            "https://github.com/../engine",
            "git@github.com:ada/engine?x=1",
            "/srv/git/github.com:ada/engine",
            "",
        ] {
            assert_eq!(parse(address), None, "{address}");
        }
    }

    /// Ask about what is noted and wait until that is done. Whether it made
    /// a difference.
    fn look_up_now(names: &HostNames) -> bool {
        let changed = Arc::new(AtomicBool::new(false));
        let said = Arc::clone(&changed);
        names.look_up(move || said.store(true, Ordering::SeqCst));
        let deadline = Instant::now() + Duration::from_secs(20);
        // The thread lets go of its copy after `changed` was called.
        while Arc::strong_count(&changed) > 1 {
            assert!(Instant::now() < deadline, "the lookup never ended");
            std::thread::sleep(Duration::from_millis(1));
        }
        changed.load(Ordering::SeqCst)
    }

    #[test]
    fn a_nickname_is_followed_to_its_host() {
        let names = HostNames::new(|host| {
            Some(match host {
                "github-work" => "github.com".to_owned(),
                other => other.to_owned(),
            })
        });
        let (scp, url) = (
            "git@github-work:ada/engine.git",
            "ssh://git@github-work/ada/engine",
        );
        assert_eq!(names.repository(scp), None, "not known yet");
        assert_eq!(names.repository("git@gitlab.com:ada/engine.git"), None);
        assert!(look_up_now(&names));
        assert_eq!(names.repository(scp).as_deref(), Some("ada/engine"));
        assert_eq!(names.repository(url).as_deref(), Some("ada/engine"));
        assert_eq!(names.repository("git@gitlab.com:ada/engine.git"), None);
        // Everything is known now, so there is nothing to ask or announce.
        assert!(!look_up_now(&names));
    }

    #[test]
    fn a_lookup_that_hangs_holds_nothing_up_and_is_not_repeated() {
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let (started, starts) = mpsc::channel();
        let names = HostNames::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = started.send(());
            // Until the test lets go, then no answer, as when `ssh` is
            // stopped at the limit.
            let _ = held.lock().unwrap().recv();
            None
        });
        let remote = "git@github-work:ada/engine.git";
        assert_eq!(names.repository(remote), None);
        let (ended, ends) = mpsc::channel::<()>();
        names.look_up(move || ended.send(()).unwrap());
        starts.recv_timeout(Duration::from_secs(20)).unwrap();

        // It hangs now. Reading would hang too if it waited for it.
        for _ in 0..3 {
            assert_eq!(names.repository(remote), None);
            names.look_up(|| panic!("a second thread was started"));
        }
        assert_eq!(
            names.repository("git@github.com:ada/engine.git").as_deref(),
            Some("ada/engine")
        );

        drop(release);
        // The thread ends without a word: no answer is no difference.
        assert_eq!(
            ends.recv_timeout(Duration::from_secs(20)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        assert_eq!(names.repository(remote), None);
        assert!(!look_up_now(&names));
        assert_eq!(asked.load(Ordering::SeqCst), 1, "it was asked again");
    }

    #[test]
    fn a_lookup_that_fails_later_keeps_the_answer() {
        let asked = AtomicUsize::new(0);
        let names = HostNames::new(move |_| {
            (asked.fetch_add(1, Ordering::SeqCst) == 0).then(|| "github.com".to_owned())
        });
        let remote = "git@github-work:ada/engine.git";
        assert_eq!(names.repository(remote), None);
        assert!(look_up_now(&names));
        lock(&names.known).wanted.push("github-work".to_owned());
        assert!(!look_up_now(&names));
        assert_eq!(names.repository(remote).as_deref(), Some("ada/engine"));
    }

    #[test]
    fn only_ssh_addresses_that_need_it_are_looked_up() {
        let names = HostNames::new(|host| panic!("asked about {host}"));
        for address in [
            "https://github-work/ada/engine",
            "git@github.com:ada/engine.git",
            "git@a;b:ada/engine.git",
            "git@box:/srv/git/tools/engine.git",
            r"C:\code\engine",
            "git@-oProxyCommand=true:ada/engine.git",
        ] {
            let _ = names.repository(address);
        }
        assert!(lock(&names.known).wanted.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn ssh_reads_the_nickname_from_its_configuration() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("config");
        std::fs::write(&config, "Host github-work\n  HostName github.com\n").unwrap();
        assert_eq!(
            host_name("github-work", Some(&config)).as_deref(),
            Some("github.com")
        );
    }
}
