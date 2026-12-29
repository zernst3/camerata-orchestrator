# Each place of a finding says what is wrong there

Status 2026-12-29: built, switched off and not measured yet. **In short:** the finding agent writes a title and one or two sentences for every place it lists, in the same reply. The engine puts them on the row of that place. What all places share is said in the reason, which stays the same on every row. It is behind `CAMERATA_FEATURE_TEXT_PER_PLACE`, which is off.

## 1. The problem

The agent writes a problem once and lists the other places in `places`, each with a file and a line only. The engine makes a row of each place and copies the title and the text. The text was written about the first place, so it can be wrong at the others: it names a field that is not there, or says that a job deletes something when it only changes it. In a measured inspection more than four rows in ten shared their text with another row.

The agent has read every place when it writes the list. What it knows about a place has nowhere to go.

## 2. Where a text is copied

| Step | What it does | Changes here |
|---|---|---|
| Finder reply (`reply.rs`, `ProblemPlace`) | Reads a file and a line for each further place. Anything else in the entry is lost | Yes: the source of the problem |
| Rows of places (`run.rs`, `places_as_rows`, `add_sibling`, `review_tree/unfold.rs::sibling_row`) | Clones the row of the problem, then changes file, line and code | Yes: this is the copy |
| Joints step (`run/joints.rs`) | A second agent call with the same reply format. Its problems go through the same copy | Yes, by the same code |
| A place outside the agent's part (`reply.rs`, a lead) | Gives the title and text of the problem to the joints step as a hint | Yes: the hint uses the text of the place |
| A place that can't be found in its file (`held_problem_place_row`) | An open question that names the problem it was listed under | No: what it says is true |
| Duplicate check (`dedup_findings_keep_max_severity`, `collapse_identical`) | Makes one row of several at **one** place and keeps one text. It copies nothing to another place | No |
| Rows of a rule with several ways (`conventions.rs`, `departure_rows`) | One sentence built by the engine for every place: which way it uses and which one is the standard | No: true at each place, though it names nothing there. See the question in section 7 |
| Fixed checks and outside tools | The message of the check, for every line it matched | No: the same |
| Comparison of an app and its server (`two_ends/rows.rs`) | One difference between two ends, with the places of the app that show it | No: the text is about the difference and names it |
| Fix step (`fix_stage.rs`) | Writes a fix for each row from the row's own text and code | No change, but it gets a better text to work from |

Rows of one problem are held together by the number of the problem and not by their text (`review_tree/grouping.rs`). So rows with different texts still share a group and a fix.

## 3. Three ways

| | A: the finder writes it | B: the fix step writes it | C: the engine splits |
|---|---|---|---|
| How | Each entry of `places` may carry `title` and `what` | The step that writes a fix for each row also writes its text | The engine compares the code of the places and makes a problem of its own where they differ |
| What it knows | The whole part, with the place just read | About 17 lines around the place | Nothing about the meaning |
| Cost | About 60 to 90 output tokens for each further place, and a longer instruction once per part. No extra call | About the same number of tokens, on a cheaper model, for every row | None |
| A place where the problem doesn't hold | Is not listed in the first place | Comes too late: the row is rated and counted. A later step must not drop a finding | Can't be seen |
| Severity and "unsure" for one place | Possible | Too late, the rating is done | No |
| Main risk | The agent writes the same sentence for every place, or lists fewer places to save work | A sentence that sounds right and rests on too few lines. The text and the rating no longer come from the same reading | Many problems that say the same, each with its own fix. The text would still be the copied one |

**The choice is A.** Only the finder has read the code when it decides that a place belongs to the problem. B would let a step with less knowledge rewrite what the finder saw. C gives no truer text.

The two risks of A can be measured, so the engine counts and tells the operator: how many further places there are, how many have a text of their own, and how many of these repeat another one. The number of listed places can be compared with an inspection of the same app with the switch off.

## 4. What the agent is asked

With the switch on, the sentence on `places` in both briefs is followed by these instructions:

- Read the code of a place before listing it. Leave it out when the code shows that the problem doesn't hold there, and name it in `left_out` with its line and the reason. When that isn't certain, list it as `unsure`.
- Every entry gets a `title` and a `what` about that place alone, which name what stands there (fields, function, data).
- `title` and `what` of the problem itself are about its main place in the same way.
- What the places share goes into `why`.
- `severity`, `sure` and `unsure_why` only where they differ from the problem's.

The checklist and the request to write a file again remind the agent of it, because many places are added there.

Every new field is optional. A reply without them is read as before. An inspection saved earlier holds rows, not replies, so nothing changes for it.

## 5. What the engine does with it

| Case | Row of the place |
|---|---|
| The entry has a text | Its title and text, then the `why` of the problem. Cleaned and freed of secrets by the same code as the text of a problem |
| It has a text and no title | The first sentence of the text is the title, never the title of the problem |
| It has no text, or only filler such as "n/a" | The text of the problem, as today. Counted for the operator |
| It names a severity | That severity, within the limits of its rule |
| It names none | The severity of the problem |
| It says `unsure` | Held for a decision, with its own reason |

**No severity falls by itself.** Two things could lower one, and both are closed:

- Some limits read words, for example "without a login" raises a row to high. A place whose own text lacks the word would lose that. So a place that names no severity is never rated lower than it would be with the text of the problem.
- The agent rates a problem before it reads the rules and again afterwards. When the second rating is higher, a lower one written earlier at a place no longer counts.

A place raised for its words this way carries a note that its problem is rated higher. A rescan that keeps the row reads the note and leaves the severity alone.

**No place is lost.** The engine never removes a place because of its text. Whether a problem holds at a place is the agent's decision when it lists it, as it is today. Asking it to leave places out can cost a real one, so the agent names each place it looked at and left out, and the operator's notes list them with file, line and reason. A place in both lists stays a row.

The rule of the row, its group, its fix and everything else come from the problem as before.

## 6. The switch

`CAMERATA_FEATURE_TEXT_PER_PLACE=true` turns it on. A run records it and a resume keeps it, because the stored replies belong to the instructions they were asked with. The record has the field only when it is on. With the switch off the prompts are the same byte for byte, and the new fields are ignored if a reply has them, so the results are the same as today.

It has no effect with the engine finder, which lists no further places.

The estimate before a run doesn't count the extra text yet. The first measurements will say how much it is. The spend limit counts it as it is spent.

**"Rescan changes"** keeps the rows of unchanged files as they were written, whatever the switch says. So measure with full inspections.

**What to compare in the measurement:** the number of places, the places that were left out and whether each was left out rightly, the severities, how many rows share a text, how many statements about a place are wrong, and the output tokens of the finder.

## 7. Questions for the owner

None of these holds up the work. Until they are answered, the texts stay as they are.

1. Rows of a rule with several ways say one sentence at every place ("this place does it another way than most of the code"). Should the client read there what the place does? The agent lists these places with a line only, so it would have to write a text for them, too.
2. When a place has no text of its own, it shows the text of the problem, as today. Should it say instead that the text was written for another place, as a fix does ("Written for src/a.ts:12")? That would be a new sentence for clients.
