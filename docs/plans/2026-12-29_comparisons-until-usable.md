# The comparison checks: work until they are usable (December 29)

The owner's instruction of today: these checks **are worked on until they pass their test on real apps and are usable.
They are never paused without a word.** This page is the whole brief. The Engineering Manager's computer is off for
long stretches, so don't wait for a message from there. The page is updated on the branch `brief/review-chain-1229`:
fetch it again whenever you finish a step. The rules of `2026-12-29_review-chain.md` hold too, except where this page
says something else.

## Where it stands

App against server is on. Four comparisons have landed and are switched off:

| Check | Code | Design |
|---|---|---|
| AI tools and stored data | `crates/checks/src/{tool_ends,stored_ends}` | `docs/design/three-comparisons.md` |
| Messages, queues, web sockets | `crates/checks/src/message_ends` | the same |
| Settings and schedules | `crates/checks/src/{setting_ends,schedule_ends}` | the same |
| App against database | `crates/checks/src/app_database`, `crates/cli/tests/app_database_pair.rs` | `docs/design/2026-12-23_compare-app-and-database.md` |

The first three were run on real open source apps with planted faults. They raised no false alarm, but most planted
faults were not reported. They passed over them, or ended in "can't tell". For the fourth no such test is on record.

## When is a check usable

Measured on real open source apps **that its author has not looked at**:

1. **No false report** on the unchanged apps, and none on a correct place that only looks like a fault.
2. **At least 8 of 10 planted faults are reported for certain.** Every other one shows up as "can't tell" with its true
   reason. None is passed over without a word.
3. **Fewer than two "can't tell" for each app** on average, on the unchanged apps.
4. What a check can't read (a package, a language, a kind of connection) is said in its coverage line. A run never
   reads as if it had compared something that it didn't.
5. The time for an app of 100,000 lines stays about as it is today.

A fault is never hidden to reach point 1 or 3. When a point can't be reached without losing real faults, write the
two options and their numbers under "For the owner" and go on with the next cause.

## Who does what

| Check | Author | Author's branch | Reviewer, and the reviewer's branch |
|---|---|---|---|
| AI tools and stored data | "AI tools and stored data compared (#1808)" | `claude/usable-ai-tools` | "Review: AI tools and stored data", `claude/usable-review-a` |
| App against database | "Three comparisons up to date" | `claude/usable-app-database` | the same reviewer |
| Messages, queues, web sockets | "Messages and web sockets compared (#1808)" | `claude/usable-messages` | "Review: messages, settings, schedules", `claude/usable-review-b` |
| Settings and schedules | "Settings and schedules compared (#1808)" | `claude/usable-settings` | the same reviewer |

**Everybody starts from `origin/claude/comparisons-base`.** It holds what lands today plus a counting program:
`cargo run -p camerata-checks --example ends_count -- <folder> --only messages,settings,schedules,ai-tools,stored-data`
(and `--json`). It calls no model. For app against database look at `crates/checks/examples/client_server_count.rs`
first. If it doesn't count that pair, the author of that check writes a counting program of the same kind, first of all.

## The known causes, most important first

These are causes, not a list of the planted faults. Repair the cause for every app, never for one example.

**AI tools and stored data**
1. The package `ai` (Vercel AI SDK) isn't read at all: `tool({ description, inputSchema or parameters, execute })`,
   tools handed to `generateText`, `streamText` and agents, tools imported from another file, spread into one object,
   or made by a function. Open the package's own documentation for its current and its older forms.
2. An app with many tools of its own style ended as "can't tell" for every single one. Find out why in general, and read
   the common ways: a class for each tool, a list of definitions with a separate table of handlers, a `switch` by name.
3. Then: names that the model may call and no code handles, arguments that the schema and the code name differently,
   required against optional, types, allowed values. For stored data the same between writing and reading.

**Messages, queues, web sockets**
1. Only names are compared. Compare the **fields** too: a field that is read and never sent, a different name, a
   different type, a required field that one sender leaves out.
2. Plain web sockets (`JSON.stringify({ type, ... })` on one side, a `switch` on `type` on the other).
3. Events of Vue and of the browser window (`$emit`, `defineEmits`, `CustomEvent`, `postMessage`, `BroadcastChannel`).
4. Celery and similar task queues in Python: the name and the arguments of a task.
5. `.tsx` files that were read only in part.

