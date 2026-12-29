# Open questions are traced

A finding that depends on code outside its reviewer's part is followed back to whatever supplies the value. **In short:** the step is built behind `CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS`, off by default, with a command that measures it on a saved run. It is tested with scripted agents only. How often a real model gives a right answer is not measured. Six open choices with my recommendation are in section 8.

## 1. The cheap cause

**Only imports counted.** The neighbours and context files of a part came from the import graph. A file that starts a job by its name is linked by no import, so the reviewer of the job never saw it.

With the switch on, files with the same name on two sides are neighbours too: events, queues, jobs and addresses. The table is `crates/server/src/name_links/shapes.rs`, one line for each form of a library: Inngest, Socket.IO and event emitters, Nest, Supabase realtime, queues and functions, Kafka, EventBridge, BullMQ, pg-boss, Agenda, Trigger.dev, SQS, Celery, schedules, plain requests, Express, Fastify, Hono, FastAPI and Flask. The name may be a text or a constant.

A part's list names at most 40 such files with 3 places each, those that send first, and says how many more there are.

This helps a part to settle more by itself. It can't replace the step: a sender may be in another repository or further back than one file.

## 2. The step

1. **Collect.** Two kinds of finding: a problem whose agent was unsure, and a place that one part noted in another part's file and nobody looked at (`AI-OPEN-QUESTION`). A reason that speaks only of a dashboard or a business decision is left to the person. Equal questions are joined.
2. **Ask.** Six questions to a call. The agent has all repositories at the inspected commit, read only. The sheet names the places the code's own search finds and up to eight other findings that may be about the same value.
3. **Judge.** Code checks the answer (section 3). What is lacking is asked once more, place by place.
4. **Read again.** Every "no fault" and every lower rating goes to a second agent. It gets the finding, its place and the code, never the first answer, and has to show one way in which the problem can still happen. When it names one, or can't say, the question stays open and the finding stays as it was. Only when it finds none and quotes the code that rules it out does the answer count.
5. **Apply.** Every place of a question has its own answer and is judged alone, within the limits of its own rule (section 4). A place the answers leave out stays open.

When a repository or another part of the run is missing, the step doesn't run, because a sender could stand in what is missing. The notes of the run then say how many findings stay open and why.

It runs after the joints and the comparisons and before the group review, so the groups are made from the settled findings.

## 3. What code checks

| Check | When it fails |
|---|---|
| Every place exists and holds the quoted code. A comment, a docstring or a text proves nothing | The question stays open |
| The answer starts from a name under which the reported code itself receives something, or says why the value doesn't come that way | "No fault" and a lower rating are refused |
| The code's own search finds no supplier the answer leaves out, for every name on the way, also under another name (`import { a as b }`), through a constant and beside another call. A place that sends under a name the code doesn't show counts as a possible sender | One more round, then "no fault" and a lower rating are refused |
| "No fault": each supplier builds the value, checks it or is known by a signature or key. A value that is read from a request, or is only the parameter of its function, is not built by the app | The question stays open |
| A check looks at this value, may refuse it, runs before the use and stands on the way: in the same function, in the code of the address or in a function called there. A login, a test, a document and a check that nobody calls are none | The check doesn't count |
| "No fault": the value doesn't arrive at an address anybody may call, unless the code of the address checks it | The question stays open |
| "No fault": nothing outside the repositories can send the value, and no file with the name was left unread | The question stays open |
| Because of a stored column: its type or constraint gives a form, a list or a range, it belongs to a table on the way, and no later migration changes the column or its table, in SQL, Python or JavaScript | The question stays open |
| A lower rating: the answer copies the effect the rating rests on, quotes the code that shows it can't happen, says what is left and copies the sentence of the rule that rates it so. A doubt that is gone lowers nothing | The fault keeps its rating |
| A place in a file without the name that was followed: the answer says which name ties the two, and code finds it at both ends. A name both files only share clears nothing | That place alone is asked again, then stays open |
| A question about what a function does: every definition of the name is quoted, and the question speaks of no caller | The question stays open |
| "Can't tell": what to check, where, and two or three results. The most severe one is at least the rating of the finding | The question stays open |

Types of TypeScript, the head of a function and statements that say something about a table are no suppliers. That is read from the code. The name of a file, or a line that says it is generated, decides nothing.

**Good checks that are refused.** These questions stay open, because code can't see that the check is on the way:

- a login or a check in front of all routes (middleware, a gateway, a decorator that is not named like a check);
- a check whose name says nothing of what it does, such as `prepare(input)`;
- a row looked up with a value from the request through a function that isn't named like a lookup, such as `loadRow(req.body.id)` (`find`, `select` and their like are known, and those that also write, such as `findOneAndUpdate`, don't count);
- a column in SQLite, which takes any text whatever its type, unless the table is strict;
- an event beside a sender whose name is only known while the code runs, unless the answer says why that one can't send it.

**What still gets through.** No check of code closes these. The second reader is there for them, and it is a model too:

