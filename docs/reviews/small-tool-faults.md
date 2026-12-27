Cloud review (small tool faults)
Head: 06ad21411aeb204ec989c4ff8118fb50d7e4ece7
VERDICT: APPROVE

Reviewed: the branch's own eleven commits, 8323f14e5 to 06ad21411. Numbers come from throwaway tests, none of
them pushed. Paths are under `crates/server/src/` unless they say otherwise.

## Must-fix

None.

## The questions

### 1. Which rules reach which apps

I built 19 small apps and asked, before (1f8576583) and after, which rules are on and which file is
judged against which rule. "Pairs" is the number of rule and file pairs, the closest thing to what an
inspection costs.

| app | rules before | after | pairs before | after |
| --- | ---: | ---: | ---: | ---: |
| Next.js with Supabase, hosting file, CI | 241 | 242 | 2,113 | 2,129 |
| Next.js with Supabase alone | 231 | 231 | 836 | 840 |
| Express | 161 | 161 | 485 | 489 |
| Express in `.mjs`, compose file, CI | 165 | 172 | 621 | 643 |
| FastAPI | 187 | 188 | 538 | 554 |
| FastAPI, compose file, CI | 187 | 189 | 845 | 866 |
| Django | 176 | 177 | 344 | 353 |
| Angular | 192 | 192 | 727 | 736 |
| React page with Firebase | 197 | 198 | 723 | 731 |
| Plain JavaScript library | 160 | 160 | 473 | 476 |
| The same in `.mjs`, CI, agent settings | 80 | 172 | 317 | 643 |
| Plain Python library | 173 | 174 | 497 | 506 |
| Rust command line tool, CI | 175 | 177 | 490 | 501 |
| Go service, Kubernetes | 165 | 167 | 302 | 306 |
| Nuxt | 164 | 187 | 486 | 554 |
| Supabase through a Deno import only | 164 | 206 | 168 | 211 |
| Terraform alone | 79 | 79 | 85 | 88 |
| SQL alone | 90 | 91 | 96 | 99 |
| Documents alone | 70 | 70 | 12 | 16 |

- **Does a rule reach fewer apps?** No. In all 19 apps no rule is lost, and no pair of rule and file.
- **Is an inspection dearer without use?** No. A typical app gets 0.5 to 3.5 % more pairs. The three big
  jumps are right: `.mjs` and `.cjs` were not taken for JavaScript, a Nuxt app was not taken for Vue, and a Deno
  import was not taken for Supabase, so those apps missed 23 to 92 rules.
- **Does a rule reach apps it says nothing about?** Hardly. `ARCH-MONOLITH-FIRST-1` (how the app is split for
  deployment) now also reaches a plain Python library and a Rust command line tool, because `api-layer`
  is on for every app in these languages. That is one rule and two or three files each. `ARCH-IAC-1` reaches every
  repository with a CI workflow and is judged there on every code file. Its text names workflows, so
  the reach is meant.

### 2. The path of a Terraform state file

No real secret gets through that I could find. Compared with the base, two kinds of value are readable
now: the value of a name ending in `key` when it ends in `.tfstate`, and a path of plain words with a folder in it that is
the bare `key` of a state backend block.

- `signing_key`, `secret_key`, `access_key`, `token` and `password` stay hidden, also with `.tfstate` at the
  end and also inside a backend block.
- Random keys of 32 and 40 letters and digits stay hidden, inside and outside of such a block. With
  `.tfstate` appended, 7 of 1,000 become readable, those without a mix of letters and digits. No
  provider issues such a key.
- A closed block, a block in a comment and Windows line ends are read right.

### 3. An invented quote

Not for a row: the row's own quote is excused only when one of the architecture checks or the waiver
check wrote the row, and never when a model did.

For a **folded place** (`also_locations`) yes, see "Later", first point. No inspection writes folded places
any more. They exist in reports that an older build saved, and there they become rows of their own when
the report is opened. So this can't hide a finding of a new inspection.

### 4. Accepted ways and questions

No real departure gets lost. 4,000 random reviews with 11,785 places that had a row on the base: 3,449
have none now. Every one of them is at a way the rule accepts.

| why there is no row now | places |
| --- | ---: |
| nobody chose the standard, it is only the rule's default | 1,979 |
| the place is also listed under the way that the project chose earlier | 899 |
| the place is also listed under the rule's one right way, or under the way that two thirds follow | 571 |

The case "no default, so the most common way" did not come up in the random reviews. The branch's own test
covers it, and it fails without the condition.

A place listed under an always-wrong way keeps its row in every case, also when it is listed under a
right way too, and also where the base had none.

The overlap with the must-fixes of the other branch:

- Point 3 there (a named fault is rated as a fault): no conflict in meaning. This change only drops rows that the engine
  writes itself, never a problem of the finder.
