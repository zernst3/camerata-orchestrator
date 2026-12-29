//! The words under a finished run's "Actual cost" on the Inspection screen: what the amount is and
//! what the prompt cache did.
//!
//! The amount is always the run's tokens at list prices. On the API that is what is billed. On a
//! Claude Code subscription nobody is billed it, so the words say so there. Which backend ran a call
//! is read from the run's own figures, never from the project's setting: the setting may have changed
//! since, and a resumed run can have used both.

use camerata_api_types::run_figures::{CLI_MODEL_MARK, MODE_BATCH};

use crate::run_figures::ReportFigures;

/// Where a run's model calls went, as its saved figures say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaidBy {
    /// Every call went to the API.
    Api,
    /// Every call ran on the operator's Claude Code subscription.
    Subscription,
    /// Some calls ran on the subscription and some did not, or it is not known of the others.
    PartlySubscription,
    /// The run did not record it for every call.
    NotRecorded,
}

/// What the words need to know about how a run called the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunCalls {
    pub paid_by: PaidBy,
    /// Some calls were rows of a Message Batch, which may keep its cache for an hour.
    pub batched: bool,
}

impl RunCalls {
    /// Read it from the calls per model and per mode of every stage that called one.
    pub fn of(report: &ReportFigures) -> Self {
        let telemetry = report
            .ledger
            .as_ref()
            .and_then(|l| l.stage_telemetry.as_ref());
        let (mut cli, mut api, mut unknown, mut batch) = (0, 0, 0, 0);
        for stage in telemetry.into_iter().flat_map(|t| &t.stages) {
            let mut named = 0;
            for (model, calls) in stage.usage.models.iter().flatten() {
                named += calls;
                if model.ends_with(CLI_MODEL_MARK) {
                    cli += calls;
                } else {
                    api += calls;
                }
            }
            unknown += stage.usage.calls.unwrap_or(0).saturating_sub(named);
            let modes = stage.usage.modes.as_ref();
            batch += modes.and_then(|m| m.get(MODE_BATCH)).copied().unwrap_or(0);
        }
        let paid_by = match (cli > 0, api > 0, unknown > 0) {
            (true, false, false) => PaidBy::Subscription,
            (true, _, _) => PaidBy::PartlySubscription,
            (false, true, false) => PaidBy::Api,
            (false, _, _) => PaidBy::NotRecorded,
        };
        Self {
            paid_by,
            batched: batch > 0,
        }
    }

    /// What a token written to the cache cost against a plain input token. A write kept for an hour
    /// costs twice the price: a subscription call can ask for that, and so does a batch.
    fn cache_write_price(self) -> &'static str {
        if self.paid_by == PaidBy::Api && !self.batched {
            "1.25x"
        } else {
            "up to 2x"
        }
    }
}

/// The tokens a finished run used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunTokens {
    pub input: u64,
    pub output: u64,
    pub cache_written: u64,
    pub cache_read: u64,
}

