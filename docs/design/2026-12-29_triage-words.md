# Triage words: every word of the table explains itself

Status: built. The open choices at the end are not built and wait for an answer.

## The problem

A person who sees the triage table for the first time meets short words with no explanation:

- The heads **Stage 1** and **Stage 2** say nothing about what stands under them. `? low` was read as a low severity. It means that the first AI reviewer is not sure the problem is real and that the fix is little work.
- `outlier in group`, `different object` and `a need for more code` look like the same remark. Each asks for something else.
- The flag "The summary does not name a place that differs: src/a.rs" does not say what is wrong or what to do.

The hover text of a cell showed only what the AI reviewer wrote about the row. The assistant knew the summary and the outliers of a group and not its flags.

## One list

`crates/api-types/src/triage_words.rs` has one plain sentence for each word: what it means and what to do about it. The screen, the user guide and the assistant read it from there.

| Part | Words |
|---|---|
| Column heads | Kind, Stage 1, Stage 2, Confidence |
| Stage 1 answers | Y, N, ?, unread |
| Effort | low, medium, high |
| Confidence | high, needs-review, disputed |
| Kind | the five kinds and Unspecified |
| Escalation reasons | all 12 |
| Outlier reasons | all 13 and the empty Stage 2 cell |
| Markers | all 12, "also match" and "added" |
| Hold reasons | all 9 |
| Flags | the 10 with a name of their own and the 2 checks on the texts of a group |

The full list with every sentence is the table [Every word of the table](../USER_GUIDE.md#every-word-of-the-table) in the user guide. It is not copied here, because a test compares only the guide with the list.

What keeps the list whole:

- The matches on reasons, markers and holds have no catch-all. A new one does not compile without a sentence.
- A test reads the names of the flags from the source of `flag_words.rs`, and a second one from the places in the server that write flags. A new flag without a sentence fails.
- A test checks the style: one sentence, no long dash, no comma before the last "and", at most 170 characters.
- No two words of one part may have the same sentence.
- The guide's table must equal the list, and the glossary must point to it.

## On the screen

- **Heads.** Kind, Stage 1 and Stage 2 have a hover text. The table crate draws a head as plain text with no place for one, so a small script in `crates/ui/src/cockpit/tree/word_help.rs` puts it there when the table is drawn.
- **Cells.** The sentence comes first, then the cell in words with the AI reviewer's own reason. For `? low`: "The first AI reviewer is not sure the problem is real, so read the code before you decide. Low is the work and not the severity, so expect a small fix. ? low effort: the caller is not in view".
- **An outlier's own reason** now shows. The Stage 2 hover read only the reason of an escalation, so for a row that is only an outlier it was empty.
- **An empty Stage 2 cell** says that the second AI reviewer has no remark on the row. An outlier that the engine marked has no reason in this column, so its cell says what an outlier is.
- **Markers, the lock, ESC and "+N"** say their sentence first and then what is known about the row.
- **Flags** say their sentence on the group row and in the pane.
- **Keyboard.** The heads and the three cells of the row in hand are Tab stops. The text shows in a small box, Esc closes it. The next key goes to the table as before. Only the row in hand has the stops, so Tab still leaves the table quickly.

### Why the cell still says `? low`

Measured in the browser at windows of 1280, 1440 and 1920 pixels: the Stage 1 column has room for 58 pixels of text at each of them, because it keeps its width. `? low effort` needs 64 and `? medium effort` needs 89. A test holds the cell to one line. So the word "effort" stands in the hover, as `? low effort`, and in the detail line that already says `effort low`.

### Confidence is not a column

The one table has no Confidence column. The value follows from the Stage 1 answer in most rows. When it says something else, for example "needs-review" on a row in test code, the Stage 1 hover adds the sentence. The glossary called it a column of the Queue; that is corrected.

## The assistant

When the chat is focused on a row, its context now ends with two short parts (`crates/server/src/chat_words.rs`):

1. The sentence of each word on this row, and of no other word.
2. The flags on the texts of the row's group and of its rule, each in words with its sentence. At most six. A flag that names this very row comes first.

A test holds the words part under 2,500 characters for a row with an escalation and an outlier. The files that build the chat's requests are not touched.

## What does not change

No rule text, no severity, no prompt of the inspection and no text of the client package. The names of the reasons (`phrase()`) are also in the workbooks, so they stay as they are. The meanings in the group reviewer's prompt are a text of their own.

## Pictures that change

None is expected. No visible text, size or color of the table changes. What is new shows only under a pointer (the hover text and a question mark cursor) or with the keyboard on a head or a cell (the box), and the pictures are taken without either. No picture was updated. The comparison itself runs in CI with the pinned browser and was not run here.

## Checks

- Unit tests hold the list, the hover texts, the drawn table and the text for the assistant.
- Two click-through tests use a real browser. One moves the pointer over the three heads and three cells. The other does the same with the keyboard.
- With the old table code and the old chat context put back, the tests of the drawn table, both click-throughs and the test of the chat's text fail.
- `scripts/test-cargo-disk-guard.sh` fails on a Linux machine without this change too, with the same six lines. It is not touched here.

## Open choices

Each has a recommendation. Nothing here blocks the rest.

1. **Shorter names for two reasons.** "A need for more code" could be "Needs more code" and "An outlier in its group" could be "Differs from its group". The same names stand in the workbooks, so this is a change to a client text. *Recommendation:* change them, in a change of its own that looks at the workbooks too.
2. **The word "effort" in the cell.** A column with room for 90 pixels would hold `? medium effort`. The room would come from Headline and File:line. *Recommendation:* keep the narrow column and see if the hover is enough for the first visitors.
3. **A flag's sentence in plain sight.** In the pane the sentence of a flag could stand under the flag and not only in the hover. That makes the pane longer and changes pictures. *Recommendation:* do it if a visitor still asks what a flag means.
4. **The short counts of a group row** (`4 esc`, `2 outl`) have no hover yet. They were not part of this task. *Recommendation:* add them to the list next.
