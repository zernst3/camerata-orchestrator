Cloud review (text per place 1)
Head: d128cd71ced54575ac56cb48bd4c379b09fc517d
VERDICT: CHANGES

Reviewed: the two commits that build it (061534b8a and d128cd71c) on f1c386c5b. Whether the texts are better was not part of this review.

With the switch off nothing changes. With it on, three things lose or misplace what the agent wrote about a place, and one of them lets a rescan lower a high row to low. All three need the switch, so they matter before the first measured run and not for the app of today.

## Must-fix

### 1. Places with the same line of code swap their doubt, and a rescan can then lower a high row

**Input.** One problem with three places in one file, more than five lines apart. Each has the same code, `save(row);`.

| Line | What the agent wrote |
|---|---|
| 2 | The problem itself: low, unsure, "The caller of `a` may check it." |
| 12 | "`b` runs without authentication", sure |
| 22 | "`c` saves without a check", unsure, "The queue of `c` may check it." |

**What happens.** The finder makes the right rows. Then the last merge of the inspection takes the marks "sure" and "unsure because" off the rows and puts them back by file, rule, code and problem number, without the line. The first value it finds goes on every row:

- Line 12 is high and certain, but now carries the mark "unsure".
- Line 22 shows the reason about `a`. Its own reason is gone.
- All three rows carry the note that the severity was raised from low to high, also the two that are low.

**Then "Rescan changes" keeps the row of line 12 and lowers it from high to low.** For an unsure row the words "without authentication" count for nothing, so the raise is taken back.

With the switch off all places of a problem had the same marks, so the swap could not be seen.

**Place.** `crates/server/src/onboard.rs`, `BookkeepingCaptures` (`key`, `take`, `restore`). For rows of the finder these marks have to stay with their own row, for example by leaving them on it as is done for the problem's number, or by using the line when several held rows have the same key.

**Test.** The input above through `merged_as_in_an_inspection`, then `settle_kept_rows`. The author's tests stop before the merge, and their code differs at every line.

### 2. Close places with the same line of code become one row, and what was written about the others is gone

**Input.** The same three places, at lines 2, 5 and 8:

- 2, the problem: "`a` saves a room without a check", medium
- 5: "`b` lets anyone delete a bill", critical
- 8: "`c` logs a password"

**What happens.** One row is left: line 5, "`b` lets anyone delete a bill". The other two are only named on it with their file and line. That `a` has no check and that `c` logs a password is written nowhere. So one row again says something for places where it is not true, which is what this work is to cure.

With the switch off the three also become one row, but there all had the same text, so nothing was lost.

**Why.** `are_two_problems` keeps two rows apart when the finder wrote them under two titles, but only when their problem numbers differ.

**Place.** `crates/server/src/ai_audit/finding_merge.rs`, `are_two_problems`. Two places of one problem with a text of their own and different titles are two rows as well.

**Test.** The input above. Also in `no_place_is_lost_and_no_severity_falls_by_itself`, some files with the same code at several lines, compared after the merge.

### 3. A higher severity or a doubt named for a place is dropped in five cases

| Input (the problem is medium or low, the place says critical) | Result |
|---|---|
| The line is not in the file, or is missing | A held row with the problem's severity. The place's title and text are dropped too, although they name the function to look for |
| The line is written as text (`"line": "2"`) | The same |
| The place is outside the agent's part | The hint for the joints step has the problem's severity. When that step does not answer it, the row is **low** with the title "`wipe` deletes every tenant" |
| The same line is listed twice with another `end_line` | Only the first entry counts |
| The place has the same line as the problem itself | The entry is dropped |

The row is there each time, but rated below what the agent said of it. The operator's note still counts it as "1 higher".

A doubt gets lost in the same way. When a line is listed twice, once as sure and once as unsure, the first one wins, so the row is not held. And when one entry names no severity and the other says low, the row becomes low, although the entry without one stands for the problem's severity.

**Place.** `run.rs`, `places_as_rows` (the `None` branch) and `add_sibling`; `reply.rs`, where a place outside the part becomes a lead; `place_texts.rs`, `PlaceText::join`. Of two statements about one place the more severe one counts, and a doubt stays.

**Test.** One for each line of the table. `a_place_outside_the_part_is_a_lead_with_its_own_text` has only places without a severity.

## What holds

**Switched off.** The prompts, the checklist and both requests to write a file again have no word of it. A reply that has the new fields is read as if it had none. `run.json` has the field only when it is on, so an older run reads as off and is resumed that way. The saved records of runs with all switches off were not touched by the two commits.

**Damaged entries.** Entries that are a number, `null` or have a list as a title spoil nothing: the other entries of the problem are read. An entry without a path is dropped with a note, as before. Titles and texts with umlauts, Japanese full stops and dashes are read right, Windows line ends change nothing, and a key inside a place's text is replaced.

**Severity by words.** A place whose own text lacks the words that raised its problem stays as high as before, also after a rescan. With that guard taken away two tests fail.

**Places left out.** They make no row and take none away. Their list goes to the operator's run notes. I put such a note into an inspection and built the client package: none of its text files has it, and no code of the export reads these notes. The assistant in the app does see them, shortened.

**Groups and tasks.** The places of a problem still share one fix. In the package each row has its own text.

**Tests of the new guards.** I switched off twelve of them one at a time. Seven were noticed. Four others are under Later 1, and the last one belongs to must-fix 3: with the join of "sure" and "unsure" for one line taken away, no test fails.

**Tests run:** all tests of the server's library: 11,014 pass and 4 fail. The same 4 fail on the base:
- `the_session_runs_in_isolation_with_the_room_as_its_folder`
- `a_link_inside_a_mirror_is_removed_not_followed`
- `after_a_delete_no_copy_of_the_clients_files_remains_under_the_state_folders`
- `the_gate_refuses_the_operators_home_directory_on_every_surface`

They fail here with and without root's special rights. The commit does not name its own five (four that need root and one that passes alone), so I cannot say if these are among them. No other test needed either in my run. Not run: the command line's tests, the interface tests, `clippy` and `rustfmt`.

## Cost

My estimate, at the prices of the default finder model (4 dollars in, 20 out for a million tokens):

- **Instructions:** about 300 tokens for each part. They are read again from the cache with every turn. Together well under one cent for each part.
- **Texts:** 60 to 90 tokens for each further place, so about 0.2 cents. An inspection with 500 further places costs about 1 dollar more.
- **Not in the design page:** "Read the lines of a place before you list it" can add turns, and each turn reads the whole conversation again. At 100,000 tokens that is 2 cents for each turn. The measurement should compare the number of turns too.

The estimate before a run does not count any of this, as the design page says.

## Later

1. Four guards can be taken away without a failing test:
   - `start_audit_job` holds a resumed run to the setting it started with.
   - `start_audit_job` records the setting for a new run. The command line has the same two calls and no test with the switch on either.
   - In `write_on`, a place that the agent calls sure stays held when its rule waits for a person's choice.
   - In `write_on`, the place's own rating goes into the stage 1 record.
2. The brief still allows 40 problems in a file. With a text for each place such a file gets much longer, and a reply is cut at 32,000 tokens. The second cut fails the part. Nothing is lost in silence, but it costs a second attempt. A smaller number while the switch is on would avoid it.
3. Without the group review a client's task was titled with the shared headline. Now it has the headline of one place "and 2 similar problems", although it is one problem at three places.
4. All places left out stand in one note. With many of them it is hard to read, and the assistant sees only its start.
