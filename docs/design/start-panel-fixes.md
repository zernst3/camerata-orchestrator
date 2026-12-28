# Four fixes at the start of an inspection

2026-12-28. Section "2. Inspect" of the Inspection screen: what was wrong, what changed, what is open.
All measurements are on made-up repositories. No model was called.

## 1. A cleared spend limit comes back

**Only in the desktop window.** In a browser it does not happen: the click-through deletes the number by
select all and Delete, by select all and Backspace, and by Backspace twice, fast and slow, before a
pre-flight, after one, while one is worked out, after a look at another screen, and with every redraw
120 ms late (`crates/ui/tests/clickthrough/spend_limit.rs`).

**Cause found.** The desktop web view hands the page one key at a time and waits until the page is done
with it. A press of the mouse does not wait. On a busy page a quick press on Inspect overtakes the keys
pressed before it: the last key arrives at the button. The field never hears of it, and the old number is
used. Seen in the real app on WebKit: 70, Backspace, Backspace, a press on Inspect left 7 in the field and
the pre-flight ran with $7.00. With select all and one Delete the lost key leaves all of 70.

**Fix.** Every event carries the time it happened. `typing_guard.js` gives a key that is older than the
last press outside the field to the field that had the focus then. The button keeps the press. Checked
again in the real app: the field stays empty and the pre-flight says "Spend limit: none".

**What is not proven.** The check ran on WebKit for Linux, not on a Mac. The report says that the field
was empty first and that 70 came back after the press. The lost key explains that when the press followed
the deletion at once. If it is seen again after a pause, there is another cause.

**A gap in a file this work leaves alone.** `run_choices.rs` reads the kept choices again when the project
is known only after the screen was drawn, and it takes "nothing was changed" to mean "equal to the
default". An emptied limit equals the default, so a kept 70 would win. In the app the screen is drawn only
once the project is known, so no way to reach this was found. A mark "the person changed something" would
close it.

## 2. A new limit closed the pre-flight

The panel now stays. It says "The spend limit changed. Work out the pre-flight again before you start."
and has one button, **Work out the pre-flight again**, which takes the ticked rules and the choices as they
are then. The earlier figures stay readable, marked as from before the change. Start is off, and a plan
that arrives after the change is thrown away. The other choices of a run closed the panel the same way and
now do the same. While a plan is worked out, Start is off and the panel says why.

## 3. Two estimates on one screen

**Cause.** Both figures use the same number of problems, the same fix model and the same arithmetic. They
differ in the prices for a project whose Backend is **CLI**:

- The box above the button prices every stage at API prices. That is a recorded decision (#336,
  `docs/TECHNICAL.md`, "The cost basis"; a test holds it). Code: `agent_later_stages` in
  `crates/ui-core/src/scan.rs`.
- The pre-flight and the command line price the stages after the finder as the command line tool bills
  them. Code: `agent_later_stages` in `crates/server/src/preflight/wording.rs`. There a cache write costs
  twice the input price, each call carries about 1,700 tokens more, and a fix stage on Haiku is billed at
  the calibration model's price (`CLI_FAST_MODEL_BILLED_AS_CALIBRATION`, measured, reason not known).

A made-up repository of 35,963 lines with 311 rules on the CLI backend:

| Stage | Box | Pre-flight |
|---|---|---|
| Finder | $51.88 | $51.88 |
| Group review | $9.34 | $9.36 |
| Rule fit judge | $9.56 | $17.77 |
| Duplicate check | $1.32 | $2.32 |
| Fix stage | $0.86 | $21.92 |
| **Whole run** | **$72.95** | **$103.25** |

The fix stage is most of the gap, as in the run that was reported. On the API backend both agree
(`estimate_agreement.rs`).

