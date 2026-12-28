//! The usage page.

use archductor_core::usage_summary::UsageSum;

use super::achievements::number;
use crate::screens::usage::Period;

pub const TITLE: &str = "Usage";
pub const REFRESH: &str = "Refresh";
pub const TRY_AGAIN: &str = "Try again";
pub const LOAD_FAILED: &str = "Couldn't load usage";
pub const STILL_SHOWING: &str = "The figures below are from the last time it worked.";
pub const READING_TITLE: &str = "Adding up";
pub const READING_DETAIL: &str = "Reading what your agents have used.";

pub const PERIOD: &str = "Period";
pub const TOTALS: &str = "What your agents used";
pub const COST: &str = "Estimated cost";
pub const COST_SHORT: &str = "Cost";
pub const INPUT: &str = "Input";
pub const CACHE_READ: &str = "Cache read";
pub const CACHE_WRITE: &str = "Cache write";
pub const OUTPUT: &str = "Output";
pub const THINKING: &str = "Thinking, part of output";

pub const ESTIMATE: &str =
    "Estimated at pay-per-use prices. On a subscription this is not what you pay.";
pub const INCOMPLETE: &str = "Some tokens have no known price, so the cost is higher than shown.";
pub const PARTIAL: &str = "Tokens with a + are more than shown: the first Claude turn after one that was cut off leaves out \
                           its sub-agents.";
pub const PARTIAL_CACHE_WRITE: &str =
    "Cache write is more than shown, because not every agent reports it.";
pub const OUTSIDE: &str = "Not counted: a Claude turn that was cut off, and agents you run outside Archductor. Both use up \
                           your plan.";
pub const OPEN_PRICES: &str = "Open the price list";

pub const NOTHING_TITLE: &str = "Nothing recorded yet";
pub const NOTHING_DETAIL: &str = "What an agent used is recorded when it finishes a turn.";

pub const BY_DAY: &str = "Cost by day";
pub const BY_AGENT: &str = "By agent";
pub const BY_MODEL: &str = "By model";
pub const BY_WORKSPACE: &str = "By workspace";
pub const BY_CHAT: &str = "By chat";
pub const DELETED_CHATS: &str = "Deleted chats";
pub const NO_MODEL: &str = "Model not stated";
const NO_PRICE: &str = "No price";
const NOT_REPORTED: &str = "Not reported";

/// The line under the title, naming the machine the figures are from.
#[must_use]
pub fn detail(machine: &str) -> String {
    format!("{machine}: how much of your plans is left, and what your agents used.")
}

#[must_use]
pub const fn period(period: Period) -> &'static str {
    match period {
        Period::Week => "7 days",
        Period::Month => "30 days",
        Period::Quarter => "90 days",
    }
}

#[must_use]
pub fn since(day: &str) -> String {
    format!("Since {day}")
}

/// Before the first record nothing is known, which is not the same as zero.
#[must_use]
pub fn counting_began(day: &str) -> String {
    format!("Counting began on {day}. What was used before is not known.")
}

/// Where the costs of agents that state none come from.
#[must_use]
pub fn prices(agents: &str, source: &str, checked_on: &str) -> String {
    let site = source
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or(source);
    format!(
        "The cost for {agents} is worked out from the prices at {site}, checked on {checked_on}."
    )
}

/// Under the chart's title, in place of a scale.
#[must_use]
pub fn most(cost: &str, day: &str) -> String {
    format!("The most in a day: {cost} on {day}")
}

/// What pointing at a day's bar shows.
#[must_use]
pub fn day(date: &str, cost: &str, tokens: i64) -> String {
    format!("{date}: {cost}, {}", exact(tokens))
}

#[must_use]
pub fn not_reported(agents: &str) -> String {
    format!("Not reported by: {agents}.")
}

#[must_use]
pub fn left_out(rows: usize) -> String {
    format!("And {rows} more, which are in the total.")
}

#[must_use]
pub fn deleted(repository: Option<&str>) -> String {
    match repository {
        Some(repository) => format!("{repository} \u{b7} deleted"),
        None => "Deleted".to_owned(),
    }
}

/// What a screen reader says for one of the totals.
#[must_use]
pub fn stat(name: &str, value: &str) -> String {
    format!("{name}: {value}")
}

/// A number of tokens in full: `1,234,567 tokens`.
#[must_use]
pub fn exact(tokens: i64) -> String {
    format!("{} tokens", number(tokens))
}

/// A number of tokens in a few characters: `950`, `12.3K`, `4.56M`.
#[must_use]
pub fn tokens(count: i64) -> String {
    const UNITS: [(i64, &str); 3] = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    // Cut off, not rounded up: 999,999 is not yet a million.
    for (unit, name) in UNITS {
        if count >= unit {
            let whole = count / unit;
            let rest = count % unit;
            return match whole {
                100.. => format!("{whole}{name}"),
                10..100 => format!("{whole}.{}{name}", rest / (unit / 10)),
                _ => format!("{whole}.{:02}{name}", rest / (unit / 100)),
            };
        }
    }
    count.to_string()
}

