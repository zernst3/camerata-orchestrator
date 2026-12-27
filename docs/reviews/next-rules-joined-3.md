# Cloud review (approved rules, joined)

Head: c8721ac9904289818c5ebbd6568173317325ff80

VERDICT: APPROVE

The must-fix is solved. The joined state is exactly what git makes of its two sides (same tree). No problem is lost and
none is rated lower than before. One place can be shown twice. That is new in the joined state, it loses nothing and one
statement in `run.rs` cures it. I would take that into tonight's build, but it needs no fourth look.

"Proven" means that I ran it on this head. No model was called.

## Part 1: f22fd4edb

**Must-fix: solved (proven).** The webhook place that the reviewer rated low stays one asserted row at low, cited to one rule
or to both, with and without right places elsewhere. The engine writes no row beside it. A check's row keeps its own
severity too: my Firebase cases that came out as critical are back at the check's high or medium.

**Does `row_for_the_app` say something twice?** No. When the reviewer then rules on the standard, each place still has
one row.

**Does it drop a place that nobody reports?** In two cases. Neither is worse than what I reviewed last, except where noted.

1. Proven: three places are listed (lines 1 to 3, count 3) and three problems cited to the rule stand at lines 4 to 6.
   `told` is 0, `told_beyond_the_list` is 3, so the row goes and lines 1 to 3 are told by nobody. Two problems on one
   unlisted line count as two places as well. Problems beyond the list should only fill up places beyond the list:
   ask that every listed place is told, then compare `o.count` with the length of the list plus
   `told_beyond_the_list`. I tried it: the row stays in these cases and goes as before in all others that I had.
2. One problem filed under the rule itself, at one of three places, drops the row. The other two have no row. For a cited
   problem this was always so. New (read in the code, not compared by a run): it now also holds for a problem that only has
   the rule as its label while no answer cites it. My judgement: later.

**Can `contradicts_itself` hold a problem that should be asserted?** I found none. It holds only when the reviewer said
"only another way" and cited a rule on an open choice. Without that word, with the second rule cited alone or with a way
that the project chose itself, the problem stays asserted. At a place listed under an always wrong way it is held too.
I think that is right: the reviewer contradicts itself there and the severity stays. UI-UTC-DATES-1 stayed held when I
set its default as the chosen way, which fits the comment on `open_choices`: the default is no evidence of a choice.

## Part 2: the joined state

I put a problem, a check's row and the engine's row on one line in every order, partly with a fourth row, with the same
and with other rules, held and asserted, in several severities: 15,972 groups and 280,768 orders, half of them with a
ruling afterwards. I compared them with the rules alone (2d5034697). Then I ran the same meeting through `find_repo` and
the last merge.

| Question | Answer |
| --- | --- |
| Is a problem lost? | No in the full run. Where a check's row takes one in, the title goes and the explanation stays, as before. |
| Rated lower than on either side? | No in the full run. Where a row is lower than with the rules alone, the higher value was another row's, and that row now stands by itself. |
| Shown twice? | Yes, in the case below. |

### Worth fixing now: a place shown twice when the reviewer's line number is off

Proven. The reviewer quotes line 2 but names line 1, 3 or 4. `find_repo` does this in order:

1. `give_way` and `departure_rows` look for a problem on line 2, find none and write the engine's held row (run.rs:1651).
2. `resolve_finding_lines` moves the problem to line 2, where its quote stands (run.rs:1704).
3. `gives_way_to` would make the two one row. `is_note_beside_a_problem` forbids it, because every problem of the finder
   now counts there.

So line 2 has an asserted row of the rule, say at low, and beside it the engine's held row of the same rule at high. That
one says that how serious it is "was not looked at". I tried one problem under every rule that has a wrong way:

| Problem filed under the rule, line off by one | Rules alone | Joined |
| --- | --- | --- |
| Engine's held row at a wrong way beside it | 0 rules | **34 rules** |
| The same beside a fault that the text names | 15 rules | 15 rules |

It also happens when the problem is filed under a second rule. The code itself says that line numbers of a model drift.
Nothing false reaches a client by itself, since the second row waits for a person. So I don't hold the build for it.

**Fix:** call `crate::ai_audit::resolve_finding_lines(&mut rows, &model_files)` once more, directly before the loop with
`give_way`. Then the engine sees the problem where it ends up. I tried it: no double row is left in any of these cases,
the 15 included, and every severity stays as the reviewer gave it. 1,107 server tests pass with it. Four fail, and the
same four fail here without it (this container).

**Don't** cure it by letting `gives_way_to` through in `is_note_beside_a_problem`. I tried that first. The rows
become one, but `dedup_findings_keep_max_severity` then takes the engine's severity: 27 rules turn a low problem into an
asserted medium or high, which is the must-fix of the second look again. The rules alone do that too in this case, so the
joined state is already better there.

### Later

- `join_checks_and_reviewers`: a held problem can go into an asserted row of a check over the engine's held row as a
  bridge, because each pair is compared alone. It then counts as asserted and can raise the check's row. I only got this
  with an engine row that lacks the marks of the review. No full run made one. A test that a held problem never ends in an
  asserted row would keep it so.

## Tests

The author's tests on conventions, wrong ways, one row, named faults, collapse, check and reviewer, quote merges and
machine files: 250 pass, none fails. I didn't review 6ea53380d and bc0a3d049 again beyond the join: both
came through it unchanged.
