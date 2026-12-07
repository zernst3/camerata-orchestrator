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
| AI pattern rules (#371: `crates/checks/src/ai_app/patterns/`) | 2026-12-06 | 230 mutants: 141 caught, 53 missed, 36 unviable, 0 timeouts. Rerun of the 53 after the kill tests: 49 caught, 4 missed, all four ledgered as equivalent below (190 caught over 194 caught and missed, 97.9%) 2026-12-06 rerun after the round 2 and 3 changes (server data bodies, the call destination, the `apiKey` value, the runtime fact): 386 mutants in `browser_provider.rs`, `code.rs` and `runtime.rs`, each tested. 11 missed, all ledgered as equivalent below; 5 timeouts, each a mutant that makes a scan loop forever; the rest caught or unviable | cargo-mutants 27.1.0, about 22 minutes, `--in-place` on `runtime.rs`, `browser_provider.rs`, `code.rs` and `mod.rs`, the `ai_app::patterns` tests only. Every `runtime.rs` mutant was caught in the first run. The rerun took about three hours on a loaded machine in three passes (a first run stopped before its deadline, then two `--iterate` runs that test only what is missed or untested). Every `runtime.rs` mutant was caught again |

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

## AI pattern rules (#371)

The first run missed 53 mutants. The checker's rule ids and interest globs were never asked for:
`planted_tests.rs` now gathers findings the way an inspection does (a checker runs only when a
selected rule is one of its ids and one of its globs matches a file), and the registry test asserts
the list is not empty. `browser_provider/tests.rs` adds three cases: the `= true` assignment form, a
constructor or fetch cut off before its closing parenthesis and a binding passed as a call's last
argument. `code.rs` adds exact tests for `enclosing_paren`, `identifiers_in`, `initializer_of`,
`statement_end` and `unquote`, which the checker tests had only reached through `contains`.

Four survivors are equivalent and are ledgered here:

- `worth_reading` returning `true`. It is a speed filter only: a file without the switch's name
  and without a provider host cannot hold either case, so reading every file gave the same
  findings. No longer a survivor since round 2: an unreadable file worth reading is now a
  `NotAssessed` row, so the filter decides which unreadable files get one, and the
  unreadable-file test catches it.
- The `*next != b'='` guard in `set_to_true` replaced with `true`. Without it `== true` leaves
  `= true` after the first `=`, which does not start with `true`, so the answer is the same.
- `close + 1` becoming `close * 1` in `enclosing_call` and in `call_arguments`. The range then
  ends before the closing parenthesis instead of after it, and a parenthesis holds no identifier
  and starts no string.

The rerun added kill tests for the rest: a `getServerSideProps` with a space or type parameters
before its parameters and a declaration cut off at the end of the file, a server data function
name outside `pages/`, an `apiKey` value with brackets and commas in it and one that ends before a
later public variable, a constructor left open that names its key binding, an inline axios config
object with a provider URL in its body, and `initializer_of` on `==`, a `;` after an annotation, a
default type parameter and an annotation cut off at the end of the file. Guards in
`binding_equals` that no input could change were removed instead of ledgered. Eight more
survivors are equivalent:

- `at + 1` becoming `at - 1` or `at * 1` in `option_values`, twice on the line (the value's start
  and where its end is looked for). The value then starts on the `:` or the character before it,
  which holds no identifier and starts no string, and the end found is the same.
- The `is_bare` guard in `option_values` replaced with `true`. A quoted name followed by `,` or `}`
  is not an option (`{ "apiKey" }` is not valid code), and the string's own range holds no
  identifier and no public name, so the answer is the same.
- `r.start > at` becoming `>=` in `server_data_bodies`. An initializer starts after its `=`, so it
  never starts at the name.
- `close + 1` becoming `close - 1` or `close * 1` in `function_body_after`. The body range then
  ends before its closing brace, and no call starts there.
