use super::*;

#[test]
fn nul_safe_strips_nul_bytes_so_cli_spawn_never_fails() {
    // A stray NUL anywhere in the prompt/system would make std::process reject
    // the arg ("nul byte found in provided data") and break the CLI call.
    assert_eq!(nul_safe("hel\0lo"), "hello");
    assert_eq!(nul_safe("\0lead\0\0and trail\0"), "leadand trail");
}

#[test]
fn nul_safe_leaves_clean_text_untouched() {
    let s = "a normal system prompt with newlines\nand unicode \u{2014} ok";
    assert_eq!(nul_safe(s), s);
}

#[test]
fn with_repo_read_binds_dir_and_default_is_none() {
    let req = LlmRequest::new("hi").with_repo_read("/tmp/repo");
    assert_eq!(
        req.repo_read_dir.as_deref(),
        Some(std::path::Path::new("/tmp/repo"))
    );
    // Empty path is treated as None (no read window).
    assert!(LlmRequest::new("hi")
        .with_repo_read("")
        .repo_read_dir
        .is_none());
    // Default request leaves the lockdown in place (repo_read_dir None).
    assert!(LlmRequest::new("hi").repo_read_dir.is_none());
}

#[test]
fn read_only_tools_contain_no_writers() {
    for t in READ_ONLY_TOOLS {
        assert!(["Read", "Glob", "Grep", "LS"].contains(t));
    }
    for forbidden in ["Write", "Edit", "Bash", "Task", "MultiEdit", "NotebookEdit"] {
        assert!(!READ_ONLY_TOOLS.contains(&forbidden));
    }
}

#[test]
fn resolve_backend_cli_is_always_quiet_regardless_of_key() {
    // `Cli` never depends on key presence — it's the zero-setup subscription path.
    assert_eq!(
        resolve_backend(ProjectBackend::Cli, true),
        BackendResolution::Cli
    );
    assert_eq!(
        resolve_backend(ProjectBackend::Cli, false),
        BackendResolution::Cli
    );
}

#[test]
fn resolve_backend_api_with_key_resolves_api() {
    assert_eq!(
        resolve_backend(ProjectBackend::Api, true),
        BackendResolution::Api
    );
}

#[test]
fn resolve_backend_api_without_key_blocks_never_falls_back_to_cli() {
    match resolve_backend(ProjectBackend::Api, false) {
        BackendResolution::Blocked { message } => {
            assert!(message.contains("Anthropic API"), "message: {message}");
        }
        other => panic!("expected Blocked, got {other:?}"),
    }
}

#[test]
#[serial_test::serial(process_env)]
fn for_backend_carries_the_explicit_key_and_never_reads_env() {
    let _env = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-ant-env-must-not-leak");
    let with_key = Llm::for_backend(Backend::Api, Some("sk-ant-explicit".to_string()));
    assert_eq!(with_key.api_key(), Some("sk-ant-explicit"));
    // No explicit key means no key: the constructor never falls back to env itself.
    assert_eq!(Llm::for_backend(Backend::Api, None).api_key(), None);
    // Blank is absent.
    assert_eq!(
        Llm::for_backend(Backend::Api, Some("  ".to_string())).api_key(),
        None
    );
    assert_eq!(Llm::from_env().api_key(), None);
}

#[test]
#[serial_test::serial(process_env)]
fn for_backend_never_reads_camerata_llm_backend() {
    // The old env-driven axis is gone: setting CAMERATA_LLM_BACKEND=api must NOT change
    // the explicitly-requested backend on the built `Llm`.
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_LLM_BACKEND", "api");
    let llm = Llm::for_backend(Backend::Cli, None);
    assert_eq!(
        llm.backend,
        Backend::Cli,
        "explicit Cli must win over any env var"
    );
}

#[test]
fn the_request_model_is_the_only_model() {
    let llm = Llm {
        vendor: Vendor::Anthropic,
        backend: Backend::Cli,
        api_key: None,
        ledger: None,
        sessions: None,
        sleeper: None,
        messages_url: None,
        turn_progress: None,
    };
    // A request that names no model is refused, never filled in.
    let err = llm
        .model_for(&LlmRequest::new("hi"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("names no model"), "{err}");
    assert!(llm
        .model_for(&LlmRequest::new("hi").with_model("  "))
        .is_err());
    // The model it names is the one that runs.
    assert_eq!(
        llm.model_for(&LlmRequest::new("hi").with_model("claude-opus-5"))
            .unwrap(),
        "claude-opus-5"
    );
}

/// `CAMERATA_LLM_MODEL` used to fill in a request that named no model (a local `.env` line
/// sent a paid run to an unpriced id). It is ignored now: set to anything, a request with no
/// model is still refused and one that names a model runs on exactly that model.
#[test]
#[serial_test::serial(process_env)]
fn camerata_llm_model_in_the_environment_is_ignored() {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_LLM_MODEL", "env-picked-model");
    let llm = Llm::for_backend(Backend::Cli, None);
    let err = llm
        .model_for(&LlmRequest::new("hi"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("names no model"), "{err}");
    assert!(!err.contains("env-picked-model"), "{err}");
    assert_eq!(
        llm.model_for(&LlmRequest::new("hi").with_model("claude-sonnet-5-5"))
            .unwrap(),
        "claude-sonnet-5-5"
    );
}

#[test]
fn request_builder() {
    let r = LlmRequest::new("do it")
        .with_system("be terse")
        .with_model("claude-opus-5")
        .with_max_tokens(100);
    assert_eq!(r.prompt, "do it");
    assert_eq!(r.system.as_deref(), Some("be terse"));
    assert_eq!(r.model, "claude-opus-5");
    assert_eq!(r.max_tokens, 100);
    assert!(r.cache_breakpoints.is_empty(), "caching off by default");
}

/// A warm call's body is the batch item's `params`, field for field.
#[test]
fn a_warm_calls_body_is_the_batch_items_params_field_for_field() {
    for model in ["claude-sonnet-5-5", "claude-opus-5-5", "claude-haiku-5-5"] {
        let req = LlmRequest::new("SHARED PREFIX. the tail")
            .with_system("the system text")
            .with_model(model)
            .with_max_tokens(1024)
            .with_effort("low")
            .with_response_schema(two_field_schema())
            .with_cache_prefix_len("SHARED PREFIX. ".len());
        let ttl = CacheTtl::OneHour;
        let item = build_batch_item("x", &req, model, ttl);
        let want = serde_json::to_value(&item.params).unwrap();
        let warm = req.clone().with_cache_ttl(ttl);
        let (body, got_ttl) = realtime_body(&warm, model);
        assert_eq!(got_ttl, ttl);
        for field in ["model", "max_tokens", "system", "messages", "output_config"] {
            assert_eq!(body[field], want[field], "{model}: field {field}");
        }
        assert_eq!(
            body["messages"][0]["content"][0]["cache_control"]["ttl"],
            "1h"
        );
        // Nothing else: no `thinking`, nothing the batch item does not carry.
        let mut keys: Vec<_> = body.as_object().unwrap().keys().cloned().collect();
        let mut want_keys: Vec<_> = want
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, _)| k.clone())
            .collect();
        keys.sort();
        want_keys.sort();
        assert_eq!(keys, want_keys, "{model}");
        // The ordinary real-time body is a different thing (it asks for thinking).
        let (plain, _) = realtime_body(&req, model);
        if crate::model_registry::accepts_effort(model) {
            assert!(plain.get("thinking").is_some(), "{model}");
        }
    }
}

