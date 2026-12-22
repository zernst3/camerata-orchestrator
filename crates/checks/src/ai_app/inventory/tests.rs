//! Tests for the AI surface map's model and its stable entry identity (#457).

use super::*;

fn path(p: &str) -> RepoPath {
    RepoPath::new(p).unwrap()
}

fn loc(file: &str, line: u32, column: u32, scope: &[&str]) -> Location {
    Location {
        file: path(file),
        line,
        column,
        scope: Scope::function(scope.iter().copied()),
    }
}

fn call(file: &str, line: u32, column: u32, scope: &[&str]) -> CallSite {
    CallSite::new(
        loc(file, line, column, scope),
        Language::TypeScript,
        "openai",
    )
}

fn reason(text: &str) -> Reason {
    Reason::new(text).unwrap()
}

fn build(call_sites: Vec<CallSite>) -> AiInventory {
    AiInventory::build(Found {
        call_sites,
        vector_stores: Vec::new(),
        unread: Vec::new(),
    })
}

fn ids(map: &AiInventory) -> Vec<String> {
    map.call_sites()
        .iter()
        .map(|s| s.id().as_str().to_string())
        .collect()
}

/// The id the map gives the single call at `(file, scope)` with these other calls beside it.
fn id_of(map: &AiInventory, file: &str, line: u32) -> String {
    map.call_sites()
        .iter()
        .find(|s| s.location().file.as_str() == file && s.location().line == line)
        .map(|s| s.id().as_str().to_string())
        .unwrap()
}

/// A call site with every section determined, so the round trip covers every field.
fn filled_call() -> CallSite {
    let mut site = call("src/chat/route.ts", 40, 9, &["ChatService", "reply"]);
    site.provider = Fact::determined("openai".to_string());
    site.operation = Fact::determined(Operation::Generation);
    site.model = ModelId::FromConstant {
        name: "DEFAULT_MODEL".into(),
        value: "acme-large-2".into(),
    };
    site.prompts = Traced::complete(vec![PromptRef {
        role: PromptRole::Instruction,
        span: LineSpan {
            file: path("src/chat/route.ts"),
            start_line: 30,
            end_line: 34,
        },
        kind: PromptKind::TemplateFile {
            path: path("prompts/summarize.txt"),
        },
        size: Fact::determined(PromptSize::Medium),
        includes_input: Fact::determined(true),
    }]);
    site.tools = Traced::complete(vec![ToolRef {
        name: "lookup_order".into(),
        defined_at: LineRef {
            file: path("src/chat/tools.ts"),
            line: 12,
        },
        write_capable: Fact::determined(false),
        kind: Fact::determined(ToolKind::Function),
    }]);
    site.inputs = Traced::partial(
        vec![DataInput {
            source: InputSource::RequestField,
            name: "customer_email".into(),
            at: LineRef {
                file: path("src/chat/route.ts"),
                line: 33,
            },
            hint: Some(DataHint::NameSuggestsPersonalData),
        }],
        reason("inputs not traced beyond this function"),
    );
    site.outputs = Traced::complete(vec![OutputSink {
        kind: SinkKind::HtmlRender,
        at: LineRef {
            file: path("src/chat/route.ts"),
            line: 52,
        },
    }]);
    site.runs_as = Fact::determined(RunsAs {
        kind: RunsAsKind::ServiceRole,
        at: LineRef {
            file: path("src/db.ts"),
            line: 3,
        },
    });
    site.context = CallContext {
        runtime: Fact::determined(Runtime::EdgeFunction),
        entrypoint: Traced::complete(vec![
            Entrypoint {
                kind: EntrypointKind::HttpRoute,
                at: LineRef {
                    file: path("src/chat/routes.ts"),
                    line: 9,
                },
                caller_check: Fact::determined(true),
            },
            Entrypoint {
                kind: EntrypointKind::EdgeFunction,
                at: LineRef {
                    file: path("src/chat/route.ts"),
                    line: 20,
                },
                caller_check: Fact::determined(false),
            },
        ]),
    };
    site.limits = CallLimits {
        output_cap: Fact::determined(Setting::Set {
            at: LineRef {
                file: path("src/chat/route.ts"),
                line: 41,
            },
        }),
        timeout: Fact::determined(Setting::NotSet),
        step_limit: Fact::not_determined(reason("a single generation has no steps")),
        unset: UnsetLimits {
            output_cap: WhenUnset::NoLimit,
            timeout: WhenUnset::LibraryLimit {
                limit: "10 minutes".into(),
            },
            step_limit: WhenUnset::NotNeeded,
        },
        agent_loop: Some(LineRef {
            file: path("src/chat/route.ts"),
            line: 38,
        }),
    };
    site
}

