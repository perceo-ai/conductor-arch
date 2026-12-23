//! What a draft says: text with chips in it, and its two written forms.
//!
//! The agent reads one form (`@path` for a file) and people read the other
//! (`{name}`), which is also what the timeline turns back into a chip.

/// Something in a draft that is not text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chip {
    /// A file in the workspace: one that was mentioned, or one saved from a
    /// paste. `path` is relative to the workspace.
    File { path: String },
    /// A command or skill, which the agent's own tool runs.
    Command { name: String },
}

impl Chip {
    /// What the chip says in the input.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::File { path } => file_name(path).to_owned(),
            Self::Command { name } => format!("/{name}"),
        }
    }

    /// What the agent is sent in the chip's place.
    fn for_agent(&self) -> String {
        match self {
            Self::File { path } => format!("@{path}"),
            Self::Command { name } => format!("/{name}"),
        }
    }

    /// What the message shows in the chip's place once sent.
    fn for_reader(&self) -> String {
        match self {
            Self::File { path } => format!("{{{}}}", file_name(path)),
            Self::Command { name } => format!("/{name}"),
        }
    }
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
        self.0
            .iter()
            .map(|node| match node {
                Node::Text(text) => text.clone(),
                Node::Chip(found) => chip(found),
            })
            .collect()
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

    /// Nothing worth sending: no chip, and no text but white space.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.0.iter().all(|node| match node {
            Node::Text(text) => text.trim().is_empty(),
            Node::Chip(_) => false,
        })
    }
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