#[test]
fn cache_prefix_len_builder() {
    // Normal case: prefix len < prompt len -> stored as the single breakpoint.
    let r = LlmRequest::new("hello world").with_cache_prefix_len(5);
    assert_eq!(r.cache_breakpoints, vec![5]);

    // Oversized (>= prompt len): dropped entirely — a breakpoint at (or past) the end
    // of the prompt would leave the trailing block empty, which the API rejects, so
    // this must degenerate to "no caching" rather than silently rewriting the offset.
    let r2 = LlmRequest::new("hi").with_cache_prefix_len(999);
    assert!(
        r2.cache_breakpoints.is_empty(),
        "out-of-range breakpoint is dropped, not clamped"
    );

    // Zero is a no-op: caching stays disabled.
    let r3 = LlmRequest::new("hi").with_cache_prefix_len(0);
    assert!(r3.cache_breakpoints.is_empty(), "zero prefix = no caching");

    // Prefix == prompt length: also dropped (whole prompt as prefix leaves an empty
    // suffix block) — same "no caching" degeneration as the oversized case.
    let r4 = LlmRequest::new("exact").with_cache_prefix_len(5);
    assert!(
        r4.cache_breakpoints.is_empty(),
        "prefix == prompt length is dropped, not stored"
    );
}

#[test]
fn cache_breakpoints_builder_sorts_dedups_and_filters() {
    // Unsorted, duplicate, and out-of-range (0 and >= len) inputs all get cleaned up.
    let prompt = "0123456789"; // len 10
    let r = LlmRequest::new(prompt).with_cache_breakpoints(vec![7, 3, 3, 0, 10, 999, 7]);
    assert_eq!(
        r.cache_breakpoints,
        vec![3, 7],
        "sorted, deduped, degenerate offsets dropped"
    );

    // Multi-byte UTF-8: a breakpoint landing mid-character snaps down to the previous
    // char boundary rather than panicking on a non-boundary slice.
    let multibyte = "café123"; // 'é' is 2 bytes, starting at byte 3
                               // Byte 4 is inside 'é' (bytes 3-4); snapping down lands on byte 3.
    let r2 = LlmRequest::new(multibyte).with_cache_breakpoints(vec![4]);
    assert_eq!(
        r2.cache_breakpoints,
        vec![3],
        "mid-character offset snaps to the char boundary"
    );
}

// `LlmResponse::cache_hit_ratio` tests moved to
// `camerata_api_types::llm::tests` along with the struct + its impl.

#[test]
fn usage_tokens_parses_cache_fields() {
    // Full usage object including both cache fields.
    let usage = serde_json::json!({
        "input_tokens": 100,
        "output_tokens": 50,
        "cache_read_input_tokens": 200,
        "cache_creation_input_tokens": 30
    });
    let (inp, out, cr, cc) = usage_tokens(&usage);
    // input = base + cache_read + cache_creation = 100 + 200 + 30 = 330
    assert_eq!(inp, Some(330), "input folds in cache fields");
    assert_eq!(out, Some(50));
    assert_eq!(cr, 200, "cache_read surfaced separately");
    assert_eq!(cc, 30, "cache_creation surfaced separately");

    // Missing cache fields -> defaults to zero (no panic).
    let usage2 = serde_json::json!({"input_tokens": 10, "output_tokens": 5});
    let (inp2, out2, cr2, cc2) = usage_tokens(&usage2);
    assert_eq!(inp2, Some(10));
    assert_eq!(out2, Some(5));
    assert_eq!(cr2, 0);
    assert_eq!(cc2, 0);

    // Absent input_tokens -> None (not zero).
    let usage3 = serde_json::json!({"output_tokens": 5});
    let (inp3, _out3, _cr3, _cc3) = usage_tokens(&usage3);
    assert_eq!(inp3, None, "missing input_tokens stays None");
}

#[test]
fn compute_cost_prices_cache_components_separately() {
    // opus: price_in 5, price_out 25 ($/Mtok) — the registry's live Anthropic list price
    // (see crate::model_registry::CLAUDE_REGISTRY_MODELS). input folds cache fields
    // (base 100, read 200, creation 30 -> 330); fresh input is 100.
    let cost = compute_cost_usd("claude-opus-5", Some(330), Some(50), 200, 30, five_min())
        .expect("priced model");
    // 100*5 (fresh) + 200*5*0.1 (read) + 30*5*1.25 (creation) + 50*25 (out) = 1837.5
    let expected =
        (100.0 * 5.0 + 200.0 * 5.0 * 0.1 + 30.0 * 5.0 * 1.25 + 50.0 * 25.0) / 1_000_000.0;
    assert!(
        (cost - expected).abs() < 1e-12,
        "cost={cost} expected={expected}"
    );
    // The naive fold-everything-at-full-input rate would over-bill.
    let naive = (330.0 * 5.0 + 50.0 * 25.0) / 1_000_000.0;
    assert!(
        cost < naive,
        "cached reads must not be billed at full input rate"
    );

    // No cache tokens -> matches the plain input*price formula.
    let plain = compute_cost_usd("claude-opus-5", Some(100), Some(50), 0, 0, five_min()).unwrap();
    assert!((plain - (100.0 * 5.0 + 50.0 * 25.0) / 1_000_000.0).abs() < 1e-12);

    // Unknown model or missing counts -> None.
    assert!(compute_cost_usd("nope", Some(1), Some(1), 0, 0, five_min()).is_none());
    assert!(compute_cost_usd("claude-opus-5", None, Some(1), 0, 0, five_min()).is_none());
}

fn five_min() -> PriceBasis {
    PriceBasis {
        batch: false,
        cache_ttl: CacheTtl::FiveMinutes,
    }
}

/// The published ratios, each pinned on its own so a wrong constant cannot hide behind a
/// sum: opus is $5 in / $25 out per Mtok. One million of each token kind makes the
/// expected dollars read straight off the price.
#[test]
fn compute_cost_applies_the_published_price_ratios() {
    const M: u64 = 1_000_000;
    let cost = |input: u64, output: u64, read: u64, write: u64, basis: PriceBasis| {
        compute_cost_usd(
            "claude-opus-5",
            Some(input + read + write),
            Some(output),
            read,
            write,
            basis,
        )
        .expect("priced model")
    };
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
    let hour = PriceBasis {
        batch: false,
        cache_ttl: CacheTtl::OneHour,
    };

    // 5-minute cache write: 1.25x input.
    close(cost(0, 0, 0, M, five_min()), 5.0 * 1.25);
    // 1-hour cache write: 2x input.
    close(cost(0, 0, 0, M, hour), 5.0 * 2.0);
    // Cache read: 0.1x input, at either TTL.
    close(cost(0, 0, M, 0, five_min()), 5.0 * 0.1);
    close(cost(0, 0, M, 0, hour), 5.0 * 0.1);
    // Plain input and output are at list price; the TTL does not touch them.
    close(cost(M, 0, 0, 0, hour), 5.0);
    close(cost(0, M, 0, 0, hour), 25.0);

    // A batch item is half price on EVERYTHING: input, output, cache write, cache read.
    let batch_5m = PriceBasis::batch(CacheTtl::FiveMinutes);
    let batch_1h = PriceBasis::batch(CacheTtl::OneHour);
    close(cost(M, 0, 0, 0, batch_5m), 5.0 * 0.5);
    close(cost(0, M, 0, 0, batch_5m), 25.0 * 0.5);
    close(cost(0, 0, 0, M, batch_5m), 5.0 * 1.25 * 0.5);
    close(cost(0, 0, 0, M, batch_1h), 5.0 * 2.0 * 0.5);
    close(cost(0, 0, M, 0, batch_1h), 5.0 * 0.1 * 0.5);

    // The same usage, every basis: batch is exactly half of real-time at the same TTL.
    let real = cost(3 * M, 2 * M, 4 * M, M, hour);
    let batch = cost(3 * M, 2 * M, 4 * M, M, batch_1h);
    close(batch, real * 0.5);
}