// ── Serialization ───────────────────────────────────────────────────────────────────────────

#[test]
fn a_filled_map_survives_the_json_round_trip_unchanged() {
    let mut store = VectorStore::new(loc("src/ingest.ts", 8, 15, &["ingest"]), "chromadb");
    store.name = Fact::determined("acme-docs".into());
    store.access = Fact::determined(StoreAccess::ReadWrite);
    let mut map = AiInventory::build(Found {
        call_sites: vec![filled_call()],
        vector_stores: vec![store],
        unread: Vec::new(),
    });
    let store_id = map.vector_stores()[0].id().clone();
    map.call_sites_mut()[0].vector_stores = Traced::complete(vec![store_id]);
    map.normalize();

    let json = map.to_json().unwrap();
    let back = AiInventory::from_json(&json).unwrap();
    assert_eq!(back, map, "round trip changed the map:\n{json}");
    assert_eq!(back.to_json().unwrap(), json, "second write differs");
    assert_eq!(back.schema_version(), SCHEMA_VERSION);
    assert_eq!(back.identity_version(), IDENTITY_VERSION);
    assert!(json.contains("\"status\": \"constant\""), "{json}");
    assert!(json.contains("\"kind\": \"template file\""), "{json}");
    assert!(json.contains("\"name suggests personal data\""), "{json}");
}

#[test]
fn not_determined_values_survive_the_round_trip_and_read_as_words() {
    let mut site = call("src/a.ts", 3, 1, &["run"]);
    site.model = ModelId::NotDetermined {
        reason: reason("passed as a function argument"),
    };
    site.tools = Traced::partial(Vec::new(), reason("tools set at runtime, not enumerated"));
    let map = build(vec![site]);

    let json = map.to_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        value["call_sites"][0]["model"],
        serde_json::json!({"status": "not determined", "reason": "passed as a function argument"}),
        "model id must say not determined in words:\n{json}"
    );
    assert!(json.contains("\"reason\": \"tools set at runtime, not enumerated\""));
    assert!(json.contains("\"status\": \"not determined\""));
    assert!(
        !json.contains("\"\""),
        "no field may be an empty string:\n{json}"
    );

    let back = AiInventory::from_json(&json).unwrap();
    assert_eq!(back, map);
    let model = &back.call_sites()[0].model;
    assert_eq!(model.value(), None);
    assert_eq!(
        model.display_text(),
        "not determined: passed as a function argument"
    );
}

#[test]
fn an_empty_reason_is_refused_by_the_constructor_and_by_the_reader() {
    assert_eq!(Reason::new("   "), Err(EmptyReason));
    assert_eq!(Reason::new(""), Err(EmptyReason));
    assert_eq!(reason("  set at runtime ").as_str(), "set at runtime");

    let json = build(vec![call("src/a.ts", 1, 1, &[])]).to_json().unwrap();
    let blanked = json.replace(NOT_EXTRACTED, " ");
    assert_ne!(blanked, json, "the fixture must carry a reason to blank");
    assert!(
        AiInventory::from_json(&blanked).is_err(),
        "a blank reason must not read back as a value"
    );
}