- Point 5 there (an always-wrong place inside a wider row): the same direction, both keep such a place.
- In the text they do collide. A trial merge with `claude/accurate-findings` conflicts in `ai_audit/agent_finder/run.rs`,
  `run/tests.rs`, `run/tests/accepted_ways.rs`, `conventions.rs` (`departure_rows` and
  `only_differs_from_default`) and `xlsx_export.rs`. Whoever merges second should run the tests of both
  points again; `departure_rows` needs the covering test of the one and `also_done_the_right_way` of the
  other.

### 5. The checker of the test cases

It still refuses a badly built case: a change in a file that the key doesn't name, only spaces changed,
nothing fixed, more than eight changed lines without a reason, a reason without need, a file on one side
only that is not named there, a wrong size. It is stricter than before for components, workflows and moved files.
Two gaps are under "Later".

## Later

- **Folded places of old reports** (`site_quote_is_own_words`, `onboard/evidence_check.rs:188`). An invented quote
  passes when it has the form `a.b` and the word `b` stands near the line: `user.isAdmin` where the file says
  `req.isAdmin`, or `orders.deleteMany` where it says `users.deleteMany`. It also passes when the headline
  starts with it, even with one letter. The base held all of these. A shortest length for the
  headline case, and asking that the first name is a schema the file or the check knows, would close it.
- **A place in two ways of a project that chose one.** With a way chosen by the project, a line that uses the
  chosen way and another accepted one has no row any more. It was a low deviation before. If the person who
  chose wants to see leftovers of the old way, this hides them.
- **The checker, a moved file.** A file that is moved and rewritten is on one side only, so neither
  its changed lines nor a reason for them is asked for. Comparing it with the file of the same name on the
  other side would close that.
- **The checker, tiny files.** Two components or two YAML files have no smallest size, as two files of code
  had none before.
- **Hosting settings** (`onboard/propose/platform_files.rs`): `wrangler.jsonc` is missing beside `wrangler.toml` and
  `wrangler.json`. `uses_supabase` reads `.ts`, `.tsx`, `.js` and `.mjs`, not `.mts`, `.cts`, `.cjs` or `.jsx`.

## Tests

### 6. Does each point have a test that fails without its fix?

Yes, each has at least one. I switched off single conditions of the changed code, one at a time, and ran
the tests nearest to it.

| point | conditions switched off | noticed by a test |
| --- | ---: | ---: |
| The path of a Terraform state file | 14 | 14 |
| An accepted way is no departure, a question is no other way (with the count at the export) | 18 | 11 |
| The words of our own check (row, folded place, re-check before an export) | 18 | 11 |
| The checker of the test cases | 10 | 9 |
| Rules reach the apps they fit, code | 38 | 34 |
| Rules reach the apps they fit, the five rule files | 5 | 5 |

The notes, the ledger and the recorded inspection are texts and numbers; the tests that compare them
pass.

Not noticed by any test (all "Later"; none of them loses a problem by itself):

- `may_carry_check_words`: that the row is a preview, and that no agent wrote it. The name of the check's own
  tool, which is tested, already excludes both, so they are only a second lock. The re-check before an export has
  one as well: whether a check judges the rule of a folded place.
- `site_quote_is_own_words`: the headline that starts with the quote, that both parts are names, the line 0,
  and the model's own rule id. The first is the hole under "Later", first point.
- `also_done_the_right_way`: that an always-wrong way can't excuse a place, that a place not found in the
  file can't, that the path has to be the same, and the default way.
- The number of checked places in the text of a convention, and two sentences of the workbook.
- `.mts` and `.cts` as TypeScript, an Edge Function by its folder, a Deno import, and the manifests of a rule for
  several languages.
- The checker's "only spaces differ".

### The repository's own tests at 06ad21411

| what | result |
| --- | --- |
| unit tests of the server crate | 10,418 pass, 7 fail, 6 are ignored by the repository |
| unit tests of the command line crate | 562 pass |
| integration tests of both crates, 182 programs | all pass (966 tests) |
| rules, secrets, api-types, ui-core | 2,656 pass, 1 fails |
| `cargo fmt --check` | clean |

None of the eight failures comes from the branch's own commits:

- Four need another container than mine: `the_session_runs_in_isolation_with_the_room_as_its_folder`, two in
  `client_source/delete_tests.rs`, `the_gate_refuses_the_operators_home_directory_on_every_surface`. They fail on every
  head here.
- Three in `scan_cache/ai_key_tests.rs`: the version of the prompts is 11 and the tests expect 10. The prompts' own
  hashes are right, so only the expected number is old.
- `small_exceptions_the_sources_state_are_in_the_text`: `ARCH-MULTI-WRITE-ATOMIC-1` no longer says "and so do separate
  commits" in these words. The case itself is still named in the text.

The last four came in with the starting point of the branch and pass on `claude/accurate-findings`
(7cee07d59). They have to be green after the merge of the two.