/// A batch row is priced as a batch row, at the TTL the batch was submitted with: the
/// number the product prints must be what the API bills.
#[test]
fn a_batch_result_row_is_priced_at_the_batch_discount_and_its_submitted_ttl() {
    let line = serde_json::json!({
        "custom_id": "c0-b0",
        "result": {"type": "succeeded", "message": {
            "model": "claude-opus-5",
            "content": [{"type": "text", "text": "{}"}],
            "stop_reason": "end_turn",
            "usage": {
                "input_tokens": 1_000_000u64,
                "output_tokens": 1_000_000u64,
                "cache_creation_input_tokens": 1_000_000u64,
                "cache_read_input_tokens": 0u64,
            },
        }},
    })
    .to_string();
    // fresh 1M + write 1M at the TTL + output 1M, then halved.
    let price = |ttl| {
        parse_batch_results_jsonl(&line, ttl).unwrap()[0]
            .response
            .as_ref()
            .unwrap()
            .cost_usd
            .unwrap()
    };
    assert!((price(CacheTtl::OneHour) - (5.0 + 5.0 * 2.0 + 25.0) * 0.5).abs() < 1e-9);
    assert!((price(CacheTtl::FiveMinutes) - (5.0 + 5.0 * 1.25 + 25.0) * 0.5).abs() < 1e-9);
}

// Regression for the stale-pricing bug: the rates the billing path uses (and everything
// built on them, `compute_cost_usd`, the usage ledger's cost fallback, and the legacy
// `/api/models` list) must agree EXACTLY with the live registry, never a second
// hand-maintained number. Locks Opus's price at the registry's $5/$25 rather than the old
// $15/$75.
#[test]
fn billing_rates_match_the_live_model_registry_exactly() {
    for reg in crate::model_registry::CLAUDE_REGISTRY_MODELS {
        let r = crate::model_registry::rates_for(reg.id, 0).unwrap_or_else(|| {
            panic!(
                "rates_for must resolve every registry model id, missing {}",
                reg.id
            )
        });
        assert!(
            (r.input * 1e6 - reg.price_in).abs() < 1e-9,
            "{} input rate must match the registry",
            reg.id
        );
        assert!(
            (r.output * 1e6 - reg.price_out).abs() < 1e-9,
            "{} output rate must match the registry",
            reg.id
        );
    }
    let r = crate::model_registry::rates_for("claude-opus-5", 0).unwrap();
    assert!(
        (r.input * 1e6 - 5.0).abs() < 1e-9 && (r.output * 1e6 - 25.0).abs() < 1e-9,
        "Opus must price at the current $5/$25, not the stale $15/$75"
    );
}

// ---- the billing path prices through the registry's per-model rates ------------------------

fn usd(model: &str, usage: CallUsage, basis: PriceBasis) -> f64 {
    usage_cost_usd(model, &usage, basis).expect("priced model")
}

pub(super) fn rt() -> PriceBasis {
    PriceBasis {
        batch: false,
        cache_ttl: CacheTtl::FiveMinutes,
    }
}

/// Fable 5.1 reads cache at $0.25/M (0.025x), not the usual 0.1x ($1.00/M).
#[test]
fn fable_5_1_cache_reads_bill_at_its_own_rate() {
    // 1M prompt tokens, all of them cache reads, 0 output: $0.25.
    let c = usd(
        "claude-fable-5-1",
        CallUsage {
            input: Some(1_000_000),
            output: Some(0),
            cache_read: 1_000_000,
            ..Default::default()
        },
        rt(),
    );
    assert!((c - 0.25).abs() < 1e-9, "got {c}");
    // The same usage on Fable 5 (no override) is the 0.1x default.
    let legacy = usd(
        "claude-fable-5",
        CallUsage {
            input: Some(1_000_000),
            output: Some(0),
            cache_read: 1_000_000,
            ..Default::default()
        },
        rt(),
    );
    assert!((legacy - 1.0).abs() < 1e-9, "got {legacy}");
}

/// Haiku 5.5: a prompt above 100K tokens moves the WHOLE request to the higher tier.
#[test]
fn haiku_5_5_bills_the_long_prompt_tier_above_100k() {
    let at = |input: u64| {
        usd(
            "claude-haiku-5-5",
            CallUsage {
                input: Some(input),
                output: Some(1_000_000),
                ..Default::default()
            },
            rt(),
        )
    };
    // 100K prompt: 0.1M * $0.10 + 1M * $0.50.
    assert!(
        (at(100_000) - (0.01 + 0.50)).abs() < 1e-9,
        "{}",
        at(100_000)
    );
    // 100,001 prompt tokens: every token at $0.50 / $2.50.
    let long = at(100_001);
    assert!(
        (long - (100_001.0 * 0.50 / 1e6 + 2.50)).abs() < 1e-9,
        "{long}"
    );
}

/// Cache writes split by TTL when the API says how many were 1-hour writes; otherwise the
/// request's TTL decides.
#[test]
fn cache_writes_split_by_the_apis_one_hour_count() {
    let usage = |one_hour: Option<u64>| CallUsage {
        input: Some(1_000_000),
        output: Some(0),
        cache_creation: 1_000_000,
        cache_creation_1h: one_hour,
        ..Default::default()
    };
    // Opus 5.5 is $4/M: 5m write 1.25x = $5, 1h write 2x = $8.
    let all_5m = usd("claude-opus-5-5", usage(None), rt());
    assert!((all_5m - 5.0).abs() < 1e-9, "{all_5m}");
    let half = usd("claude-opus-5-5", usage(Some(500_000)), rt());
    assert!((half - (2.5 + 4.0)).abs() < 1e-9, "{half}");
    let all_1h = usd(
        "claude-opus-5-5",
        usage(None),
        PriceBasis {
            batch: false,
            cache_ttl: CacheTtl::OneHour,
        },
    );
    assert!((all_1h - 8.0).abs() < 1e-9, "{all_1h}");
}

