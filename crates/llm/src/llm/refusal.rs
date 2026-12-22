use super::*;

/// The two stop reasons that arrive with HTTP 200 and no usable answer: the model declined
/// (`refusal`), or on the 5.6 models the reply could not be fitted to the requested schema
/// (`schema_enforcement_failed`, "discard the response"). `None` for every other stop reason.
pub(crate) fn unusable_stop(msg: &serde_json::Value) -> Option<&'static str> {
    match msg["stop_reason"].as_str() {
        Some("refusal") => Some("refusal"),
        Some("schema_enforcement_failed") => Some("schema_enforcement_failed"),
        _ => None,
    }
}

/// The error for a Messages response with an [`unusable_stop`]. Read as a normal response it is
/// an empty or half answer, which a scan would take for "no findings" and report a clean pass.
/// Returning an error instead makes the pass a FAILED PASS (disclosed, export incomplete).
/// `None` for any other stop reason. This form carries no usage; use
/// [`refusal_error_billed`] where the response's usage is known.
pub fn refusal_error(msg: &serde_json::Value) -> Option<anyhow::Error> {
    unusable_stop(msg).map(|stop| anyhow::Error::new(ModelRefusal { stop, billed: None }))
}

/// [`refusal_error`] for a response whose usage is known: the error carries the call's
/// [`LlmResponse`] (empty text, the tokens and the dollars the call was BILLED), so a caller
/// that meters spend (the cumulative ledger, the run's spend cap) can count it before
/// propagating the failure. A refused call costs what any other call costs.
pub fn refusal_error_billed(
    msg: &serde_json::Value,
    model: &str,
    backend: &str,
    basis: PriceBasis,
) -> Option<anyhow::Error> {
    unusable_stop(msg).map(|stop| {
        anyhow::Error::new(ModelRefusal {
            stop,
            billed: Some(Box::new(messages_response(msg, model, backend, basis))),
        })
    })
}

/// The typed error behind a reply with an [`unusable_stop`], so a caller that must react
/// differently to "the model answered with nothing usable" than to "the call broke" (the agentic
/// loop keeps its partial work on the first) can tell them apart with [`is_refusal`] instead of
/// matching message text.
#[derive(Debug)]
pub struct ModelRefusal {
    /// The stop reason of the reply.
    pub stop: &'static str,
    /// What the refused call was billed, when the transport knew it.
    pub billed: Option<Box<LlmResponse>>,
}

impl std::fmt::Display for ModelRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.stop {
            "schema_enforcement_failed" => {
                "the reply did not match the requested schema (stop_reason: \
                 schema_enforcement_failed) and was discarded; this pass produced no answer"
            }
            _ => "model refused the request (stop_reason: refusal); this pass produced no answer",
        })
    }
}

impl std::error::Error for ModelRefusal {}

/// Whether `e` (or anything it wraps) is a [`ModelRefusal`].
pub fn is_refusal(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.is::<ModelRefusal>())
}

/// The usage a refused call was billed, when `e` is a refusal that carries it.
pub fn refusal_billed(e: &anyhow::Error) -> Option<&LlmResponse> {
    e.chain()
        .find_map(|c| c.downcast_ref::<ModelRefusal>())
        .and_then(|r| r.billed.as_deref())
}
