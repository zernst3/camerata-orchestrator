//! Tests for the chat router (#1136): the registry, the directory, the budget, the router reply,
//! the keyword fallback and the follow-up fetch.

use super::*;

fn doc(n: usize) -> String {
    let mut s = String::from("# Title\n\nintro\n");
    for i in 0..n {
        s.push_str(&format!(
            "\n## Section {i}\n\n{}\n\n### Sub {i}\n\nsub body {i} about widgets\n",
            "body text ".repeat(50)
        ));
    }
    s
}

fn registry_with(client: bool) -> Registry {
    let mut r = Registry::new();
    r.add_source(Source::new(
        "technical",
        "Technical reference",
        true,
        false,
        split_markdown("technical", "TECHNICAL.md", &doc(3), MAX_PIECE_TOKENS),
    ))
    .unwrap();
    r.add_source(Source::new(
        "scan",
        "Inspection results",
        true,
        client,
        vec![PieceSpec::new(
            "scan:totals",
            "Inspection totals by severity",
            "critical: 3\nhigh: 4",
        )],
    ))
    .unwrap();
    r
}

#[test]
fn a_markdown_doc_splits_by_heading_and_keeps_every_byte() {
    let text = doc(4);
    let pieces = split_markdown("technical", "TECHNICAL.md", &text, MAX_PIECE_TOKENS);
    assert!(pieces.len() >= 8, "got {}", pieces.len());
    let joined: String = pieces.iter().map(|p| p.body()).collect();
    assert_eq!(joined.len(), text.len());
    assert!(pieces.iter().all(|p| !p.description().contains('\n')));
}

#[test]
fn a_hash_line_inside_a_code_fence_is_not_a_heading() {
    let text = "## Real\n\n```\n## not a heading\n```\n\nafter\n";
    let pieces = split_markdown("d", "D.md", text, MAX_PIECE_TOKENS);
    assert_eq!(pieces.len(), 1);
}

#[test]
fn an_oversized_section_is_cut_into_parts_under_the_piece_cap() {
    let big = format!("## Big\n\n{}", "line of text here\n".repeat(5_000));
    let pieces = split_markdown("d", "D.md", &big, 1_000);
    assert!(pieces.len() > 5);
    assert!(pieces.iter().all(|p| estimate_tokens(p.body()) <= 1_100));
}

#[test]
fn duplicate_piece_ids_are_refused() {
    let mut r = Registry::new();
    let p = || PieceSpec::new("x", "d", "b");
    r.add_source(Source::new("a", "A", true, false, vec![p()]))
        .unwrap();
    assert!(r
        .add_source(Source::new("b", "B", true, false, vec![p()]))
        .is_err());
}

#[test]
fn the_panel_is_generated_from_the_registry_and_the_directory_lists_the_same_sources() {
    let r = registry_with(false);
    let rows = r.panel_rows();
    assert_eq!(
        rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
        vec!["Technical reference", "Inspection results"]
    );
    let dir = r.directory(true);
    for s in r.sources() {
        for p in s.pieces() {
            assert!(dir.contains(p.id()), "directory misses {}", p.id());
        }
    }
}

#[test]
fn a_client_piece_is_neither_listed_nor_fetched_when_the_chat_may_not_send_it() {
    let r = registry_with(true);
    let dir = r.directory(false);
    assert!(!dir.contains("scan:totals"));
    let got = r.fetch(&["scan:totals".to_string()], false);
    assert!(got.pieces().is_empty());
    assert_eq!(got.refused(), &["scan:totals".to_string()]);
    let ok = r.fetch(&["scan:totals".to_string()], true);
    assert_eq!(ok.pieces().len(), 1);
}

#[test]
fn an_unknown_id_is_reported_not_invented() {
    let r = registry_with(false);
    let got = r.fetch(&["nope".to_string()], true);
    assert!(got.pieces().is_empty());
    assert_eq!(got.unknown(), &["nope".to_string()]);
}

#[test]
fn the_assembler_stays_under_the_budget_and_names_what_it_dropped() {
    let r = registry_with(false);
    let ids: Vec<String> = r
        .sources()
        .iter()
        .flat_map(|s| s.pieces().iter().map(|p| p.id().to_string()))
        .collect();
    let got = r.fetch(&ids, true);
    let stable = format!("fixed\n\n{}", r.directory(true));
    let out = assemble(fresh(&stable, got.pieces()), 400);
    assert!(
        estimate_tokens(&out.system) <= 400,
        "{}",
        estimate_tokens(&out.system)
    );
    assert!(!out.dropped.is_empty());
    assert!(out.system.contains("not included"));
}