/// Through the real response parser: the API's `cache_creation.ephemeral_1h_input_tokens`
/// reaches the cost, and a batch row is halved.
#[test]
fn the_response_parser_prices_the_one_hour_split_and_the_batch_discount() {
    let msg = serde_json::json!({
        "model": "claude-opus-5-5", "content": [], "stop_reason": "end_turn",
        "usage": {
            "input_tokens": 0,
            "cache_creation_input_tokens": 1_000_000,
            "cache_creation": {
                "ephemeral_5m_input_tokens": 500_000,
                "ephemeral_1h_input_tokens": 500_000
            },
            "output_tokens": 1_000_000
        }
    });
    let real = messages_response(&msg, "claude-opus-5-5", "api", rt());
    // 0.5M * $5 + 0.5M * $8 + 1M * $20 = 2.5 + 4 + 20.
    assert!(
        (real.cost_usd.unwrap() - 26.5).abs() < 1e-9,
        "{:?}",
        real.cost_usd
    );
    let batch = messages_response(
        &msg,
        "claude-opus-5-5",
        "api/batch",
        PriceBasis::batch(CacheTtl::OneHour),
    );
    assert!(
        (batch.cost_usd.unwrap() - 13.25).abs() < 1e-9,
        "a batch row is half price: {:?}",
        batch.cost_usd
    );
}

/// Fable 5.2 reads cache at $0.20/M (0.025x of $8).
#[test]
fn fable_5_2_cache_reads_bill_at_its_own_rate() {
    let c = usd(
        "claude-fable-5-2",
        CallUsage {
            input: Some(1_000_000),
            output: Some(0),
            cache_read: 1_000_000,
            ..Default::default()
        },
        rt(),
    );
    assert!((c - 0.20).abs() < 1e-9, "got {c}");
}

/// The 5.2 batch row: $0.20 cache read, then the 0.5x batch discount.
#[test]
fn a_fable_5_2_batch_row_prices_cache_reads_then_halves() {
    let row = r#"{"custom_id":"c0-b0","result":{"type":"succeeded","message":{"model":"claude-fable-5-2","content":[{"type":"text","text":"{}"}],"stop_reason":"end_turn","usage":{"input_tokens":0,"cache_read_input_tokens":1000000,"output_tokens":0}}}}"#;
    let rows = parse_batch_results_jsonl(row, BATCH_CACHE_TTL).unwrap();
    let cost = rows[0].response.as_ref().unwrap().cost_usd.unwrap();
    assert!((cost - 0.10).abs() < 1e-9, "$0.20 x 0.5, got {cost}");
}

/// A batch RESULT row (the JSONL the batch path really parses) for Fable 5.1 with cache
/// reads: per-model cache-read rate, then the 0.5x batch discount.
#[test]
fn a_fable_5_1_batch_row_prices_cache_reads_then_halves() {
    let row = r#"{"custom_id":"c0-b0","result":{"type":"succeeded","message":{"model":"claude-fable-5-1","content":[{"type":"text","text":"{}"}],"stop_reason":"end_turn","usage":{"input_tokens":0,"cache_read_input_tokens":1000000,"output_tokens":0}}}}"#;
    let rows = parse_batch_results_jsonl(row, BATCH_CACHE_TTL).unwrap();
    let cost = rows[0].response.as_ref().unwrap().cost_usd.unwrap();
    assert!((cost - 0.125).abs() < 1e-9, "$0.25 x 0.5, got {cost}");
}

/// A batch row whose echoed model id the registry cannot price is left uncosted by the parser
/// (it cannot know what was requested); priced as the requested model it carries that model's
/// batch price and keeps the echoed id. A row already priced, or one whose requested model is
/// unpriced too, is left alone.
#[test]
fn a_batch_row_echoing_an_unpriced_id_is_priced_as_the_requested_model() {
    let row = r#"{"custom_id":"c0-b0","result":{"type":"succeeded","message":{"model":"claude-sonnet-5-experimental","content":[{"type":"text","text":"{}"}],"stop_reason":"end_turn","usage":{"input_tokens":1000000,"output_tokens":0}}}}"#;
    let rows = parse_batch_results_jsonl(row, BATCH_CACHE_TTL).unwrap();
    let mut resp = rows[0].response.clone().unwrap();
    assert!(
        resp.cost_usd.is_none(),
        "the parser cannot price the echoed id"
    );
    let basis = PriceBasis::batch(BATCH_CACHE_TTL);
    assert_eq!(
        price_as_requested(&mut resp, "claude-sonnet-5", basis).as_deref(),
        Some("claude-sonnet-5-experimental")
    );
    let expected = usd(
        "claude-sonnet-5",
        CallUsage {
            input: Some(1_000_000),
            output: Some(0),
            ..Default::default()
        },
        basis,
    );
    assert!((resp.cost_usd.unwrap() - expected).abs() < 1e-9);
    assert_eq!(
        resp.model, "claude-sonnet-5-experimental",
        "what ran is kept"
    );
    // Already priced: untouched.
    assert!(price_as_requested(&mut resp, "claude-opus-5", basis).is_none());
    assert!((resp.cost_usd.unwrap() - expected).abs() < 1e-9);
    // Requested model unpriced too: still unknown.
    let mut again = rows[0].response.clone().unwrap();
    assert!(price_as_requested(&mut again, "some/other:free", basis).is_none());
    assert!(again.cost_usd.is_none());
    // No request model to fall back to: unknown.
    assert!(price_as_requested(&mut again, "  ", basis).is_none());
}

/// The usage ledger's fallback prices a response with no reported cost through the SAME
/// function (here: Haiku 5.5, 100,001 prompt tokens -> the long-prompt tier).
#[test]
fn the_ledger_fallback_prices_through_the_same_function() {
    let ledger = crate::usage_ledger::UsageLedger::new();
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: String::new(),
        model: "claude-haiku-5-5".to_string(),
        backend: "api".to_string(),
        cost_usd: None,
        input_tokens: Some(100_001),
        output_tokens: Some(0),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    ledger.record("claude-haiku-5-5", &resp);
    let expected = usd(
        "claude-haiku-5-5",
        CallUsage {
            input: Some(100_001),
            output: Some(0),
            ..Default::default()
        },
        PriceBasis::realtime(),
    );
    assert!((ledger.snapshot().total_cost_usd - expected).abs() < 2e-6);
    // An undated alias of a dated entry is priced too, and is "priced" for the spend cap.
    assert!(is_priced("claude-haiku-4-5"));
    assert!(is_priced("claude-opus-5-5-20261001"));
    assert!(!is_priced("some-unlisted-model"));
}

#[test]
fn cli_result_text_rejects_error_shaped_payloads() {
    // Happy path: is_error false, result present.
    let ok = serde_json::json!({"is_error": false, "result": "hello"});
    assert_eq!(cli_result_text(&ok).unwrap(), "hello");
    // is_error:true -> Err even though a result string is present.
    let errored =
        serde_json::json!({"is_error": true, "subtype": "error_max_turns", "result": "partial"});
    assert!(
        cli_result_text(&errored).is_err(),
        "is_error=true must fail"
    );
    // Absent result -> Err.
    let no_result = serde_json::json!({"is_error": false, "subtype": "success"});
    assert!(
        cli_result_text(&no_result).is_err(),
        "missing result must fail"
    );
}

#[test]
fn models_list_has_known_ids() {
    let list = models();
    assert!(list.iter().any(|m| m.id == "claude-opus-5"));
    assert!(list.iter().any(|m| m.id == DEFAULT_MODEL));
    // Every model is tagged with a vendor (the agent-agnostic axis).
    assert!(list.iter().all(|m| !m.vendor.is_empty()));
}

