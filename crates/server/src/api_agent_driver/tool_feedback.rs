use super::*;

// ─── the loop ────────────────────────────────────────────────────────────────

/// The agentic tool-use loop. Factored out of the `impl AgentDriver` to keep the
/// impl block thin and the logic easy to test.
pub(super) async fn run_loop(
    driver: &ApiAgentDriver,
    role: &Role,
    task: &str,
) -> anyhow::Result<AgentOutcome> {
    // Build the initial messages array: system (if any) + first user turn.
    let system_prompt = build_system_prompt(role, &driver.model);
    // Tool schemas are produced in the wire shape this driver speaks: OpenAI-shaped
    // (`function`) for OpenRouter, Anthropic-shaped (`input_schema`) for Anthropic. The
    // allowlist (which tools exist) is identical; only the JSON envelope differs.
    let tool_schemas = build_tool_schemas_for(driver.orchestrator, driver.shape);

    // Conversation history: starts with just the user task.
    let mut messages: Vec<Value> = vec![serde_json::json!({
        "role": "user",
        "content": task,
    })];

    let mut denials: Vec<String> = Vec::new();
    let mut total_cost_usd: f64 = 0.0;
    let mut final_result = String::new();
    let mut iteration = 0usize;
    // Per-loop bust flag: starts from the driver's initial value, then resets after use.
    // The driver's `bust_cache` flag is read ONCE at loop entry so a mid-loop
    // `bust_cache_on_next_call` call (from outside this future) doesn't race.
    let mut bust_cache_this_turn = driver.bust_cache;

    loop {
        if iteration >= driver.max_turns {
            // Cap hit: return what we have, mark INCOMPLETE.
            if final_result.trim().is_empty() {
                final_result = format!(
                    "INCOMPLETE: hit the {}-turn iteration cap without a final response.",
                    driver.max_turns
                );
            }
            break;
        }
        iteration += 1;

        // The spend limit: asked BEFORE every request, so a run that has spent its limit (or
        // whose next request could pass it) sends nothing more.
        // The reservation it returns holds this request's ceiling against the limit until the
        // turn is recorded below (atomic admission: concurrent children share the meter).
        let reservation = match driver.spend.admit(&driver.model, || {
            request_ceiling_usd(
                &driver.model,
                system_prompt.as_deref(),
                &messages,
                &tool_schemas,
            )
        }) {
            Ok(reservation) => reservation,
            Err(reason) => {
                final_result = format!(
                    "INCOMPLETE: {reason}; the run stopped before turn {iteration}, so the work \
                     may be unfinished."
                );
                break;
            }
        };

        // LIFECYCLE-7: beat the liveness heartbeat once per turn. The API loop has no
        // per-line output stream (unlike the CLI driver), so a multi-turn run that is
        // healthily grinding through provider calls would otherwise look idle. Firing here
        // keeps `last_activity_ms` fresh across the whole run.
        if let Some(cb) = driver.on_activity.as_ref() {
            cb();
        }

        // ── Call the provider ──────────────────────────────────────────────
        let resp = match call_provider(
            driver,
            system_prompt.as_deref(),
            &messages,
            &tool_schemas,
            bust_cache_this_turn,
        )
        .await
        {
            Ok(resp) => resp,
            // A model REFUSAL mid-run is not a broken call: the earlier turns already did
            // (and paid for) real work. End the run with an explicit refused outcome that
            // keeps the cost and the assistant output so far, instead of discarding it all.
            Err(e) if crate::llm::is_refusal(&e) => {
                // The refused call was billed too: its cost belongs in the run's total.
                if let Some(billed) = crate::llm::refusal_billed(&e) {
                    let cost = price_turn(driver, billed);
                    driver.spend.record(turn_cost(driver, billed, cost));
                    if let Some(c) = cost {
                        total_cost_usd += c;
                    }
                }
                final_result = refused_result(iteration, &messages);
                break;
            }
            Err(e) => {
                // A call that timed out may still have been billed, and nothing came back to
                // price it from: it counts at its cost cap, the request ceiling. A failure that
                // never reached the model (a 400, a refused connection) was not billed.
                if is_timeout_error(&e) {
                    let ceiling = request_ceiling_usd(
                        &driver.model,
                        system_prompt.as_deref(),
                        &messages,
                        &tool_schemas,
                    );
                    driver.spend.record(TurnCost {
                        agent: driver.agent_label.clone(),
                        model: driver.model.clone(),
                        input_tokens: None,
                        output_tokens: None,
                        cache_read_input_tokens: 0,
                        cache_creation_input_tokens: 0,
                        cost_usd: ceiling,
                    });
                }
                return Err(e)
                    .with_context(|| format!("provider call failed on iteration {iteration}"));
            }
        };
        // Cache-bust is one-shot: reset after use so subsequent turns use cached responses.
        bust_cache_this_turn = false;

        // CACHE-HIT LOGGING (prefix-stability verification): log the effective prompt-cache hit
        // ratio for this call so the geological layering is verifiable in practice. If the stable
        // Layer-1/Layer-2 prefix is holding, this climbs toward 1.0 after the first turn; a ratio
        // stuck near 0 across turns signals the prefix is churning. Only logged when the backend
        // reported input-token usage (the CLI/stub paths report none and are silently skipped).
        if let Some(ratio) = resp.cache_hit_ratio() {
            crate::print::errln!(
                "[camerata-server/api-agent] turn {iteration} cache-hit {:.0}% (read={} creation={} input={}) session={}",
                ratio * 100.0,
                resp.cache_read_input_tokens,
                resp.cache_creation_input_tokens,
                resp.input_tokens.unwrap_or(0),
                driver.session_id,
            );
        }

        // Price the turn (the provider's own figure when it gave one, else the model
        // registry's list price for the reported tokens), record it against the run's meter,
        // and add it to this driver's total.
        let turn = price_turn(driver, &resp);
        driver.spend.record(turn_cost(driver, &resp, turn));
        // Recorded: the real cost now stands where the reserved ceiling was. Released before
        // the tools run, so a long delegate does not hold the limit against its own children.
        drop(reservation);
        if let Some(c) = turn {
            total_cost_usd += c;
        }

        // ── Parse the response ─────────────────────────────────────────────
        let parsed = parse_response(&resp);

        match parsed {
            ParsedResponse::FinalText(text) => {
                final_result = text;
                // Append the assistant turn to history (for correctness, even though we stop).
                messages.push(serde_json::json!({
                    "role": "assistant",
                    "content": final_result.clone(),
                }));
                break;
            }
            ParsedResponse::ToolCalls {
                raw_assistant_msg,
                calls,
            } => {
                if calls.is_empty() {
                    // Model returned an assistant message with no tool calls and no text.
                    // Stop loop; return empty result.
                    break;
                }

                // Append the assistant's tool-call turn to history.
                messages.push(raw_assistant_msg);

                // ── Execute each tool call ─────────────────────────────────
                // Collect `(tool_use_id, result_text)` pairs; the per-shape append below
                // turns them into the right wire format.
                let mut results: Vec<(String, String)> = Vec::new();

                for invocation in calls {
                    let (result_text, denial) = execute_tool(driver, role, &invocation).await;

                    if let Some(d) = denial {
                        denials.push(d);
                    }

                    results.push((invocation.id, result_text));
                }

                // Append the tool results in the shape the provider expects so the
                // multi-turn conversation stays valid:
                // - OpenAI/OpenRouter: one `{role:"tool", tool_call_id, content}` message
                //   per result.
                // - Anthropic: a SINGLE user message whose content is an array of
                //   `{type:"tool_result", tool_use_id, content}` blocks (all results in one
                //   message — the Anthropic API rejects split/`role:"tool"` shapes).
                append_tool_results(&mut messages, driver.shape, &results);
            }
        }
    }

    Ok(AgentOutcome {
        // Use the stable driver session_id so the outcome is traceable across multi-turn runs.
        session_id: driver.session_id.clone(),
        result: final_result,
        cost_usd: if total_cost_usd > 0.0 {
            Some(total_cost_usd)
        } else {
            None
        },
        denials,
    })
}

