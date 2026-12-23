//! The attention queue as the page reads it: the daemon's list, typed, cut
//! into tiers, with where each row leads.
//!
//! The daemon derives and orders the list (a total order, so rows do not
//! jump). Nothing here sorts.

use archductor_core::attention::{AttentionItem, AttentionKind, AttentionQueue};

use crate::domain::{Age, ChatId, WorkspaceId, parse_timestamp};
use crate::state::Inventory;

/// Refresh rules, in seconds. `list_attention` sweeps every workspace, so
/// the page reads only while it is open, and never more often than this.
pub mod pace {
    /// Events that can change the queue open a window this long; every
    /// event inside it rides along, so a burst costs one read.
    pub const DEBOUNCE: f32 = 2.0;
    /// How often an open page re-reads with no event to prompt it. Three
    /// kinds (idle, stalled, a finished task expiring) are decided by the
    /// clock and announce nothing.
    pub const POLL: f32 = 20.0;
    /// How often "as of" is worked out again, so it does not freeze.
    pub const CLOCK: f32 = 30.0;
}

/// How soon a row needs a person.
///
/// The cut points are a contract shared with the iOS app: rank 0 to 1,
/// 2 to 4, 5 and up. Do not group another way on a new surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tier {
    Now,
    Soon,
    Later,
}

impl Tier {
    #[must_use]
    pub const fn of_rank(rank: u8) -> Self {
        match rank {
            0..=1 => Self::Now,
            2..=4 => Self::Soon,
            _ => Self::Later,
        }
    }

    /// The tier's name in element keys.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Soon => "soon",
            Self::Later => "later",
        }
    }
}

/// One thing that needs a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: AttentionKind,
    pub tier: Tier,
    pub workspace: String,
    pub repository: String,
    pub headline: String,
    pub detail: Option<String>,
    /// The chat the row is about, when it is about one.
    pub chat: Option<ChatId>,
}

impl Item {
    fn decode(item: AttentionItem) -> Self {
        Self {
            kind: item.kind,
            tier: Tier::of_rank(item.rank),
            workspace: item.workspace,
            repository: item.repository,
            headline: item.headline,
            detail: item.detail.filter(|detail| !detail.trim().is_empty()),
            chat: item.thread_id.map(ChatId),
        }
    }
}

/// The queue as last read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    /// When the daemon worked the list out, in seconds since 1970. This one
    /// field is RFC 3339 on the wire where most times are epoch seconds; it
    /// is decoded here, once. `None` when the text is not a time.
    pub generated_at: Option<i64>,
    pub items: Vec<Item>,
}

impl Queue {
    #[must_use]
    pub fn decode(queue: AttentionQueue) -> Self {
        Self {
            generated_at: parse_timestamp(&queue.generated_at),
            items: queue.items.into_iter().map(Item::decode).collect(),
        }
    }

    /// How old the list is at `now` (seconds since 1970).
    #[must_use]
    pub fn age(&self, now: i64) -> Option<Age> {
        self.generated_at.map(|then| Age::between(then, now))
    }

    /// The list cut into tiers. A section is a run of neighbours in the
    /// daemon's order, so the order is never rearranged.
    #[must_use]
    pub fn sections(&self) -> Vec<Section<'_>> {
        let mut sections: Vec<Section<'_>> = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            match sections.last_mut() {
                Some(last) if last.tier == item.tier => last.rows.push((index, item)),
                _ => sections.push(Section {
                    tier: item.tier,
                    rows: vec![(index, item)],
                }),
            }
        }
        sections
    }
}

/// One tier's rows, each with its place in the whole queue.
#[derive(Debug, PartialEq, Eq)]
pub struct Section<'a> {
    pub tier: Tier,
    pub rows: Vec<(usize, &'a Item)>,
}

/// Where a row leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Its workspace, and its chat when it names one.
    Workspace {
        id: WorkspaceId,
        name: String,
        chat: Option<ChatId>,
    },
    /// Nowhere. A background task started without a workspace is reported
    /// under its repository's name, and a task whose workspace was deleted
    /// still names it.
    Nowhere,
}

