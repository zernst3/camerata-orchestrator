Cloud review (no decision is ever lost)
Head: 976d3c0be31b3d27683c4d7df9d9680bc2b05b0c
VERDICT: CHANGES

The server side holds. In every order I tried, no decision was put over one its sender had not seen, and the refusals name the rows. What is missing is on the app's side, with the requests that wait as a whole: two of them can get stuck for good and hold the export with no way out, and a group decision that was taken back can come back without a word.

## Must fix

**1. "Apply to them too", refused after it waited, can never be got rid of.** `crates/ui-core/src/decision_queue/whole.rs`, `find`, `name` and `goes_on`; `decision_queue.rs`, `send_asks`.

- Input: the reviewer presses "Apply to them too" and the server does not answer. Before the next try the group decision is taken back, in another window or with Undo in this one. The server answers the next try with 404 `not_found`.
- Result, on the mounted screen (`ScanResults`, with a stub that answers 404 for a decision that was taken back, as the real route does):
  - The line stays: "Your group decision for src/a.rs:3 with a decision of their own was not stored: ... Take it back, or decide again." Neither can be done.
  - **Move to Unresolved** and **Confirmed** on the row change nothing. The store still has the row as Confirmed. The table shows it as Tech debt.
  - The export is told of 1 unsaved change each time, so it is refused.
  - After a restart it is the same: the request is in the saved draft, is sent again and refused again.
- Why: an apply has no name, so `undo_ask` and `over_with` never find it, `in_the_way` blocks every new decision on its rows, and `find` always answers `Waits` for it. Only an Undo treats 404 and 409 as done.
- The same goes for the other refusals of that route: `fix_was_split` (422) and `closing_place_ruling` (409).
- What would do: an apply whose group decision is not in force any more is over, and the reviewer is told. Any other refused apply can be taken back from its rows.

**2. A waiting group decision whose group is gone holds the export for good.** Same files, and `PART_OF_A_GROUP` in `crates/ui/src/review_io/waiting.rs`.

- Input: a decision on a group or a Fix gets no answer. An inspection ends meanwhile, and the group is not in the new one. The app is opened again, or the undo bar has gone. The server answers 404 `unknown_node` (tested on the real routes for a group and for a Fix).
- Result on the mounted screen: "Your decision Tech debt, now on 2 rows was not stored: there is no tree node sub:X/0. ... Take it back, or decide again." The group is not on the screen, so nobody can decide it again. Only the undo bar knows the waiting group by its name, and it does not outlive a restart. **Confirmed** and **Move to Unresolved** on one of its rows do nothing, and the store stays empty. The export is told of 2 unsaved changes, before and after.
- This is not far-fetched: a server that ends a large inspection is just the one that does not answer for a minute.
- "There is no tree node sub:X/0" and "there is no decision dec-000002" are words for a developer.
- What would do: let the reviewer take a refused request back from the line that reports it (a button there solves points 1 and 2 at once), or drop it when its group is gone and say so.

**3. A group decision that was taken back while it waited can come back.** `whole.rs`, `find`: `(_, true) => Found::Over`.

- Input: a group is decided and there is no answer in time. The reviewer takes it back. The store is read and does not have it. Then the first request arrives after all.
- Result: the group decision stands on all its rows, the queue is empty, and nobody is told. The same with a merge and with a row put back.
- For a decision on one row this very case is solved and has a test (`a_request_that_arrives_late_is_still_known_as_the_queues_own`). My test does the same with a group: the row ends undecided, the group ends as Ignored, the merge as merged, the row put back as put back.
- The server does not help here. A decision that comes a second time after it was taken back is stored again: a row, a group and a merge all answer 200 and stand again, although the store still has the record with that very `decided_at`, marked as taken back. The comment on `a_group_decision_sent_again_after_a_lost_answer_is_stored_once` says "After it was taken back elsewhere it is not put back", but the test never does that.
- What would do: the queue goes on looking for a request it took back for as long as the row path does. And the server answers a decision that it has as taken back with `already_taken_back` instead of storing it anew.
- It needs a first request that is more than a minute late, so it is rare. It is here because it is silent and touches a whole group.

## The six questions

**1. Losing a decision, or putting one over an unseen one.** Tried on the real routes with two windows: a row, a group, a Fix, a merge, an undo, a whole row put back, an apply, a late decision on a row that moved, a restart, an old draft. All right, apart from point 3. One narrow gap is left, see "Later" 1.

**2. Can a refusal hold a right decision for good?** For a row, no: after the refusal the row is read again and the next press goes through. For a group that is still there, no: deciding it again replaces the refused one. For the rest, yes: points 1 and 2. The messages about rows are clear ("Decided elsewhere after you looked: src/a.rs:1 is Ignored now. That stands and yours was not recorded. ...").

