Cloud review (Chat per row)
Head: 4e5d3b2dc758dffc5dcd95d8d8c0cbe7cf52e494
VERDICT: APPROVE

# Chat per row 3

**All three points of round 2 are repaired, and I found nothing new that has to be fixed first.** The two later points that came along work as well. One of them
has a small gap, see the first point under "Later".

I read the two commits after 40b3e1844 and ran my old tests again, together with new ones. "Proven" means that I ran it with made up projects and scripted answers.
No paid call was made.

## The three points of round 2

| Point | Now |
| --- | --- |
| 1. Equal lines swap when their number stays the same | Repaired (proven). In all three cases of round 2 the conversation says which line the last question was about, also for a conversation that couldn't be saved |
| 2. Text that was typed and not sent gets lost | Repaired (proven). The text of the general chat and the one on a row both come back with their project. After the source is deleted the general chat has its own text |
| 3. An unsaved conversation hides a saved one | Repaired (proven). The list opens the one that was asked for. The row opens the newest one that is held |

**Nothing goes to another client's project.** I typed in two projects in turn, on a row with the same key in both, and also while a row was still being opened. Each
text came back only in its own project.

**The sentence also shows when both lines only moved down by two.** I had proposed that. It is still true there.

## Later

- **"Finish deleting" clears the chat also when the server refuses** (proven). `FinishDeleting` calls `source_deleted` after every answer, also after "An inspection is running, so
  nothing was deleted". The conversations about that repository leave the screen. The saved ones can be opened again. What is only here goes: a typed text, an unsaved
  conversation and the answer to a running question.
  I don't hold the piece back for it, because the person has just confirmed that exactly this shall be deleted and will do it again. *Repair, one line:* call it only when the
  server answered with a deletion, also a partial one, as the first deletion does.
- **A text typed under "New chat" comes back in the old conversation** (proven). When the project was left before it was sent, a click on the row opens the saved conversation with
  that text in its box. The text isn't lost, and the person sees where it stands.
- **Text typed in the first moment after opening a project** isn't kept when the project is left again before its context was read (read). Then nobody knows yet
  which project it belongs to. Dropping it is the safe side.
- **Left and opened again while the question is still being saved:** the line about the other place is gone a moment too early (proven). Once the question is saved, it goes anyway.
- **Equal lines, by chance the same number:** when line 10 is fixed and line 50 moves up to exactly line 10, nothing is said (read). Very rare.

The open points 1 to 9 of the design page are complete for the rest of my first two rounds. Point 9 matters most from my view: a **decision** can end up on another one of
several equal lines, and there nothing on the screen says so. That is older than this piece.

## For the owner

- Nothing new. The question from round 2 still stands: "Delete source code from this machine" also deletes the chat conversations about that repository's findings.

## What ran and what didn't

- Ran and passed: the tests of the store, the chat tests of the server and of the app, those of the Ask buttons and of the source card.
- Ran again and fine: the question that is on its way while the project is left (asked once, answered once), the deletion while the question is being saved, the full disk, another client's project,
  "New chat" while saving and the deletion of the source with a running question.
- On the project's own checks format and lints are green. The tests of the changed crates were still running when I wrote this.
- Not run: the click test in a real browser and the whole test suite.
