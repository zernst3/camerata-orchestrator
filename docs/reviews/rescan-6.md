Cloud review (rescan)
Head: 8a894fcf4fb9da17a6aa15bcf2966a8af947060a
VERDICT: APPROVE

**The must-fix of my fifth review is closed, and I found no new one on this branch.** A rescan now tells the same story as a full inspection in all my earlier cases. **The join needs two changes, and one of them is a real fault:** joined with `feat/audit-report-export`, a rescan can lose the high row for the whole app. No text conflict shows it. The joined state doesn't pass as it is, so there is no `claude/rescan-joined`.

Read: `7e34fa9b1`, `2e4ad37c7`, `0dfae6257` and both sides of the join. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

None.

## Your questions

### 1. Is the must-fix closed in every way? Yes

- **Mended in two rescans, in one or with a full inspection after it:** the same rows, severity and sheet for `ARCH-TYPED-PATH-PARAMS-1` and `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1`, with all places on the other accepted way and with a mix left. Only the line that stands for the way can be another one, `src/c.ts:1` or `src/a.ts:1`.
- **More places counted than listed:** the extra step is right. An earlier count only goes down by listed places that are gone. So a way with the count 0 has no place left that nobody listed, and all that is left uses the one other way. The step also asks for a listed place that was checked, so it never rests on a number alone.
- **Pure decisions:** right too. Where unlisted places of a second way still count, the rescan stays with "no convention has been adopted" and says that they were counted in an earlier inspection. That is careful and not untrue. In a full inspection of the same code the way can be clear.
- In about 35,000 random rescans no row said "consistently follows" beside a place of another way.
- **Later 1 is right.** With more than ten wrong places in both halves, no place is told twice, and the two "more places" rows add up to the number of a full inspection.

### 2. The same story as a full inspection? Yes

I ran my seven cases of the fourth round and twelve stories again, from the inspection to the sheet. Rows, severity and sheet are those of a full inspection after every rescan. The differences left are the open points 9 to 13 in `docs/design/rescan-one-story.md`. I saw no other kind.

### 3. The join

I merged `8a894fcf4` and `fed16bb7992f98fc672facbf2b9c6cda5d3b2523` in a scratch branch, without a conflict.

| Place | Result |
|---|---|
| Severity of an engine row against "a fault a rule names keeps its severity" | One fault, "For the join" 1. Otherwise they don't meet: engine rows have no such mark, and a kept row of the reviewer keeps its mark and its severity |
| App and server in a rescan | Works and says that it is not complete, but see "For the join" 3 |
| `AUDIT_PROMPT_SCHEMA_VERSION` | 12 is right. This branch changes no prompt text, so one step is enough. The first rescan after the join reads every file again, because an inspection saved with 11 is not reused |
| `both-comparisons-off.txt`, `comparisons-off-stored.txt`, `rule_fit_list.rs`, `agent_finder/reply_tests.rs` | Changed on the feature side only. Nothing to do |
| `count_surfaces/before.json` | Changed on this side only, four workbook hashes. Nothing to do |
| `fn_batch_a_tests.rs`, `rule_fit/reply_tests.rs` | Changed on neither side since the merge base. Nothing to do |

My cases from questions 1 and 2 give the same output on the joined state, word for word.

## For the join

### 1. Must change: a rescan loses the high row for the whole app (`onboard/one_way/wrong_ways.rs:196`)

**Scenario.** Rule B has a default with exceptions and a way that is always wrong. Most of the code takes that way, at three places in `src/b.rs`. In `src/a.rs` the reviewer reports a critical problem under the rules A and B and says that B names this fault. With that statement the problem moves to B.

| Run on the joined state | High row for the whole app under B |
|---|---|
| Full inspection | There, at `src/b.rs:1` |
| Rescan after another line of `src/b.rs` changed, its three places still wrong | **Gone.** The three places have no row at all |
| The same rescan without the reviewer's statement | There |

**Cause.** A full inspection asks first with the rows as they would stand without the statement (`ai_audit/agent_finder/run.rs:1925`, `rows_without_it`). A problem that stands under B only by the statement speaks for its own place there and not for the app. The rescan makes the row anew and asks only with the real rows, because the statement's effect isn't saved with the row.

