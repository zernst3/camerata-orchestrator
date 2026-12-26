# Contributing

## Branches

`feat/audit-report-export` is the working branch. Day-to-day work lands there.

`main` is the public default branch. At the end of every work session, `feat/audit-report-export`
is merged to `main` through a pull request, using a normal merge commit (not a squash or a
rebase). That keeps `main` from trailing the working branch by more than a day, so what a visitor
sees on the public repository is never stale.

## Before you open a pull request

The same gates run on every merge:

```
cargo fmt --all -- --check
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTFLAGS="-D warnings" cargo test --workspace --locked
```

CI runs the tests under cargo-nextest, split across parallel jobs, plus `cargo test --doc` for
the doctests; green CI is the full test gate (see
[`docs/NEXTEST_GATE.md`](docs/NEXTEST_GATE.md)). Locally, run only the tests of the crates you
touched. A push to a cloud builder branch (`claude/**`, `cloud/**`) runs the light set: the
path, ignore, format and clippy gates plus the tests of the crates the branch changes and the
crates that depend on them. The full suite still runs on every gate branch, the integration
branch, `main` and pull requests into `main`. Put `[full ci]` in a pushed commit's message to get
the full suite on a cloud branch (#1047).

Push clippy-clean commits. Clippy is its own CI job and does not hold up the test jobs, so a
branch push reaches the tests even when clippy is red, but a red clippy still fails the
`Camerata governs its own code` check. Run clippy on the crates you touched before you push
(`RUSTFLAGS="-D warnings" cargo clippy -p <crate> --all-targets --locked -- -D warnings`).

CI also runs `scripts/check-personal-paths.sh`, which fails when a tracked file names a personal
home directory or the private fixture folder. Write example paths as `/Users/auditor/...`. Run
the script before you push.

CI also runs every `scripts/test-*.sh`, the shell tests of the repository's own scripts, in the
"Script tests" job on macOS (`.github/workflows/script-tests.yml`). A script's test is
`scripts/test-<script>.sh`: it builds what it needs in a temp folder, stubs outside tools on
`PATH`, downloads nothing and exits non-zero on any failure. The job finds it by the glob, so a
new script test needs no workflow edit. Run them all with `scripts/ci-script-tests.sh`.

## Ignored tests

A test that exposes a bug is never `#[ignore]`d. It stays red until the fix lands, and a red
branch does not merge; file an issue for the bug and link it from the pull request.

An ignore is allowed only for a harness, for one of these reasons: perf, live network, keychain,
real tokens, outside data, baseline re-approval, external tool or wall time. Every ignored test
has one row on [`.config/test-ignore-allowlist.txt`](.config/test-ignore-allowlist.txt):

```
crates/x/tests/big.rs::measures_throughput  # perf: what the harness measures or needs
```

The ignore attribute's own reason is read as well. One that reads as a known failure (bug,
flaky, broken, fail, failed, fails or failing, known red (also `known-red` and `known_red`), wrong, regression, FIXME, TODO or an issue number
such as `#631`) is refused whatever its row says: that text is where an author admits the real
cause, and no row can bless it.

Wall time is for a correctness test that is ignored only because it is slow. Its row names the
step that runs it, and a `gate step` line on the same list gives that step's command: one
`cargo test` with no `--no-run`, `--list` or `--skip`, naming the package, the test target,
`--ignored` and `--exact` with the test's full path inside its target (cargo passes a filter
that matches nothing, so a near miss would run no test and pass). The gate runs the command as
a plain word list with no shell and requires `1 passed`, so the command holds only letters,
digits, spaces and `- _ : . / =`: no shell operator, variable, wildcard, quote or escape.

Any permitted reason may also name the gate step that runs its test, as in
`live network (gate step generated-skeleton-compiles)`. The same checks hold the step and its
command. A gate runs only the steps written into it, so a `gate step` line defines the step and
wiring it into a gate is separate.

```
crates/x/tests/big.rs::a_slow_test  # wall time (gate step big-run): why it is slow
gate step big-run: cargo test -p x --locked --test big -- --ignored --exact a_slow_test
```

The text after the reason says what the harness needs and never names a vendor or a client:
a word with a capital letter is refused unless it is a common acronym (PDF, OS, API) or an
environment variable name such as `CAMERATA_FIXTURES_DIR`.