/// The parts of a question about no row: every piece is this question's own.
fn fresh<'a>(stable: &'a str, pieces: &'a [FetchedPiece]) -> PromptParts<'a> {
    PromptParts {
        stable,
        shared: &[],
        notes: "",
        fresh: pieces,
    }
}

#[test]
fn many_dropped_pieces_cannot_push_the_note_past_the_budget() {
    // #1538: the note naming dropped pieces once listed every id, so with hundreds dropped it
    // outgrew its reserve and the prompt went over the budget.
    let mut r = Registry::new();
    r.add_source(Source::new(
        "technical",
        "Technical reference",
        true,
        false,
        split_markdown("technical", "TECHNICAL.md", &doc(400), MAX_PIECE_TOKENS),
    ))
    .unwrap();
    let ids: Vec<String> = r
        .sources()
        .iter()
        .flat_map(|s| s.pieces().iter().map(|p| p.id().to_string()))
        .collect();
    assert!(
        ids.len() > 300,
        "the fixture needs many pieces: {}",
        ids.len()
    );
    let got = r.fetch(&ids, true);
    for budget in [1_000_u64, 2_000, 5_000] {
        let out = assemble(fresh("fixed", got.pieces()), budget);
        assert!(
            estimate_tokens(&out.system) <= budget,
            "budget {budget}: {}",
            estimate_tokens(&out.system)
        );
        assert!(out.dropped.len() > 100);
        assert!(out.system.contains("not included"), "the note must stay");
        assert!(
            out.system.contains("more"),
            "the note must count what it left out"
        );
    }
}

#[test]
fn a_growing_doc_cannot_push_the_fixed_prompt_past_the_budget() {
    // The directory is the only thing always sent. A 2 MB doc adds directory lines, never body.
    let huge = doc(2_000);
    assert!(huge.len() > 1_000_000);
    let mut r = Registry::new();
    r.add_source(Source::new(
        "technical",
        "T",
        true,
        false,
        split_markdown("technical", "T.md", &huge, MAX_PIECE_TOKENS),
    ))
    .unwrap();
    let dir = r.directory(true);
    assert!(
        !directory_over_share(&dir, DEFAULT_CHAT_CONTEXT_BUDGET),
        "directory {} tokens",
        estimate_tokens(&dir)
    );
}

#[test]
fn router_reply_parses_ids_and_model_from_fenced_json() {
    let r = registry_with(false);
    let reply = "Sure:\n```json\n{\"pieces\":[\"scan:totals\",\"ghost\"],\"model\":\"m1\"}\n```";
    let pick = parse_router_reply(reply, &r).unwrap();
    assert_eq!(pick.piece_ids, vec!["scan:totals".to_string()]);
    assert_eq!(pick.model.as_deref(), Some("m1"));
}

#[test]
fn router_reply_that_is_not_json_or_names_only_unknown_ids_is_unusable() {
    let r = registry_with(false);
    assert!(parse_router_reply("I think the docs", &r).is_err());
    assert!(parse_router_reply("{\"pieces\":[\"ghost\"]}", &r).is_err());
    assert!(parse_router_reply("{\"pieces\":[]}", &r).is_ok());
}

#[test]
fn the_keyword_fallback_is_deterministic_and_finds_the_matching_section() {
    let r = registry_with(false);
    let a = keyword_pick(&r, "tell me about widgets in sub 1", true, 3);
    let b = keyword_pick(&r, "tell me about widgets in sub 1", true, 3);
    assert_eq!(a, b);
    assert!(!a.is_empty());
    assert!(a.iter().any(|id| id.contains("sub-1")), "{a:?}");
}

#[test]
fn the_header_model_always_beats_the_router_model() {
    let allowed = vec!["m-cheap".to_string(), "m-strong".to_string()];
    assert_eq!(
        choose_model(Some("hdr"), Some("m-cheap"), &allowed, "dflt"),
        "hdr"
    );
    assert_eq!(
        choose_model(None, Some("m-strong"), &allowed, "dflt"),
        "m-strong"
    );
    assert_eq!(
        choose_model(None, Some("unknown"), &allowed, "dflt"),
        "dflt"
    );
    assert_eq!(choose_model(None, None, &allowed, "dflt"), "dflt");
}

#[test]
fn a_follow_up_request_is_parsed_capped_and_stripped_from_the_answer() {
    let r = registry_with(false);
    let ans = "Need more. [[fetch: scan:totals, technical:ghost, scan:totals]]";
    let f = parse_followup(ans, &r).unwrap();
    assert_eq!(f.piece_ids, vec!["scan:totals".to_string()]);
    assert_eq!(strip_followup(ans).trim(), "Need more.");
    assert!(parse_followup("no marker", &r).is_none());
    assert_eq!(FOLLOWUP_FETCH_CAP, 1);
}

