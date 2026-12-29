# Group confirm without a reason: review 1

Head: 0f35362164678d6a50d89c029f8bd6d7ab2f589a (`claude/eager-thompson-gbkcu7`), one commit on
55d29a174 of `feat/audit-report-export`.

VERDICT: CHANGES

One must-fix, and it is small. The rest does what the owner decided on December 28.

## Must fix

**1. Two quick presses of Enter confirm a whole group before anyone can read the plan.**

The form ignores an Enter that is held down and the second click of a double click. It does not ignore
a second, separate press of Enter. The form opens with the keyboard in the reason field, so that second
press lands there and commits. Until this change the empty reason refused it. For a Confirm nothing
does now.

Tried in a real browser on this head, in the whole app with the made-up review data, on the group that
the author's click-through uses:

| What was pressed | Second Enter after the plan came up | Stored |
|---|---|---|
| Enter twice on **Confirm all** (six runs) | 160 to 398 ms, four of them under 200 ms | the group and its row, confirmed, in all six |
| Enter twice on the palette line "Confirm this group (a note is optional)" | 84 ms | the group and its row, confirmed |
| Enter twice on **Ignore all** (control) | about 0.2 s after the first press | nothing: "This decision needs a reason. Only Confirm can be left without one." |

Neither press carried the browser's mark for a held key, so `is_held_to_decide` rightly lets both
through.

Why it matters: the plan is where the critical, high and unsure rows the decision covers are named, and
where the reviewer reads how many rows it writes. The review already says elsewhere that a press within
350 ms of something new coming up was meant for what was there before (`HANDED_OVER_MS` in
`crates/ui-core/src/decide_now.rs`). This form needs the same rule.

Where: `ReasonField` in `crates/ui/src/cockpit/tree.rs` and `QueuePromptView` in
`crates/ui/src/cockpit/queue.rs`. I tried the first. The second has the same check and the same gap by
reading.

What would settle it: an Enter in the first 350 ms after the plan came up commits nothing, counted from
the moment the plan is shown and not from the press that asked for it. The clock the other guard uses
stands still in the click-throughs until a test moves it, so a test can press Enter twice, see nothing
stored, move the clock and press once more. Please cover the button, the palette line and the place form
of the Queue.

## The four questions

**1. No decision by accident.** Apart from the must-fix:

- A held Enter commits nothing (the author's click-through, run here).
- The second click of a double click on **Commit** commits nothing (tried here).
- **Confirm all** and **Commit** did not lie on top of each other in the window I used. Once the form
  has closed, no button came up under the pointer.
- A second commit is not sent while the first is being saved (`begins`, by reading).
- A group that changes between the plan and the commit is refused as before. The check compares the rows
  and their decisions and never looks at the reason (by reading, and the server's decision tests pass).

**2. Critical, high and unsure rows.** Unchanged, by reading. A row of that kind that is not on the
table is shown first, and that press opens no form. The server works out by itself what a decision on
an area, a rule or a place leaves out, and does so without reading the reason. An empty reason opens no
way around either. The must-fix is about the plan being read, not about these two checks. I found no
form in the code that is called a severity batch, only the words in the two guides.

**3. Who reads the reason.** The words are true. The author is right about Ignore: before the client
accepts the risk the package prints "Needs client confirmation (reviewer's proposed rationale: ...)"
with the reason in it. The author's test puts a different reason on each kind of decision and searches
every file of the package, the PDF and the workbooks included. Those of Confirm, Tech debt (both kinds)
and Merge are in none, those of Ignore and False positive are. It passes here.

**4. Undo, "Apply to them too", waiting, export, older decisions.**

- Undo, a second confirm after it, "Apply to them too" and the export work with an empty reason (the
  author's package test, run here). The records say `has_reason: false`.
- A decision that waits for the server is recognised by its state, its time and its reason. Two empty
  reasons are equal, and the time still tells two decisions apart (by reading).
- An older saved decision keeps its reason. Nothing reads a stored Confirm and asks for one (by
  reading).

## Later

- `head_ruled_by_this_commit` in `crates/server/src/decisions/routes.rs` tells this commit's own ruling
  on the first row of a place from another window's by comparing the reason too. Two Confirms without a
  reason look the same there. The result is the same Confirm on that row, made by a person, so nothing
  wrong is stored. By reading only.
- The head comment of `crates/server/src/report_export/decisions_file.rs` still says that the reason of
  an accepted risk is printed once the client has confirmed it. That is true of `json/decisions.json`
  and not of the package as a whole.
- "Severity batch" in `docs/USER_GUIDE.md` names something a reader will not find on the screen.

## What was run

- Browser, whole app: the author's two click-throughs pass. My own five are described above and are not
  on any branch.
- `camerata-api-types` 301 and `camerata-ui-core` 1,498 library tests pass.
- `package_says_what_was_decided_e2e`: 11 pass.
- `camerata-server` library tests with `decisions`, `seen` or `place` in their name: 661 pass.
- GitHub for this commit: format, clippy, the ignored tests list, the scope and the personal path check
  are green. The light set was still running when this was written.

Not run: the other click-throughs, the app's own component tests (`camerata-ui`) and the full server
suite.
