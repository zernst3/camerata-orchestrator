Cloud review (trace open questions, round 4)
Head: 37bb7253671262a641558461423e3c130be29a8f
VERDICT: APPROVE

# Trace open questions 4

**All five points of round 3 are repaired, and so are most of the causes behind them.** I found no way to "no fault" or a lower rating without the second reader, and an
unclear second reader lowers nothing any more.

**The code alone still believes some bad answers, and that list never gets quite empty.** 14 of 73 new forms pass it and reach the second reader, for five
causes and a rare one. I approve all the same, for three reasons: the step is off, the page doesn't let it be switched on before a measurement that now shows a
wrongly cleared problem directly, and the bad answers that pass get fewer each round: 70 of 93, 32 of 81, now 14 of 73. **The five causes below should be closed before that measurement**, because it costs a paid run.

I ran 6b6a7f924. The marker commit after it changes one sentence of a brief and the documents, both read. All code is made up and all answers are scripted. No paid call
was made, so I can't say how often a real second reader would catch the 14.

## The five points of round 3

| Point | Now |
| --- | --- |
| 1. An unclear second reader lowers a rating | Repaired. "unsure", "can't tell", "very high" and "high/critical" keep the rating, in every turn |
| 2. A sentence with the harm disappears | Repaired in all five forms. One smaller way is left, see "Later" |
| 3. Values counted as the app's by their name | Repaired in all forms I had reported, and in 22 of 23 new ones |
| 4. Checks that refuse nothing | Repaired, also "answers without a return", `next(...)`, `reject(...)` and a caught error |
| 5. Signatures | Repaired in the forms I had reported: no secret, a test system, an error, a value beside the body. New forms see below |

**The old cases.** Of my old answers that hide something, 4 pass the code: two limits of a stored column that forbid nothing, a stored path that the user wrote and a check
whose code isn't found. The page names the first three kinds under "What still gets through". Of the old right answers a few more stay open than before. The page names them too.

**Good answers.** 17 of 20 new ones settle. The three that don't are harmless: `if (!read.success || busy) return`, a list of the app that a request picks from and a `sql`
whose origin the file doesn't show.

## Before the measurement

All of these are proven: the code clears them and only the second reader is left.

1. **A signature that everybody can make.** `createHmac('sha256', process.env.HOOK_SECRET || '')` counts, also with `?? 'dev'` and with `''` alone. When the setting is missing, anybody
   makes a good signature. This one is common in real code and comes first. *Repair:* a secret with another source beside it, or with a text as its value, is none.
2. **A comparison that proves nothing.** The own signature compared with itself, one made over a fixed text or over nothing, and two sent values when one of them is called `hmac`. *Repair:* one side
   has to be made over the message with the secret, the other has to be what was sent. A name alone is no secret.
3. **A pattern that is too wide.** `/^[\w.\/-]+$/` lets `../` through, `/^a|b$/` holds only one end for each half, and with `/m` one good line is enough. The page names the first
   kind. The other two are errors in reading the pattern. *Repair:* refuse `|` outside brackets and the sign `m`.
4. **Another value than the one that is checked.** `KINDS.includes(path.slice(0, 1))` clears the whole path, and `passthrough()` lets a field through that the schema doesn't
   know. *Repair:* a check of a part clears only that part. A field that isn't in the schema is an open end.
5. **A text in place of a list.** `'a,b'.includes(path)` is true for every piece of the text, also for an empty one. *Repair:* only a list counts.

And one rare one: `process.env.FILE_PATH = req.body.path` in the same function still counts as a setting.

The page could name "a signature with a known secret" under "What still gets through" until then.

## Later

- **A second harm in the same sentence can still go** (proven), when a rating falls and both readers agree. "The job leaves its own folder, **then the invoices of every customer can be read by anybody**"
  disappears as a whole. The same with "for", "when", "with" and "where". The second reader has read the whole sentence and rated the worst of it, and the text from before stays in the record.
  So nothing is rated too low by this, only the text says less. *Repair:* let those words pass only at the beginning of the sentence, before the effect.

## The page on measuring

**Yes, now its numbers would show it if a real problem were cleared.** The run with at least ten known problems says it directly, and one that is cleared is a reason not to
switch the step on. My four additions of round 3 are in. I ran all commands on two small results of my own: a row that is cleared in one pass and a fault in the other shows up in both lists.

- Take known problems whose cause lies in different places: a signature, a schema, a list, a stored value. Ten of one kind say little about the others.
- With ten known problems and none cleared, up to about one in four could still be lost. The page says the same about 30 rows. That sentence belongs here too.

## For the owner

- When the step is switched on is your decision. The page recommends it only after two measured runs, and I agree.

## What ran and what didn't

- Ran: the tests of the step, all pass. Then my old cases of rounds 1 to 3 and 104 new ones, of which 9 are about the text.
- Not run: the whole test suite and a run with a real model.
