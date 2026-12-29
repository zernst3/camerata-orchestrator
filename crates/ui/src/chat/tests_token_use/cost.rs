//! What requests cost at the registry's prices, and what the same question sent before the change.

use super::*;
use camerata_server::model_registry::rates_for;
use camerata_ui_core::chat_router::{assemble, estimate_tokens, Assembled, PromptParts};
use std::collections::HashSet;

/// A prompt cache as the Messages API keeps it: a request reads the longest marked start that an
/// earlier request of the same model wrote, writes the rest up to its last mark, and pays plain
/// input for what is not marked. Entries do not run out here: the questions follow each other.
#[derive(Default)]
pub(super) struct Cache {
    written: HashSet<(String, String)>,
}

impl Cache {
    /// The input price of `sent` in US dollars.
    pub(super) fn price(&mut self, sent: &Sent) -> f64 {
        let total = estimate_tokens(&sent.text());
        let rates = rates_for(&sent.model, total).expect("a model with a price");
        let mut start = String::new();
        let mut read = 0;
        let mut marked = 0;
        for b in &sent.blocks {
            start.push_str(&b.text);
            if b.marked {
                marked = estimate_tokens(&start);
                if !self.written.insert((sent.model.clone(), start.clone())) {
                    read = marked;
                }
            }
        }
        read as f64 * rates.cache_read
            + (marked - read) as f64 * rates.cache_write_5m
            + (total - marked) as f64 * rates.input
    }
}

/// The same for the `claude` program, which marks its system prompt and, whenever caching is on,
/// writes everything after it too. On a subscription it kept both for an hour unless told
/// otherwise, at twice the price of plain input.
#[derive(Default)]
pub(super) struct CliCache {
    written: HashSet<String>,
}

impl CliCache {
    pub(super) fn price(&mut self, model: &str, call: &CliCall) -> f64 {
        let (system, prompt) = (
            estimate_tokens(&call.system) as f64,
            estimate_tokens(&call.prompt) as f64,
        );
        let rates = rates_for(model, (system + prompt) as u64).expect("a model with a price");
        if call.cache.starts_with("off=1") {
            return (system + prompt) * rates.input;
        }
        let write = if call.cache.ends_with("ttl=5m") {
            rates.cache_write_5m
        } else {
            rates.cache_write_1h
        };
        let held = !self.written.insert(format!("{model} {}", call.system));
        system * if held { rates.cache_read } else { write } + prompt * write
    }
}

/// The router's and the answer's request as the chat sent them before: the whole directory in
/// both, in one block with what changes, and no mark. Measured against the old code on the same
/// context, the sizes agree to the byte count of the reworded instructions.
pub(super) fn before(ctx: &ChatContext, question: &str) -> (Sent, Sent, Assembled) {
    let registry = ctx.registry();
    let directory = whole_directory(ctx, BUDGET);
    let one = |model: &str, text: String| Sent {
        model: model.to_string(),
        blocks: vec![Block {
            text,
            marked: false,
        }],
    };
    let (system, _) =
        camerata_ui_core::chat_router::router_request(&[ANSWER_MODEL.into()], "", "", question);
    let router = one(
        ROUTER_MODEL,
        format!("{system}{directory}\nQUESTION:\n{question}"),
    );
    let picked = registry.expand(&scripted_pick(&router.text()), question, 3);
    let answer = answer_before(ctx, &picked, BUDGET);
    let sent = one(ANSWER_MODEL, format!("{}{question}", answer.system));
    (router, sent, answer)
}

/// The directory as it is listed for `budget`: what the router reads, and the answer read before.
fn whole_directory(ctx: &ChatContext, budget: u64) -> String {
    let registry = ctx.registry();
    format!(
        "{}{}",
        registry.directory_for_budget(true, budget),
        registry.question_directory(true, budget)
    )
}

/// The answer's context as it was before, with the `picked` pieces that fitted beside the
/// directory.
pub(super) fn answer_before(ctx: &ChatContext, picked: &[String], budget: u64) -> Assembled {
    let mut ids = vec![FOCUSED_FINDING_PIECE.to_string()];
    ids.extend(picked.iter().cloned());
    let directory = whole_directory(ctx, budget);
    assemble(
        PromptParts {
            stable: &format!("{}\n\n{directory}", fixed_instructions(Some("Acme Portal"))),
            shared: &[],
            notes: "",
            fresh: ctx.registry().fetch(&ids, true).pieces(),
        },
        budget,
    )
}

/// The ids of the pieces a request carries, in order.
pub(super) fn pieces_in(sent: &Sent) -> Vec<String> {
    sent.text()
        .lines()
        .filter_map(|l| l.strip_prefix("=== ")?.split_whitespace().next())
        .map(str::to_string)
        .collect()
}