`cargo test -p camerata-test-env --test ignore_allowlist` checks the list against every `.rs`
file of the workspace, and CI runs it as the Test-ignore allowlist gate. It refuses, with a
sentence naming the test and its file, an ignored test with no row, a row whose test is gone or
no longer ignored, a reason that is not permitted, a wall time row whose gate step is missing
or any row whose named gate step does not run it, a vendor or client name in a reason and an
ignore whose own reason reads as a known failure. Comments and string literals that mention
`#[ignore]` are not read as ignores. It reads every `.rs` file in the checkout, tracked or not
(cargo's build output, `node_modules` and hidden folders aside), so remove a scratch file with
an ignore before you run it. Build output
is the root `target` folder and any `target` folder holding cargo's `CACHEDIR.TAG`; a source
module folder named `target` is read.

The check covers `#[ignore]` (and `cfg_attr` ignores) only. An `ignore` fence on a doc example
is a code sample, not a test that exposes a bug, and is not checked.

Known limits, each a false refusal you can see and not a missed ignore:

- A module made by a macro (`mod $m { ... }`) or a `#[path]` inside an inline module gets a
  wrong computed path, so a wall time step for such a test is refused until the layout is plain.
- A shared test module (`tests/common/mod.rs`) is taken for its own test target, and
  `--test=x` and `--package` are not read as `--test x` and `-p`; write the step the plain way.
- A test fn a macro makes with an ignore passed in (`#[$m] fn $n()`) cannot be named, so it is
  refused; write the test as a plain fn.

## Running the benchmark tests locally

Some tests grade the scanner against private fixture repositories that are not part of this
repository, and one `#[ignore]`d test serves a local Dioxus app. They read the fixtures from the
folder named by the `CAMERATA_FIXTURES_DIR` environment variable:

```
export CAMERATA_FIXTURES_DIR=/path/to/your/fixtures
cargo test -p camerata-server --test benchmark_supabase_fixture
```

- Variable unset: the tests print `skipping: ...` and pass. That is the normal state on CI and
  on a fresh clone. The one exception is the ignored `dx serve` harness in `camerata-preview`:
  it runs only when asked for with `--ignored`, so an unset variable fails it with a sentence
  naming the variable rather than passing with nothing run.
- Variable set but wrong (the folder is missing or does not hold the expected fixture): the
  tests panic with a message that says what is missing. A mistyped path never passes silently.
  Fix the variable or unset it.

`CAMERATA_BENCHMARK_FIXTURE` points at the benchmark repository itself and wins over
`CAMERATA_FIXTURES_DIR`. `CAMERATA_SWEEP_EXPORTS` names the sweep exports directory for
`release_gate_acceptance`, which is `#[ignore]`d and run by hand with `-- --ignored`.

## Changing the rule corpus

- Editing a rule means bumping its `version` and regenerating the lock with
  `cargo run -p camerata -- corpus lock`. The command refuses to write if a rule changed without
  a bump. Commit `crates/rules/CORPUS_LOCK.toml` together with the rule change.
- The README and `docs/OVERVIEW.md` state the rule and domain counts. A test in
  `crates/rules/tests/readme_rule_count.rs` fails when either doc disagrees with the corpus, and
  its message says which number to change. The same test reads every other markdown file in the
  repository for the headline shape "N rules across M domains", so any doc that quotes the
  headline must quote the real one. The long technical docs the README links are held to the
  same number wherever they state a whole-corpus count of 100 or more; say "every rule" where a
  figure adds nothing. Write the count as plain digits in the shape "N rules across M domains".
- The authoring workflow is in [`docs/RULE_AUTHORING.md`](docs/RULE_AUTHORING.md).

## Changing the crates

The README carries a compact crate diagram and `PLATFORM.md` the full one. Both are generated
from `cargo metadata`, and `crates/rules/tests/docs_crate_graph.rs` fails when a drawn arrow is
not a real dependency, a real dependency is missing from the full graph or the crate count in
either doc is stale. The same test holds the README's "over 500,000 lines" and "10,000+ tests"
to the code, so they can only be floors the code meets. Regenerate the diagram when you add a
crate or a dependency between workspace crates.

## Keeping the build for a long inspection

The build that starts an inspection must finish it, and the rule library is read from the
checkout folder at run time, so a copied binary alone is not a kept build. Before a multi-day
inspection, commit everything, pass the full gate, then run `scripts/keep-scan-build.sh <name>`
(add `--dry-run` first to see the steps). It refuses on a dirty tree, creates the local tag
`scan-build/<name>`, adds a worktree at `camerata-scan-<name>` next to the main checkout, and
builds server, app and CLI there. Start the inspection from that folder and do not pull, edit or
rebuild in it until the inspection is complete. The script never pushes a tag or a branch and
never deletes anything; the tag stays as the record after the folder is removed by hand.

Client inspections start only from that kept folder: the build records whether it has uncommitted
changes, a client inspection will not start on a dirty build, and the build flag is refreshed
whenever a source file under `crates/` changes. The app uses one fixed port, so only one build's
app can be open at a time, and the running inspection owns it: do not open another build's app
until the inspection is complete. If the script fails after creating the tag, it says so and
leaves the tag alone; remove it yourself when you are sure.