#[test]
fn vendor_parsing_defaults_to_anthropic() {
    assert_eq!(Vendor::parse(Some("openai")), Vendor::OpenAi);
    assert_eq!(Vendor::parse(Some("Google")), Vendor::Google);
    assert_eq!(Vendor::parse(Some("gemini")), Vendor::Google);
    assert_eq!(Vendor::parse(Some("anthropic")), Vendor::Anthropic);
    assert_eq!(Vendor::parse(None), Vendor::Anthropic);
    assert_eq!(Vendor::parse(Some("nonsense")), Vendor::Anthropic);
}

#[tokio::test]
async fn unwired_vendor_fails_clearly_without_calling_out() {
    let llm = Llm {
        vendor: Vendor::OpenAi,
        backend: Backend::Api,
        api_key: None,
        ledger: None,
        sessions: None,
        sleeper: None,
        messages_url: None,
        turn_progress: None,
    };
    let err = llm
        .complete(LlmRequest::new("hi").with_model("claude-sonnet-5-5"))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not wired yet"));
}

// ── Message Batches (#61) ──────────────────────────────────────────────────────

/// The API request bodies Camerata sends carry no `tools` (and no `tool_choice`): a model
/// reading client code is given text to answer, never a tool to call. `LlmRequest` has no
/// field that could add one; this pins the wire shape of both the Messages and the Batches
/// paths so a future field cannot add one silently.
#[test]
fn api_request_bodies_never_carry_tools() {
    let req = LlmRequest::new("review this code")
        .with_model("claude-sonnet-5")
        .with_max_tokens(256);
    let messages = messages_request_body(&req, "claude-sonnet-5", CacheTtl::FiveMinutes);
    let batch = serde_json::to_value(build_batch_item(
        "c0",
        &req,
        "claude-sonnet-5",
        BATCH_CACHE_TTL,
    ))
    .unwrap();
    for (what, body) in [("messages", &messages), ("batch params", &batch["params"])] {
        let obj = body.as_object().expect("a JSON object");
        assert!(!obj.contains_key("tools"), "{what}: {body}");
        assert!(!obj.contains_key("tool_choice"), "{what}: {body}");
    }
}

#[test]
fn a_batch_body_over_the_api_limit_is_refused_before_the_upload() {
    assert!(ensure_batch_body_fits(BATCH_BODY_API_LIMIT_BYTES).is_ok());
    let err = ensure_batch_body_fits(BATCH_BODY_API_LIMIT_BYTES + 1).unwrap_err();
    assert!(err.to_string().contains("split the work"), "{err}");
}

/// `build_batch_item` produces a correctly-shaped item with the deterministic `custom_id`
/// and the prompt forwarded into the `messages[0].content` field.
#[test]
fn build_batch_item_plain_prompt() {
    let req = LlmRequest::new("audit this code")
        .with_model("claude-sonnet-5")
        .with_max_tokens(2048);
    let item = build_batch_item("c0-b1", &req, "claude-sonnet-5", BATCH_CACHE_TTL);
    assert_eq!(item.custom_id, "c0-b1");
    assert_eq!(item.params.model, "claude-sonnet-5");
    assert_eq!(item.params.max_tokens, 2048);
    assert!(item.params.system.is_none());
    // Plain string content when no cache prefix is set.
    let v = serde_json::to_value(&item.params.messages[0].content).unwrap();
    assert_eq!(v.as_str().unwrap_or(""), "audit this code");
}

/// When `cache_prefix_len` is set, the content is split into two blocks: a cached
/// prefix block with `cache_control` and a suffix block without.
#[test]
fn build_batch_item_with_cache_prefix() {
    let prompt = "static prefix part\ndynamic suffix";
    let split = "static prefix part\n".len();
    let req = LlmRequest::new(prompt)
        .with_cache_prefix_len(split)
        .with_model("claude-sonnet-5");
    let item = build_batch_item("c2-b0", &req, "claude-sonnet-5", BATCH_CACHE_TTL);
    let content = serde_json::to_value(&item.params.messages[0].content).unwrap();
    let arr = content.as_array().expect("cached content is an array");
    assert_eq!(arr.len(), 2);
    // First block: the static prefix with cache_control.
    assert_eq!(arr[0]["type"], "text");
    assert_eq!(arr[0]["text"], "static prefix part\n");
    assert_eq!(arr[0]["cache_control"]["type"], "ephemeral");
    // Second block: the suffix, no cache_control.
    assert_eq!(arr[1]["type"], "text");
    assert_eq!(arr[1]["text"], "dynamic suffix");
    assert!(arr[1].get("cache_control").is_none());
}

/// TWO breakpoints (the Gap-3 fix): the audit prompt builder marks a boundary after the
/// shared repo map AND after the chunk digest — this produces THREE content blocks, with
/// `cache_control` on the first two (repo-map segment, digest segment) and none on the
/// final varying suffix (task line + rules). Mirrors the real shape
/// `ai_audit.rs::run_passes`/`run_passes_batch` build when `n_b > 1`.
#[test]
fn build_batch_item_with_two_cache_breakpoints() {
    let repo_map_seg = "Repository: acme/widgets\n\nREPO MAP:\nfoo.rs: fn foo()\n";
    let digest_seg = "(parallel 1/3)\n\nDIGEST:\nfn foo() { todo!() }\n\n";
    let suffix = "── task line ──\n\nRULES";
    let prompt = format!("{repo_map_seg}{digest_seg}{suffix}");
    let bp1 = repo_map_seg.len();
    let bp2 = repo_map_seg.len() + digest_seg.len();

    let req = LlmRequest::new(&prompt)
        .with_cache_breakpoints(vec![bp1, bp2])
        .with_model("claude-sonnet-5");
    let item = build_batch_item("c0-b0", &req, "claude-sonnet-5", BATCH_CACHE_TTL);
    let content = serde_json::to_value(&item.params.messages[0].content).unwrap();
    let arr = content.as_array().expect("cached content is an array");
    assert_eq!(arr.len(), 3, "two breakpoints -> three blocks");

    // Block 1: the repo map — cached (this is what lets it cache-hit ACROSS chunks).
    assert_eq!(arr[0]["text"], repo_map_seg);
    assert_eq!(arr[0]["cache_control"]["type"], "ephemeral");

    // Block 2: the chunk digest — cached (re-reads across this chunk's rule-batches).
    assert_eq!(arr[1]["text"], digest_seg);
    assert_eq!(arr[1]["cache_control"]["type"], "ephemeral");

    // Block 3: the varying task line + rules — never cached.
    assert_eq!(arr[2]["text"], suffix);
    assert!(arr[2].get("cache_control").is_none());
}

// ── Truncation signal: `stop_reason == "max_tokens"` ───────────────────────────────

fn message_with_stop(stop_reason: Option<&str>) -> serde_json::Value {
    let mut v = serde_json::json!({
        "model": "claude-sonnet-5",
        "content": [{"type": "text", "text": "{\"findings\":[{\"path\":\"a.rs\""}],
        "usage": {"input_tokens": 100, "output_tokens": 8192},
    });
    if let Some(s) = stop_reason {
        v["stop_reason"] = serde_json::json!(s);
    }
    v
}

