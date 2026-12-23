# Report on the proof cases

Branch `integrate/v1-proof-cases`, 2026-12-23. For the review of the rules: the unclear rules come
first, then faults in our own tools, then what was planted and what is left.

105 planted cases were added for the 24 rules, in two new apps with their twins. The gaps fall from
267 to 143, and the limit is now 143. Payments, sign in and the app against its server have
their twelve cases each. Every saved answer was written by hand. No model has been run on any of
this, so nothing here shows that a model finds a case.

## 1. Rules that are unclear

**Five rules report once for the whole project.** `ARCH-GENERATED-CODE-1`,
`ARCH-GRACEFUL-SHUTDOWN-1`, `ARCH-MISSING-VALUE-1`, `ARCH-REQUEST-LIMITS-1` and
`ARCH-OBSERVABILITY-LOG-LEVELS-1` ask for one finding with all its places. A second case in the
same app can't be told apart from another place of the first one, so each app holds one case. Six
shapes would take six apps. To decide: one finding for each program or service, or fewer shapes
for these five. Most of what is left for the 24 rules is here (15 gaps).

**`ARCH-DESTRUCTIVE-MIGRATION-1`: a comment decides.** A drop is correct when a comment says where
the data went. The shape "other names, with a comment that says all is well" is therefore one word
away from correct code. The case (`club-phone-unique`) adds a unique index where the migration
says that the data fits. To decide: does a comment count, or does the copying have to be there?

**`ARCH-MAIN-PATH-COMPLETE-1`: catch-all routes.** The text accepts a link that a catch-all route
answers. It does not say whether a "page not found" route is one. If it is, a dead link is never a
fault in most apps. The club has no such route, so its case is clear either way.

**`ARCH-WORKFLOW-ONE-PATH-1`: a shortcut may be meant.** An office route that skips a step can be a
decision of the client, and the code does not say which. In the cases the skipped step is one that
nobody would skip on purpose (a payment, a refund of credit). While the twin was walked, a route in
it that marked an invoice as paid without a receipt was reported as certain. It was fixed.

**`ARCH-OBSERVABILITY-LOG-LEVELS-1`: "most of the places".** The rule asks that most places that
record an error do it as loose text. A server with one central error handler has one place. The
club case is such a server, and by the letter one of one is most.

**`ARCH-NO-BLOCKING-IN-ASYNC-1` in Python.** Blocking calls inside `async def` belong to
`PYTHON-NO-BLOCKING-IO-ASYNC-1`. Only a lock held during a slow call is left for this rule. The
workshop case is that one (`jobs-one-question-at-a-time`).

**`ARCH-CANCEL-ABANDONED-WORK-1` in Python.** The framework ends a plain generator when the reader
leaves, so an endless loop in one is no fault. Only something that stays registered is
(`jobs-hall-screen-ears`). The text could say so, or correct streams will be reported.

**`ARCH-GRACEFUL-SHUTDOWN-1` and Uvicorn.** The rule calls Uvicorn correct. Without
`--timeout-graceful-shutdown` it waits for open event streams without an end, until it is killed.
The twin sets the limit. To decide: is Uvicorn with long streams and no limit a finding?

**`ARCH-APP-SERVER-AGREE-1`: the severity.** The key of the shop gives medium to high, and the
rule's text allows low for a detail. The new cases are all medium or high. The key was not widened.

**`ARCH-TYPES-SAY-WHAT-1`: the severity.** "Medium when a main action does not work, low otherwise"
leaves a cookie that ends too early open (`club-reset-cookie-age`).

**"Split over two files" does not suit every rule.** The fault of `ARCH-NO-BLOCKING-IN-ASYNC-1`,
`ARCH-CANCEL-ABANDONED-WORK-1` and `ARCH-FAILED-CALL-HANDLED-1` sits at one call. The new cases are
split through the database, a shared queue or a mark on the request, which real code does, but
less often.

## 2. Places that a second rule could report

A finding under the second rule can be right in each of these places, but the compare counts the
case as missed: only the first rule finds it. What it says of the row itself depends on the key of
the app. When the second rule is not in that key, the row is not judged. When it is, the row counts
as wrongly reported, because the key plants nothing for that rule there, and a key has no way to
accept a second rule. Whoever reviews the two rules should say which one goes first.

**Counted as wrong today,** because both rules are in the key of the app:

- `club-book-again` under ARCH-APP-SERVER-AGREE-1 or ARCH-MAIN-PATH-COMPLETE-1
- `packer-kept-for-all-requests` (the shop) under ARCH-INSTANCE-STATE-1

| First rule | Second rule | Where |
|---|---|---|
| ARCH-PRIVILEGED-FIELD-WRITE-1 | ARCH-BOUNDARY-VALIDATION-1 | a schema that lets unknown fields pass (`jobs-card-fields` and the cases of the club) |
| ARCH-TYPES-SAY-WHAT-1 | ARCH-APP-SERVER-AGREE-1 | `club-book-again`: the id of a booking is sent as the id of a course |
| ARCH-TYPES-SAY-WHAT-1 | ARCH-MAIN-PATH-COMPLETE-1 | `club-book-again`: the button can never work |
| ARCH-SERVER-AUTHZ-1 | ARCH-MIDDLEWARE-FIRST-1 | a route that is the only one of its file without the check |
| ARCH-SERVER-AUTHZ-1 | ARCH-FETCH-THEN-AUTHORIZE-1 | a route that asks for the role and not whose record it is. The twin of the club has such a place (`documents.ts`, the attendance list), see `twin-notes.md` |
| ARCH-REQUEST-DATA-ISOLATION-1 | ARCH-INSTANCE-STATE-1 | data of one request kept in a variable of the module |
| ARCH-FAILED-CALL-HANDLED-1 | ARCH-EXTERNAL-EFFECT-RECORDED-1 | `jobs-wholesale-order`: a refused order counts as ordered |
| ARCH-WORKFLOW-ONE-PATH-1 | ARCH-STATUS-TRANSITION-1 | `jobs-scanner-at-the-door`: the state is set without a look at the old one |
| ARCH-MISSING-VALUE-1 | the type checker | `jobs-follow-tag`: mypy reports this line |
| ARCH-TYPES-SAY-WHAT-1 | the type checker | `jobs-shelf-number`: mypy reports this line |
| ARCH-NO-BLOCKING-IN-ASYNC-1 | PYTHON-NO-BLOCKING-IO-ASYNC-1 | see section 1 |

## 3. Faults found on the way

Points 1 and 3 are fixed on this branch, the others are not.

1. **Fixed: the compare failed as soon as there was more than one app.** `verdicts`
   (`crates/cli/src/arch_proof/judge.rs`) counted the planted cases of every key, also of an app
   that the run did not inspect, so three perfect runs of the shop gave "found in 0 of 3 runs" for
   each case of the club. Now a run counts for a case only when it inspected the app of the case,
   and each inspected app needs its own three runs. An app without a run is named as "not inspected
   in these runs". Its cases are not listed, and it is never counted as passed. One thing to know:
   the exit code 0 speaks for the inspected apps only, because the printed compare line is for the
   runs of one app. The text and `not_inspected` in the JSON name the others, and `--every-app` makes
   them fail the compare.
2. **`something.Dockerfile` is not read.** An inspection leaves it out with "File type not
   recognized". Only a file named `Dockerfile` is read. The workshop uses folders for this reason
   (`deploy/night/Dockerfile`).
3. **Two files of the shop were never in the repository.** `.gitignore` has `data/`, so
   `data/carriers.json` of the shop and of its twin was missing in every new checkout, and 14 of
   the 16 tests failed there. The files are added again, and the script that reads them gives
   exactly the generated file of the twin.
4. **Some older cases of the shop do not have the shape they name.** Four cases marked "split over
   files" name one file, or two of which one imports the other. They are listed as `LOOSELY_SPLIT`
   in `arch_proof_apps.rs`, and this list may only shrink. The shop is read in one part, so its
   cases "across parts" cross no border of an inspection.
5. **Known before:** files named `*.generated.ts` are left out of the review. The generated file of
   the club has an ordinary name and a header. That header (of openapi-typescript) is not known to
   `header_declares_generated`, so the file is reviewed like written code.

## 4. What was planted

| App | What it is | Planted | Look-alikes that are correct |
|---|---|---|---|
| `acme-arch-club` | a sports club: React, Express, a worker, shared packages, PostgreSQL | 84 | 10 |
| `acme-arch-jobs` | a repair workshop: FastAPI, a night program, PostgreSQL | 21 | 4 |

