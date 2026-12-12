use super::*;

// ════════════════════════════════════════════════════════════════════════════════════
// MESSAGE BATCHES API (#61)
// ════════════════════════════════════════════════════════════════════════════════════
//
// The Anthropic Message Batches API (POST /v1/messages/batches) runs up to 100k
// requests asynchronously at a flat 50% discount on all input + output tokens. This
// is the right delivery layer for large Camerata scans (hundreds of chunk × rule-batch
// pairs): instead of rate-limited real-time calls that fire one after another, the
// whole batch is submitted in one POST, processed out-of-band by Anthropic (typically
// seconds to minutes on small scans, up to 24h on very large ones), and the results
// are fetched in one round-trip keyed by `custom_id`.
//
// KEY CONSTRAINTS (from the Anthropic spec):
//   - Max 100k requests per batch, 256MB total POST body.
//   - Results arrive UNORDERED — must be keyed back to their inputs via `custom_id`.
//   - Only the `api` backend supports batches (no CLI path).
//   - Composes with prompt caching: set `cache_control` as usual in the batch item.
//   - Polling interval: the spec recommends >= 1s between polls; we use 10s to be gentle.
//   - A batch whose individual items fail individually (e.g. per-item token-limit exceeded)
//     still returns `processing_status == "ended"` — check `result.type` per item.
//
// USAGE PATTERN:
//   1. Build a `Vec<BatchItem>` — one per (chunk × rule-batch) pair.
//   2. Call `Llm::submit_batch` → returns a `batch_id` + item count.
//   3. Store `batch_id` on the job (for the UI's status line).
//   4. Poll `Llm::poll_batch_status` until `processing_status == "ended"`.
//   5. Call `Llm::fetch_batch_results` → a map of `custom_id -> LlmResponse`.
//   6. Feed the responses into `audit_pass`'s parse+dedup+calibrate tail via
//      `reassemble_batch_results` (same dedup/merge path as parallel mode).

/// One item to include in a Message Batch submission. Maps 1:1 to the Anthropic
/// batch request object (a `custom_id` plus a `params` block that mirrors `/v1/messages`).
///
/// `custom_id` must be unique within the batch and <= 64 chars. Camerata uses
/// deterministic ids of the form `c{chunk}-b{batch}` so results can be mapped back
/// without a separate lookup table.
#[derive(Debug, Clone, Serialize)]
pub struct BatchItem {
    /// Unique id for this request within the batch (max 64 chars, `[a-zA-Z0-9_-]+`).
    /// Camerata uses `c{ci}-b{bi}` (e.g. `c0-b2`) matching the chunk/batch indices.
    pub custom_id: String,
    /// The per-item request parameters (mirrors POST /v1/messages body structure).
    pub params: BatchItemParams,
}

/// The `params` block within a batch item. Shape mirrors the `/v1/messages` body.
#[derive(Debug, Clone, Serialize)]
pub struct BatchItemParams {
    pub model: String,
    pub max_tokens: u32,
    pub system: Option<String>,
    pub messages: Vec<BatchMessage>,
    /// `output_config` (effort): the request's own effort when it set one, else the model
    /// registry's default for models whose default is not the one the audit was tuned for;
    /// absent otherwise. Filled by [`build_batch_item`] through the same path as the real-time
    /// body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_config: Option<serde_json::Value>,
    /// H5: the request's temperature, only for a model that accepts it (see
    /// [`LlmRequest::temperature`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
}

/// One message in the `messages` array of a batch item.
#[derive(Debug, Clone, Serialize)]
pub struct BatchMessage {
    pub role: String,
    pub content: serde_json::Value,
}

