//! What History keeps between frames: only which filter is showing. The
//! rows come from the inventory.

use crate::strings::history as copy;

/// Which workspaces History lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    All,
    /// Everything that is not archived.
    Active,
    Archived,
}

impl Filter {
    /// The filters, in the order the control shows them.
    pub const ALL: [Self; 3] = [Self::All, Self::Active, Self::Archived];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::All => copy::ALL,
            Self::Active => copy::ACTIVE,
            Self::Archived => copy::ARCHIVED,
        }
    }

    #[must_use]
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|filter| *filter == self)
            .unwrap_or(0)
    }
}

#[derive(Debug, Default)]
pub struct State {
    /// Not remembered between runs: History opens on everything.
    pub filter: Filter,
}
