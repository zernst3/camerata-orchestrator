# Cloud review (approved rules, engine and cases)

Head: 8216b1c1cf13cc3fdf6d6fd86e6e772f1936734f

VERDICT: CHANGES

One must-fix. It is small and new: it came in with the answer to my "Later" 2. Both earlier must-fixes are solved. I read
only `git diff d145f9a45..8216b1c1c`. "Proven" means that I ran it on this head or that the code or text shows it.
Everything else is marked as my judgement. No model was called.

## Must fix

### 1. A problem that the reviewer rated low by the rule's text comes out as an asserted high

Proven with ARCH-WEBHOOK-EVENT-DEDUP-1 and ARCH-STATUS-TRANSITION-1 from the library. The place is a webhook that may
send a notice twice. The texts rate such a place low: "An email or a notice that may go out twice is at low" and "A
status that only shows something and is copied out of an older event is low". The AI reviewer cites the problem and
rates it low under each rule.

| Cited to | Other places of the app | Row in the report |
| --- | --- | --- |
| one of the two rules | right | low, asserted |
| both rules | none counted | low, asserted |
| both rules | three right ones | **high, asserted** |

On the commit that I reviewed first the last line gave low, asserted, and beside it the engine's own high row, held.

The row's note says "severity raised from low to high: the place also uses a way that ARCH-STATUS-TRANSITION-1 calls
always wrong, which can be this severe". Nobody said that it is this severe here.

Why this is a fault and no matter of taste:

- The owner's decision is that such a row starts at the highest severity **and waits for a person**, because nobody
  looked at the place. Here somebody did look, and the raised row doesn't wait. A client reads high as a fact.
- `rate_by_citation` has already given the problem the highest severity of all its citations. So the rating by this
  rule's text is in the row before `give_way` replaces it with the highest word of the text.
- The same problem stays low when it is filed under the rule itself. The comment on `give_way` gives the reason: "the
  agent rated it by the rule's text". That is just as true when it is filed under the other cited rule.

How far it reaches: 69 rules have a counted way that is always wrong and a severity in their text. 53 of them name more
than one severity, so the highest isn't always the right one. For five of them the highest is critical, among them
JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 and PYTHON-FASTAPI-AUTH-DEPENDENCY-1. In my made-up answers the raise went from low to
medium, from low to high and from medium to high.

- **Where:** `give_way` in `crates/server/src/conventions/wrong_ways.rs`.
- **Fix:** let the engine's row give way without touching the severity. The part that adds the rule to `also_matches`
  stays, so there is still one row. The raise goes, and with it the move to this rule, which only protects the raise.
  A rule that allows nothing below a level still gets it, because the new filing order puts the problem there.
- **Tests that follow:** `a_problem_of_another_rule_at_a_wrong_place_is_the_only_row_there` (it expects high for a
  problem rated low by the text "It is high for a payment, low otherwise"),
  `a_problem_under_another_rule_takes_the_place_of_the_engines_row` and
  `a_problem_moves_when_its_own_rule_would_take_the_severity_away`. Point 11 in `severity-reach.md` says "takes the
  higher severity" and changes too.

## Later

1. **The same raise beside a row of a check (proven by a direct call, no real case found).** `gives_way_to` lets the
   check's asserted row take the engine's higher severity. The defect rules, all three Firebase ones among them, are
   never counted by way, so it can't bring back critical for an open read. Of the rules that have a check I found three
   that are counted, UI-UTC-DATES-1, FIREBASE-APP-CHECK-1 and PYTHON-TESTING-FILE-NAMING-1, and the engine's severity
   is higher in none of them. When you change `give_way`, keep the check's severity here as well, so that the next
   check doesn't fall into it.
2. **A mere other way can become a fault through a second citation (proven, rare).** The reviewer marks a problem "only
   another way" and cites it to the rule on the choice and to a rule with a lowest severity. It was a held low
   difference in style. Now it stands under the second rule as an asserted medium fault, or high under
   SUPABASE-AUTH-MFA-PRIVILEGED-1. The reply contradicts itself there, so holding the row would be the honest answer.
3. **One mere departure goes up (proven, one rule).** A low problem cited to SUPABASE-RLS-INITPLAN-1 and to a rule
   without limits, at a place that uses an accepted way, is now a medium difference in style under
   SUPABASE-RLS-INITPLAN-1. It was a low fault under the other rule.
