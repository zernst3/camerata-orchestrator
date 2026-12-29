Cloud review (trace open questions, round 3)
Head: b9bd0c89b53142fb5c7230fba1b47a712e768073
VERDICT: CHANGES

# Trace open questions 3

**This is the big step.** Of my 93 old answers that hide something, 70 came past the code in round 2. Now it is **2**. Of 44 right answers, 41
settle, and of 18 new ones 16. The turn from a list of bad forms to a list of known good ends works.

**No tested way to "no fault" or a lower rating goes around the second reader.** It is also harder to misread: a way it named once counts, in any
turn, in any file and also in broken JSON.

**Five small things are left.** Two concern what happens without a clear word of the second reader (1 and 2), three are places where the code still takes
something unknown for good (3 to 5). Of 81 new forms, 32 pass the code there and reach the second reader. They belong to a few causes, so the list gets short quickly.

The probes ran on a06613aa4. The marker commit after it changes the two briefs, the documents and one expression with the same meaning, all read. I also read
adf1a6b45, the page on measuring. All code is made up and all answers are scripted. No paid call was made, so I can't say how often a real second reader would
catch the 32.

## My ten points of round 2

| Point | Now |
| --- | --- |
| 1. A noted place is thrown out without the second reader | Repaired. It is asked whether both are the same problem |
| 2. A finding loses its text | `outdated` is gone. One way is left, see 2 |
| 3. Contradiction and empty agreement | Repaired for "no fault". For a lower rating see 1 |
| 4. The wrong question for a lower rating | Repaired. It rates what is left, and the higher of both ratings counts |
| 5. `asks: code` skips the checks | Repaired |
| 6. One answer clears a place it says nothing about | Repaired. In all four cases only the right place is cleared |
| 7. Checks | The old forms are repaired, see 4 and 5 for new ones |
| 8. Values "from the app" | The old forms are repaired, see 3 for new ones |
| 9. Senders and writers not seen | Repaired |
| 10. Columns | Repaired except for `check (order_number ~ '.')` and `check (order_number > 0::text)`. Both are rare, so later |

## What to change

### 1. An unclear second reader still lowers a rating

A finding is rated high, the first answer says low. The rating falls to low in each of these cases:

| The second reader writes | Now |
| --- | --- |
| `"answer": "unsure"` or `"can't tell"`, with `severity: low` | Low |
| First `"severity": "high/critical"`, asked again `"low"` | Low |
| First `"severity": "high (without a login)"`, asked again `"low"` | Low |

*Why:* for this question `verdict` in `second_says.rs` knows only the word `cannot_tell` as a doubt, and a severity that `rank` can't read is left out when the
highest one is looked for. The head of the file promises the opposite: an objection that can't be read counts against an answer.

*Repair:* only the word `worst` confirms, as only `cannot_happen` does for the other question. An entry of any turn whose `severity` is neither one of the
four words nor `none` keeps the rating.

### 2. A finding still loses the sentence with the harm, and nobody is asked

When the answer is `fault`, `without_the_doubt` in `wording.rs` drops a sentence that speaks of the doubt. It keeps only what stands **before** the first ", and",
", but", ", so" or ";", and only when that part is free of the doubt. These sentences go as a whole:

- "Who sends the event is not settled, **and anybody who is signed in can remove the contracts of every customer.**"
- "Because the senders are outside this part, **anybody can remove the contracts of every customer.**"
- "The senders are not in this part, **but the bucket also holds the contracts of every customer, and a removed one can't be brought back.**"
- "The removal is not visible from the log, **so nobody notices that contracts are gone.**" (this one is no doubt at all)

The rating stays, but the client reads only the headline and where the value comes from. The old text is in the record.

*Repair:* drop a sentence only when it is the question itself, word for word, or when no part of it is free of the doubt. In every other case keep the whole
sentence. A doubt too many costs nothing, because the new sentence stands behind it.

### 3. Some values count as the app's because of a name or a sign

17 forms pass. The first one is everyday code:

| Code | What the code takes it for |
| --- | --- |
| `const { path = 'a.txt' } = req.body;`, also with `''`, from a query, beside other fields and in a list | The default value `'a.txt'` |
| `saveSettings(settings)` with `settings.path`, `fetch(request, env)` with `env.path`, a prop `settings` | A setting of the app, although it is a parameter |
| `connection.get('path')`, `formCollection.get('path')`, `searchCollection.get('path')` with `new URLSearchParams(req.url)` before it | A row of a store |
| `pool.query(INSERT_FILE, [req.body.path])` with `returning path`, also `ADD_FILE` | A row of a store, because the name is in capitals |
| `select t.path from jsonb_to_recordset($1) as t(path text)` | The same |
| `STATE.path` from another file that a request fills with `STATE.path = req.body.path` | A constant |