#[test]
fn a_new_call_site_starts_with_every_fact_not_determined() {
    let map = build(vec![call("src/a.ts", 1, 1, &["f"])]);
    let value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    let site = &value["call_sites"][0];
    for fact in ["provider", "operation", "runs_as"] {
        assert_eq!(site[fact]["status"], "not determined", "{fact}");
        assert_eq!(site[fact]["reason"], NOT_EXTRACTED, "{fact}");
    }
    assert_eq!(site["model"]["status"], "not determined");
    assert_eq!(site["model"]["reason"], NOT_EXTRACTED);
    for list in ["prompts", "tools", "vector_stores", "inputs", "outputs"] {
        assert_eq!(site[list]["items"], serde_json::json!([]), "{list}");
        assert_eq!(
            site[list]["completeness"]["status"], "not determined",
            "{list}: an unextracted list must not read as complete"
        );
    }
    assert_eq!(site["context"]["runtime"]["status"], "not determined");
    assert_eq!(
        site["context"]["entrypoint"]["items"],
        serde_json::json!([])
    );
    assert_eq!(
        site["context"]["entrypoint"]["completeness"]["status"], "not determined",
        "entrypoints not yet traced must not read as none"
    );
    for fact in ["output_cap", "timeout", "step_limit"] {
        assert_eq!(site["limits"][fact]["status"], "not determined", "{fact}");
    }
}

/// A model call in a shared helper reached by two routes, one that checks the caller and one
/// that does not: the map records both, so the caller check (#726) can report the open one.
#[test]
fn a_call_reached_by_two_endpoints_records_both() {
    let json = build(vec![call("src/ai/helper.ts", 5, 3, &["summarize"])])
        .to_json()
        .unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let endpoint = |line: u32, checked: bool| {
        serde_json::json!({
            "kind": "HTTP route",
            "at": {"file": "src/routes.ts", "line": line},
            "caller_check": {"status": "determined", "value": checked},
        })
    };
    value["call_sites"][0]["context"]["entrypoint"] = serde_json::json!({
        "items": [endpoint(30, false), endpoint(12, true)],
        "completeness": {"status": "complete"},
    });
    let mut map = AiInventory::from_json(&value.to_string()).expect("two endpoints must load");
    map.normalize();
    let back: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    assert_eq!(
        back["call_sites"][0]["context"]["entrypoint"]["items"],
        serde_json::json!([endpoint(12, true), endpoint(30, false)]),
        "both endpoints kept, in a fixed order"
    );
}

/// The coverage statement (#725) reads every not-determined value by one key, `status`, so the
/// model id must not need a special case.
#[test]
fn the_model_id_carries_its_status_under_the_same_key_as_every_fact() {
    let mut pinned = call("src/b.ts", 1, 1, &["g"]);
    pinned.model = ModelId::Literal {
        value: "acme-large-2".into(),
    };
    let map = build(vec![call("src/a.ts", 1, 1, &["f"]), pinned]);
    let value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    let unextracted = &value["call_sites"][0];
    assert_eq!(
        unextracted["model"], unextracted["provider"],
        "a not-determined model id must read exactly like a not-determined fact"
    );
    assert_eq!(
        value["call_sites"][1]["model"],
        serde_json::json!({"status": "literal", "value": "acme-large-2"})
    );
}

#[test]
fn the_model_id_reads_the_same_everywhere() {
    let cases = [
        (
            ModelId::Literal {
                value: "acme-large-2".into(),
            },
            "acme-large-2",
        ),
        (
            ModelId::FromConstant {
                name: "MODEL".into(),
                value: "acme-large-2".into(),
            },
            "acme-large-2 (constant MODEL)",
        ),
        (
            ModelId::EnvironmentDefault {
                variable: "ACME_MODEL".into(),
                default: "acme-small-1".into(),
            },
            "acme-small-1 (default when ACME_MODEL is not set)",
        ),
    ];
    for (model, text) in cases {
        assert_eq!(model.display_text(), text);
        assert!(model.value().is_some());
    }
}

// ── Determinism ─────────────────────────────────────────────────────────────────────────────

fn sample_calls() -> Vec<CallSite> {
    vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/chat.ts", 22, 5, &["reply"]),
        call("src/chat.ts", 3, 1, &[]),
        call("api/summarize.py", 7, 9, &["summarize"]),
        call("src/chat.ts", 40, 3, &["ChatService", "stream"]),
    ]
}

#[test]
fn the_same_input_gives_byte_identical_output_across_two_runs() {
    let first = build(sample_calls()).to_json().unwrap();
    let second = build(sample_calls()).to_json().unwrap();
    assert_eq!(first, second);
    assert!(
        !first.contains("pending"),
        "every id must be assigned:\n{first}"
    );
}

