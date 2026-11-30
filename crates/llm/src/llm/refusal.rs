use super::*;

/// The error for a Messages response that ended with `stop_reason: "refusal"`. These models
/// can decline a request with HTTP 200 and no usable content; read as a normal response that
/// is an empty answer, which a scan would take for "no findings" and report a clean pass.
/// Returning an error instead makes the pass a FAILED PASS (disclosed, export incomplete).
/// `None` for any other stop reason. This form carries no usage; use
/// [`refusal_error_billed`] where the response's usage is known.
pub fn refusal_error(msg: &serde_json::Value) -> Option<anyhow::Error> {
    (msg["stop_reason"].as_str() == Some("refusal"))
        .then(|| anyhow::Error::new(ModelRefusal { billed: None }))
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
    (msg["stop_reason"].as_str() == Some("refusal")).then(|| {
        anyhow::Error::new(ModelRefusal {
            billed: Some(Box::new(messages_response(msg, model, backend, basis))),
        })
    })
}

/// The typed error behind a refusal, so a caller that must react differently to "the model
/// declined" than to "the call broke" (the agentic loop keeps its partial work on the first)
/// can tell them apart with [`is_refusal`] instead of matching message text.
#[derive(Debug)]
pub struct ModelRefusal {
    /// What the refused call was billed, when the transport knew it.
    pub billed: Option<Box<LlmResponse>>,
}

impl std::fmt::Display for ModelRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "model refused the request (stop_reason: refusal); this pass produced no answer",
        )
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
