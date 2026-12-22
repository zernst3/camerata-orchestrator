//! Schema version 6 (#459): a prompt's kind is a fact, so a prompt the extractor cannot place is
//! listed as not determined, and a prompt carries a note. Version 5 is #835's (PR 1044), which
//! this one follows.

use super::*;

/// The version moved with the change of `PromptRef::kind` (a field's type changed), after
/// version 5.
#[test]
fn the_schema_version_is_past_five_for_the_prompt_kind_fact() {
    // Version 7 (#1132) followed; `stores_status_tests.rs` pins the version itself.
    assert_eq!(SCHEMA_VERSION, 7);
}

/// A version 5 map loads: no map before version 6 held a prompt.
#[test]
fn a_version_5_map_loads() {
    let json = serde_json::json!({
        "schema_version": 5,
        "identity_version": IDENTITY_VERSION,
        "call_sites": [],
        "vector_stores": [],
    });
    let map = AiInventory::from_json(&json.to_string()).expect("a version 5 map loads");
    assert_eq!(map.schema_version(), 5);
}

/// A version 4 map loads: no map before version 6 held a prompt, so its prompt list is empty
/// and its shape is unchanged.
#[test]
fn a_version_4_map_loads() {
    let json = serde_json::json!({
        "schema_version": 4,
        "identity_version": IDENTITY_VERSION,
        "call_sites": [],
        "vector_stores": [],
    });
    let map = AiInventory::from_json(&json.to_string()).expect("a version 4 map loads");
    assert_eq!(map.schema_version(), 4);
}

/// A prompt with its kind not determined, and one with the note, round-trip as plain words.
#[test]
fn a_not_determined_kind_and_the_note_round_trip_as_plain_words() {
    let file = RepoPath::new("src/a.ts").unwrap();
    let prompt = PromptRef {
        role: PromptRole::Instruction,
        span: LineSpan {
            file,
            start_line: 3,
            end_line: 3,
        },
        kind: Fact::not_determined(
            Reason::new("the prompt is read from a file whose path the code builds at runtime")
                .unwrap(),
        ),
        size: Fact::not_extracted(),
        includes_input: Fact::determined(false),
        note: Some(PromptNote::NotTraced),
    };
    let value = serde_json::to_value(&prompt).unwrap();
    assert_eq!(value["kind"]["status"], "not determined");
    assert_eq!(value["note"], "not traced");
    let back: PromptRef = serde_json::from_value(value).unwrap();
    assert_eq!(back, prompt);
}

/// A prompt written before `note` existed reads it as no note.
#[test]
fn a_prompt_without_a_note_reads_as_none() {
    let value = serde_json::json!({
        "role": "messages",
        "span": { "file": "src/a.ts", "start_line": 1, "end_line": 2 },
        "kind": { "status": "determined", "value": { "kind": "inline literal" } },
    });
    let prompt: PromptRef = serde_json::from_value(value).unwrap();
    assert_eq!(prompt.note, None);
    assert_eq!(prompt.kind.value(), Some(&PromptKind::InlineLiteral));
}
