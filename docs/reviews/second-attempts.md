Cloud review (second attempts)
Head: dfffa3b0440d5b2f86880ab14fc992eadc02c411
VERDICT: CHANGES

**The limit of one second attempt holds, and both attempts are paid and counted.** Three real faults are left. In two of them the second attempt takes away a problem that the report had before. In the third, a real warning in the wrong list no longer turns the reply down. I tried a small fix for each.

Only the 13 files that are new against `ac2aec48` were read, with the code that calls them. Paths are in `crates/server/src/ai_audit/`. Every example is a run of mine with made-up code and scripted agents.

## Must fix

### 1. A second attempt with no result makes the run complete and loses a problem (`agent_finder/run/joints.rs:193`)

This is about the look at the joints between the parts. Its first attempt finds a problem at `src/b.rs:2`, but its answers to the leads can't be read. The second attempt ends without writing any file.

| | Before this change | Now |
|---|---|---|
| Problem at `src/b.rs:2` | In the report | Gone |
| Run | Incomplete, one failed part | **Complete** |

- `unusable_output` only knows files that are there and can't be read. For a part, "no problems file" counts as unusable. For the joints it doesn't, so silence passes as a good answer.
- A second attempt that writes only the answers and no problems file has the same result.
- A first attempt that writes nothing is complete too, without a repair turn or a second attempt. That is older than this change, but `docs/TECHNICAL.md:7865` now says that the joints get a second attempt for "no problems file at all". They don't.

**Fix:** treat a missing problems file in the joints as in a part. `known_unusable` names it, so it gets the repair turn. `report_of` makes it a failure when the call ended well, `problems_files` is 0 and no other output was unusable. Tried: the run is incomplete and the problem stays. A silent first attempt gets its second one.

### 2. A second attempt that fails as well still replaces the first (`agent_finder/run/second_attempt.rs:85`, called at `run.rs:604`)

The first attempt finds a problem at `src/a.rs:5`, and its second problems file can't be read. The second attempt writes an empty list of problems and answers no rule, also when asked.

- **Result:** the part is a failed part, and the problem at `src/a.rs:5` is gone. Before this change the part failed too, but the problem was in the report.
- The same happens when only the checklist of the first attempt can't be read.
- `outcome` only asks whether the files of the second attempt can be read, not whether that attempt ended as a reviewed part.

**Fix:** for a part, let the second attempt replace the first only when `piece::report_of` gives it no failure, apart from "files not served", which every attempt at that part has. Else the first one stands, and its failure says why the second didn't count. Tried: the problem stays, and nothing else in my runs changed.

### 3. A real escalation in the wrong list is left out (`group_review.rs:634`)

The reviewer puts an escalation among the outliers and writes more than the bare name as its reason. All of these are left out now, and the inspection is complete:

- `injection: user input reaches the query`
- `data loss: deletes every row`
- `Injection (SQL)`
- `secret exposure / injection`
- `unauthenticated reach - no login`

With the old rule for these words, each of them turned the reply down. Only a name with an underscore counts in a sentence now. The site doesn't reach the architect's queue. The flag names the place but not that it was an escalation. `docs/USER_GUIDE.md:2733` says that an escalation is never left out, and that the whole reply is refused when one stands in the wrong list.

**Fix:** in the field `reason` or `type`, split the text at `:`, `;`, `,`, `(`, `)`, `/`, `.` and at a hyphen between blanks. When one of the pieces is exactly the name of an escalation reason, it counts. This check has to come after the one for the names on the outlier list, because `evidence_unverified` is on both lists. Tried: all five turn the reply down. "uses dependency injection" and "SQL injection through string-built queries" are still left out without harm, as you want.

## Your questions

1. **Never more than one second attempt:** yes. I tried all the reasons, one after the other and in both orders. A repair turn that times out gives no second attempt. Each resume starts a failed part afresh, so it can have two attempts again in every resume. Both attempts are in the cost and in the wasted cost. The limit and the stop are asked before the second attempt starts, as before any part. An attempt that is already running can go past the limit, also as before.
2. **Nothing of the first gets in, nothing is lost:** the first half is right. The second half isn't (must-fixes 1 and 2). I found no problem twice.
3. **Complete only with every answer read:** no, see must-fix 1. The parts themselves are right.
4. **Signs of injection:** no, see must-fix 3. One thing to know: `injection` in this list means that input reaches SQL, a shell or a template. The list has no reason for a text in the code that speaks to the reviewer, so such a report has no place of its own here.
5. **Notes and flags:** the words are plain and the places are right. A place comes from the inspection's own list and never from the reply. The flags aren't in the client's version. Three small points are under "Later".
6. **Tests:** I made 26 small breaks. 16 were noticed. The other ten are at the end.

## Later

- **An optional text can cost the whole reply.** When a rule has one group and its `why_business` is a list in all three replies, the rule fails and the inspection is incomplete. Before, the text read as empty and the rest counted. Name, cause, summary and sites are all fine in such a reply. Better: ask again, and at the end keep the group without that text and say so.
- **A broken `problems.json` or `problems_2.json` of the joints** is only a note, and the run is complete. For a part the same file is a failure. Older than this change. One condition in `is_known_file` (`joints.rs:494`) does it, and all tests passed with it.
- **The flag can name one place and hide others.** With four lost remarks, of which only one gives a readable place, it says "a remark is missing about" that one place. "And others" would do.
- **A part that is complete after its second attempt** says that nothing of the first is in the findings, but not that the first had problems that could be read. Their number in the note would help.
- **A file path can still turn a reply down for nothing:** `src/data_loss/job.ts` or `src/sql_injection.ts` in an extra field of a group. So does a rule's id such as `SEC-NO-SQL-INJECTION-1`.
- **A group's `note` that says "escalate site 4: data_loss"** is left out without that being said. It was refused before, because `note` now counts as prose.
- **The reason of a failed part** holds the second attempt's error as it came, with line breaks, and file names that the agent chose. The first attempt's reason did that before.
- **Two failures of one part** each repeat the whole reason of the second attempt.
- The comparison of an app with its server has no second attempt for answers that can't be read. Its questions stay open and say why. `docs/TECHNICAL.md` names only the judge of duplicated code as the open point.

**Breaks that no test noticed:**

- a second attempt that can't even start replaces the first
- when both attempts of the joints can't be read, the second one's problems are used
- the joints don't say that the limit stopped their second attempt
- a resumed run doesn't say that the first attempt of the joints was discarded
- a place from another part of a large rule is named
- a place without a line is shown as line 0
- an escalation name inside one word without an underscore (`critical-data-loss`)
- the words "escalate" and "disagree" in a value
- the fields that count as prose also count one level deeper
- the permit of the first attempt is kept: this one makes two tests hang instead of fail

## How it was checked

A build of the head with my own cases and a switch for each break and each fix. With all three fixes on, 963 of 964 tests of the finder, the group review and the comparison pass. The other one, `the_session_runs_in_isolation_with_the_room_as_its_folder`, fails here in the same way without them, and this change doesn't touch it. What happened before this change was read from the code, except for must-fix 3, where I ran the old rule. No model was called and nothing of the branch was changed.
