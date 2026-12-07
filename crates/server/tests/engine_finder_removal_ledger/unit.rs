//! The ledger check's own tests, on made-up ledgers and sources (#523).

use super::source_scan::{code_only, holds, identifiers, public_items, terms_in, Term};
use super::{caller_problems, carry_over_problems, problems};

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// A file with no row is named, and so are a doubled row, an unknown verdict and a kept file
/// that is gone. Rows for other folders and the Agent finder are left alone.
#[test]
fn the_check_names_a_file_with_no_row_and_every_other_fault() {
    let files = paths(&[
        "crates/server/src/ai_audit/a.rs",
        "crates/server/src/ai_audit/b.rs",
        "crates/server/src/ai_audit/c.rs",
        "crates/server/src/ai_audit/d.rs",
    ]);
    let ledger = "\
| Path | Lines | Tests | Verdict | Reason | Story |
|---|---|---|---|---|---|
| `crates/server/src/ai_audit/b.rs` | 1 | 0 | keep | used | |
| `crates/server/src/ai_audit/c.rs` | 1 | 0 | delete | engine | #526 |
| `crates/server/src/ai_audit/c.rs` | 1 | 0 | delete | twice | #526 |
| `crates/server/src/ai_audit/d.rs` | 1 | 0 | maybe | unsure | |
| `crates/server/src/ai_audit/gone.rs` | 1 | 0 | keep | was used | |
| `crates/server/src/ai_audit/gone_too.rs` | 1 | 0 | delete | engine | #526 |
| `crates/server/src/ai_audit/agent_finder/run.rs` | 1 | 0 | edit | a caller | #527 |
| `crates/server/src/onboard.rs` | 1 | 0 | edit | a caller | #526 |
";
    let exists = |p: &str| files.iter().any(|f| f == p);
    assert_eq!(
        problems(&files, ledger, &exists),
        vec![
            "crates/server/src/ai_audit/a.rs has no ledger row".to_string(),
            "crates/server/src/ai_audit/c.rs has 2 ledger rows, not one".to_string(),
            "crates/server/src/ai_audit/d.rs has the verdict `maybe`; a verdict is one of keep, \
             move, delete"
                .to_string(),
            "crates/server/src/ai_audit/gone.rs is marked keep but the file is gone; mark it move \
             or delete, or restore it"
                .to_string(),
        ]
    );
}

/// A row with an empty reason is refused (round 1 accepted `| path | | | keep | | |`), and a
/// row inside a fenced code block is an example, not a row.
#[test]
fn the_check_refuses_a_row_with_no_reason_and_reads_no_fenced_row() {
    let files = paths(&[
        "crates/server/src/ai_audit/a.rs",
        "crates/server/src/ai_audit/b.rs",
    ]);
    let ledger = "\
| Path | Lines | Tests | Verdict | Reason | Story |
|---|---|---|---|---|---|
| `crates/server/src/ai_audit/a.rs` | 1 | 0 | keep |  | |

```text
| `crates/server/src/ai_audit/b.rs` | 1 | 0 | keep | an example | |
```
";
    let exists = |_: &str| true;
    assert_eq!(
        problems(&files, ledger, &exists),
        vec![
            "crates/server/src/ai_audit/b.rs has no ledger row".to_string(),
            "crates/server/src/ai_audit/a.rs gives no reason; a row says why".to_string(),
        ]
    );
}

/// The caller check names a swept file with no caller row (with the terms it holds), a doubled
/// row, an unknown change, an edited or untouched file that is gone and an empty reason. The
/// folder's own file rows are not caller rows.
#[test]
fn the_caller_check_names_a_hit_with_no_row_and_every_other_fault() {
    let hits = vec![
        (
            "crates/server/src/onboard.rs".to_string(),
            vec!["audit_repo"],
        ),
        (
            "crates/server/src/lib.rs".to_string(),
            vec!["uses_prior_manifest"],
        ),
        (
            "crates/ui/src/gallery.rs".to_string(),
            vec!["\"engine\"", "Engine finder"],
        ),
        (
            "crates/server/src/ai_audit/audit_run.rs".to_string(),
            vec!["audit_repo"],
        ),
    ];
    let ledger = "\
| `crates/server/src/onboard.rs` | 1 | 0 | edit | the finder branch | #526 |
| `crates/server/src/lib.rs` | 1 | 0 | edit | the carry-forward | #525 |
| `crates/server/src/lib.rs` | 1 | 0 | edit | again | #525 |
| `crates/server/src/consensus.rs` | 1 | 0 | delete | consensus goes | #525 |
| `crates/server/src/gone.rs` | 1 | 0 | edit | was a caller | #527 |
| `crates/server/src/odd.rs` | 1 | 0 | rewrite | unsure | #527 |
| `crates/server/src/quiet.rs` | 1 | 0 | none |  | |
| `crates/server/src/ai_audit/audit_run.rs` | 980 | 0 | delete | the entry | #526 |
";
    let present = [
        "crates/server/src/onboard.rs",
        "crates/server/src/lib.rs",
        "crates/server/src/odd.rs",
        "crates/server/src/quiet.rs",
    ];
    let exists = |p: &str| present.contains(&p);
    assert_eq!(
        caller_problems(&hits, ledger, &exists),
        vec![
            "crates/server/src/lib.rs has 2 caller rows, not one".to_string(),
            "crates/ui/src/gallery.rs holds `\"engine\"`, `Engine finder` but has no caller row"
                .to_string(),
            "crates/server/src/ai_audit/audit_run.rs holds `audit_repo` but has no caller row"
                .to_string(),
            "crates/server/src/gone.rs is marked edit but the file is gone; mark it delete or \
             drop the row"
                .to_string(),
            "crates/server/src/odd.rs has the change `rewrite`; a change is one of edit, delete, \
             none"
                .to_string(),
            "crates/server/src/quiet.rs gives no reason; a row says why".to_string(),
        ]
    );
}

