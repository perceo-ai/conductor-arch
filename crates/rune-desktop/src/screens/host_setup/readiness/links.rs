//! What a readiness row is about, and where to get what it is missing.
//!
//! The daemon sends a row's display name, an optional agent key and an
//! optional action. [`kind`] is the one place the display name is read (the
//! daemon gives the GitHub row no key; `docs/rune/CLEANUP.md` records the
//! daemon follow-up). Everything after it works from [`Kind`].

use super::super::providers::Names;
use crate::strings::host_setup::readiness as copy;

/// What a row checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    GithubCli,
    /// A coding agent. `provider` is the ready agent's key, absent when no
    /// agent is ready.
    Agent { provider: Option<String> },
    FileAccess,
    /// A row this build does not know. Shown as it comes, with no link.
    Other,
}

/// See the module documentation.
#[must_use]
pub fn kind(name: &str, provider_key: Option<&str>, grants_file_access: bool) -> Kind {
    if grants_file_access {
        Kind::FileAccess
    } else if name == copy::github_cli() {
        Kind::GithubCli
    } else if provider_key.is_some() || name == copy::agent_row() {
        Kind::Agent {
            provider: provider_key.map(str::to_owned),
        }
    } else {
        Kind::Other
    }
}

/// A page that installs something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallLink {
    /// The button's words: "Get Claude".
    pub label: String,
    pub url: &'static str,
}

const GITHUB_CLI: &str = "https://cli.github.com/";

/// Agents the app can point at an installer for, by key.
const AGENTS: [(&str, &str); 3] = [
    ("claude", "https://docs.anthropic.com/en/docs/claude-code"),
    ("codex", "https://developers.openai.com/codex/cli"),
    ("opencode", "https://opencode.ai/"),
];

/// How many agents to offer when none is ready: the two the app drives best.
const SUGGESTED: usize = 2;

/// Where to get what a row of this kind is missing. Empty when there is
/// nothing to install.
#[must_use]
pub fn install(kind: &Kind, names: &Names) -> Vec<InstallLink> {
    let agent = |(key, url): &(&str, &'static str)| InstallLink {
        label: copy::get(&names.display(key)),
        url,
    };
    match kind {
        Kind::GithubCli => vec![InstallLink {
            label: copy::get(copy::github_cli()),
            url: GITHUB_CLI,
        }],
        Kind::Agent {
            provider: Some(provider),
        } => AGENTS
            .iter()
            .filter(|(key, _)| *key == provider.as_str())
            .map(agent)
            .collect(),
        Kind::Agent { provider: None } => AGENTS.iter().take(SUGGESTED).map(agent).collect(),
        Kind::FileAccess | Kind::Other => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, install, kind};
    use crate::screens::host_setup::providers::Names;

    #[test]
    fn rows_are_typed_from_what_the_daemon_sends() {
        assert_eq!(kind("GitHub CLI", None, false), Kind::GithubCli);
        assert_eq!(kind("Coding agent", None, false), Kind::Agent { provider: None });
        assert_eq!(
            kind("Anything", Some("codex"), false),
            Kind::Agent { provider: Some("codex".to_owned()) }
        );
        assert_eq!(kind("File access", None, true), Kind::FileAccess);
        assert_eq!(kind("Something new", None, false), Kind::Other);
    }

    #[test]
    fn links_follow_the_kind_not_the_display_name() {
        let names = Names::default();
        let github = install(&Kind::GithubCli, &names);
        assert_eq!(github.len(), 1);
        assert!(github[0].url.starts_with("https://cli.github.com"));
        let none_ready = install(&Kind::Agent { provider: None }, &names);
        assert_eq!(
            none_ready.iter().map(|link| link.label.as_str()).collect::<Vec<_>>(),
            ["Get Claude", "Get Codex"]
        );
        let one = install(&Kind::Agent { provider: Some("codex".to_owned()) }, &names);
        assert_eq!(one.len(), 1);
        assert_eq!(install(&Kind::FileAccess, &names).len(), 0);
        assert_eq!(install(&Kind::Other, &names).len(), 0);
    }
}
