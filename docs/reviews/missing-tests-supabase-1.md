Cloud review (Missing tests supabase)
Head: 22bd8e75446f802cbcc36a4e53b649c4a1b820cb
VERDICT: CHANGES

**The six repairs are real, and I found no fault that lost its row because of what they are meant to do.** I let a real
PostgreSQL run 32,000 made-up functions and compared what happened with the rows before and after. Two things have to change,
both in new critical rows: one tells the client something about their code that is not there, and one calls a correct function
a fault that was judged rightly before.

Read: the difference from `329c6da6e` to this commit (14 commits, 16 files), the page, every change outside the tests, all new
tests. Paths are in `crates/checks/src/supabase/` unless they say otherwise. The examples are short and made-up code. No
model was run.

## Must fix

**1. The new row about `format(p)` names a `%s` that is not in the code** (`dynamic_sql_exec_checker.rs`, line 460, reached
by the new answer of `put_in_as_text` in `query_text.rs`).

- *The scenario.* A client's function with two text parameters:

  ```sql
  begin execute format(p); end;
  ```

- *The wrong result.* A critical fault that says the query is "built with a `format()` call using the non-escaping `%s`
  placeholder with a non-literal argument", and advises to use `%I` or `%L` "instead of `%s`" or to wrap the value in
  `quote_ident`. There is no `%s` to replace, and quoting a whole statement doesn't make it safe. It is the same for
  `format(p, c)` and for `format('select ' || p || ' from %I', 'a')`.
- *The fix.* The right sentences are there already. A template that is nothing but what the caller sends is `Hit::CallerSql`
  ("runs any SQL its caller sends", "Quoting the parameter does not help"), as `execute p` is today. A template that is joined
  with `||` is the mechanism "string concatenation". So no sentence for clients has to be written.
- *The test.* `a_template_is_read_like_the_statement_that_it_is` asks only for the grade. It should ask for the sentence too.

**2. A correct function is now a critical fault, because of a value that never reaches the statement** (`fixed_values.rs`,
line 175, `is_handed_on`).

- *The scenario.*

  ```sql
  declare n int;
  begin
    n := length(p);
    if p not in ('asc', 'desc') then p := 'asc'; end if;
    execute 'select a from t order by a ' || p;
  end;
  ```

- *The wrong result.* Before, this row was held for a reviewer with "the value was compared with a fixed list before", which
  is right. Now it is a critical fault about "an attacker-controlled value". Any variable that has seen `p` before the list
  does this, also one that is never used again. With `raise exception` in place of `p := 'asc'`, or with `n` set after the list,
  the row stays as it was.
- *Why this is no question for the owner.* The page lists a case like it (`v := quote_literal(p)`, both used) under what the
  owner should approve. But this one came with the repair on this branch, and taking it back catches nothing less than before.
- *The fix.* Count the other variable only when it gets into a statement that is run, directly or over a further variable, and
  only when its type can carry SQL. The function that the repair was made for (`execute v`) stays a critical fault.

## Later

- **One line of the second repair is held by no test** (`caller_flow.rs`, line 94, `act.start > asked.start`). I made it always
  true, and all 4,890 unit tests still pass. This function then loses its row:
  `if p_name = 'x' then perform 1; delete ...; elsif auth.uid() is null then raise ... end if;`. The present test has the `delete`
  as the first statement of the branch, and another line catches that one.
- **The same two faults in other forms.** All of them had no row before either. They belong in the repairs or in
  `faults_that_no_row_shows`, so that the list stays honest:
  - The check stands in a branch of a `case` statement: `case when p_name = 'x' then null; else <check> end case; delete ...`.
  - The earlier branch asks for a variable that holds the parameter: `v := p_name; if v = 'x' then null; elsif <check>`.
  - The write is the first statement of the handler itself: `<check> exception when others then delete ...;`. With `perform 1;`
    before it there is a row. A piece starts right behind the `;`, so before the word `exception`, and counts as in the block
    (`caller_flow.rs`, lines 115 and 606).
  - The handler says `when sqlstate 'P0001'`, or the checking `if` has a `return` in one of its other branches.
- **The whole statement from the caller, in other forms.** `execute trim(p)`, `rtrim(p, ';')`, `lower(p)`, `replace(p, ...)`,
  `coalesce(p, 'select 1')` and a variable with a start value (`v text := ''; ... v := p; execute v`) give no row at all, before and
  now. `execute p` is critical. This is the gravest gap that I met here and worth a piece of its own.
- **Comments that nest, in a database where they don't.** `/* files under /uploads/* */` opens a second comment. When a text
  further down holds a `*/`, such as `'*/*'`, everything between is taken for a comment, and a table without Row Level Security
  there loses its row. PostgreSQL refuses such a file, so no Supabase project can have it. The splitter reads SQL for other
  databases too, and there it could happen.
- **Three more changes that no test noticed.** `caller_check.rs`, line 259, without `Caller::Decides`: a helper that is asked for but
  doesn't decide is said to ask who the caller is. `table_rights.rs`, line 83, without `role != OWNER`. `function_access.rs`, line
  747, without `one.loose`. None of them turns a fault into silence.

## For the owner

- **Four kinds of correct code that get a row** are in the table of the page under "Still open". I agree with the first three:
  a repair makes the check catch less, so it is yours to decide. The fourth is my second must-fix.
- **The question the page asks the reviewer** (a function with a `case` and a real list was critical and is now held): that is
  right. In none of those that I ran could anything be injected.

## How this was checked

**With a real PostgreSQL 16.** A generator wrote functions out of checks, branches, inner blocks with handlers, loops, comments
in comments and assignments. Each was created and called by somebody who is not signed in, with five values for the name, or with
nine texts that try to inject a statement. Then I compared the rows of `329c6da6e` and of this commit.

| | Functions | Open for real, row is new | Open for real, row is gone | Closed, row is gone |
| --- | --- | --- | --- | --- |
| Checks of the caller | 15,000 | 2,356 | 86 | 343 |
| SQL that is built from text | 17,000 | 588 | 0 | 0 |

- *The 86.* Before, these rows came by accident: `end; if` was not understood. With a plain statement between the two words
  the reader before this branch has no row for 83 of them either. The other three also hold a comment in a comment. I read
  them: a condition that is always true, a loop inside another one that runs no time, and a `return` in a handler that is never
  reached. Nobody writes these.
- *Open without a row, before and after:* 1,759 and 939 functions. Most of those that I read are a constant condition, a loop
  without rows or one of the forms under "Later".
- *Built SQL.* None of the functions that could be injected got a milder answer. 32 that could not went from "held" to a fault.
  Some of those are the second must-fix.
- *The 258 SQL files of this repository* give the same rows before and after.

**The repairs, put back one at a time: nine switches, eight noticed.** The ninth is the first point under "Later". Of six
changes to details of the repairs all were noticed. Of 14 changes elsewhere in the part (rights of tables, roles, blocks, the
order of the files, helpers) 11 were noticed.

**The tests.** All new tests expect what PostgreSQL does. Without a change on, all 4,890 unit tests of `checks` pass, and five
are ignored as before. The changed padding of the two Semgrep tests is still above the limit of a million characters and holds
no code.

**Not run:** the tests of `server` against these changes, the two live Semgrep tests, the click-throughs and the page's word on
the three advisories. On GitHub the format gate and the smaller gates of this commit are green. Clippy and "Changed crate tests"
were still running when I wrote this.
