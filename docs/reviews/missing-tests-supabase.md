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
  | `v := quote_literal(p);` before a parameter gets its fixed value, both used | critical | held |

## The failed run of the state before

"Changed crate tests" of `329c6da6e` failed on one of 23,094 tests, `live_semgrep_leaves_nothing_out_without_a_word`. It is not
from this branch: a check of Semgrep has 30 seconds for a file, and the runner was slow. Most of the time went into parsing
the padding of a test file, 60,000 one-line comments. It is one comment of the same size now, in both tests that use it, and
takes a twentieth of the time. Without our raised limit Semgrep still leaves the file out, so the test shows what it did.

"Supply chain" is red on several other branches because of three new advisories about `zbus` and `zvariant`
(RUSTSEC-2026-0724, -0740, -0741). This branch's runs skip that check. Whoever lands it will meet it.

## What was run

Format, clippy with `-D warnings` over the workspace and over `ui` with its two extra features, both check scripts, the
chat tests of `ui` and all 4,965 tests of `checks`: all pass. Of the 11,429 inner tests
of `server`, with the pinned Semgrep installed this time, 31 failed here and pass on their own: 28 because this machine
works as root, where a folder cannot be locked (they pass as an ordinary user), and three because its shell sets
`GIT_CONFIG_COUNT` (they pass without it).

Not run here: the 118 integration tests of `server`, whose programs do not fit on this disk, the click-throughs, and
anything with a model. CI runs the integration tests.