**3. Sent again.** A row, a group, a merge and an apply that were stored are recognised and not stored twice. They keep the moment they were made. None wins over a newer one. What was taken back is the exception: point 3.

**4. Batches.** The rules were not touched: no change in `release_gate`, and the hold checks of the group route are the same. Tried with a critical, a high, a medium, a low and an unsure row:

| Decided on | critical | high | medium, low | unsure |
|---|---|---|---|---|
| an area | left out | left out | covered | left out |
| a rule group or a Fix | covered | covered | covered | covered |

So "a batch never covers critical, high and unsure" holds for an area, and by the code for a severity batch (read, not tried). A rule group and a Fix cover them, as they have since issue 611, because the reviewer is shown them there. A request that hides that rows are held is refused in each case. The other routes ask for what they asked before, and for what the screen showed on top.

**5. Speed.** Server, 30,000 rows, a group of 5,000, through the routes, in a debug build (a release build is several times faster):

| | time |
|---|---|
| the group is decided | 1.3 s |
| refused, because all 5,000 rows were decided elsewhere | 4.7 s |
| decided again over what is there | 2.6 s |
| undo, all 5,000 decided since | 2.6 s |
| one row, refused | 27 ms |

From 1,000 to 4,000 rows the times grow a little more than evenly. That is no problem. The app is one, see "Later" 2.

**6. Tests.** Not every fix has one. I took parts of the fixes out and ran the tests. On the server nearly all are noticed. In the app ten are not, even with all ten out at once: all 2,319 tests of the app pass. They are listed under "Later" 3. The tests for points 1 to 3 are missing too, of course.

## The three open questions of the author

- **A decision on a moved row has to name the earlier one.** Right, also for other callers. Naming nothing means having seen nothing, and that is the rule everywhere else. The refusal says what to do.
- **A text of a group without an answer.** No fault: it is no decision, the prompt stays open with the text and says so.
- **What waits is lost when the app is closed while the server is gone.** This is a decision that is lost, though the guide says so. It was worse before this branch, so it need not hold it up. It should be the next piece of work. Until then the app could ask before it closes while something waits.

## Later

1. **Two requests at one moment on a row that moved.** `write_site` in `decisions/routes.rs` asks for the waiting earlier decision and for `decided_where_it_moved` before the store's lock is taken, not under it as `docs/TECHNICAL.md` and the commit say. Input: a late decision on the old row and a new one on the row it became, at the same moment. In 1 of 60 runs both were stored, and the late one stands where no screen shows it. Asking under the lock would close it. Otherwise the document should say so.
2. **The app stands still for seconds with a large waiting group.** `undo_ask` and `under_a_refused_ask` search all records for each row (`whole::before`). Release build, 30,000 records, a group of 5,000: undo of the waiting group 2.4 s, deciding a refused one again 4.5 s. With 10,000 and 2,000: 0.3 s and 0.55 s. `latest_by_key` once would do.
3. **What no test notices when it is taken out.** In the app, with the place:
   - `engine_check.rs`, `same_correction`: a second Commit is the first request again. Every test of `commit_correction` passes `&Default::default()` for what was sent, so this never runs. A second Commit after a lost answer is one of the cases the branch is about.
   - `tree/batch.rs`: "Apply to them too" names the decision each row showed, and a decision by name says what the screen showed. The server's tests notice if the server stops asking, but nothing notices if the app stops telling.
   - `decision_queue.rs`: a request that is taken back while it is on its way; a refused request that gives way to a new one; the store is read again before an undo of a waiting request; the note of which earlier decision a request replaces.
   - `decision_queue/whole.rs`: a row with a decision of its own stays out of a waiting group.
   - `decisions.rs`, `lost_touch`: a store that was never read does not count as read.
   - `tree/after_decision.rs`: a row that a group decided does not count as decided alone.

   On the server: the second look for a group decision that is there already, under the lock, and that a row sent again is not refused. The tests in `no_decision_lost_e2e` and `group_decision_keeps_own_e2e` pass without them; I did not run the unit tests against these two.
4. `apply-to-kept` has no body limit of its own, so it is refused over 2 MB with no words, at some 10,000 kept rows.

## What was run

- `no_decision_lost_e2e` 13 of 13 and `group_decision_keeps_own_e2e`: passed.
- 979 unit tests of the server (decisions, edits, release gate, review view, seed): passed.
- 1,438 unit tests of `camerata-ui-core`: passed.
- My own tests: 8 on the real routes, 5 on the queue, 2 on the mounted screen. None of them is on a branch.
- Tests with parts of the fixes taken out: 22 in the unit tests of `camerata-ui-core`; the ten that no test noticed there, together, in all tests of the app (2,319 passed, 5 left out by their name); 9 on the server.
- Not run: the click-throughs, the other server tests, clippy. No model was called.
