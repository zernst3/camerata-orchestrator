# Accurate findings

Tests of single rules, each with one planted fault and one correct look-alike, showed that the finder
misses almost nothing, and that the program then adds or moves rows wrongly. This page records the
decisions behind the five fixes. How the code works is in `docs/TECHNICAL.md`.

No fix changes a rule's text, its default, its kind or its severity limits. Each one has a test that
compares the findings before and after.

## 1. No low note at an accepted way when only the default speaks against it

A rule with several accepted ways gets a low row at each place that uses another way than the
standard. The row goes when the standard is nothing but the rule's default and the place uses a way
the rule accepts. The default is the standard only when no way holds two thirds of the places and
nobody chose one.

- **Rules with one right way and exceptions keep their rows.** For the kind `default_with_exceptions`
  the library says that a deviation is a finding even when it is done consistently. The fix covers the
  kinds `decision` and `decision_with_floor`. This keeps more findings. *Open for the owner:* whether
  an unmarked option of such a rule should be treated as an accepted way too.
- **An accepted way that has a limit keeps its row.** The library never calls it right without a
  condition.
- **A place that could not be checked stays a question.** Nobody showed that it uses an accepted way.
- **The ways in use stay in the report.** The record keeps every place. With no other row under the
  rule, the report has one "no convention" row with the count of each way, and it no longer says that
  the code follows the default with some exceptions.
- **A reviewer who accepts the default chose it.** The places that do it another way come back as
  departures.
- **A place that is always wrong keeps a row of its own.** One problem can cover accepted places and one
  that is always wrong. It used to get one row for all of them, named after the first way, so the row
  went with the accepted one. Now the wrong place has its own row at its own line, also when the other
  one stays. It has one without a standard too, and no ruling on the accepted ways takes it away. When a
  problem or a check reports exactly this place already, that row takes its place.
- **"N more places do it another way" counts places, not a difference.** It counts the checked places of
  an accepted way that have no row. A place whose row a reviewer ruled out and one that could not be
  checked are not among them.

## 2. A fault that the rule's text names stays under the rule

A finding cited to a rule with several accepted ways left the rule for an invented name whenever its
place used one of the ways. That also hit real faults of the rule, such as a component that repeats a
request the app already has in a service. The finding now stays when both sides say that it is one:

- the finder cited the rule and did not say `only_another_way`;
- the rule's own text names a fault. The program looks for the words the library uses for that ("the
  fault is", "worth a note", "it is low"), in the texts of the accepted ways. There is no list of rule
  names.

Decisions:

- **A text that names no fault changes little.** A finding with a label of its own leaves such a rule as
  before, and one written from the rule at a place that uses an accepted way is still held for a person.
  Written from the rule at a place that the finder listed under no way, it stays, because the finder is
  told to report code that uses none of the ways.
- **No finding is rated lower through this.** A rule can allow at most low. When the finding would end
  up less severe under the rule than under its invented name, it keeps the invented name. *Open for the
  owner:* whether the rule and its limit should win there.
- **A kept fault is not held.** The rule describes it, so there is no question for a person.
- **`only_another_way` under a name of its own is held** like the others, when at least one rule that
  describes a choice was on the finder's list. It is never thrown out there, because no rule can show
  that the way is accepted.
- **Rules of other kinds behave as before**, except those with one right way and exceptions (below).
- **A named fault is one wherever it stands.** Whether its place departs from the standard decides
  nothing about it. Before, a problem at a departing place shipped as a deviation, at medium at most, so
  a critical fault of `ARCH-EXPAND-CONTRACT-1` was critical or medium depending on what the rest of the
  code did. This also holds where the project chose a way. The rule's own maximum stays. Such a problem is
  listed with the problems and no longer among the departures. A place that only uses another way has the
  finder's `only_another_way`, or a rule that names no fault, and stays a deviation.
