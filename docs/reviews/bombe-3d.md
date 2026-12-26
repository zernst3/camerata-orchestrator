# Review: the Bombe in 3D (`claude/bombe-3d`, #1176)

EARLY VERSION, about half done. Reviewed sha: `0046362bc`, against `ab166bff0`.

**VERDICT so far: CHANGES** (small ones; no rework)

## Must-fix so far

1. The light effects switch off for good on a fast computer: 24 frames a second on a 60 Hz screen, and
   the default of 30 on 50, 72, 75 and 100 Hz screens (`crates/ui/bombe-scene/src/budget.rs`,
   `slow_above_ms`).
2. The first screen waits for the machine: projects list after 0.43 to 0.54 s with it, 0.12 to 0.15 s
   without, software drawing (`crates/ui/src/bombe_bg.rs`, start effect).
3. A drawing call that throws leaves a frozen, bright machine during a run, with no log line
   (`crates/ui/bombe-scene/src/stage.rs`, `on_frame`).
4. The scene's own lock file is outside the licence and advisory check; two of its crates are
   unmaintained by the repository's own rule.

Still open: breaking lines on purpose, the merges, clippy, the visual check.
