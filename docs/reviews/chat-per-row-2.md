Cloud review (Chat per row)
Head: 40b3e18441d9a5c3fd67ba93cc9a6fafadf9aee7
VERDICT: CHANGES

# Chat per row 2

**All six repairs of round 1 work in the cases I reported.** I ran my old tests again and none of the six comes back.

**Three smaller things are left.** A conversation can still stand at another row without a word, text that was typed and not sent can
get lost and a saved conversation can be hidden by an unsaved one. Each repair is small.

I looked at the three commits after 0438a49af. "Proven" means that I ran it with made up projects and scripted answers. Everything below is proven unless it
says "read" (from the code) or "my judgment". No paid call was made.

## The six points of round 1

| Point | Now |
| --- | --- |
| 1. Code stays after "Delete source code from this machine" | Repaired. The line from the answer is in no file any more, the record names the conversations and "Finish deleting" takes what was left |
| 2. A deleted project's file comes back | Repaired. 0 of 60, it was 4 of 60 |
| 3. An answer about another client's project | Repaired. No question went out, and the row keeps it with "Ask again" |
| 4. Two rows with the same code swap their conversations | **Half repaired**, see 1 below |
| 5. A running question is called unanswered | Repaired, also when the project is left while the question is still being saved. Asked once, answered once |
| 6. "Delete it" while the question is being saved | Repaired. Nothing is asked and nothing is kept |

## Must-fix

### 1. Equal lines still swap when their number stays the same

A file has the same call in lines 10 and 50, with a conversation on each.

| Next inspection | What the person sees |
| --- | --- |
| Line 10 is fixed and a new one is in line 70 | Line 50 opens the conversation about line **10**. Line 70, which is new, opens the one about line **50** |
| Line 50 is fixed and a new one is in line 5 | Line 5, which is new, opens the one about line **10**. Line 10 opens the one about line **50** |
| One is fixed, and one inspection later a new one is there | The same as in the first row |

There is no word about it in any of the three. My own repair in round 1 asked only for a changed number, so this gap comes from me.

*Why:* `other_place_than` compares how many places there are, and here that is 2 and 2.

*Repair:* say it whenever the code stood or stands in more than one place and the row is now in another line than the one asked about. The sentence has to
fit then: "This code stands in more than one place in this file, so this can be another one of them. The last question was asked about line 10."
It will also show when both lines only moved down by two. It is still true there and costs one line of text.

The same happens to a conversation that **could not be saved**. It is found by the key alone (`unnamed` in `Desk::take_in`), so after another inspection it can stand
at another line, and there the server knows nothing to say. Compare the line there as well.

### 2. Text that was typed and not sent gets lost

| What the person does | What is lost |
| --- | --- |
| Types in the general chat or on a row, goes to the projects home and comes back | Both texts |
| Types in the general chat, opens a row, types there. Then the source is deleted | The text of the general chat. The text of the **row** stands in its place |

*Why:* `leave_project` keeps only what waits or could not be saved, and it empties the draft of the general chat. Before this work that draft stayed when the project was left (read).
In the second case `drop_repo` takes the conversation away first. After that `park` finds none and takes the text of the row for the one of the general chat.

*Repair:* a conversation with a draft counts as "only here". Keep the draft of the general chat with its project, so it never shows in
another client's project. When the source is deleted, put the conversation by first and drop it after that.

### 3. An unsaved conversation hides a saved one of the same row

A row has a saved conversation. The person starts a new one, and that one can't be saved because the disk is full. From then on a click on the **saved** one in the list opens the
unsaved one. The saved one can't be read until the app is started again. Leaving the project no longer helps, because the unsaved one is now kept.

*Why:* `take_in` takes any unnamed conversation of the same row, also when a certain one was asked for by its id.

*Repair:* when the list asks for an id, look only for that id. When a row is opened, today's order is right.

## Later

- **"Finish deleting" doesn't tell the chat** (read). `source_deleted` is called by the first deletion only. When a conversation was opened again in between, it stays on the screen
  until the person leaves it. On disk it is gone.
- **After the next question the line about the other place is gone**, for the person and for the model. The model hears that the answers above were about an earlier inspection, but not that
  they were about line 10.
- **The first one fixed, the second one still there:** the conversation about line 10 stands at the line that is left, with the new sentence. The one about line 50, where the problem
  still is, says that it could not be found again. When the number changed, the nearest line would be the better guess.
- **Two new conversations on one row, both still being saved:** opening the row shows the older one. A second later it is right (read).
- **Open point 5 of the design page** (numbers start again at 1 after a damaged file) can put a late answer on another row: an answer about row A was taken for row B. It needs a restart
  of the server while the app goes on, and today both start together. Worth doing together with point 3 of that page.

The author's list of open points is complete for the rest of my round 1.

## For the owner

- "Delete source code from this machine" now deletes the chat conversations about that repository's findings too. The dialog, the guide and the record say so. I had proposed it. The other way is to keep them and to say that they can
  hold code.

## What holds

- Two rows with a running question each, the project left and opened again: both answers were on their own row and in their own conversation.
- "New chat" and "Keep" while the first question is being saved: two conversations, each with its own answer.
- An answer that comes after the source was deleted is neither shown nor kept.
- The same number and the same row key in two projects aren't mixed up any more (the author's test and read).
- An import always gives a new project its own id, so a project that is closed for good never stands in the way of another one (read).
- A slow list no longer holds the question back. A summary that can't be saved no longer warns about the answer.

## What ran and what didn't

- Ran and passed: the 13 tests of the store, 123 chat tests of the server, 216 chat tests of the app, 22 of the Ask buttons and 17 of the source card. Some are in two of these groups.
- Ran: 496 tests of the source deletion. 26 failed here because I run them with administrator rights. As an ordinary user 24 of them pass. The other two take
  process 1 for a finished scan, and on this machine it belongs to the same user. The change doesn't touch them.
- Ran: 19 of my 21 old tests again and 13 new ones. Two old ones took too long: the size of long conversations and the single late answer during a deletion. So for point 2 the 60
  projects count.
- On the project's own checks format and lints are green. The tests of the changed crates were still running when I wrote this.
- Not run: the click test in a real browser, the whole test suite and the repairs above. I tried none of them in code.
