# Missing tests in the Supabase checks

The first point of "Not looked at" on [the page before](missing-tests-recent.md): `crates/checks/src/supabase`, the code
that says whether a table or a function of a client's database is open to everybody. Branch `claude/missing-tests-recent`,
from `329c6da6e` on.

**How the gaps were found.** As before: a switch at each condition, comparison, number and statement on the lines that are
new since December 22 (2,150 changes), in a build outside the repository. "Not held" means that the change was on and
every unit test of `checks` that reaches it passed, or that none reaches it. 437 changes were not held. Now about 240 are not,
counted on slightly more code (2,230 changes), and half of those are a number or a boundary that is off by one.

No rule text, severity, default, switch or sentence that a client reads was changed, and no model was run.

## Bugs found and repaired

Each in its own commit, with a test that failed before. In the first five a fault stayed quiet or was called correct.

1. **The statement itself comes from the caller** (`query_text`). `execute format(p)` and `execute format(p, 'a')` run what
   the caller sends, and there was no row: only the arguments behind the template were read. The same with a template in
   a variable: `v := 'select %s'; execute format(v, p)`. Now critical.
2. **A check that can be passed by** (`caller_flow`). `if p_name = 'x' then null; elsif auth.uid() is null then raise ...`
   lets everybody through who sends that name, and so does a write in the earlier branch. There was no row. Now it is a
   question: "names the caller, but nothing shows that this decides".
3. **An error that is swallowed** (`caller_flow`). The check stands in an inner block whose handler catches the error and
   goes on, and the write comes after the block. This one stood in the list of forms that no row shows
   (`whole_reason_tests`), and is out of it now. The same question.
4. **A comment that holds a comment** (`splitter`, `sql_quotes`). PostgreSQL lets block comments nest, the reading ended them
   at the first `*/`. A commented-out check made a function quiet, a commented-out `revoke` closed it. A file whose
   comments don't nest is read as before. The splitter is used by the other readers of SQL too.
5. **A fixed value that comes too late** (`fixed_values`). `v := '...' || p; if p not in ('a') then p := 'a'; end if; execute v;`
   was called correct because of the list, but `v` holds the first text. Now critical.
6. **`end; if` is no `end if`** (`caller_flow`, `fixed_values`). Behind a block or a `case` the next `if` was not seen. Mostly
   that made a correct function a fault. In a branch it could also make a check count that does not always run. **For the
   review:** a function with such a `case` and a real list was critical and is now held for a reviewer, as without the `case`.

## After the first review