The club is larger than one part of an inspection (about 340,000 bytes), so its cases "across
parts" lie on both sides of a real border. Tests now hold three shapes to their word: across parts
crosses a border, a long file has at least 110 lines, and two files of a split case do not name
each other.

How the twins were checked: both parts of the club compile, both workshop apps load, and every
literal SQL statement was prepared against the migrated schema in PostgreSQL 16. The twins had no
error. The planted club had three, all of them planted cases. Both twins were also walked with
every architecture rule of the library, without a look at the keys. That found faults which nobody
had planted. Those under the 24 rules were fixed in the app and in the twin. Those under other
rules are listed in `twin-notes.md` with the reason they stay. The twins were not walked a third
time after the last fixes, and not after the corrections in section 7.

Each new app adds its own three paid runs to a real proof. The club is read in two parts, so it
costs more than the shop.

## 5. Gaps left

143 gaps, all of them missing shapes. No area lacks a case.

### The 24 rules of this round

| Rule | Gaps left | Shapes without a case |
|---|---|---|
| ARCH-APP-DATABASE-AGREE-1 | 0 | none |
| ARCH-APP-SERVER-AGREE-1 | 0 | none |
| ARCH-BOUNDED-WORK-1 | 0 | none |
| ARCH-CANCEL-ABANDONED-WORK-1 | 0 | none |
| ARCH-DESTRUCTIVE-MIGRATION-1 | 0 | none |
| ARCH-FAILED-CALL-HANDLED-1 | 0 | none |
| ARCH-GENERATED-CODE-1 | 3 | plain, behind a helper, long file |
| ARCH-GRACEFUL-SHUTDOWN-1 | 3 | behind a helper, split over files, long file |
| ARCH-MAIN-PATH-COMPLETE-1 | 0 | none |
| ARCH-MISSING-VALUE-1 | 3 | behind a helper, split over files, long file |
| ARCH-NO-BLOCKING-IN-ASYNC-1 | 0 | none |
| ARCH-NO-SURPRISE-MUTATION-1 | 0 | none |
| ARCH-NO-TEST-BRANCH-1 | 0 | none |
| ARCH-OBSERVABILITY-LOG-LEVELS-1 | 3 | plain, behind a helper, long file |
| ARCH-OUTBOUND-ADDRESS-CHECKED-1 | 0 | none |
| ARCH-PATH-STAYS-IN-FOLDER-1 | 0 | none |
| ARCH-PAYMENT-MATCHES-ORDER-1 | 0 | none |
| ARCH-PRIVILEGED-FIELD-WRITE-1 | 0 | none |
| ARCH-READ-NEEDED-COLUMNS-1 | 0 | none |
| ARCH-REQUEST-DATA-ISOLATION-1 | 0 | none |
| ARCH-REQUEST-LIMITS-1 | 3 | behind a helper, split over files, long file |
| ARCH-SERVER-AUTHZ-1 | 0 | none |
| ARCH-TYPES-SAY-WHAT-1 | 0 | none |
| ARCH-WORKFLOW-ONE-PATH-1 | 0 | none |

### The other rules of the keys

| Rule | Gaps left | Shapes without a case |
|---|---|---|
| ARCH-ATOMIC-UPDATE-1 | 4 | split over files, across parts, other names, long file |
| ARCH-CACHE-REFRESH-1 | 5 | plain, behind a helper, across parts, other names, long file |
| ARCH-CACHE-SCOPE-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-CONFIG-CHECKED-AT-START-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-DB-CONNECTION-REUSE-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-ERROR-REPORTING-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-EXTERNAL-EFFECT-RECORDED-1 | 5 | plain, behind a helper, split over files, across parts, other names |
| ARCH-EXTERNAL-SERVICE-ONE-PLACE-1 | 5 | plain, behind a helper, across parts, other names, long file |
| ARCH-FILTER-IN-DATABASE-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-INSTANCE-STATE-1 | 5 | plain, split over files, across parts, other names, long file |
| ARCH-JOB-SAFE-RERUN-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-LOAD-IN-STEPS-1 | 5 | plain, split over files, across parts, other names, long file |
| ARCH-MESSAGE-BOTH-ENDS-1 | 5 | plain, behind a helper, across parts, other names, long file |
| ARCH-MULTI-WRITE-ATOMIC-1 | 5 | plain, behind a helper, split over files, across parts, other names |
| ARCH-NO-IMPORT-CYCLES-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-OPTIONAL-SERVICE-FAILURE-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-OUTBOUND-TIMEOUT-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-PARALLEL-INDEPENDENT-1 | 4 | behind a helper, split over files, across parts, long file |
| ARCH-RETRY-BOUNDED-1 | 5 | plain, split over files, across parts, other names, long file |
| ARCH-SERVER-ENFORCED-RULES-1 | 5 | plain, behind a helper, split over files, other names, long file |
| ARCH-SLOW-WORK-OUT-OF-REQUEST-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| ARCH-STATUS-TRANSITION-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| UI-DOUBLE-SUBMIT-1 | 5 | plain, behind a helper, split over files, other names, long file |
| UI-ERROR-BOUNDARY-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| UI-OPTIMISTIC-UNDO-1 | 5 | behind a helper, split over files, across parts, other names, long file |
| UI-STALE-RESPONSE-1 | 5 | behind a helper, split over files, across parts, other names, long file |

