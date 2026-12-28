//! What tokens cost at pay-per-use prices, for agents that state no cost.
//!
//! Prices are the vendor's standard ones for requests of ordinary length.
//! Codex does not say which requests were longer, or bought at another tier,
//! so the result is an estimate.

use serde::{Deserialize, Serialize};

use crate::chat_usage::UsageTokens;

/// Where the prices were read, so that whoever shows a cost can say it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceList {
    /// The vendor's page.
    pub source: String,
    /// `YYYY-MM-DD`.
    pub checked_on: String,
    /// The agents whose cost is worked out from it.
    pub agents: Vec<String>,
}

pub fn price_list() -> PriceList {
    PriceList {
        source: PRICE_SOURCE.to_owned(),
        checked_on: PRICES_CHECKED_ON.to_owned(),
        agents: vec![crate::model_registry::CODEX_PROVIDER.to_owned()],
    }
}

// Millionths of a US dollar per million tokens: input, cache read, cache
// write, output.
// generated from model-corpus.json by scripts/generate-model-corpus.mjs (prices)
const PRICE_SOURCE: &str = "https://developers.openai.com/api/docs/pricing";
const PRICES_CHECKED_ON: &str = "2026-12-27";
#[rustfmt::skip]
const MODEL_PRICES: &[(&str, [i64; 4])] = &[
    ("gpt-6.3-astra", [8000000, 400000, 10000000, 40000000]),
    ("gpt-6.2-sol", [2000000, 100000, 2500000, 10000000]),
    ("gpt-6.2-astra", [8000000, 400000, 10000000, 40000000]),
    ("gpt-6.1-sol", [2000000, 100000, 2500000, 10000000]),
    ("gpt-6.1-terra", [1000000, 50000, 1250000, 5000000]),
    ("gpt-6-astra", [10000000, 1000000, 12500000, 50000000]),
    ("gpt-6-luna", [100000, 10000, 125000, 500000]),
    ("gpt-6-sol", [2000000, 200000, 2500000, 10000000]),
    ("gpt-5.6-sol", [5000000, 500000, 6250000, 30000000]),
    ("gpt-5.6-terra", [2000000, 200000, 2500000, 12000000]),
    ("gpt-5.6-luna", [200000, 20000, 250000, 1200000]),
    ("gpt-5.5", [5000000, 500000, 5000000, 30000000]),
    ("gpt-5.4", [2500000, 250000, 2500000, 15000000]),
    ("gpt-5.4-mini", [750000, 75000, 750000, 4500000]),
    ("gpt-5.3-codex", [1750000, 175000, 1750000, 14000000]),
    ("gpt-5.2", [1750000, 175000, 1750000, 14000000]),
];
// end generated from model-corpus.json (prices)

/// Millionths of a US dollar, or `None` for a model without a price.
pub fn estimated_cost_micros(model: &str, tokens: &UsageTokens) -> Option<i64> {
    let (_, [input, cache_read, cache_write, output]) =
        MODEL_PRICES.iter().find(|(id, _)| *id == model)?;
    let sum: i128 = [
        (tokens.input, input),
        (tokens.cache_read, cache_read),
        // An agent that does not report them counts them as input.
        (tokens.cache_write.unwrap_or(0), cache_write),
        (tokens.output, output),
    ]
    .into_iter()
    .map(|(count, price)| i128::from(count) * i128::from(*price))
    .sum();
    i64::try_from((sum + 500_000) / 1_000_000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_says_where_it_was_read_and_when() {
        let list = price_list();
        assert!(list.source.starts_with("https://"));
        let parts: Vec<_> = list.checked_on.split('-').map(str::len).collect();
        assert_eq!(parts, [4, 2, 2]);
    }

    #[test]
    fn each_kind_of_token_has_its_own_price() {
        let tokens = UsageTokens {
            input: 1_000_000,
            cache_read: 10_000_000,
            cache_write: Some(2_000_000),
            output: 500_000,
            // Part of the output, so not charged again.
            thinking: Some(400_000),
        };
        // 2.00 + 10 x 0.10 + 2 x 2.50 + 0.5 x 10.00
        assert_eq!(
            estimated_cost_micros("gpt-6.2-sol", &tokens),
            Some(13_000_000)
        );
        // Without a price for cache writes they cost the same as input:
        // 5.00 + 10 x 0.50 + 2 x 5.00 + 0.5 x 30.00
        assert_eq!(estimated_cost_micros("gpt-5.5", &tokens), Some(35_000_000));
        assert_eq!(estimated_cost_micros("gpt-unknown", &tokens), None);
    }
}
