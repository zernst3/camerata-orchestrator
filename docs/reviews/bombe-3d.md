# Review: the Bombe in 3D (`claude/bombe-3d`, #1176)

Reviewed sha: `0046362bc`, against `ab166bff0`, on 2026-12-26.

**VERDICT: CHANGES.** Four small fixes, no rework. The design holds: idle costs nothing, the machine
stops when the work stops, and every broken-graphics case but one ends in a plain background.

All measurements are from a Linux machine without a graphics chip, so times are for drawing in software.
Frame counts do not depend on that.

## Must-fix

1. **The light effects go off for good on a fast computer.** `crates/ui/bombe-scene/src/budget.rs:61`
   (`slow_above_ms`). Frames can only come on a screen refresh, and the threshold ignores that. At 24
   frames a second on a 60 Hz screen a frame comes every 50 ms and the threshold is 50 ms, so one late
   refresh is enough; at 59.94 Hz they go off after 1.5 s without any. The default of 30 does the same
   on 50, 72, 75 and 100 Hz screens. 60 and 120 Hz at the default are fine. The person sees a flatter
   picture until the app restarts or the budget is changed.
   *Fix:* compare with the pace this screen can give (the gap rounded up to whole refreshes, plus a
   fifth), and test 24 at 59.94 Hz and 30 at 75 Hz with one late refresh.
2. **The first screen waits for the machine.** `crates/ui/src/bombe_bg.rs:140` (the start effect). In four
   starts each, the project list was there after 428 to 544 ms with the Bombe on and 117 to 154 ms with it
   off. The start holds the page's only thread while it compiles its shaders and draws (243 ms measured
   alone). A Mac will be faster; nobody has measured how much, though #1176 asks for it.
   *Fix:* start the scene once the first screen has been drawn and the page is quiet, or at once when a
   run starts.
3. **A drawing call that throws leaves a frozen machine during a run.** `stage.rs:242` (`on_frame`). A Rust
   panic is reported and ends in the plain background, as promised. A JavaScript error is not: I made one
   call throw, and the machine stayed on screen, lit and still, `bombe-running` set, no log line. That is
   the one picture this drawing must never show. It is rare.
   *Fix:* let `host.js` own the frame callback, catch what the scene throws, there and in `apply`, and
   report `plain`. Add a click-through that throws in the middle of a run.
4. **The scene's crates escape the supply-chain check.** `.github/workflows/ci.yml:823` reads only the app's
   lock file. The repository's `deny.toml` on `crates/ui/bombe-scene` fails on two unmaintained crates that
   ship inside `scene.wasm`: `cgmath` (RUSTSEC-2026-0196) and `instant` (RUSTSEC-2024-0384), both from
   `three-d`. All third-party licences are on the allowed list and named in the notices.
   *Fix:* run the same check on that manifest too, with the two exceptions, their reasons and a line for
   the scene's own crate in `deny.toml`. This needs no WebAssembly tool.

## Later

- **Breaks no test noticed.** I put six in together, rebuilt the scene, and all 8 click-throughs and the 91
  matching unit tests stayed green. One is probably harmless; the five that matter:
  the loop is not started again after a lost canvas comes back during a run (the machine then stands still
  during a run; test this one with fix 3); a new budget does not bring the effects back; settings that
  arrive while the scene loads are lost; stopping does not free the graphics context; the running machine
  does not light up.
- **No last step on a slow computer.** Without its effects a frame costs about half (277 instead of 573 ms),
  but then it draws back to back. In the real app without a graphics chip a running Bombe took 1.7 to 1.9
  processor cores. See question 3.
- **Nothing rebuilds the scene in CI.** `built.txt` catches a forgotten build and an edited output, but not
  somebody who edits `scene.wasm` and `built.txt` together, nor a new Rust version. Only `--check` does.
- **The log line is wrong for a lost canvas.** It says the background "stays plain" although the machine
  comes back, and it uses up the one line, so a later real failure is not logged (`bombe_bg.rs`, `logged`).
- The frame log for measuring is kept in every run (up to 1.7 MB) and nobody reads it. Idle, the scene holds
  roughly 55 to 85 MB of graphics memory, by window size (computed from its textures, without the canvas itself; not measured).
- The new click-throughs passed three times out of three, once under a full compile, but take 5 to 8 minutes.
  `CAMERATA_CLICK_CPU_SLOWDOWN` does not slow software drawing. The tightest wait is 30 frames in 30 s.
- Two new or changed comment lines carry an em dash (`credentials.rs`, `loading.rs`).

## Questions for the owner

1. **Should the machine turn on every screen while an inspection runs?** Today it stops as soon as the person
   leaves the Inspection screen, and turns again when they come back; I saw it with a real inspection. The
   cause is older than this branch (`cockpit/scan/scan_results.rs:194` follows the job only while that screen
   is open). *Recommendation:* yes, as its own issue; do not hold this branch for it.
2. **Is it fine that battery power changes nothing?** The budget sees slow frames only, so a fast laptop on
   battery draws at full cost. *Recommendation:* accept it, and decide after the measurement on the Mac.
3. **What should a computer do that is too slow even without the effects?** *Recommendation:* drop to about
   5 frames a second. It still visibly turns, and the inspection keeps the processor.

## What I checked

- **Sign of a run:** starts and stops with a load and with the preview. In WebKit (Linux), hidden during a
  run: no frames, one still picture when the run ends, turns again when shown. Failed, stopped and paused
  runs end the same guard, which this branch does not touch; I read that and did not click it.
- **Idle:** 0 frames asked for and 0 drawing calls in 10 s. The real desktop app used 0 % processor idle, and
  again 0 % within 15 s of a preview (the software drawing had a backlog).
- **Memory:** level over 1,983 frames. 60 starts and stops added 1.2 MB and left no textures or buffers.
- **Never in the way:** 828 points across the window all hit the app; the canvas takes no focus.
- **Without 3D:** no WebGL 2, no half-float textures, a failed first picture, a panic, a lost and restored
  canvas, and OFF: plain background, app usable, nothing half drawn. The run is then told by the progress on
  the Inspection screen only. Reduced motion stops the camera; the drums still step, as ruled.
- **Built files:** `scripts/build-bombe-scene.sh --check` gave **the same bytes** here. A changed source
  without a build fails `the_built_scene_matches_its_source`.
- **Security:** the page made no network request; no `unsafe`; the app sets no content rules, so none are
  loosened. No names, paths or hardware in the diff, the built files or any commit. No game named; the look
  is a plain machine under a lamp.
- **The other files:** `credentials.rs` is needed and fixes a real bug (a saved OFF turned itself ON when
  Settings opened). `loading.rs`, `support.rs` and `capture.rs` are needed, and no existing test looked at the
  Bombe, so none is weaker. All other click-throughs now run with it off, as ruled.
- **Merges:** `feat/audit-report-export` and then `feat/one-singular-table` merge without a conflict,
  `style.rs` and the click-through files included, and the result compiles. I did not run its tests.
- Format and clippy (app and scene, warnings as errors) are clean; 216 matching unit tests pass.

## Not checked, and to do on a Mac before the merge

- Whether the Mac's web view draws it, and turns again after minimizing, a covered window and sleep.
- Start time with the Bombe on and off, frame time, and graphics chip use idle and running, with a real
  inspection beside it and on battery (commands in `docs/TECHNICAL.md`).
- The four gallery pictures. The visual check fails until they are approved. Here two captures were
  identical; whether the Mac's Chrome draws them with `--disable-gpu` is open.
- Whether a Mac build gives the same bytes (`--check`).
- An hour-long run. Mine were minutes.
