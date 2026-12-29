Cloud review (Navigation joined with the landing branch of December 29)
Head: 394fea3a49030dc0dd3dee2798d054bf15ab4bed
VERDICT: APPROVE

Reviewed: what the two joins (`05fa4d35b` and `394fea3a4`) do beyond a plain merge, the two tests of `c2fe23d07`, and the places where the
two sides meet. Navigation and the landing branch have reviews of their own.

## What I looked at

- **The pre-flight.** The landing branch keeps it open when something changed, navigation has moved the choices of a run into the
  settings. Joined: another spend limit, another choice, a changed setting of the project and a ticked rule each make the
  plan an old one. Start is off until it was worked out again. The check for a rule that was ticked in this very moment moved into the one place
  that starts, so it also holds when Start had to wait for a setting.
- **The line of a check that could not run** has the layout of the landing branch, and the reason stands there whole.
- **The keyboard:** when the link of an old refusal goes away, it is on **Change** beside the line of the run.
- Nothing on the server, in the rules or in the prompts differs from the landing branch.

## Later

1. **A Start that does nothing.** When a changed setting is not stored in time, the panel says "Start makes its own checks and says why
   if it does not start." and Start is on. But there is no inspection left to start: once the setting is stored, a press does nothing and
   says nothing. Pressing Inspect again helps. It was so before the join, and I had not seen it. I read it in the code and did not try it
   (`scan_results.rs`, the two places with `SETTING_ON_ITS_WAY`). Now there is a fitting state for it: show the plan as an old one, with
   "Work out the pre-flight again".

## How I checked

- Read both joins against what git would have made by itself.
- **All tests** of `camerata-ui` (2,534) and `camerata-ui-core` (1,612) pass. Clippy with the tests and the format check are clean.
- **33 click-throughs** where the two sides meet pass: the spend limit, the settings, the start panel, the pre-flight, reloads and client work.
- **Do the tests notice a fault?** I took out three guards of the join: a changed setting makes the plan old, the look at the ticks in the
  moment of the start, and the sentence of its own for the spend limit. Five tests failed, at least one for each.

Not run: the tests of the server (its code is the one of the landing branch), macOS, a release build and the reference pictures.
