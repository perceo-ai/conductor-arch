//! What a draft says: text with chips in it, and its two written forms.
//!
//! The agent reads one form (`@path` for a file) and people read the other
//! (`{name}`), which is also what the timeline turns back into a chip. A
//! quote is the same in both: markdown, in paragraphs of its own.

use super::limits::QUOTE_LABEL_CHARS;
use crate::strings::composer as copy;

use archductor_core::workspace::split_context_request;

/// Something in a draft that is not text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chip {
    /// A file in the workspace: one that was mentioned, or one saved from a
    /// paste. `path` is relative to the workspace.
    File { path: String },
    /// A command or skill, which the agent's own tool runs.
    Command { name: String },
    /// Something said earlier in the chat.
    Quote { text: String },
    /// The pull request of a workspace.
    PullRequest { number: i64, url: String },
}

impl Chip {
    /// What the chip says in the input.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::File { path } => file_name(path).to_owned(),
            Self::Command { name } => format!("/{name}"),
            Self::Quote { text } => quote_label(text),
            Self::PullRequest { number, .. } => format!("#{number}"),
        }
    }

    /// What the agent is sent in the chip's place.
    fn for_agent(&self) -> String {
        match self {
            Self::File { path } => format!("@{path}"),
            Self::Command { name } => format!("/{name}"),
            Self::Quote { text } => quoted(text),
            Self::PullRequest { number, url } => copy::pull_request_with_address(*number, url),
        }
    }

    /// What the message shows in the chip's place once sent.
    fn for_reader(&self) -> String {
        match self {
            Self::File { path } => format!("{{{}}}", file_name(path)),
            Self::Command { name } => format!("/{name}"),
            Self::Quote { text } => quoted(text),
            // A link, which the timeline draws with how it is doing.
            Self::PullRequest { number, url } => format!("[#{number}]({url})"),
        }
    }
}

/// The start of a quote, short enough for a chip.
fn quote_label(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let start: String = words.chars().take(QUOTE_LABEL_CHARS).collect();
    copy::quote_chip(start.trim_end(), start.len() < words.len())
}

/// `text` as a markdown quote.
fn quoted(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push('>');
        if !line.is_empty() {
            out.push(' ');
            out.push_str(line);
        }
    }
    out
}

/// One run of a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Chip(Chip),
}

/// A draft, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document(pub Vec<Node>);

impl Document {
    fn written(&self, chip: impl Fn(&Chip) -> String) -> String {
        let mut out = String::new();
        // A quote takes in every line up to the next empty one, so it is
        // set apart from what is around it.
        let mut after_quote = false;
        for node in &self.0 {
            let is_quote = matches!(node, Node::Chip(Chip::Quote { .. }));
            let mut run = match node {
                Node::Text(text) => text.clone(),
                Node::Chip(found) => chip(found),
            };
            if after_quote {
                run = run.trim_start().to_owned();
            }
            if run.is_empty() {
                continue;
            }
            if is_quote {
                out.truncate(out.trim_end().len());
            }
            if (is_quote || after_quote) && !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&run);
            after_quote = is_quote;
        }
        out
    }

    /// The form the agent reads.
    #[must_use]
    pub fn for_agent(&self) -> String {
        self.written(Chip::for_agent)
    }

    /// The form people read, in the queue and in the timeline.
    #[must_use]
    pub fn for_reader(&self) -> String {
        self.written(Chip::for_reader)
    }

    /// Read a message back from the two forms it was sent in. None when the
    /// agent's says something else than the reader's.
    #[must_use]
    pub fn sent(agent: &str, reader: Option<&str>) -> Option<Self> {
        let (agent, _) = split_context_request(agent);
        let mut document = Self::default();
        if align(agent, reader.unwrap_or(agent), &mut document.0) {
            Some(document)
        } else {
            None
        }
    }

    /// Nothing worth sending: no chip, and no text but white space.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.0.iter().all(|node| match node {
            Node::Text(text) => text.trim().is_empty(),
            Node::Chip(_) => false,
        })
    }
}

