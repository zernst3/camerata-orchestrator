Cloud review (Chat per row, open points)
Head: 1753860aaa55e8e533a535895d758cc7dc4f2eca
VERDICT: CHANGES

# Chat per row, open points 1

**Three of the four changes are right.** The line about the other place, the fourth, names a wrong line in one case, for the person and for the model. It is a small repair in two places. A test from round 2 of the chat can also run forever and stop the gate.

I read the commit b4ea28cb9 and ran my old tests again with new ones. "Proven" means that I ran it, with made up projects and scripted answers. No paid call was made.
The words on a run's cost on the same branch belong to another review.

## Must-fix

### After a failed question the wrong line is named (proven)

A file holds the same code twice, and both lines move with every inspection.

| Step | What happens |
| --- | --- |
| 1 | The first question is asked about line **50** and answered |
| 2 | An inspection, the code now stands in line 60. The second question gets no answer |
| 3 | An inspection, the code now stands in line 70. The person presses "Ask again" |

After the next opening the conversation shows only the first question above the new one, and between them: "Up to here this was about line **60**." It was about line 50. The model is told the same:
"The answers above were about line 60 of the file." Until the conversation is opened again the app shows 50, so the two also differ.

The same happens when a third question is asked and answered before "Ask again" on the second one.

**The cause:** `take_out` in `row_chat.rs` keeps the line of the question that follows (`next.or(line)`). When the question between is gone, the one above was about the line that the removed question named.

**Repair:** `line.or(next)`. When the removed question names no line, the ones above it were about the same place as it was, and the line of the next one is right. In the server the new question gets its own
line before `take_out` runs, so the one change is enough for both. I tried it: both ways to get there now say 50.

### The model hears two lines about one answer (proven)

The same steps, and in step 3 the person asks something new and leaves the failed question alone. The history leaves out a question without an answer, so both notes end up under the first answer: "The answers above
were about line 50 of the file." and "The answers above were about line 60 of the file." On the screen it is right, because the failed question stands between them.

**Repair:** in `Talk::history` add such a note only when an answer has come since the last one. The first one is the right one. Tried too, and the model hears one line.

### A test never ends when it runs alone (proven on my machine)

`no_question_brings_the_file_of_a_deleted_project_back` in `row_chats/deletion_tests.rs` is older than this piece. I overlooked it in the earlier rounds.

- Alone it was longer than 3 seconds in 30 of 30 runs, and in one run I stopped it after 100 seconds. Beside the other tests of the store it mostly ends quickly, and sometimes it hangs too.
- The gate starts every test in its own process and stops none (`.config/nextest.toml`), so there it runs alone. I ran it with four cores and haven't seen it on the gate's machines.

**The cause:** four threads ask without a pause. The lock isn't handed on in turn, so `close` waits while they keep taking it. The file grows with every question, and each turn takes longer. In the app nobody asks like
that, so the app has no fault here.

**Repair:** a short pause after each question in the four threads, such as 100 microseconds, or a fixed number of questions for each. With the pause 15 of 15 runs alone ended, the last one
in 0.2 seconds.

## What is right

| Change | Checked |
| --- | --- |
| A second damaged file keeps the first copy | Proven, with four damaged files in a row. All four are there with their own content |
| The damage is said for as long as a copy is there | Proven, also after restarts |
| Ids never start again | Proven. A late answer to a question of the damaged file finds nothing and lands on no other row |
| Both deletions remove every copy | Proven by the tests of the piece. No text of the source stays behind |
| "Finish deleting" leaves the chat alone after a refusal, and clears it after a partial deletion | Proven. That was my first later point of round 3 |
| The line above the next question | Right with one move, also for a conversation that couldn't be saved. With two moves see above |

Leaving out "the nearest line" for the conversations of a fixed line is the right choice. The reason on the page holds.

## Later

- **A folder that can't be listed** (read): then the deletion of a project looks only for the first copy, and `.json.corrupt-2` and the later ones stay without a word. *Repair:* report the chat files as not deleted, as the
  deletion of the source does. Very rare.

## For the owner

- **The line about a damaged file never goes away** by itself, because nothing in the app removes the copy but a deletion. A button for it is your decision, as the page says. The copy may hold words
  that nobody can get back otherwise, so I would keep it until somebody asks.

## What ran and what didn't

- Ran and passed: the 13 tests of the store and its deletion, the chat tests of the app, the tests of the Ask buttons and of "Finish deleting", and my old tests of rounds 1 to 3 on the store and the deletions. One of those stops
  at a mistake of its own, as in the earlier rounds.
- Of the 81 tests on deleting source and projects 79 pass. The two others are about mirrors, and they fail only on my machine, as in earlier rounds.
- Not run: the click test in a real browser and the whole test suite.
