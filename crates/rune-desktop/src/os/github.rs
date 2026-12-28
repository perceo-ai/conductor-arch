//! What the app asks GitHub itself, through the `gh` and `git` programs on
//! this computer: the person's repositories, a repository's open issues and
//! pull requests, and a repository owner's avatar.
//!
//! Everything else about GitHub (pull request state, checks) comes from
//! Archductor's background service. These three have no request there yet,
//! so they only work for repositories on this computer.
//!
//! Every function here blocks: call it from [`super::run`].

use std::path::Path;

use archductor_core::github_remote;
use serde::Deserialize;

use super::host::{Host, Invocation, RunError};

/// The most repositories offered in a picker, most recently pushed first.
pub const REPOSITORY_LIMIT: usize = 300;
/// The most open issues, and the most open pull requests, listed for one
/// repository.
pub const WORK_ITEM_LIMIT: u32 = 100;
/// Avatars are drawn small; this many pixels stays sharp on dense displays.
const AVATAR_PIXELS: u32 = 64;

/// A repository the signed-in person can reach on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepository {
    /// `owner/name`.
    pub full_name: String,
    pub name: String,
    pub owner: String,
    pub ssh_url: String,
    pub web_url: String,
    /// RFC 3339, as GitHub sends it. Empty when never pushed.
    pub pushed_at: String,
    /// The owner's avatar, sized for display. `None` when GitHub sent none.
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkKind {
    Issue,
    PullRequest,
}

/// An open issue or pull request, for the "start a workspace from" picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItem {
    pub kind: WorkKind,
    pub number: u64,
    pub title: String,
    /// RFC 3339, as GitHub sends it.
    pub updated_at: String,
    /// The author's login. Empty for a deleted account.
    pub author: String,
}

/// Why GitHub could not be asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GithubError {
    /// `gh` is not installed.
    #[error("the GitHub command-line tool is not installed")]
    NotInstalled,
    /// `gh` ran and failed: not signed in, no network, not a GitHub
    /// repository. `detail` is what it printed.
    #[error("{detail}")]
    Failed { detail: String },
    /// `gh` answered with something this version cannot read.
    #[error("GitHub sent an answer this version does not understand")]
    Unreadable,
}

impl From<RunError> for GithubError {
    fn from(error: RunError) -> Self {
        match error {
            RunError::NotFound { .. } => Self::NotInstalled,
            RunError::Failed { detail, .. } => Self::Failed { detail },
            other => Self::Failed {
                detail: other.to_string(),
            },
        }
    }
}

#[derive(Deserialize)]
struct RepositoryRow {
    full_name: Option<String>,
    name: Option<String>,
    ssh_url: Option<String>,
    html_url: Option<String>,
    pushed_at: Option<String>,
    owner: Option<OwnerRow>,
}

#[derive(Deserialize)]
struct OwnerRow {
    login: Option<String>,
    avatar_url: Option<String>,
}

/// `gh api --paginate --slurp` prints one array per page inside an array.
/// Older versions, and a single page, print the rows directly.
#[derive(Deserialize)]
#[serde(untagged)]
enum RepositoryPages {
    Paged(Vec<Vec<RepositoryRow>>),
    Flat(Vec<RepositoryRow>),
}

#[derive(Deserialize)]
struct WorkRow {
    number: u64,
    title: String,
    #[serde(rename = "updatedAt")]
    updated_at: String,
    author: Option<AuthorRow>,
}

#[derive(Deserialize)]
struct AuthorRow {
    login: Option<String>,
}

/// The repositories the signed-in person owns, collaborates on or reaches
/// through an organization.
///
/// # Errors
/// [`GithubError`] when `gh` is missing, fails or prints something unreadable.
pub fn list_repositories(host: &Host) -> Result<Vec<GithubRepository>, GithubError> {
    let printed = host.run(&Invocation::new(
        "gh",
        &[
            "api",
            "--paginate",
            "--slurp",
            "user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member",
        ],
    ))?;
    parse_repositories(&printed)
}

