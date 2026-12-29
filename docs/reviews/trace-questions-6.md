Cloud review (trace open questions, round 6)
Head: dce6197d01a43d8dcfe9db2401ca060bc14d126f
VERDICT: APPROVE

# Trace open questions 6

**Both points that I wanted closed before the measurement are closed, and the smaller ones too.** Of 24 new bad answers one passes the code and has only the second reader left. In round 5
that were 6 of 33. I found no way to "no fault" or a lower rating without the second reader. **From my side the step can be measured now.** More rounds of made up cases would tell less
than the first measured run.

I ran 9489bd17a. The marker commit after it writes one search over a list in another way, with the same result.

## The points of round 5

| Point | Now |
| --- | --- |
| 1. A key that is asked for somewhere else | Closed (proven). It counts on the way to the comparison in the same function or at the start of the app. A question in another route, in a branch, in a callback, only for production or with only a warning doesn't count |
| 2. A secret that stands in a YAML file | Closed (proven), in eight forms: compose with a value, a list, quotes, both kinds of default and in one line, a Dockerfile in both forms and Kubernetes. A bare `${HOOK_SECRET}` and a reference to a secret still count as unknown to others |
| A spread behind the field | Closed (proven) |
| Two good answers that stayed open | Both settle (proven) |
| A secret that goes to the browser | Named on the page as a limit |
| The wrong sentence for a key without a telling name, and the comma | Repaired |

All my older cases stay as they were: every bad answer that was closed is still closed, and no good one was lost.

## Later

- **A script that asks for the setting** (proven). `if (!process.env.HOOK_SECRET) throw ...` at the top of `scripts/seed.ts` counts as the start of the app, and the app itself never runs that file.
  Then a request without a key passes when the setting is missing. *Repair:* leave out files under `scripts/`, `tools/` and `bin/`, or ask that the file of the comparison brings the asking one in.

## For the owner

- When the step is switched on stays your decision, after two measured runs. Take known problems of different kinds, as the page now says.

## What ran and what didn't

- Ran: all 145 tests of the step, my cases of all rounds except those on the wording of the second reader and on places with one name, which this round doesn't touch, and 36 new ones.
- Not run: the whole test suite and a run with a real model.