**Which one is wrong: the pre-flight.** An earlier version of this note said that a limit is compared with
what the command line tool reports, and called the box the wrong guide. That was not right. What a run has
spent is worked out from the recorded tokens at list prices, on both backends (`usage_cost_usd` in
`crates/llm/src/llm/pricing.rs`, called by `cli_run.rs`; `UsageMeter::record` adds it up). The tool's own
figure is only kept beside it (`cli_cost_usd`). So a fix stage on Haiku counts at Haiku's price, and the
special price in the pre-flight is out of date.

Two real costs of the CLI backend stay in the spent figure, because they are tokens and not prices: what the
tool adds to each call, and cache writes that last one hour, which cost twice the input price. An estimate at
plain API prices leaves both out.

**First measured point.** A run of an open source app: CLI backend, about 35,000 lines, 311 rules. The spent
figures come from the run's `run_spend.json`. They were handed over for this note and not measured again here.

| Stage | Box (API prices) | Pre-flight | Spent |
|---|---|---|---|
| Finder | $41.33 | $41.33 | $52.60 |
| Group review | $10.38 | $10.06 | $8.51 |
| Rule fit judge | $8.55 | $15.89 | $0.84 |
| Fix stage (Haiku) | $0.77 | $19.49 | $0.43 |
| Duplicate check | $1.18 | $2.08 | $0.52 |
| Clone judge | under $0.01 | $0.08 | $0.04 |
| **Whole run** | **$62.20** | **$88.92** | **$62.94** |

The box is close for the whole run, but not stage by stage: the finder cost more than estimated and the later
stages less. One run is not enough to fit the shares of the stages again, so they stay as they are.

**What follows.** The recorded decision (#336) holds, and the pre-flight, the command line's plan and the
lowest accepted limit should use the prices of the box, for both backends. `CLI_FAST_MODEL_BILLED_AS_CALIBRATION`
and the extra CLI prices of the stages after the finder then go, and the label "projected, API prices" is true.
The rule for the lowest accepted limit stays; its figure goes down with the estimate.

**Not done yet.** The change is in files this work was told to leave alone (`run_plan.rs`, the wording of the
pre-flight's prices and `ui-core/src/scan.rs`). It waits for the word of the person who set that limit.

## 4. The pre-flight took long

**Cause: work done again and again.** The finder cuts the code into pieces, and each piece gets a review
room. `Room::build` searched the **whole repository** for secrets for every room, though its caller had
done so already. The time grew with the size times the number of pieces.

**Fix.** A room now masks the files it shows, whole or as an outline, and no others. A room built from raw
text still shows no secret. The plan prints the same text, byte for byte, on the three repositories
compared. The same rooms are used in a real inspection.

`camerata inspect --plan-only`, release build, one core:

| Repository | Size | Before | After |
|---|---|---|---|
| Plain code, 35,045 lines | 1.3 MB | 1.1 s | 0.6 s |
| Like a real web app, 38,228 lines | 3.4 MB, 16 pieces | 1.6 s | 1.2 s |
| Very long lines, 35,000 lines | 28 MB, 100 pieces | 40.6 s | 6.5 s |

The app's own request (`POST /api/onboard/plan`, 311 rules) in a **debug build**: 42 s before and 11 s
after for the web app. The first number was taken while the process was being sampled, so it is somewhat too
high.

**What is not proven.** Minutes at about 35,000 lines were only reached with very long lines or a debug
build. Which of the two it was in the reported case is not known. Seventeen kinds of unusual files were tried
at 100, 200 and 400 KB. Only a file of some hundred thousand blank lines in a row grew faster than its size
(1.7 s at 400,000).

**What is left, and proposals.** The rest grows with the size only. In the debug build after the fix about
half of it is the search for secrets, done a few times for one plan, and about a quarter is sizing the
requests.

- The finder's estimate is worked out twice for one plan, about a fifth of the time. Handing the first
  result on needs a change in `run_plan.rs`, which this work leaves alone.
- Start works the plan out once more to check the limit. It could keep the plan it has just shown, as long
  as no file and no choice changed.
- The search for secrets could use several cores. Each file is searched on its own.

## Open questions

1. Point 3: may the files named there be changed?
2. Point 4: is one of the three proposals wanted?
