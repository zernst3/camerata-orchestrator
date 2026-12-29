Cloud review (Group decision stopped)
Head: b534f7479440bfc45ec59a69e844ba0093bac659
VERDICT: CHANGES

# A group decision that stopped counting: review 1

Branch `claude/eager-thompson-gbkcu7`, the two commits after 489236853af1aa586dfd351efb5dd5129f0ef51a.

Table, strip, tree, gate, `GET /decisions` and the record now say the same of such a row. The server
side held up in every run. Two places in the page still treat the stopped decision as one that counts:

- "Escalate it" in the Engine Check decides a critical row as false positive, and it leaves the package.
- The same decision on the row, made while the server is away, is dropped without a word.

## Must-fix

### 1. An Engine Check correction makes the stopped decision count again, unseen

`keep_ruling` in `ui-core/src/engine_check.rs` now reads `decision_in_force()`. For a row whose decision
stopped, that is the decision the row says does **not** count any more. Escalate and de-escalate write it
again, this time on the row itself, so it stands for good.

Run with made-up rows, the page's own request first and then the server's routes:

1. A group of low rows is marked false positive, "test data only".
2. The next inspection rates one of them critical. The row says "Unresolved, needs a decision again: its
   severity went up after the group was decided. It was False positive". The gate holds it.
3. The reviewer answers the Engine Check with "Should have been escalated". The form says "Escalate it:
   you needed to see this row". It names no decision and asks for no reason.
4. The request is `false_positive`, "test data only", on the row itself. The server stores it. The gate
   holds nothing and the critical row isn't in the client package.

"Should not have been escalated" does the same with Ignored. The reviewer said that the row matters, and
it is gone. The old code wrote the same, but then the row still showed that decision. Now it says that it
is open, and the button decides it.

**Repair:** a stopped decision is no ruling to keep. The choice that hides nothing is what the function
does for every undecided row: Confirmed. The record it replaces is still named through `seen_decision`.
Test: the case above for Ignored and False positive in `engine_check/tests.rs`, beside
`should_have_been_escalated_keeps_the_ruling_the_row_already_has`.

### 2. The same decision on the row is lost when the server was away

A decision that got no answer waits in the queue and is sent again. Before sending, the queue asks whether
the store holds the same already (`DecisionBridge::holds` in `ui-core/src/decisions.rs`). It compares state
and reason only, and it doesn't know that the stored one stopped counting. So it takes the group's old
Confirmed for the new one.

Run on the mounted page, with the row as the new server reports it:

| | Server there | Server away, then back |
| --- | --- | --- |
| After the press | Confirmed | Confirmed, "not stored" |
| Afterwards | Confirmed | "needs a decision again" |
| Decisions that reached the server | 1 | 0 |

No message says that the decision was dropped, although the page had said that it waits. With another state
or another reason it is sent. The gap is older, but "make the same decision again" is what this piece asks
for, so it now hits the normal case. A decision on the whole group waits as it was sent, so it isn't
affected (read, not run).

**Repair:** give the bridge the stopped rows from the standings, as `set_stale` does for the stale ones,
and let `holds` answer no for them until a new record is stored. Test: a group's Confirmed on the row,
stopped, then the same decision with the server away. It arrives once and names the earlier record.

## Later

- **The plan of the fix work** (`cockpit/remediation.rs`) still gets the page's raw decisions. A stopped
  Confirmed is planned and a stopped Ignored is left out. The counts beside it leave such rows open. Read,
  not run.
- **The Queue shows one row for a place.** When the row that stopped was Ignored or False positive, the
  Queue shows the other row of the place. The table and the export list name the right one, but the user
  guide says "in the Queue" without that exception. Read, not run.
- **"After the group was decided"** is also said of a row whose code was missing before the decision. The
  group never covers such a row, so the wrong word harms nothing.
- **"The severity stays: the group was decided after it was set"** can be said when it was decided before.
  It took five steps: decided at high, two inspections that lower and raise the row, then a severity on the
  group and its undo. The way out that it names works. This is from the piece before.

## What was run

- **Random reviews:** 400, up to 12 steps each, with later inspections, severities, group and row
  decisions, undos and old screens. After every step the strip, the tree's counts, the rows, `GET
  /decisions`, the gate and the records were compared. 380 times a row was open again and each reader gave
  the same cause. All 25 decisions over one that had stopped named it. 316 packages were compared with the
  table. No high or critical row got through on an older decision. One run stopped at the refusal under
  "Later".
- **Rows that share a place:** five cases, with the first, the second or both rows raised. Every raised row
  stays in the table, is held and is covered by the same decision on its group.
- **Earlier attacks:** the eight of the group severity reviews pass at this head.
- **Author's tests:** 25 click-throughs on groups, decisions and the Engine Check, 38 end to end tests of
  the server (the new ones, group severity, package against table), 7 of the path guard, 1,510 of ui-core
  and 303 of the shared types pass. Of the server's own tests for decisions, gate, review and edits 1,014
  pass. One fails for the home folder of this machine, as it did before. The page's unit tests weren't run
  again here.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was still
  running.

The second press on "Take the severity back" now says that it was taken back already. That was a "Later" of
review 2 and is done.

## For the owner

- New words a person reads: "needs a decision again", and "decide it again: its severity went up after the
  group was decided" in the export's list. They say what happened. I would keep them.
- A row whose code an export didn't find can only be decided on the row itself, never with its group.