#[test]
fn a_max_tokens_stop_reason_marks_the_response_truncated() {
    let r = messages_response(
        &message_with_stop(Some("max_tokens")),
        "claude-sonnet-5",
        "api",
        PriceBasis::realtime(),
    );
    assert!(r.truncated);
    assert_eq!(r.output_tokens, Some(8192));
    assert_eq!(r.backend, "api");
}

/// A reply that filled the model's context window ends in the middle too. It read as a whole answer
/// with broken JSON in it.
#[test]
fn a_reply_that_filled_the_context_window_is_truncated() {
    let r = messages_response(
        &message_with_stop(Some("model_context_window_exceeded")),
        "claude-sonnet-5",
        "api",
        PriceBasis::realtime(),
    );
    assert!(r.truncated);
}

#[test]
fn any_other_or_missing_stop_reason_is_not_truncated() {
    for stop in [
        Some("end_turn"),
        Some("stop_sequence"),
        Some("tool_use"),
        None,
    ] {
        let r = messages_response(
            &message_with_stop(stop),
            "claude-sonnet-5",
            "api",
            PriceBasis::realtime(),
        );
        assert!(!r.truncated, "{stop:?}");
    }
}

#[test]
fn a_truncated_batch_item_is_marked_truncated() {
    let line = |stop: &str| {
        format!(
            r#"{{"custom_id":"c0-b0","result":{{"type":"succeeded","message":{{"model":"claude-sonnet-5","content":[{{"type":"text","text":"x"}}],"stop_reason":"{stop}","usage":{{"input_tokens":1,"output_tokens":2}}}}}}}}"#
        )
    };
    let truncated = parse_batch_results_jsonl(&line("max_tokens"), BATCH_CACHE_TTL).unwrap();
    assert!(truncated[0].response.as_ref().unwrap().truncated);
    let complete = parse_batch_results_jsonl(&line("end_turn"), BATCH_CACHE_TTL).unwrap();
    assert!(!complete[0].response.as_ref().unwrap().truncated);
    assert_eq!(complete[0].response.as_ref().unwrap().backend, "api/batch");
}

/// Batch items are processed over minutes to hours, so the default 5-minute cache entry would
/// have expired before most items ran. Batch mode therefore always asks for the 1-hour TTL,
/// without the operator having to set `CAMERATA_ANTHROPIC_CACHE_TTL_1H`. (The real-time path
/// keeps its 5-minute default: its requests are minutes apart at most.) The builder reads no
/// environment, so this holds whatever the process env says.
#[test]
fn build_batch_item_caches_for_one_hour() {
    let req = LlmRequest::new("static prefix\ndynamic suffix")
        .with_cache_breakpoints(vec!["static prefix\n".len()])
        .with_model("claude-sonnet-5");
    let item = build_batch_item("c0-b0", &req, "claude-sonnet-5", BATCH_CACHE_TTL);
    let content = serde_json::to_value(&item.params.messages[0].content).unwrap();
    let arr = content.as_array().expect("cached content is an array");
    assert_eq!(arr[0]["cache_control"]["type"], "ephemeral");
    assert_eq!(arr[0]["cache_control"]["ttl"], "1h");
    assert!(arr[1].get("cache_control").is_none());
}

/// The SAME repo-map segment, unmodified, appears byte-for-byte across two prompts
/// built for different chunk indices — this identity is exactly what lets the
/// repo-map cache breakpoint hit across chunks. (Regression guard for the old prefix
/// ordering, which embedded the chunk index BEFORE the repo map and so could never
/// produce two byte-identical prefixes.)
#[test]
fn repo_map_segment_is_byte_identical_across_chunks() {
    let repo = "acme/widgets";
    let repo_map = "REPO MAP:\nfoo.rs: fn foo()\nbar.rs: fn bar()\n";
    let repo_map_prefix = format!("Repository: {repo}\n\n{repo_map}");

    // Build the same segment for two different chunk indices — must be byte-identical.
    let ci1_chunk_seg = format!("(parallel {}/{})\n\n{}\n\n", 1, 5, "digest for chunk 0");
    let ci2_chunk_seg = format!("(parallel {}/{})\n\n{}\n\n", 2, 5, "digest for chunk 1");
    let prompt1 = format!("{repo_map_prefix}{ci1_chunk_seg}task+rules A");
    let prompt2 = format!("{repo_map_prefix}{ci2_chunk_seg}task+rules B");

    assert_eq!(
        &prompt1[..repo_map_prefix.len()],
        &prompt2[..repo_map_prefix.len()],
        "the repo-map segment must be byte-identical regardless of chunk index"
    );
    // And the chunk-specific segments genuinely differ (sanity check the test fixture
    // isn't accidentally testing two identical prompts).
    assert_ne!(ci1_chunk_seg, ci2_chunk_seg);
}

/// System prompt is forwarded onto `params.system` and present in the serialized item.
#[test]
fn build_batch_item_with_system_prompt() {
    let req = LlmRequest::new("check this")
        .with_system("you are an auditor")
        .with_model("claude-haiku-4-5-20251001");
    let item = build_batch_item("c0-b0", &req, "claude-haiku-4-5-20251001", BATCH_CACHE_TTL);
    assert_eq!(item.params.system.as_deref(), Some("you are an auditor"));
    // Ensure it serialises correctly (no missing field).
    let v = serde_json::to_value(&item.params).unwrap();
    assert_eq!(v["system"], "you are an auditor");
}

fn two_field_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": { "id": {"type": "string"}, "ok": {"type": "boolean"} },
        "required": ["id", "ok"],
        "additionalProperties": false
    })
}

/// A request with a schema sends it as `output_config.format` to a model that accepts
/// structured output, next to the effort and the streamed leg's adaptive thinking (neither
/// is displaced), and the batch item of the same request carries the same format.
#[test]
fn a_schema_reaches_the_wire_body_next_to_effort_and_thinking() {
    for model in [
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "claude-haiku-4-5-20251001",
    ] {
        let req = LlmRequest::new("p")
            .with_system("s")
            .with_effort("low")
            .with_response_schema(two_field_schema());
        let body = messages_request_body(&req, model, CacheTtl::FiveMinutes);
        assert_eq!(
            body["output_config"]["format"]["type"], "json_schema",
            "{model}"
        );
        assert_eq!(
            body["output_config"]["format"]["schema"],
            two_field_schema(),
            "{model}"
        );
        if crate::model_registry::accepts_effort(model) {
            assert_eq!(body["output_config"]["effort"], "low", "{model}: {body}");
            assert_eq!(body["thinking"]["type"], "adaptive", "{model}: {body}");
        }
        assert!(req.sends_schema_to(model));
        let item = build_batch_item("c0-b0", &req, model, BATCH_CACHE_TTL);
        let v = serde_json::to_value(&item.params).unwrap();
        assert_eq!(
            v["output_config"]["format"], body["output_config"]["format"],
            "{model}"
        );
    }
}

