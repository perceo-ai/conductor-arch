//! How hard an agent is asked to think.

/// A reasoning effort. The daemon sends and takes it as a word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Effort {
    Low,
    Medium,
    /// What a chat runs at when nobody chose.
    #[default]
    High,
}

impl Effort {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /// The word the daemon knows it by.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// `None` for a word this build does not know.
    #[must_use]
    pub fn from_wire(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|effort| effort.wire() == word)
    }
}

#[cfg(test)]
mod tests {
    use super::Effort;

    #[test]
    fn efforts_round_trip_and_unknown_words_are_not_guessed() {
        for effort in Effort::ALL {
            assert_eq!(Effort::from_wire(effort.wire()), Some(effort));
        }
        assert_eq!(Effort::from_wire("extreme"), None);
        assert_eq!(Effort::default(), Effort::High);
    }
}