/// Build a [`BatchItem`] from a [`LlmRequest`] and a deterministic `custom_id`.
/// The content block handles prompt caching the same way `complete_api` does (via
/// [`cached_user_content`]): when `req.cache_breakpoints` is non-empty, the user content is
/// split into cached segment blocks plus a final uncached suffix block. The system prompt
/// is forwarded verbatim (the batch API accepts the same `system` field as the messages
/// API).
///
/// `cache_ttl` is the TTL the cached blocks ask for. The product passes
/// [`BATCH_CACHE_TTL`] (1 hour): Anthropic processes a batch over minutes to hours, so the
/// 5-minute default would have expired before most items ran and every item would re-write the
/// prefix it was meant to read. Real-time requests keep the 5-minute default (see
/// [`CacheTtl::from_env`]). The same TTL must be given to [`parse_batch_results_jsonl`] so the
/// cost is priced at the matching write multiplier.
pub fn build_batch_item(
    custom_id: impl Into<String>,
    req: &LlmRequest,
    model: &str,
    cache_ttl: CacheTtl,
) -> BatchItem {
    // The model-input chokepoint: the item carries the redacted prompt and system prompt.
    let req = crate::model_input::guarded(req);
    let req = &*req;
    let content = cached_user_content(&req.prompt, &req.cache_breakpoints, true, cache_ttl);
    // Run the SAME conformer `complete_api` uses on the equivalent body, then lift what it
    // added (`output_config`) onto the typed params. The typed struct has no field for any
    // rejected parameter, so there is nothing to strip.
    let mut shape = serde_json::json!({ "messages": [{ "role": "user", "content": "" }] });
    apply_request_effort(req, model, &mut shape);
    apply_response_schema(req, model, &mut shape);
    crate::model_registry::conform_messages_body(model, &mut shape);
    BatchItem {
        custom_id: custom_id.into(),
        params: BatchItemParams {
            model: model.to_string(),
            max_tokens: request_max_tokens(req, model),
            system: req.system.clone(),
            messages: vec![BatchMessage {
                role: "user".to_string(),
                content,
            }],
            output_config: shape.get("output_config").cloned(),
            temperature: req.temperature_for(model),
        },
    }
}

/// The `params` of the batch item `req` would be, as a `/v1/messages` body (absent fields left out).
pub(super) fn batch_params_body(req: &LlmRequest, model: &str, ttl: CacheTtl) -> serde_json::Value {
    let item = build_batch_item("warm", req, model, ttl);
    let mut body = serde_json::to_value(&item.params).unwrap_or_default();
    if let Some(fields) = body.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    body
}

/// The body of a batch upload: the items, as the Batches API takes them.
pub(super) fn batch_submit_body(items: &[BatchItem]) -> serde_json::Value {
    let mut body = serde_json::json!({ "requests": items });
    // The model-input chokepoint for the upload itself: an item built by hand, not through
    // `build_batch_item`, is redacted here. A body that held no secret is unchanged.
    crate::model_input::redact_json_for_model(&mut body);
    body
}

/// Result of submitting a message batch.
#[derive(Debug, Clone)]
pub struct BatchSubmitResult {
    /// The Anthropic batch id (e.g. `msgbatch_01AbCd...`). Store this on the job.
    pub batch_id: String,
    /// Number of items accepted into the batch.
    pub request_counts: BatchRequestCounts,
}

/// Item-level counts from the batch object (mirrors Anthropic's `request_counts` field).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct BatchRequestCounts {
    pub processing: u32,
    pub succeeded: u32,
    pub errored: u32,
    pub canceled: u32,
    pub expired: u32,
}

/// Current status of a submitted batch as returned by GET /v1/messages/batches/{id}.
#[derive(Debug, Clone)]
pub struct BatchStatus {
    /// `in_progress` | `ended` — when `ended`, results are available.
    pub processing_status: String,
    /// Live item counts (updated as the batch processes).
    pub request_counts: BatchRequestCounts,
}

/// One result row from the batch results JSONL stream. Only `succeeded` rows carry a
/// usable response; other types surface an error so the caller can log and skip.
#[derive(Debug, Clone)]
pub struct BatchResultRow {
    /// The `custom_id` the caller assigned when building the item.
    pub custom_id: String,
    /// The completion text + token usage when the item succeeded.
    pub response: Option<LlmResponse>,
    /// The error message when `result_type != "succeeded"`.
    pub error: Option<String>,
    /// What the item was BILLED when it failed after running (a model refusal): empty text, the
    /// tokens and dollars of the call. `None` for an item that never ran or whose usage the API
    /// did not report.
    pub billed: Option<LlmResponse>,
}

/// The Message Batches API's limit on one request body, in bytes (256 MB, counted here as a
/// million bytes to the megabyte so the figure is the lower of the two readings).
pub const BATCH_BODY_API_LIMIT_BYTES: usize = 256_000_000;

