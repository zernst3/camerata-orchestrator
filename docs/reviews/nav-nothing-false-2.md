Cloud review (Navigation nothing false)
Head: 17bfd5ad5fe9b7a0764e067fee644435e9174111
VERDICT: APPROVE

Reviewed: the whole difference to `56b8488d2` and both must-fixes of `nav-nothing-false-1.md`. The commit has no ready mark. I took it because its message names the must-fixes as
done. If more commits follow, this approval is for this one only.

## The must-fixes

1. **Start promises nothing any more.** The message says that nothing has started yet and that the pre-flight may have to be worked out again. When the change was for the run, a second message says that
   nothing was started, and it stays until it is closed. The test asserts both, and that no start is promised.
2. **The page asks what the form asks.** A field brings its own comparison (`use_field_that_says`). An empty line in the list of excluded files is no change in either place, and `7.50` for `7.5` in the
   settings of the review isn't one either. A list that changed meanwhile is taken over when only an empty line had been typed.

Also right: saving the sample size no longer throws away a formula that was typed and not applied, a sample size typed while the first is being saved stays, and an answer that nobody could read is
no longer called "no answer".

## Later

1. If the reviewer opens another project while **Start inspection** waits, the message says that "what this run is made with changed". Nothing starts, which is right, but the reason is another one.
   I read this in the code and did not try it.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,549) and `camerata-ui-core` (1,616) pass. Clippy and the format are clean.
- **60 click-throughs** around the settings, the limits, the exports, the spend limit and the long texts pass in the running app.

Not run: faults put into this difference (the author did that for the main points), macOS, a release build and the reference pictures.
