Cloud review (rescan and run joined)
Head: ec47626974d12c9f63825a0c04c9bbe25f6498d3
VERDICT: CHANGES

**The three must-fixes of the last review are closed.** The lists of all changed files go first now, and that is the right way. **Four smaller cases are left.** In two of them a unit still says "gone" about a difference that is there. In the other two the report asks about one place too few or points to the wrong file. I ran a small fix for each, and none of them touches the design.

Read: `a81b47362..ec4762697`, two commits. The second one changes no file, so the tree is the one of `9c1a1b7dc`. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

In cases 1, 2 and 4 the app calls one address in two places. The comparison makes that one problem with a row for each place, all in the same words. An address that is called twice is common.

### 1. A unit says "gone" when its call moves into a file that had a row of the same problem (`remediation.rs:1049` and `1058`, `is_here`)

**Scenario.** `src/api.ts` and `src/other.ts` both call `POST /api/orders/remind`, which the server doesn't have. A commit moves the call of `src/api.ts` into `src/other.ts` and gives it a second argument on the way.

| | |
|---|---|
| Report of the rescan | Two questions in `src/other.ts`, at lines 1 and 2. That is right. |
| The unit of the row in `src/api.ts` | **"gone"** |
| Full inspection of the same commit | Two rows in `src/other.ts` |

A unit made of both rows says that one of them is gone.

**Cause.** The words fit both rows, so the file decides. `src/other.ts` had a row of its own, and `is_here` then gives every question in that file to that row.

**Fix.** Count. When the file has more questions with these words than the inspection had rows there, one of them came from another file, and `is_here` must not hold. I ran this: the unit reads "not rechecked". When the first call is really taken out, there is one question for one row, and its unit still says "gone", which is right.

**For the test:** the story above and the one in which the first call is taken out.

### 2. One place of a problem is lost when two of its rows go to the same call (`app_server/earlier/place.rs:164` to `172`, `at_a_call`, with `leave_one_of_each` in `earlier.rs:189`)

**Scenario.** `src/api.ts` calls `POST /api/orders/remind` in lines 1 and 2. A commit adds three lines above and gives both functions a new name, so the calls stand in lines 4 and 5 and neither quoted line is there any more.

| | |
|---|---|
| Report of the rescan | **One question,** at line 4 |
| Full inspection of the same commit | Two rows, at lines 4 and 5 |

The same happens when two files with one such call each become one new file and both lines are written anew.

**Cause.** Each row takes the nearest call for itself. Line 4 is the nearest one for both. `leave_one_of_each` then takes the second question out, as if one of the calls had gone.

**Fix.** A call that a row with the same words has taken isn't free for the next one, unless no other is left. I ran this: both stories end with two questions at the right lines. `leave_one_of_each` stays for the case it was made for, in which one call is really gone.

**For the test:** both stories.

### 3. A question about a name goes to a file that has nothing to do with it, while its own file still reads the name (`app_server/earlier/place.rs:73` to `76`, `reading`)

**Scenario.** `src/page.ts` has `show(order.due);`, and the server doesn't send `due`. A commit changes that line to `const { due } = order;` and `show(due);`. The same commit adds `src/bill.ts` with `sum(b.due)`, which is about something else.

**Wrong result.** The question stands at `src/bill.ts`, line 1. With the name `status` it goes to `response.status === 404` in another file. Whoever looks there finds nothing wrong and may close a question that is still true for `src/page.ts`. The commit before this one kept the question in `src/page.ts`, so this is new.

**Cause.** `found(&is_of_it)` looks for `.due` in the own file and then in all other changed files. Only after that does the own file count with the name in any other form.

**Fix.** Before any other file is searched, the own file counts also when it takes the name out of an object: `const { due } = order` or `({ due }) =>`. I ran this, and both forms stay in `src/page.ts`. `order["due"]` needs a line too, which I didn't build. Your reason for the order stays valid: a bare `due: string` or `const due` in the own file still doesn't hold the question back.

**For the test:** a page with each of these forms beside a changed file with `.due`.

### 4. The question leaves its own call when the address there can't be read and another file has the same call (`app_server/earlier/place.rs:105` to `112`, `call`)

**Scenario.** `src/api.ts` and `src/other.ts` both call `POST /api/orders/{}/remind`. A commit writes the first one as `api.post(address(id))`, and the list says that its address isn't shown. `src/other.ts` changes in the same commit.

**Wrong result.** The row of `src/api.ts` goes to `src/other.ts`, line 1, where the other row stands already. Then `leave_one_of_each` leaves one question, and the unit of the first row sees only the one that belongs to `src/other.ts`: "gone". The place is from a run of `places`. The unit is by reading: it is the same report as in the story of case 1 where the first call is taken out, and there it said "gone".

**Cause.** `others` counts as soon as `own` is empty, and `own` holds only calls whose address the list shows. A call in the own file that can be the one is asked only at the very end.

**Fix.** When the own file has a call whose address isn't shown and that can be the one, leave the calls of other files out (`others` is empty then). The question stays in `src/api.ts` with its old line, as your test `the_list_of_its_file_says_whether_a_call_that_it_does_not_show_is_gone` wants it. I ran this.

**For the test:** the two files above, with a unit for each row.

## What is right now

- **Must-fix 1 of the last review:** a call or a reading line that moves is found in its new file, as it was or written anew, and also after a second move in a second rescan.
- **Must-fix 2:** the unit compares the words and not the line. Two calls with one last word stay apart.
- **Must-fix 3:** a row about a name is looked for by the name, whatever link was on its line.
- **What is gone goes.** The call is taken out, its whole file is deleted, the server is mended in the commit that moves the call, or the call gets an address that the server has: no question is left, and the unit says "gone".
- **A file that is left out now** keeps its question.
- **A row about several calls** goes on to the next one when the first is gone.

## Later

- **A row about several calls when all of them are gone in one commit** (`place.rs:144`, `another_of_its_calls`). The question stays and stands at the old line of the second call, which is empty now or shows something else. The place is taken from the old row without a look at the new text. Looking for each of the calls as `call` does would settle it, and with whole lists the row could go. The question is one too many and not one too few, so it can wait.
- **A common name can keep a question that is settled.** You name this as a choice in the design file. After must-fix 3 it only happens when the own file has the name no more.

## How this was checked

- **20 stories** through a full inspection, a commit, a rescan and a full inspection again, five of them with two rescans. Each row had a unit of its own, and one unit had all rows.
- **Two checks of `places`** for cases 3 and 4, with lists written by hand.
- **Trial fixes for all four cases.** They change the results of these cases and of no other story.
- **Server tests:** 559 passed and none failed on this head (rescan, app and server, units, stop and resume, cockpit, comparison and cache).
- **Still running:** the same tests with the trial fixes, after I made the one for case 4 smaller. The result comes with the next commit of this file. The four cases themselves don't depend on it.
- **Not run:** a real model, the desktop app and the whole test suite.