[The review](https://github.com/zernst3/camerata-orchestrator/blob/claude/friendly-ramanujan-6orphw/docs/reviews/missing-tests-supabase-1.md)
asked for two changes. Both are in, each with a test that failed before.

1. **The row about `format(p)` names what is in the code.** It is "runs any SQL its caller sends" when the template is
   nothing else, and "string concatenation" when that made the template. `%s` is named only when there is one,
   but for the joined template with a `*` under "Still open". When the template comes from somewhere unknown (`select body into v ...; execute format(v)`), the row says "built with a
   `format()` call", which is the present sentence without its second half.
2. **Another variable counts only when it gets into a statement that is run, and without quotes.** `n := length(p)` before the
   list, or a `v` that is never used again, leaves the row with the reviewer. The function of repair 5 stays critical.

Its points for later are done too, but for the comments that nest (below):

- **A check on one way of several.** In a branch of a `case`; behind a variable that holds the parameter; a write that is the
  first statement of the handler; `sqlstate 'P0001'`; a `return` in another branch of the check.
- **The whole statement from the caller.** `trim(p)`, `rtrim(p, ';')`, `lower(p)`, `replace(p, ...)`, `coalesce(p, ...)`,
  `nullif(p, ...)` and a variable with a start value.
- **The four changes that no test noticed** are noticed now.

**What the comparison with PostgreSQL showed besides.** I did what the reviewer did, with a PostgreSQL 16 in this container
and about 90,000 made-up functions. These forms had no row, and have one now:

- The write in the other branch: `if p_name = 'x' then <check> else delete ...; end if;`.
- `if p_name = 'x' or auth.uid() = p_id then perform 1; delete ...; end if;`. There was a row only when the write came first.
- The check in a handler and the write outside of it: nobody gets to a handler when all goes well.
- `if p_name = 'x' then delete ...; return; end if; <check>`: the function is over before the check.
- What a variable holds after an `if`, a `case`, a loop or a handler. Only the last assignment in the text counted, so
  `if c = 'x' then v := p; else v := 'select 1'; end if; execute v` was quiet. So was a statement that was built in one
  variable and handed to another. Now each branch counts (`last_values`, a new small module).

| Last runs, against `22bd8e754` | Functions | Open for real, row is new | Open for real, row is gone | Open for real, no row |
| --- | --- | --- | --- | --- |
| Checks of the caller | 12,000 | 679 | 3 | 418 |
| SQL that is built from text | 10,000 | 400 | 0 | 1 |

- *Open and without a row, the three that are gone too:* those that I read have a condition that is the wrong way round
  (`if auth.uid() is null then delete`), or code that is never reached. No row says so, before or now. The three had one only
  because something else beside it was not understood. The one about built text puts the parameter into a variable, gives
  the parameter a fixed value and then compares it with the list a second time.
- *The price:* a function that repeats the check in every branch of a `case` and writes after it is a question now. With `if`
  it always was one. A row never became graver than a question there. In built text 321 closed functions are critical
  now that had no row. Most have a handler around a statement that cannot fail (`v := 'a'`), which the reading does not
  know. In others the parameter is set again after the list, or `if c = 'x'` lets only that one word through.

## What was not held, and is now

**Who a row says can reach the table** (`table_rights`, `role_members`). A mistake there kept the row and its severity
and told the client the wrong thing. Whole functions could be emptied without a test noticing.

- Rights given and taken one by one, by table, by schema and by column; reading alone against changing.
- The rights that new tables get by default: for which role, in which schema, before or after the table is made.
- Rights through a role that `anon` has, also over a role in between, by `create role ... role anon`, by `alter group`, and
  taken away again.
- Which statements about roles leave the question open, and which don't. A right given in a file beside the migrations.

**What the migrations leave behind** (`rls_replay`, `rls_blocks`, `timeline`, `rls_checker`).

- A block that switches named tables off is a question for those tables and no other one.
- What was switched on again, plainly or by a block. A policy written twice. A table that goes with its schema or gets
  a new name. A statement that is rolled back or means another schema.
- A row does not name the statement of another table, not even on the same line. One row for a table.
- Only an event trigger is named as one.

**What a function does with the caller's id** (`caller_flow`, `caller_check`).

- A variable stands for the caller until anything else was put into it, also in a branch, by `into`, by a loop, and by a
  choice that the caller makes.
- `if not found` counts for the query right before it.
- The id in what is written protects no row, and neither does it in a new row that may replace another one.
- What the row says about a helper: it asks, it is hollow, or no file defines it. Two helpers of one name. A helper that
  can be passed by, or that runs in a loop. A token that is only compared with an empty text.

**Who can call a function** (`function_access`, `do_block`, `replay_files`).

- A right given in a block counts under every condition, also when the text is built. One that is taken away counts only
  when the block surely does it: not in a branch, a loop, behind a `return`, with a handler or before a `rollback`.
- What came before `create function` and `create or replace function`, after a `drop`, a new name or a new owner's right.
- What shows an API on top of a plain database. Why a function that only a side file holds is called correct.

## Still open

- **Most of what is not held** is in `caller_flow`, `caller_check` and `do_block`: how many letters are stepped over, where a
  search starts, and second guards that another one stands behind. I read the list for changes that turn a fault into
  silence and know of none left, but I did not prove that for each.
- **Only unit tests of `checks` count above.** Tests of `server` that read Supabase projects may hold some of the rest.
- **Correct code that gets a row it does not need.** Each errs on the loud side, so I left them; a repair makes a check catch
  less and is for the owner to approve:

  | Code | Row now | Correct |
  | --- | --- | --- |
  | `execute format('select * from ' \|\| '%I', p)`: a joined template with a `*` | critical | none |
  | `declare v uuid = auth.uid();` (with `=` and not `:=`), then `where owner = v` | question | none |
  | `for ... loop exit; end loop; revoke ...` in a block: `exit` counts as the end of the block | fault | held |
  | `p := trim(p); if p not in ('a', 'b') then raise ...`, then `'order by ' \|\| p`: only `lower` and `upper` may come first | critical | held |

- **Comments that nest, in a database where they don't.** `/* files under /uploads/* */` opens a second comment, and a `*/` in a
  text further down ends it: what stands between is not read. PostgreSQL refuses such a file, so the rows about Supabase
  are safe. The readers for other databases use the same splitter, and it does not know which database a file is for.

## The two failed runs of CI

Each failed on one test of more than 23,000, and neither has to do with the rows about Supabase. Both tests are repaired.

- **`329c6da6e`: `live_semgrep_leaves_nothing_out_without_a_word`.** A check of Semgrep has 30 seconds for a file, and the runner
  was slow. Most of the time went into parsing the padding of a test file, 60,000 one-line comments. It is one comment of
  the same size now, in both tests that use it, and takes a twentieth of the time. Without our raised limit Semgrep still
  leaves the file out, so the test shows what it did.
- **`22bd8e754`: `the_report_and_the_prompts_are_those_of_the_old_order`.** It resumed an inspection as soon as its report was
  saved. The job ends a moment later, and until then the app rightly refuses a second start. The test waits for the end of
  the job now, and so does a second test that did the same. With two more seconds in that gap the old test failed with the
  message of CI, and both pass now. **The same test is on `feat/audit-report-export`**, so other branches can meet it.

"Supply chain" is red on several other branches because of three new advisories about `zbus` and `zvariant`
(RUSTSEC-2026-0724, -0740, -0741). This branch's runs skip that check. Whoever lands it will meet it.

## What was run

On the final code: format, clippy with `-D warnings` over the workspace and over `ui` with its two extra features, both
check scripts and all 4,969 tests of `checks`: all pass. Of the inner tests of `server` the 3,308 around rows, reports, the
release checks and the order of the tools: one failed, because this machine works as root, and it passes as an ordinary
user. **Each new line switched off:** 39 changes to the code of this round, and tests notice 38. The last one guards a
loop over `delete ... returning`, where I found no function that shows a difference.

Before the first review, on `22bd8e754`: all 11,429 inner tests of `server` with the pinned Semgrep, and the chat tests of `ui`.
31 failed here for reasons of this machine and pass on their own.

Not run here: the 118 integration tests of `server`, whose programs do not fit on this disk, the click-throughs, and
anything with a model. CI runs the integration tests.
