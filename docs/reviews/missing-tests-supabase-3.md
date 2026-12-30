Cloud review (Missing tests supabase)
Head: 32909c6f6f6aee4cafb9b219dfe7292850ff6a0a
VERDICT: CHANGES

**Both must-fixes of the second round are done, and done well. Two small points are left.** One is a row that this round lost again, and
one is a sentence on the page that GitHub has since shown to be wrong. The piece as a whole makes the checks clearly better: against
`329c6da6e` 7,064 of my 36,000 made-up functions that are open for real have a new row.

**For the Engineering Manager, because this was the third round:** neither point needs another full review. The first is a change of a
few lines in one function, with a test. The second is a correction of the page and a decision about one test of `server`. Whoever reads
the difference can settle both.

**Added after the review: both must-fixes are done, and nothing of mine is open at `df1401503`.** This is no fourth round. I read the
difference up to that commit and checked my own points:

- *The first must-fix.* `error_codes.rs` compares by the code. All pairs named below have their question again, also the two that were
  missed before, and `42501` with `raise_exception` alone stays quiet. On the same 18,000 made-up functions 25 more that are
  open for real have a row, and 8 lost theirs. In those of the lost ones that I read, the question is the wrong way round or never true, and
  the handler really doesn't get the error.
- *The second must-fix* (`e844cf5c4`). The test waits until the run knows of the stop, and the page explains the third failure. I did not
  run that test, and "Changed crate tests" of `df1401503` was still running at 12:02 UTC.
- *Two points from "Later"* are in as well: the test with an `elsif` and no `else`, and a text that is cut into pieces.
- All 4,900 unit tests of `checks` pass.

The verdict and everything below are about the commit named at the top.

Read: the difference from `d1c5290ef` to this commit (5 commits, 8 files), the page and all new tests. Paths are in
`crates/checks/src/supabase/` unless they say otherwise. The examples are short and made-up code. No model was run.

## Must fix

**1. A handler that catches the error of the check is not seen when the error names its own code** (`caller_flow.rs`, line 87, `fits`).

- *The scenario.*

  ```sql
  begin
    begin
      if auth.uid() is null then raise exception 'no' using errcode = 'P0001'; end if;
    exception when raise_exception then null;
    end;
    delete from invoices where id = p_id;
  end;
  ```

- *The wrong result.* No row. `d1c5290ef` and `22bd8e754` had the question for a reviewer. I ran it: the row is deleted for somebody
  who is not signed in. `P0001` is the code of `raise_exception`, so the handler gets the error.
- *The cause.* When the `raise` names a code, only the quoted codes of the handler are compared, never its names. So these pairs are
  missed: `errcode = 'P0001'`, `sqlstate 'P0001'` or `errcode = 'raise_exception'` with `raise_exception`, and
  `errcode = 'P0403'` with `plpgsql_error`, which catches every code that starts with `P0`. `errcode = 'P0002'` or
  `raise no_data_found` with `no_data_found` is missed too, but was before as well.
- *The fix.* Leave out a handler only when both sides are known and differ. The code `P0001` and the name `raise_exception` are the same,
  `plpgsql_error` and `'P0000'` fit every code that starts with `P0`, and a name that stands on both sides fits. When the code is
  neither a known one nor quoted, the handler counts as one that fits. The new quiet case, `42501` with `raise_exception` alone, stays right.

**2. The page says that a failing test is repaired, and it failed again** (`docs/reviews/missing-tests-supabase.md`, "The two failed
runs of CI").

- *What happened.* `the_report_and_the_prompts_are_those_of_the_old_order` failed again in "Changed crate tests" of `d1c5290ef`, the
  first commit with the repair. The run ended at 10:37 UTC, six minutes before the marker, so the author could hardly know.
- *It is another reason.* The message of the first failure ("already running") is gone, so that repair does what it says. Now the case
  "stopped, then resumed" compares two inspections that were stopped at a slightly different place: one had asked the model four
  times and the other three times. It looks like a race in the test and not like a fault in the app. I did not run it here.
- *Why it matters.* The page says "Both tests are repaired" and "both pass now". Whoever lands this meets a red run and reads that it
  can't be this test. The run of the present commit was not finished when I wrote this, and `crates/server` is the same in both.
- *The fix.* Say on the page what is repaired and what is open. Repair the second race, or name it as a known one that needs a piece of its
  own. The test must not be skipped or made weaker for it.

## Later

- **One line is still held by no test** (`last_values.rs`, line 218, `open.complete |= last`). When every branch counts as the last one,
  all 4,899 tests pass, and this loses its critical row: `v := p; if c = 'x' then v := 'select 1'; elsif c = 'y' then v := 'select 2';
  end if; execute v;`. It is the same kind of case as last time, with an `elsif` and no `else`.
- **More ways without a row, before and now.** They belong beside the others in `statements_from_the_caller_that_no_row_shows`:
  - `foreach v in array string_to_array(p, ';') loop execute v; end loop`, the usual way to run several statements at once. It is
    the one that I would take first. `array[p]` and `regexp_split_to_table(p, ';')` are the same.
  - `for r in select 'drop table ' || tablename as q from pg_tables loop execute r.q; end loop`. The author has the form with a
    parameter on the list. With a value from a table it would be a question.
- **A template that is made twice.** `select format('select %%s', p) into v; execute format(v, p);` was critical and has no row now. Nobody
  writes this, so I only note it.

## For the owner

- **Numbers in a start value are critical now.** `declare v text := 'select ... limit ' || least(p::int, 100); begin execute v; end;` is
  correct, and it had no row before this round. With `v := ...` in the body the same text always was critical, so the check is only
  even now. But a start value is a usual place for such a line. To know more functions that give a number would help
  both, and it makes the check catch less, so it is yours to decide.
- **A list that comes after the start value** (`declare v text := 'select ... order by ' || p; begin if p not in ('a', 'b') then raise ...`)
  gives a row that is held for a reviewer. That is what the rule text says, and right.
- **The faults that are questions now** are named on the page, as I asked. Nothing to add.

## How this was checked

**With a real PostgreSQL 16**, as before, with new functions. The generators now also write errors with a code or a name, handlers with
two cases, start values, `return` and `raise` in a branch, `foreach`, queries that fill a variable and sums that fail.

| Against `d1c5290ef` | Functions | Open for real, row is new | Open for real, row is gone | Closed, row is new | Closed, row is gone |
| --- | --- | --- | --- | --- | --- |
| Checks of the caller | 18,000 | 142 | 52 | 65 | 93 |
| SQL that is built from text | 18,000 | 953 | 1 | 862 | 27 |

- *The 52.* I read the 16 shortest. They are the first must-fix, or a question that stands the wrong way round, with a handler that
  really doesn't get the error. The second kind had its row by accident.
- *The one* is the template that is made twice.
- *Closed, row is new, for built SQL:* 730 are faults. I read the 52 shortest. They are statements like `'x' || p` that no text can
  make valid, and lists for another variable. I found no usual form but the numbers above.
- *Against `329c6da6e`,* before the piece: 4,361 and 2,703 open functions have a new row, and 137 and 0 lost theirs. Those of the 137 that I
  read have a question that is the wrong way round or never true, beside a `case` that was not understood.
- *The 258 SQL files of this repository* give the same rows as before.

**Broken in 26 places of my own choice: 25 noticed.** The other one is under "Later".

**The tests.** All 4,899 unit tests of `checks` pass, and five are ignored as before.

**Not run:** the tests of `server`, the live Semgrep tests and the click-throughs. On GitHub the format gate, Clippy and the
smaller gates of this commit are green. "Changed crate tests" was still running.
