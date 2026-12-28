# Cloud review (named faults, third look)

Head: c77eda02a85cce5d684cf3f4c04290ee9550e2f3

VERDICT: CHANGES

One must-fix, with a repair of a few lines that I tried. The rest of the change holds.

Read as `git diff be3a418ba c77eda02a`. Git makes both joins by itself with the same result, so no file in them was changed by hand.

## Must-fix

**1. The row for the whole app goes although its wrong places are told nowhere.**

It happens when the statement keeps a problem away from a rule, or moves it from there. `rows_without_it` puts the problem back under that rule, `row_for_the_app` finds it there and drops the row. In the report the problem stands under the other rule. The rule that most of the code breaks then has no row at all. It is only named among the further rules of that problem.

An example from the random reviews, with two rules of the library:

- `ARCH-CONFIG-CHECKED-AT-START-1`: all five counted places (lines 1, 2, 3, 5 and 6) use the wrong way.
- One problem at line 4 cites this rule and `SUPABASE-RLS-INITPLAN-1`. The finder says that the second one names the fault.

| Version | What the reader gets under `ARCH-CONFIG-CHECKED-AT-START-1` |
|---|---|
| Without the statement | the problem, low |
| 3b68085c7, with the statement | "This codebase was judged to follow ...", medium |
| c77eda02a, with the statement | nothing |

How often, against 3b68085c7 and with some of the citations carrying the statement: 2 of 5,000 reviews with library rules (in one the rule had no row left) and 12 of 5,000 with made-up rules (in 11 it had none). When every citation carries it, none. So it is rare, but it is a lost check and 3b68085c7 did not lose it.

Repair in `find_repo` (`run.rs`): let the row go only when both views let it go.

```rust
Some(c) => crate::conventions::row_for_the_app(f.clone(), c, &as_filed)
    .or_else(|| crate::conventions::row_for_the_app(f, c, &verified)),
```

With it no row for the whole app was lost in the same 10,000 reviews and no severity changed. Against the head it brings 15 such rows: the 14 lost ones and one more, all in reviews with some statements. Of 673 tests one fails: `a_problem_that_the_statement_kept_brings_back_no_row_for_the_whole_app`. It asks for exactly this loss: lines 3, 4 and 5 use the wrong way of the second rule and no row says so. Its expectation has to be turned round, and so has the sentence "A problem that the statement kept away from the rule brings no row back" in `accurate-findings.md`.

## The three questions

1. **Can the row stand beside a problem that says the same, or go although a wrong place is told nowhere?**
   - *Beside:* it never stood there when every wrong place was told. It can stand beside a problem at one of the wrong places when the statement moved that problem there (13 of 5,000 library reviews with some statements, 54 with all). It then names a place that no problem reports, so it says more than the problem does. That is right.
   - *Beside, way unknown:* when a problem stands at a place that no way lists and several other ways are in use, the row stays too. The two can then mean the same thing (12 of 5,000 without any statement). Keeping both is the safe side.
   - *Gone:* yes, see the must-fix. Besides that it still goes when the finder itself files a problem about this way under the rule, also if other wrong places have no row. That was so before and is meant.
2. **Is a real fault less severe than at 3b68085c7, or gone?** Not by this change. Against be3a418ba no problem place was lost and none was less severe, in 10,000 reviews without, with some and with all statements and after every ruling. Without the statement the only difference is more rows for the whole app. Further places of a named fault rose, as intended. Against 3b68085c7 one place fell, from critical, under `SEC-NO-OPEN-REDIRECT-1`. It fell at be3a418ba already, so it comes from the reworded rules of PR 1858. After a ruling some of the engine's rows about one place became the row for the whole app, always at the same place and never less severe.
3. **Is 36 acceptable as a recount?** Yes. I get the same: 36 of 477 missed and 16 rules never shown. The text of `ARCH-FETCH-THEN-AUTHORIZE-1` did not change. Its place on the list went from 8 to 10 because words such as "logged", "customer" and "address" count for many rules. But there is a small, general repair, and I would take it, here or on its own:
   - **Let a word from the text of a way that is always wrong count a tenth more** in `RuleWords::score`. The reason is general: a finding says what is wrong, and so does that text.
   - With 1.1 the missed faults go from 36 to 33 and the rules never shown from 16 to 14. `notice-for-any-rental-id` is back, and so are `public-app-without-app-check` and `whole-session-sent-along`. **None is lost.** 1.05 gives the same counts and loses none either.
   - 1.15 gives 31 and 12 and loses none. From 1.2 on other faults drop off the list, so I would stay at 1.1.
   - The 112 tests of `rule_fit` pass with 1.1.
   - A longer list does it as well (10 rules: 32 missed, none lost), but then the judge reads two more rules for every name.

   With the repair, MISSED_AT_MOST becomes 33, and `ARCH-FETCH-THEN-AUTHORIZE-1` and `FIREBASE-APP-CHECK-1` leave NEVER_SHOWN. If you don't take it now, the recount can go into PR 1861 as it is.

## Later points

1. **The table in `accurate-findings.md`** says that the statement takes no row for the whole app away. That is true only with the repair.
2. **A further place that the finder listed under the right way or an accepted exception gets the mark too** and is then as severe as the main one. The finder contradicts itself there, and a main place is treated the same way, so this is consistent. A sentence in the design note would do.

The earlier later points 2 to 5 are done. I recounted 41 rules whose text names a fault and that have no ceiling of their own.

## What I ran, and what not

- 5,000 random reviews with made-up rules and 5,000 with rules of the library, on 3b68085c7, be3a418ba, c77eda02a and c77eda02a with the repair. Each ran without the statement, with some and with all, and again after each possible ruling. All replies were scripted, no model ran.
- 673 tests of the finder, the conventions, the shortlist, the cache and the resume on the head: all pass. `rule_fit_list` passes.
- Not run: the other tests, clippy, the click-through and a real model. The shares above come from reviews built to hit such cases, so real inspections will see far fewer.