/// A file marked move or delete must name, in its row, every item it shares; items it keeps to
/// itself and rows marked keep are not asked about.
#[test]
fn the_carry_over_check_names_a_shared_item_the_row_leaves_out() {
    let ledger = "\
| `crates/server/src/ai_audit/scan_passes.rs` | 9 | 0 | move | Carry over: `chunk_files` to `routing.rs`. | #526 |
| `crates/server/src/ai_audit/audit_run.rs` | 9 | 0 | delete | `audit_repo`, the entry. | #526 |
| `crates/server/src/ai_audit/fix_stage.rs` | 9 | 0 | keep | stays | |
";
    let shared = |path: &str| -> Vec<(String, Vec<String>)> {
        let users = |list: &[&str]| paths(list);
        match path {
            "crates/server/src/ai_audit/scan_passes.rs" => vec![
                (
                    "chunk_files".to_string(),
                    users(&["crates/server/src/ai_audit/routing.rs"]),
                ),
                (
                    "PARALLEL_CONCURRENCY".to_string(),
                    users(&[
                        "crates/server/src/ai_audit/fix_stage.rs",
                        "crates/server/src/ai_audit/detail_regen.rs",
                    ]),
                ),
            ],
            "crates/server/src/ai_audit/audit_run.rs" => vec![(
                "audit_repo".to_string(),
                users(&["crates/server/src/onboard.rs"]),
            )],
            _ => vec![("anything".to_string(), users(&["crates/x.rs"]))],
        }
    };
    assert_eq!(
        carry_over_problems(ledger, &shared),
        vec![
            "crates/server/src/ai_audit/scan_passes.rs is marked move but its row does not name \
             `PARALLEL_CONCURRENCY`, which crates/server/src/ai_audit/fix_stage.rs and 1 more \
             uses; say where it is carried over or that it goes with the file"
                .to_string()
        ]
    );
}

/// Whole-word terms do not match a longer identifier; part terms do, and quoted or spaced
/// terms match as written.
#[test]
fn the_sweep_matches_whole_words_and_longer_forms_only_where_asked() {
    let word = Term {
        text: "audit_repo",
        whole_word: true,
    };
    assert!(holds("crate::ai_audit::audit_repo(&x)", &word));
    assert!(!holds("onboard::audit_repos_with_llm(&x)", &word));
    assert!(!holds("pre_audit_repo()", &word));
    assert_eq!(
        terms_in("intel::rescan_alternatives_handler(s)"),
        vec!["rescan_alternatives"]
    );
    assert_eq!(terms_in("json!(\"engine\")"), vec!["\"engine\""]);
    assert!(terms_in("const BATCH_RULE_BATCH_SIZE: usize = 15;").is_empty());
    assert!(terms_in("an engine_pin.rs and a FitBy::Engine").is_empty());
}

/// Comments and literals are not code: a name only they mention is not a use.
#[test]
fn code_only_drops_comments_and_literals_and_public_items_reads_top_level_items() {
    let source = r##"
// uses hidden_a
/// a doc link to [`hidden_b`]
/* hidden_c /* nested hidden_d */ */
fn f<'a>(x: &'a str) -> char {
    let s = "hidden_e \" still hidden_f";
    let r = r#"hidden_g "quoted" hidden_h"#;
    let q = '"';
    let e = '\'';
    shown_a(s, r, q, e);
    shown_b::<'a>()
}
"##;
    let ids = identifiers(&code_only(source));
    for hidden in [
        "hidden_a", "hidden_b", "hidden_c", "hidden_d", "hidden_e", "hidden_f",
    ] {
        assert!(!ids.contains(hidden), "{hidden} read as code");
    }
    for hidden in ["hidden_g", "hidden_h"] {
        assert!(!ids.contains(hidden), "{hidden} read as code");
    }
    for shown in ["shown_a", "shown_b", "f", "x", "s", "r", "q", "e"] {
        assert!(ids.contains(shown), "{shown} missed");
    }

    let items = "\
pub(super) fn a(x: u8) {}
pub const B: usize = 1;
pub(crate) const fn c() {}
pub async fn d() {}
#[derive(Debug)]
pub struct E {
    pub field: u8,
}
impl E {
    pub fn inner(&self) {}
}
pub use other::*;
pub mod m;
pub(in crate::x) enum F { G }
pub type H = u8;
fn private() {}
";
    assert_eq!(public_items(items), vec!["a", "B", "c", "d", "E", "F", "H"]);
}

/// An escaped bar inside a cell (a `grep` pattern in code) does not split the row.
#[test]
fn an_escaped_bar_stays_inside_its_cell() {
    let rows = super::table_rows(
        "| `docs/USER_GUIDE.md` | 9 | | edit | `grep 'a\\|b'` finds them | #527 |\n",
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].verdict, "edit");
    assert_eq!(rows[0].reason, "`grep 'a|b'` finds them");
}
