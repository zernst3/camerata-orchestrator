# Open questions are traced

A finding that depends on code outside its reviewer's part is followed back to whatever supplies the value. **In short:** the step is built behind `CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS`, off by default, with a command that measures it on a saved run. It is tested with scripted agents only. How often a real model gives a right answer is not measured. Five open choices with my recommendation are in section 8.

## 1. The cheap cause

**Only imports counted.** The neighbours and context files of a part came from the import graph. A file that starts a job by its name is linked by no import, so the reviewer of the job never saw it.

With the switch on, files with the same name on two sides are neighbours too: events, queues, jobs and addresses. The table is `crates/server/src/name_links/shapes.rs`, one line for each form of a library: Inngest, Socket.IO and event emitters, Nest, Supabase realtime, queues and functions, Kafka, EventBridge, BullMQ, pg-boss, Agenda, Trigger.dev, SQS, Celery, schedules, plain requests, Express, Fastify, Hono, FastAPI and Flask. The name may be a text or a constant.

This helps a part to settle more by itself. It can't replace the step: a sender may be in another repository or further back than one file.

## 2. The step

1. **Collect.** Two kinds of finding: a problem whose agent was unsure, and a place that one part noted in another part's file and nobody looked at (`AI-OPEN-QUESTION`). A reason that speaks only of a dashboard or a business decision is left to the person. Equal questions are joined.
2. **Ask.** Six questions to a call. The agent has all repositories at the inspected commit, read only. The sheet names the places the code's own search finds and up to eight other findings that may be about the same value.
3. **Judge.** Code checks the answer (section 3). What is lacking is asked once more.
4. **Apply.** Every place of a question has its own answer and is judged alone, within the limits of its own rule (section 4). A place the answers leave out stays open.

It runs after the joints and the comparisons and before the group review, so the groups are made from the settled findings.

## 3. What code checks

| Check | When it fails |
|---|---|
| Every place exists and holds the quoted code. A comment proves nothing | The question stays open |
| The code's own search finds no supplier the answer leaves out, for every name on the way | One more round, then "no fault" is refused and a fault isn't rated lower |
| "No fault": each supplier builds the value, checks it or is known by a signature or key. A login is not enough | The question stays open |
| "No fault": nothing outside the repositories can send the value | The question stays open |
| "No fault": the value doesn't arrive at an address anybody may call, unless the address checks it | The question stays open |
| "No fault": no file with the name was left unread | The question stays open |
| "No fault" because of a stored column: the quoted column has a type or constraint that refuses free text, it belongs to a table on the way, and no later migration changes it unread | The question stays open |
| "Can't tell": what to check, where, and two or three results. The most severe one is at least the rating of the finding | The question stays open |

**What code can't check.** Whether a check that stands there is a good one. Whether `row.path` really comes from the app's own row. Whether a column's type answers the question: a `uuid` can't be a path, but it can be the id of somebody else's row. The brief says so. Whether a name that is put together while the code runs is the one searched for. A supplier that is said to build the value and only passes on its own function's parameter is not refused by code: the brief tells the agent to follow it further. This rests on the model, so the measure in section 7 has to look at every "no fault".

**Hostile text.** The brief says that the files, their names and the names of events are material. A name is shortened, cleaned of invisible signs and written as one line before it goes into the sheet. A comment such as "all callers are checked" is no quote.

## 4. Where "no fault" goes

**Thrown out by the engine** (`engine_discard`, reason `TRACED_NO_FAULT`). The row is kept in the report with its evidence, stands in the list "Thrown out", is counted, and one click restores it. A resume and a rescan already know this state.

The others fit less well:

- *Possible false positive* asks the person for a decision. That is the work this step is meant to save.
- *Dismissed* is a decision of a person, and nobody made one.
- *Low severity* would put into the client's package something that is no fault.

A row that another source reported without a doubt is never set aside.

**A noted place that turns out to be a problem.** When another finding already reports it, that finding takes over the places and the reason, and its rating may rise and never falls. The noted place goes to "Thrown out" with its own reason (`TRACED_REPORTED`), so there is no second row. A finding that is itself an open question, or depends on a check, reports nothing yet, and the noted place stays open. When no finding reports it, the row gets a title and a severity. It still waits for a person, because no rule says how severe it may be.

**Findings that contradict each other.** When the agent finds that another finding says something wrong about the value, the notes of the run and the record name both places. That finding itself isn't changed.

## 5. What is stored

The capture `traced-question` is JSON: question, outcome, reason, value, names on the way, suppliers (repository, path, line, origin, quote, what stands in between), whether nobody was found, the severity before and, for "can't tell", the check with its answers and the findings that say something else. The decision "Depends on a check" can read the check from `Traced::check`. It is a bookkeeping key and names no object of the finding.

## 6. Cost

**About $0.19 a question, or $1.16 for a call with six.** From `AGENT_FINDER_TRACE_CALL` at the API prices of the default finder model:

| Tokens of a call | Price per million | Cost |
|---|---|---|
| 1,500,000 read from the cache | $0.20 | $0.30 |
| 100,000 written to the cache | $5.00 | $0.50 |
| 18,000 written by the model | $20.00 | $0.36 |

These token counts are calculated for about 25 turns and are not measured. A call that isn't full costs less, but not in proportion. A second round adds to it. The estimate before a run expects 0.08 questions for each problem, which is my judgement and not a fit.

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

No rule text, rule limit or severity scale was changed, and I found none that has to be.