*Repair:*

- **Default value:** `given` in `made.rs` takes the `=` inside `{ ... }` or `[ ... ]` for the one that gives the value. The one behind the closing bracket counts, and the default is a second source beside it.
- **Settings:** `settings` and `env` count only when they are no parameter and are brought in or built in this file. `process.env` and its like stay.
- **Stores:** the name alone isn't enough. When the file shows what the object is given, that has to be a store too. For `get` and `filter` alone, take off
  `connection` and `collection`: a socket and a form have them as well.
- **SQL in a constant:** read the text of the constant. When it isn't found or writes, the value is open. Behind `from` there has to be the name of a table and no call.
- **Constants from another file:** a field that is set anywhere counts as moved, as it does for the whole constant.

### 4. A result that says nothing counts as a refusal

| Code | Why it refuses nothing |
| --- | --- |
| `if (!bodySchema.safeParse(req.body)) return;` | `safeParse` always gives an object, so the `if` never holds |
| `const read = bodySchema.safeParse(req.body); if (!read) return;`, also with `throw` | The same |
| `if (!isOwnPath(req.body.path)) next(new Error('no'));` without `return` | The function goes on |

*Repair:* behind `safeParse` and `safeParseAsync` only `.success` or `.error` counts. In `leaves` in `conditions.rs` a `next` counts only as a word of a loop, so without a bracket behind it.
`return next(...)` is found by its `return` already.

### 5. A signature counts although it lets others pass or says nothing about the value

| Code | |
| --- | --- |
| `if (!process.env.SECRET) return true;` before the comparison | Without the setting everything passes |
| `if (process.env.NODE_ENV !== 'production') return true;` | A test system takes everything |
| `if (!sign) return true;` | Whoever leaves the signature out passes |
| `try { return timingSafeEqual(...) } catch { return true; }` | A signature of the wrong length throws and passes |
| The signature is over the body, and `req.query.path` or `req.headers.path` is sent | The value was never signed |

*Why:* `mentions` in `helpers.rs` asks only whether the value stands in some `return`. And for a signature `counts` in `proof.rs` never compares what was signed with what is sent.

*Repair:* a signature function may have no `return true` outside of a branch that holds only when the comparison was good. That needs only what `decides` does already for checks. And the
value has to come from the body that was compared or from what the signature call gives back.

## The page on measuring

**Would its numbers show a real problem that was cleared? The counts alone wouldn't, the list would.** A wrongly cleared problem stands in the counts as `no_fault`, like a right one.
It shows only when a person opens the code of every row of the list. The page asks for exactly that, and also to judge before reading the reason. That is right. I ran all
its commands on a made up result: they work and list cleared, joined and lowered rows. The sentence "with 30 rows read and none wrong, up to one in ten may still be wrong" is right too.

Four additions, all for later:

- **Read both passes.** The commands name only `first.json`. A row that is cleared only in `second.json` is on no list. Run the list on both and read what stands in either.
- **"Cleared in one pass and a fault in the other" has no command.** Compare the two by repository, path, line and rule. A rule can have two rows on one line, so add the question to the key.
- **"More than one in ten of the faults rated higher is wrong" has no list.** Add the rows whose rating rose.
- **A run with known problems.** The two runs only show errors a person notices. Put some confirmed real problems with an open question into one of them. None of these may be cleared. That is
  the only number that says directly how often a real problem would be lost.

## Later

- Schemas: `z.object({ path: z.uuid() }).merge(base)` and `.extend({ path: z.string() })` count with the first `path`, although the last one holds.
- `/^[^;]*$/` counts as a pattern for the whole value. It only forbids one sign.
- `const { redirect } = res;` and then `redirect('/')` counts as leaving the function. In Express it doesn't.
- "Probably cannot happen, but I can't tell for sure" as the reason of a `cannot_happen` counts as agreement. The brief says what to do in doubt, so I would leave it.
- **Right answers that stay open:** a constant chosen by a request (`req.body.big ? 'big.pdf' : 'small.pdf'`), a list of the app (`PATHS[req.body.kind]`), a Python typed dictionary, a helper in Go
  (`func removeFile(path string) error`) and a call in PHP (`$files->removeFile($main)`). The last two settled in round 2. Nothing is lost by it. The first form is common, so I would teach the code that one first.

## For the owner

- **A row that is found with an id of the request.** I agree with leaving it, as point 7 of the design page recommends. A row whose path the same user wrote a moment before passes in the same way.
  The second reader is told to look at what users stored.
- **How strict it is now.** Fewer questions will settle than in the first version. I would keep it so: an open question costs a look, a wrong "no fault" costs the finding.

## A fourth round

It is worth it and can be small: 1 to 5 only. I have kept the forms and can run them again in a few minutes.
