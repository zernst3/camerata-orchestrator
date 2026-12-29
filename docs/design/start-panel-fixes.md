# Four fixes at the start of an inspection

2026-12-28. Section "2. Inspect" of the Inspection screen: what was wrong, what changed, what is open.
All measurements are on made-up repositories. No model was called.

## 1. A cleared spend limit comes back

**Three causes, and two of them are in a browser too.** An earlier version of this note said that it happens
only in the desktop window. A review showed that this was wrong.

1. *A press overtakes a key (desktop window).* The web view hands the page one key at a time and waits until
   the page is done with it. A press of the mouse does not wait. On a busy page a quick press on Inspect
   overtakes the keys pressed before it: the last key arrives at the button, the field never hears of it, and
   the old number is used. Seen in the real app on WebKit: 70, Backspace, Backspace, a press on Inspect left 7
   in the field and the pre-flight ran with $7.00. With select all and one Delete the lost key leaves all of 70.
2. *A late redraw brings an older text (everywhere).* The app drew the text of the field again after each key.
   On a busy page that redraw comes late. The guard against it (`typing_guard.js`) did not know the text from
   before the first key, and it forgot a text at the first redraw that brought it, though a second one can come.
3. *The first repair made a new gap.* A redraw between two keys that were given back to the field undid the
   first one (700, three Backspaces 100 ms apart, left 7). A key that can't be given back, such as an arrow, was
   skipped and the next one landed in the wrong place (70 became 705).

**The rule.** This is a spend limit. A key may get lost. A number that nobody typed must never be used.

**Fix.**

- *The app no longer writes in the limit field while a person types* (`OwnTextField` in
  `crates/ui/src/own_text_field.rs`). It reads what is typed and draws nothing back, so no redraw, late or not,
  can bring an older number. This is the simpler way, and it does not depend on the guard. Only a limit the app
  chose itself, such as the one kept for another project, is put in, by a new field. The limits of **Start again
  on this build** and of **Run what remains** use the same field. The second one was found by a later review:
  no pre-flight stands between it and the run, and on a very slow screen 1250.75 was sent as 1255.
- *A key a press has overtaken* is given to the field that had the focus then. Every event carries the time it
  happened, so such a key can be told. The button keeps the press. The first key that can't be given back
  (an arrow, Home, Tab, a paste) ends this until the next press, and the keys after it are lost.
- *The guard for all other fields* now starts with the text from before the first key and keeps a text until a
  later one was seen. A field that is being given keys keeps its list of older texts.

The other way that was weighed, to let the press on Inspect wait until all keys have arrived, has no signal to
wait for: the page can't ask the web view whether keys are still on their way.

**What is left.** On a busy page a press on **Start inspection** right after a key in the limit field can come
before that key. The run then starts with the limit the pre-flight on screen names. That number was typed and
shown, but it is not the last one.

**Proof by repetition.** The click-throughs of the limit, of fast typing and of an unticked rule (ten tests)
ran 22 times on a machine kept busy, four cores with a load of 4 to 7. No run failed. They wait for events and no
longer for a fixed time. After the field of a resume was changed too, the tests of all three limit
fields and of fast typing (eleven) ran 21 times more in the same way. No run failed.

**What is not proven.** The check in the real app ran on WebKit for Linux, not on a Mac.

**Known and left as it is**, from the review:

- The last press is remembered for good. If the clock of the computer jumps back, letters typed in another
  field go to the earlier one until the clock has caught up. Forgetting the press at the first key that is not
  older is enough.
- After two quick presses (another field, then a button) a key meant for the first field goes to the second.
- A field that is hidden or disabled by its `fieldset` can't take the focus, and the key then goes into the
  field that was pressed. A check that the focus arrived would close it.
- A key of an input method (`isComposing`, key code 229) is typed as a plain letter.
- The unit test of the guard passes without a word when `node` is not installed.

- The app can't take back the first key of a field within two seconds, because the guard takes the text from
  before that key for an older one. In a field that turns down what is typed, such as "Day of month" of a
  routine, 31 and then 5 goes on showing 315 while the app keeps 31. Nothing wrong is saved. Such a field could
  use its own handling.
- The limits form in the settings has ordinary fields. No run starts from it, and it shows what was saved.

**The gap in `run_choices.rs` is closed.** An emptied limit was once taken for "nothing was chosen" when the
project became known only later. The file now marks what the person chose (`Made`).

## 2. A new limit closed the pre-flight

