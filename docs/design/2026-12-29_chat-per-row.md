# A conversation per review row

Status: built. The code is in `crates/server/src/row_chats.rs`, `crates/server/src/row_chats/`,
`crates/ui/src/chat/row_chats.rs` and `crates/ui/src/chat/row_chats/`.

## What it does

What a person asks the chat about a row stays with that row. It is there again after a restart, an
answer lands on the row it was asked on wherever the person is by then, and going back to a row asks
no model. `docs/TECHNICAL.md` ("A conversation per row") has the routes and the parts.

## Decisions

* **The answers can hold the client's code.** An answer may quote lines that stand in no finding. So
  the deletion of a repository's source also deletes the conversations about its rows, says so in the
  dialog and names them in the deletion record. When that fails, the record says it and the card offers
  **Finish deleting**. A file that was put aside as damaged cannot be told apart by repository, so it
  goes too. A conversation that another project holds about the same repository stays, and the record
  names that project.
* **A deleted project stays deleted.** The store marks the project as closed under the lock every write
  takes. The file is removed after that. The mark goes away when the deletion fails.
* **One client's project never goes out under another one's row.** The chat reads the context of the
  project that is open. A question about a row carries its own project and stops before the first model
  call when the two differ, or when the context could not be read.
* **Equal lines are not joined silently.** A row's key counts equal code in a file from the top, so
  after an inspection it can mean another one of those rows, also when there are as many as before.
  When the code stood or stands in several places and the row is in another line than the one asked
  about, the conversation says which line that was. It says so too when all of them only moved. That is
  still true there and costs one line of text. The next question makes the conversation this row's.
* **What is on its way stays held** when the person leaves the project, so nothing is asked and paid
  twice. The same holds, until the app closes, for what could not be saved and for a text that was typed
  and not sent. The text of the general chat is held with its project and never shows in another one.
* **A conversation opened from the list is the one of that line.** A row opens the newest conversation
  held for it, also one that could not be saved.

## Open points

None of these is built. Each needs a decision or is small enough to wait.

1. **A question that could not be saved is not saved later.** When there is room again the next
   question is saved, and the earlier one still goes when the app closes.
2. **Some rows are not found again.** When the quoted code changed and the row moved by six lines or
   more, or it moved twice by a little with an inspection after each move, the conversation says that
   the finding could not be found again although it is there. Only the inspection of the last question
   and the latest one are compared. Going from inspection to inspection would find the second kind.
3. **After the next question the line about the other place is gone**, for the person and for the model.
   The model is told that the earlier answers were about an earlier inspection, but not that they were
   about another line.
4. **When one of several equal lines is gone, the conversations keep their count.** The one about the
   line that is left can say that its finding could not be found again, while the one about the fixed
   line stands there with its note. Going by the nearest line would be the better guess.
5. **A file that is damaged a second time** replaces the copy that was put aside the first time. A date
   in the name of the copy would keep both.
6. **The damage is told once.** After the next start nobody is told any more that a file was put aside.
7. **Numbers start again at 1** in the new file after a damaged one was put aside, although ids are
   meant never to be used twice in a project. An answer that was on its way then could land on another
   row. It needs a restart of the server while the app goes on, and today both start together. Best done
   with point 5.
8. **The whole file is written for each question and each answer.** At 5 MB both together took 0.3
   seconds in a build without optimization, which is fine for now.
9. **Decisions go by the same key** as the conversations, so with equal lines in a file a decision can
   end up on another one of them after an inspection. That is older than the conversations, and it
   matters more there because nothing on the screen says so.
