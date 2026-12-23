//! Recent commits, read from the log text the daemon sends.
//!
//! The daemon answers with `git log --oneline --decorate`: one line per
//! commit, `<sha> [(refs)] <subject>`. A subject may itself start with a
//! parenthesis, so a leading group is only read as ref names when it looks
//! like ones. The protocol should carry these as fields; see
//! `docs/rune/CLEANUP.md`, "Prose and display text used as data".

/// How many characters of a hash people are shown.
const SHORT_SHA_CHARS: usize = 7;
const HEAD: &str = "HEAD";
const HEAD_POINTS_AT: &str = "HEAD -> ";
const TAG: &str = "tag: ";

/// One commit on a workspace's branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    /// The hash as git printed it (usually abbreviated). Send this back to
    /// the daemon to name the commit.
    pub sha: String,
    /// Branches and tags that point at it: `feature/x`, `tag: v1`.
    pub refs: Vec<String>,
    pub subject: String,
}

impl Commit {
    #[must_use]
    pub fn short_sha(&self) -> &str {
        short_sha(&self.sha)
    }
}

/// The first seven characters of a hash.
#[must_use]
pub fn short_sha(sha: &str) -> &str {
    sha.char_indices()
        .nth(SHORT_SHA_CHARS)
        .and_then(|(end, _)| sha.get(..end))
        .unwrap_or(sha)
}

/// Read the daemon's commit log, newest first. `branches` are names known
/// to be branches here (the workspace's own and its base), which settles
/// whether `(name) rest` is a ref or the start of a subject.
#[must_use]
pub fn parse_log(log: &str, branches: &[&str]) -> Vec<Commit> {
    log.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| parse_line(line, branches))
        .collect()
}

fn parse_line(line: &str, branches: &[&str]) -> Commit {
    let (sha, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let (refs, subject) = split_refs(rest, branches).unwrap_or((Vec::new(), rest));
    Commit {
        sha: sha.to_owned(),
        refs,
        subject: subject.to_owned(),
    }
}

/// Split `(refs) subject`. `None` when the text does not start with a group
/// of ref names, in which case all of it is the subject.
fn split_refs<'a>(rest: &'a str, branches: &[&str]) -> Option<(Vec<String>, &'a str)> {
    let (group, subject) = rest.strip_prefix('(')?.split_once(')')?;
    let names: Vec<&str> = group.split(", ").collect();
    let all_refs = names.iter().all(|name| is_ref_name(target(name)));
    let any_certain = names.iter().any(|name| is_certainly_ref(name, branches));
    (all_refs && any_certain).then(|| {
        (
            names.into_iter().map(str::to_owned).collect(),
            subject.trim(),
        )
    })
}

/// The ref name inside a decoration: `HEAD -> main` and `tag: v1` name
/// `main` and `v1`.
fn target(name: &str) -> &str {
    name.strip_prefix(HEAD_POINTS_AT)
        .or_else(|| name.strip_prefix(TAG))
        .unwrap_or(name)
}

/// Whether git would accept this as a ref name. Enough of the rules to tell
/// a ref from prose: no spaces and none of the characters git forbids.
fn is_ref_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
}

/// A decoration only git writes, or a branch we know exists. A bare word
/// such as `wip` could be either, so on its own it does not count.
fn is_certainly_ref(name: &str, branches: &[&str]) -> bool {
    name == HEAD
        || name.starts_with(HEAD_POINTS_AT)
        || name.starts_with(TAG)
        || name.contains('/')
        || branches.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::{Commit, parse_log, short_sha};

    const RECORDED: &str = include_str!("patch/fixtures/recent_commits.log");

    fn commit(sha: &str, refs: &[&str], subject: &str) -> Commit {
        Commit {
            sha: sha.to_owned(),
            refs: refs.iter().map(|&name| name.to_owned()).collect(),
            subject: subject.to_owned(),
        }
    }

    #[test]
    fn reads_a_recorded_log() {
        assert_eq!(
            parse_log(RECORDED, &[]),
            [
                commit(
                    "e15484e",
                    &["HEAD -> feature/retry-jitter"],
                    "Merge fixes (part 2) into retry"
                ),
                commit(
                    "3f522cc",
                    &["tag: v0.1.0", "main"],
                    "(wip) regenerate table"
                ),
                commit("c7fec7f", &[], "Add jitter to retry backoff"),
                commit("6751272", &[], "Initial retry policy"),
            ]
        );
    }

    #[test]
    fn a_subject_in_parentheses_is_not_a_ref() {
        let log = "1a2b3c4 (wip) try the other parser\n5d6e7f8 (fix a thing) and more\n";
        assert_eq!(
            parse_log(log, &[]),
            [
                commit("1a2b3c4", &[], "(wip) try the other parser"),
                commit("5d6e7f8", &[], "(fix a thing) and more"),
            ]
        );
    }

    #[test]
    fn a_known_branch_is_a_ref_even_as_a_bare_word() {
        assert_eq!(
            parse_log("1a2b3c4 (main) Release notes", &["main"]),
            [commit("1a2b3c4", &["main"], "Release notes")]
        );
    }

    #[test]
    fn a_decorated_commit_with_no_subject_keeps_its_refs() {
        assert_eq!(
            parse_log("1a2b3c4 (HEAD -> topic)\n9f9f9f9\n", &[]),
            [
                commit("1a2b3c4", &["HEAD -> topic"], ""),
                commit("9f9f9f9", &[], "")
            ]
        );
    }

    #[test]
    fn short_sha_is_seven_characters() {
        assert_eq!(short_sha("c7fec7fc0cb5c8cb9d0a"), "c7fec7f");
        assert_eq!(short_sha("abc"), "abc");
    }
}
