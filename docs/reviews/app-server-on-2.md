# Cloud review (app and server comparison on, second look)

Head: fd825e88bdbd9353fd965d74463f928297f3d0d4

VERDICT: APPROVE

Read: `git diff d6afecff fd825e88b`, that is 7b51bdf55, 5e1e06699 and fd825e88b with their messages. The
merge d6afecff only brings in work of other pull requests. Run with made-up code: 27 whole inspections
with a scripted agent, 4 of them resumed twice, the pairing and the texts on their own and the signs on
some 100 pieces of code. No model was asked.

All five must-fixes are solved, and each has a test that fails without it. No new must-fix. One hole in the
key of a stored answer and one thing about the short list should be known before the merge: both are under
Later, because they are rare and no check is lost by them.

## Must-fix

None.

## 1. The five must-fixes

I built the head once more with a switch for each fix that turns it off again, then ran the 775 tests
around it. With no switch all pass.

| Must-fix | Solved | With the fix turned off |
| --- | --- | --- |
| 1. Unknown server, rule reads clean | yes | 2 tests of `signs` fail. Without the note on the record 2 tests of `stage` fail |
| 2. Fix names a field of another record | yes | 4 tests of `fields` and `rows` fail |
| 3. Empty list of the server reads clean | yes | `an_empty_list_beside_the_code_of_a_server_leaves_its_calls_open` fails |
| 4. A refusal locks a paid inspection | yes | `a_step_that_breaks_again_on_a_resume_is_given_up_without_a_failed_part` fails |
| 5. The red list test when joined | yes | 3 tests of `shortlist_tests` fail. `rule_fit_list` passes here and in both joins |

What the whole inspections show:

- **1.** The Go server of the first review is now compared and its difference is a row. Of the servers I had
  tried, only a Play `conf/routes` file is still not seen, and then the list is asked for all the same,
  because it is a left-out file. A server in Elixir or one marked as generated leaves the rule
  "not reviewed". No run without a comparison reads clean any more.
- **2.** None of the four rows of my table names the wrong field as the fix. Each says that the name is not
  there, gives the like-named field as a hint and asks for one real answer first.
- **3.** The empty list gives "1 call could not be compared with the server" in place of clean.
- **4.** A client run whose check is refused is held once. After the first resume it is complete, the
  difference stays "not confirmed" with the reason and the export goes on to the PDF. The same holds for a
  check that breaks. Each later resume tries it again, so a passing fault still gets its answer.
- A stop at the spend limit is not given up. It stays incomplete until the limit is raised, as it should.

## 2. The short list and the stored key

**Measured** on every recorded fault, in its own words, with this head's library: once with the scoring and
the eighth place of the state I reviewed, once with the new ones.

| Faults | Number | Before | Now |
| --- | --- | --- | --- |
| Test cases of the rules | 471 | 427 have their rule on the list | 437 |
| Proof apps | 190 | 124 | 126 |

**No fault got worse than in the state I reviewed.** The ninth place does what it should: the fixed rule
takes nobody's place.

The length does cost some rules their place. It does not show above, because the fixed eighth place had cost
these five theirs already. Against the old scoring without the fixed rule (433 and 122) these get worse:

- `ARCH-APP-DATABASE-AGREE-1` / `tag-unique-by-its-making`
- `SQL-DB-NPLUSONE-1` / `export-reads-the-lines-of-each-order`
- `ARCH-SERVER-AUTHZ-1` / `team-api-checks-no-role`
- `ARCH-DESTRUCTIVE-MIGRATION-1` / `club-booking-note-shorter`
- `ARCH-FAILED-CALL-HANDLED-1` / `club-federation-figures`

More are won than lost, so the length is worth it.

**The key** is right in the main path. The listed rules are part of it, a rule that an older build chose
stays chosen and "no rule fits" is asked again. It has one hole, see Later 1.

## 3. The Later points that were taken along

Done: the list says "nothing to compare" where the record said "on", the fixed place costs no other rule its
own and a place that one name has is not listed for a second. Half done:

- "No rule fits" of an old list: Later 1.
- One plain value as the whole answer (`{ ok }`) still weakens a missing name: Later 4.

## 4. With the switch on

- **Incomplete:** nothing new. The only way to an incomplete run is a check that fails for the first time,
  and one resume ends it.
- **Cost:** an app without a server and a server without an app ask for no list. A tool in a server's
  language that makes one call of its own now pays for the lists of every part (Later 2). The estimate holds
  that and errs high, so nobody is surprised by it.
