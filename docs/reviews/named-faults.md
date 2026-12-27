Cloud review (named faults)
Head: d332b46653424c65413acd1e594ec4f675c020dd
VERDICT: APPROVE

Read against its parent 416e0f76f only. No model was run: what a model makes of the new sentence is a
judgment from reading.

## Must-fixes

None. Please look at Later 1 before it lands: it is one word in the prompt, and this version of
the prompt isn't out yet.

## How it was tried

9,600 random reviews with 19,219 problems. Each had one to three problems on lines 1 to 4, five rules (two
with a default and a text that names a fault, one with a default whose text names none, one choice, one
plain rule), random limits on the severity, labels, places and citations. Each review ran three times: with no
mark, with the mark on about half of the citations, and with the mark on every citation. After each came a
ruling for each of the three ways of each of the four rules with ways.

## The six points

**1. Can a mere departure rise above medium?** Only when the model marks it, and then only under few rules.

- With the mark on every citation, 3,595 of the 19,219 problems rose. Each was cited to a rule whose text
  names a fault and that sets no ceiling of its own. No problem marked "only another accepted way" rose, and
  a rule's maximum still holds (the branch has a test for it).
- The program can't tell a wrong mark from a right one. A place that the finder itself listed under an
  accepted exception rises too when it is marked.
- In the library the design note counts four such rules that allow more than medium, and I read them:
  `ARCH-DB-CONNECTION-REUSE-1`, `ARCH-STATUS-TRANSITION-1`, `SUPABASE-AUTH-EMAIL-CONFIRMATION-1` and
  `UI-CONSENT-GATED-1`. In all four, the way marked as a departure is the very fault the text names. So a
  model that marks everything does little harm today. It will do more when more texts name a fault
  (point 6).

**2. Lower, lost, twice or under a rule that fits worse?**

- *Lower or lost:* none in either marked run, and no problem had two rows.
- *Moved:* a problem that the finder marked for rule A can now move to rule B, for which it said nothing:
  301 of 19,219 with the mark on half of the citations. It happens when B is also cited and the problem is
  as severe there. It never gets less severe, and A stays noted on the row. The code
  says that this is meant ("a problem that also breaks another rule … belongs under that one"), but it
  sits badly with the new idea that the finder's own statement counts most (Later 2).
- *Twice:* where a problem moves away from a rule, that rule gets the engine's short row at the same line
  ("This place uses 'X'. The rule's default is 'Y'."). That is how it was already for every problem
  that stands under another rule. It is no second row of the problem.

**3. After a ruling for each way?** The row stays, under the same rule and with the same severity, in
every case where it carries the mark. One thing to know: 62 times in some 460,000 rulings a problem
ended lower than it would have without the mark. Without it, the ruling lifts the medium limit and the problem becomes critical
under rule A. With it, the problem already stands under rule B, which names it and allows high at most.
Before the ruling it was higher than it used to be.

**4. The sentence in the checklist.** It invites nobody to mark everything: "the very fault" and the
second sentence are clear. But that second sentence can be read wrongly:

> … add `named_fault: true` to the citation, also for a problem you add in step 3. **Leave it out** when all
> you can say is that the place is done another way than the rule's default …

"It" is meant to be the mark, but the last thing named is "a problem". Further down the same
checklist says "leave it out" about a problem. A model that reads it so drops departures (Later 1).

**5. No field, or an older report?** As before. Without the mark each new condition is off. The one change
that also reaches other rules is that "Zero violations" is no longer said beside a named fault, and
that is right. A step that says nothing later doesn't take the mark back. The prompt version is
raised, so no older answer is taken for a new one.

**6. Joining with `claude/next-rules-finished` (8216b1c1c).** Seven files conflict: `run.rs`,
`run/piece.rs`, `digest_parse.rs`, three stored outputs of tests and `TECHNICAL.md`. `conventions.rs` and
`choice_rules.rs` join without a conflict, but not without an effect. Watch out for this:

- **`tag_decides` in `mark_named_faults` would switch this feature off.** The other branch sets no mark when
  the place departs, stands at a way that is always wrong, and `is_named` is false. `is_named` knows only
  choice rules. A departure under a rule with a default usually does stand at such a way. So the
  condition needs `&& !is_named_beside_default`. Check it with
  `a_fault_that_the_finder_and_the_text_name_keeps_its_severity`.
- **The rules that only note (`note_only`)** have to be passed over in the new places too: in the search for
  `other`, which names the fault, and in the mark for a place that departs from nothing.
  `leaves_rule` and `departs_from` have one more argument there.
- **The prompt version has to be 12**, not 11 from either side: each 11 means another prompt, so
  answers kept under one would be taken for the other. The comment needs both texts, and the stored
  hashes have to be made anew.
- **`FAULT_WORDING` gets three more phrases there.** They now count for the rules with a default as well.
  The numbers in the design note (four rules, 14 open) have to be counted again on the joined tree.
- `rate_by_citation` takes the checklist there and stands right beside the new `name_by_citation`.
- The order of a problem's rules changes there (the most severe first), so the rule a problem starts from
  can be another one. Tests that expect a rule by the order of its id may need a look.

## Later

1. **The sentence:** "Leave `named_fault` out, and keep the problem, when all you can say is …". Best
   before landing, since a change afterwards raises the prompt version again.
2. When the finder marked the problem for this rule and not for the other one, and it is equally severe
   under both, let it stay here.
3. **One condition has no test, and it matters.** In `mark_named_faults` the last filter on `other`
   (`as_a_fault(r) < rank_under(f, rule, true, corpus)`) keeps a problem from moving to a rule under which it is
   lower. With it switched off, all 29 tests of these files pass, but 22 of some 3,000 random problems end lower.
   A test: a critical problem at a departing place, cited to a rule whose text names nothing
   and to one that names it with `max_severity = "low"`. It has to stay at medium.
4. Two more conditions change nothing in any test or random review: `adopted.contains` in the same
   search, and `record_of(…).is_some()` at a place that departs from nothing.
5. The example of an answer in the checklist shows a citation without `named_fault`, and step 3 doesn't say
   that an added problem gets a citation. A model that follows the example leaves the mark out, and
   the problem stays at medium as before.

## Tests

- Twelve conditions switched off one at a time: nine make a test fail, the other three are Later 3 and 4.
- Tests of the touched places: `agent_finder` 826 passed and one failed, `review_tree` 188, `app_server` 173,
  `scan_cache` 61, `conventions` 46, `choice_rules` 31, `app_database` 30, and the command line test
  `both_comparisons_off`. The one that fails, `the_session_runs_in_isolation_with_the_room_as_its_folder`,
  fails in this container on every head I have reviewed.
- `cargo fmt --check` is clean. The whole suite of the crate was not run.
