Cloud review (second attempts)
Head: 9ea134cc3a7b2f95fc1b72bc3f2fc4319030a899
VERDICT: APPROVE

**The must-fix is solved for a part, the joints and the turn limit, and I found no new fault that has to wait for a fix.** Nothing is asked, paid or counted twice on a resume.

Only the change since `70c201ca9` was read, with the code that calls it. Every example is a run of mine with made-up code and scripted agents.

## Your questions

### 1. Is it solved?

Yes. The first attempt named no problem that can be read, and the second named three:

| The second attempt ends with | Problems in the report | Part |
|---|---|---|
| A rule without an answer, or a `clean` answer without a place | 3 | Failed |
| Its turn limit, its spend limit, a refusal or a lost connection | 3 | Failed |
| A path outside its room | 0 | Failed, as intended |

The same holds when the first had named two: three replace two, and with two each the first stands. The joints behave the same way, by the author's tests, which pass here. There are never more than two attempts in one run, and in all my runs both were counted once as wasted.

### 2. Is it always told how many the other one had named?

**Yes, apart from an attempt that left its room.** It stands in two places:

- **The first stands:** in the failure, "It had named 2 problems that could be read, which count only if the first attempt found them too."
- **The second replaces it:** in the notes of the run, with the same words about the first one. The failure itself says only why the first was discarded.
- When the other one named none, nothing is said.
- The two numbers can be compared: both count the problems that the report would show.

### 3. An attempt that left its room

**The reason is in the failure:** "A second attempt from the start could not be used either: the review failed: the agent used a path outside the review room (...), so the piece cannot be counted as reviewed". How many problems it had named isn't said. That fits the rule that nothing of such an attempt is used, but see Later 1.

### 4. The turn limit and a resume

**Nothing is asked, paid or counted twice.** I ran four rounds, with one half that failed in between:

- The whole part isn't asked again. Each half is asked once, and a finished half is only replayed after that.
- The cost of the attempt that met its limit is carried on once in each later round, not once for each half.
- The rounds are the same as when a first attempt meets its turn limit.
- A part with one file can't be cut, so it's asked again whole.

## Later

1. The user guide says that the report "says how many the other one had named". Add the exception for an attempt that left its room, or tell the number there too.
2. **A refusal in a part with one file.** The first attempt can't be read, and the second names two problems and is then refused. The report has both problems. After a resume they are gone, and the file isn't asked again: "the model refused to review this file on an earlier attempt and again when the file was reviewed on its own". Before this change the first attempt stood, so the resume asked again. A refusal in an only attempt has always done the same, and one that comes after written problems should be rare. Not storing the refusal of a second attempt for such a part would keep the chance.

## How this was checked

- 21 cases for parts with every way a second attempt can stop, and 12 rounds of resume with the turn limit and a refusal, with two files and with one.
- The tests of the finder, the group review and the comparison: 1,019 pass and 1 fails, `the_session_runs_in_isolation_with_the_room_as_its_folder`. It failed here at the earlier heads as well, because of where this container puts the build folder.
- Not run: the other tests of the workspace and anything a model would do.
