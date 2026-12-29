Cloud review (trace open questions, a look ahead at round 5)
Head: 8a4faf29d513b3ccfeecbcd03cb5994cb31c9296
No verdict yet: the marker for round 5 isn't there. This says what I found on the latest commit, so that it can still go into the same round.

# Trace open questions 5, a look ahead

**The five causes of round 4 and the rare one are closed.** All 14 forms that passed in round 4 stay open now. So do my older cases, except two that the page names as limits. A sentence with a second harm behind the
disproved one stays in the text. All 140 tests of the step pass.

I wrote 48 more cases, 33 of them bad answers. 6 of the 33 pass the code and have only the second reader left. They have three causes, and I would close the first two in this round.

## Better in this round

All are proven with made up code and scripted answers.

1. **A key that is asked for somewhere else.** `if (req.headers.key !== process.env.HOOK_SECRET) return` rightly stays open when nobody asks whether the setting is there: without it, a request
   without a key passes. But one other function with `if (!process.env.HOOK_SECRET) return 'no key'`, such as a page that shows the state, is enough to clear it (`is_asked_for` looks through all files).
   *Repair:* the question counts at the top of a file, where the start of the app fails, or on the way to the comparison in the same function.
2. **A secret that stands in a YAML file.** `HOOK_SECRET: dev-key`, `- HOOK_SECRET=dev-key` and `HOOK_SECRET: ${HOOK_SECRET:-dev}` in a compose file count as unknown to others. The message of the commit says
   that a word in the file with the settings is seen. That holds for quoted ones in code only. *Repair:* take a value without quotes and `:-` and `-` inside `${...}` too. A bare `${HOOK_SECRET}` has no default and may count.

## Later

- `{ hookSecret: process.env.HOOK_SECRET, ...local }` counts although `local` can hold `hookSecret: 'dev'`. *Repair:* a spread behind the field makes it unknown.
- A secret that another function sends to the browser (`res.json({ key: process.env.HOOK_SECRET })`) still counts as one. The page could name it under "What still gets through".

## Good answers

- Still settle: Slack, Stripe with and without `!`, a secret out of a `config` object, a key that is asked for first, a set and a pattern with `/i`.
- **Two everyday ones stay open** (proven): `if (KINDS.indexOf(path) === -1) return` and a function of the app that throws for a wrong signature, `if (own !== sign) throw ...`, called by itself.
  The second one settled in round 4. That hides nothing, it only costs answers.
- A key in a header is refused as "nothing that compares a signature or a key" when neither name says "secret" or "signature", as in `req.headers['x-key'] !== process.env.HOOK_KEY`.
  That is harmless too, but the sentence is wrong for the reader.
