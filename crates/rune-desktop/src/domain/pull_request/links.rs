//! Which pull request a web address belongs to, among those the app knows.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use archductor_core::archcar::protocol::ArchcarWorkspaceSummary;

use crate::domain::GitStateKind;
use crate::domain::workspace::{PullRequest, WorkspaceFacts};

/// The pull requests of every workspace, by address.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PullRequestLinks(HashMap<String, PullRequest>);

impl PullRequestLinks {
    #[must_use]
    pub fn of(workspaces: &[ArchcarWorkspaceSummary]) -> Self {
        let known = workspaces.iter().filter_map(|summary| {
            let url = summary.pull_request_url.as_deref()?;
            let pull_request = WorkspaceFacts::from_summary(summary).pull_request?;
            Some((address(url).to_owned(), pull_request))
        });
        Self(known.collect())
    }

    /// The pull request `href` leads to. A page inside it, such as its
    /// files, is a link of its own.
    #[must_use]
    pub fn find(&self, href: &str) -> Option<&PullRequest> {
        self.0.get(address(href))
    }
}

/// Changes when what a link shows would.
impl Hash for PullRequestLinks {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        let mut all: Vec<_> = self
            .0
            .iter()
            .map(|(url, found)| {
                (
                    url,
                    found.number,
                    found.state,
                    GitStateKind::of_pull_request(found),
                )
            })
            .collect();
        all.sort_by_key(|(url, ..)| *url);
        all.hash(hasher);
    }
}

/// `url` without its query, its fragment and a slash at the end.
fn address(url: &str) -> &str {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    url.get(..end).unwrap_or(url).trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::PullRequestLinks;
    use crate::testing::fixtures;

    #[test]
    fn an_address_finds_its_pull_request_and_no_other() {
        let workspace = fixtures::workspace(1, "helix", "conductor");
        let known = PullRequestLinks::of(&[fixtures::with_pull_request(
            workspace, 57, "merged", "passing",
        )]);
        let number = |href: &str| known.find(href).map(|found| found.number);
        assert_eq!(number("https://example.invalid/pull/57"), Some(57));
        assert_eq!(number("https://example.invalid/pull/57/#issue-1"), Some(57));
        assert_eq!(number("https://example.invalid/pull/57?w=1"), Some(57));
        assert_eq!(number("https://example.invalid/pull/57/files"), None);
        assert_eq!(number("https://example.invalid/pull/5"), None);
    }
}
