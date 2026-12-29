Cloud review (triage words 2)
Head: 40feba034f80f8c9ad2b48295afd912210e5f631
VERDICT: APPROVE

Second look: the difference between 6b51935b2 and this head, and every sentence once more against the code that puts its word on a row. All five must-fixes and both later points are done. Nothing in the rest must hold up the change.

## The five points

1. **Words the engine sets.** ESC, candidate, over, conflicting verdicts, a rule misfit and unverified evidence name no reviewer any more. The new test puts a raised severity and a quote that was not found through the engine's own ranking and reads the assistant's text for both.
2. **The empty Stage 2 cell.** It says that the second AI reviewer left no remark in this column or did not read the row. When that reviewer only gave another severity, the cell says so and sends the person to the detail.
3. **The kinds.** Deviation speaks of the standard used for the rule. Convention observed claims nothing about the whole codebase. No convention, Not assessed and the head Kind are true for all their causes too.
4. **The outlier.** No sentence on a row promises anything about a tick.
5. **The arrow keys after a scroll.** When the cell that had the focus is gone, the table gets the focus back, and the next two keys each move one row. From the script, a person who clicks somewhere else keeps the focus there.

**The later points.** The row's own flags stop at six and flags with the same sentence share it. The heads are read again only when they changed.

## Later

1. **"The engine was not sure that this problem is real"** (why a row is held, unsure) is not true for a row in test code. Such a row is always marked unsure, also when the first AI reviewer said the problem is real (`calibration.rs`: `needs_review = unclear || in_test`). Then Stage 1 says "the problem is real" and the hold beside it says the engine was not sure. What to do is right in both, so nobody decides wrongly. For example: "Something about this row is uncertain, for example because it is test code, so read the code and decide."
2. **"The second AI reviewer gave this row another severity"** can stand on a row that shows just that severity. Input: the first reviewer says medium and is not sure, a floor raises the row to high, and the second reviewer says high. "Another severity than the first AI reviewer" would be true for all.
3. **The head Confidence** says "how sure the first AI reviewer is". Some checks of the engine set `needs-review` themselves. The sentence of the value is right, only the one of the head is too narrow.

## Tests run

- The tests with "word" in their name: api-types 21, ui-core 53, server 6 and the interface 46. All pass.
- All 1,506 tests of ui-core pass.
- The three click-throughs of the triage words pass in a real browser.
- With the line taken out that gives the focus back to the table, the new click-through for the scroll fails and the two others pass.
- `cargo fmt --check` is clean.

Not run: all tests of the server and of the interface, and `clippy`.