The panel now stays. It says "The spend limit changed. Work out the pre-flight again before you start."
and has one button, **Work out the pre-flight again**, which takes the ticked rules and the choices as they
are then. The earlier figures stay readable, marked as from before the change. Start is off, and a plan
that arrives after the change is thrown away. The other choices of a run closed the panel the same way and
now do the same. While a plan is worked out, Start is off and the panel says why.

The rules are part of the plan as well. A rule ticked or unticked after the pre-flight was still started with
the old list. The screen now compares the rules a press on Inspect would send at this moment with the ones the
plan was made for: which rules, for which repositories, with which alternative, custom rules too. If they
differ the panel says "The choices for this run changed. Work out the pre-flight again before you start."
Start compares once more when it is pressed. A look at another repository's rules changes nothing.

## 3. Two estimates on one screen

This part describes the state before the repair.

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

**Done**, after the owner approved the one cost figure on 2026-12-28. A run that was saved before this
change keeps the estimate it was saved with, so on the CLI backend its older, higher figure stays.

- One calculation: the pre-flight adds up the same function the box reads (`agent_later_stages` in
  `ui-core/src/scan.rs`, and `estimate_run_cost_by_repo` for the engine finder). The estimate has no CLI
  prices left. `CLI_FAST_MODEL_BILLED_AS_CALIBRATION` is gone.
- The lowest accepted limit is worked out as before, from the new figure. `run_plan.rs` and `cost_cap.rs`
  needed no change. The spent figure and how a run stops at its limit are the same as before.
- A made-up run of two small repositories on the CLI backend with a Haiku fix stage read $9.54 in the box
  and $15.08 in the pre-flight. Both read $9.54 now.
- A test reads one run on both backends from the box, the pre-flight, the command line's text, the lowest
  limit, the saved offer and the resume plan: three sizes, two fix models, new and resumed.

**What was not done.** The shares of the stages were not fitted again; one run is not enough for that.

**A known difference in one word.** For a repository of one or two files the fixes can cost under half a
cent. The box and the pre-flight then say "about", and the saved offer and the resume plan say "at least"
with the same amount. That is an earlier decision (#1104) and was so on the API backend before.

**What it means for a run on the CLI backend.** It can cost more than the estimate, because the tool adds
tokens to each call and stores them at twice the price. The first measured point above cost 1.01 times the
box's figure. On five older recorded runs of the engine finder the estimate was 1.0 to 1.5 times the cost
with the CLI prices and is 0.75 to 1.06 times the cost now. The suggested limit, 1.5 times the estimate,
covers all six. A run at the lowest accepted limit can pause before its end, more often than before on this
backend. The pre-flight warns of that for every limit under the suggested one.

**The words beside the figure** (2026-12-29; no figure changed). The box says on the CLI backend that the run
can cost more than its figure. After the run the words under "Actual cost" follow the backend each call ran
on, as the run recorded it. Only calls on the API are called billed. A call through Claude Code is called
neither billed nor free: a Console login, a cloud provider or usage credits are paid for in money, and the
app does not know how that program is signed in. "1.25x" for a cache write stands only for a run that made
all its calls on the API in real time. A Message Batch can keep its cache for an hour too, so there the words
are "up to 2x", on the API as well. For the engine finder the box can be a few cents lower than the other
places, and the guide says so.

**Open in the words.** The help topic about the estimate still says that the clone judge is in the
pre-flight's figure and not in the box's. That is true for the engine finder only. "0.1x" for tokens read
from the cache is not exact for a model with its own price for them. And "1.25x" is wrong when
`CAMERATA_ANTHROPIC_CACHE_TTL_1H` is switched on, which no guide names: the amount counts the double price
then, the words don't.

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

## What is done and what waits

| Part | State |
|---|---|
| The four must-fixes of the first review | done |
| The limit field of a resume (second review) | done |
| A test for a file that imports the piece (first "Later" of the review) | done |
| The other "Later" points | written down under point 1 |
| One cost figure (point 3) | done, after the owner's word |

## Checked with the one cost figure in

- Server and command line: 12,595 tests. 44 of them failed at first for reasons of the machine: 31 can't run as
  the root user and 13 need 10 GB of free disk. As an ordinary user with enough disk all 44 pass.
- Screen: all 2,427 tests. Click tests of the estimate, the pre-flight and the spend limit: all 18.
- The one-figure test fails when a price is changed in the pre-flight only, and when only the CLI backend
  gets another price.
- Not checked: the app's own window on a Mac, and a real run. No model was called.

## Open questions

1. Point 4: is one of the three proposals wanted? Not for now: the owner's word covers point 3 only.