#[test]
fn input_order_never_changes_the_output() {
    let expected = build(sample_calls()).to_json().unwrap();
    let calls = sample_calls();
    let n = calls.len();
    // Every rotation, each forwards and reversed: ten different orders.
    for start in 0..n {
        for reverse in [false, true] {
            let mut order: Vec<CallSite> = (0..n).map(|i| calls[(start + i) % n].clone()).collect();
            if reverse {
                order.reverse();
            }
            assert_eq!(
                build(order).to_json().unwrap(),
                expected,
                "rotation {start}, reversed {reverse}"
            );
        }
    }
}

/// Two entries an extractor reports at the same position still land in one fixed order, and so
/// get the same ids, whichever order they arrive in.
#[test]
fn two_entries_at_the_same_position_land_in_one_order_whatever_the_input_order() {
    let at_same_place = |library: &str| {
        let mut site = call("src/chat.ts", 10, 5, &["reply"]);
        site.library = library.into();
        site
    };
    let one = build(vec![
        at_same_place("openai"),
        at_same_place("@anthropic-ai/sdk"),
    ]);
    let other = build(vec![
        at_same_place("@anthropic-ai/sdk"),
        at_same_place("openai"),
    ]);
    assert_eq!(one.to_json().unwrap(), other.to_json().unwrap());
}

#[test]
fn entries_are_ordered_by_file_then_line_then_column() {
    let map = build(vec![
        call("src/b.ts", 5, 1, &["f"]),
        call("src/a.ts", 9, 20, &["g"]),
        call("src/a.ts", 9, 4, &["g"]),
        call("src/a.ts", 2, 1, &[]),
    ]);
    let order: Vec<(String, u32, u32)> = map
        .call_sites()
        .iter()
        .map(|s| {
            let l = s.location();
            (l.file.as_str().to_string(), l.line, l.column)
        })
        .collect();
    assert_eq!(
        order,
        vec![
            ("src/a.ts".into(), 2, 1),
            ("src/a.ts".into(), 9, 4),
            ("src/a.ts".into(), 9, 20),
            ("src/b.ts".into(), 5, 1),
        ]
    );
}

#[test]
fn ids_do_not_depend_on_the_folder_the_repository_is_checked_out_in() {
    let at = |root: &str| {
        let file = RepoPath::relative_to(root, &format!("{root}/src/chat.ts")).unwrap();
        build(vec![CallSite::new(
            Location {
                file,
                line: 10,
                column: 5,
                scope: Scope::function(["reply"]),
            },
            Language::TypeScript,
            "openai",
        )])
    };
    let a = at("/Users/auditor/work/acme-shop");
    let b = at("/srv/inspections/run-7/acme-shop/");
    let c = at("C:\\inspections\\acme-shop");
    assert_eq!(ids(&a), ids(&b));
    assert_eq!(ids(&a), ids(&c));
    assert_eq!(a.to_json().unwrap(), b.to_json().unwrap());
    assert!(!a.to_json().unwrap().contains("auditor"));
}

#[test]
fn a_path_that_could_carry_a_machine_folder_is_refused() {
    assert_eq!(
        RepoPath::new("/Users/auditor/acme/src/a.ts"),
        Err(RepoPathError::Absolute)
    );
    assert_eq!(
        RepoPath::new("C:\\acme\\a.ts"),
        Err(RepoPathError::Absolute)
    );
    assert_eq!(
        RepoPath::new("src/../../a.ts"),
        Err(RepoPathError::ParentSegment)
    );
    assert_eq!(RepoPath::new("./"), Err(RepoPathError::Empty));
    assert_eq!(
        RepoPath::relative_to("/a/acme", "/a/acme-other/x.ts"),
        Err(RepoPathError::OutsideRoot)
    );
    assert_eq!(path("./src//chat\\route.ts").as_str(), "src/chat/route.ts");
    assert!(serde_json::from_str::<RepoPath>("\"/etc/passwd\"").is_err());
}