/// The same for a kind of token that not every agent reports.
#[must_use]
pub fn reported(count: Option<i64>) -> String {
    count.map_or_else(|| NOT_REPORTED.to_owned(), tokens)
}

/// And in full.
#[must_use]
pub fn exact_reported(count: Option<i64>) -> String {
    count.map_or_else(|| NOT_REPORTED.to_owned(), exact)
}

/// A figure that leaves something out is marked: `12.3K+`.
#[must_use]
pub fn marked(figure: String, complete: bool) -> String {
    if complete {
        figure
    } else {
        format!("{figure}+")
    }
}

/// The same, read aloud.
#[must_use]
pub fn marked_aloud(figure: String, complete: bool) -> String {
    if complete {
        figure
    } else {
        format!("at least {figure}")
    }
}

/// The cache writes of `sum`, as shown.
#[must_use]
pub fn cache_write(sum: &UsageSum) -> String {
    let complete =
        sum.tokens.cache_write.is_none() || (sum.tokens_complete && sum.cache_write_complete);
    marked(reported(sum.tokens.cache_write), complete)
}

/// `$1.50`, `$1.50+` when a part has no price, or that there is none.
#[must_use]
pub fn cost(sum: &UsageSum) -> String {
    let Some(micros) = sum.estimated_cost_micros else {
        return if sum.tokens.total() == 0 {
            dollars(0)
        } else {
            NO_PRICE.to_owned()
        };
    };
    let more = if sum.cost_complete { "" } else { "+" };
    format!("{}{more}", dollars(micros))
}

fn dollars(micros: i64) -> String {
    if (1..10_000).contains(&micros) {
        return "<$0.01".to_owned();
    }
    let cents = (micros + 5_000) / 10_000;
    format!("${}.{:02}", number(cents / 100), cents % 100)
}

/// Every kind of token in full, on one line.
#[must_use]
pub fn counts(sum: &UsageSum) -> String {
    let tokens = &sum.tokens;
    let cache_write = tokens.cache_write.map_or_else(
        || "cache write not reported".to_owned(),
        |written| {
            let written = format!("{} cache write", number(written));
            marked_aloud(written, sum.cache_write_complete)
        },
    );
    let all = format!(
        "{} input, {} cache read, {cache_write}, {} output",
        number(tokens.input),
        number(tokens.cache_read),
        number(tokens.output),
    );
    marked_aloud(all, sum.tokens_complete)
}

/// A row, read aloud: numbers in full, because there is no column to see.
#[must_use]
pub fn row(name: &str, under: Option<&str>, sum: &UsageSum) -> String {
    let under = under.map(|text| format!(", {text}")).unwrap_or_default();
    format!("{name}{under}: {}, {}", cost(sum), counts(sum))
}

#[cfg(test)]
mod tests {
    use super::{cache_write, cost, counts, prices, tokens};
    use archductor_core::chat_usage::UsageTokens;
    use archductor_core::usage_summary::UsageSum;

    #[test]
    fn token_counts_are_short_and_never_rounded_up() {
        for (count, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1.00K"),
            (12_345, "12.3K"),
            (999_999, "999K"),
            (4_567_000, "4.56M"),
            (2_050_000_000, "2.05B"),
        ] {
            assert_eq!(tokens(count), text);
        }
    }

    #[test]
    fn a_cost_says_when_it_is_partial_or_missing() {
        let sum = |micros, complete| UsageSum {
            tokens: UsageTokens {
                input: 1,
                ..UsageTokens::default()
            },
            estimated_cost_micros: micros,
            cost_complete: complete,
            ..UsageSum::default()
        };
        assert_eq!(cost(&sum(Some(1_234_567_890), true)), "$1,234.57");
        assert_eq!(cost(&sum(Some(1_500_000), false)), "$1.50+");
        assert_eq!(cost(&sum(Some(9_999), true)), "<$0.01");
        assert_eq!(cost(&sum(None, false)), "No price");
        assert_eq!(cost(&UsageSum::default()), "$0.00");
    }

    #[test]
    fn figures_that_leave_something_out_are_marked() {
        let mut sum = UsageSum {
            tokens: UsageTokens {
                input: 1,
                cache_write: Some(12_345),
                ..UsageTokens::default()
            },
            ..UsageSum::default()
        };
        assert_eq!(cache_write(&sum), "12.3K");
        sum.cache_write_complete = false;
        assert_eq!(cache_write(&sum), "12.3K+");
        assert!(counts(&sum).starts_with("1 input, 0 cache read, at least 12,345 cache write"));
        sum.tokens_complete = false;
        assert!(counts(&sum).starts_with("at least 1 input"));
        sum.tokens.cache_write = None;
        assert_eq!(cache_write(&sum), "Not reported");
    }

    #[test]
    fn the_price_note_names_the_site_and_the_day() {
        assert_eq!(
            prices("Codex", "https://example.com/docs/pricing", "2026-12-01"),
            "The cost for Codex is worked out from the prices at example.com, checked on \
             2026-12-01."
        );
    }
}