/// Refuse a batch body of `len` bytes that is over [`BATCH_BODY_API_LIMIT_BYTES`].
pub fn ensure_batch_body_fits(len: usize) -> anyhow::Result<()> {
    if len > BATCH_BODY_API_LIMIT_BYTES {
        anyhow::bail!(
            "the batch body is {len} bytes, over the Message Batches API limit of \
             {BATCH_BODY_API_LIMIT_BYTES}; split the work into several batches before submitting"
        );
    }
    Ok(())
}

impl Llm {
    /// Submit a batch of requests to the Anthropic Message Batches API. Returns the
    /// `batch_id` + initial counts, or an error if the submission failed. Requires the
    /// `api` backend and a configured Anthropic API key. The batch processes asynchronously;
    /// poll with [`poll_batch_status`] and fetch results with [`fetch_batch_results`].
    ///
    /// CAP ENFORCEMENT: logs a warning when `items.len() > 100_000` (the API hard cap); the
    /// caller is responsible for splitting before calling this function (by count AND by body
    /// bytes: `ai_audit::batch_mode::plan_sub_batches`). A body over the 256MB limit is refused
    /// here before the upload ([`ensure_batch_body_fits`]).
    ///
    /// RETRY: same policy as [`Self::complete_api`] — 429/529/5xx/network errors retry the
    /// SAME submission (3 extra attempts, exponential backoff, `retry-after` honored);
    /// 400/401/403 are terminal on the first attempt.
    pub async fn submit_batch(&self, items: Vec<BatchItem>) -> anyhow::Result<BatchSubmitResult> {
        let key = self.api_key.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "Message Batches API requires the `api` backend and an Anthropic API key; {}",
                crate::credentials::API_KEY_FIX_HINT
            )
        })?;
        if items.len() > 100_000 {
            // Log but don't hard-fail: the API may raise a 4xx which we'll surface anyway.
            crate::print::errln!(
                "[camerata-llm] batch has {} items, which exceeds the 100k cap — \
                 the API will reject it; split into sub-batches before calling submit_batch",
                items.len()
            );
        }
        let body = batch_submit_body(&items);
        // The API refuses a body over its size limit; say so here, before the upload, instead of
        // after it. The callers split by bytes first (`ai_audit::batch_mode::plan_sub_batches`),
        // so this is the backstop that makes an oversized submission impossible.
        ensure_batch_body_fits(serde_json::to_vec(&body).map_or(0, |b| b.len()))?;
        // NOTE: no `anthropic-beta` header — `message-batches-2024-09-24` is GA now.
        let make_request = || {
            shared_http_client()
                .post(crate::api_base::anthropic_url("/v1/messages/batches"))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .json(&body)
        };
        // The batch's model, for the attempt records of a failed submit.
        let model = items
            .first()
            .map(|i| i.params.model.clone())
            .unwrap_or_default();
        // A submit that may have reached the provider is never sent again: a second accepted
        // submission bills a second batch nobody tracks (#582).
        let out =
            crate::retry::execute_traced_no_resend(make_request, self.sleeper(), &model).await?;
        if !(200..300).contains(&out.status) {
            return Err(http_failure("Message Batches API", out));
        }
        let text = out.body;
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("parse batch response: {e}"))?;
        let batch_id = v["id"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("batch response missing `id` field: {text}"))?
            .to_string();
        let counts = parse_request_counts(&v["request_counts"]);
        Ok(BatchSubmitResult {
            batch_id,
            request_counts: counts,
        })
    }

    /// Poll the status of a submitted batch. Returns the `processing_status` and current
    /// item counts. When `processing_status == "ended"` the batch is complete and results
    /// can be fetched with [`fetch_batch_results`].
    ///
    /// RETRY: a single poll retries transient failures the same way [`Self::complete_api`]
    /// does. The CALLER (`ai_audit::run_passes_batch`'s poll loop) additionally tolerates
    /// several consecutive fully-exhausted polls before giving up entirely, since an
    /// hours-long batch must not die because of one bad polling window after the tokens
    /// are already spent — see that function's `poll_batch_until_ended` helper.
    pub async fn poll_batch_status(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        let key = self.api_key.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "batch polling requires an Anthropic API key; {}",
                crate::credentials::API_KEY_FIX_HINT
            )
        })?;
        let make_request = || {
            shared_http_client()
                .get(crate::api_base::anthropic_url(&format!(
                    "/v1/messages/batches/{batch_id}"
                )))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
        };
        let out = crate::retry::execute_traced(make_request, self.sleeper(), "").await?;
        if !(200..300).contains(&out.status) {
            return Err(http_failure("batch poll", out));
        }
        let text = out.body;
        let v: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("parse batch poll: {e}"))?;
        let processing_status = v["processing_status"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let counts = parse_request_counts(&v["request_counts"]);
        Ok(BatchStatus {
            processing_status,
            request_counts: counts,
        })
    }

    /// Ask the provider to cancel a batch (`POST /v1/messages/batches/{id}/cancel`). The batch
    /// moves to `canceling` and then `ended`: items that already finished keep their results (and
    /// their cost), the rest end as `canceled`. Retried like every other batch call.
    pub async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        let key = self.api_key.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "cancelling a batch requires an Anthropic API key; {}",
                crate::credentials::API_KEY_FIX_HINT
            )
        })?;
        let make_request = || {
            shared_http_client()
                .post(crate::api_base::anthropic_url(&format!(
                    "/v1/messages/batches/{batch_id}/cancel"
                )))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
        };
        let out = crate::retry::execute_traced(make_request, self.sleeper(), "").await?;
        if !(200..300).contains(&out.status) {
            return Err(http_failure("batch cancel", out));
        }
        Ok(())
    }

    /// Stream the results of a completed batch from the Anthropic results URL. Each line
    /// of the JSONL response is one `BatchResultRow` keyed by `custom_id`. Callers MUST
    /// call this only after [`poll_batch_status`] reports `processing_status == "ended"`.
    ///
    /// Results arrive UNORDERED — the caller must build a `custom_id -> response` map
    /// (see [`reassemble_batch_results`]) and not rely on line order.
    ///
    /// RETRY: same policy as [`Self::complete_api`] — losing the results fetch after a
    /// batch has already run to completion (tokens spent) would be a pure waste, so this
    /// retries transient failures rather than surfacing immediately.
    pub async fn fetch_batch_results(
        &self,
        batch_id: &str,
        cache_ttl: CacheTtl,
    ) -> anyhow::Result<Vec<BatchResultRow>> {
        let key = self.api_key.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "batch result fetch requires an Anthropic API key; {}",
                crate::credentials::API_KEY_FIX_HINT
            )
        })?;
        let make_request = || {
            shared_http_client()
                .get(crate::api_base::anthropic_url(&format!(
                    "/v1/messages/batches/{batch_id}/results"
                )))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
        };
        let out = crate::retry::execute_traced(make_request, self.sleeper(), "").await?;
        if !(200..300).contains(&out.status) {
            return Err(http_failure("batch results", out));
        }
        parse_batch_results_jsonl(&out.body, cache_ttl)
    }
}

