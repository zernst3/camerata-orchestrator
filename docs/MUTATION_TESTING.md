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
| report export | not yet run | | open item in the repo hardening work order |
| integrity gate | not yet run | | open item in the repo hardening work order |
| camerata-server AI detection (#370, #723) | 2026-12-04 | not run: 247 mutants listed; the baseline and one mutant were timed (caught) | each mutant rebuilds the whole `camerata-server` lib test binary: about 4 minutes of build and 15 seconds of test with incremental builds on, so about 17 hours for the set on this machine. Held for a decision on where to run it |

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

The AI detection set in `camerata-server` is narrowed to the detection code and its tests: a diff
of `crates/server/src/onboard/propose/ai_detect.rs` and `crates/server/src/onboard/propose.rs`
against the base branch (saved as `detect.diff`), only the lib test binary, and only the
`onboard::propose` tests. `--in-place` reuses the checkout's build folder and runs one mutant at a
time.

```
CARGO_INCREMENTAL=1 cargo mutants -p camerata-server --in-diff detect.diff \
  --file crates/server/src/onboard/propose/ai_detect.rs \
  --file crates/server/src/onboard/propose.rs \
  --in-place --test-tool nextest -C --lib \
  -- -E 'test(/^onboard::propose::/)' --test-threads 2
```

Survivors judged equivalent (a change that cannot alter behaviour) should be listed here with the
reason, so the next run does not chase them again.