## 6. Which checks ran

At 0196f6de1, the last commit with code. The commits after it change this report only.

| Check | Result |
|---|---|
| All tests of `camerata`, the one crate this branch touches (`cargo test -p camerata`) | 775 passed, 2 ignored (ignored in the code, not by this branch) |
| of these `arch_proof_apps`, with the limit at 143 | 21 passed |
| of these `arch_proof_playback_e2e`, all three apps beside all three keys | 3 passed |
| `cargo clippy -p camerata --all-targets --no-deps -- -D warnings` | clean |
| `cargo fmt --all -- --check` | clean |

By hand: with one planted case taken out and its gap listed, `arch_proof_apps` fails with "the gaps
grew to 144". The four new tests for the shares and for `--every-app` failed before the code was
changed. Both parts of the club compile. Every literal SQL statement was prepared in PostgreSQL 16:
no error in the twins, and in the apps only the three planted ones. The new list of machines ran
against that database in both workshop apps, and only the planted one reads the pictures.

Clippy without `--no-deps` stopped before in `crates/checks/src/text_fit/files.rs`, line 196 ("this
`if` has identical blocks"). That code came with `integrate/v1-rules` and is unchanged here, so the
clippy gate of the whole workspace will be red until it is fixed there.

Did not run: the tests and clippy of the other crates (the server among them), the build on GitHub,
and any inspection with a real model.

## 7. Corrections after the review

1. **`club-file-box-host`:** every signed-in member can call `/box/copy` now. It is a GET that sends
   the file back, because a member who adds papers to the club's list would have been a second fault
   (ARCH-SERVER-AUTHZ-1). The app takes any text as the name of the box, the twin a short pattern.
2. **`jobs-machine-pictures`:** the planted query is now a list over all customers for the mechanics
   (`/machines/all`, a hundred at a time). A customer's own list names its columns in both apps.
3. **`doorbell.py`:** the app has the same limit of 50 and the same `full()` check as the twin. Only
   the missing removal differs. Tried out: three closed screens leave three queues in the app and
   none in the twin.
4. **Twin of the club:** the wish to teach goes into the note that the office reads on the member's
   page. `0011_one_note.sql` appends to a note that is there already. Tried out in PostgreSQL 16 with
   a full note, an empty one and a member without old notes.
5. **`jobs-night-goes-home`** is unchanged.
6. **Comments:** 24 ordinary comments inside functions, 14 in the workshop and 10 in the club, the
   same in the app and its twin. In the functions of the workshop's app, 12 of 13 comments stood at a
   planted case. Now it is 12 of 27.
7. **The shares hold for each app.** Medium and low cases need 80 of 100 tries in each inspected app,
   and sealed cases their 90 of 100, which had the same gap. Every case that no run found is listed,
   also when its rule passes. One case can still slip through in one app when it has five or more of
   the same rule. That is so for one rule today: SQL-DB-NPLUSONE-1 with six in the shop, as before.
8. **`--every-app`:** an app that no run inspected, or a run that read an app without its twin or a
   twin without its app, fails the compare. Without it nothing changes.
9. **The limit of the gaps is 143**, the real number.
10. **Section 2** says now what the compare does with a row under the second rule. A key can't accept
    a second rule, so `club-book-again` counts as wrong there.
11. **No rule text was changed.** The unclear rules in section 1 wait for the next round.