#[test]
fn only_registry_pieces_can_reach_the_assembler() {
    // `FetchedPiece` has no public constructor: the only way to get one is `Registry::fetch`.
    let src = include_str!("registry.rs");
    assert!(!src.contains("pub fn new_fetched"));
}

// ── #1136 round 2: the budget range and the project-free headers ──────────────────────────

#[test]
fn the_budget_accepts_only_sixteen_thousand_to_four_hundred_thousand_or_blank() {
    assert_eq!(validate_chat_context_budget(None), Ok(None));
    assert_eq!(validate_chat_context_budget(Some(16_000)), Ok(Some(16_000)));
    assert_eq!(
        validate_chat_context_budget(Some(400_000)),
        Ok(Some(400_000))
    );
    for bad in [0, 1, 100, 15_999, 400_001, 500_000, u64::MAX] {
        let why = validate_chat_context_budget(Some(bad)).expect_err("refused");
        assert!(why.contains("16,000") && why.contains("400,000"), "{why}");
    }
    assert_eq!(
        effective_chat_context_budget(Some(100)),
        DEFAULT_CHAT_CONTEXT_BUDGET
    );
    assert_eq!(effective_chat_context_budget(Some(20_000)), 20_000);
    assert_eq!(
        effective_chat_context_budget(None),
        DEFAULT_CHAT_CONTEXT_BUDGET
    );
    // The top of the range stays below the server's default per-question limit.
    const { assert!(MAX_CHAT_CONTEXT_BUDGET < 500_000) };
}

#[test]
fn a_piece_header_is_project_free_only_for_a_known_source() {
    for ok in [
        "=== technical:1.0-x (Technical reference) ===",
        "=== user-guide (a whole source) ===",
        "=== rules:security (Governance rules) ===",
        "=== turn:1 (Earlier turn 1) ===",
        "  === architecture:3.2-y (indented) ===",
    ] {
        assert!(is_project_free_piece_header(ok), "{ok}");
    }
    for refused in [
        "=== inspection:1 (Inspection results) ===",
        "=== finding:focused (finding) ===",
        "=== state:0.0-x (state) ===",
        "=== selected-rules:1 (x) ===",
        "=== ruleset:1 (x) ===",
        "=== issues:1 (x) ===",
        "=== learnings:note (x) ===",
        "=== learning:mem-1 (x) ===",
        "=== turns:1 (lookalike) ===",
        "=== technical-x:1 (lookalike) ===",
        "=== rulesx:1 (lookalike) ===",
        "=== rules: (no piece) ===",
        "=== LAYER 3c: SCAN ===",
        "=== STORY ===",
        "technical:1 (not a header)",
        "===technical:1 (no space)",
        "=== (nothing) ===",
    ] {
        assert!(!is_project_free_piece_header(refused), "{refused}");
    }
}

// ── the picker default (#1558) ──────────────────────────────────────────────

#[test]
fn a_new_chat_defaults_to_the_router() {
    assert_eq!(initial_picker_value(None, None), ROUTER_CHOICE);
    // Blank, "default" and "router" saved values are no pick.
    assert_eq!(
        initial_picker_value(Some("  "), Some("default")),
        ROUTER_CHOICE
    );
    assert_eq!(initial_picker_value(Some("router"), None), ROUTER_CHOICE);
}

#[test]
fn a_saved_pick_is_remembered_project_first() {
    assert_eq!(
        initial_picker_value(None, Some("claude-opus-5")),
        "claude-opus-5"
    );
    assert_eq!(
        initial_picker_value(Some("claude-sonnet-5-5"), Some("claude-opus-5")),
        "claude-sonnet-5-5"
    );
}

#[test]
fn the_router_choice_is_no_override_and_a_pick_is() {
    assert_eq!(
        picker_to_choice("router", "claude-sonnet-5-5"),
        ("claude-sonnet-5-5".to_string(), false)
    );
    assert_eq!(
        picker_to_choice("", "claude-sonnet-5-5"),
        ("claude-sonnet-5-5".to_string(), false)
    );
    assert_eq!(
        picker_to_choice("claude-fable-5-2", "claude-sonnet-5-5"),
        ("claude-fable-5-2".to_string(), true)
    );
}

#[test]
fn the_router_saved_for_a_project_beats_an_app_level_model() {
    assert_eq!(
        initial_picker_value(Some("router"), Some("claude-opus-5")),
        ROUTER_CHOICE
    );
    // A blank project role is no choice: the app-level model still counts.
    assert_eq!(
        initial_picker_value(Some(""), Some("claude-opus-5")),
        "claude-opus-5"
    );
}