/// Read `reader` along `agent`, each `{name}` against the `@path` it stands
/// for. A name can occur in its own path, so every place it could end is
/// tried.
fn align(agent: &str, reader: &str, nodes: &mut Vec<Node>) -> bool {
    let same = agent
        .char_indices()
        .zip(reader.chars())
        .find(|((_, a), b)| a != b)
        .map_or(agent.len().min(reader.len()), |((at, _), _)| at);
    let kept = nodes.len();
    if same > 0 {
        nodes.push(Node::Text(agent[..same].to_owned()));
    }
    let (agent, reader) = (&agent[same..], &reader[same..]);
    if agent.is_empty() && reader.is_empty() {
        return true;
    }
    let chip = agent.strip_prefix('@').zip(reader.strip_prefix('{'));
    if let Some((agent, (name, reader))) =
        chip.and_then(|(agent, reader)| Some((agent, reader.split_once('}')?)))
    {
        for (at, _) in agent.match_indices(name).filter(|_| !name.is_empty()) {
            let end = at + name.len();
            let path = &agent[..end];
            if path.contains('\n') {
                break;
            }
            if file_name(path) != name {
                continue;
            }
            let before = nodes.len();
            nodes.push(Node::Chip(Chip::File { path: path.to_owned() }));
            if align(&agent[end..], reader, nodes) {
                return true;
            }
            nodes.truncate(before);
        }
    }
    nodes.truncate(kept);
    false
}

/// The last part of a path, whichever way its separators lean.
#[must_use]
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::{Chip, Document, Node, file_name};

    fn document() -> Document {
        Document(vec![
            Node::Text("Look at ".to_owned()),
            Node::Chip(Chip::File {
                path: "crates/core/src/retry.rs".to_owned(),
            }),
            Node::Text(" then ".to_owned()),
            Node::Chip(Chip::Command {
                name: "review".to_owned(),
            }),
        ])
    }

    #[test]
    fn the_agent_gets_paths_and_the_reader_gets_names() {
        assert_eq!(
            document().for_agent(),
            "Look at @crates/core/src/retry.rs then /review"
        );
        assert_eq!(document().for_reader(), "Look at {retry.rs} then /review");
    }

    #[test]
    fn quotes_stand_in_paragraphs_of_their_own() {
        let quote = |text: &str| Node::Chip(Chip::Quote { text: text.to_owned() });
        let text = |text: &str| Node::Text(text.to_owned());
        let document = Document(vec![
            text("About this: "),
            quote("one\n\ntwo"),
            text(" "),
            quote("three"),
            text(" is that right?"),
        ]);
        let written = "About this:\n\n> one\n>\n> two\n\n> three\n\nis that right?";
        assert_eq!(document.for_agent(), written);
        assert_eq!(document.for_reader(), written);
        assert_eq!(Document(vec![quote("a"), text(" ")]).for_agent(), "> a");
    }

    #[test]
    fn a_pull_request_goes_with_its_address() {
        let document = Document(vec![
            Node::Text("Merge ".to_owned()),
            Node::Chip(Chip::PullRequest {
                number: 311,
                url: "https://example.invalid/pull/311".to_owned(),
            }),
        ]);
        assert_eq!(document.for_agent(), "Merge #311 (https://example.invalid/pull/311)");
        assert_eq!(document.for_reader(), "Merge [#311](https://example.invalid/pull/311)");
    }

    #[test]
    fn a_quote_chip_says_how_the_quote_starts() {
        let label = |text: &str| Chip::Quote { text: text.to_owned() }.label();
        assert_eq!(label("The timer\n is rebuilt"), "“The timer is rebuilt”");
        let long = label(&"word ".repeat(30));
        assert!(long.ends_with("…”"), "{long}");
        assert!(long.chars().count() < 50, "{long}");
    }

    #[test]
    fn a_sent_message_reads_back_with_its_files() {
        let file = |path: &str| Node::Chip(Chip::File { path: path.to_owned() });
        let text = |text: &str| Node::Text(text.to_owned());
        for nodes in [
            vec![text("plain, with {braces} and @names")],
            vec![text("see "), file("a b/retry.rs"), text(" and "), file("retry.rs/retry.rs")],
            vec![file("x.rs"), text("\nthen "), file("dir\\x.rs"), text(" {x.rs}")],
        ] {
            let document = Document(nodes);
            let read = Document::sent(&document.for_agent(), Some(&document.for_reader()));
            assert_eq!(read, Some(document));
        }
        let plain = Document(vec![text("typed @a/b.rs")]);
        assert_eq!(Document::sent("typed @a/b.rs", None), Some(plain));
        assert_eq!(Document::sent("A long hidden prompt", Some("Create a pull request")), None);
        assert_eq!(Document::sent("Fix it, and more", Some("Fix it")), None);
    }

    #[test]
    fn white_space_alone_is_blank_and_a_chip_alone_is_not() {
        assert!(Document::default().is_blank());
        assert!(Document(vec![Node::Text(" \n\t".to_owned())]).is_blank());
        assert!(!Document(vec![Node::Chip(Chip::Command { name: "x".to_owned() })]).is_blank());
    }

    #[test]
    fn file_names_come_from_either_kind_of_path() {
        assert_eq!(file_name("a/b/c.rs"), "c.rs");
        assert_eq!(file_name("a\\b\\c.rs"), "c.rs");
        assert_eq!(file_name("c.rs"), "c.rs");
    }
}