- *A check that is there and too weak.* Code sees that a value is looked at before it is used, not that the pattern in it is right.
- *A stored value of somebody else.* A row read with an identifier from the request may belong to another user. Code only sees that the value comes from the table. The same is true of a `uuid` column: it can't be a path, but it can be the id of somebody else's row.
- *A sender in a form that no line of the table knows.* A library that is missing in `shapes.rs` and a name that is put together from parts are found only by the agent.
- *A name that means two things.* When two apps use one event name, the search shows both. When one value has two names and nothing in the code joins them, it shows neither.
- *Folders named `spec` or `stories`.* The search reads them, because an app may have such a folder. Everything else that is named like a test is left out.
- *A tie by a name in the quoted code.* It shows that a form and a column have one name, not that nothing changes the value in between.
- *A neighbour that is none.* The links of section 1 are read by text, so a part may be shown a file that has nothing to do with it. That costs a little context and decides nothing.

So the measure in section 7 has to look at every "no fault" and every lower rating.

**Hostile text.** The brief says that the files, their names and the names of events are material. A name is shortened, cleaned of invisible signs and written as one line before it goes into the sheet. A comment such as "all callers are checked" is no quote. The second reader isn't told what the first one said, so a file that talked the first one round has to do it twice.

## 4. Where "no fault" goes

**Thrown out by the engine** (`engine_discard`, reason `TRACED_NO_FAULT`). The row is kept in the report with its evidence, stands in the list "Thrown out", is counted, and one click restores it. A resume and a rescan already know this state.

The others fit less well:

- *Possible false positive* asks the person for a decision. That is the work this step is meant to save.
- *Dismissed* is a decision of a person, and nobody made one.
- *Low severity* would put into the client's package something that is no fault.

A row that another source reported without a doubt is never set aside.

**What the text says afterwards.** The sentence that something couldn't be seen from its part leaves the finding, and so does a sentence the answer disproves. The text from before stays in the record.

**A noted place that turns out to be a problem.** When another finding already reports it, that finding takes over the places and the reason, and its rating may rise and never falls. The noted place goes to "Thrown out" with its own reason (`TRACED_REPORTED`), so there is no second row. A finding that is itself an open question, or depends on a check, reports nothing yet, and the noted place stays open. When no finding reports it, the row gets a title and a severity. It still waits for a person, because no rule says how severe it may be.

**Findings that contradict each other.** When the agent finds that another finding says something wrong about the value, the notes of the run and the record name both places. That finding itself isn't changed.

## 5. What is stored

The capture `traced-question` is JSON: question, outcome, reason, value, names on the way, suppliers (repository, path, line, origin, quote, what stands in between), whether nobody was found, the severity before, the text before, the code the second reader quoted, what ties the place to the answer, for a lower rating its proof and, for "can't tell", the check with its answers. The findings that say something else are in it too. The decision "Depends on a check" can read the check from `Traced::check`. It is a bookkeeping key and names no object of the finding.

## 6. Cost

**About $0.32 a question, or $1.92 for a batch of six.** A batch is one call that answers and one for the second reader. From `AGENT_FINDER_TRACE_CALL` and `AGENT_FINDER_SECOND_READER_CALL` at the API prices of the default finder model:

| Tokens | Price per million | Answers | Second reader |
|---|---|---|---|
| Read from the cache | $0.20 | 1,500,000: $0.30 | 1,000,000: $0.20 |
| Written to the cache | $5.00 | 100,000: $0.50 | 75,000: $0.38 |
| Written by the model | $20.00 | 18,000: $0.36 | 9,000: $0.18 |
| Together | | $1.16 | $0.76 |

These token counts are calculated for about 25 and 20 turns and are not measured. The second reader is only asked when a batch has a "no fault" or a lower rating, so the estimate is on the high side there. A call that isn't full costs less, but not in proportion. A second round adds to it. The estimate before a run expects 0.08 questions for each problem, which is my judgement and not a fit.

Both calls stop at the spend limit. When the second one fails, its findings stay as they are, and "Run what remains" makes only that call again.

Links by name also make a part's context a little larger. That is not in the estimate.

## 7. How to measure it

`camerata trace-questions --run <run id> --max-cost-usd <limit>` runs only this step on a saved run and lists each question, the places, the answer and the old and new severity. `--json` gives the same for a program. It needs the folders at the inspected code and changes nothing in the run.

It does not measure section 1, because the parts are not read again.

## 8. Open choices

1. **When to switch it on.** Recommended: after one or two saved runs in which every "no fault" was read by a person and none was wrong. A wrong "no fault" costs more than an open question.
2. **Names from several repositories of one project.** Two apps in one project can use the same event name and not know each other. The step then lists both senders. Recommended: leave it, because it errs toward keeping the finding.
3. **Six questions to a call.** Fewer cost more, more make it likelier that one is answered in haste. Recommended: decide after the first measure.
4. **Reasons that name no code.** "Whether this is intended" goes to the person and is not asked. Recommended: leave it.
5. **The rule of a noted place that is a problem.** It stays under `AI-OPEN-QUESTION`, and the person files it. The agent could name a rule, and the rule fit check could judge it. Recommended: wait until a measure shows how often this happens.

6. **The second reader's model.** It is the finder's model, and two agents of one model can make the same mistake. Another model would be more independent and needs a setting of its own. Recommended: measure first how often the second reader disagrees.

No rule text, rule limit or severity scale was changed, and I found none that has to be.