/// Parse the `request_counts` object from a batch API response. Missing fields are zero.
fn parse_request_counts(v: &serde_json::Value) -> BatchRequestCounts {
    BatchRequestCounts {
        processing: v["processing"].as_u64().unwrap_or(0) as u32,
        succeeded: v["succeeded"].as_u64().unwrap_or(0) as u32,
        errored: v["errored"].as_u64().unwrap_or(0) as u32,
        canceled: v["canceled"].as_u64().unwrap_or(0) as u32,
        expired: v["expired"].as_u64().unwrap_or(0) as u32,
    }
}

/// Parse the JSONL results body (one JSON object per line) into a vec of `BatchResultRow`.
/// Robust: malformed lines are skipped (logged at debug), so one bad item never aborts
/// the whole result set. The caller converts this vec into a `custom_id -> response` map
/// via [`reassemble_batch_results`]. `cache_ttl` is the TTL the batch was SUBMITTED with (see
/// [`build_batch_item`]); it prices the cache writes in each row.
pub fn parse_batch_results_jsonl(
    jsonl: &str,
    cache_ttl: CacheTtl,
) -> anyhow::Result<Vec<BatchResultRow>> {
    let mut rows = Vec::new();
    for line in jsonl.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            // Malformed lines are rare (Anthropic's JSONL is well-formed); log at debug
            // level via eprintln only in debug builds to avoid noise in prod.
            #[cfg(debug_assertions)]
            crate::print::errln!("[camerata-llm] skipping malformed batch result line: {line}");
            continue;
        };
        let custom_id = match v["custom_id"].as_str() {
            Some(s) => s.to_string(),
            None => {
                #[cfg(debug_assertions)]
                crate::print::errln!(
                    "[camerata-llm] batch result line missing custom_id, skipping"
                );
                continue;
            }
        };
        let result_type = v["result"]["type"].as_str().unwrap_or("error");
        if result_type == "succeeded" {
            // The response mirrors the /v1/messages response shape.
            let msg = &v["result"]["message"];
            if let Some(refusal) = refusal_error_billed(
                msg,
                msg["model"].as_str().unwrap_or(""),
                "api/batch",
                PriceBasis::batch(cache_ttl),
            ) {
                // A refusal is a failed item, never an empty answer: no response, so the
                // reassembler reports it missing and the pass is disclosed as failed. Its
                // usage is kept: the item was billed.
                rows.push(BatchResultRow {
                    custom_id,
                    response: None,
                    error: Some(refusal.to_string()),
                    billed: refusal_billed(&refusal).cloned(),
                });
                continue;
            }
            let model_id = msg["model"].as_str().unwrap_or("");
            rows.push(BatchResultRow {
                custom_id,
                response: Some(messages_response(
                    msg,
                    model_id,
                    "api/batch",
                    PriceBasis::batch(cache_ttl),
                )),
                error: None,
                billed: None,
            });
        } else {
            let error_msg = batch_error_text(&v["result"]["error"], result_type);
            rows.push(BatchResultRow {
                custom_id,
                response: None,
                error: Some(error_msg),
                billed: None,
            });
        }
    }
    Ok(rows)
}

