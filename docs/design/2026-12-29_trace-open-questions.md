# Open questions are traced

A finding that depends on code outside its reviewer's part is followed back to whatever supplies the value. **In short:** the step is built behind `CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS`, off by default, with a command that measures it on a saved run. It is tested with scripted agents only. How often a real model gives a right answer is not measured. Seven open choices with my recommendation are in section 8.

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

**Only what the code can follow to a known good end clears a finding.** It keeps no list of bad forms. What it doesn't know leaves the question open: that costs a person a minute, and a wrong "no fault" costs the finding. A rating that goes up and "can't tell" need none of this strictness.

| Check | When it fails |
|---|---|
| Every place exists and holds the quoted code. A comment, a docstring or a text proves nothing | The question stays open |
| The answer starts from a name under which the reported code itself receives something, or says why the value doesn't come that way | "No fault" and a lower rating are refused |
| The code's own search finds no supplier the answer leaves out, for every name on the way, also under another name (`import { a as b }`), through a constant and beside another call, two on one line each by itself. A sender or a writer that can't be read for certain is a possible one: a client under another name, a name the code doesn't show, a function handed on as a value, a row that is changed and saved, a function of the database | One more round, then "no fault" and a lower rating are refused |
| "No fault": each supplier builds the value, checks it or is known by a signature or key. The app builds a value when every way back ends at a text, a number, a constant, a setting, an id made up on the spot or a row of a store, and nothing changes it on the way. A name proves nothing: a default is one source beside the real one, a setting has to be brought in by the file, a constant is followed to where it gets its value, and a statement of SQL has to read a table. A parameter, an import, `this`, a text with values in it outside JavaScript and what an unknown call gives back are open ends | The question stays open |
| A check looks at this value, stands before the use, and a refusal leaves the function: with a `return` or an error that nobody catches. Its code has to be found, or it is one of a package that is known: a function has to say yes only to a right value, and a schema has to keep this very field to an id, a number, a list or a pattern for the whole of it. The type, the length, whether something is there, a search for something bad and the bare result of `safeParse`, which is always there, are no checks. It has to look at all of the value: `KINDS.includes(path.slice(0, 1))` clears nothing, and neither does a check of another field. A list has to be one, since a text says yes to every piece of itself. A pattern has to hold the whole value, on every line and in every half, and may not let dots and slashes through together. Every field that goes on has to be named in the schema | The check doesn't count |
| Both sides of a signature are followed: one is made with a secret of the app over what was sent, and the other is what was sent. A secret with a word beside it (`process.env.SECRET \|\| 'dev'`), here, in the file with the settings or in a file of the deployment (compose, Kubernetes, Dockerfile, `.env`, a script), is one that everybody knows. The function says yes only behind a good comparison: not without a secret, not on a test system and not after an error. A key compared with `===` has to be asked for first, because nothing equals nothing: on the way to the comparison in the same function, or at the top of a file that the comparing one brings in when it is loaded, by a condition or by a schema that throws there. In TypeScript an import counts only when it is for its effect or its name is used as `env.a` or `env()`, because the compiler drops one that is only a type. A schema has to ask for a length too, because an empty setting equals an empty key. A question in another function, in a script or in another app of the repository doesn't count. It says something about the body it was made over and nothing about a query or a header beside it. A shared key covers the whole request. A login or a token, and a key that every browser gets to see, are none | The check doesn't count |
| "No fault": the value doesn't arrive at an address anybody may call, unless the code of the address checks it. A function behind `'use server'` is an address | The question stays open |
| "No fault": nothing outside the repositories can send the value, and no file with the name was left unread | The question stays open |
| Because of a stored column: its type or constraint gives a form, a list or a range, it belongs to a table on the way, and no later statement about this column or its table is left unread, in any language. A default, a cast and a reference say nothing about the type | The question stays open |
| A lower rating: the answer copies the effect the rating rests on, quotes the code that shows it can't happen, says what is left and copies the sentence of the rule that rates it so. A doubt that is gone lowers nothing. The second reader has to say `worst` with one of the four severities or `none`, in every turn: "unsure" or "high, without a login" keeps the rating | The fault keeps its rating |
| Each place of a question is followed by itself: the value at its line comes in under a name of this answer. A name that two places share ties them for a rating that goes up or "can't tell", and never clears one | That place alone is asked again, then stays open |
| A question about what a function does: every definition of the name is quoted, the question speaks of no caller, and nothing on the reported line comes from a parameter, a request or an event | The question stays open |
| "Can't tell": what to check, where, and two or three results. The most severe one is at least the rating of the finding | The question stays open |

Types of TypeScript, the head of a function and statements that say something about a table are no suppliers. That is read from the code. The name of a file, or a line that says it is generated, decides nothing.

**Good answers that stay open.** `tests/good.rs` and `tests/good/` hold 108 right answers in the forms everyday code has. 100 settle. The other eight are listed there with the reason:

