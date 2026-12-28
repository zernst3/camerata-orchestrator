# Cloud review (named faults, the repair)

Head: d140452c06929558937621fb5fade267bc9cca09

VERDICT: APPROVE

Read as `git diff c77eda02a d140452c0` (five files), and nothing else.

## Must-fixes

None. The must-fix of `named-faults-3.md` is repaired.

## The three questions

1. **Is it the repair I tried?** Yes, the same code: the row for the whole app goes only when both views let it go. In 10,000 random reviews, each without the statement, with some and with all, 15 such rows are back against the earlier decision (13 with made-up rules, 2 with rules of the library). No row went, no problem place was lost and no severity changed. No row that is there without the statement goes with it, also after every possible ruling.
2. **Does the turned test hold it?** Yes. With the second view switched off, exactly that test fails, at the case where nothing under the second rule says that the app breaks it. Its last case, where every place is reported, keeps the row from standing beside problems that say it all.
3. **Is the design note right now?** Yes. The paragraph on the row for the whole app, the one on further places and the table of guards fit the code. So do the sentence in `TECHNICAL.md` and the comments in the code.

## Later points

1. **"Or moves it from there" has no test, and I saw no case of it.** All 15 rows come from problems that the statement kept away from the rule. With only the two places that note a move switched on, the earlier decision lost no row. The words do no harm and the code covers the case, so nothing has to change.

The shortlist repair (1.1) is not in this commit, as you said. `rule_fit_list` was not run again, because nothing that it reads changed.

## What I ran, and what not

- 671 tests of the finder, the conventions, the choice rules, the shortlist and the cache: all pass.
- The random reviews with the repair on and off. All replies were scripted, no model ran.
- Not run: the other tests, clippy and the click-through.