// ── Stable identity ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_call_moved_down_five_lines_keeps_its_id() {
    let before = build(vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/other.ts", 4, 1, &["g"]),
    ]);
    let after = build(vec![
        call("src/chat.ts", 15, 5, &["reply"]),
        call("src/other.ts", 4, 1, &["g"]),
    ]);
    assert_eq!(
        id_of(&before, "src/chat.ts", 10),
        id_of(&after, "src/chat.ts", 15)
    );
}

#[test]
fn a_call_moved_inside_its_function_keeps_its_id_while_the_order_holds() {
    // Two calls in one function; the second moves down, still after the first.
    let before = build(vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/chat.ts", 14, 5, &["reply"]),
    ]);
    let after = build(vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/chat.ts", 30, 9, &["reply"]),
    ]);
    assert_eq!(ids(&before), ids(&after));
}

#[test]
fn reordering_two_calls_in_one_function_swaps_their_ids_by_source_order() {
    // The identity rule keys on the ordinal, so the id follows the place in source order: the
    // call that is now first takes the first id. This is the documented behavior.
    let before = build(vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/chat.ts", 14, 5, &["reply"]),
    ]);
    let mut first_moved_below = call("src/chat.ts", 18, 5, &["reply"]);
    first_moved_below.library = "@anthropic-ai/sdk".into();
    let after = build(vec![
        call("src/chat.ts", 14, 5, &["reply"]),
        first_moved_below,
    ]);
    assert_eq!(ids(&before), ids(&after));
    assert_eq!(after.call_sites()[1].library, "@anthropic-ai/sdk");
}

#[test]
fn two_calls_in_one_function_have_different_ids_in_source_order() {
    let map = build(vec![
        call("src/chat.ts", 14, 5, &["reply"]),
        call("src/chat.ts", 10, 5, &["reply"]),
    ]);
    let got = ids(&map);
    assert_ne!(got[0], got[1]);
    let scope = Scope::function(["reply"]);
    let file = path("src/chat.ts");
    assert_eq!(
        got,
        vec![
            EntryId::derive(EntryKind::Call, &file, &scope, 0).to_string(),
            EntryId::derive(EntryKind::Call, &file, &scope, 1).to_string(),
        ]
    );
    assert_eq!(map.call_sites()[0].location().line, 10);
}

#[test]
fn a_renamed_function_gives_its_calls_a_new_id() {
    let before = build(vec![call("src/chat.ts", 10, 5, &["reply"])]);
    let after = build(vec![call("src/chat.ts", 10, 5, &["answer"])]);
    assert_ne!(ids(&before), ids(&after));
    let renamed_class = build(vec![call("src/chat.ts", 10, 5, &["Bot", "reply"])]);
    assert_ne!(ids(&before), ids(&renamed_class));
}

#[test]
fn a_call_moved_to_another_function_or_file_gets_a_new_id() {
    let base = ids(&build(vec![call("src/chat.ts", 10, 5, &["reply"])]));
    let other_fn = ids(&build(vec![call("src/chat.ts", 10, 5, &["stream"])]));
    let top_level = ids(&build(vec![call("src/chat.ts", 10, 5, &[])]));
    let other_file = ids(&build(vec![call("src/chat2.ts", 10, 5, &["reply"])]));
    assert_ne!(base, other_fn);
    assert_ne!(base, top_level);
    assert_ne!(base, other_file);
}

#[test]
fn calls_in_other_functions_keep_their_ids_when_one_function_changes() {
    let before = build(vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/chat.ts", 30, 5, &["stream"]),
    ]);
    let after = build(vec![
        call("src/chat.ts", 10, 5, &["reply"]),
        call("src/chat.ts", 12, 5, &["reply"]),
        call("src/chat.ts", 34, 5, &["stream"]),
    ]);
    assert_eq!(
        id_of(&before, "src/chat.ts", 30),
        id_of(&after, "src/chat.ts", 34)
    );
    assert_eq!(
        id_of(&before, "src/chat.ts", 10),
        id_of(&after, "src/chat.ts", 10)
    );
}