/// No schema leaves the body as it was; a model the catalog does not know gets no schema
/// (the tolerant parser is its fallback); the request says which path it took.
#[test]
fn without_a_schema_or_a_model_that_takes_one_the_body_is_unchanged() {
    let plain = LlmRequest::new("p").with_system("s");
    let body = messages_request_body(&plain, "claude-sonnet-5-5", CacheTtl::FiveMinutes);
    assert!(
        body.get("output_config")
            .is_none_or(|c| c.get("format").is_none()),
        "{body}"
    );
    let req = plain.with_response_schema(two_field_schema());
    let body = messages_request_body(&req, "some-future-model", CacheTtl::FiveMinutes);
    assert!(
        body.get("output_config")
            .is_none_or(|c| c.get("format").is_none()),
        "{body}"
    );
    assert!(!req.sends_schema_to("some-future-model"));
    assert!(structured_output_used(true, "api", "claude-sonnet-5-5"));
    assert!(structured_output_used(
        true,
        "api/batch",
        "claude-sonnet-5-5"
    ));
    assert!(!structured_output_used(true, "cli", "claude-sonnet-5-5"));
    assert!(!structured_output_used(
        true,
        "openrouter/api",
        "claude-sonnet-5-5"
    ));
    assert!(!structured_output_used(false, "api", "claude-sonnet-5-5"));
    assert!(!structured_output_used(true, "api", "some-future-model"));
}

/// Rank 10: an effort on the request is sent as `output_config.effort` on the wire body and
/// survives the model conformer; a request without one (or a blank one) gets the model
/// registry's default (`high` on Haiku 5.5, nothing on Sonnet 5).
#[test]
fn request_effort_reaches_the_wire_body_and_survives_conforming() {
    let plain = LlmRequest::new("fix this").with_system("s");
    let body = messages_request_body(&plain, "claude-sonnet-5", CacheTtl::FiveMinutes);
    assert!(body.get("output_config").is_none(), "{body}");
    assert_eq!(body["model"], "claude-sonnet-5");
    assert_eq!(body["system"], "s");

    // The fix call on Haiku 5.5: the caller's `low` beats the registry's `high`.
    let low = LlmRequest::new("fix this").with_effort("low");
    let body = messages_request_body(&low, "claude-haiku-5-5", CacheTtl::FiveMinutes);
    assert_eq!(body["output_config"]["effort"], "low", "{body}");
    assert_eq!(body["model"], "claude-haiku-5-5");

    // No effort, or a blank one: the registry fills its default.
    for req in [
        LlmRequest::new("fix this"),
        LlmRequest::new("fix this").with_effort("  "),
    ] {
        let body = messages_request_body(&req, "claude-haiku-5-5", CacheTtl::FiveMinutes);
        assert_eq!(body["output_config"]["effort"], "high", "{body}");
    }
}

/// A stage chooses its effort without knowing the model: every model of the 5.x line carries
/// it (Opus 5.5 and Haiku 5.5 default to `medium` and Sonnet 5.5 to `high`, so the chosen
/// effort wins on all of them), and a model that does not take the setting never receives it.
#[test]
fn a_stage_effort_reaches_every_model_that_takes_one_and_no_other() {
    for model in [
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-fable-5-1",
    ] {
        let req = LlmRequest::new("detail").with_effort("medium");
        let body = messages_request_body(&req, model, CacheTtl::FiveMinutes);
        assert_eq!(body["output_config"]["effort"], "medium", "{model}: {body}");
        let batch =
            serde_json::to_value(build_batch_item("c0-b0", &req, model, BATCH_CACHE_TTL)).unwrap();
        assert_eq!(
            batch["params"]["output_config"]["effort"], "medium",
            "{model}"
        );
    }
    for model in ["claude-haiku-4-5-20251001", "claude-unheard-of-9"] {
        let req = LlmRequest::new("detail").with_effort("medium");
        let body = messages_request_body(&req, model, CacheTtl::FiveMinutes);
        assert!(body.get("output_config").is_none(), "{model}: {body}");
    }
}

/// The batch path takes the request's effort through the same helper, so a future batched
/// fix stage keeps `low` on Haiku 5.5 and agrees with the real-time body.
#[test]
fn batch_item_keeps_the_request_effort() {
    let low = LlmRequest::new("fix this").with_effort("low");
    let item = build_batch_item("c0-b0", &low, "claude-haiku-5-5", BATCH_CACHE_TTL);
    let v = serde_json::to_value(&item).unwrap();
    assert_eq!(v["params"]["output_config"]["effort"], "low", "{v}");
    let realtime = messages_request_body(&low, "claude-haiku-5-5", CacheTtl::FiveMinutes);
    assert_eq!(v["params"]["output_config"], realtime["output_config"]);

    let none = build_batch_item(
        "c0-b0",
        &LlmRequest::new("fix this"),
        "claude-haiku-5-5",
        BATCH_CACHE_TTL,
    );
    let v = serde_json::to_value(&none).unwrap();
    assert_eq!(v["params"]["output_config"]["effort"], "high", "{v}");
}

/// The error text of the single errored row in `jsonl`.
fn errored_row_text(jsonl: &str) -> String {
    let rows = parse_batch_results_jsonl(jsonl, BATCH_CACHE_TTL).expect("parse");
    assert_eq!(rows.len(), 1, "one row");
    rows[0].error.clone().expect("an errored row carries text")
}

/// The Message Batches API nests an errored row's text one level deeper than a flat error:
/// `result.error.error.message`. A credit row must classify as a billing stop.
#[test]
fn batch_errored_row_nested_credit_message_classes_auth_or_billing() {
    let text = errored_row_text(
        r#"{"custom_id":"x","result":{"type":"errored","error":{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}}}"#,
    );
    assert!(text.contains("credit balance is too low"), "{text}");
    assert_eq!(
        crate::failure::classify_text(&text).0,
        crate::failure::FailureClass::AuthOrBilling,
        "{text}"
    );
    let text = errored_row_text(
        r#"{"custom_id":"x","result":{"type":"errored","error":{"type":"error","error":{"type":"billing_error","message":"Payment issue"}}}}"#,
    );
    assert_eq!(
        crate::failure::classify_text(&text).0,
        crate::failure::FailureClass::AuthOrBilling,
        "{text}"
    );
    for etype in ["authentication_error", "permission_error"] {
        let line = format!(
            r#"{{"custom_id":"x","result":{{"type":"errored","error":{{"type":"error","error":{{"type":"{etype}","message":"nope"}}}}}}}}"#
        );
        let text = errored_row_text(&line);
        assert_eq!(
            crate::failure::classify_text(&text).0,
            crate::failure::FailureClass::AuthOrBilling,
            "{text}"
        );
    }
}

/// Transient nested rows are not billing stops and may be tried again.
#[test]
fn batch_errored_row_nested_transient_is_not_auth_or_billing() {
    for (etype, msg) in [
        ("overloaded_error", "Overloaded"),
        ("rate_limit_error", "Number of requests exceeded"),
        ("api_error", "Internal server error"),
    ] {
        let line = format!(
            r#"{{"custom_id":"x","result":{{"type":"errored","error":{{"type":"error","error":{{"type":"{etype}","message":"{msg}"}}}}}}}}"#
        );
        let text = errored_row_text(&line);
        let (class, retry) = crate::failure::classify_text(&text);
        assert_ne!(class, crate::failure::FailureClass::AuthOrBilling, "{text}");
        assert_ne!(class, crate::failure::FailureClass::Content, "{text}");
        assert!(retry, "{text}");
    }
}

