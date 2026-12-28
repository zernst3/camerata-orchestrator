# Cloud review (shortlist: a tenth more for the ways that are always wrong)

Head: 09bda2d5020061b378063a1253f10efc51bd00e9

VERDICT: APPROVE

Looked at: the four files of `git diff e7499c242 09bda2d50` and the join with d140452c0.

## Must-fixes

None.

## The five questions

1. **Is it the repair I measured?** Yes: a tenth more for the words of the label, directive and why of a way that is always wrong. My trial took only the ways the library marks `violates`. `choice_rules::is_fault` adds three ways that are wrong without the mark, two of `RUBY-RAILS-NO-SECRETS-IN-CODE-1` and one of `RUST-DIOXUS-5`. That fits, because it is the reading the finder's text already uses. On the 477 faults both readings give the same lists in the same order.
2. **My own count.** 33 of 477 missed and 14 of 289 rules never shown, against 36 and 16 with the tenth switched off. Found again: `notice-for-any-rental-id`, `public-app-without-app-check` and `whole-session-sent-along`. No fault is lost. With two tenths the count is 30 and 12, but `payout-from-the-newest-sales` is lost, as the comment says. With the languages parked that are off by default the counts are the same. The new test fails with the tenth switched off.
3. **Whole tenths and rounding.** They move nothing by themselves. A rule without such a word has exactly the score it had, since both forms of the sum are whole numbers up to the last division. The new form is also more exact than my trial, which rounded down word by word. The weight itself does move places, as it must:
   - 183 of the 477 lists hold other rules than before, 171 of them one other rule and 12 two. In 412 the order or the rules changed.
   - Of the 500 rules, 117 have no way marked wrong, so they fall a little against the others. 35 faults belong to such rules: 9 stand lower, by five places at most, none higher. 4 of the 35 are missed, as before.
   - The closest one is `singer-hint-that-hides-none`: with the default parking it falls from place 6 to 8, the last on the list.
4. **The note on asking again.** The case it names can't happen, and one it doesn't name can:
   - **A resume** on another build is refused (`engine_pin::check_pin` compares the commit), so no older build's answers are read there.
   - **A recheck** keeps every decision of fit and no fit, whatever the list is now. I tried it: no call and the same decisions. It asks only about ids that were left not judged. If the rule proposed for such an id is no longer listed, it is asked from the start, which costs one question.
   - **A rerun** (`--rerun-deterministic`) of an incomplete run may use another build, and here the change does show. The listed rules and their order are in the question, so a stored reply no longer answers it. In my trial with a changed list all four ids came back "not judged", the two that had a fit too. One changed list is enough for the whole call of up to ten ids. The run then says that it is not complete and names `--judge-rule-fits`. That recheck asks again and may answer otherwise than the first run did.
   - **Joined with d140452c0** this goes away for the runs of today: that commit raises `AUDIT_PROMPT_SCHEMA_VERSION` from 11 to 12, and `check_pin_for_rerun` refuses a rerun when the number differs. It shows only if this commit is merged first and somebody reruns an incomplete run in between.
   - **What a person decided** stays. A decision on a row is kept by its site key, and rule fit never changes the row's own rule id. What can change is the rule group a row stands under, and with it which rows a later group decision covers.

   So nothing false is shown and no decision is lost. It costs questions, and until the join a rerun can lose answers it could have read.
5. **The join with d140452c0.** Take this commit's whole `crates/cli/tests/rule_fit_list.rs`: `MISSED_AT_MOST` 33 and its 14 names. The two names with the "#1858" comments (`ARCH-FETCH-THEN-AUTHORIZE-1`, `FIREBASE-APP-CHECK-1`) go, and so does the comment that counts 36. Counted on the joined code: 33 of 477 missed, 14 of 289 never shown, the same list for every fault as on this commit alone. `docs/TECHNICAL.md` joins by itself.

## Later points

1. **The rerun.** Every change to the ranking that leaves the schema number alone has this effect, the earlier ones too, so it is no fault of this commit. `docs/TECHNICAL.md` says that a rerun reads the judge's stored replies and leaves an id without one not judged. One more sentence would help there: a rerun on a build with another ranking finds hardly any of them (412 of 477 lists changed here), so a run with rule fit answers is better finished with `--recheck-saved`.
2. **The commit message** names a resume. If its text goes into a pull request, it should say rerun, and that a fit is lost as well as a "no rule fits".

## What I ran, and what not

- `rule_fit_list` on this commit and on the join, both unchanged. Then with a printout of every list for weights of 10, 11 and 12 tenths, marked ways only and the default parking.
- The tests of rule fit, the shortlist, the choice rules and the parked rules on this commit: 152 pass, my own trial for question 4 among them. With the tenth switched off exactly the new test fails.
- The tests of rule fit, the choice rules, the parked rules and the group review on the join: 300 pass.
- The judge was scripted, no model ran.
- Read and not run: the refusals of a resume and a rerun on another build. Not looked at: what the group review does in a rerun whose fits were lost.
- Not run: the other tests, clippy and the click-through.