// ── the parts a prompt cache can reuse ──────────────────────────────────────

/// The registry of one question: `turns` earlier turns and a row asked about.
fn asked(turns: usize) -> Registry {
    let mut r = registry_with(true);
    r.add_source(
        Source::new(
            "turn",
            "Earlier turns",
            true,
            true,
            (1..=turns)
                .map(|n| PieceSpec::new(&format!("turn:{n}"), "Earlier turn", "what was said"))
                .collect(),
        )
        .per_question(),
    )
    .unwrap();
    r
}

#[test]
fn the_directory_is_the_same_text_whatever_belongs_to_one_question() {
    let (a, b) = (asked(1), asked(9));
    assert_eq!(a.directory(true), b.directory(true));
    assert_eq!(a.names_directory(true), b.names_directory(true));
    assert!(!b.directory(true).contains("turn:"));
    let own = b.question_directory(true, DEFAULT_CHAT_CONTEXT_BUDGET);
    assert!(own.contains("- turn:9 | "), "{own}");
    // Client text is left out of all three when the chat may not send it.
    assert_eq!(
        b.question_directory(false, DEFAULT_CHAT_CONTEXT_BUDGET),
        "",
        "an earlier turn of a client project"
    );
    assert!(!b.names_directory(false).contains("scan"));
}

#[test]
fn the_router_request_starts_with_the_same_text_for_every_question() {
    let models = vec!["m".to_string()];
    let (a, b) = (asked(1), asked(9));
    let request = |r: &Registry, q: &str| {
        router_request(
            &models,
            &r.directory(true),
            &r.question_directory(true, DEFAULT_CHAT_CONTEXT_BUDGET),
            q,
        )
    };
    let (first, second) = (request(&a, "why?"), request(&b, "is it a false alarm?"));
    assert_eq!(first.0, second.0);
    assert!(!second.0.contains("false alarm"));
    assert!(second.1.ends_with("\nQUESTION:\nis it a false alarm?"));
}

#[test]
fn every_name_the_answering_model_reads_can_be_fetched() {
    let r = registry_with(false);
    let names = r.names_directory(true);
    let ids: Vec<&str> = names
        .lines()
        .filter_map(|l| l.strip_prefix("- ")?.split(" | ").next())
        .collect();
    assert!(!ids.is_empty());
    for id in ids {
        let asked = parse_followup(&format!("[[fetch: {id}]]"), &r).expect(id);
        assert!(!r.expand(&asked.piece_ids, "widgets", 3).is_empty(), "{id}");
    }
    assert!(estimate_tokens(&names) <= ANSWER_DIRECTORY_TOKENS);
}

#[test]
fn an_assembled_context_is_stable_text_then_the_rows_then_this_questions() {
    let r = registry_with(false);
    let ids: Vec<String> = r.sources()[0]
        .pieces()
        .iter()
        .take(3)
        .map(|p| p.id().to_string())
        .collect();
    let got = r.fetch(&ids, true);
    let build = |notes: &str, fresh: &[FetchedPiece]| {
        assemble(
            PromptParts {
                stable: "fixed",
                shared: &got.pieces()[..2],
                notes,
                fresh,
            },
            60_000,
        )
    };
    let (a, b) = (build("", &[]), build("earlier", &got.pieces()[2..]));
    assert_eq!(a.system[..a.shared_end], b.system[..b.shared_end]);
    assert_eq!(&a.system[..a.stable_end], "fixed\n");
    assert_eq!(b.shared, ids[..2]);
    assert_eq!(b.included, ids);
    assert!(b.system[b.shared_end..].starts_with("earlier"));
}

#[test]
fn a_follow_up_that_names_a_group_or_a_source_brings_only_what_was_not_sent() {
    let r = registry_with(false);
    let of = |id: &str, have: &[String]| r.expand_more(&[id.to_string()], "sub body 1", have, 2);
    let first = of("technical", &[]);
    assert_eq!(first.len(), 2);
    let second = of("technical", &first);
    assert_eq!(second.len(), 2);
    assert!(second.iter().all(|id| !first.contains(id)), "{second:?}");
    // A piece already sent is not sent again, and nothing is invented for an unknown id.
    assert!(of(&first[0], &first).is_empty());
    assert!(of("ghost", &[]).is_empty());
    let group = r.names_directory(true);
    let group = group
        .lines()
        .find(|l| l.starts_with("- technical:1 "))
        .and_then(|l| l.strip_prefix("- ")?.split(" | ").next())
        .expect("a group")
        .to_string();
    assert_eq!(of(&group, &[]).len(), 2, "{group}");
}
