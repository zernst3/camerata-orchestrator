# Token-efficiency results (2026-10-30)

The question this test answers: do Camerata's token-efficiency switches work, and do they make an
inspection cheaper? **Yes.** Every switch ran correctly, alone and together, and an inspection with
every switch on cost less than one with every switch off. Accuracy is a separate test (the answer-key
grading below is a side result).

## Setup

- Repository: `supabase-portal-fixture`, one of the benchmark fixtures (about 860 lines, 36 files,
  seven planted defects).
- Engine: `feat/audit-report-export` at 38925fa9, after the retry fixes F1 to F3 (retry diagnosis,
  2026-10-29). One engine for every run, so the runs compare.
- Model: Claude Sonnet 5.5 for the scan, alternatives, calibration and detail stages; Claude Haiku 5.5
  for fix text (the `fix_on_haiku` switch) and the duplicate-code checker.
- Anthropic API backend, real time unless marked batch, a spend cap per run ($10; $15 for the all-off
  baseline). Each run used a fresh state folder, so nothing was reused unless the run says so.
- Costs are what each run's ledger recorded from the API's usage figures.

## Results

| Run | Cost | Calls | Repeated calls | Time | Ended |
|---|---|---|---|---|---|
| **All switches on** (reference) | **$1.152** | 40 | 4 | 6 min 10 s | complete |
| **All switches off** (baseline) | **$1.465** | 35 | 7 | 3 min 50 s | fix stage gave up on 2 findings (a), cost valid |
| `warm_schedule` off | $1.407 | 42 | 6 | 5 min 4 s | complete |
| `label_after_prefix` off | $0.992 | 38 | 4 | 4 min 33 s | complete |
| `truncation_retry` off | $1.247 | 43 | 5 | 6 min 25 s | complete |
| `fix_prefilter` off | $1.195 | 41 | 4 | 6 min | complete |
| `fix_on_haiku` off (fix on Sonnet) | $1.557 | 44 | 7 | 6 min 55 s | fix stage gave up (a), cost valid |
| `terse_output` off | $0.953 | 35 | 5 | 4 min 26 s | export refused by the release gate (b), cost valid |
| `applies_to_routing` off | $1.240 | 43 | 5 | 6 min 11 s | complete |
| `candidates_prefilter` off | $1.141 | 40 | 4 | 5 min 41 s | complete |
| **All on, Message Batch** | **$0.941** | 41 | 3 | 18 min 26 s | complete |
| All on, batch, `batch_long_cache` off | $0.983 | 45 | 7 | 23 min 44 s | complete |
| **All on, re-run on the unchanged repo** (`result_cache`) | **$0.014** | 8 | 5 | 55 s | fix stage gave up on 1 finding (a) |

"Repeated calls" counts calls whose reply was partly or wholly turned down by an accuracy check and
asked again with a changed request; none was a re-send of an identical request.

(a) and (b) are accuracy and safety defects found by this test, not efficiency problems; they are
tracked for fixing before the accuracy sweep (a: the fix checker rejects some standard names; b: a
credential value reached a merged-location column in one dataset, and the release gate refused the
export, so nothing left the machine).

## What the numbers show

- **All switches together: about 21 percent cheaper** than all off ($1.152 against $1.465) on this
  repository.
- **Batch mode: about 18 percent cheaper again** ($0.941 against $1.152), slower (about 18 minutes),
  because Anthropic processes batches in a queue. Only the scan is batched; the later stages run in
  real time, so the saving is below the 50 percent batch discount.
- **Result cache: about 99 percent cheaper** on a re-run of an unchanged repository ($0.014), because
  unchanged files reuse the previous scan's findings.
- **Fix on Haiku** and **warm caching** are the clearest single-switch savings (turning them off cost
  $0.41 and $0.26 more).
- **The one-hour batch cache** saved a little ($0.941 against $0.983).

## Limits of this test

- On a repository this small, the difference between two runs of one configuration is about as large
  as most single switches' effect: each run writes a different number of findings, and cost follows
  the findings. Two single-switch-off runs came in cheaper than all on for that reason. The test
  confirms the switches work and that all of them together cost less; it does not rank the smaller
  switches.
- Several switches matter mainly on large repositories (rule routing, the candidates pre-filter, warm
  caching across many chunks). On 860 lines they have little to cut, so **21 percent is a floor**; a
  real client repository should save more. A larger-repository test is planned later.

## Side result: accuracy of the reference run

Graded by the maintainer with the existing answer-key grader (no answer-key content here): all seven
planted defects found at their expected severity, no finding reported under the wrong kind, the
summary reconciles. Precision and duplicate rows are open accuracy items for the next round.

## The agent finder's rule index (#787): tokens per piece (2026-12-11)

The question: how many tokens does the rule index (`review.finder_rule_index`, off by default) take
per piece, against the whole checklist? Measured with no model call, on every repository fixture of
the repository, by
`plan_rule_index_tests::the_rule_index_tokens_per_piece_on_the_repositorys_fixtures` (run it with
`--no-capture` to print this table).

