Cloud review (more accurate findings)
Head: 68d621a63b3b4d2fee910f79e9f0b18b24820824
VERDICT: CHANGES

Compared with `b25f94f3a` ("the base" below). Each input was run as a throwaway test on the head and on
the base; none of that code is pushed. Paths are under `crates/server/src/`.

The rule in the examples is a choice rule (`decision`) with the accepted ways `services` and
`components`, whose text names a fault ("Worth a note is ..."). The finder's census is a mix: three
places each. `SEC-TWO-1` is a plain security rule. "Floor" is the same rule as `decision_with_floor`,
with `services` as its default and an option `none` that is always wrong.

## Must-fix

### 1. Two different faults on one line become one row, and the text of one is gone

Input: two problems at `src/a.rs:2` with the same quote, both cited to the choice rule, the line listed
under `components`:

| label | severity | title |
| --- | --- | --- |
| repeated request | medium | The component repeats the request of the orders service |
| missing owner filter | critical | The request returns the orders of every customer |

- Base: two rows, `AI-REPEATED-REQUEST` medium and `AI-MISSING-OWNER-FILTER` critical.
- Head: one row under the choice rule, critical, with the text "The component repeats the request ...".
  "The request returns the orders of every customer" is nowhere in the report. The same happens with
  high and high, and with critical and low.

Place: `mark_named_faults` (`ai_audit/agent_finder/run.rs:721`) puts both problems under one rule id.
`dedup_findings_keep_max_severity` (`ai_audit/finding_merge.rs:489`) then takes them for one finding,
because path, line, rule and quote are equal, and keeps the first text with the higher severity.

The base does the same to two problems of a plain rule at one line, so the merge is older. New is that
problems which had names of their own now run into it. Either the merge keeps two problems with
different labels or titles from one finder pass apart, or it carries the text of the second along.

### 2. A fault moves from the rule it breaks to the choice rule

Input: one problem, high, "The route has no owner check", with a label of its own (or the choice rule's
id as label), cited to the choice rule and to `SEC-TWO-1`, at a place listed under an accepted way.

- Base: the row stands under `SEC-TWO-1`.
- Head: it stands under the choice rule; `SEC-TWO-1` is only in `also_matches`.

With the shipped library: a high problem cited to `ARCH-EXPAND-CONTRACT-1` and
`ARCH-DESTRUCTIVE-MIGRATION-1` lands under `ARCH-EXPAND-CONTRACT-1`, whose own text says that such
changes are reported by `ARCH-DESTRUCTIVE-MIGRATION-1` "and not again here". The same goes for
`ARCH-API-DTOS-1` with `ARCH-BOUNDARY-VALIDATION-1`, and for `ARCH-WORKFLOW-ONE-PATH-1` with
`ARCH-SINGLE-SOURCE-LOGIC-1` or `ARCH-STATUS-TRANSITION-1`.

Place: `mark_named_faults`, `run.rs:721`. `otherwise` already finds the other cited rule under which the
problem belongs, but it is used only to compare severities. When there is such a rule, the problem
should not be marked; the mark is for problems that would end up under a made-up `AI-` id.

### 3. A named fault still becomes a deviation and ships as medium

Input, shipped library: a problem that the finder rates critical, cited to and labeled with
`ARCH-EXPAND-CONTRACT-1`, at a place that uses the accepted way that is not the default.

| what the census says | row | ships as |
| --- | --- | --- |
| a mix, so the standard is the rule's default | deviation | medium |
| most places use the default | deviation | medium |
| all places use the other way | defect | critical |

The same for `PROC-MIGRATION-ROLE-GRANTS-1` and `ARCH-UTC-TIMESTAMPS-1`; `ARCH-WORKFLOW-ONE-PATH-1`
ships as high instead of critical. A `decision` rule with an observed standard (5 places to 1) does it
as well: critical ships as medium.

Place: the loop in `mark_named_faults` starts with `if !leaves_rule(...) { break; }`. At a place that
departs from the standard `leaves_rule` is false, so the problem is never marked, and `tag`
(`conventions.rs:650`) makes it a deviation, whose severity is capped.

The base rates these cases the same, so this is not a step back. But it is the fault the branch sets out
to remove: `docs/TECHNICAL.md` says of such a problem "It stays a fault and never becomes a deviation
from the standard, whose severity stops at medium", and the branch itself now holds that a place which
only differs from the rule's default is right. The mark has to be decided before, or apart from, the
question whether the place departs. No test covers it: all of `named_faults.rs` uses `decision` rules
and places that do not depart.

### 4. A shortened quote can join two calls on one line

All of these were held for a decision on the base and are accepted on the head, although the code does
not say what the quote says:

| code (one line) | quote |
| --- | --- |
| `app.route("/public/items", get(list_items)).route("/admin/purge", post(purge_everything))` | `app.route("/public/items", ... post(purge_everything))` |
| `[allow("visitor", "read-own-orders"), allow("admin", "delete-every-order")]` | `allow("visitor", ... "delete-every-order")` |
| `[("visitor-role", "read own"), ("admin-role", "delete everything")]` | `("visitor-role", ... "delete everything")` |
| `<input name="email-address" type="text"> <input name="secret" type="password" autocomplete="off">` | `<input name="email-address" ... type="password" autocomplete="off">` |

The first says that a public route purges everything. The finding would carry it as checked evidence.