#[test]
fn scope_segments_cannot_run_together_into_the_same_id() {
    let file = path("src/a.ts");
    let ab = EntryId::derive(EntryKind::Call, &file, &Scope::function(["a.b"]), 0);
    let a_b = EntryId::derive(EntryKind::Call, &file, &Scope::function(["a", "b"]), 0);
    assert_ne!(ab, a_b);
    let module = EntryId::derive(EntryKind::Call, &file, &Scope::Module, 0);
    let named_module = EntryId::derive(EntryKind::Call, &file, &Scope::function(["module"]), 0);
    assert_ne!(module, named_module);
}

#[test]
fn a_call_and_a_store_at_the_same_place_have_different_ids() {
    let map = AiInventory::build(Found {
        call_sites: vec![call("src/rag.ts", 5, 1, &["ask"])],
        vector_stores: vec![VectorStore::new(
            loc("src/rag.ts", 5, 1, &["ask"]),
            "chromadb",
        )],
        unread: Vec::new(),
    });
    let call_id = map.call_sites()[0].id().as_str();
    let store_id = map.vector_stores()[0].id().as_str();
    assert!(call_id.starts_with("call-"), "{call_id}");
    assert!(store_id.starts_with("store-"), "{store_id}");
    assert_ne!(call_id[5..], store_id[6..]);
}

