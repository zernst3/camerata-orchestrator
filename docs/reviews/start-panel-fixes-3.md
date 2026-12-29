Cloud review (start panel fixes 3)
Head: 86715256ac143039e42c24355b820b9ba9a9659e
VERDICT: APPROVE

The must-fix of the second review is repaired. The limit field of a resume now uses `OwnTextField`, like the other two limit fields: the app reads it and never writes back what was typed. No must-fix is left.

**The approval does not cover the one cost figure, because it is not on the branch.** The author still leaves it to the owner: it needs files the owner put out of reach. Until it is built, the box, the pre-flight and the spent figure use different prices for a project on the CLI backend. So a limit there can still be refused or used up against another figure than the one shown.

The same branch also holds "tools first". That part has its own review (`tools-first-1.md`) with one must-fix still open. This approval says nothing about it.

## What I checked

- **Real keys, 15 newly opened apps** in Chromium, with the full screen tests running beside them. In each one a limit was typed three times into the resume field and partly deleted, 20, 150 or 600 ms a key, while the redraws came 0, 0.12, 1, 2.5 or 4 seconds late. Then **Start: run only these parts** was pressed, in half of the runs straight after the last key. 15 of 15 showed the typed number and sent exactly that one. The case that failed before (2.5 seconds late) is among them.
- **The author's click-throughs** for the limit, fast typing, the resume, "Start again on this build", the suggested limit and the unticked rule: 2 rounds of 15 tests with all four cores kept busy, all passed.
- **All screen tests:** 2,429 of 2,429 pass.
- **The new tests notice the old fault.** With the ordinary field put back, both fail: the mounted one ("value was written in the field") and the click-through (the field reads 125, not 1250.75).
- **No other limit field is left.** I looked for further ordinary fields on the screens that start or resume a run and found none that holds a limit. The limits form in the settings has ordinary fields, but no run starts from it.
- **The pages are right:** three fields in `docs/TECHNICAL.md`, and the closed gap in `run_choices.rs` in the design page.

## Later

Nothing new. The author wrote down the earlier points: the first key of a field that the app can't take back within two seconds, and the settings form.

## Not checked

The app's own window on a Mac. No model was called.
