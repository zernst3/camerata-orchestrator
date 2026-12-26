# Review: the Bombe in 3D (`claude/bombe-3d`, #1176)

## Second look, 2026-12-26

Reviewed sha: `35c32ae02`, only the difference since `0046362bc`.

**VERDICT: APPROVE.** Must-fixes 1 to 3 are done as I meant them. I found no new must-fix.

**One condition before the merge, outside this verdict:** must-fix 4 below, the supply-chain check of the
scene's crates with its two exceptions (`cgmath`, `instant`). It is open on purpose and waits for the owner's
word. The list for the Mac at the end of this file stands too.

### Must-fixes

None.

### The three fixes, tried

1. **Light effects: done.** On 19 steady screen rates from 30 to 360 Hz, with every limit from 15 to 60, a fast computer
   keeps the effects at the default of 40 ms, and a slow one still loses them. At the default limit of 30, a change
   between 60 Hz and 30, 50, 72, 75, 100, 120 or 144 Hz in the middle of a run does no harm either. Some other
   changes still switch the effects off, see "Later" 1.
2. **First screen: done.** Six starts each: the project list was there after 108 to 155 ms with the Bombe on
   and 101 to 119 ms with it off (before: 428 to 544 ms on). The machine starts about 0.7 s after the page
   opens and then still holds the page once, for up to 0.8 s here where the processor draws it. How long that
   is on a Mac belongs to the Mac list.
3. **A call that throws: done.** I threw at eleven moments: in the first picture, in the first frame of the loop,
   in a resize, in four changes of the settings (drift, budget, colours, run ends), while stopping, while the
   lost canvas is built again and in its first picture, and with a panic. Each time: plain background or a clean
   end, no frame asked for afterwards, graphics memory given back (not looked at after the panic). After a throw in the first picture or while
   stopping, the next start works. One moment is not covered, see "Later" 2.

### The loop in `host.js`

- **Two loops at once, or a loop after a stop:** no. 30 random series of starts, stops, settings,
  resizes, lost and returned canvases, with pauses from none to 200 ms: at the end the machine always turned
  when a run was on, with one frame per refresh, and nothing was asked for when it was off or idle.
- **Quick restarts in the real app:** 12 rounds of six fast OFF/ON presses, a run starting 0 to 300 ms
  after them. One canvas each time, and the machine turned whenever the run was on.
- In WebKit (Linux) it turns again after a lost canvas and after being hidden during a run.

### Breaks planted

All six old breaks are noticed now, each by its own test. The sixth, a start in the middle of a run that is
told "not running", is not harmless as I had guessed: the machine then stands still.

Of 19 new ones, 12 are noticed: a run that waits for a quiet page, a machine that does not wait at all, a
"Loading" list taken for the first screen, a throw not caught in a frame or in a setting, a setting that cancels
the rebuild of a returned canvas, one log line for everything, and five in the frame budget. Seven are not:

- in `host.js`, an old run that is still listened to (line 52), a late start that is not dropped (line 80), and
  frames that are not taken back (lines 25 and 73). My random series found each of them: a dead machine during a
  run, a loop after a stop, two loops at once;
- the end of the waiting after ten seconds (`scene_file.rs:89`): a page that never rests would get its machine only
  when a run starts;
- in `budget.rs`, the longest gap that counts as the screen's own (line 15) and forgetting old gaps (line 150);
- a change of the system's reduced motion while idle: the still picture is not drawn again. Cosmetic.

### Built files, idle, tests

- `scripts/build-bombe-scene.sh --check`: the same bytes. Idle: 0 frames asked for and 0 drawing calls in 10 s
  after a start and in 5 s after a run; also 0 in WebKit (3 s and 1.5 s).
- All 14 Bombe click-throughs (9 min 37 s here), the 221 matching unit tests, format, and clippy with warnings
  as errors (app and scene) pass. No names, paths or hardware in the difference or its commits.
- Not done again: the full test suite, the other click-throughs, the two scratch merges, anything on a Mac.

### Later

1. **A screen that changes its rate can still cost the effects.** `budget.rs:147`. The window of 30 frames in
   which the rate changes mixes both rates. At the default limit that takes a rarer change, such as 120 to 48 Hz (8 % of
   the moments) or 75 to 50 Hz (6 %). With the limit set to 24, a change from 60 to 30 Hz, which a laptop's power
   saving can cause, hits 35 % of the moments. The effects then stay off until the budget is changed or the app
   restarts. *Fix:* switch them off only after two slow windows in a row. In my simulation that ended all of
   these cases, and slow computers were still caught. Add a test with a change of the rate.
2. **An error while the canvas is taken away is not caught.** `stage.rs:319`. If clearing the old scene throws there,
   `hidden` is never reported. When the canvas comes back it lies opaque black behind the app, until the Bombe
   is switched off, with no log line. I had to force this one; it is very unlikely and shows no lit machine.
   *Fix:* report `hidden` before the scene is dropped.
3. **Tests for what guards the loop** (the unnoticed breaks above): a small test of `host.js` with a stand-in for
   the scene, which needs no drawing and is fast.
4. A canvas that is lost again in the moment between its return and the next frame ends in the plain
   background until the Bombe is switched off and on. That is safe; I would leave it.

Of the first review's "Later", the five unnoticed breaks, the log line and the two dashes are done. The rest stands,
and so do its questions.

---

## First review, 2026-12-26

Reviewed sha: `0046362bc`, against `ab166bff0`, on 2026-12-26.

**Verdict then: CHANGES** (replaced by the second look above). Four small fixes, no rework. The design
holds: idle costs nothing, the machine stops when the work stops, and every broken-graphics case but one ends in a plain background.

All measurements are from a Linux machine without a graphics chip, so times are for drawing in software.
Frame counts do not depend on that.

### Must-fix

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

### Later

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

### Questions for the owner

1. **Should the machine turn on every screen while an inspection runs?** Today it stops as soon as the person
   leaves the Inspection screen, and turns again when they come back; I saw it with a real inspection. The
   cause is older than this branch (`cockpit/scan/scan_results.rs:194` follows the job only while that screen
   is open). *Recommendation:* yes, as its own issue; do not hold this branch for it.
2. **Is it fine that battery power changes nothing?** The budget sees slow frames only, so a fast laptop on
   battery draws at full cost. *Recommendation:* accept it, and decide after the measurement on the Mac.
3. **What should a computer do that is too slow even without the effects?** *Recommendation:* drop to about
   5 frames a second. It still visibly turns, and the inspection keeps the processor.

### What I checked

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

### Not checked, and to do on a Mac before the merge

- Whether the Mac's web view draws it, and turns again after minimizing, a covered window and sleep.
- Start time with the Bombe on and off, frame time, and graphics chip use idle and running, with a real
  inspection beside it and on battery (commands in `docs/TECHNICAL.md`).
- The four gallery pictures. The visual check fails until they are approved. Here two captures were
  identical; whether the Mac's Chrome draws them with `--disable-gpu` is open.
- Whether a Mac build gives the same bytes (`--check`).
- An hour-long run. Mine were minutes.
