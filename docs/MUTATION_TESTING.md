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
| report export | not yet run | | open item in the repo hardening work order |
| integrity gate | not yet run | | open item in the repo hardening work order |
| camerata-ai-detect (AI detection, #370 and #723) | 2026-12-04 | 237 mutants: 201 caught, 2 missed, 18 timeouts, 16 unviable; catch rate 99.0% (caught over caught and missed: the 18 timeouts and 16 unviable are left out). 2026-12-05 rerun of `string_literals` after the escaped character literal fix: 45 mutants, 37 caught, 0 missed, 8 timeouts. 2026-12-06 rerun after the `'\''` fix: the same 45, 37 caught, 0 missed, 8 timeouts. One survivor is left, ledgered as equivalent below | cargo-mutants 27.1.0, about 18 minutes, the crate's own tests only. The first run (240 mutants) missed 13; `crates/ai-detect/src/tests/edge.rs` kills 11 of them and `find_bytes` lost a guard no caller can reach. Every timeout is a mutant that makes the lexer loop forever |
| camerata-checks `model_calls` (model call sites, #458) | 2026-12-07 | Round 2 run over every file of the module: 774 mutants: 527 caught, 55 missed, 0 timeouts, 192 unviable in the first run. After `model_calls/tests/mutation_kills_round2.rs` and the new review tests, reruns of the misses caught 41 of the 55. Final: 568 caught, 14 missed, 192 unviable; catch rate 97.6% (caught over caught and missed). The 14 are ledgered as equivalent below. Round 1 (2026-12-06, six files): 526 mutants, final 388 caught, 9 missed, 129 unviable | cargo-mutants 27.1.0 on all eleven files, `mod.rs` and `table.rs` included, in two shards of about 41 and 34 minutes, then reruns of the misses of 8 and 9 minutes. In `table.rs` the rows are mutated too: each row fills its fields over `sdk(...)` defaults, so a mutant can delete a field, and a test reads every row by a call |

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

The model call-site extractor (#458) is a module of `camerata-checks`, so its run is limited to its
files and to its own tests by name; `--iterate` then retests only the mutants the last run missed.

```
CARGO_INCREMENTAL=1 cargo mutants -p camerata-checks --in-place \
  -f crates/checks/src/model_calls/ecma.rs -f crates/checks/src/model_calls/ecma_values.rs \
  -f crates/checks/src/model_calls/ecma_writes.rs -f crates/checks/src/model_calls/python.rs \
  -f crates/checks/src/model_calls/python_values.rs \
  -f crates/checks/src/model_calls/python_writes.rs -f crates/checks/src/model_calls/receiver.rs \
  -f crates/checks/src/model_calls/resolve.rs -f crates/checks/src/model_calls/scoped.rs \
  -f crates/checks/src/model_calls/mod.rs -f crates/checks/src/model_calls/table.rs \
  -- --lib -- model_calls
```

Since round 2 of its review the run covers every file of the module: `mod.rs` (which files are read,
and what a stopped reader reports) and the functions in `table.rs` (`hints`, a prefilter, and
`methods_named`) can drop a call too. The table's rows are mutated as well: each row sets its
fields over the defaults of `sdk(...)`, and cargo-mutants deletes one field at a time, so a row
no call reads shows up as a survivor. `mutation_kills_round2.rs` reads each such row by a call.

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

## camerata-checks `model_calls`

The first run missed 111 mutants. `model_calls/tests/mutation_kills.rs` kills 102 of them: renamed
and member `require` bindings, which constructions are SDK clients, where a client stored on `this`
or `self` is visible, options objects held in constants or spread, shorthand options, the Vercel AI
SDK model value through constants, the constant-hop limit on every path in both languages, shadowing
by parameters and locals, scopes through objects, assignments, fields and lambdas, Python import
aliases, dict entries, class attributes and `os.environ`. They also pin the exact length and key-shape limits.
Writing them settled one behaviour: a chain of constants is named by the constant that holds the
value in the code (`C0` in `const C1 = C0`), which is where a reader would change it.

Nine survivors of the first run are equivalent and are ledgered here; all nine survive the round 2
run too:

- `worth_parsing` returning `true`. It is a speed filter only: a file with none of the table's
  names has no import, client or call the extractor could match, so parsing it gives nothing.
- The guard `v.kind() == "identifier"` in `Imports::add_require` returning `true`. The other value
  kinds of a `{ key: value }` pattern (a nested pattern or a default) insert a key no code looks up,
  so the names the file uses are bound the same way.
- The three guards in the JavaScript `assigned_key` (`is("value")` twice and `is("right")`)
  returning `true`, and the guard on `right` in the Python `assigned_key`. A construction can only be
  the value of a declarator or field, and a construction on the left of an assignment has a member
  or subscript as its parent, never the assignment, so the guard never sees a false case.
- The guard `object.kind() == "object"` in `option` returning `true`. The only extra case it lets
  through is a constant that aliases another constant object (`const A = B`), which it then reads
  correctly; every other kind still ends as "built outside".
- The guard `expr.kind() == "assignment"` in Python `record_assignment` returning `true`. It differs
  only for an augmented assignment to a name the module never assigned, which fails at runtime.
- `&&` becoming `||` in `shared_operation`. The shape rule matches method paths of two segments or
  more, and every such path in the table has one known operation, so the shapes never disagree and
  never lack one. `every_method_path_the_shape_rule_can_match_has_one_known_operation` fails if a
  table change ever breaks that.

Round 2 (2026-12-07) ran every file of the module, and new tests kill 41 of its 55 misses. In
`review_values.rs`: the JavaScript write tracking (`++`, `delete`, a write to another key and a loop
with no declaration). In `mutation_kills_round2.rs`: each Python member write on its own, an aliased
import, a walrus in a lambda, a `global` in a nested function, the table rows no other test read
(the Vercel factories and provider functions, the LangChain and LlamaIndex wrappers and Google's
`GenerativeModel`), which rows cite a second page and the shape rule across the three Anthropic
packages. Nine of the 14 left are the ledger above; five more are equivalent:

- `at + 1` becoming `at * 1` in `option`, the start of the spread check after the matched key.
  `members[at]` is the matched pair or shorthand, never a spread, so starting one member earlier
  finds the same spreads.
- Deleting the arm `"identifier" => Vec::new()` in Python `member_targets`. The default arm returns
  the targets among an identifier's named children, and it has none.
- Deleting `provider` from the `@anthropic-ai/bedrock-sdk` and `@anthropic-ai/vertex-sdk` rows.
  Every client in those rows is hosted, so a call through one always takes the hosted reason, and a
  call the shape rule finds takes the "made in another file" reason. The row's provider is never
  read; it states the model maker for a reader.
- `hints` returning `vec![""]`. Every file contains the empty string, so every file is parsed: the
  same as `worth_parsing` returning `true` above, a speed filter only.