**Settings and schedules**
1. The settings of Django (`settings.py`, `django-environ`, `decouple`, `os.environ` with a default).
2. A setting that has one name in the code and another in the example file, the README, the compose file or the
   workflow ends as "can't tell". Say it for certain when every place that could set it is in the repository.
3. A schedule that calls an address, function or task that doesn't exist, a wrong method, a time that never comes.

**App against database**
1. First the measurement, because none is on record: take at least four real apps with migrations in the repository
   (Supabase first, then Prisma and Drizzle, which have landed since).
2. Then repair what it shows. One thing is already known: tables made by hand outside the migrations silence the whole
   database. They should silence only what depends on them.

## The start is measured

The reviewers have measured the starting point: `usable-ai-tools-0.md` and
`usable-app-database-0.md` on `claude/laughing-gates-9m24gu`,
`usable-messages-0.md` and `usable-settings-0.md` on `claude/fervent-cori-4f03hk` (their pages are in `docs/reviews/`).
**Read the page of your check first.** Its causes, most frequent first, count more than the list above. Many sessions
push to an old branch of their own: look for the marker, as the other page says, and not for the branch name.

## How the authors work

1. **Pick your own practice apps:** at least six real open source apps of different builders for your check, cloned
   **outside** this repository. Plant your own faults in copies: at least 18, of at least six kinds, each with a correct
   look-alike beside it. If your environment can't clone them, say so in your design page and write to the owner's list
   which address has to be allowed. Until then, work on apps you write yourself in the style of real ones.
2. **Measure before the first repair**, so the numbers compare.
3. Repair the most frequent cause, with tests: the fault, the correct look-alike, the unclear case. Each test fails
   before the repair. Measure again. Write the numbers of each round into your design page.
4. Go on with the next cause until all five points above hold on your practice apps. Push after each cause.
5. Then push the marker "Usable <check> <number>: ready". The last commit of that push has no `[skip ci]`.
6. When the reviewer's apps show less than the bar, repair the **causes** the review names and push the next number.

**There is no limit of three rounds here.** After two rounds in a row without a better number, push a note
"Usable <check>: stuck, why" that names the cause, two ways out and your choice, and **go on with the next cause**. If
you have to stop for any reason, the last push says "Usable <check>: stopped, why". Nobody stops without that line.

## How the reviewers work

1. **Start now, before any author is ready:** for each of your two checks choose at least four real apps, not from any
   document here. Plant at least 20 faults of the kinds a real team makes and 20 correct look-alikes, and write down
   the expected answer for each **before** you run anything. Keep apps, patches and answers outside the repository.
2. Measure the starting point on `claude/comparisons-base` and push the counts as "Usable <check> 0: measured".
3. At each marker: run your apps, review the difference as always (what hides, loses or falsifies something?), and write
   `docs/reviews/usable-<check>-<number>.md` with the usual first lines and a table: planted, reported for certain,
   can't tell, passed over, false reports, can't tell on the unchanged apps.
4. `VERDICT: APPROVE` only when the five points hold. In a `CHANGES` name the **cause** of each miss in general words.
   Never show the planted place, the app or the patch, or your apps stop being a fair test.
5. After two rounds on the same apps, take at least two new ones.
6. Wait for the markers until 12:00 UTC on December 30, with a fetch every 20 minutes. Then push where it stands.

## For everybody

- **The switches stay off.** The Engineering Manager runs the last test on apps that neither of you has seen, shows the
  owner the numbers and then switches on.
- Names of apps, companies or people, addresses of repositories and pieces of their code stay out of commits, tests,
  pages and reviews. Write "app 1", "app 2". A real security hole you come across: only "one for the owner", no details.
- No rule text, no severity, no sentence for clients changes. Needed ones go under "For the owner".
- Another session adds missing tests for these folders on `claude/missing-tests-comparisons`. Put your tests into new
  files, so the two can be joined.
- Lists with counts are often merged wrongly. After every merge count them again.
- Before each marker: `cargo fmt`, clippy for the workspace with `--tests` and `-D warnings`, the tests of
  `camerata-checks`, the tests of the server and the command line that name your check, `scripts/ci-script-tests.sh`.
