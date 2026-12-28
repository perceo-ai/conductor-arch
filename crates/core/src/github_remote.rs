//! Which GitHub repository a git remote is, as `owner/name`.
//!
//! The address alone does not always say. A remote cloned through an
//! `~/.ssh/config` nickname (`git@github-work:ada/engine.git`) names a host
//! only `ssh` on this machine can look up, so [`resolve`] asks it. That is
//! why the service answers this rather than each client.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::timed_output::{output_until, Ended};

/// How long `ssh` may take to read its configuration.
const LOOKUP_TIME: Duration = Duration::from_secs(2);
/// How long to wait before asking again about a host `ssh` said nothing of.
const RETRY_AFTER: Duration = Duration::from_secs(60);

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

/// `owner/name` when `remote_url` is on GitHub, following an `ssh` host
/// nickname to the host it stands for on this machine.
pub(crate) fn resolve(remote_url: &str) -> Option<String> {
    resolve_with(remote_url, cached_host_name)
}

fn resolve_with(
    remote_url: &str,
    host_name: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let remote = split(remote_url)?;
    let github = is_github(remote.host)
        || (remote.over_ssh && host_name(remote.host).is_some_and(|host| is_github(&host)));
    github.then(|| slug(remote.path))?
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
    (!host.is_empty()).then_some(Remote {
        host,
        path,
        over_ssh,
    })
}

fn slug(path: &str) -> Option<String> {
    let mut parts = path.trim_matches('/').split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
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

struct Answer {
    /// When the person's `ssh` configuration last changed, as of the answer.
    config: Option<SystemTime>,
    at: Instant,
    host_name: Option<String>,
}

/// [`host_name`], remembered until `~/.ssh/config` changes: every read of
/// the repositories asks.
fn cached_host_name(host: &str) -> Option<String> {
    static ANSWERS: OnceLock<Mutex<HashMap<String, Answer>>> = OnceLock::new();
    let config = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .and_then(|home| std::fs::metadata(Path::new(&home).join(".ssh/config")).ok())
        .and_then(|meta| meta.modified().ok());
    // Held while asking, so repositories sharing a nickname ask once.
    let mut answers = ANSWERS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(answer) = answers.get(host).filter(|answer| {
        answer.config == config && (answer.host_name.is_some() || answer.at.elapsed() < RETRY_AFTER)
    }) {
        return answer.host_name.clone();
    }
    let host_name = host_name(host, None);
    answers.insert(
        host.to_owned(),
        Answer {
            config,
            at: Instant::now(),
            host_name: host_name.clone(),
        },
    );
    host_name
}

/// The real name of `host`, from `ssh -G`, which prints the settings it
/// would connect with and connects to nothing. `config` stands in for the
/// person's own configuration.
fn host_name(host: &str, config: Option<&Path>) -> Option<String> {
    // It would be read as an option.
    if host.starts_with('-') {
        return None;
    }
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
            "https://github.com/../engine",
            "git@github.com:ada/engine?x=1",
            "/srv/git/github.com:ada/engine",
            "",
        ] {
            assert_eq!(parse(address), None, "{address}");
        }
    }

    #[test]
    fn a_nickname_is_followed_to_its_host() {
        let personal = |host: &str| {
            assert_eq!(host, "github-work");
            Some("github.com".to_owned())
        };
        assert_eq!(
            resolve_with("git@github-work:ada/engine.git", personal).as_deref(),
            Some("ada/engine")
        );
        assert_eq!(
            resolve_with("ssh://git@github-work/ada/engine", personal).as_deref(),
            Some("ada/engine")
        );
        assert_eq!(
            resolve_with("git@work:ada/engine.git", |_| Some("gitlab.com".to_owned())),
            None
        );
        assert_eq!(resolve_with("git@work:ada/engine.git", |_| None), None);
    }

    #[test]
    fn only_ssh_addresses_have_nicknames() {
        let never = |host: &str| panic!("asked ssh about {host}");
        assert_eq!(resolve_with("https://github-work/ada/engine", never), None);
        assert_eq!(
            resolve_with("git@github.com:ada/engine.git", never).as_deref(),
            Some("ada/engine")
        );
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
        assert_eq!(host_name("-oProxyCommand=true", Some(&config)), None);
    }
}
