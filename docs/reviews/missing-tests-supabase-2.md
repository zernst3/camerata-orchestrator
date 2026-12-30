Cloud review (Missing tests supabase)
Head: d1c5290ef943fcfe0baa0c1e452e695410fb8520
VERDICT: CHANGES

**Both must-fixes of the first round are done, and nearly all of its later points too.** The checks see clearly more than a round
ago: 2,014 of my 32,000 made-up functions that are open for real have a row now and had none. But the new reading of what a variable
holds has two mistakes. One hides a critical row that the first round had, and one calls a usual form of correct code a critical
fault. Both repairs are small.

Read: the difference from `22bd8e754` to this commit (8 commits, 11 files), the page and all new tests. Paths are in
`crates/checks/src/supabase/` unless they say otherwise. The examples are short and made-up code. No model was run.

## Must fix

**1. A critical row is gone when a query fills the same variable somewhere** (`dynamic_sql_exec_checker.rs`, line 596).

- *The scenario.* A saved template, and one from the caller when there is none:

  ```sql
  declare v text;
  begin
    select body into v from jobs;
    if v is null then v := format(p, c); end if;
    execute v;
  end;
  ```

- *The wrong result.* No row. On `22bd8e754` it was critical, by the first repair on the page. The caller still sends the whole
  statement.
- *The cause.* `format(p, c)` counts as sent by the caller now. A variable that a query fills somewhere is in `never_sent`, so
  `may_be_sent` says no, and the line then keeps nothing at all. The other answer, "built with `format()`", is never asked for.
- *The fix.* When the variable may not count as sent, ask `built()` as before. Better still, and it also finds
  `if v is null then v := p; end if;`, which never had a row: let `into v` set the variable in `LastValues` like an assignment.
  Then `never_sent` needs no names that a query fills.

**2. A branch that ends the function still counts, so a correct function is a critical fault** (`last_values.rs`, `branch` and
`close`).

- *The scenario.* The caller names a report and gets one of two fixed statements:

  ```sql
  begin
    if p = 'a' then p := 'select 1';
    elsif p = 'b' then p := 'select 2';
    else raise exception 'no';
    end if;
    execute p;
  end;
  ```

- *The wrong result.* A critical fault, "runs any SQL its caller sends". Nobody can send any SQL to it. Neither `22bd8e754` nor
  `329c6da6e` had a row. It is the same with `return` in place of the `raise`, with a `case`, with `v := lower(p)` first and with
  `v := 'select ' || p` first (then the row speaks of concatenation).
- *Why it is no rare form.* Fixed statements behind a name, and an error for every other name, is what the row itself advises: one
  named job at a time. The page names other correct code under "The price", but not this.
- *The fix.* What a branch leaves counts for nothing when the branch ends with `return` or with a `raise` that is an error. `return
  query` and `return next` go on, and so does `raise notice`. `exit` and `continue` go on behind the loop, so there the values
  still count. In a block with a handler, the values at a `raise` still count for the handler.

## Later

- **A start value in the declaration is not read.** The page says that a variable with a start value is done. That is right for
  `v text := ''; ... v := p`, but not the other way round. None of these has a row, before or now:
  - `declare v text := 'select ' || p; begin execute v; end;`
  - `declare v text := p; begin if c = 'x' then v := 'select 1'; end if; execute v; end;`

  The comment at the top of `dynamic_sql_exec_checker.rs` calls the first one a choice. With `LastValues` the choice costs little
  to undo, and this is a very usual way to write it. I would do it next, before anything else on this list. Until then it belongs in
  `faults_that_no_row_shows`.
- **More ways without a row, before and now:** `select p into v; execute v`, `select 'select ' || p into v; execute v`,
  `execute coalesce('select ' || p, 'select 1')`, `execute left(p, 200)`,
  `v := case when c = 'x' then p else 'select 1' end; execute v`.
- **Two more ways past a check, without a row before and now:**
  - `delete ...; if p_name = 'x' then return; elsif auth.uid() is null then raise ... end if;`. The new rule for a `return` before the
    check looks only in front of the whole `if` (`caller_flow.rs`, `over`).
  - A handler that raises only on a condition: `exception when others then if p_name = 'x' then raise; end if; end;`. Any `raise`
    in a handler counts as if it always ran.
- **One line of the new module is held by no test** (`last_values.rs`, line 134, `clone_from`). Without it all 4,894 tests still pass,
  and `v := p; if c = 'x' then v := 'select 1'; else null; end if; execute v;` loses its row. A case with an assignment in the first
  branch and none in the `else` is enough.
- **A comment is out of date.** The top of `dynamic_sql_exec_checker.rs` (lines 43 and 44) says that a variable is left alone when it
  is also set from something else.

## For the owner

- **Some faults are questions now, and the page doesn't say so.** When the check stands only in a branch of a `case`, such as
  `case when p_name = 'x' then <check> else null; end case; delete ...`, the row was a fault and is now a question for a
  reviewer. The severity stays "high". The same code with `if` always was a question, and the old text ("never checks who the caller
  is") was not true. So I think it is right. But 414 of my functions that are open for real changed in this way, so the page should name
  it for you.
- **The table of correct code that gets a row** is still yours to decide, as in the first round. Must-fix 2 is not part of it: that
  row is new in this round.

## How this was checked

**With a real PostgreSQL 16**, as in the first round, with new functions. Half of them come from a wider generator: `case` statements,
handlers of the whole function, loops over queries, a `return` in the middle and values that are handed on. Each function was called by
somebody who is not signed in. The rows of `22bd8e754` and of this commit are compared.

| | Functions | Open for real, row is new | Open for real, row is gone | Closed, row is new | Closed, row is gone |
| --- | --- | --- | --- | --- | --- |
| Checks of the caller | 16,000 | 1,387 | 13 | 566 | 54 |
| SQL that is built from text | 16,000 | 627 | 1 | 215 | 3 |

- *The 13.* I read each. Seven have a check that is the wrong way round, two a loop that runs no time, two a condition that is
  never true. The other two are the two ways past a check under "Later". All had their row only because a `case` or a
  comment beside it was not understood.
- *The one* is the first must-fix.
- *Not counted in the first line:* 100 functions that end with an error of `case`, because no branch fits.
- *The rows about the caller* that are new on closed functions are all questions, none is a fault. The page is right there.
- *The 258 SQL files of this repository* give the same rows before and after.

**The new code, broken in 29 places of my own choice: 28 noticed.** The other one is under "Later".

**The tests.** All 4,894 unit tests of `checks` pass, and five are ignored as before. What the new tests expect is right in each case
that I followed by hand. The two repaired tests in `crates/server/src/tool_phase/tests.rs` now wait for the end of the job. I read
them, and nothing that they check became weaker.

**Not run:** the tests of `server`, the live Semgrep tests and the click-throughs. On GitHub the format gate, Clippy and the
smaller gates of this commit are green. "Changed crate tests" was still running when I wrote this.
