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
  `docs/**` and `integrate/**`, and on pull requests into `main`. A pull request into the
  integration branch gets its run from the branch push on the same commit, not a second one. A
  new push cancels the same branch's older run. Gate branches (`feat/gate-*`), the integration
  branch and `main` keep every run, because the push gate waits on that exact run.
  `ci.yml` also has a `workflow_dispatch` trigger (no inputs) that runs the full set; the agent-build publish job uses it, with the `ui-checks.yml` and `script-tests.yml` dispatches, on each draft PR's branch.
- **Two partitions on the integration branch (#1569); four on `main` for now.** Each partition job spends about 6.2 minutes on setup (free disk
  space 1.8, system packages 0.4 and the archive download 3.7; checkout, the toolchain and the
  nextest install take the rest) before 13.4 minutes of tests (medians
  of 12 full runs, 2026-12-20). With four partitions they ended near minute 36 while the long tests
  ended near minute 47, so the split bought no wall time and cost 2 jobs and about 12 job-minutes a
  run on a 20-job account pool. Two partitions of about 33 minutes end with the long tests (the run
  is about 2.5 minutes longer at most). `main` keeps four until #942's fix (commit 0684f997 on the
  integration branch: the app scan job reads its end only after the run's lock is free) reaches it:
  with two partitions `main`'s `cockpit_resume_tests` hit that race twice in two runs.
  `scripts/test-workflow-runner-pool.sh` asks for two once `crates/server/src/jobs/end_hold.rs` is in
  the tree.
- **CI.** `.github/workflows/ci.yml` runs each gate as its own job, in parallel. One `build` job
  compiles the test binaries once (`cargo nextest archive`), four `test` jobs each run a
  quarter of them from that archive (`--partition count:i/4`; two on the integration branch, see above), and a `test-long` job runs the two
  very long tests, one runner each (the partitions exclude them by exact name, so every test runs exactly
  once). The `verify-tests` job proves it: `scripts/compare-test-lists.sh` checks the JUnit files
  of every shard against the names a plain `cargo test -- --list` prints, minus `#[ignore]`d
  tests, and fails on any difference. The `govern` job ("Camerata
  governs its own code") is green only when every blocking gate is, so a check required under
  that name means what it meant before. It also prints the 30 slowest tests into the job summary.
- **Timings.** `scripts/nextest-slowest.sh` ranks the tests in one or more JUnit files. Download
  the `junit-*` artifacts of a run (partitions and the two long tests) and point it at the folder:
  `scripts/nextest-slowest.sh -n 30 path/to/artifacts`.

## Green CI is the full test gate

The full test suite runs on GitHub, not on the laptop. The pre-push gate keeps only what CI
cannot do (macOS signing, the visual and click checks, deny) plus fmt, and, on the crates changed
since the last push, clippy, nextest and `cargo test --doc`. Every change is pushed to a
throwaway branch first, and the gate pushes the real branch only when CI is green for that exact
commit. The full size rehearsal (an `#[ignore]`d wall time harness) stays in the local gate: run on a
GitHub runner from the test archive it failed (its spend limit assertion), so it is not a CI job yet.
There are two full size rehearsals, the command line's (`scan_rehearsal_e2e`) and the app's routes
(`app_rehearsal_e2e`, which also checks its export against the command line's); each runs alone as
`RUSTFLAGS="-D warnings" cargo test -p camerata --locked --test <file> -- --ignored --exact <test name>`.

For the crates you touched, locally:
`CARGO_BUILD_JOBS=3 CAMERATA_NO_KEYCHAIN=1 cargo nextest run -p <crate> --locked --no-fail-fast -j 4`,
plus `cargo test --doc -p <crate>`. `scripts/gate-nextest-local.sh` runs the whole workspace the
same way when you want it (`CAMERATA_NEXTEST_JOBS` changes the 3).

## Why the partitions extract into the checkout

Some tests (in `crates/cli/tests` and `crates/gateway/tests`) find a binary through the
compile-time `env!("CARGO_BIN_EXE_camerata")`, an absolute path baked in when the test is
built. An archive extracted anywhere else leaves that path empty and those tests fail with "No
such file or directory". The partition jobs therefore extract with `--extract-to .`, which
puts the binaries back at `./target`, the path the build job compiled them at (GitHub checks
every job out to the same path). Reading `CARGO_BIN_EXE_*` at run time instead
(`std::env::var`, which nextest sets) would remove the constraint; that is a test change and
has not been made.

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
