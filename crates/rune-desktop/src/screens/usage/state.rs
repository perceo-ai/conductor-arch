//! What the usage page keeps.

use archductor_core::usage_summary::{UsageGroup, UsageSummary};

use crate::daemon::DaemonError;

/// The tables, in the order the page shows them.
pub const TABLES: [UsageGroup; 4] = [
    UsageGroup::Agent,
    UsageGroup::Model,
    UsageGroup::Workspace,
    UsageGroup::Chat,
];

/// Everything the page reads at once: the chart's days, and the tables.
pub const READS: [UsageGroup; 5] = [
    UsageGroup::Day,
    UsageGroup::Agent,
    UsageGroup::Model,
    UsageGroup::Workspace,
    UsageGroup::Chat,
];

/// How far back the page looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Period {
    Week,
    #[default]
    Month,
    Quarter,
}

impl Period {
    pub const ALL: [Self; 3] = [Self::Week, Self::Month, Self::Quarter];

    #[must_use]
    pub const fn days(self) -> u32 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }

    #[must_use]
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|period| *period == self)
            .unwrap_or(0)
    }
}

/// One answer per grouping, all from the same read, so that they agree
/// with each other and with the total.
#[derive(Default)]
pub struct State {
    pub period: Period,
    /// Counts reads. An answer to an earlier one is dropped.
    pub number: u64,
    pub reading: bool,
    /// What has arrived of the read under way.
    pub arrived: Vec<UsageSummary>,
    /// The last complete read. It stays while the next one runs or fails.
    pub shown: Vec<UsageSummary>,
    pub error: Option<DaemonError>,
}

impl State {
    #[must_use]
    pub fn table(&self, by: UsageGroup) -> Option<&UsageSummary> {
        self.shown.iter().find(|summary| summary.by == by)
    }
}