- a value inside a text of Python, Ruby or another language that puts values into texts;
- a value that a helper of the repositories makes, such as `folderOf(id)`: the code doesn't go into the helper;
- the input of a procedure that is checked where the procedure is declared, under another name;
- something out of a session, such as the id of who is signed in;
- a hash;
- a shared key that is compared with `!==` when no code on the way asks whether the setting is there (a start file that the comparing one doesn't bring in is no such code, because it may belong to a script or another app): without the setting and without a key in the request both sides are nothing, and the request passes;
- a function of a package that throws and that isn't on the short list.

These stay open too, because code can't see that the check is on the way: a login or a check in front of all routes (middleware, a gateway, a decorator), a check whose name says nothing of what it does, a schema or a constant list in a form that isn't read, a check in the `else` of an `if` or inside `a ? b : c`, a `size > 5` and a column in SQLite, which takes any text unless the table is strict. So do a helper of Go that gives back an error (`func removeFile(path string) error`), a call of PHP (`$files->removeFile($main)`), a list of the app that a request picks from (`PATHS[req.body.kind]`), a typed dictionary of Python, a field of a schema whose first dot stands in the next line (`HOOK_SECRET: z` and then `.string()`), a constant whose definition is in no repository of the project, a secret of one customer that comes from the database, a check on a host that is cut out of an address (`new URL(link).hostname`), a pattern with dots in a class beside slashes, and a setting of an own `env` object that no code shows.

**Answers that must never settle** are in `tests/hidden/`, more than 800, one line for each: the forms that nine reviews found or described, and more that were made up afterwards to find what they had missed. All of them are made up, so they say nothing about how often a real answer is wrong. Each review still found new forms that the code alone believed: 14 of 73 in the fourth, 6 of 33 in the fifth, 1 of 24 in the sixth, 21 of 27 with three causes in the seventh, 5 of 29 in the eighth and 1 of 15 in the ninth. Their causes are closed but for the last one, which is named below, together with the other forms of the same kind that were tried, and a new look may find more. The sixth review says that the step can be measured now, and that more made up forms would tell less than a first measured run.

**What still gets through.** No check of code closes these. The second reader is there for them, and it is a model too:

- *A check that is there and too weak.* Code sees that a pattern holds the whole value or that a path begins with a known folder, not that this is enough. `startsWith(ROOT)` lets `ROOT/../x` through, and `/^[\w.]+$/` lets `..` through.
- *A secret that is weak or known.* Code sees that the secret comes from a setting and has no word beside it. What somebody typed into that setting, or whether it was ever published, it doesn't see. A setting that is there and empty counts as a secret for a signature (`createHmac('sha256', process.env.S)`) and behind a read that only throws for a missing one (`os.environ['S']`). Neither does the code look for another function that sends the secret to the browser. `if (!(!process.env.S)) throw ...` counts as a question for a missing setting although it is the opposite. A word in a file that is named like an example, a sample or a test, or that stands under `.github`, isn't held against the secret, because it is meant for no running app.
- *A stored value of somebody else.* A row read with an identifier from the request may belong to another user. Code only sees that the value comes from the table. The same is true of a `uuid` column: it can't be a path, but it can be the id of somebody else's row.
- *A sender in a form that no line of the table knows.* A library that is missing in `shapes.rs` and a name that is put together from parts are found only by the agent.
- *A name that means two things.* When two apps use one event name, the search shows both. When one value has two names and nothing in the code joins them, it shows neither.
- *Folders named `spec` or `stories`.* The search reads them, because an app may have such a folder. Everything else that is named like a test is left out.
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

**What the text says afterwards.** A sentence that only says that something couldn't be seen from its part leaves the finding. So does a sentence that says only the effect both readers ruled out. A sentence with anything else in it stays as a whole, because the harm may stand in any half of it. The text from before stays in the record.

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

`camerata trace-questions --run <run id> --max-cost-usd <limit>` runs only this step on a saved run and lists each question, the places, the answer and the old and new severity. Without the limit it prints the number of questions and the estimate, and asks nothing. It needs the folders at the inspected code and changes nothing in the run. It does not measure section 1, because the parts are not read again.

**The runs.** At least two finished runs of different repositories, so that one style of code doesn't decide it. Trace each of them twice, because a model doesn't answer the same way every time:

```bash
camerata trace-questions --run <run id> --max-cost-usd <limit> --json > first.json
```

```bash
camerata trace-questions --run <run id> --max-cost-usd <limit> --json > second.json
```

**A run with known problems.** Put some confirmed real problems that carry an open question into one of the runs, at least ten. None of them may be cleared, joined to another finding or rated lower. This is the only number that says directly how often a real problem would be lost. A person who reads the lists doesn't know which rows these are. Take problems whose cause lies in different places: a signature, a schema, a list, a stored value. Ten of one kind say little about the others. And with ten of them and none cleared, up to about one in four could still be lost, so ten is the least and more are better.

**The list to read.** Every row that was cleared, joined to another finding, rated lower or rated higher, in either pass. A person opens the code of each and writes down right or wrong, before looking at the reason the step gives:

```bash
jq -r '
  def rank: {"critical":4,"high":3,"medium":2,"low":1}[ascii_downcase] // 0;
  .questions[].rows[] | select(.left == null)
  | if .same_as then "joined" elif .now == null then "cleared"
    elif (.now|rank) < (.before|rank) then "lower"
    elif (.now|rank) > (.before|rank) then "higher" else empty end
    + "\t\(.repo) \(.path):\(.line)\t\(.rule)\t\(.before) -> \(.now // .same_as // "no problem")"
' first.json second.json | sort | uniq -c
```

A row with a 1 in front has this result in one pass only.

**What the two passes say differently.** Every row whose result isn't the same in both, with both results. A rule can have two rows in one line, so the question belongs to the key:

```bash
jq -rs '
  def result: if .left then "open" elif .same_as then "joined"
    elif .now == null then "cleared" else "\(.traced.outcome // "settled") \(.now)" end;
  [to_entries[] | .key as $pass | .value.questions[] | .question as $q | .rows[]
    | {pass: $pass, result: result,
       key: "\(.repo) \(.path):\(.line)\t\(.rule)\t\($q)"}]
  | group_by(.key)[]
  | [([.[] | select(.pass == 0) | .result] | sort | join(", ")),
     ([.[] | select(.pass == 1) | .result] | sort | join(", ")), .[0].key]
  | select(.[0] != .[1]) | join("\t")
' first.json second.json
```

**The numbers**, for each pass. One line for each result, the reasons why rows stay open with the most common first, and the cost of a question. A row that was wrongly cleared stands in these counts like a right one, so they never replace the list:

```bash
jq '[.questions[].rows[] | if .left then "open" elif .same_as then "joined"
  else .traced.outcome // "settled" end] | group_by(.) | map({(.[0]): length}) | add' first.json
```

```bash
jq -r '.questions[].rows[].left // empty' first.json | sort | uniq -c | sort -rn
```

```bash
jq '{questions: (.questions|length), calls, failed: (.failed|length), cost_usd,
  per_question: (.cost_usd / ([(.questions|length), 1] | max))}' first.json
```

**Reasons not to switch it on.** The first four hold for a single case:

| What is seen | What it means |
|---|---|
| One of the known problems was cleared, joined or rated lower | A real problem would be lost |
| One row was cleared or joined to another finding, and the problem is real | A problem would be lost. Find out which check let it through and add the form to `tests/hidden/` first |
| One row was rated lower than its rule says for what can still happen | The same |
| One row is cleared in one pass and a fault in the other | The answer is luck. The second reader doesn't hold it back |
| More than one in ten of the faults that were rated higher is wrong | The person at the table gets more work than the step takes away |
| Fewer than one in four rows is settled, "can't tell" included | It isn't worth its cost. Read the reasons why rows stay open, and teach the code the most common form that is right |
| A question costs more than twice the figure in section 6 | The estimate before a run misleads. Correct the two call figures first |

The one in ten, the one in four and the twice are my judgment. No row that is wrongly cleared is no proof either: with 30 rows read and none wrong, up to one in ten may still be wrong. So the "no fault" rows of the first runs with the switch on should be read as well.

## 8. Open choices

1. **When to switch it on.** Recommended: after two saved runs, measured as section 7 says, show none of its reasons against it. A wrong "no fault" costs more than an open question.
2. **Names from several repositories of one project.** Two apps in one project can use the same event name and not know each other. The step then lists both senders. Recommended: leave it, because it errs toward keeping the finding.
3. **Six questions to a call.** Fewer cost more, more make it likelier that one is answered in haste. Recommended: decide after the first measure.
4. **Reasons that name no code.** "Whether this is intended" goes to the person and is not asked. Recommended: leave it.
5. **The rule of a noted place that is a problem.** It stays under `AI-OPEN-QUESTION`, and the person files it. The agent could name a rule, and the rule fit check could judge it. Recommended: wait until a measure shows how often this happens.
6. **The second reader's model.** It is the finder's model, and two agents of one model can make the same mistake. Another model would be more independent and needs a setting of its own. Recommended: measure first how often the second reader disagrees.

7. **A row that is found with an id of the request.** Its path counts as one the app built, whatever the row was looked up with. A stricter reading asks who owns the row. Recommended: leave it, because the question is where the path comes from, and whose row it is belongs to the rule about access. The second reader is asked for it.

## 9. For the owner

- **Fewer questions settle than in the first version.** The strict checks of section 3 leave more of them open. How many has to come from the next measure. When too many stay open, the first form to teach the code is a helper that makes the value, and then a check in front of all routes.
- **A finding that only says "nothing checks the shape" and code that has a schema with `z.string()`.** The step leaves it open, because any text still gets through. Whether such a schema is enough for the rule is a question about the rule and not decided here.

No rule text, rule limit or severity scale was changed, and I found none that has to be.
