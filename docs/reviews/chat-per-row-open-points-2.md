Cloud review (Chat per row, open points)
Head: 53091524705718aeb9a0601fd0292dedaf046faa
VERDICT: APPROVE

# Chat per row, open points 2

**The wrong line and the double note are repaired, and so is my later point.** I have no must-fix. One of round 1 was too strict, see below.

I read the difference between ed57adf25 and this commit and ran my tests again. "Proven" means that I ran it, with made up projects and scripted answers. No paid call was made. The words on a run's cost are
another review.

## The points of round 1

| Point | Now |
| --- | --- |
| The wrong line after "Ask again" | Repaired (proven). The first question is said to be about line 50, straight after the failed one and with an answered one in between |
| Two lines about one answer in what the model hears | Repaired (proven). It hears line 50 only |
| A folder that can't be listed when a project is deleted | Repaired (proven by the piece's own test). The deletion says so, the project stays, and asking again finishes it. A folder that was never made stops nothing (read) |
| A test that never ends when it runs alone | Not in this change, and not a must-fix any more |

## A correction to round 1

I called the test `no_question_brings_the_file_of_a_deleted_project_back` a danger to the gate, because it never ended on my machine when it ran alone. I hadn't looked at the gate's logs. In the two finished runs that I read, it
passes there in 0.3 and 0.4 seconds. So the gate is fine as far as I can see, and the point moves to "Later".

## Later

- **That test:** on another machine it can still run without end, as it does on mine with four cores, because nothing stops it. A pause of 100 microseconds after each question in its four threads ends it. I tried that.
- **One sentence** (read): when the folder can't be listed, the refusal begins with "One folder cannot be deleted by Camerata:" and goes on with the folder "could not be listed". The second half is the right one.

## For the owner

Only the point of round 1: the line about a damaged file stays until its copy is gone, and a button for it is your decision.

## What ran and what didn't

- Ran and passed: 12 of the 13 tests of the store (the 13th is the one above), the chat tests of the app, the tests of the Ask buttons and of "Finish deleting", and my own.
- Of the 82 tests on deleting source and projects 80 pass. The two others are about mirrors and fail only on my machine, as before.
- Not run: the click test in a real browser and the whole test suite. The gate's run for this commit was still waiting when I looked.