- **A rule with one right way and exceptions needs a statement of its own.** Under these rules
  (`default_with_exceptions`, 134 of the library) a problem at a departing place counts as a departure from
  the right way and stops at medium, also a critical fault that the rule describes. A problem cited to such
  a rule is as a rule only such a departure, so the citation alone says nothing. The finder is now asked to
  add `named_fault: true` to the citation when the rule's text names the very fault. Only when it did, and
  the program finds a fault in the text of the ways that are right, the problem keeps its severity, stays
  under the rule and is no deviation. Without one of the two everything is as before.
  - *What still holds:* the rule's `max_severity`, a `deviation_ceiling` that the rule file sets itself,
    and `only_another_way`. No problem ends up lower than before.
  - *A way that the rule calls always wrong needs no statement.* `conventions::tag` calls a problem at such
    a place a fault anyway, so it is not marked. A mark would take the place out of the count of that way, and
    the engine would then report "1 more place" for a place that has its row. Each further place of the
    problem is looked at alone, so one that no way lists gets the mark and is as severe as the main one.
    The same holds for a further place that the finder listed under the right way or an accepted exception.
    It contradicts itself there, and a main place at such a way is treated the same.
  - *A named fault can also stand under another rule.* When the finder cited a second rule that allows more,
    the problem stands there, also when the statement was about the first one. A problem that is only a
    departure under one rule goes to the one that names its fault. The limit is then the maximum of the rule
    that it stands under, and the finder's own rating can't go beyond that.
  - *The row for the whole app* ("This codebase was judged to follow ...") never goes by the statement
    alone. It goes when a problem about that way stands under its rule anyway, or when every place is
    reported. A problem about another way of the rule doesn't take it away, and neither does one whose way
    nobody knows. A problem that only came to the rule by the statement speaks for its own places. When the
    statement keeps a problem away from the rule, or moves it from there, the row stays: otherwise nothing
    under that rule would say that most of the code breaks it.
  - *A rule that only notes the app's way* (`note_only`) names no fault and takes no problem.
  - *What it reaches is little.* For 83 of the 134 rules the finder records no use of the ways, because
    another check covers them or they aren't judged by the code alone. Nothing departs there. Of the other 51,
    26 allow at most medium anyway (a low one can rise to the rule's own minimum) and 9 set a ceiling of their
    own, among them now `ARCH-DB-CONNECTION-REUSE-1`, `ARCH-STATUS-TRANSITION-1`, `ARCH-REQUEST-LIMITS-1` and
    `PYTHON-NO-BLOCKING-IO-ASYNC-1`. The text of two of the
    remaining 16 names a fault: `SUPABASE-AUTH-EMAIL-CONFIRMATION-1` and `UI-CONSENT-GATED-1`. In both, every
    way beside the right one is always wrong and is the very fault that the text names. So the statement only
    decides there when the finder listed the place under no way.
  - *Counted with every limit,* the text of 41 rules without a ceiling of their own names a fault. One of
    them is new, `UI-SHARED-STATE-1` ("It is medium when an action can save, order or pay with the copy that
    wasn't updated, and low otherwise."). It allows at most medium and has one other way, which is the one
    that this sentence rates. The three phrases that came with the approved rules bring in no rule of this
    kind.
  - *Open for the owner:* 14 rules allow more than medium and name no fault in the words the program knows.
    A problem at one of their always wrong ways is not capped any more. One at an accepted exception or at a
    place listed under none of several ways still stops at medium. Six have such an exception:
    `RUST-DIOXUS-8` and `-13`, `RUST-ENTITIES-1`, `RUST-TESTING-4`, `RUST-TOKIO-NO-BLOCKING-IN-ASYNC-1` and
    `RUST-TOKIO-STRUCTURED-CONCURRENCY-JOINSET-1`. The others are `RUST-DIOXUS-3`, `-4`, `-6` and `-12` and
    `RUST-ENTITIES-4`, `-6`, `-7` and `-10`.
  - *The pass over the joints* reads no checklist, so it cites no rule with this statement.
  - *A report saved before* has no such statement and reads as before.
  - Beside such a problem the report never says that nobody breaks the rule. This now also holds for the
    rules with several accepted ways.
- **A way that the rule calls always wrong is a fault as a whole.** A problem there is not capped at
  medium either. In doubt a rating is rather too high than too low.
- **Another cited rule comes first.** Texts of the library say that a fault is reported by another rule
  "and not again here". When the finder cited that rule too, the fault stands under it. At a departing
  place, where it used to stay here as a deviation, it is moved there, unless it would be less severe
  there than here. A fault that the finder named for this rule and not for the other one stays here when it
  is equally severe under both.
- **Two problems on one line are two rows** when the finder wrote them as two, with a number and a title
  each. This also covers rules with one accepted way, where the merge used to drop the second text. Two
  problems with the same title stay one row, also when a full stop, a quote mark, a blank or a capital
  differs. Signs of the code count: `role == admin` is not `role != admin`, and a word of nothing but
  signs is read as a whole, so "Accepts '(' in the path" is not "Accepts ')' in the path". *Accepted:* a
  title with a dash between two words and one without are two problems. *Accepted too:* when the pass over
  the joints tells a problem of a part again under another title, both are shown. That is better than a lost
  text.
- **A kept fault is not checked against the rule's full text by a second call.** That check (`rule_fit/`)
  takes only findings whose name the finder made up. A finding that stands under a library rule is not
  in it, whoever put it there. It never was: a cited finding that lost its rule went to rule fit under
  its made-up name, and the rule it had left was not offered. *Open for the owner:* whether kept faults,
  or all findings cited to a library rule, should go through the check too. That is a change of rule
  fit: a decision for each finding and no longer for each made-up name, more calls for each inspection,
  their place in the estimate, and what a resume reads back.
- **For whoever joins `claude/next-rules-engine`:** a rule that is a note only must not keep findings
  through `mark_named_faults`.

- **The engine's note never swallows a problem.** The program writes a low row of its own where a
  problem of another rule departs from this one. A problem that covered that line was joined to it and
  shipped at medium, without its title. A reviewer's choice of a standard then removed the note, and the
  problem with it: a finding lost by a decision about something else. The two now stay two rows, on one
  line as well, whether the rule's text names the fault or not. *Accepted:* a few places have a note
  beside a problem that says the same.
- **A check's row outlives the note.** Where the row of a check and the engine's note become one, the
  check's row stays, whatever the two are rated, for the same reason.
- **No note at a place that uses the standard.** It said "This place uses A. Most of the code follows
  A." The problem itself stays, under the rule it stands under. The note did one more thing: beside it
  the report didn't claim that nobody breaks the rule. That claim is now held back by the problem itself.

## 3. A shortened quote is evidence when its parts are there

The evidence check read three dots inside a line as code, so a correct quote that the finder shortened
was not found and its finding was held. Such a quote is now found when every part stands in the file
word for word, in order, in one statement, within 60 lines and close to the cited line.

- **Each part needs 12 characters with 8 letters or digits**, as before for a quote with left-out lines.
  So `save({ ... })` stays held: its last part stands in every file. Accepting closing brackets as a part
  would accept more correct quotes, and also proves less. This follows the brief: a very short part
  stays refused.
- **A name cut in the middle stays held**, also in front of the dots. It is another name.
- **Dots right in front of a name are code** (`...args`), and an altered quote with such dots stays held.
- **A gap never leads into another call, item or tag of the same line.** Any bracket that closes what the
  quote opened ends it, and so does the end of a tag before another one.
- **A gap that leaves out a negation or the start of the other branch is held.** The quote would say the
  opposite of the code. The signs of the usual languages are read, not the grammar of one, so a correct
  quote can be held as well. Nothing is lost by that.
- An existing test expected such quotes to be refused. It now holds quotes with an invented part, and the
  correct ones moved to the tests of what is found.

## 4. A fault that doesn't exist yet

Both briefs of the finder say: "What only becomes a fault after a change that nobody has made is no
problem. A fault that the code has today is one, also when it shows only under load, at a certain time
or for certain input." The second sentence is there so that the first silences no fault that is already
in the code. The step that fits findings to rules (`rule_fit/`) is not part of this work.

What the finder makes of the two sentences can't be tested without a real AI call, so the tests hold two
other things. The brief without them is the brief of before, and a weakness that shows only under load,
at a certain time or for certain input still ships as the finder reported it.

## 5. The day the inspection started

The finder never learned the date, so it could not judge a rule that expires on a day. Each of its
briefs now ends with the day the inspection started.

- **It is the saved start of the run**, the same date that the report prints. A run resumed on a later
  day names the day of its first start.
- **It is part of no stored key.** A stored piece is found by its files, so stored replies stay valid.
- **A run whose record can't be read names no day.** No day is better than a wrong one.
- The day is in UTC, like the date of the report.

## Where the review's points are tested

The paths are under `crates/server/src/`. Each guard was switched off alone, and a test failed.

| Point | Tests |
|---|---|
| The engine's note and a problem stay two rows, also after a ruling | `ai_audit/agent_finder/run/tests/problems_beside_the_engines_note.rs`, `named_faults_and_other_rows.rs`, `onboard.rs` |
| Under a rule with one right way only a fault named by both sides keeps its severity | `ai_audit/agent_finder/run/tests/named_faults_beside_a_default.rs` |
| The agent's statement takes no row for the whole app away, and one fault has one severity at all its places | `ai_audit/agent_finder/run/tests/named_faults_move.rs` |
| A problem about another way of the rule takes no row for the whole app away | `conventions/wrong_ways/tests.rs` |
| A check's row outlives the engine's note | `review_tree/check_and_reviewer_tests.rs` |
| Two titles that differ in a sign are two problems | `ai_audit/tests/quote_merges.rs` |
| Two problems on one line stay two rows | `ai_audit/agent_finder/run/tests/named_faults_and_other_rows.rs`, `ai_audit/tests/quote_merges.rs`, `onboard.rs` |
| A fault stays under the other rule it was cited to | `named_faults_and_other_rows.rs` |
| A named fault is no deviation, also under rules of the library | `named_faults_and_other_rows.rs`, `conventions.rs` |
| A gap leads into no other call and hides no negation | `onboard/evidence_check/quote_tests.rs` |
| A place that is always wrong keeps its row | `ai_audit/agent_finder/run/tests/accepted_ways.rs`, `conventions/wrong_ways/tests.rs` |
| The count of places that do it another way | `xlsx_export/tests/places_departing.rs` |
| A named fault reads the same in the table, the counts and the client package | `crates/server/tests/package_named_fault_e2e.rs` |

## Open after the review

An independent review went over the three fixes. What it found is fixed above. These points are left:

- **A field in the rule in place of the list of phrases.** `names_a_fault` looks for words the library
  uses. 56 of its 144 rules with several accepted ways match. It asks whether the rule names any fault,
  not whether it names this one, so another problem cited to such a rule stays there as well. A rule that
  words its fault in a new way does not match until its words are in the list, as was the case for
  `CICD-SEMGREP-SECURITY-SCAN-1`, `UI-QUERY-LIBRARY-1` and `ARCH-API-VERSIONING-1`. And "it is low" also
  matches in "it is lower". A field that says which fault a rule reports would settle all three. It needs
  a change of the rule files.
- **A style that the finder rates as serious.** When the finder calls a plain difference in style high or
  critical and forgets `only_another_way`, 11 rules of the library ship it that way, where it used to
  stop at medium. `ARCH-API-VERSIONING-1`, `ARCH-CURSOR-PAGINATION-1`, `ARCH-UTC-TIMESTAMPS-1` and
  `ARCH-WORKFLOW-ONE-PATH-1` are among them. This is the safe side: a fault that is rated too low counts
  as missed. The field in the rule would settle it too.
- **Decisions on old rows.** A fault that keeps its rule now had an `AI-` name in an older inspection. A
  decision that a person made on the old row does not carry over to the new one.
- **Short parts in Chinese and Japanese.** Each part of a shortened quote needs 12 characters with 8
  letters or digits. These languages say much in few characters, so correct quotes are held there more
  often. Nothing is lost.

## Seen, not changed: ratings that words push up

The program raises some ratings because of words in a finding's text
(`ai_audit/severity_rules.rs`). Nothing here was changed. It was read in the code, not measured on
inspections.

- One word is enough for high: `unauthenticated` anywhere in the text raises a finding of the finder to
  high.
- One more word makes it critical: beside such a phrase, `delete`, `update`, `modify`, `writes`,
  `password`, `credential` or `payment` is enough, also when it describes something else ("an update of
  the page", "the password form").
- A mention of `another user's` or `other users'` together with any of `see`, `list`, `view` or `access`
  raises a finding to high.
- This covers security rules and every finding with an invented name. A finding that lost its rule
  could therefore be rated higher than the same finding under its rule. Point 2 makes that rarer, and
  where the words would raise the finding only under the invented name, it keeps that name and the
  higher rating.
- `OBJECTIVE_FAULT_PHRASES` (`ai_audit/routing.rs`) raises nothing. It keeps a finding from becoming a
  deviation, whose severity stops at medium.
