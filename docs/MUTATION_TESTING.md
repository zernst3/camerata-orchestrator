# Mutation testing

Mutation testing changes the code in small ways (a `>` becomes `>=`, a function returns an empty
list) and checks that some test fails. A change no test notices is a "survivor": a place where the
tests would not catch a real bug.

## Runs so far

| Crate | Date | Result | What was done |
|---|---|---|---|
| camerata-checks | 2026-10-22 to 23 | 6,380 mutants: 2,062 caught, 44 missed, 93 timeouts, 4,181 unviable; catch rate 97.9% (caught / caught + missed, timeouts left out) | the figure the README quotes; cargo-mutants 27.1.0, about six hours, the crate's own tests only. The 44 misses were ledgered for follow-up (26 in client-facing checkers, 18 minor) |
| camerata-rules | 2026-10-28 | 64 survivors | `crates/rules/tests/mutation_kills.rs` kills the real ones |
| camerata-secrets | 2026-10-28 | survivors in `detect.rs` and `firebase.rs` (count not recorded) | `crates/secrets/src/tests/` detector_edges.rs, firebase_spans.rs, twin_boundaries.rs and json_walk.rs |
| governed-run push guard (#415) | 2026-12-04 | `governed_push.rs` plus the two run push steps (`publish_implementation`, `publish_resolution`): 4 caught, 2 unviable, 0 missed | cargo-mutants 27.1.0 generates only whole-function mutants here; the two engagement checks inside `governed_run_push` were removed by hand for the failing-first run, and nine tests failed. The run's name filter also matched two `DriverControls` field mutants in `execute_dev_implement_run` that this change does not touch; the filtered tests do not cover them |
| Fix states (#404) | 2026-12-06 | `crates/app-core/src/fix_state.rs`: 56 mutants, 50 caught, 0 missed, 0 timeouts, 6 unviable; catch rate 100%. The first run, before review round 1, was 47 mutants, 42 caught, 0 missed, 5 unviable | cargo-mutants 27.1.0, nextest as the test tool, about 6 minutes. No survivor: the rule table and the exhaustive sweep over the evidence enums in `fix_state_tests.rs` and `fix_state_sweep_tests.rs` caught every mutant. The unviable ones replace a return value with a default the type does not have |
| inspection schedule record and store (#491) | 2026-12-06 | `crates/app-core/src/inspection_schedule.rs`: 44 mutants, 38 caught, 6 unviable, 0 missed. `crates/server/src/schedules.rs`: 30 mutants, 18 caught, 12 unviable, 0 missed | cargo-mutants 27.1.0, `--in-place`. The app-core run used the crate's own tests (85 seconds); the server run filtered to `--lib schedules::` (51 minutes), since the whole server suite per mutant would take hours. Every unviable mutant replaces a return value with `Default::default()` on a type that has no `Default` |
| rule corpus fail closed (#628) | 2026-12-06 | scoped to the changed functions (`unloaded_rule_files`, `load_corpus_for_scan`, `refuse_unloaded_rules`, `join_plain`, `InspectionStore::refuse_unloaded_rules_for_run`, `export_rules::rules_for_run`, `build_product_package_with_stem`, `SnapshotRefusal::code` and its `Display`): 25 mutants, 19 caught, 3 missed, 3 unviable on the first run. The 3 misses were the two halves of the ledger test in `unloaded_rule_files` (`\|\|` to `&&` and each `==` to `!=`); `either_ledger_mark_refuses_and_another_skip_does_not` kills them, and the rerun of that function caught 9 of 9. Final: 22 caught, 0 missed, 3 unviable (each a `Default::default()` for a type with no default) | cargo-mutants 27.1.0, `--in-place` with incremental builds, the build and the tests limited to `crates/server/tests/corpus_fail_closed_e2e.rs` (`--cargo-arg=--test=corpus_fail_closed_e2e`), about 21 minutes for both runs. Not mutated: the `SnapshotRefusal` arm added to `gated_release` in `lib.rs` (a whole-function mutant of that route would rebuild far more than this change), which no app route reaches today because each reads its rules through `rules_for_run` first; the command line's own check in `inspect_cmd.rs` is held by `crates/cli/tests/inspect_corpus_fail_closed_e2e.rs` |
| rule corpus fail closed, round 2 (#628) | 2026-12-07 | scoped to the functions round 2 changed (`load_corpus_for_scan`, `corpus_folder_failure`, `review_corpus_with_problem`, `CorpusProblem::into_message`, `load_review_corpus_checked`, `load_review_corpus_strict`): 24 mutants, 19 caught, 0 missed, 5 unviable (each a `Default::default()` for a type with no default). The empty folder check (`&&` to `||`), the walk failure named as the folder (`==` to `!=`) and the deleted `NotLoaded` arm that keeps the refusal unwrapped are each caught | cargo-mutants 27.1.0, `--in-place --cap-lints false` (the default lint cap rebuilds the whole workspace under new flags), tests limited to `corpus_fail_closed_e2e`, `fix_decision_export_critical_e2e` and `corpus_load_failure_e2e`, in two runs (the first stopped at a time limit after 13 mutants, the second tested the rest). The filter also took four field deletions in `set_escalation_budget` and `set_sample_size` (the same file, settings code this change does not touch and these tests do not drive); they were missed and are outside this scope |
| report export | not yet run | | open item in the repo hardening work order |
| integrity gate | not yet run | | open item in the repo hardening work order |
| camerata-ai-detect (AI detection, #370 and #723) | 2026-12-04 | 237 mutants: 201 caught, 2 missed, 18 timeouts, 16 unviable; catch rate 99.0% (caught over caught and missed: the 18 timeouts and 16 unviable are left out). 2026-12-05 rerun of `string_literals` after the escaped character literal fix: 45 mutants, 37 caught, 0 missed, 8 timeouts. 2026-12-06 rerun after the `'\''` fix: the same 45, 37 caught, 0 missed, 8 timeouts. One survivor is left, ledgered as equivalent below | cargo-mutants 27.1.0, about 18 minutes, the crate's own tests only. The first run (240 mutants) missed 13; `crates/ai-detect/src/tests/edge.rs` kills 11 of them and `find_bytes` lost a guard no caller can reach. Every timeout is a mutant that makes the lexer loop forever |
| schedule history (#493) | 2026-12-06, round 2 2026-12-07 | Round 1: app-core `schedule_history.rs`: 84 mutants, 65 caught, 0 missed, 19 unviable. Server `schedule_history.rs` (the run mapping and the store): 38 mutants, 31 caught, 0 missed, 7 unviable. Round 2 (the #271 transitions, the folder sync): app-core `schedule_history.rs` again: 82 mutants, 63 caught, 0 missed, 19 unviable. Server, the changed store functions (`append_text`, `open_to_append`, `missing_folders`, `folders_to_sync`): 25 mutants, 19 caught, 4 missed, 2 unviable; the 4 were in the untested branch for a file created by another writer between two opens, so `open_to_append` now tries `create_new` first and opens the existing file only on AlreadyExists. Its rerun: 5 mutants, 2 caught, 1 missed, 2 unviable. The one left is ledgered as equivalent below | cargo-mutants 27.1.0, `--in-place`, nextest; the app-core runs used the crate's own tests, the server runs the server library tests named `schedule_history` (round 1 about 68 minutes; round 2 55 and 9 minutes). The run mapping did not change in round 2 (docs only), so its round 1 result stands. The first app-core run missed 6 (Display forms and two accessors); `the_plain_forms_are_the_values_themselves` kills them |

The raw cargo-mutants output (`mutants.out/`) is not kept in the repository. The camerata-checks
totals above are the ones recorded from that run's summary when it finished; they cannot be
re-derived without running it again. The camerata-secrets count and the caught, timeout and
unviable totals for both 2026-10-28 runs were not recorded. The next run should copy its totals
into this table.

## camerata-rules

Most of the 64 survivors were corpus build gates (a high or critical rule needs a citation and a
fix, a SEC rule needs a CWE, CWE codes must be well formed, severity bounds are declared). Every
test ran those gates over the clean shipped corpus and asserted an empty offender list, which a
gate replaced by "return nothing" also passes. `mutation_kills.rs` hands each gate a planted
offender beside a twin that must not be flagged and asserts the exact offender list. It also covers
the remaining survivors: `RuleKind` display, `is_defect_kind`, `Filter::And`, role derivation, the
canonical form's control-character escaping, the freshness date math and the watermark editor.

## camerata-secrets

Several `detect.rs` survivors changed only where a PEM match ends (whether the footer is part of
it), never the redacted text, so the redaction tests could not see them. `detector_edges.rs` pins
those spans, the 16-character first-line floor, the redaction-marker rescan, the JWT payload decode
cap and `first_secret`.

The `firebase.rs` survivors led to a real fix: a Google key in its own object followed by a
Firebase config was misread as the public Firebase web key, left readable in client artifacts and
dropped from the findings. It is now reported. `firebase_spans.rs` holds the failing-first cases and
tests for the bracket matcher's comment, string, division and nesting handling.

`twin_boundaries.rs` kills the `twins.rs` survivors (word and identifier boundaries of the
public-twin rules, each negative case paired with a positive control) and `json_walk.rs` kills the
`json.rs` survivors (redacted key counts and the JSON path format).

## How to run

```
cargo install cargo-mutants
cargo mutants -p camerata-rules
cargo mutants -p camerata-secrets
```

The AI detection code is its own crate so that its run rebuilds only that crate (about two
seconds per mutant instead of about four minutes for a mutant inside `camerata-server`).
`--in-place` reuses the checkout's build folder and runs one mutant at a time; incremental builds
are on for this run only.

```
CARGO_INCREMENTAL=1 cargo mutants -p camerata-ai-detect --in-place
```

The new branch in the server that sets the `AI app` label (`detect_frameworks` and
`detect_stack_with_ai_manifests` in `onboard/propose.rs`) is not mutated, since each mutant would
rebuild the server. A test per branch outcome covers it instead (`ai_signal_tests.rs`: a file with a
signal adds the label and one without does not; an unread dependency file adds the label and its
signal only when it names an AI library).

Survivors judged equivalent (a change that cannot alter behaviour) should be listed here with the
reason, so the next run does not chase them again.

## camerata-ai-detect

The first run missed 13 mutants, all in the comment and string lexer. The "round 3" tests in
`edge.rs` kill 11: a comment is removed exactly from its opener to its closer (XML and Gradle), code
right after a block comment is read from its first byte, a lone Rust lifetime does not open a
string, scanning resumes right after an escaped character literal, an escape skips exactly one
character and a file cut off inside a string or character literal is still read. `find_bytes` now
uses `bytes.get(from..)?`, which drops a bounds guard no caller could reach.

One survivor is equivalent and is ledgered here:

- `worth_lexing` returning `true`. It is a speed filter only: it skips lexing a file that holds no
  provider host and no specifier scheme or CDN, and with no such word in the file no literal can
  match either, so lexing every file gives the same signals.

The first run's other survivor, `< i + 10` becoming `<= i + 10` in the escaped character literal
of `string_literals`, was not equivalent: the mutant was the correct code. `'\u{FFFFF}'` closes 10
bytes on, so the old bound read it byte by byte and a `'"'` after it opened a string that hid the
next host. The bound is now `<= i + 11` (Rust's `'\u{10FFFF}'` and C's `'\U0001F600'` are the
longest escaped literals), and `edge.rs` has a five-digit, a six-digit and a C case, each failing
before the fix. The rerun of `string_literals` misses nothing.

cargo-mutants does not change the `+ 3` where the search for an escaped literal's closing quote
starts, so a review found that bug by hand: starting at `+ 2` let `'\''` close on the quote it
escapes, and a `'"'` after it then hid the next host. `edge.rs` has a Rust and a C case for it,
each failing before the fix.

## Schedule history (#493)

One survivor is equivalent and is ledgered here:

- In `open_to_append` (`crates/server/src/schedule_history.rs`), the guard `e.kind() ==
  ErrorKind::AlreadyExists` replaced with `true`. The file is created with `create_new` first;
  any other error from that create (a missing folder, no permission to create) means the file is
  not there, so the mutant's open of an existing file fails too and the append still returns an
  error. Only the error's wording can differ, and no caller reads it beyond showing it.