Place: `ends_in_gap` (`onboard/evidence_check/quote_place.rs:239`). It ends a part only at `;` or `}`. A
`)` or `]` in the gap that closes what the part opened ends it just as well (the first three). The
fourth needs a `>` in markup, or no gap across `> <`.

### 5. A place that is always wrong loses its only row

Input, floor rule: places 1 to 3 `services`, 4 and 5 `components`, 6 `none` (always wrong). One problem
of `SEC-TWO-1`, medium, "The routes are long", spans lines 4 to 6 and is also cited to the choice rule.

- Base: that problem, and a row of the choice rule at line 4.
- Head: only that problem. No row says that line 6 uses a way that is always wrong; the place is left
  only in the convention record.

Place: `departing_listed_option` (`conventions.rs:161`) takes the first departing option in the order of
the options, here the accepted `components`. The row made for it is then dropped by
`only_differs_from_default` (`conventions.rs:544`), while the problem counts as covering line 6. An
option that is not accepted has to win over an accepted one, or the filter has to look at every place
in the row's lines.

### 6. Guards that no test needs, and that lose or misrate a problem when they break

Each guard was switched off on its own and 641 tests around it were run (finder run, brief, evidence
check, choice rules, conventions, day of the inspection, workbook). All stayed green without:

- **Dots right before a name are code** (`is_code` in `split_at_gap`, `quote_place.rs`).
  `dots_in_front_of_a_name_are_code` passes without it, because its quotes are held for other reasons.
  An input that needs it: code `createOrder(customer, { where: 1, input, approvedByAdmin: true });`,
  quote `createOrder(customer, { ...input, approvedByAdmin: true });`. Held today, accepted without it.
- **A named fault is no deviation** (`tag`, `conventions.rs:733`, and the named fault branch of
  `row_status`, `conventions.rs:203`). This is the promise of point 3.
- **`mark_named_faults` for the findings of the joints pass** (`run.rs:1374`).
- **A problem labeled with another adopted rule is not marked** (`of_another_rule`) and **the severity
  comparison takes the next cited rule** (`otherwise`), both in `mark_named_faults`. These two decide
  point 2.

## Later

- `ends_in_gap`: a gap may hide a negation. `if (request.user && ... request.user.isAdmin) throw ...` is
  accepted for `if (request.user && !request.user.isAdmin) throw ...`. The same for the first branch of a
  ternary: `return isOwner(user, order) ? ... denyAccess(user);`. The gap is at least visible in these.
- `names_a_fault` (`choice_rules.rs:145`) asks whether the rule names any fault, not whether it names this
  one. 60 of the library's 144 choice rules match. So a problem that has nothing to do with the named
  fault stays under such a rule as well. The words are parts of sentences ("it is low" is in "it is
  lower"), and `CICD-SEMGREP-SECURITY-SCAN-1` names a fault in other words and does not match. A field
  in the rule would hold better than a list of phrases.
- Guards without a test that are small: the end of the lines named by the finding in `locate`
  (`is_close(p, named.1)`), the departure row of a way with a limit under a rule's default (no rule of the
  library reaches it today), the `has_trace` check in `mixes_of_accepted_ways`, and in
  `mark_named_faults` the checks for a discarded finding and for a rule that is no open choice.
- `standard_note` (`xlsx_export.rs:2165`): "N more places do it another way" is everything that neither
  follows nor departs. That also counts places that a reviewer ruled out and always wrong places that
  could not be checked.
- A fault that now keeps its rule had an `AI-` id in an older inspection. A decision that was made on the
  old row does not carry over to the new one.
- A shortened quote whose part is under 12 characters is held. Chinese and Japanese say much in few
  characters, so correct quotes are held there more often. Nothing is lost; it needs a decision.

## Tried without a finding

- Windows line ends and names with umlauts, in the finder run and in shortened quotes. A name that is
  cut in the middle is held.
- Finder replies without a census, with `null`, an unknown way, a count of zero, only the always wrong
  way, or a place that no longer exists. No problem was lost.
- Further places of a kept problem stay with it; a further place that is not in the file is held as a
  question.
- A rule whose highest severity is below the finding's: the finding keeps its own name and severity.
- Runs of an older build: a resume is refused by the build's pin, and a rescan reads every file again,
  because the prompt version is part of the key. Old and new rows do not mix.
- The day comes from the start that the run saved, also after a resume. A record that cannot be read
  names no day.
- 8,000 to 60,000 random texts and quotes: no panic.
- 30 more guards were switched off one at a time, and each has a test that fails without it: among them
  the end of a part at `;` and at `}`, the closeness to the named lines, comments of dots, the day, the
  filter on accepted ways with its kind and source, the "mix" rows and most of `mark_named_faults`.

## Tests run

On the unchanged head, for the two crates the branch touches (`camerata-server` and `camerata`):

| what | passed | failed | ignored |
| --- | --- | --- | --- |
| unit tests of `camerata-server`, one process per test | 10,383 | 4 | 6 |
| unit tests of `camerata`, integration tests of both (185 test programs) | 1,524 | 0 | 7 |
| doc tests of both | 4 | 0 | 0 |

The 4 failures come from the container of this review and are the same on the base: the checkout lies
under `/tmp` (1), the tests run as root with `/root` as home (1), and a process id that the test expects
to be gone counts as running (2). They are in `cli_agent_tests.rs`, `operator_path_tests.rs` and
`delete_tests.rs`, which the branch does not change. `cargo fmt --all --check` is clean. Clippy was not
run. No model was called.