**Setup.** Each fixture is read the way `camerata inspect --plan-only` reads a repository: the
scan's stack and its curated rule selection, the rules the AI tier checks for the repository and the
shipped corpus. Each piece is cut and its room built as a run builds them, and sized with the
counting the context guard and `--plan-only` use (`api_agent::request_sizes`: the request after every
file of the room is read whole, as the loop sends it, at 3 bytes a token). A piece's rule text is its
size minus the same room with an empty checklist. Every fixture is one piece. The last two columns
are index shapes that are not built, measured for the open decision below; both open no rule file.

| Fixture | Rules | Whole checklist | Index, none opened | Index, all opened | Per rule file | Break-even rules | Index, first sentence | Index, no When |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| ai_detection | 159 | 58842 | 52065 | 122529 | 443 | 15.3 | 24532 | 12897 |
| corpus_load_failure_repo | 92 | 31182 | 22577 | 59800 | 405 | 21.3 | 10870 | 7599 |
| cross_tenant_definer_read_repo | 84 | 33718 | 28626 | 67865 | 467 | 10.9 | 14659 | 7636 |
| dynamic_sql_exec_injection_repo | 84 | 33718 | 28626 | 67866 | 467 | 10.9 | 14659 | 7637 |
| dynamic_sql_two_statement_repo | 84 | 33718 | 28626 | 67866 | 467 | 10.9 | 14659 | 7637 |
| e2e_report_repo | 92 | 31182 | 22577 | 59802 | 405 | 21.3 | 10870 | 7599 |
| finder_injection_planted | 92 | 31183 | 22577 | 59800 | 405 | 21.3 | 10871 | 7599 |
| firebase-app | 119 | 39788 | 38333 | 86450 | 404 | 3.6 | 15627 | 9813 |
| group_a_arch_repo | 140 | 46356 | 35379 | 91678 | 402 | 27.3 | 17905 | 10794 |
| handler_no_db_repo | 112 | 37376 | 28798 | 73874 | 402 | 21.3 | 13459 | 9053 |
| import_boundary_repo | 111 | 36959 | 27917 | 72499 | 402 | 22.5 | 13254 | 8979 |
| pipeline_integrity_ledger_repo | 92 | 31183 | 22577 | 59800 | 405 | 21.3 | 10871 | 7600 |
| privileged_no_authz_repo | 84 | 33718 | 28626 | 67866 | 467 | 10.9 | 14659 | 7637 |
| query_grammar_injection_repo | 139 | 52291 | 44119 | 106395 | 448 | 18.2 | 21802 | 11425 |
| resource_lifecycle_ledger_repo | 91 | 30766 | 21697 | 58423 | 404 | 22.5 | 10666 | 7526 |
| search_path_repo | 84 | 33718 | 28626 | 67866 | 467 | 10.9 | 14659 | 7637 |
| self_measurement_parity_repo | 110 | 38589 | 28975 | 75057 | 419 | 22.9 | 14832 | 8896 |
| supabase_rls_repo | 87 | 34908 | 29558 | 70233 | 468 | 11.4 | 15185 | 7872 |
| weak_randomness_repo | 93 | 32244 | 26533 | 65008 | 414 | 13.8 | 12120 | 7948 |
| review-demo | 40 | 14570 | 12959 | 29492 | 413 | 3.9 | 5475 | 4321 |
| adversarial_repo | 138 | 51809 | 43081 | 104794 | 447 | 19.5 | 21508 | 11337 |
| clean_repo | 87 | 34908 | 29558 | 70234 | 468 | 11.4 | 15185 | 7872 |
| acme-ai-sample | 146 | 50432 | 45063 | 106077 | 418 | 12.8 | 20917 | 11625 |
| **All 23 pieces** | 2360 | 853158 | 697473 | 1711274 | | | 339244 | 198939 |
| **Mean per piece** | 102.6 | 37093 | 30324 | 74403 | | | 14749 | 8649 |

**What the numbers show.**

- **With no rule file opened the index saves about 18 percent** of the rule text (30,324 tokens a
  piece against 37,093). That is the least it can cost: every rule answered `not_applicable` from its
  index line.
- **Each rule file the agent opens adds about 400 to 470 tokens** (the rule's text and one Read).
  With every rule opened the index costs about twice the whole checklist (74,403).
- **So the index saves tokens only while the agent opens few rules:** between 3.6 and 27.3 rules a
  piece on these fixtures, of 40 to 159. Above that it costs more than the whole checklist.
- **The index lines are heavy because of "When it applies".** About half the corpus rules have a
  `qualifies` text, about 850 characters on average, longer than the average directive (about 545).
  Cut to its first sentence the index takes 14,749 tokens a piece (60 percent less than the whole
  checklist); without it, 8,649 (77 percent less).

**Limits.** These are sizes, not spend: the turns a piece takes, prompt caching and how many rules a
real agent opens are not in them, and nothing here says whether recall holds. Graded runs decide
that, at least twice per arm. The fixtures are small (one piece each), so the rule text is a large
share of each piece; on a larger piece the same rule text is a smaller share of the whole request.
