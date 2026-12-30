Cloud review (Depends on a check, open points)
Head: 16a4aefe4723bd580ed09e6f0893a38162557736
VERDICT: APPROVE

Reviewed: the whole difference to `9f8470cc6`, with both must-fixes of `depends-on-a-check-6.md`, the join with the look-up and the two CI repairs. The look-up itself is unchanged, so
`look-up-in-the-code-3.md` holds for this head too.

## The must-fixes

1. **`E` keeps what is typed.** Tried in the running app, the three ways on which the text was gone: `E` alone, `E` and `D`, `E` and `R`. Half a question is back each time, and the form says so. The rule is
   turned round now: whatever takes the pane from a check's form leaves its text on the row, so another key that is added later can't bring the fault back.
2. **The guide says what ends the text:** **Cancel**, Esc, another screen and closing the app. It also says that nothing on the row shows that something waits there. That is what the app does.

Also right: a form that was refused, sent again and opened again meanwhile closes when that Save works.

**The CI repairs:** the saved shape of the review data has the two additions of the approved design and nothing else, and the test of the look-up uses the fixed settings for git. Both tests pass here.

## Later

Nothing new. The points left open in the first review of this part (nothing on the row shows a waiting text, "Esc cancels" while the pane asks for a letter) are written down in the guide and the design.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,489) and `camerata-ui-core` (1,534) pass on `0558e9ea2`. After it came only the two CI repairs. For those I ran the 19 tests of the review data and the 10 of the look-up
  in the chat on this head. Clippy and the format are clean.
- **The author's 5 click-throughs** for the check and **13 of my own** pass in the running app.

Not run: faults put into this difference, the Semgrep test that failed once in CI (nothing here touches it), macOS, a release build and the reference pictures.