fn parse_repositories(printed: &str) -> Result<Vec<GithubRepository>, GithubError> {
    let rows = match serde_json::from_str(printed).map_err(|_| GithubError::Unreadable)? {
        RepositoryPages::Paged(pages) => pages.into_iter().flatten().collect(),
        RepositoryPages::Flat(rows) => rows,
    };
    let mut repositories: Vec<GithubRepository> = rows.into_iter().filter_map(repository).collect();
    // RFC 3339 in UTC sorts as text.
    repositories.sort_by(|a, b| b.pushed_at.cmp(&a.pushed_at));
    repositories.truncate(REPOSITORY_LIMIT);
    Ok(repositories)
}

fn repository(row: RepositoryRow) -> Option<GithubRepository> {
    let full_name = row.full_name.filter(|name| !name.is_empty())?;
    let name = row.name.filter(|name| !name.is_empty())?;
    let (login, avatar) = row
        .owner
        .map_or((None, None), |owner| (owner.login, owner.avatar_url));
    let owner = login
        .or_else(|| full_name.split_once('/').map(|(owner, _)| owner.to_owned()))
        .unwrap_or_default();
    Some(GithubRepository {
        name,
        owner,
        ssh_url: row.ssh_url.unwrap_or_default(),
        web_url: row.html_url.unwrap_or_default(),
        pushed_at: row.pushed_at.unwrap_or_default(),
        avatar_url: avatar
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty())
            .map(|url| sized_avatar(&url)),
        full_name,
    })
}

/// Open issues and pull requests of the repository checked out at `root`,
/// most recently updated first.
///
/// # Errors
/// [`GithubError`] when `gh` is missing, fails or prints something unreadable.
pub fn list_work(host: &Host, root: &Path) -> Result<Vec<WorkItem>, GithubError> {
    let limit = WORK_ITEM_LIMIT.to_string();
    let list = |noun: &str, kind: WorkKind| -> Result<Vec<WorkItem>, GithubError> {
        let arguments = [
            noun,
            "list",
            "--state",
            "open",
            "--limit",
            &limit,
            "--json",
            "number,title,updatedAt,author",
        ];
        let printed = host.run(&Invocation::new("gh", &arguments).in_directory(root))?;
        let rows: Vec<WorkRow> =
            serde_json::from_str(&printed).map_err(|_| GithubError::Unreadable)?;
        Ok(rows
            .into_iter()
            .map(|row| WorkItem {
                kind,
                number: row.number,
                title: row.title,
                updated_at: row.updated_at,
                author: row
                    .author
                    .and_then(|author| author.login)
                    .unwrap_or_default(),
            })
            .collect())
    };
    let mut items = list("pr", WorkKind::PullRequest)?;
    items.extend(list("issue", WorkKind::Issue)?);
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(items)
}

/// The avatar of the GitHub account that owns the repository at `root`, from
/// its `remote` (usually `origin`). `None` when the remote is missing or is
/// not on GitHub.
#[must_use]
pub fn owner_avatar(host: &Host, root: &Path, remote: &str) -> Option<String> {
    let root = root.to_string_lossy();
    let url = host
        .run(&Invocation::new(
            "git",
            &["-C", &root, "remote", "get-url", remote],
        ))
        .ok()?;
    let owner = github_owner(url.trim())?;
    Some(sized_avatar(&format!("https://github.com/{owner}.png")))
}

/// The most an avatar may weigh. GitHub's are a few kilobytes at this size.
const AVATAR_LIMIT: u64 = 512 * 1024;

/// Where the avatar of the account that owns `repository` (`owner/name`) is.
#[must_use]
pub fn avatar_url(repository: &str) -> Option<String> {
    repository
        .split_once('/')
        .map(|(owner, _)| sized_avatar(&format!("https://github.com/{owner}.png")))
}

