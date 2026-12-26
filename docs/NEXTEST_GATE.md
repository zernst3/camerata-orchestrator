# The nextest gate

Issue #340: the same tests, run faster, mostly on GitHub's runners. Nothing is skipped, retried
or filtered out. Only the runner and the scheduling change.

## What changed

- **Runner.** Tests run under [cargo-nextest](https://nexte.st), one process per test, configured
  in `.config/nextest.toml`. Both profiles (`default`, `ci`) use `retries = 0` and
  `fail-fast = false`, and flag a test as slow every 60 s without ever killing it. The `ci`
  profile also writes JUnit to `target/nextest/ci/junit.xml`.
- **Doctests.** nextest does not run them, so every gate also runs `cargo test --doc`.
- **When CI runs.** On every push to `main`, `feat/**`, `fix/**`, `test/**`, `chore/**`,
  `docs/**`, `integrate/**`, `refactor/**`, `perf/**`, `release/**`, `cloud/**` and
  `claude/**`, and on pull requests into `main`. A branch outside these prefixes gets no run,
  so `batch_ready.sh` reports it NOT_READY and it cannot join a batch. A pull request into the
  integration branch gets its run from the branch push on the same commit, not a second one. A
  new push cancels the same branch's older run. When a pull request is merged or closed,
  `.github/workflows/cancel-on-close.yml` cancels its branch's queued and running runs of every
  workflow, since nobody will merge that commit and the runs only hold runners (the arm64 pool is
  small, about five jobs at once by observation, shared by agent builds and UI checks). The shell
  is `scripts/ci-cancel-on-close.sh`, tested by `scripts/test-ci-cancel-on-close.sh`. Exceptions:
  a pull request from a fork, a reopened pull request, a head branch shared with another open
  pull request, and runs created after the close are left alone; a close without merge also
  leaves push-event runs alone, because a reopen restarts only pull-request workflows. GitHub does
  not run pull-request workflows while the pull request has a merge conflict, so a branch closed
  while it conflicts with its base is not covered and its runs finish on their own. Gate branches
  (`feat/gate-*`), the integration branch and `main` keep every run, because the push gate waits on that exact run. A push to a
  cloud builder branch (`claude/**`, `cloud/**`) runs the light set, not the full suite; see
  [The light set on cloud builder branches](#the-light-set-on-cloud-builder-branches) (#1047).
- **Two partitions (#1569).** Each partition job spends about 6.2 minutes on setup (free disk
  space 1.8, system packages 0.4 and the archive download 3.7; checkout, the toolchain and the
  nextest install take the rest) before 13.4 minutes of tests (medians
  of 12 full runs, 2026-12-20). With four partitions they ended near minute 36 while the long tests
  ended near minute 47, so the split bought no wall time and cost 2 jobs and about 12 job-minutes a
  run on a 20-job account pool. Two partitions of about 33 minutes end with the long tests (the run
  is about 2.5 minutes longer at most).
- **CI.** `.github/workflows/ci.yml` runs each gate as its own job, in parallel. One `build` job
  compiles the test binaries once (`cargo nextest archive`), two `test` jobs each run half of
  them from that archive (`--partition count:i/2`; four until #1569, see above), and a `test-long` job runs the two
  very long tests, one runner each (the partitions exclude them by exact name, so every test runs exactly
  once). The `verify-tests` job proves it: `scripts/compare-test-lists.sh` checks the JUnit files
  of every shard against the names a plain `cargo test -- --list` prints, minus `#[ignore]`d
  tests, and fails on any difference. A `rehearsal` job runs the command line's full size
  rehearsal, which is `#[ignore]`d for wall time, on its own runner (#631). The `govern` job ("Camerata
  governs its own code") is green only when every blocking gate is, so a check required under
  that name means what it meant before. It also prints the 30 slowest tests into the job summary.
- **Script tests.** A second workflow, `.github/workflows/script-tests.yml`, runs the shell tests
  of the repository's own scripts, every `scripts/test-*.sh`, in its job "Script tests
  (scripts/test-*.sh)" (#1022). It runs on every pull request into `main` and the integration
  branch and on every push to those two branches. It also takes a manual dispatch, which agent builds
  use to start it on their own branch (#1345); `scripts/test-workflow-dispatch-triggers.sh` keeps that
  trigger on this workflow, `ci.yml` and `ui-checks.yml`. `scripts/ci-script-tests.sh` finds the tests by
  the glob, so a new script test runs with no workflow edit; it runs every test even after one
  fails, and it fails when any test fails or when the glob finds none. The job runs on macOS,
  where most of the scripts it tests (the disk guard, the weekly sweep) run, and downloads
  nothing. It is not one of the jobs `govern` needs, so the required checks are unchanged. Run it
  locally with `scripts/ci-script-tests.sh`.
- **Timings.** `scripts/nextest-slowest.sh` ranks the tests in one or more JUnit files. Download
  the `junit-*` artifacts of a run (partitions and the two long tests) and point it at the folder:
  `scripts/nextest-slowest.sh -n 30 path/to/artifacts`.

## Green CI is the full test gate

The full test suite runs on GitHub, not on the laptop. The pre-push gate keeps only what CI
cannot do (macOS signing, the visual and click checks, deny) plus fmt, and, on the crates changed
since the last push, clippy, nextest and `cargo test --doc`. Every change is pushed to a
throwaway branch first, and the gate pushes the real branch only when CI is green for that exact
commit. There are two full size rehearsals (`#[ignore]`d wall time harnesses), the command
line's (`scan_rehearsal_e2e`) and the app's routes (`app_rehearsal_e2e`, which also checks its
export against the command line's); each runs alone. Both run in CI too, as the `rehearsal` job
("Full size rehearsal") on its own runner, one `cargo test` per rehearsal, the exact
`gate step full-size-rehearsal` commands (#1258); they build on that runner rather than run from
the test archive, so the command is the allowlist's own. The command line's once failed there
(#631): its spend figures then depended on the lint tools on the machine's `PATH`, which the Mac
had and the runner did not. Since #587 and #719 they come from the rig's own fixture tools, so
every machine gets the same figures (see TECHNICAL.md, "Where the full size runs").

Every wall time ignore is run by a named step of the gate, and a row with another permitted
reason may name one too: the live network `generated_skeleton_compiles` row names
`generated-skeleton-compiles`. The step's commands are the `gate step` lines of
[`.config/test-ignore-allowlist.txt`](../.config/test-ignore-allowlist.txt):
`full-size-rehearsal` (the two rehearsals, the `rehearsal` job), `30000-row-export` (the
30,000-row workbook and PDF export, the `export-scale` job on its own runner for its several GB
of memory; before #1258 nothing ran it) and `generated-skeleton-compiles` (the `camerata-scaffold`
library test `skeleton::tests::generated_skeleton_compiles`, run with `--ignored --exact` by its
full path). The local gate script runs only the steps written into it by hand, so wiring
`generated-skeleton-compiles` into the local gate is still to do; it has no CI job.
`scripts/test-ci-workflow-steps.sh`, one of the script tests in `script-tests.yml`, fails when a
wall time `gate step` command is in no workflow, so a new wall time row with no runner breaks
the build. The clippy job also lints the click-through build
(`--features liveview-review`), which the workspace run leaves out. The compiled-PDF key check (a key
printed only in a compiled report PDF is refused, `release_gate::evasion_tests`) is not ignored
and has no step: it takes about two seconds, every CI test job installs the pinned typst
(`scripts/ci-install-typst.sh`) and it runs in the partitions with the rest of the suite (#832).
Where typst is missing it fails with a sentence naming typst, in CI or not; it never skips. The
gate runs each command as a plain word list with no shell and with
`RUSTFLAGS="-D warnings"` as it runs its other cargo steps; it requires `1 passed` in its
result line (a test compiled out by a `cfg` would make cargo report 0 tests and pass). The
allowlist check (`cargo test -p camerata-test-env --test ignore_allowlist`, also the CI job
`ignores`) refuses a wall time row whose step is missing or any row whose named step does not
run the test with `--ignored`, and a step command with a variable, wildcard, quote or escape in
it; see [CONTRIBUTING.md](../CONTRIBUTING.md#ignored-tests).

For the crates you touched, locally:
`CARGO_BUILD_JOBS=3 CAMERATA_NO_KEYCHAIN=1 cargo nextest run -p <crate> --locked --no-fail-fast -j 4`,
plus `cargo test --doc -p <crate>`. `scripts/gate-nextest-local.sh` runs the whole workspace the
same way when you want it (`CAMERATA_NEXTEST_JOBS` changes the 3).

## The light set on cloud builder branches

Issue #1047. With about 30 cloud builders pushing, GitHub ran one or two of our CI runs at a time
(about 17 jobs each), and a release gate's own run once waited past its limit behind builder
runs. A builder's push only needs an early signal; the proof that counts is the full suite where
code lands. So `ci.yml` gives each kind of branch one of two sets:

| Run | Set |
|---|---|
| push to `feat/gate-*`, `feat/audit-report-export`, `main` or any other branch the workflow runs on | full suite, every job as before #1047 |
| pull request into `main` | full suite |
| run asked for by hand (workflow_dispatch), any branch | full suite |
| push to `claude/**` or `cloud/**` with `[full ci]` in the pushed commit's message | full suite |
| push to `claude/**` or `cloud/**` when the changed set cannot be worked out | full suite |
| any other push to `claude/**` or `cloud/**` | light set |

The light set is the personal path gate, the test-ignore allowlist gate, the format gate and the
clippy gate (the same four jobs, unchanged), plus "Changed crate tests (light set)": nextest
(`--profile ci`) and `cargo test --doc` of the crates the push reaches. Nothing in it is weakened:
every test of those crates runs, the two very long tests included when their crate is listed.

**Which crates.** The "CI scope (light set or full suite)" job runs `scripts/ci-scope.sh`, which
reads the files changed since the merge base with `feat/audit-report-export` (every commit of
the branch, not only the last push) and the workspace manifests (`cargo metadata --no-deps
--offline`). A file in a crate's folder counts for that crate. A file outside the crates (a doc,
a script, a fixture) counts for every crate whose files name it by its path, its file name or
its top folder as a quoted string, because tests read those files by path. From there the set
grows to every crate that depends on one of them (normal and build dependencies, transitively)
and every crate whose tests use one of them (a dev-dependency). The job prints the changed files,
the crates each outside file reaches and the final list into its log and summary.

**Fail closed.** The answer is the full suite, never fewer tests, when the script cannot work
the set out: no merge base, no change since it, a manifest cargo cannot read, a file under
`crates/` or `tools/` that is in no crate or a file that changes what every build or CI job
runs (the root `Cargo.toml` and `Cargo.lock`, `rust-toolchain.toml`, the clippy, rustfmt and
deny config, `.cargo/`, `.config/`, `.github/`, the `scripts/ci-*` scripts and any file the
workflow names). If the scope job fails outright, every full suite job still runs: each needs
`scope` and runs unless it answered light. `scripts/test-ci-scope.sh` covers these cases, and
`crates/test-env/tests/ci_light_set.rs` holds the workflow to them (a new job must be put in the
light set or the full suite on purpose).

**The full suite on demand** for a cloud branch: put `[full ci]` (any case) in the message of the
commit you push, or run the workflow by hand from the Actions tab (CI, "Run workflow", pick the
branch). A run by hand on a cloud branch is in that branch's concurrency group, so it replaces
the branch's light run, and the branch's next push replaces it.

**`govern` in each set.** In the full suite it needs every job it needed before #1047, all
passing; the two new jobs may only pass or be skipped. In the light set the four gates, `scope`
and the changed crate tests must pass, and every other job may only pass or be skipped. It
trusts a light answer only for a push to `claude/**` or `cloud/**`. On every other branch the
two new jobs show as skipped and the full suite runs exactly as before; nothing waits on them.

What the light set does not cover: a test that reads another crate's source with no dependency
between the two (the repository-wide source checks in `cli`, `server`, `llm`, `rules` and
`test-env`), the self-measurement gate, the clean container inspection, the full size
rehearsal, the count proof, `cargo deny` and the strict frontier. All of them run on the gate
branch before code lands.

## The `deny` job installs a pinned binary, with no Docker

The `deny` job runs `scripts/ci-install-cargo-deny.sh`, which downloads the cargo-deny release
binary from GitHub and checks it against a pinned version and SHA-256 before unpacking it, the
way nextest is installed. It replaced EmbarkStudios/cargo-deny-action, which built a Docker image
from Docker Hub, where the pull limit turned gates red with no code at fault (#1257). The job
then runs `cargo deny --all-features --log-level warn check advisories licenses sources`, the
command the action ran. To bump cargo-deny, change the version and the checksum in the script
together, taking the checksum from the release page. `scripts/test-ci-install-cargo-deny.sh`
proves a wrong checksum and an archive with no binary both install nothing.

## Why the partitions extract into the checkout

Some tests (in `crates/cli/tests` and `crates/gateway/tests`) find a binary through the
compile-time `env!("CARGO_BIN_EXE_camerata")`, an absolute path baked in when the test is
built. An archive extracted anywhere else leaves that path empty and those tests fail with "No
such file or directory". The partition jobs therefore extract with `--extract-to .`, which
puts the binaries back at `./target`, the path the build job compiled them at (GitHub checks
every job out to the same path). Reading `CARGO_BIN_EXE_*` at run time instead
(`std::env::var`, which nextest sets) would remove the constraint; that is a test change and
has not been made.

## System packages on the runner: the apt retry (#989)

Every job that compiles installs the build's system packages with `scripts/ci-apt-deps.sh`.
On one runner `apt-get update` fetched only the packages.microsoft.com list, and the install
then could not locate any Ubuntu package (exit 100), which cost a rerun of the whole gate. The
script now checks after each update that the Ubuntu archive is listed (`apt-cache policy
libgtk-3-dev` shows a candidate). When it is not, it updates again, up to three more times
10 seconds apart, and then fails with a message that names the runner fault. A failed install
gets one more try after a fresh update. Nothing is skipped: the install always runs, and the
job fails when it cannot. `scripts/test-ci-apt-deps.sh` tests each path with `sudo`, `apt-get`
and `apt-cache` stubbed on `PATH` (no network, nothing installed); the "Script tests" job
runs it with the other script tests.

## Measured (Linux, 4 cores, same commit, binaries already built)

| | `cargo test --workspace` | nextest |
|---|---|---|
| test binaries | 190 (+ 30 doctest targets) | 190 |
| tests | 14,300 (14,281 run, 19 ignored) | 14,300 (14,281 run, 19 skipped) |
| doctests | 11 (10 run, 1 ignored) | the same 11, through `cargo test --doc` (11 s) |
| wall time, 4 tests at once | 3,102 s | 1,646 s (no priority override) |
| wall time, `-j 3` | | 1,502 s (with the priority override) |

The test names match one for one. On CI the four partitions ran 3,645, 3,596, 3,544 and 3,496
tests (14,281 together).

The suite's floor is two tests,
`ai_audit::runner_adoption_tests::a_resumed_30k_site_calibration_resubmits_nothing_already_absorbed`
and its `..._with_a_warm_call_...` twin: 20 to 37 minutes each on a GitHub runner (about 21
minutes for the first one locally), where every other partition finishes in 10 to 15 minutes
including setup. CI gives each its own runner and `.config/nextest.toml` starts both first
locally. Making those tests faster is the largest remaining gain, for both runners; more
partitions cannot help until then.

## Local affected-crate command and serialization

Local nextest is 0.9.152 (the version CI pins). For the crates you touched:
`CARGO_BUILD_JOBS=3 CAMERATA_NO_KEYCHAIN=1 cargo nextest run -p <crate> --locked --no-fail-fast -j 4`
(four tests at once, three build jobs, the limits the shared machine already uses), plus
`cargo test --doc -p <crate>` for doctests.

Tests marked `#[serial_test::serial(...)]` (about 1,050, mostly `process_env`) serialize with an
in-process lock. Under nextest every test is its own process, so the environment, statics and
current directory they guarded are no longer shared at all, and the lock is redundant but
harmless. The remaining risk is state shared outside the process (fixed file paths, fixed ports,
the keychain). A scan of the test sources found only literal path strings used as fixture data,
no fixed `/tmp` files and no fixed ports bound by tests, and tests use per-test temp folders.
`CAMERATA_NO_KEYCHAIN=1` keeps the keychain out. The full suite passes under nextest on CI.
