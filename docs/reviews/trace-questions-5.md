Cloud review (trace open questions, round 5)
Head: eb5b70eef2d510946152b4ce69520b2efc3f1d73
VERDICT: APPROVE

# Trace open questions 5

**The five causes of round 4 and the rare one are closed.** All 14 forms that passed in round 4 stay open now. So do my older cases, except two that the page names as limits. A sentence with a second harm behind the
disproved one stays in the text. All 140 tests of the step pass. I found no way to "no fault" or a lower rating without the second reader.

I wrote 48 more cases, 33 of them bad answers. 6 of the 33 pass the code and have only the second reader left, for four causes. The first two should be closed before the paid
measurement. They don't stop this round: the step is off, and the page asks for that measurement before it is switched on.

I ran 8a4faf29d. The marker commit after it changes one paragraph of the design page. A look ahead with these points stood here before the marker, probably too late to go into it.

## Before the measurement

All are proven with made up code and scripted answers.

1. **A key that is asked for somewhere else.** `if (req.headers.key !== process.env.HOOK_SECRET) return` rightly stays open when nobody asks whether the setting is there: without it, a request
   without a key passes. But one other function with `if (!process.env.HOOK_SECRET) return 'no key'`, such as a page that shows the state, is enough to clear it (`is_asked_for` looks through all files).
   The page says such a key "has to be asked for first", which isn't quite so yet.
   *Repair:* the question counts at the top of a file, where the start of the app fails, or on the way to the comparison in the same function.
2. **A secret that stands in a YAML file.** `HOOK_SECRET: dev-key`, `- HOOK_SECRET=dev-key` and `HOOK_SECRET: ${HOOK_SECRET:-dev}` in a compose file count as unknown to others. The page says
   that a word "in the file with the settings" is seen. That holds for quoted ones in code only. *Repair:* take a value without quotes and `:-` and `-` inside `${...}` too. A bare `${HOOK_SECRET}` has no default and may count.

## Later

- `{ hookSecret: process.env.HOOK_SECRET, ...local }` counts although `local` can hold `hookSecret: 'dev'`. *Repair:* a spread behind the field makes it unknown.
- A secret that another function sends to the browser (`res.json({ key: process.env.HOOK_SECRET })`) still counts as one. The page could name it under "What still gets through".

## Good answers

- Still settle: Slack, Stripe with and without `!`, a secret out of a `config` object, a key that is asked for first, a set and a pattern with `/i`.
- **Two everyday ones stay open** (proven): `if (KINDS.indexOf(path) === -1) return` and a function of the app that throws for a wrong signature, `if (own !== sign) throw ...`, called by itself.
  The second one settled in round 4. That hides nothing, it only costs answers.
- A key in a header is refused as "nothing that compares a signature or a key" when neither name says "secret" or "signature", as in `req.headers['x-key'] !== process.env.HOOK_KEY`.
  That is harmless too, but the sentence is wrong for the reader.

## The page

- My two additions on the known problems are in. The limits "a weak or known secret" and the pattern with dots are named.
- The list of what stays open lacks a comma: "a typed dictionary of Python a constant whose definition".

## For the owner

- Nothing new. When the step is switched on is still your decision, after two measured runs.

## What ran and what didn't

- Ran: the tests of the step, my old cases of rounds 1 to 4 except those on the wording of the second reader, which this round doesn't touch, and the 48 new ones.
- Not run: the whole test suite and a run with a real model.
