Cloud review (no decision is ever lost)
Head: e9de990dbfd4a2740c673fa398112a7481a4b146
VERDICT: CHANGES

The three must-fixes of the first review are solved, and the join is right. One thing is left, and it is the known limit from the commit text: it is not harmless. An export in that gap gives the client a package with a decision that the reviewer took back. One more read before the export closes it.

## Must fix

**1. An export can go out with a decision that was taken back.** `crates/ui/src/cockpit/scan/exports.rs:514` and `DecisionDesk::store_once` in `decision_desk.rs:312`.

- Input: a decision gets no answer in time. The reviewer takes it back. The store is read and does not have it. The late request arrives. The reviewer presses the export.
- Result on the real routes, with two high rows and a group decision "False positive, only in tests":
  - Before the late request, the release gate blocks the export: both rows need a decision.
  - After it, the package is made. It has **no findings**. Both rows stand in `csv/false-positives.csv`, `json/false-positives.json` and `json/decisions.json`, with the reason.
  - After the next read the decision is taken back, and the export is blocked again. The package is out by then.
- Result on the mounted screen (`ScanResults` with the branch's own stub, a group decision "Tech debt, now"): the table shows both rows as undecided. The export goes out with "0 unsaved changes" while the store has the group decision in force. The store is read **0 times** for the export. When the decision is taken back afterwards, nothing says that the package had it.
- The same in the queue for a merge and for a decision on one row.
- Why: `store_once` reads the store only when the queue has lost touch. After the undo the queue has read once, nothing waits, and so nothing reads again. The gap is not a moment: it lasts until something else makes the screen read.
- What would do: always read the store before an export, before `store_once`. I tried it: with `desk.read(&Default::default()).await` in front of line 514 the group decision is revoked before the export is sent, and the 49 tests of `decision_store_agreement_tests` still pass. It needs a test that lets the request arrive between the last read and the press.
- It needs a request that is more than a minute late, so it is rare, like point 3 of the first review. It is here for the same reason: it is silent, and here it reaches the client.

## The four questions

**1. The three must-fixes: solved.**

- An apply whose group decision was taken back ends by itself and says so, also when the 404 comes first and after a restart. Nothing holds the export.
- A refused group decision, merge, row put back, row decision and apply (422, 409, a group that is gone) can each be taken back with the button. The rows show what is stored and take the next decision, the export is told of 0, and a restart brings nothing back.
- A group decision, a merge, a row put back and a row decision that were taken back while they waited do not stay when they arrive late, also after a restart: the next read takes them back. The server answers a second arrival with `already_taken_back` and writes nothing. The same decision made again has a second of its own and stands.
- A row decided while the late group decision stands on it is refused once, with a message. After the read it goes through.

**2. The time of the press, and the guard.** I pressed at medium, raised the row to high by a rule edit, and let the decision arrive afterwards. I also let the next inspection find the row high.

| Decision | Row raised by an edit | Next inspection finds it high |
|---|---|---|
| group | asked for again | refused (`members_changed`), the line has the button |
| Apply to them too | asked for again | asked for again |
| the row's own decision | counts | counts |
| merge | counts | not tried |

- So a group decision or an apply does not count for a row that was raised after the press.
- A decision on the row itself does count, but that is not new and has nothing to do with waiting: it counts in the same way when it is stored at once and the row is raised later. A raise in the same second counts too, as `docs/TECHNICAL.md` says.
- The guard holds: a double press takes back one line, the next press the other one. Without the guard the test fails.

**3. The client's texts.** I did not find that rule in this tree. What came with the join compares the **severity**, not the texts: `needs_decision.rs`, `settle.rs` and `overlay/raised.rs` look at when a row was raised, and nothing looks at whether a text changed.

- Tried: the title or the explanation is edited while a group decision, a row decision, a merge or an apply waits, and the next inspection brings other words for the same row. The decision is stored and counts in every case. It is not asked for again.
- It is the same without waiting: decide first, edit the text afterwards, and the decision stands. So nothing slips through because of the queue.
- If a decision is meant to count only for the texts it was made on, that rule still has to be written, and it is not a matter for this branch. If the severity rule was meant, it works, see question 2.

**4. The known limit.** Not harmless, see the must-fix.

## Later

1. A request gets no answer, is sent again and is **refused**, and the reviewer takes the line back. Then it is dropped (`take_back_at`: "the server said no, so it has nothing of it"). If the first one arrives after all and is taken, it stays, and nobody looks for it. The server would have to refuse the second and take the first, so this is very unlikely. Keeping it as `looked_for` would cover it.
2. **Apply to them too** says which decision each row had, but not how severe the row was. Pressed on a screen that still shows medium, after another window raised the row to high, it counts for the high row. A group decision is refused there, because it names the holds. The branch's own test shows it (`an_apply_that_waited_does_not_cover_a_row_made_high_meanwhile`, the case that did not wait: `seen` is from before the raise).
3. The old table (only with the switch for the old screens) stamps its decisions without `Moments`. Confirm, Undo and Confirm within one second gives both records the same time, so the server would answer the second one with `already_taken_back`. The reviewer would be told that it was not stored.
4. No test holds the early check for a group in `decide` (`routes.rs:383`). Without it all tests pass, because the store checks again. It only matters for the words when the group is also gone.
5. `cargo test -p camerata-ui --bins cockpit::scan` fails 17 tests of the folder dialog here ("another platform was installed before the scripted dialog"): with this filter, another test asks for the platform first. The same files pass on their own. The whole suite passes too. It is the shared harness, not this change.

## What I ran

- The branch's own tests: `no_decision_lost_e2e` 16, `group_decision_keeps_own_e2e` 10, `package_same_as_table_e2e` 15, `camerata-ui-core` 1,485, `decisions::seen` 10, `decision_store_agreement_tests` 49, with and without the extra read. The whole screen suite (`camerata-ui --bins`): 2,379. All passed. `cargo fmt --check` is clean.
- 20 deliberate breaks, 10 in the queue, 7 on the server, 3 on the screen: 19 make a test fail. The other one is "Later" 4.
- My own tests: 3 on the real routes, 6 on the queue, 1 on the mounted screen. All thrown away.
- Not run: clippy, the click-throughs in a browser, the other server tests, the pixel comparison. No model runs.