impl Target {
    /// The name alone is not enough: the repository has to match too, or a
    /// workspace that shares a name with another repository would open for
    /// that repository's task. (A workspace named exactly like its own
    /// repository cannot be told from the placeholder, and opens.)
    #[must_use]
    pub fn of(item: &Item, inventory: &Inventory) -> Self {
        inventory
            .workspace(&item.workspace)
            .filter(|facts| facts.repository == item.repository)
            .map_or(Self::Nowhere, |facts| Self::Workspace {
                id: facts.id,
                name: facts.name.clone(),
                chat: item.chat,
            })
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::attention::{AttentionItem, AttentionKind, AttentionQueue};

    use super::{Queue, Target, Tier};
    use crate::domain::{Age, ChatId, WorkspaceId};
    use crate::state::Inventory;
    use crate::testing::fixtures;

    fn item(kind: AttentionKind, rank: u8, workspace: &str, repository: &str) -> AttentionItem {
        AttentionItem {
            kind,
            workspace: workspace.to_owned(),
            repository: repository.to_owned(),
            thread_id: Some(9),
            session_id: None,
            headline: "Something".to_owned(),
            detail: Some("  ".to_owned()),
            rank,
        }
    }

    fn queue(ranks: &[u8]) -> Queue {
        Queue::decode(AttentionQueue {
            generated_at: "2025-12-22T00:00:00Z".to_owned(),
            items: ranks
                .iter()
                .map(|rank| item(AttentionKind::Idle, *rank, "payments-retry", "conductor"))
                .collect(),
        })
    }

    #[test]
    fn ranks_cut_into_the_three_shared_tiers() {
        let tiers: Vec<Tier> = (0..=7).map(Tier::of_rank).collect();
        assert_eq!(
            tiers,
            [
                Tier::Now,
                Tier::Now,
                Tier::Soon,
                Tier::Soon,
                Tier::Soon,
                Tier::Later,
                Tier::Later,
                Tier::Later
            ]
        );
    }

    #[test]
    fn sections_are_runs_of_the_daemons_order() {
        let queue = queue(&[0, 1, 3, 6, 0]);
        let shape: Vec<(Tier, Vec<usize>)> = queue
            .sections()
            .iter()
            .map(|section| {
                (
                    section.tier,
                    section.rows.iter().map(|(index, _)| *index).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (Tier::Now, vec![0, 1]),
                (Tier::Soon, vec![2]),
                (Tier::Later, vec![3]),
                // Out of order on the wire stays out of order on screen.
                (Tier::Now, vec![4]),
            ]
        );
    }

    #[test]
    fn the_rfc_3339_time_is_decoded_once_at_the_boundary() {
        let queue = queue(&[0]);
        assert_eq!(queue.generated_at, Some(1_766_361_600));
        assert_eq!(queue.age(1_766_361_600 + 300), Some(Age::Minutes(5)));
        let unreadable = Queue::decode(AttentionQueue {
            generated_at: "soon".to_owned(),
            items: Vec::new(),
        });
        assert_eq!(unreadable.age(0), None);
    }

    #[test]
    fn a_blank_detail_is_no_detail() {
        assert_eq!(queue(&[0]).items[0].detail, None);
    }

    #[test]
    fn a_row_opens_only_a_workspace_of_its_own_repository() {
        let mut inventory = Inventory::default();
        inventory.set_workspaces(fixtures::inventory().workspaces);
        let target = |workspace: &str, repository: &str| {
            let queue = Queue::decode(AttentionQueue {
                generated_at: String::new(),
                items: vec![item(AttentionKind::TaskFinished, 2, workspace, repository)],
            });
            Target::of(&queue.items[0], &inventory)
        };
        assert_eq!(
            target("payments-retry", "conductor"),
            Target::Workspace {
                id: WorkspaceId(1),
                name: "payments-retry".to_owned(),
                chat: Some(ChatId(9)),
            }
        );
        // The same name under another repository is another thing.
        assert_eq!(target("payments-retry", "storefront"), Target::Nowhere);
        // A task with no workspace is listed under its repository's name.
        assert_eq!(target("conductor", "conductor"), Target::Nowhere);
        assert_eq!(target("deleted-long-ago", "conductor"), Target::Nowhere);
    }
}