/// The words under the amount. `complete` is false when some calls reported no cost, so no amount
/// is shown.
pub fn actual_cost_note(tokens: RunTokens, complete: bool, calls: RunCalls) -> String {
    let count = super::human_tokens;
    let (input, output) = (count(tokens.input), count(tokens.output));
    let at_list_prices = format!("This run's tokens ({input} in / {output} out) at list prices.");
    let what = match (complete, calls.paid_by) {
        (false, _) => "Real token usage shown. A dollar figure needs every call to report cost, \
                       and some did not, so it is left out rather than understated."
            .to_string(),
        (true, PaidBy::Api) => {
            format!("Real billed usage for this run ({input} in / {output} out).")
        }
        (true, PaidBy::Subscription) => format!(
            "{at_list_prices} It ran on a Claude Code subscription, so nobody is billed this amount."
        ),
        (true, PaidBy::PartlySubscription) => format!(
            "{at_list_prices} The part that ran on a Claude Code subscription is not billed."
        ),
        (true, PaidBy::NotRecorded) => at_list_prices,
    };
    let cache = if tokens.cache_read > 0 || tokens.cache_written > 0 {
        format!(
            " Prompt cache: {} tok written ({}), {} tok read (0.1x).",
            count(tokens.cache_written),
            calls.cache_write_price(),
            count(tokens.cache_read)
        )
    } else {
        String::new()
    };
    format!("{what}{cache} The deterministic security floor ran free.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn calls(stages: serde_json::Value) -> RunCalls {
        let report = json!({ "ledger": { "stage_telemetry": { "stages": stages } } });
        RunCalls::of(&serde_json::from_value(report).expect("the figures"))
    }

    fn stage(calls: u64, models: serde_json::Value, modes: serde_json::Value) -> serde_json::Value {
        json!({ "stage": "finder", "usage": { "calls": calls, "models": models, "modes": modes } })
    }

    const TOKENS: RunTokens = RunTokens {
        input: 1_200_000,
        output: 45_000,
        cache_written: 300_000,
        cache_read: 800_000,
    };

    #[test]
    fn a_run_is_told_by_its_own_calls() {
        let api = stage(2, json!({ "claude-opus-5-5": 2 }), json!({ "live": 2 }));
        let batch = stage(3, json!({ "claude-opus-5-5": 3 }), json!({ "batch": 3 }));
        let cli = stage(
            4,
            json!({ "claude-opus-5-5 (requested)": 4 }),
            json!({ "live": 4 }),
        );
        let old = stage(1, json!({}), json!({}));
        let of = |stages: Vec<&serde_json::Value>| {
            let c = calls(json!(stages));
            (c.paid_by, c.batched)
        };
        assert_eq!(of(vec![&api]), (PaidBy::Api, false));
        assert_eq!(of(vec![&api, &batch]), (PaidBy::Api, true));
        assert_eq!(of(vec![&cli]), (PaidBy::Subscription, false));
        assert_eq!(of(vec![&cli, &api]), (PaidBy::PartlySubscription, false));
        assert_eq!(of(vec![&cli, &old]), (PaidBy::PartlySubscription, false));
        assert_eq!(of(vec![&api, &old]), (PaidBy::NotRecorded, false));
        assert_eq!(of(vec![]), (PaidBy::NotRecorded, false));
        assert_eq!(
            RunCalls::of(&ReportFigures::default()).paid_by,
            PaidBy::NotRecorded
        );
    }

    #[test]
    fn only_a_run_on_the_api_is_called_billed() {
        let note = |paid_by, batched| actual_cost_note(TOKENS, true, RunCalls { paid_by, batched });
        assert_eq!(
            note(PaidBy::Api, false),
            "Real billed usage for this run (1.2M in / 45k out). Prompt cache: 300k tok written \
             (1.25x), 800k tok read (0.1x). The deterministic security floor ran free."
        );
        assert_eq!(
            note(PaidBy::Subscription, false),
            "This run's tokens (1.2M in / 45k out) at list prices. It ran on a Claude Code \
             subscription, so nobody is billed this amount. Prompt cache: 300k tok written (up to \
             2x), 800k tok read (0.1x). The deterministic security floor ran free."
        );
        let partly = note(PaidBy::PartlySubscription, false);
        assert!(
            partly.contains("The part that ran on a Claude Code subscription is not billed."),
            "{partly}"
        );
        for paid_by in [
            PaidBy::Subscription,
            PaidBy::PartlySubscription,
            PaidBy::NotRecorded,
        ] {
            let text = note(paid_by, false);
            assert!(text.contains("at list prices"), "{text}");
            assert!(!text.contains("Real billed"), "{text}");
            assert!(!text.contains("1.25x"), "{text}");
        }
        // A batch may keep its cache for an hour, at twice the price.
        let batched = note(PaidBy::Api, true);
        assert!(batched.starts_with("Real billed usage"), "{batched}");
        assert!(batched.contains("written (up to 2x)"), "{batched}");
    }

    #[test]
    fn without_an_amount_or_a_cache_neither_is_spoken_of() {
        let calls = RunCalls {
            paid_by: PaidBy::Subscription,
            batched: false,
        };
        let no_amount = actual_cost_note(TOKENS, false, calls);
        assert!(
            no_amount.starts_with("Real token usage shown."),
            "{no_amount}"
        );
        assert!(!no_amount.contains("this amount"), "{no_amount}");
        let no_cache = RunTokens {
            cache_written: 0,
            cache_read: 0,
            ..TOKENS
        };
        let text = actual_cost_note(no_cache, true, calls);
        assert!(!text.contains("Prompt cache"), "{text}");
    }

    #[test]
    fn no_word_here_has_a_dash_or_the_retired_verb() {
        for paid_by in [
            PaidBy::Api,
            PaidBy::Subscription,
            PaidBy::PartlySubscription,
            PaidBy::NotRecorded,
        ] {
            for complete in [true, false] {
                let calls = RunCalls {
                    paid_by,
                    batched: true,
                };
                let text = actual_cost_note(TOKENS, complete, calls);
                assert!(!text.contains(['\u{2013}', '\u{2014}', '$']), "{text}");
                assert!(!text.to_lowercase().contains("audit"), "{text}");
            }
        }
    }
}
