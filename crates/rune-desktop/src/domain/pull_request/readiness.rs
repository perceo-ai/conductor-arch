//! The one adapter for the daemon's pull request readiness report.
//!
//! `get_pull_request_readiness` answers with a document written for people
//! and agents (`format_pull_request_readiness` in core). Until the daemon
//! sends it typed (`docs/rune/CLEANUP.md` §5), this is the only place that
//! reads that prose; everything past here is typed.

use super::Outcome;

/// GitHub's review decision on the pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
    /// GitHub reported none: no review is required, or none has happened.
    Undecided,
    /// A decision this build does not know, in GitHub's own words.
    Other(String),
}

impl ReviewDecision {
    fn parse(value: Option<&str>) -> Self {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Undecided;
        };
        match value.to_ascii_uppercase().as_str() {
            "APPROVED" => Self::Approved,
            "CHANGES_REQUESTED" => Self::ChangesRequested,
            "REVIEW_REQUIRED" => Self::ReviewRequired,
            "UNKNOWN" => Self::Undecided,
            _ => Self::Other(value.replace('_', " ").to_lowercase()),
        }
    }
}

/// One check on the pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadinessCheck {
    pub name: String,
    pub outcome: Outcome,
    /// The status as GitHub wrote it, for an outcome this build cannot name.
    pub status: String,
    /// The check's page, when the report gave a web address for it.
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Readiness {
    pub review: ReviewDecision,
    pub checks: Vec<ReadinessCheck>,
}

impl Readiness {
    #[must_use]
    pub fn parse(report: &str) -> Self {
        Self {
            review: ReviewDecision::parse(field(report, "Review decision")),
            checks: section(report, "Checks")
                .filter(|line| *line != "none")
                .map(check)
                .collect(),
        }
    }
}

/// The value of the first `Label: value` line.
fn field<'a>(report: &'a str, label: &str) -> Option<&'a str> {
    report.lines().find_map(|line| {
        line.trim()
            .strip_prefix(label)
            .and_then(|rest| rest.strip_prefix(':'))
            .map(str::trim)
    })
}

/// A heading is a line of words ending in a colon: `Checks:`.
fn is_heading(line: &str) -> bool {
    line.strip_suffix(':').is_some_and(|words| {
        words.starts_with(|first: char| first.is_ascii_alphabetic())
            && words
                .chars()
                .all(|letter| letter.is_ascii_alphabetic() || letter == ' ')
    })
}

/// The `- ` entries under the heading `title`, up to the next heading.
fn section<'a>(report: &'a str, title: &str) -> impl Iterator<Item = &'a str> {
    report
        .lines()
        .map(str::trim)
        .skip_while(move |line| line.strip_suffix(':') != Some(title))
        .skip(1)
        .take_while(|line| !is_heading(line))
        .filter_map(|line| line.strip_prefix("- "))
}

/// Whether `text` reads as a status: one word, or GitHub's "in progress".
fn is_status(text: &str) -> bool {
    text == "in progress"
        || (!text.is_empty()
            && text
                .chars()
                .all(|letter| letter.is_ascii_alphabetic() || letter == '_'))
}

/// Split `name: status - detail`. Names and details may themselves hold
/// `: ` and ` - `, so every `: ` is tried: the first one followed by a status
/// core knows wins, then the first followed by anything shaped like one.
fn check(line: &str) -> ReadinessCheck {
    let candidates = || {
        line.match_indices(": ").filter_map(|(at, separator)| {
            let rest = &line[at + separator.len()..];
            let (status, detail) = match rest.split_once(" - ") {
                Some((status, detail)) => (status.trim(), Some(detail)),
                None => (rest.trim(), None),
            };
            is_status(status).then(|| (&line[..at], status, detail))
        })
    };
    let (name, status, detail) = candidates()
        .find(|(_, status, _)| Outcome::of_check(status) != Outcome::Unknown)
        .or_else(|| candidates().next())
        .unwrap_or((line, "", None));
    ReadinessCheck {
        name: name.trim().to_owned(),
        outcome: Outcome::of_check(status),
        status: status.replace('_', " ").to_lowercase(),
        link: detail
            .map(str::trim)
            .filter(|detail| is_web_address(detail))
            .map(str::to_owned),
    }
}

/// The report's detail is free text. Only a web address becomes a link.
fn is_web_address(text: &str) -> bool {
    (text.starts_with("https://") || text.starts_with("http://"))
        && !text.contains(char::is_whitespace)
}
