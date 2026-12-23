//! The achievements summary as the page reads it. The daemon derives all of
//! it from rows it already keeps; nothing here is stored.

use archductor_core::achievements::{AchievementProgress, AchievementsSummary, TIER_NAMES};

/// How long a summary read from the daemon is shown as it is, in seconds.
/// Reopening the page inside this reads nothing; "Rescan" always reads.
pub const FRESH_FOR: f32 = 60.0;

/// The page's two views.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Achievements,
    Discovery,
}

impl Tab {
    pub const ALL: [Self; 2] = [Self::Achievements, Self::Discovery];

    #[must_use]
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }
}

/// How far up the ladder an achievement is. The ladder itself, and its
/// names, are core's [`TIER_NAMES`]; this only says which rung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rank {
    Locked,
    Copper,
    Silver,
    Gold,
    Diamond,
    Olympian,
}

impl Rank {
    const LADDER: [Self; 5] = [
        Self::Copper,
        Self::Silver,
        Self::Gold,
        Self::Diamond,
        Self::Olympian,
    ];

    /// The rank for a number of tiers earned. A daemon with a longer ladder
    /// than this build knows tops out at the highest rank it can draw.
    #[must_use]
    pub fn of_tiers(earned: Option<u8>) -> Self {
        match earned {
            None | Some(0) => Self::Locked,
            Some(earned) => Self::LADDER
                .get(usize::from(earned) - 1)
                .copied()
                .unwrap_or(Self::Olympian),
        }
    }

    /// The rank's name in element keys.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::Copper => "copper",
            Self::Silver => "silver",
            Self::Gold => "gold",
            Self::Diamond => "diamond",
            Self::Olympian => "olympian",
        }
    }
}

/// One rung of a card's ladder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rung {
    pub rank: Rank,
    /// Core's name for the tier.
    pub name: &'static str,
    pub threshold: i64,
    pub earned: bool,
}

/// One achievement, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Card<'a> {
    pub entry: &'a AchievementProgress,
    pub rank: Rank,
    /// What to call the tier it has reached: the daemon's own word when it
    /// sent one. `None` while locked.
    pub tier_name: Option<&'a str>,
    /// How far through the current tier's band it is, 0 to 1.
    pub progress: f32,
    pub ladder: Vec<Rung>,
}

impl<'a> Card<'a> {
    fn new(entry: &'a AchievementProgress) -> Self {
        let rank = Rank::of_tiers(entry.tier);
        let earned = usize::from(entry.tier.unwrap_or(0));
        let named = entry.tier_name.as_deref().or_else(|| {
            earned
                .checked_sub(1)
                .and_then(|rung| TIER_NAMES.get(rung).copied())
        });
        Self {
            entry,
            rank,
            tier_name: (rank != Rank::Locked).then_some(named).flatten(),
            progress: progress(entry),
            ladder: entry
                .tier_thresholds
                .iter()
                .zip(TIER_NAMES)
                .zip(Rank::LADDER)
                .enumerate()
                .map(|(rung, ((threshold, name), rank))| Rung {
                    rank,
                    name,
                    threshold: *threshold,
                    earned: rung < earned,
                })
                .collect(),
        }
    }
}

/// Progress inside the current tier's band, not from zero, so a Gold card
/// does not sit at a near-full bar all the way to Diamond.
#[must_use]
pub fn progress(entry: &AchievementProgress) -> f32 {
    let Some(next) = entry.next_threshold else {
        return 1.0;
    };
    let floor = usize::from(entry.tier.unwrap_or(0))
        .checked_sub(1)
        .and_then(|rung| entry.tier_thresholds.get(rung).copied())
        .unwrap_or(0);
    let span = next.saturating_sub(floor);
    if span <= 0 {
        return 0.0;
    }
    let done = entry.value.saturating_sub(floor).clamp(0, span);
    // Counts of things a person did: far inside what an f32 holds exactly
    // enough for a bar.
    #[allow(clippy::cast_precision_loss)]
    let fraction = done as f32 / span as f32;
    fraction
}

/// One category's cards.
#[derive(Debug, Clone, PartialEq)]
pub struct Group<'a> {
    pub category: &'a str,
    pub cards: Vec<Card<'a>>,
}

/// The achievements view: cards by category in the catalog's order, and how
/// many secrets are still out of sight.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board<'a> {
    pub groups: Vec<Group<'a>>,
    pub hidden_secrets: usize,
}