4. **When the whole app takes the wrong way, a problem under another rule can be the only row (proven, not new).**
   With six wrong places and one problem filed under another rule the report holds that one row and says nothing about
   the other five. The comment on `is_reported_for_the_app` says that one row speaks for the whole app, and here there
   is none. The commit that I reviewed first did the same.
5. **The share of two thirds still counts a place under two right ways twice (from reading the code).**
   `combine_for_unit` adds up the counts before `right_way_at` is asked. With three places under one way and two of
   them under a second one too, the first way has three of five and not three of three, so it isn't seen as the
   convention. The rows and the numbers in the report are right.

## What I checked

### 1. The two must-fixes: solved

- **Open read at the root (proven).** All three checks give high and assert it, for each spelling that I tried: `if
  true`, no condition, `get, list`, `list` alone and an alternative that is always true. The open write at the root stays
  critical, and so does a write to `roles` in Firestore and in the Realtime Database, also for every signed in user.
  Of 112 rules files that I ran through both commits only the open reads at the root changed.
- **The engine's row (proven).** I took 75 rules with a way that is always wrong, up to six shapes of the count, four
  kinds of problem beside it and these rulings: accept a way, accept another one, leave it to the client, one after the
  other in both orders and accept the wrong way itself. 10,464 results. No single wrong place lost its row, also not in
  a mix without a standard. The last ruling alone decides what stands there. Where the wrong way is what the app does,
  one row stands for all places, as meant, apart from "Later" 4.

### 2. "Later" 1 to 5 of the first review: solved, 2 with the must-fix above

- One row for a check and a count on the same line, with my first example.
- The words of the engine's row now say that the place is wrong in every app.
- SUPABASE-AUTH-MFA-PRIVILEGED-1 beside another rule is high again.
- **The new general rule is sound.** It only chooses among rules that the reviewer cited. A rule that only notes a way
  and our own policy still come last. By the library's limits the order can change only where one of the 33 rules is
  cited whose lowest severity is medium or high and whose highest is below critical. I compared 64,350 made-up answers with the commit
  before: no problem of the reviewer was lost and none is lower. What went up is "Later" 2 and 3, the raise in the
  must-fix and problems that now get the lowest severity that a cited rule's file sets.
- **A report whose rules didn't change:** a saved report isn't filed again when it is loaded. A new run on the same code
  can file a problem under another cited rule than the run before, so a decision that was made on the old row may not
  be found again. That comes with any change of the order (my judgement).

### 3. `qualifies`: right

In FIREBASE-RULES-OPEN-1, FIREBASE-RTDB-RULES-OPEN-1 and FIREBASE-RULES-AUTH-ONLY-1 it says what the check does, and
the directives agree. No directive changed. FIREBASE-STORAGE-RULES-OPEN-1 needed no change. The other five rule files
changed only in `extra_domains` and version. Every changed file is one version up.

### 4. A place under two right ways: right

I read `right_way_at` and each place that uses it: the rows, the row on the convention, the share of departures, the
workbook and the text of a saved inspection. The place has no row and counts once. A place that is always wrong keeps
its row also when a right way lists it (proven under each ruling). "Later" 5 is the one spot that doesn't use it.

### 5. The points that the author lists as open: none is more than "later"

- A high problem beside SUPABASE-AUTH-MFA-PRIVILEGED-1 under the other rule: the severity is right, only the name
  differs.
- A place under a right way and a wrong one without a standard: two rows. I saw it after "leave to the client". Nothing
  is lost.
- The sentence of the mix row about single rows: wording.
- Eleven rules that ship a difference in style as high or critical when the reviewer forgets its mark: not new, but the
  one that I would take first.
- Saved proofs that are out of date: run them again before anyone relies on them.
- The tests that set the library's path for the whole process, the row on the look-alike and the item without a third
  question: small.

### Tests

I ran the server tests on conventions, wrong ways, accepted ways, named faults, severities, the merge of rows, the
workbook, the rule fit, the evidence check, the check before an export, routing and proposals. All pass but one, which
needs the program for the PDF report that my machine doesn't have. All tests of camerata-checks and camerata-rules pass
(4,912), the lock file among them. I didn't run the whole suite again and didn't build
camerata-ui.
