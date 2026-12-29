Cloud review (always wrong way 2)
Head: f4cf8254b950368541f9d56af599a05d33e4c353
VERDICT: APPROVE

Reviewed: the two commits after d1817b385, against the two must-fixes of the first review. The piece on places with a text of their own, which is on the same branch, has its own review.

Both must-fixes are repaired, and I found no way to lose a real fault that the agent didn't call correct itself.

## The two must-fixes

**1. A count that is too low.** Two places listed, one counted, one of them called correct: the other place now has its row, high and held for a person. The same beside other ways and while a problem is cited to the rule.

**2. A problem whose line is a little off.** The problem written at line 10 with the code of line 12 covers line 12 now. The place stays, the problem stays a fault, and it stays high after the severity limits.

**My counter-check again,** with about 1,500 answers over three kinds of rules, now also with counts that are one or two too low or up to nine too high, and with lines that are off in both directions: beside the places that the agent calls correct, nothing goes, changes its kind or falls. The first version failed it 8 times.

## The new parts

**The proof.** A statement counts only with code that stands near the place or with an accepted way of the rule. Code from somewhere else, a quote that is too short, the wrong way itself, an unknown way, or one good and one bad proof: the place stays, and the operator's line says why.

The proof shows what the agent looked at. It does not show that its reason is true: naming any accepted way of the rule is enough. The design page says this openly. So the answer to "can a real fault get lost?" is as before: under the 229 rules where a statement counts, yes, when the agent is wrong about the place.

**The rules that keep every place.** 23 rules came in, one by its lowest severity and 22 by the list. With them 156 of the 385 rules hold every listed place. The lists on the design page add up, and no rule is in two of them.

**Guards switched off, one at a time:** 16. For 15 of them a test fails. The last one only decides if an unproven statement gets a line in the operator's list when the whole answer doesn't count for the ways.

**Tests run:**
- The tests of the agent finder, the conventions, the rescan counts, the stored answers and the failure report in the server: 1,141 pass and 1 fails (`the_session_runs_in_isolation_with_the_room_as_its_folder`, which fails in this container on earlier commits too).
- The command line: the two tests of the saved records and the 14 of `inspect_agent_finder_e2e`. All pass.
- Not run: the other tests of the server and the command line, the interface tests, `clippy` and any call of a model. If the agent gives good proofs, only a measurement can show.

## For the owner

1. **The twelve rules that were left out** (section "Rules whose fault does great harm" of the design page). My view:
   - **Hold RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1.** It is the same fault as ARCH-NO-BLOCKING-IN-ASYNC-1 and PYTHON-NO-BLOCKING-IO-ASYNC-1, which are held.
   - **Hold ARCH-CURRENCY-CONSISTENCY-1.** Its own text says that a customer who should pay 500 yen is charged 50,000.
   - The others can stay out.
2. **Two rules that are not among the twelve:** ARCH-STRUCTURED-ERRORS-1 and PYTHON-NO-BARE-EXCEPT-1 call a fault high when "a payment, an order or what a customer entered is lost for good". That fits the author's first group, "data is lost". My view: hold them, too.
3. **A mark in the rule files instead of the list in the code:** yes, when the work on those files is done. A new rule is forgotten more easily in a list that stands somewhere else.

The other two questions of the first review are still open: the sentence more in ARCH-FILTER-IN-DATABASE-1, and the security mark for three rules.

## Later

1. **"Rescan changes" can tell another story than the inspection before it.** Input: nobody uses the right way, one place uses the exception, three places are listed as wrong and all three are called correct. The inspection has a low row for the exception ("done another way"). A rescan in which no file changed takes that row away and says that the code follows the exception. The saved record doesn't have the places that were called correct, so one place is all there is. Only such low rows about a difference in style went in my tests, 4 times in about 400 answers, and no fault and no problem of the agent.
2. **Older than this piece:** when the agent lists places under a wrong way, writes a count of 0 and counts nothing under the other ways either, all listed places are lost, without any statement. The cause is the one of must-fix 1: at a total of 0 the convention step passes over the rule. A count that is never below the number of listed places, set where the answer is read, would cure both. It is rare, but it hides faults, so it should get a small piece of its own.
3. The design page has two sections with the number 7.
