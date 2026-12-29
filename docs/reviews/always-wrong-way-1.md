Cloud review (always wrong way)
Head: 34d476305b8d383f4f5a21a40d264058c77581f2
VERDICT: CHANGES

Reviewed: the three commits after 8ae0b9224.

The idea holds: a correct place can be named as correct, and only that place loses its row. I found two inputs where something else goes too. In one a real fault disappears without a word. In the other a high problem ends as medium.

## Must-fix

### 1. When the agent counts too few places, a listed fault disappears

**Input.** The agent answers `clean`. Under the way that is always wrong it lists two places, lines 10 and 20, but writes `"count": 1`. It calls line 10 correct. No other way has a count.

**What happens.**

| | Rows |
|---|---|
| Without the statement | One row for the whole app, high, waits for a person |
| With the statement | **None.** Line 20 is not in the operator's list either |

Nobody said that line 20 is correct.

**Why.** The count goes from 1 to 0 although a place is still listed. With a total of 0 the convention step passes over the rule and writes no record, and the row of line 20 is made from that record.

**Place.** `run/correct_here.rs`, `take_out_correct_places`: `o.count.saturating_sub(...)`. The count must not go below the number of places that stay in the list.

**Test.** The input above. The counter-check with 240 answers always writes the count that fits the list, so it can't show this. Let it also write one too few and two too many. (Too many is fine today: a row says "4 more places follow ...".)

### 2. A problem whose line is a little off loses its place and falls from high to medium

**Input.** Lines 1 to 3 use the right way and line 4 the exception. Lines 12 and 20 are listed under the wrong way. The agent reports a high problem with the code of line 12, but writes line 10. It also calls line 12 correct.

**What happens.** The statement should not count, because a problem covers the place (condition 3 of the design). But the check looks at the written line 10. Only later does the engine find the quoted code at line 12 and move the problem there.

| | The problem at line 12 |
|---|---|
| Without the statement | A fault, high |
| With the statement | A difference in style, high, and **medium** after the severity limits |
| With the statement, and line 12 written | A fault, high |

Line 12 is not in the list any more when the engine asks which way the problem is about. Two other ways are in use, so it can't tell, and a difference in style is medium at most.

That lines can be off by a few is known: the comment at `resolve_finding_lines` in `run.rs` says so, and says that the quote decides.

**Place.** `run/correct_here.rs`, `Problems::add`, and its call in `run.rs`, which comes before the lines are resolved. Look for the quoted code first, on a copy of the findings, and count both the written and the found line as covered.

**Test.** The input above, with the severity after `bounded_severity`. My own counter-check with about 1,500 answers over three kinds of rules found this in 8 of them and no other loss. (Must-fix 1 needs an answer in which no other way has a count, and the counter-check had none that fits.)

## Can a real fault get lost by the statement?

**Under a rule with the security mark: no.** Its listed places stay with a person, whatever the agent says. Both must-fixes don't touch these rules either, because nothing is taken out of their lists. The one thing that remains is what was possible before: the agent doesn't list the place at all.

**Under the other rules (252): yes, by one sentence.** The place has to be listed, the line read, and no problem cited to the rule may cover it. After that any reason that isn't empty is enough. The engine can't tell if the reason is true: "Small." did it in my tests. What remains is a line in the operator's list.

**The clearest danger from outside in this group** is ARCH-REQUEST-LIMITS-1, rated high when people who aren't signed in can send a request that takes the server down. It has no security mark, and none of its ways uses the word "attacker".

## For the owner

1. **Should some rules without the security mark keep their places for a person too?** Besides ARCH-REQUEST-LIMITS-1 I mean those about lasting damage:
   - SQL-FK-CASCADE-FINANCIAL-1: payments and invoices are deleted along with a user. The rule itself says that each of its faults is at least high.
   - ARCH-DESTRUCTIVE-MIGRATION-1: a migration deletes data.
   - ARCH-IDEMPOTENCY-KEYS-1 and ARCH-JOB-SAFE-RERUN-1: a customer pays twice.

   My view: yes, all five. Few places are listed there, and each one is worth a look. Keeping every rule whose lowest severity is high would cover only SQL-FK-CASCADE-FINANCIAL-1, so somebody has to choose the others.
2. **From the author: a sentence more in ARCH-FILTER-IN-DATABASE-1?** The text of its wrong way would end with: "A list that stays small by nature, such as the shelves of one shop, and rows that are read in batches are not this way." My view: it is true and fits the text of the right way. It makes the rule catch less, so it is the owner's decision.
3. **From the author: the security mark for ARCH-WEBHOOK-EVENT-DEDUP-1, RUBY-AVOID-EVAL-SEND-1 and RUBY-RAILS-STRONG-PARAMS-1?** This piece treats them as if they had it, other parts of the program don't. My view: yes for the two Ruby rules, which are about code that runs from outside text and about fields that a request may set. For the first one I have no clear view.

## What holds

- **The statement itself.** Without a reason, without a place, for a place that is not listed or was not read: it changes nothing. Damaged entries don't spoil the rest of the answer.
- **More places counted than listed.** When the agent calls all listed places correct but counted more, a row still tells of the others.
- **The convention.** No other way becomes what the app does because of a statement.
- **A place that two parts of the app list.** From the code: a statement of one part takes nothing from the list of another.
- **Security rules.** Every rule of the library with the security mark keeps its places, and a test holds that.
- **Older runs.** The version of the prompt is 13, so an earlier answer is not used for the new question. The saved records of runs with the comparisons off differ only in that number.
- **The operator's list.** Each statement at a place that was read is in the closing report and in the failure report. The failure report removes credentials first.

**Guards switched off, one at a time:** 13. For nine of them a test fails. The other four are under Later 1.

**Tests run:** the tests of the agent finder, the conventions, the rescan counts and the stored answers in the server: 1,084 pass and 1 fails (`the_session_runs_in_isolation_with_the_room_as_its_folder`, which fails in this container on earlier commits too). The two tests of the saved records in the command line pass. `cargo fmt --check` is clean. Not run: the other tests of the server and the command line, the interface tests, `clippy`, and any call of a model.

## Later

1. Four guards can go without a failing test:
   - the problems of the step between the parts also cover places
   - the further places of a problem cover places too
   - a statement under an accepted way changes nothing
   - a statement counts only in an answer `clean` or `problems`
2. The checklist gives the agent a second reason that the design page does not have: "or the code shows that what the option's label names is not there". The operator's line then still says "is correct by the text of the rule". One of the two should change.
3. The design page says that the operator now sees the place and the reason. In the app I found no screen that shows this list. It is only in the closing report of the command line and in the file of the failure report.
