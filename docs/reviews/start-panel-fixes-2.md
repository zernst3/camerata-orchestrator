Cloud review (start panel fixes 2)
Head: 56294dda930fe967080b66eaddf44a6062fde976
VERDICT: CHANGES

The four must-fixes of the first review are in and they hold. One spend limit field was missed: the one a resumed run starts with. It can still send a number nobody typed.

**The one cost figure is not part of this review.** It is not on the branch. The author's page says that it needs files the owner put out of reach, and leaves it to the owner. That is right: this review doesn't lift that. The question whether a limit can be refused or used up against another figure than the one shown therefore has its old answer for a project on the CLI backend: yes, it can. The box, the pre-flight and the spent figure still use different prices there.

## Must fix

**1. The limit of a resume can still be a number nobody typed.** (`crates/ui/src/cockpit/scan/banners_panels.rs`, `scan-resume-limit`)

"Run what remains" shows its own field, "Spend limit in dollars (change it to raise the limit for this resume)". It is still an ordinary field that the app writes back into. No pre-flight stands between it and the run: **Start: run only these parts** sends what the app holds.

In the real app in Chromium, 1250.75 typed with real keys, one every 600 ms, while each redraw comes 2.5 seconds late:

| Field | In the field afterwards | Sent |
|---|---|---|
| Limit of "2. Inspect" (`OwnTextField`) | 1250.75 | not pressed |
| Limit of the resume | **1255** | **`max_cost_usd=1255.00`** |

With redraws up to 1 second late, and with a key every 150 ms, both fields are right. The guard lets an older text through once it is two seconds old, so this needs a very slow screen. But the page's own rule is that a number nobody typed must never be used, and the other two limit fields keep it on such a screen.

*Smallest repair:* use `OwnTextField` here as well, with `text: shown.clone()` and `on_text: move |typed| limit_edit.set(Some(typed))`. Tried here: the same eight cases then all give 1250.75, and 1250.75 is what is sent. `docs/TECHNICAL.md` says "the two spend limit fields"; there are three.

## The four must-fixes

| First review | Now | Checked |
|---|---|---|
| 1. A redraw between two handed-over keys undoes the first | repaired | real app, see below |
| 2. A key that can't be handed over lets the next one land wrongly | repaired | real app, see below |
| 3. A deleted limit comes back in a browser | repaired twice: the app no longer writes into the field, and the guard for all other fields knows the earlier text | real app, see below |
| 4. An unticked rule was still started | repaired: the panel says that the choices changed and Start is off | the branch's tests, in the real app and mounted |

All of it ran on a machine kept busy (4 cores, load 4 to 7):

- **Real keys on a fresh screen:** 14 newly opened apps with 3 rounds each, half of them with late redraws. A number typed, some or all of it deleted, sometimes more typed, then Inspect. 42 of 42 gave the typed text in the field and in the pre-flight.
- **Keys a press has overtaken, at random:** digits, Backspace, Delete, arrows, Home, End, Tab, select all, paste and Shift, 0 to 150 ms apart. 120 of 120 left a text in the field that was there while typing, and each pre-flight was asked for with such a number. In 6 of them keys were lost after one that can't be handed over, as designed.
- **The branch's click-throughs** for the limit, fast typing, the unticked rule and the estimates: 6 rounds of 17 tests, all passed. The two that failed here in the first review did not fail once.
- **All screen tests:** 2,428 of 2,428 pass. This run had the repair of must-fix 1 in it.

An earlier random run reported one wrong pre-flight, with $5. That was my own test: it had moved on before the request of the round before was seen. With a wait for it, the same 120 rounds are clean.

**The tests notice when a repair is taken out.** Each was undone on purpose:

| Undone | Fails |
|---|---|
| The guard as it was before | `no_late_redraw_brings_back_an_older_text`, `a_key_pressed_before_the_press_on_inspect_still_reaches_the_field` |
| `OwnTextField` writes the text back | both of its own tests |
| The comparison of the rules when Start is pressed | `a_rule_unticked_after_the_preflight_is_never_started` |
| Masking of the files that import the piece | `a_room_from_raw_text_is_the_room_from_masked_text` |

## Later

- **The app can't take back a first key within two seconds.** The guard now treats the text from before the first key as an older one. I proposed that repair, and this is its price. In a small page with the branch's guard and a field that works like "Day of month" of a routine: 31, then 5. The app keeps 31 and the field goes on showing 315. With the guard of before the field shows 31. Nothing wrong is saved. Fields that turn down what is typed are few. A field of this kind could use its own handling.
- **`docs/design/start-panel-fixes.md`, "A gap in a file this work leaves alone"** is out of date. `run_choices.rs` has the mark it asks for (`Made`) since the joined work, so an emptied limit is kept.
- **A press on Start right after a key** can still start with the limit of the pre-flight on screen. The page says so. It is a number that was typed and shown.
- The other points the page lists as known (the remembered press, two quick presses, hidden fields, input methods, `node` missing) are described correctly.

## Not checked

- The desktop window on a Mac or with WebKit. Everything here ran in Chromium on Linux.
- A changed alternative or a changed custom rule after the pre-flight, in the running app. By reading, both go through the same comparison as a tick.
- The joined rescan and run work the branch now stands on. It isn't the author's part of this round.