/// The text of an errored batch row. The Message Batches API nests it:
/// `error: {type: "error", error: {type: "<kind>", message: "..."}}`. The inner kind is kept in
/// the text (`<kind>: <message>`) so the failure classifier sees `billing_error` and the like. A
/// flat `error.message` still reads; otherwise the result type stands in.
fn batch_error_text(error: &serde_json::Value, result_type: &str) -> String {
    let inner = &error["error"];
    if let Some(msg) = inner["message"].as_str() {
        return match inner["type"].as_str() {
            Some(kind) => format!("{kind}: {msg}"),
            None => msg.to_string(),
        };
    }
    error["message"].as_str().unwrap_or(result_type).to_string()
}

/// The batch results keyed by `custom_id`: the answers, and the per-item reason for every
/// item that has none (errored, expired, canceled, or REFUSED).
#[derive(Debug, Default)]
pub struct BatchResults {
    pub responses: std::collections::HashMap<String, LlmResponse>,
    /// `custom_id -> reason` for each row without a response. A caller that finds an item in
    /// neither map reports it as missing from the results; one that finds it here reports the
    /// real reason (a refusal reads as a refusal).
    pub errors: std::collections::HashMap<String, String>,
    /// `custom_id -> usage` for failed items that were nevertheless BILLED (a refusal). A caller
    /// that meters spend counts these before reporting the failure.
    pub billed: std::collections::HashMap<String, LlmResponse>,
}

impl BatchResults {
    /// Fold another sub-batch's results into this one.
    pub fn extend(&mut self, other: BatchResults) {
        self.responses.extend(other.responses);
        self.errors.extend(other.errors);
        self.billed.extend(other.billed);
    }
}

/// Build the `custom_id -> LlmResponse` map (and the `custom_id -> reason` map for failed
/// items) from a flat list of `BatchResultRow`s (the unordered JSONL stream from
/// [`Llm::fetch_batch_results`]).
///
/// This is the KEY STEP that undoes the unordered delivery: the caller assigned
/// deterministic `custom_id`s of the form `c{ci}-b{bi}` when building the batch, and this
/// lets it look up each (ci, bi) pair's outcome in O(1).
pub fn reassemble_batch_results(rows: Vec<BatchResultRow>) -> BatchResults {
    let mut out = BatchResults::default();
    for r in rows {
        match (r.response, r.error) {
            (Some(resp), _) => {
                out.responses.insert(r.custom_id, resp);
            }
            (None, Some(err)) => {
                if let Some(billed) = r.billed {
                    out.billed.insert(r.custom_id.clone(), billed);
                }
                out.errors.insert(r.custom_id, err);
            }
            (None, None) => {}
        }
    }
    out
}
