Cloud review (triage words 1)
Head: 6b51935b203fb10817db1c1426ee4b6879704376
VERDICT: CHANGES

Reviewed against its base, 55d29a174. The one list, the hover texts and the text for the assistant are well made and stay small. But some sentences are not true for every row that shows them, and the new Tab stops can leave a person without working keys. The assistant is told to explain the words with the same sentences, so it repeats what is not true.

## Must-fix

### 1. "The second AI reviewer asks you to look" stands on rows it did not ask about

**Input.** Stage 1 rated a row medium and a severity floor raised it to high. No reviewer escalated it. The engine puts such a row on the list itself (`review_tree.rs`, the block "A severity floor applied after review") with the reason "conflicting verdicts".

**What a person reads on that row:**
- ESC: "The second AI reviewer asks you to look at this row yourself, so decide these rows first."
- Stage 2: "The two AI reviewers do not agree about this row, so read both reasons and decide who is right."
- The reason under it: "... raised by a severity floor after review, above what the per-site reviewer rated (medium), and no reviewer escalated this row."

The first two are untrue and the third says so. There are no two reasons to read. The assistant gets the same sentences.

The same goes for a row whose quoted code was not found. The engine adds it by itself too, and ESC names the second AI reviewer. "candidate" has the same fault ("The second AI reviewer wanted you to look at it").

**Place.** `crates/api-types/src/triage_words.rs`, `marker_sentence` for `Escalated` and `Candidate`, and `escalation_sentence` for `ConflictingVerdicts`. A sentence without a name is true for all, for example "This row is on the list of rows a person should look at, so decide these rows first." For the raised severity, for example: "The ratings of this row do not agree, so read the reason below and decide which one is right."

### 2. An empty Stage 2 cell says that nothing is left to check when nobody looked

**Input.** A row whose group the second AI reviewer never read: an inspection without the group review, a rule for which it failed, or a row added by hand.

**What a person reads.** "The second AI reviewer has no remark on this row, so this column gives you nothing more to check." That sounds like a clean result. The views know when no group was reviewed (`group_reviewed`), but the hover does not ask.

It also stands on rows where the second reviewer did give another severity, one step away, which does not escalate. The detail shows that. The cell says there is no remark.

**Place.** `STAGE2_EMPTY`. For example: "The second AI reviewer left no remark here or did not read this row, so judge it by Stage 1 and the code."

### 3. Two Kind sentences claim more than the engine knows

- **Convention observed:** "The whole codebase does this the same way, so there is nothing to decide." The row can have places that do it another way or places that could not be checked (`other_places`, `open_places`). The comment on these fields in `audit.rs` forbids to say "consistently" or "no exceptions" then, and the row's own text says "mostly".
- **Deviation:** "Most of this codebase does it another way". The standard can also be the reviewer's own ruling, the rule's default or an earlier choice of the project (`StandardSource`). Then most of the codebase may do just what this place does. The sentence of the head **Kind** says the same ("differently from the rest of the codebase").

**Place.** `kind_word` and `ColumnWord::Kind`. For example: "This place does not follow the standard that holds for this codebase, so decide if it should." and "This tells what the codebase does and names no fault, so there is nothing to fix here."

### 4. "Unless you tick it" is not true for the rows that matter most

**Input.** An outlier rated high or critical, or one the reviewer is unsure about.

**What a person reads.** "This row differs from its group, so a group decision leaves it out unless you tick it." The guide says "A major or unsure outlier is always left out", and `a_critical_outlier_is_left_out_of_a_fix_plan_even_when_ticked` holds the engine to it. A person ticks the row, decides the group and believes the row is decided.

**Place.** `marker_sentence` for `Outlier`. For example: "This row differs from its group, so decide it on its own." It is also the text of an empty Stage 2 cell on such a row.

### 5. After a scroll the arrow keys do nothing

**Input.** The order "critical first" or the flat list, 16 rows drawn. Put the keyboard on the Stage 1 cell of the row in hand (28 times Tab from the tree) and scroll the table to its end. Then press the Down arrow.

**What happens.** The table takes the row off the page and the browser gives the focus to `body`. The key does nothing: no row is in hand on the screen and the detail stays as it was. From the code, every further key does nothing either, until the person clicks. The comment in the file says the opposite: "so a row that scrolls out of the table never takes the keys with it".

**Why.** `key` returns at once when the key was not pressed on a cell, and by then it is pressed on `body`. In the grouped order the row stayed drawn in my run and the keys went on.

**Place.** `crates/ui/src/cockpit/tree/word_help.rs`, `key`. Give the focus back as soon as a cell that had it is gone and `body` has it (the timer in `show` sees this already), or let `key` act when the last place was such a cell.

**Test.** The click-through for the keyboard, once more in the flat order with a scroll.

## What holds

**The rest of the sentences.** I compared all of them with the meanings in `group_review.rs`, the holds and the places that write flags. The other escalation reasons, the outlier reasons, the holds, the flags, Stage 1, the effort and the confidence say what the engine means and what to do.

**Keys, focus and clicks** in the browser:
- Four quick Down presses move four rows, from the tree and from a cell.
- A click on a cell gives the focus to the table as before, and the next key moves on.
- F on a cell opens the reason box, and what is typed goes into it.
- Esc on a cell changes nothing in the table and keeps the place.
- The three heads keep their text when the order changes twice. The heads and cells can be reached with Tab in all orders.

**Speed.** The script looks at the heads each time the table changes its rows. With 40 rows drawn this costs about 9 millionths of a second for each change (2,000 changes: 17 ms without the script, 35 ms with it). The table draws only the rows in sight, so more rows in the inspection do not add to it.

**The assistant.** The words are only those of the row in hand. They stand at the end of the row's text, are the same between two questions while the row does not change, and pass the redaction with the rest. So they do not hurt the change that makes the chat cheaper. A flag of the group can name the place of another row, by design.

**What must not change.** I found no change to a rule text, a severity, a prompt of the inspection or a text of the client package.

**Tests run:**
- All tests of `camerata-api-types`, `camerata-ui-core` and `camerata-ui` pass, and so do the two click-throughs.
- Of `camerata-server`, 378 tests pass that touch the view, the tree, the flags and the chat. The run of all its tests was stopped at my limit of 25 minutes: 6,416 had passed and 4 had failed. The same 4 fail on the base in this container.
- `cargo fmt --check` is clean, and so is `clippy` for api-types, ui-core and server. I did not run `clippy` for the UI.

**With the new code switched off** the tests fail as they should: the keyboard click-through without the return of the focus, and `the_words_on_the_row_are_in_the_text` without the words in the assistant's text.

## Later

1. The flags on the row itself have no limit and repeat their sentence. A row with 40 names left out of its explanation gave the assistant 9,448 characters. The group's flags stop at six; the row's own could too.
2. The script needs no change for speed, but `label` could stop early when the heads are the same as before.
