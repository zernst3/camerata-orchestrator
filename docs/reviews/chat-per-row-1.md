# Chat per row 1

Head: 0438a49af049daafb621f963d4d2fba5dd8781fc

VERDICT: CHANGES

The main thing works: each row has its own conversation, it is back after a restart and a late answer goes to the row it was asked on.

**Six things need a repair before this is joined.** Three are about a client's data: code that stays after "Delete source code from this
machine", a deleted project's file that can come back and an answer about another client's project. The other three put a conversation
on the wrong row, call a running question unanswered or bring back a conversation that was deleted.

One of the project's own tests is red on this commit. All commits carry `[skip ci]`, so nobody was told.

"Proven" means that I ran it with made up projects and scripted answers. Everything below is proven unless it says "read" (from the code)
or "my judgment". No paid call was made. I looked at dff68d57c, 2139bce46 and the docs in 0438a49af.

## Results by point

| Point | Result |
| --- | --- |
| 1. Right row | **Changes needed**, 3 and 4 below. Fine: a late answer while the person is on another row, a row edited by hand (severity, text or rule) and a merged row, which keeps its own conversation. Rows of two projects are kept apart by file and by project (read), except for 3 |
| 2. Nothing is lost | **Changes needed**, 5 and 6 below. Fine: a restart, a failed write, a damaged file and one that can't be read. Two windows of the app share one server (read) |
| 3. What is stored | **Changes needed**, 1 and 2 below. Known secrets are taken out: a recovery phrase, a private key, a token and a password in a database address. No export reads the store (read) |
| 4. After another inspection | Fine: the question gets the finding as it is now and the line for the person is there. The model isn't told, see the smaller points |
| 5. Cost | Fine. Going back asks no model. With 301 long answers the next question carried two whole turns and short summaries, 19 KB in all. After a pause or a restart the older pieces aren't sent again (read) |
| 6. General chat | Fine. It is apart from the rows and Enter works as before (read). An Ask no longer empties it, which is better than before |

## What to change

### 1. "Delete source code from this machine" leaves code in the conversations

An answer quoted a line of a file without a finding. After the source was deleted that line was still in `row-chats/<project>.json`. The
deletion record says that only the excerpts inside the findings were kept. That record is the proof for the client, so it is wrong now.

The project has a guard for this and it fails here:
`known_storage_locations_covers_every_store_opened_in_from_env` says that `row-chats` isn't in `DATA_DIR_ENTRIES` (`client_source/storage.rs`).

*Repair:* add the entry as `Purged` and delete the conversations about rows of that repository with its source. Name them in the dialog and in the
record. The other way is to keep them and say so in both places. My judgment is to delete them: they are working material and not part
of the report. Extend `purge_completeness_no_client_file_remains_in_any_known_location` with a conversation.

### 2. A deleted project's conversations can come back

I deleted 60 projects while questions were still coming in from four senders. In **4 of 60** the project was gone and its file was there
again. No later deletion finds it, because the project isn't in the list any more. With one late answer it is much rarer, but nobody would
notice it.

*Why:* `writable` in `row_chats/routes.rs` looks at the start of a request. The write comes later, for a question only after the whole
review was read. The deletion can finish in between.

*Repair:* let the store decide. `forget_project` marks the project as closed under the store's own lock and every write looks at that mark
under the same lock. The file is removed after that. If the deletion fails, the mark goes away again.

### 3. An answer about another client's project

Ask on a row, leave the project and open another one while the question is still being saved. I made the saving take three seconds. Then:

- the question goes out with the **other** project's id and results, without the finding
- its answer is saved under the row of the first project

*Why:* `run_turn` reads the project that is open **at that moment**. `ChatContext::assemble` drops the finding of another project, but the
question still goes out. The gap is longer than before, because the question is saved and the list is read first.

*Repair:* give `run_turn` the project of the conversation. When the context is of another project, or could not be read, stop before the
first model call: "Another project was opened, so this question was not asked." The question keeps "Ask again".

### 4. Two rows with the same line of code swap their conversations

| Before | Next inspection | What the person sees |
| --- | --- | --- |
| The same call in lines 10 and 50, a conversation on each | Line 10 is fixed, the other one is now in line 40 | Line 40 opens the conversation about line **10**. The one about line 50 says that its finding is gone |
| The same | A third one is added in line 5, the others move to 15 and 55 | Line 5, which is new, opens the one about line 10. Line 15 opens the one about line 50. Line 55 has none |

*Why:* the key counts equal lines from the top (0, 1, 2) and `finding_of` takes the row with the same key.

*Repair:* when the number of rows with the same code in that file changed since the last question, the key says nothing. Then don't join them
silently. Show the conversation with one line: "This code stands more than once in the file and their number changed. This was asked about
line 10." The old line is in the file already. Decisions go by the same key, so they have the same weakness. That is older than this work.

### 5. A running question is called unanswered

Ask, go to the projects home and come back before the answer is there. The row says "This question has no answer." with **Ask again**. A click
asks and pays a second time and the first answer is thrown away. Without a click the answer is saved, but the screen goes on saying that
there is none.

*Why:* `Desk::clear` forgets what is on its way.

*Repair:* keep the conversations that still wait when the project is left. `take_in` finds them again by project and id, as it does today when the
person goes to another row.

### 6. "Delete it" while the question is being saved

New chat and "Delete it" right after Send: the screen is empty, but the question is still asked. Conversation and answer are back in the list.

*Why:* there is no id yet, so nothing is deleted on the server and `send` goes on.

*Repair:* after the question is saved, look whether the conversation is still held. If not, delete it on the server and ask nothing. Or make New chat
wait until the id is there.

## Smaller points

- **"Gone when the app closes" isn't right.** What could not be saved is already gone when the person leaves the project. Repair 5 can keep it as well.
  When there is room again, the next question is saved but the earlier one isn't. Saving it then would be better.
- **A wrong warning.** When only the summary can't be saved, the chat says that the answer is gone when the app closes. The answer is on disk.
- **"The latest inspection no longer has this finding" can be wrong.** When the quoted code changed and the row moved by six lines, it isn't
  found again, although it is there. With five lines it is. Two small moves with an inspection after each are lost too, because only the first
  and the last are compared. My judgment: go from inspection to inspection and say "could not be found again".
- **The model doesn't know that earlier answers are about an earlier state.** The person sees the line and the model gets the old answers as they are.
  One sentence would do: "The answers above were about an earlier inspection."
- **The question waits for the list.** `send` reads all conversations again before it asks. With a list that took five seconds nothing went out for five
  seconds. Read it beside the question. This also makes the gap in 3 smaller.
- **A file damaged a second time** replaces the copy that was put aside the first time. After the next start nobody is told about the
  damage any more. A date in the name of the copy solves the first. The numbers also start again at 1 in the new file, although the code says that they are never used twice.
- **Long conversations.** The whole file is written for each question and answer. At 5 MB both together took 0.3 seconds in a build without optimization. Fine for now.

## What ran and what didn't

- Ran and passed: the 9 tests of the store, the 9 of the row conversations in the app, all 139 of the chat, 94 other chat tests of the server and 12 of the feature
  table.
- Ran and failed because of the change: the storage test in 1.
- Failed here for other reasons: three deletion tests need a user without root rights. The test of the whole client package and the one about deleted source need a program that this machine can't download.
  So I checked "not in the client package" only by reading: nothing outside the store, its routes and the deletion uses it.
- Ran: 11 tests of my own on the server and 9 in the app, with the real chat and a scripted server.
- Not run: the click test in a real browser, the whole test suite and the repairs above. I tried none of them in code.