#[test]
fn an_id_is_a_kind_prefix_and_sixteen_hex_digits() {
    let id = EntryId::derive(
        EntryKind::Call,
        &path("src/a.ts"),
        &Scope::function(["f"]),
        0,
    );
    let hex = id.as_str().strip_prefix("call-").unwrap();
    assert_eq!(hex.len(), 16);
    assert!(hex
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
}

/// The identity rule is pinned to a value computed outside Rust (SHA-256 over the documented
/// length-prefixed fields). A change here changes every saved id: bump `IDENTITY_VERSION` and
/// update this value on purpose, never to make the test pass.
#[test]
fn the_identity_rule_is_pinned() {
    let id = EntryId::derive(
        EntryKind::Call,
        &path("src/chat/route.ts"),
        &Scope::function(["ChatService", "reply"]),
        1,
    );
    assert_eq!(id.as_str(), PINNED_CALL_ID);
    let store = EntryId::derive(EntryKind::Store, &path("ingest.py"), &Scope::Module, 0);
    assert_eq!(store.as_str(), PINNED_STORE_ID);
}

const PINNED_CALL_ID: &str = "call-dd960bce44f113ed";
const PINNED_STORE_ID: &str = "store-b2c0b6cc64f0280f";

#[test]
fn lists_inside_a_call_are_sorted_and_deduplicated() {
    let input = |name: &str, line: u32| DataInput {
        source: InputSource::RequestField,
        name: name.into(),
        at: LineRef {
            file: path("src/a.ts"),
            line,
        },
        hint: None,
    };
    let mut site = call("src/a.ts", 20, 1, &["f"]);
    site.inputs = Traced::complete(vec![input("title", 9), input("body", 4), input("title", 9)]);
    let map = build(vec![site]);
    let names: Vec<&str> = map.call_sites()[0]
        .inputs
        .items
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(names, vec!["body", "title"]);
}

/// A call inside the anonymous handler passed to `callee(route)` in `src/server.ts`.
fn handler_call(callee: &str, route: &str, line: u32) -> CallSite {
    let segment = Scope::callback_segment(callee, Some(route));
    call("src/server.ts", line, 5, &[segment.as_str()])
}

/// Express-style files register many anonymous handlers side by side. Each is named by the
/// call it is passed to, so a new handler added above leaves the ids below unchanged.
#[test]
fn a_new_handler_added_above_leaves_the_ids_below_unchanged() {
    let before = build(vec![
        handler_call("app.get", "/chat", 10),
        handler_call("app.post", "/summarize", 20),
    ]);
    let after = build(vec![
        handler_call("app.get", "/health", 4),
        handler_call("app.get", "/chat", 14),
        handler_call("app.post", "/summarize", 24),
    ]);
    assert_eq!(
        id_of(&before, "src/server.ts", 10),
        id_of(&after, "src/server.ts", 14),
        "the /chat handler's call moved down but kept its id"
    );
    assert_eq!(
        id_of(&before, "src/server.ts", 20),
        id_of(&after, "src/server.ts", 24),
        "the /summarize handler's call moved down but kept its id"
    );
}

#[test]
fn an_anonymous_callback_is_named_by_the_call_it_is_passed_to() {
    assert_eq!(
        Scope::callback_segment("app.get", Some("/chat")),
        "app.get(\"/chat\")"
    );
    assert_eq!(
        Scope::callback_segment("router\n    .post", Some("/x")),
        "router.post(\"/x\")",
        "white space inside a call chain is dropped"
    );
    assert_eq!(Scope::callback_segment("app.use", None), "app.use()");
    assert_eq!(Scope::callback_segment("  ", Some("/x")), ANONYMOUS);
    let long = "/".repeat(100);
    assert_eq!(
        Scope::callback_segment("app.get", Some(&long)),
        format!("app.get(\"{}\")", "/".repeat(64)),
        "the argument is cut at 64 characters"
    );
    assert_eq!(
        Scope::callback_segment("app.get", Some(&"é".repeat(70))),
        format!("app.get(\"{}\")", "é".repeat(64)),
        "the cut counts characters, not bytes"
    );

    // Two callbacks with the same name share the scope and fall back to the ordinal.
    let map = build(vec![
        handler_call("app.get", "/chat", 10),
        handler_call("app.get", "/chat", 20),
    ]);
    let got = ids(&map);
    assert_ne!(got[0], got[1]);
}

/// A function scope with no names would hash apart from the module top level and give
/// top-level code two possible ids, so no way in, the JSON reader included, can make one.
#[test]
fn a_function_scope_read_from_json_is_never_empty_or_blank() {
    let json = build(vec![
        call("src/a.ts", 1, 1, &[]),
        call("src/b.ts", 1, 1, &["f", "g"]),
    ])
    .to_json()
    .unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["call_sites"][0]["location"]["scope"] =
        serde_json::json!({"kind": "function", "path": []});
    value["call_sites"][1]["location"]["scope"] =
        serde_json::json!({"kind": "function", "path": ["f", "  "]});
    let map = AiInventory::from_json(&value.to_string()).unwrap();
    assert_eq!(
        map.call_sites()[0].location().scope,
        Scope::Module,
        "an empty chain is the module top level"
    );
    assert_eq!(
        map.call_sites()[1].location().scope,
        Scope::function(["f", ANONYMOUS]),
        "a blank name is the anonymous segment"
    );
    let back: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    assert_eq!(
        back["call_sites"][0]["location"]["scope"],
        serde_json::json!({"kind": "module"})
    );
}

#[test]
fn an_anonymous_function_is_a_named_segment_not_the_top_level() {
    assert_eq!(Scope::function([""]), Scope::function([ANONYMOUS]));
    assert_eq!(Scope::function(Vec::<String>::new()), Scope::Module);
    assert_ne!(Scope::function([ANONYMOUS]), Scope::Module);
    assert_eq!(
        Scope::function(["ChatService", "reply"]).display_text(),
        "ChatService.reply"
    );
    assert_eq!(Scope::Module.display_text(), "module top level");
}

/// A newer build may have changed the shape or the identity rule, and a "pending" id means the
/// map was never built: reading either as if it were fine would match the wrong entries.
#[test]
fn a_map_from_a_newer_build_or_with_an_unassigned_id_is_refused() {
    let map = AiInventory::build(Found {
        call_sites: vec![call("src/a.ts", 1, 1, &["f"])],
        vector_stores: vec![VectorStore::new(loc("src/a.ts", 2, 1, &["f"]), "chromadb")],
        unread: Vec::new(),
    });
    let value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    let edited = |pointer: &str, to: serde_json::Value| {
        let mut copy = value.clone();
        *copy.pointer_mut(pointer).unwrap() = to;
        AiInventory::from_json(&copy.to_string())
    };

    let newer_schema = edited("/schema_version", serde_json::json!(SCHEMA_VERSION + 1));
    let error = newer_schema.expect_err("a newer schema version must be refused");
    assert!(
        error.to_string().contains("schema version"),
        "the error must say why: {error}"
    );
    let newer_identity = edited("/identity_version", serde_json::json!(IDENTITY_VERSION + 1));
    let error = newer_identity.expect_err("a newer identity version must be refused");
    assert!(
        error.to_string().contains("identity"),
        "the error must say why: {error}"
    );
    let pending = serde_json::json!("pending");
    assert!(
        edited("/call_sites/0/id", pending.clone()).is_err(),
        "a call site with an unassigned id must be refused"
    );
    assert!(
        edited("/vector_stores/0/id", pending).is_err(),
        "a store with an unassigned id must be refused"
    );

    assert!(
        edited("/schema_version", serde_json::json!(0)).is_ok(),
        "an older schema version still loads"
    );
    assert!(
        edited("/identity_version", serde_json::json!(0)).is_ok(),
        "an older identity version still loads"
    );
}

#[test]
fn ids_are_comparable_only_between_maps_of_the_same_identity_version() {
    let map = build(vec![call("src/a.ts", 1, 1, &["f"])]);
    let json = map.to_json().unwrap();
    let same = AiInventory::from_json(&json).unwrap();
    assert!(map.ids_comparable_with(&same));

    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["identity_version"] = serde_json::json!(IDENTITY_VERSION - 1);
    let older = AiInventory::from_json(&value.to_string()).unwrap();
    assert!(
        !map.ids_comparable_with(&older),
        "ids from an older identity rule must not be matched"
    );
    assert!(!older.ids_comparable_with(&map));
}

/// A fact added later inside a nested struct (the context, the limits, a prompt, a tool, an
/// endpoint) must not stop an older map from loading: it reads as not extracted.
#[test]
fn a_map_written_before_a_nested_fact_existed_reads_it_as_not_extracted() {
    let json = build(vec![filled_call()]).to_json().unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let site = &mut value["call_sites"][0];
    let drop = |object: &mut serde_json::Value, key: &str| {
        object.as_object_mut().unwrap().remove(key).unwrap();
    };
    drop(&mut site["context"], "runtime");
    drop(&mut site["limits"], "timeout");
    drop(
        &mut site["context"]["entrypoint"]["items"][0],
        "caller_check",
    );
    drop(&mut site["prompts"]["items"][0], "size");
    drop(&mut site["prompts"]["items"][0], "includes_input");
    drop(&mut site["tools"]["items"][0], "write_capable");
    drop(&mut site["tools"]["items"][0], "kind");

    let older = AiInventory::from_json(&value.to_string()).expect("an older map must load");
    let site = &older.call_sites()[0];
    let unextracted = Some(NOT_EXTRACTED);
    assert_eq!(
        site.context.runtime.reason().map(Reason::as_str),
        unextracted
    );
    assert_eq!(
        site.limits.timeout.reason().map(Reason::as_str),
        unextracted
    );
    let endpoint = &site.context.entrypoint.items[0];
    assert_eq!(
        endpoint.caller_check.reason().map(Reason::as_str),
        unextracted
    );
    let prompt = &site.prompts.items[0];
    assert_eq!(prompt.size.reason().map(Reason::as_str), unextracted);
    assert_eq!(
        prompt.includes_input.reason().map(Reason::as_str),
        unextracted
    );
    let tool = &site.tools.items[0];
    assert_eq!(tool.write_capable.reason().map(Reason::as_str), unextracted);
    assert_eq!(tool.kind.reason().map(Reason::as_str), unextracted);
    assert_eq!(
        site.limits.output_cap,
        filled_call().limits.output_cap,
        "the facts the older map has are kept"
    );
}

#[test]
fn a_map_written_before_a_section_existed_reads_that_section_as_not_extracted() {
    let json = build(vec![call("src/a.ts", 1, 1, &["f"])])
        .to_json()
        .unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let site = value["call_sites"][0].as_object_mut().unwrap();
    site.remove("limits");
    site.remove("outputs");
    let older = AiInventory::from_json(&value.to_string()).unwrap();
    let site = &older.call_sites()[0];
    assert_eq!(site.outputs, Traced::not_extracted());
    assert_eq!(site.limits, CallLimits::default());
    assert_eq!(
        site.limits.timeout.reason().map(Reason::as_str),
        Some(NOT_EXTRACTED)
    );
}