It needs a rule B that may be rated higher than a departure from A. The library has such rules, for example `UI-CONSENT-GATED-1` and `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1`.

**Fix**, tried on the joined state:

1. In `ai_audit/agent_finder/reply.rs` add a note for the operator, for example `FINDER_MOVED_FROM_CAPTURE = "finder-moved-from"`. Add it to `BOOKKEEPING_CAPTURE_KEYS` (`ai_audit/finding_merge.rs:1044`).
2. In `run.rs`, before line 1925, write into it on every problem in `Statements::without` the rule it would stand under without the statement. Let `rows_without_it` go by the note.
3. In `wrong_ways.rs:196` ask as `find_repo` does: first with the rows as they would stand without the statement. If that gives no row, ask with the real rows.

With it the row stays in the rescan, at the same line and high. The tests with `one_way`, `named_fault`, `conventions` and `capture` in their name all pass. So do those of `agent_finder`, except the one that also fails here without the change. For the test: a problem moved by the statement in one file, and a rescan that reads the file with the app's row again.

### 2. Must change: one test of this branch fails (`onboard/one_way/wrong_ways_tests.rs:330`)

`a_wrong_place_keeps_its_row_where_no_row_speaks_for_the_app` passes on this branch and fails on the joined state. PR 1865 lets a problem take the place of the app's row only when it is about that wrong way. The made-up problem stands at line 1, and the counted places are at line 14.

**The new behaviour is right, the test is out of date.** Fix: `problem.line = 14;` after line 330. With that it passes.

### 3. Not from the join: a rescan can keep a repaired difference between app and server, or lose a real one

This is on `feat/audit-report-export` alone too. It matters now because the comparison is on by default. It doesn't stop the join, but I would repair it before a rescan goes to a client.

An app calls `POST /api/remind`, and the server has no such address. The full inspection has one medium row at `src/api.ts:7`.

| What changes before the rescan | Rescan | Full inspection |
|---|---|---|
| The server gets the address | The row stays, also after a second rescan: "The server in acme/app has no such address. The request fails every time the app sends it." Sheet "Found 1 place". **Untrue** | Clean |
| Another line of `src/api.ts`, the fault is still there | **The row is gone.** Sheet "Not fully checked, see the Not checked sheet" | The row |

- **Cause of the first:** kept rows go by their own file only (`scan_cache.rs:374`). This row is about two files.
- **Cause of the second:** the lists hold only the changed files (`onboard.rs:4653`), so the comparison may not say that an address is missing. The design names this gap (`docs/design/2026-12-23_compare-app-and-server.md:153`). It names neither the row that stays nor the one that goes.
- **Every rescan** also turns the rule from "Clean" into "Not fully checked", when only an unrelated file changed too. That is true, but the client will ask.
- **Fix:** save the lists with the inspection and let them stand in for the unchanged files, as the design proposes. Then make the rows of this rule anew in every rescan and carry none.
- **Smaller, until then:** in a rescan, turn each earlier row of this rule into a question that says it is from the earlier inspection. Do that also when its own file changed and the call still stands there.

## Later

1. **Two rows that say the same with another severity** stay as they were, open points 10 and 11: a wrong way that reaches two thirds only through a rescan has medium rows at its places, and a full inspection has one high row for the app.
2. **A test for the join itself.** Both sides had good tests, and none covers a statement of the reviewer and a rescan together. The test under "For the join" 1 would be the first.

## How this was checked

- **Joined state, server library tests** without `30k_site`: of 10,930 tests 10,891 pass, 7 are ignored and 32 fail. One of them is "For the join" 2. The other 31 fail in the same way on this branch alone in this container, where everything runs as root.
- **`cargo test -p camerata-ui-core person_words`:** both tests pass.
- **CLI tests:** 984 pass, 2 are ignored and none fails, `both_comparisons_off.rs` and `rule_fit_list.rs` among them. Three tests about a closed terminal failed at first, because I had started the run with `nohup`. Without it they pass.
- **Random rescans on the joined state:** about 25,000 more, with and without problems of the reviewer and with more than ten places. No kind of difference that this branch doesn't have alone.