/// The outcome text for a run the model refused part-way: it starts with `INCOMPLETE:` (the
/// marker delegates and fan-out already read as "this work did not finish", so a parent never
/// mistakes it for a result), names the refusal and the turn it happened on, and carries every
/// piece of assistant text produced before it so nothing the run already did is lost.
fn refused_result(turn: usize, messages: &[Value]) -> String {
    let mut partial: Vec<String> = Vec::new();
    for m in messages.iter().filter(|m| m["role"] == "assistant") {
        match &m["content"] {
            Value::String(t) if !t.trim().is_empty() => partial.push(t.clone()),
            Value::Array(blocks) => {
                for b in blocks.iter().filter(|b| b["type"] == "text") {
                    if let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty()) {
                        partial.push(t.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = format!(
        "INCOMPLETE: the model REFUSED the request (stop_reason: refusal) on turn {turn}; \
         the run ended there."
    );
    if !partial.is_empty() {
        out.push_str("\n\nAssistant output before the refusal:\n");
        out.push_str(&partial.join("\n\n"));
    }
    out
}

// ─── tool-result feedback (per-shape) ──────────────────────────────────────────

/// Append the executed tool results to `messages` in the wire shape `shape` requires.
///
/// - [`ApiShape::OpenRouter`] (OpenAI-compatible): each result becomes its own
///   `{role:"tool", tool_call_id, content}` message.
/// - [`ApiShape::Anthropic`]: all results go into ONE `{role:"user", content:[...]}`
///   message whose content is an array of `{type:"tool_result", tool_use_id, content}`
///   blocks. The Anthropic Messages API requires every tool_use from the preceding
///   assistant turn to be answered by a tool_result in the immediately following user
///   message; a `role:"tool"` message or split user messages are rejected.
pub(crate) fn append_tool_results(
    messages: &mut Vec<Value>,
    shape: ApiShape,
    results: &[(String, String)],
) {
    match shape {
        ApiShape::OpenRouter => {
            for (id, text) in results {
                messages.push(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": id,
                    "content": text,
                }));
            }
        }
        ApiShape::Anthropic => {
            let blocks: Vec<Value> = results
                .iter()
                .map(|(id, text)| {
                    serde_json::json!({
                        "type": "tool_result",
                        "tool_use_id": id,
                        "content": text,
                    })
                })
                .collect();
            messages.push(serde_json::json!({
                "role": "user",
                "content": blocks,
            }));
        }
    }
}
