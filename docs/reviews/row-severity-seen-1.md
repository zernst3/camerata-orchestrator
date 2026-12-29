Cloud review (Row severity seen)
Head: d82a870bd53940130639374c7f036657e9c656b9
VERDICT: CHANGES

# A row decided on a screen that showed it less severe: review 1

Branch `claude/eager-thompson-gbkcu7`, the one commit after b534f7479440bfc45ec59a69e844ba0093bac659.

A decision on one row now says how severe the screen showed it. When the row is critical or high by now and
was shown less severe, the server refuses and writes nothing. That closes a real gap, and with the server
there it held in every run. One way around it is left: a decision that is changed while it waits.

The two must-fixes of `group-decision-stopped-1.md` are still in the branch, as the commit says.

## Must-fix

### 1. A decision that is changed while it waits loses the severity it was shown

The commit says "A decision that waited for the server keeps the severity it was shown". That is so for the
first decision on a row. A second one on the same row goes through `DecisionQueue::keep(req, false)`
(`ui-core/src/decision_queue.rs`). There `observe` makes a new stamp with `seen_severity: None`.
`note_replaces` puts the replaced decision back from the request, but nothing does that for the severity.
The server then has nothing to compare.

Run in the whole app, a row shown as high and the server away. Another window makes it critical, then the
server is back:

| | False positive pressed once | Confirmed first, then False positive |
| --- | --- | --- |
| Request waits with | high | nothing |
| Stored | nothing | false positive |
| The page says | the row "is critical now and was high" | nothing |

In the right column a critical row is ruled out by someone who saw it as high. That is the case this commit
is there to stop.

**Repair:** in `keep`, take the severity from the request in the same way as `note_replaces` does for the
replaced decision. The same call runs when a refused decision is pressed again, so that one is repaired with
it. Undo on the second one brings the first back through `change`, which also stamps it with no severity
(read, not run). It should keep the one it had. Test: the queue test
`one_that_waited_still_says_how_severe_the_row_was_shown` with a second decision before the draft is saved.

## What I looked for

- **A sender that says nothing.** Every shipped screen builds the request in one function and says it: the
  table, the pane, the stacked cards, the Queue lane, a merge, a choice of tech debt, a group of one row and
  the Engine Check. Two don't: the old findings table, which the shipped build doesn't draw, and a row that
  the lane has not loaded, which shows no severity.
- **A refusal without a way out.** The severity that the page is given is the one the server compares, so a
  row that was read again is never refused. The table, the pane and the Queue read again after the answer.
- **A decision that waited.** The first one keeps its severity, also in the saved draft. A row that the next
  inspection made critical meanwhile is refused and held. The second one doesn't: must-fix 1.
- **The same decision sent twice.** It gets its record, also when the row was raised in between.

## Later

- **Another decision and a raise at once.** The severity is compared before the decision on the row. When a
  waiting decision arrives and someone else decided the row and raised it, the answer names only the
  severity. Before, the waiting decision gave way to the newer one. Now it is a refused one, so by reading it
  stays "not stored" and an export waits until it is taken back. Nothing is lost, but the reviewer
  isn't told that the row is decided. The same for a decision that was stored, replaced and is sent again.
  Asking for the decision first would keep the old behavior. The server's answers were run, the page wasn't.
- **`POST /merge`** has no field for the severity, so a merge sent there isn't compared. The app doesn't use
  that route: its merges are decisions and are compared.

## What was run

- **Random reviews:** 300, up to 12 steps each, with 1,000 later inspections, severities on rows and groups,
  decisions and undos. 332 decisions on a row, 167 of them from an older screen. 19 were refused, each where
  the row had become high or critical since. None was refused without that and none got through with it.
  Table, counts, gate and records agreed after every step and 235 packages matched the table.
- **In the whole app:** the two columns of the table above.
- **Single cases:** decided elsewhere and raised, stored then replaced and sent again, raised by the next
  inspection.
- **Author's tests:** 56 of the server in five programs, 1,511 of ui-core, 303 of the shared types and
  44 click-throughs (lost decisions, group severity, Engine Check, merge, the queue) pass.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was still running.
- **Not run here:** the rest of the server's and the page's own tests.

## For the owner

The entry for "How severe a row is changed since you opened it" in the user guide now says "Look at the row as
it is now and decide again". That fits what the app does.