- **Wrong claims:** none found in what a client reads. "There was nothing to compare: no call to a server of
  this inspection was seen" was true in each run that had it. A high row still needs a person's decision
  before the export, as any other. Two texts say a little more than the code shows (Later 3 and 4).

## 5. The joins

The branch holds the base's work with its own commits, the base holds it as one squashed commit. The tree
of f6614bb1b is the same as that of 819c5bc5d, which is already in this branch. So the conflicts are of
form only.

| Join with | Conflicts git reports | Answer |
| --- | --- | --- |
| f6614bb1b | `rule_fit/judge.rs`, `rule_fit/rounds.rs` | take this branch's side of both. The result is this head's tree to the letter |
| 7228a2d5f alone | the two above, `crates/ui/src/cockpit/scan/exports.rs`, `docs/USER_GUIDE.md` | join f6614bb1b first, then none is left |

Join in that order: f6614bb1b first and 7228a2d5f after it. Both change `run/compare.rs`,
`docs/TECHNICAL.md` and `docs/USER_GUIDE.md`, and git joins these by itself. The one place where the code
of both meets is the extra argument of `second_attempt::next` in `run/compare.rs`, and it is right. The
joined server and `rule_fit_list` build, and the tests of the comparison, the judge, the agent finder, the
decisions and the export panel pass there, apart from those this container cannot run. I did not build the
app's UI in the join. Nothing of the join was pushed.

## Later

1. **"No rule fits" of an old list can still come back, by the second question.** `rounds.rs` line 261:
   `again()` takes any stored reply under the older key, and only `first()` looks at what it says.
   Shown on the keys, with an old reply "no rule fits" in the store:
   - The new first reply names two rules for the item. The second question then reads the old reply.
   - The new first reply leaves out one item of two, and that item was asked alone before. The same.

   The row then keeps its made-up name by a "no" that was said of another list. It needs an inspection
   begun by an older build, resumed on this one, with an unclear new reply, so it is rare. Fix: use the
   check `still_says` in `again()` too, and give `an_answer_that_no_rule_fits_does_not_outlive_its_list`
   a second case for it.
   Also from reading, not run: a second reply that was saved with a question number but without the listed
   rules is not found by `older_key`, so it is asked and paid once more.
2. **Too much counts as a server.** These have none: a Python script with `client.get('/orders/' + id)` to a
   service elsewhere, `class LogHandler`, `struct CtrlCHandler`, a script test with a variable `req`, one
   Python file at the top of a web app and `express` among the `devDependencies`. The lists are then asked
   for. For the first four the saved record gives the reason "the inspected code shows a server", which is
   not so. The client's text only says that calls could not be compared.
3. **A known wrapper beside other fields is taken as certain.** The app reads `title` and the server sends
   `from`, `to` and `body.title`: the row says that the answer holds `title` one level deeper and offers
   `body.title` as the fix. The same for `id` beside `type` and `data.id`. The second look reads the code,
   so a wrong row is unlikely. Ask that nothing but plain extras (`ok`, `status`, `error`) stands beside
   the wrapper.
4. **One plain value still hides a missing name.** The server sends only `{ ok }`, the app reads `id`: the
   row says that the code "does not show whether `id` stands inside it".
5. **Script servers that are still not seen:** `app.use('/orders', ...)` with `app.listen`, a Fastify plugin
   that calls `f.get`, a typed `lambdaHandler` in a plain folder, Meteor methods, gRPC and WebSocket
   servers. Calls not seen: `alova`, Unity's `UnityWebRequest` and a helper of one's own
   (`load('/orders')`). With one of these as the only end nothing is compared. The rule then says so and
   does not read clean.

## What I ran

- `camerata-server` lib tests at this head: `app_server::` 196 passed, `rule_fit::` 87, `app_database` 30,
  `feature_flags` 14, `second_attempt` 10 and `two_ends` 3.
- `preflight`: 54 passed and 4 failed. `run_store`: 411 passed and 12 failed. `inspect_agent_finder_e2e`:
  2 passed and 11 failed. These are the same ones as in the first look. They need a download that is
  blocked here or a user that is not root.
- In the join with both: `app_server::` 196, `rule_fit::` 87, `app_database` 30 and `two_ends` 3 passed.
  9 tests about the agent finder, the PDF and the rule snapshot failed there. The same 9 fail at this head
  without the join.
- `rule_fit_list` at this head and in the join: passed.
- For the PDF, Typst could not be downloaded. So I saw the export pass or stop at each gate before it, and
  I read the client's result from the code and the author's tests, not from a finished package.
