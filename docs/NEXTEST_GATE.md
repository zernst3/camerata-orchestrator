# The nextest gate

Issue #340: the same tests, run faster, mostly on GitHub's runners. Nothing is skipped, retried
or filtered out. Only the runner and the scheduling change.

## What changed

- **Runner.** Tests run under [cargo-nextest](https://nexte.st), one process per test, configured
  in `.config/nextest.toml`. Both profiles (`default`, `ci`) use `retries = 0` and
  `fail-fast = false`, and flag a test as slow every 60 s without ever killing it. The `ci`
  profile also writes JUnit to `target/nextest/ci/junit.xml`.
- **Doctests.** nextest does not run them, so every gate also runs `cargo test --doc`.
- **CI.** `.github/workflows/ci.yml` runs each gate as its own job, in parallel. One `build` job
  compiles the test binaries once (`cargo nextest archive`), four `test` jobs each run a
  quarter of them from that archive (`--partition count:i/4`), and a `test-long` job runs the two
  very long tests, one runner each (the partitions exclude them by exact name, so every test runs exactly
  once). The `verify-tests` job proves it: `scripts/compare-test-lists.sh` checks the JUnit files
  of every shard against the names a plain `cargo test -- --list` prints, minus `#[ignore]`d
  tests, and fails on any difference. The `govern` job ("Camerata
  governs its own code") is green only when every blocking gate is, so a check required under
  that name means what it meant before. It also prints the 30 slowest tests into the job summary.
- **Timings.** `scripts/nextest-slowest.sh` ranks the tests in one or more JUnit files. Download
  the `junit-*` artifacts of a run (partitions and the two long tests) and point it at the folder:
  `scripts/nextest-slowest.sh -n 30 path/to/artifacts`.

## Swapping it into the local gate

`scripts/gate-nextest-local.sh` is the local equivalent of the old `cargo test` gate:

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo nextest run --workspace --locked -j 3`
4. `cargo test --doc --workspace --locked`

To swap it in, install nextest once (`cargo install cargo-nextest --locked`, or the release
binary) and, in the private pre-push gate, replace the `cargo test --workspace ...` line, and
the fmt and clippy lines if they are there, with a call to `scripts/gate-nextest-local.sh`. Keep
the other steps of that gate (the personal path check, the self-measurement suite, the visual
baselines) as they are: the script does not run them.

`-j 3` (three tests at once) leaves cores for builds on the shared machine. Set
`CAMERATA_NEXTEST_JOBS` to change it, for example `CAMERATA_NEXTEST_JOBS=8` when nothing else
is running. To go back, restore the `cargo test` line; nothing else depends on nextest.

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