/// The picture at the address [`avatar_url`] gave for `repository`, as the
/// bytes of an image file. `None` when it could not be fetched; the caller
/// draws a letter.
///
/// GitHub forwards a repository's address after its account is renamed, but
/// not the address of the account's picture. Then `gh` says who owns the
/// repository now.
#[must_use]
pub fn fetch_avatar(host: &Host, url: &str, repository: &str) -> Option<Vec<u8>> {
    if let Ok(bytes) = host.download(url, AVATAR_LIMIT) {
        return Some(bytes);
    }
    let printed = host
        .run(&Invocation::new(
            "gh",
            &[
                "api",
                // Whatever server `gh` is set up to use otherwise.
                "--hostname",
                "github.com",
                &format!("repos/{repository}"),
                "--jq",
                ".owner.avatar_url",
            ],
        ))
        .ok()?;
    let current = printed.trim();
    if !current.starts_with("https://") {
        return None;
    }
    host.download(&sized_avatar(current), AVATAR_LIMIT).ok()
}

/// The account in a GitHub remote.
fn github_owner(remote_url: &str) -> Option<String> {
    let repository = github_remote::parse(remote_url)?;
    repository
        .split_once('/')
        .map(|(owner, _)| owner.to_owned())
}

/// `url` asking for an image of [`AVATAR_PIXELS`]. One spelling of the size
/// parameter, which both of GitHub's avatar hosts accept.
fn sized_avatar(url: &str) -> String {
    let joiner = if url.contains('?') { '&' } else { '?' };
    format!("{url}{joiner}size={AVATAR_PIXELS}")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        GithubError, REPOSITORY_LIMIT, WorkKind, github_owner, list_repositories, list_work,
        owner_avatar, parse_repositories,
    };
    use crate::os::host::{Host, HostCall, RunError};

    const PAGED: &str = r#"[
      [{"full_name":"ada/old","name":"old","pushed_at":"2024-01-01T00:00:00Z",
        "ssh_url":"git@github.com:ada/old.git","html_url":"https://github.com/ada/old",
        "owner":{"login":"ada","avatar_url":"https://avatars.githubusercontent.com/u/1?v=4"}}],
      [{"full_name":"perceo-ai/new","name":"new","pushed_at":"2026-06-01T00:00:00Z"},
       {"name":"no-full-name"}]
    ]"#;

    #[test]
    fn repositories_are_read_from_pages_newest_first() {
        let repositories = parse_repositories(PAGED).unwrap();
        let names: Vec<&str> = repositories.iter().map(|r| r.full_name.as_str()).collect();
        assert_eq!(names, ["perceo-ai/new", "ada/old"]);
        let new = &repositories[0];
        assert_eq!(new.owner, "perceo-ai", "the owner falls back to the name");
        assert_eq!(new.avatar_url, None);
        assert_eq!(
            repositories[1].avatar_url.as_deref(),
            Some("https://avatars.githubusercontent.com/u/1?v=4&size=64")
        );
    }

    #[test]
    fn a_flat_list_and_an_empty_one_are_read_too() {
        let flat = r#"[{"full_name":"ada/one","name":"one"}]"#;
        assert_eq!(parse_repositories(flat).unwrap().len(), 1);
        assert_eq!(parse_repositories("[]").unwrap(), []);
        assert_eq!(parse_repositories("not json"), Err(GithubError::Unreadable));
    }

    #[test]
    fn the_repository_list_is_capped() {
        let rows: Vec<String> = (0..REPOSITORY_LIMIT + 5)
            .map(|n| format!(r#"{{"full_name":"ada/r{n}","name":"r{n}"}}"#))
            .collect();
        let printed = format!("[{}]", rows.join(","));
        assert_eq!(
            parse_repositories(&printed).unwrap().len(),
            REPOSITORY_LIMIT
        );
    }

    #[test]
    fn a_missing_or_failing_tool_is_told_apart() {
        let host = Host::scripted();
        assert_eq!(list_repositories(&host), Err(GithubError::NotInstalled));
        let failure = RunError::Failed {
            program: "gh".to_owned(),
            detail: "gh auth login".to_owned(),
        };
        host.answer("gh", "api", Err(failure));
        assert_eq!(
            list_repositories(&host),
            Err(GithubError::Failed {
                detail: "gh auth login".to_owned()
            })
        );
    }

    #[test]
    fn work_merges_issues_and_pull_requests_by_recency() {
        let host = Host::scripted();
        host.answer(
            "gh",
            "pr",
            Ok(r#"[{"number":7,"title":"Fix","updatedAt":"2026-03-01T00:00:00Z","author":{"login":"ada"}}]"#),
        );
        host.answer(
            "gh",
            "issue",
            Ok(r#"[{"number":9,"title":"Bug","updatedAt":"2026-04-01T00:00:00Z","author":null}]"#),
        );
        let items = list_work(&host, Path::new("/work/tokyo")).unwrap();
        let summary: Vec<(WorkKind, u64, &str)> = items
            .iter()
            .map(|item| (item.kind, item.number, item.author.as_str()))
            .collect();
        assert_eq!(
            summary,
            [(WorkKind::Issue, 9, ""), (WorkKind::PullRequest, 7, "ada")]
        );
        let ran_in_the_repository = host.calls().iter().all(|call| {
            matches!(call, HostCall::Run(run) if run.directory.as_deref() == Some(Path::new("/work/tokyo")))
        });
        assert!(ran_in_the_repository, "{:?}", host.calls());
    }

    #[test]
    fn the_owner_is_read_from_every_remote_spelling() {
        assert_eq!(
            github_owner("git@github.com:perceo-ai/conductor-arch.git").as_deref(),
            Some("perceo-ai")
        );
        assert_eq!(
            github_owner("https://github.com/ada/tokyo").as_deref(),
            Some("ada")
        );
        assert_eq!(
            github_owner("ssh://git@GitHub.com/ada/tokyo.git").as_deref(),
            Some("ada")
        );
        assert_eq!(
            github_owner("https://gitlab.com/ada/tokyo").as_deref(),
            None
        );
        assert_eq!(github_owner("https://github.com/ada").as_deref(), None);
        // A port in an `ssh://` address is not the account.
        assert_eq!(
            github_owner("ssh://git@github.com:22/perceo-ai/conductor-arch.git").as_deref(),
            Some("perceo-ai")
        );
        assert_eq!(
            github_owner("https://github.com:443/ada/tokyo").as_deref(),
            Some("ada")
        );
        // scp-like remotes have no port: digits after the colon are an owner.
        assert_eq!(
            github_owner("git@github.com:1234/some-repo.git").as_deref(),
            Some("1234")
        );
    }

    #[test]
    fn an_avatar_is_fetched_from_its_owners_address() {
        let host = Host::scripted();
        let url = "https://github.com/ada.png?size=64";
        assert_eq!(super::avatar_url("ada/engine").as_deref(), Some(url));

        host.serve(url, &[7; 16]);
        assert_eq!(
            super::fetch_avatar(&host, url, "ada/engine"),
            Some(vec![7; 16])
        );
        assert_eq!(host.calls(), [HostCall::Download(url.to_owned())]);
    }

    #[test]
    fn the_avatar_of_a_renamed_account_is_found_through_the_repository() {
        let host = Host::scripted();
        let old = "https://github.com/ada.png?size=64";
        // Nothing at the old address, and `gh` is not installed.
        assert_eq!(super::fetch_avatar(&host, old, "ada/engine"), None);

        host.answer(
            "gh",
            "api",
            Ok("https://avatars.githubusercontent.com/u/1?v=4\n"),
        );
        host.serve(
            "https://avatars.githubusercontent.com/u/1?v=4&size=64",
            &[7; 16],
        );
        assert_eq!(
            super::fetch_avatar(&host, old, "ada/engine"),
            Some(vec![7; 16])
        );

        // What `gh` prints for a repository with no owner is no address.
        host.answer("gh", "api", Ok("null\n"));
        assert_eq!(super::fetch_avatar(&host, old, "ada/engine"), None);
    }

    #[test]
    fn the_avatar_comes_from_the_remote() {
        let host = Host::scripted();
        host.answer("git", "-C", Ok("git@github.com:ada/tokyo.git\n"));
        assert_eq!(
            owner_avatar(&host, Path::new("/work/tokyo"), "origin").as_deref(),
            Some("https://github.com/ada.png?size=64")
        );
        host.answer("git", "-C", Ok("https://example.com/ada/tokyo.git\n"));
        assert_eq!(
            owner_avatar(&host, Path::new("/work/tokyo"), "origin"),
            None
        );
    }
}