/// The old flat fixture still parses to its message.
#[test]
fn batch_errored_row_flat_message_still_parses() {
    let text = errored_row_text(
        r#"{"custom_id":"c1-b0","result":{"type":"errored","error":{"message":"token limit exceeded"}}}"#,
    );
    assert_eq!(text, "token limit exceeded");
}

/// `parse_batch_results_jsonl` extracts succeeded rows, maps error rows, and skips
/// malformed lines — the fundamental parse + reassemble contract.
#[test]
fn parse_batch_results_jsonl_succeeded_and_errored() {
    let jsonl = r#"{"custom_id":"c0-b0","result":{"type":"succeeded","message":{"model":"claude-sonnet-5","content":[{"type":"text","text":"finding A"}],"usage":{"input_tokens":100,"output_tokens":50}}}}
{"custom_id":"c1-b0","result":{"type":"errored","error":{"message":"token limit exceeded"}}}
{"custom_id":"c0-b1","result":{"type":"succeeded","message":{"model":"claude-sonnet-5","content":[{"type":"text","text":"finding B"}],"usage":{"input_tokens":80,"output_tokens":40}}}}
malformed line, not json
"#;
    let rows = parse_batch_results_jsonl(jsonl, BATCH_CACHE_TTL).expect("parse should not fail");
    // 2 succeeded + 1 errored; the malformed line is skipped.
    assert_eq!(
        rows.len(),
        3,
        "3 valid rows (2 ok + 1 error), malformed skipped"
    );
    let ok: Vec<_> = rows.iter().filter(|r| r.response.is_some()).collect();
    let err: Vec<_> = rows.iter().filter(|r| r.error.is_some()).collect();
    assert_eq!(ok.len(), 2, "two succeeded rows");
    assert_eq!(err.len(), 1, "one error row");

    // Spot-check a succeeded row.
    let c0b0 = ok
        .iter()
        .find(|r| r.custom_id == "c0-b0")
        .expect("c0-b0 present");
    let resp = c0b0.response.as_ref().unwrap();
    assert_eq!(resp.text, "finding A");
    assert_eq!(resp.backend, "api/batch");
    // input_tokens = base(100) + cache_read(0) + cache_creation(0) = 100
    assert_eq!(resp.input_tokens, Some(100), "input when no cache fields");
    assert_eq!(resp.output_tokens, Some(50));

    // The error row carries the message.
    let e = err[0];
    assert_eq!(e.custom_id, "c1-b0");
    assert_eq!(e.error.as_deref(), Some("token limit exceeded"));
}

/// `reassemble_batch_results` maps succeeded rows by custom_id and excludes error rows.
#[test]
fn reassemble_maps_by_custom_id_excludes_errors() {
    let rows = vec![
        BatchResultRow {
            custom_id: "c0-b0".to_string(),
            response: Some(LlmResponse {
                reported_model: None,
                cli_cost_usd: None,
                elapsed_ms: None,
                text: "text A".to_string(),
                model: "m".to_string(),
                backend: "api/batch".to_string(),
                cost_usd: None,
                input_tokens: Some(10),
                output_tokens: Some(5),
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                or_cache_discount: None,
                truncated: false,
            }),
            error: None,
            billed: None,
        },
        BatchResultRow {
            custom_id: "c1-b0".to_string(),
            response: None,
            error: Some("limit exceeded".to_string()),
            billed: None,
        },
        BatchResultRow {
            custom_id: "c0-b1".to_string(),
            response: Some(LlmResponse {
                reported_model: None,
                cli_cost_usd: None,
                elapsed_ms: None,
                text: "text B".to_string(),
                model: "m".to_string(),
                backend: "api/batch".to_string(),
                cost_usd: None,
                input_tokens: Some(20),
                output_tokens: Some(8),
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                or_cache_discount: None,
                truncated: false,
            }),
            error: None,
            billed: None,
        },
    ];
    let results = reassemble_batch_results(rows);
    assert_eq!(
        results.errors.get("c1-b0").map(String::as_str),
        Some("limit exceeded"),
        "the error row's reason is kept"
    );
    let map = results.responses;
    assert_eq!(map.len(), 2, "two succeeded rows in map");
    assert!(map.contains_key("c0-b0"));
    assert!(map.contains_key("c0-b1"));
    // Error row is absent.
    assert!(!map.contains_key("c1-b0"), "error row excluded from map");
    assert_eq!(map["c0-b0"].text, "text A");
    assert_eq!(map["c0-b1"].text, "text B");
}

/// `parse_batch_results_jsonl` is robust to a fully-empty body (returns an empty vec,
/// never an error). Empty bodies arise when a batch has 0 items that completed.
#[test]
fn parse_batch_results_empty_body_is_ok() {
    let rows = parse_batch_results_jsonl("", BATCH_CACHE_TTL).expect("empty body should not error");
    assert!(rows.is_empty());
}

/// `build_batch_item` serialises correctly (no private fields, correct JSON shape).
#[test]
fn batch_item_serialises_to_expected_shape() {
    let req = LlmRequest::new("hello")
        .with_model("claude-sonnet-5")
        .with_max_tokens(512);
    let item = build_batch_item("c0-b0", &req, "claude-sonnet-5", BATCH_CACHE_TTL);
    let v = serde_json::to_value(&item).unwrap();
    assert_eq!(v["custom_id"], "c0-b0");
    assert!(v["params"]["model"].is_string());
    assert!(v["params"]["messages"].is_array());
    assert_eq!(v["params"]["max_tokens"], 512);
}

/// #584/#661: the effort a call's record names is the effort its wire body carried. For every
/// model of the catalog (and one it does not know) and every effort a stage asks for (or none),
/// [`sent_effort`] equals `output_config.effort` of the real-time body and of the batch item.
#[test]
fn the_sent_effort_is_the_effort_the_wire_body_carries() {
    let models = [
        "claude-fable-5-2",
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-fable-5-1",
        "claude-haiku-4-5-20251001",
        "claude-unheard-of-9",
    ];
    for model in models {
        for requested in [None, Some("low"), Some("medium"), Some("high"), Some("  ")] {
            let mut req = LlmRequest::new("detail");
            if let Some(e) = requested {
                req = req.with_effort(e);
            }
            let body = messages_request_body(&req, model, CacheTtl::FiveMinutes);
            let wire = body["output_config"]["effort"].as_str().map(str::to_string);
            assert_eq!(sent_effort(model, requested), wire, "{model} {requested:?}");
            let batch =
                serde_json::to_value(build_batch_item("c0-b0", &req, model, BATCH_CACHE_TTL))
                    .unwrap();
            let batch_wire = batch["params"]["output_config"]["effort"]
                .as_str()
                .map(str::to_string);
            assert_eq!(sent_effort(model, requested), batch_wire, "{model} batch");
        }
    }
    // Two concrete values, so the agreement above is not an agreement on nothing.
    assert_eq!(
        sent_effort("claude-opus-5-5", Some("medium")).as_deref(),
        Some("medium")
    );
    assert_eq!(
        sent_effort("claude-opus-5-5", None).as_deref(),
        Some("high")
    );
    assert_eq!(sent_effort("claude-haiku-4-5-20251001", Some("high")), None);
}