impl<'a> Board<'a> {
    /// Whether an entry may be shown is core's rule
    /// ([`AchievementProgress::is_revealed`]), so this page and the CLI
    /// cannot disagree, and it holds for a daemon too old to send the flag.
    #[must_use]
    pub fn new(summary: &'a AchievementsSummary, show_locked: bool) -> Self {
        let mut board = Self::default();
        for entry in &summary.achievements {
            if !entry.is_revealed() {
                board.hidden_secrets += 1;
                continue;
            }
            if !show_locked && !entry.unlocked() {
                continue;
            }
            let card = Card::new(entry);
            match board
                .groups
                .iter_mut()
                .find(|group| group.category == entry.category)
            {
                Some(group) => group.cards.push(card),
                None => board.groups.push(Group {
                    category: &entry.category,
                    cards: vec![card],
                }),
            }
        }
        board
    }
}

#[cfg(test)]
mod tests {
    use super::{Board, Card, Rank, progress};
    use crate::screens::achievements::tests::{entry, summary};

    #[test]
    fn tiers_earned_map_onto_the_ladder() {
        assert_eq!(Rank::of_tiers(None), Rank::Locked);
        assert_eq!(Rank::of_tiers(Some(0)), Rank::Locked);
        assert_eq!(Rank::of_tiers(Some(1)), Rank::Copper);
        assert_eq!(Rank::of_tiers(Some(5)), Rank::Olympian);
        assert_eq!(Rank::of_tiers(Some(9)), Rank::Olympian);
    }

    #[test]
    fn progress_is_measured_inside_the_current_tier() {
        let thresholds = [10, 50, 100, 500, 1000];
        // Locked: from zero to the first threshold.
        assert!((progress(&entry("a", "A", None, 5, &thresholds)) - 0.5).abs() < f32::EPSILON);
        // Gold (100) on the way to Diamond (500): 300 is halfway.
        assert!((progress(&entry("a", "A", Some(3), 300, &thresholds)) - 0.5).abs() < f32::EPSILON);
        // Maxed.
        assert!((progress(&entry("a", "A", Some(5), 4000, &thresholds)) - 1.0).abs() < f32::EPSILON);
        // A value below the tier's own floor does not go negative.
        assert!(progress(&entry("a", "A", Some(3), 20, &thresholds)).abs() < f32::EPSILON);
        // A band with no width is empty, not a division by zero.
        let mut flat = entry("a", "A", Some(1), 10, &[10, 10]);
        flat.next_threshold = Some(10);
        assert!(progress(&flat).abs() < f32::EPSILON);
    }

    #[test]
    fn a_card_names_its_tier_and_marks_the_rungs_earned() {
        let gold = entry("a", "A", Some(3), 300, &[10, 50, 100, 500, 1000]);
        let card = Card::new(&gold);
        assert_eq!(card.rank, Rank::Gold);
        assert_eq!(card.tier_name, Some("Gold"));
        let earned: Vec<(&str, bool)> = card
            .ladder
            .iter()
            .map(|rung| (rung.name, rung.earned))
            .collect();
        assert_eq!(
            earned,
            [
                ("Copper", true),
                ("Silver", true),
                ("Gold", true),
                ("Diamond", false),
                ("Olympian", false)
            ]
        );
        let locked = entry("b", "B", None, 0, &[10, 50]);
        assert_eq!(Card::new(&locked).tier_name, None);
    }

    #[test]
    fn cards_group_by_category_in_catalog_order() {
        let summary = summary();
        let board = Board::new(&summary, true);
        let shape: Vec<(&str, usize)> = board
            .groups
            .iter()
            .map(|group| (group.category, group.cards.len()))
            .collect();
        assert_eq!(shape, [("Shipping", 3), ("Agents", 3), ("Mishaps", 1)]);
        assert_eq!(board.hidden_secrets, 2);
    }

    #[test]
    fn hiding_locked_cards_drops_empty_categories_but_not_the_secret_count() {
        let summary = summary();
        let board = Board::new(&summary, false);
        let shape: Vec<(&str, usize)> = board
            .groups
            .iter()
            .map(|group| (group.category, group.cards.len()))
            .collect();
        assert_eq!(shape, [("Shipping", 2), ("Agents", 2), ("Mishaps", 1)]);
        assert_eq!(board.hidden_secrets, 2);
    }
}
