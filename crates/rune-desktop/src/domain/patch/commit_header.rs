//! The header `git show --format=medium` writes above a commit's patch.

const COMMIT: &str = "commit ";
const AUTHOR: &str = "Author:";
const DATE: &str = "Date:";
/// Git indents every line of the message by four spaces.
const MESSAGE_INDENT: &str = "    ";

/// Who made a commit, when, and what they said about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitHeader {
    pub sha: String,
    /// The author's name, without the address.
    pub author: String,
    /// The date as git wrote it.
    pub date: String,
    /// The first line of the message.
    pub subject: String,
    /// The rest of the message; empty when there is none.
    pub body: String,
}

impl CommitHeader {
    /// Read the header from the text before the first file. `None` when the
    /// text does not start with one. The `--stat` table that can follow the
    /// message is left out: each file's own header carries the same counts.
    #[must_use]
    pub fn parse(preamble: &str) -> Option<Self> {
        let mut lines = preamble.lines();
        let sha = lines
            .next()?
            .strip_prefix(COMMIT)?
            .split_whitespace()
            .next()?
            .to_owned();
        let mut header = Self {
            sha,
            ..Self::default()
        };
        let mut message = Vec::new();
        for line in lines {
            if let Some(author) = line.strip_prefix(AUTHOR) {
                header.author = name_only(author);
            } else if let Some(date) = line.strip_prefix(DATE) {
                date.trim().clone_into(&mut header.date);
            } else if let Some(text) = line.strip_prefix(MESSAGE_INDENT) {
                message.push(text.trim_end());
            } else if line.trim().is_empty() {
                if !message.is_empty() {
                    message.push("");
                }
            } else if !message.is_empty() {
                // The first unindented line after the message starts the
                // `--stat` table (or is its `---` rule).
                break;
            }
        }
        let mut message = message.into_iter();
        let subject = message.next().unwrap_or_default().to_owned();
        let body = message.collect::<Vec<_>>().join("\n").trim().to_owned();
        Some(Self {
            subject,
            body,
            ..header
        })
    }

    /// The abbreviated hash people recognise.
    #[must_use]
    pub fn short_sha(&self) -> &str {
        super::super::commits::short_sha(&self.sha)
    }
}

/// `Ada Example <ada@example.com>` as `Ada Example`.
fn name_only(author: &str) -> String {
    let author = author.trim();
    match author.split_once('<') {
        Some((name, _)) if !name.trim().is_empty() => name.trim().to_owned(),
        _ => author.to_owned(),
    }
}
