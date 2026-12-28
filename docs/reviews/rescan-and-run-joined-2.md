Cloud review (rescan and run joined)
Head: 1b01cc3aaa817c4c14634e2932aa636bdd196deb
VERDICT: CHANGES

**Both must-fixes of the last review are closed in their scenarios, and the new tests fail without them.** The first repair is right. **The second one goes too far in one place:** a unit can now say "gone" while the report still asks about its own finding. **And I found a loss that I had missed before.** It is older than these two commits: the row about a name that the app reads goes without a word when the line that reads it is written anew.

Read: `b094392ad..2d508dce7`, two commits. Its tree is the same as the one of the head above. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

### 1. A real difference goes when its line is written anew and shows no address (`app_server/earlier.rs:79`, `where_it_stands`)

This is not from the two commits. I missed it in my earlier reviews, and it belongs to the same promise: a rescan drops no difference that is still there.

**Scenario.** `src/api.ts` calls `GET /api/orders/late`. `src/page.ts` reads `order.due` from the answer, and the server doesn't send `due`. The row stands in `src/page.ts`, where the name is read. The brief tells the reviewer to do that and says that it is often another file than the call. One commit turns `show(order.due);` into `show(order.due, "EUR");`.

| | Report | Unit of this row |
|---|---|---|
| Full inspection before | The app reads what the server does not send | |
| **Rescan changes** | **No row** | **"gone"** |
| Full inspection of the same commit | The row is back | |

The same happens when the line is only indented and wrapped. When a line is added above it, the question stays, as it should.

**Wrong.** Nothing was mended. The difference is lost from the report, and the unit says that it was fixed.

**Cause.** When the quoted line isn't in the changed file any more, `where_it_stands` looks for a line with the last word of the call's address. A line that only reads a name has none, so the code takes the call for gone. The same function also drops a call whose address stands in another file: `await api.post(paths.remind);` becomes `await api.post(paths.remind, {});`, and the result is "gone". So does one that ends in a word behind a value, such as `` `/api/orders/${id}-report` ``. These two I ran on the function alone.

**Fix.** Drop a row only when the rescan can tell that it is gone.

- **A row that stands where a name is read** (its text says "The call is in"): look for the nearest line that has the name (`entries::spells_name`), before the line with the address. It is gone when no line of the file has the name. I ran this: the question stays in both cases above, at the right line. The unit reads "not rechecked". And the row still goes when the name is no longer in the file.
- **A row that stands at the call:** when neither the quoted line nor the address is in the file, let `add` decide, because it has the lists of this rescan. The list of the file has a call with the same method and address: the question stands at that line. The list is whole and has no such call: it is gone. Otherwise the question stays. I didn't build this part.

**For the test:** the two changes of `src/page.ts` and one that takes the name out, plus the call with `paths.remind`.

### 2. A unit says "gone" while the question about its own finding is open (`app_server/earlier.rs:101`, `may_be_about`)

**Scenario.** `src/page.ts` holds the call and, one line below, `link("/orders/1", order.due)`. The row stands at the second line, because `due` is read there. A commit writes that line anew, and nothing is mended.

| | |
|---|---|
| Report of the rescan | A question about this difference |
| The unit | "gone" |
| Full inspection of the same commit | The row is back |

**Wrong.** The unit reports a fix that isn't there. Before `2d508dce7` it said "not rechecked" here.

**Cause.** The recorded line has an address, `/orders/1`, and it isn't the one of the call. So the text says that the question must be about something else. The same happens in these cases, which I ran on the function alone. In each the new line is `api.post("/api/orders/remind")`:

| Recorded line | Result |
|---|---|
| `api.post("/api/orders" + REMIND)` | taken for another call |
| `` api.post(`/api/orders${REMIND}`) `` | taken for another call |
| `api.post(url("/orders", "remind"))` | taken for another call |
| `` api.post(`${ORDERS}/remind`) `` or `api.post(ORDERS_REMIND)` | right, it stays open |
| An address with a value in it, or a masked key behind it | right, it stays open |

A line cut inside its address would be taken for another call too, but the comparison saves its lines whole.

**Fix.** Don't judge by the words of the line. Ask the inspection that the unit was made from (`source.inspection_id`): a question is about another finding when that inspection has another row for the same repository, file and rule with the same quoted line. In any other case the finding stays open, also when that inspection is no longer saved. `lib.rs:4213` has the saved inspections at hand. I ran it: the scenario above reads "not rechecked", and your end to end test with the neighbour still reads "gone".

It also closes the other side of the same guess. Today a settled `GET /api/orders` stays "not rechecked" beside a question about `PUT /api/orders/{}`, because both end in `/orders`. So does a settled `/api/invoices/remind` beside `/api/orders/remind`.

**For the test:** `retest_verdict_takes_no_question_about_another_call_for_the_findings_own` has to give the unit its inspection. It is the only one of the 158 tests about these parts that fails with my trial fix.

## Your questions

### 1. No entry in `held_against`: it can't happen

`has_settled` and `held_against` read the same lists, and `calls` leaves out no call of a list that can be read. So each call that `has_settled` looks at has its entry.

- **Two calls on one line** share one place, and then both have to be held against the right server. In doubt the question stays.
- **A repository name in other letters:** the list of the file isn't found then, or the name of the server doesn't match. The question stays both times.

It is safe today only because both read the same lists. If you want it safe by itself, ask that there is at least one entry too. That is a note, not a must-fix.

### 2. The server in the text: right

- **Every row without `compared_with` has the sentence.** Only a missing address can have no closest one, and its text always begins with "The app calls ... The server in X has no such address." A wrong method and a missing name always have the other place beside them.
- **As a question, and as a question for the second time,** the server is still read.
- **A person's edit** is kept beside the row and isn't in the text that the rescan reads. The group review doesn't write the text.
- **A changed headline** doesn't matter, because only the text behind it is read.
- **A text that was written anew** without the sentence gives no server, and then the question stays. I ran that.

### 3. "Gone" although the question is about it: yes

See must-fix 2.

### 4. The two scenarios and the tests

- Both scenarios of my last review now end right. Your two end to end tests cover them.
- **Without the check of the server,** `only_the_server_that_the_row_names_settles_it` and `a_difference_with_another_server_is_not_settled_by_the_one_that_was_read` fail.
- **Without `may_be_about`,** the unit test in `remediation.rs` and `a_unit_is_told_that_its_finding_is_gone_beside_a_question_about_another_one` fail.
- The scripted review of the groups now ends, so the tests about units no longer pass for the wrong reason.

## Later

Nothing new. The two points of my last review are open points 15 in `docs/design/rescan-one-story.md` now. The one about a name that is read in another file says that the question stays and only shows more. That is true only while the reading line stays as it was, see must-fix 1.

## How this was checked

- **My own cases:** six stories with a name that is read away from its call, each with a full inspection, a unit, a rescan and a full inspection again, with and without the trial fixes. Twelve lines for a unit beside its own question and four beside a neighbour's. One missing address with five texts.
- **Server tests at this head:** the 547 about rescans, app and server, units, stopping and the baseline of a rescan. All pass.
- **With both trial fixes:** 158 about the rescan of app and server, the comparison and the units. 157 pass, and must-fix 2 names the other one.
- **Not run:** the full server suite, the CLI tests and the UI tests.
