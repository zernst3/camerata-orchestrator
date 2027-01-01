# Three more comparisons on the current code (#1808)

Status 2026-12-27: built, reviewed, switched off. **In short:** the comparisons of messages, of settings and schedules, and of AI tools and stored data stand on the current code, each behind a switch of its own. Switched on, each writes lines for the operator. None writes a finding, changes a prompt, costs money or reaches a client.

They come from three branches that started at the same commit (`76f859f1a`): `claude/pairs-messages` (`99d148e32`), `claude/pairs-settings` (`991ee2264`) and `claude/pairs-tools-data` (`df1b2ff4a`). What each comparison reads and when it speaks is in its own design note:

- `2026-12-23_compare-messages.md`
- `2026-12-23_compare-settings-and-schedules.md`
- `2026-12-23_compare-ai-tools-and-stored-data.md`

## 1. The switches

| Switch, `true` turns it on | What it does |
|---|---|
| `CAMERATA_FEATURE_COMPARE_MESSAGES` | Messages that are sent, with the code that receives them (queues, web sockets) |
| `CAMERATA_FEATURE_COMPARE_SETTINGS` | Settings the code reads, with the example files |
| `CAMERATA_FEATURE_COMPARE_SCHEDULES` | Schedules that call an address, with the routes |
| `CAMERATA_FEATURE_COMPARE_AI_TOOLS` | Tools described to a model, with the code that runs them |
| `CAMERATA_FEATURE_COUNT_STORED_DATA` | Compares the keys and the values of cookies and browser storage (section 14). Until 2026-12-29 it was only a count |

All are off by default. No config file can turn one on.

**Off means off.** `crates/cli/tests/both_comparisons_off.rs` runs whole inspections with all seven switches off, the two older ones included. (The older comparison of an app with its server is on by default since 2026-12-27; the test switches it off.) It holds them byte for byte to two files:

- `both-comparisons-off.txt` is feat's own file, unchanged: the saved report and every prompt.
- `comparisons-off-stored.txt` is new and was **written by feat's code**, not by this branch: the run's record, its estimate, the names of its files and the key of every stored answer. Feat has since changed what a run records and how it estimates, so feat's code at `8a91e998c` wrote the file again.

The text the assistant gets about the comparisons is held the same way (`feature_gate_tests.rs::the_assistants_text_stays_as_it_was`; the same test also passes on feat).

**Two things do change while all are off**, neither in an inspection:

- `GET /api/feature-flags` lists the five new names, each `false`.
- The app's chat can look things up in `docs/TECHNICAL.md` and `docs/USER_GUIDE.md`. The new section adds one heading (185 characters) to the directory that is sent with a question, and the sections after it have other numbers. Every change to these two files does that.

## 2. Decisions

| Decision | Why |
|---|---|
| The results go to the operator only: the notes of the run and the error output of the command line | Findings need a rule text the owner has approved, and issue 1808 asks for a measurement on real apps first |
| Five switches, not three | Settings and schedules are two comparisons that can be right or wrong independently. Stored data is only a count |
| A run keeps the switches it started with | As with the two older comparisons. The run's record has the field only when one of the five is on |
| A comparison may take two minutes. After that its line is "took too long, not compared" and the run goes on | So that one odd file never holds up a run. The work gets a sign to stop that its long loops look at, so its thread ends too, also when the run is stopped (`ends_stop.rs`). Only a single step without a loop of ours, such as reading the tree of one file, is finished first |
| A link that ends at a file or folder the inspection knows hides nothing, and neither does an unreadable `.env.example` for anything but the settings. A link that leads out of the repository, or nowhere, still counts as not read | What stands at its end is read or named itself |
| While a file was not read, no comparison says that an end is missing: it says "can't tell" and names the file. The count of stored data names the file beside its lines. A difference between two ends that were both read stays | The other end may stand in that file |
| Files the inspection leaves out (generated, too long, of an unknown kind) are read for the comparison, on this machine only | Otherwise nearly every repository would end at "can't tell". Files the project excluded are never opened and count as not read |
| Messages are compared across all repositories of a project, and only when all were read | The receiver often stands in another repository |
| The message of a run in the app shows the first line of each comparison and counts the others | As with the two older ones. The notes have every line |
| At most 60 lines for each comparison and repository, then the number of the others | So that one comparison doesn't bury the rest |

The run's record holds the switches in a field of its own (`RunRecord::more_ends`), not among the models like the two older ones: a new test of feat in `rule_fit/` writes that part out in full, and `rule_fit/` was to be left alone.

The connection is in `crates/server/src/more_ends.rs`. The comparisons themselves are in `crates/checks/src/` (`message_ends`, `setting_ends`, `schedule_ends`, `tool_ends`, `stored_ends`) and call no model.

## 3. What exists once now

| Shared piece | Before |
|---|---|
| Which function calls what (`ends_shared.rs::CallsByFunction`) | Four copies: messages, stored data and two in AI tools |
| Which function a call reaches (`ends_shared.rs::called`) | Two copies |
| A whole word in a text (`ends_shared.rs::holds_word`) | Settings and AI tools |
| A place written as `file:line` (`ends_shared.rs::spot`) | Several copies |
| Notes grouped by cause (`ends_notes.rs`) | Messages and AI tools |
| Reading the made-up apps in tests (`ends_shared.rs::made_up_apps`) | Five copies |
| The object of a Next.js settings file | Schedules had its own; feat's in `client_server/server/next.rs` is used |

**Alike, but not the same, so they stay apart:**

- The three `mentions` modules answer different questions: may this file send messages, does it name a setting, does it describe a tool.
- `near.rs` compares spellings of messages and tools. `setting_ends/names.rs` also knows which words of a setting mean the same.
- `message_ends/reach.rs` splits names into words to follow a queue, not to compare them.
- The Python reader of messages follows server objects. `extract/python_program.rs` lists a file's functions and calls.

**Adapted to feat:** feat has a test that messages of the checks say "repo", never "repository" (`no_checks_message_says_repository`). Four reasons of the settings and schedules said "repository" and now say "repo". Three tests expect the new word. Feat also has a test that the paths of the client package are spelled in one place only (`package_paths_guard.rs`). The schedules name a page's `manifest.json` in the inspected app, so that name is now built from the file's own parts, with the same result. And feat allows no wait table for retries outside one module (`one_retry_loop_pin.rs`), which goes by the word "spread" in a constant's name. The AI tools had `MAX_SPREADS` for objects copied with `...`. It is now `MAX_COPIES`.

One difference in behaviour came with this: an empty name now never counts as found in a text. Before, a script with an empty name in a `package.json` did.

## 4. The trial sets

The made-up apps are the same files as on the branches. Every result of every app was also written out in full on both sides and compared: **byte for byte the same**, apart from the word "repo" in the four reasons of section 3. With that word put into the old output, the settings are the same too.

| Written out | Old branch | Now |
|---|---|---|
| Messages | 231,661 bytes | 231,661 bytes, same |
| Settings and schedules | 198,092 bytes | 198,080 bytes, same apart from that word |
| AI tools | 2,082,966 bytes | 2,082,966 bytes, same |
| Stored data | 12,308 bytes | 12,308 bytes, same |

The numbers the tests check, which are the same in the old and the new code:

| Trial set | Old branch | Now |
|---|---|---|
| Messages, correct apps with a wrong difference | 0 | 0 |
| Messages, apps with a fault and nothing said | 0 | 0 |
| Messages, all 38 apps with something to say: differences, can't tell, notes | 22, 69, 27 | 22, 69, 27 |
| Settings and schedules, correct apps with a certain difference | 0 | 0 |
| Settings and schedules, apps with a fault: a difference, only a note, nothing | 34, 61, 0 | 34, 61, 0 |
| AI tools, first review, correct: certain, for a person, agrees, can't tell | 0, 0, 29, 13 | 0, 0, 29, 13 |
| AI tools, first review, with a fault | 13, 2, 21, 0 | 13, 2, 21, 0 |
| AI tools, ordinary, correct | 0, 0, 5, 12 | 0, 0, 5, 12 |
| AI tools, ordinary, with a fault | 12, 0, 5, 0 | 12, 0, 5, 0 |
| AI tools, hard, correct | 0, 0, 21, 11 | 0, 0, 21, 11 |
| AI tools, questions of the replayed trial with an AI reviewer | 82, 32, 26, 5 | 82, 32, 26, 5 |

**After the review** (section 10) all results were written out once more: messages and settings are the same to the byte, and the numbers above did not move. Two things are new:

- AI tools: 2,087,322 bytes. Two correct apps of the hard set, one in each language, get one more note: the code reads `day`, which the description does not have, and can do without it. Both apps fill in the day when it is missing (`if (!args.day) args.day = ...`, `args.setdefault("day", ...)`). Before, that counted as the app's own field.
- Stored data: 12,612 bytes, because each count says how many pairs it does not list. That is 0 in all of them.

**After the second round** (section 11) they were written out again: every result is the same as after the first, and the numbers above did not move.

## 5. The tests of the branches

This is the state at `8d3ed134f`. The review added tests and changed one: section 10.

No test was dropped. "Tests" counts the test functions in a file.

### Messages (`claude/pairs-messages`)

| Test file (in `crates/checks/src/`) | Tests before | Tests now | What became of it |
|---|---|---|---|
| `message_ends/tests/bullmq.rs` | 15 | 15 | unchanged |
| `message_ends/tests/compare.rs` | 23 | 23 | unchanged |
| `message_ends/tests/handed_on.rs` | 2 | 2 | unchanged |
| `message_ends/tests/inngest.rs` | 16 | 16 | unchanged |
| `message_ends/tests/last_look.rs` | 1 | 1 | every test kept; the made-up apps are read by the shared `made_up_apps` |
| `message_ends/tests/last_look/apps.txt` | none | none | made-up apps or stored answers, unchanged |
| `message_ends/tests/last_look/breaks.txt` | none | none | made-up apps or stored answers, unchanged |
| `message_ends/tests/last_look/more.txt` | none | none | made-up apps or stored answers, unchanged |
| `message_ends/tests/last_look/python-names.txt` | none | none | made-up apps or stored answers, unchanged |
| `message_ends/tests/mentions.rs` | 11 | 11 | unchanged |
| `message_ends/tests/mod.rs` | 0 | 0 | unchanged |
| `message_ends/tests/nest.rs` | 6 | 6 | unchanged |
| `message_ends/tests/notes.rs` | 3 | 4 | every test kept, 1 added for the lines of the operator |
| `message_ends/tests/pattern.rs` | 3 | 3 | unchanged |
| `message_ends/tests/python.rs` | 12 | 12 | unchanged |
| `message_ends/tests/reach.rs` | 11 | 11 | unchanged |
| `message_ends/tests/socket_io.rs` | 20 | 20 | unchanged |
| `message_ends/tests/supabase.rs` | 14 | 14 | unchanged |
| `message_ends/tests/whole_app.rs` | 3 | 3 | unchanged |
| **Together** | **140** | **141** | |

### Settings and schedules (`claude/pairs-settings`)

| Test file (in `crates/checks/src/`) | Tests before | Tests now | What became of it |
|---|---|---|---|
| `schedule_ends/tests/differences.rs` | 12 | 13 | every test kept, 1 added for the lines of the operator |
| `schedule_ends/tests/doubt.rs` | 9 | 9 | every test kept; one expects "repo" (section 3) |
| `schedule_ends/tests/final_run.rs` | 4 | 4 | unchanged |
| `schedule_ends/tests/last_look.rs` | 8 | 8 | unchanged |
| `schedule_ends/tests/mod.rs` | 0 | 0 | every test kept; uses the shared pieces |
| `schedule_ends/tests/proof_apps.rs` | 1 | 1 | unchanged |
| `schedule_ends/tests/review.rs` | 11 | 11 | unchanged |
| `schedule_ends/tests/second_review.rs` | 6 | 6 | every test kept; one also checks `app/manifest.json` |
| `schedule_ends/tests/third_review.rs` | 7 | 7 | unchanged |
| `setting_ends/tests/code_shapes.rs` | 5 | 5 | unchanged |
| `setting_ends/tests/differences.rs` | 8 | 9 | every test kept, 1 added for the lines of the operator; one expects "repo" (section 3) |
| `setting_ends/tests/example_files.rs` | 3 | 3 | unchanged |
| `setting_ends/tests/final_run.rs` | 6 | 6 | unchanged |
| `setting_ends/tests/last_look.rs` | 5 | 5 | unchanged |
| `setting_ends/tests/mod.rs` | 0 | 0 | every test kept; uses the shared pieces |
| `setting_ends/tests/probes.rs` | 1 | 1 | every test kept; the made-up apps are read by the shared `made_up_apps` |
| `setting_ends/tests/probes/final-apps.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/final-variants.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/first-more.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/first.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/last-apps.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/last-breaks.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/last-more.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/own-hosts.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/second-schedules.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/second-settings.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/third-schedules.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/third-sentences.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/probes/third-settings.txt` | none | none | made-up apps or stored answers, unchanged |
| `setting_ends/tests/review.rs` | 9 | 9 | unchanged |
| `setting_ends/tests/second_review.rs` | 8 | 8 | every test kept; one expects "repo" (section 3) |
| `setting_ends/tests/silent.rs` | 5 | 5 | unchanged |
| `setting_ends/tests/third_review.rs` | 9 | 9 | unchanged |
| `setting_ends/tests/values.rs` | 2 | 2 | unchanged |
| **Together** | **119** | **121** | |

### AI tools and stored data (`claude/pairs-tools-data`)

| Test file (in `crates/checks/src/`) | Tests before | Tests now | What became of it |
|---|---|---|---|
| `extract/mod.rs` | 6 | 6 | unchanged |
| `extract/python_program.rs` | 15 | 15 | unchanged |
| `stored_ends/count.rs` | 1 | 1 | every test kept; uses the shared pieces |
| `stored_ends/tests/apps.rs` | 4 | 4 | every test kept; the made-up apps are read by the shared `made_up_apps` |
| `stored_ends/tests/apps.txt` | none | none | made-up apps or stored answers, unchanged |
| `stored_ends/tests/ecma.rs` | 11 | 11 | unchanged |
| `stored_ends/tests/mod.rs` | 6 | 6 | unchanged |
| `stored_ends/tests/python.rs` | 5 | 5 | unchanged |
| `tool_ends/names.rs` | 2 | 2 | unchanged |
| `tool_ends/tests/apps.rs` | 6 | 6 | every test kept; the made-up apps are read by the shared `made_up_apps` |
| `tool_ends/tests/apps/answers_1.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/answers_2.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/answers_3.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/correct.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/extra.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/extra_answers.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/fault.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/hard.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/ordinary.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/second_unseen.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/second_unseen_answers_1.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/second_unseen_answers_2.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/sentences.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/unseen.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/unseen_answers_1.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/unseen_answers_2.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/unseen_answers_3.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/unseen_answers_4.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/apps/wrong_answers.txt` | none | none | made-up apps or stored answers, unchanged |
| `tool_ends/tests/ask.rs` | 11 | 11 | unchanged |
| `tool_ends/tests/changed.rs` | 5 | 5 | unchanged |
| `tool_ends/tests/compare_ecma.rs` | 27 | 27 | unchanged |
| `tool_ends/tests/compare_python.rs` | 13 | 13 | unchanged |
| `tool_ends/tests/converted.rs` | 9 | 9 | unchanged |
| `tool_ends/tests/described_ecma.rs` | 13 | 13 | unchanged |
| `tool_ends/tests/described_python.rs` | 12 | 12 | unchanged |
| `tool_ends/tests/joins.rs` | 8 | 8 | unchanged |
| `tool_ends/tests/mod.rs` | 2 | 2 | every test kept; uses the shared pieces |
| `tool_ends/tests/run_ecma.rs` | 22 | 22 | unchanged |
| `tool_ends/tests/run_python.rs` | 17 | 17 | unchanged |
| `tool_ends/tests/trial.rs` | 5 | 5 | every test kept; the made-up apps are read by the shared `made_up_apps` |
| `tool_ends/tests/unsure_ecma.rs` | 20 | 20 | unchanged |
| `tool_ends/tests/unsure_python.rs` | 14 | 14 | unchanged |
| `tool_ends/words.rs` | 2 | 2 | unchanged |
| **Together** | **236** | **236** | |

`crates/checks/examples/message_ends_count.rs` (messages, no test) came over unchanged.

**New tests on this branch:** `crates/checks/src/ends_shared.rs`, `ends_notes.rs` and `ends_files.rs` for the shared pieces, `crates/server/src/more_ends/tests.rs` for the connection, `crates/cli/tests/more_comparisons.rs` for whole inspections with all five on, and cases in `run_store/tests.rs`, `feature_gate_tests.rs` and `run_compare/tests_baseline.rs`.

## 6. Rules

**The branches bring no new rule and change no rule text.** Nothing was added to the default rules. The comparisons work without a rule, because they report to the operator only. Before one of them can write findings, the owner has to approve its rule:

| Comparison | What its design note proposes |
|---|---|
| Messages | It fits `ARCH-MESSAGE-BOTH-ENDS-1`. Comparing the fields of a message needs one more sentence there |
| Settings | A small rule of its own. `ARCH-CONFIG-CHECKED-AT-START-1` doesn't cover it |
| Schedules | One more sentence in `ARCH-APP-SERVER-AGREE-1`: a schedule in a settings file isn't a call the project's code makes |
| AI tools | A rule of its own. None fits |
| Stored data | None in this section. The rules since 2026-12-29 are in section 14 |

## 7. Counted lists

The branches change none of these lists. Each was counted again after feat was merged in, the last time at `8a91e998c`:

| List | Entries | Changed here |
|---|---|---|
| `BOOKKEEPING_KEY_NAMES` | 52 | no |
| `ALL_FINDER_KEYS` | 12 | no |
| `EXPECTED_FIXTURE_TEXTS` | 35 | no |
| Rows of `engine-finder-removal-ledger.md` | 243 | no |

Three lists did change: `Feature::ALL` grew from 14 to 19, the exceptions of feat's wording rule (`REPOSITORY_STAYS`) from 10 to 11, and the list of tests that may be ignored (`.config/test-ignore-allowlist.txt`) got a row for `write_the_questions`. That is no test but a tool of the AI tools branch that writes the questions for a new round of trial answers.

## 8. What ran

On 2026-12-27, after the second look (section 11) and with feat at `8a91e998c` merged in:

| Check | Result |
|---|---|
| `cargo fmt --check` | Clean |
| `cargo clippy --all-targets -- -D warnings` on `camerata-checks`, `camerata-api-types`, `camerata-server`, `camerata` and `camerata-test-env` | Clean |
| All tests of `camerata-checks`, `camerata-api-types`, `camerata-server` and `camerata` | 17,011 run, 17,008 passed, 3 failed, 20 skipped |
| The list of ignored tests, and `one_retry_loop_pin` of `camerata-llm` | 57 and 4 passed |

The three that failed ran as `root`, with that user's home folder: two in `client_source::delete_tests` and `the_gate_refuses_the_operators_home_directory_on_every_surface`. Run again as an ordinary user, all three passed. None of them touches a comparison.

**Not run:** the two tests `a_resumed_30k_site_calibration_...` of `camerata-server`, which were left out for their time, the doctests and the packages that were not touched. `camerata-ui` can't be built on the machine this was made on. Nothing ran against a model.

## 9. Open, and ideas

- **Real apps.** All numbers above are from made-up apps. Issue 1808 asks for a measurement on real ones before any switch is turned on.
- **Findings and a second look**, as the two older comparisons have them (`two_ends::Ends`). This needs the rules above.
- **The question to an AI reviewer** (`tool_ends/ask`) came over with its tests and is not called. The call belongs in the agent layer.
- **An estimate.** The five cost nothing today, so the estimate has no line for them. A second look would need one.
- **Generated files** are given to these comparisons too. In the app and database comparison, queries in generated files are left out. Whether that is better here should be seen on real apps.
- **From the review, still open:**
  - AI tools: fields inside a field are compared one step deep since round 9 (section 13), deeper ones are not. `const { order_id, ...rest } = args`, a tool of the provider beside a function, and the `ai` package with `tool({ execute })` still give "can't tell" or "not read".
  - Messages: `map.get(job.name)` with a `new Map([...])`, `Object.entries(handlers).forEach(([name, handle]) => socket.on(name, handle))`, a worker file given with `path.join(__dirname, "proc.js")` and a workspace package without `main` are "can't tell", although the code shows them.
  - Messages: a new language has to be added inside each library's reader.
  - Schedules: a Hono route mounted with `app.route("/jobs", jobs)` is not followed. Only `vercel.json` gives schedules, and `read` calls it directly, so a second source needs a small change there.

- **From the second look, still open:**
  - Time: a value that goes through helpers which each use it many times grows with about the fourth power. Twelve helpers in a row, each handing its parameter on 24 times, take over a minute (12 times: a few seconds). The limit ends it. Keeping the answer per parameter in `tool_ends/ecma/needs.rs`, `by_parameter`, would solve it.
  - AI tools: two names for one object. `const a = args; args.tenant = user.tenant; load(a.order_id, a.tenant.id)` says that the code needs `tenant`.
  - Links: one that leads into `node_modules` or `vendor` leaves every missing end open, although the folder itself doesn't.
  - Messages: a queue or channel with a fixed name that stands in another text still means "can't tell" for two names that are not alike. The same goes for a BullMQ queue of which only the start is known (`mail-worker` in a deployment file for `mail-${env}`), and for a Supabase channel in a file of another language, when some such file in the repository does show a sign of sending or receiving.

## 10. The review of 2026-12-27

An independent review (`claude/review-three-comparisons`, `docs/reviews/three-comparisons.md`) found eight things to fix. Each has a test that fails on the code before. The tests on time count steps, not seconds.

| # | Found | Now | Tests |
|---|---|---|---|
| 1 | AI tools: the time grew with the fourth power of the number of tools | What gets to a place is worked out once per file. It grows with the square at most | `tool_ends/tests/many.rs` |
| 2 | A field with a default counted as needed | A conversion or a comparison is followed to its default. What the code doesn't settle is "can't tell" | `tool_ends/tests/given.rs` |
| 3 | A field that is tidied up counted as never read, and hid a real fault | What has run before the place counts, not what stands anywhere in the code | `tool_ends/tests/given.rs`, `order.rs` |
| 4 | Fields the code adds itself were reported when the name was used again | Every value of the name counts | `tool_ends/tests/given.rs` |
| 5 | Messages of Supabase that the database sends were called missing | A channel for each record is searched by its fixed part | `message_ends/tests/supabase.rs` |
| 6 | Stored data: every pair was built before the list was cut | At most 1,000 pairs are built, the likest first. The others are counted | `stored_ends/count.rs` |
| 7 | Messages: long expressions took quadratic or cubic time | What stands around a place is worked out once, on the way down. The time grows evenly | `message_ends/tests/long.rs` |
| 8 | One link inside the repository, or an `.env.example`, hid every fault | See section 2 | `ends_files.rs`, `more_ends/tests.rs` |

From its list for later: the limit on time (section 2), the exception for the chat's text (section 1), `args.lang ||= "en"` and `??=`, `suppress(KeyError)`, a list of missing keys, and the note on `is_sdk` in the design of the AI tools. What is left is in section 9.

**One test expects something else now:** `run_python.rs::a_field_the_code_adds_itself_is_not_read_from_the_model` no longer has the line with `args.setdefault("user_id", ...)`. That call takes what the model gives and only fills a gap, so the field is read with a default. `given.rs` tests it.

**Where a real fault could have been lost,** the tests hold the other side as well: a conversion without a default still needs the field, a wrong name that is tidied up is a fault, another channel hides nothing, and a link out of the repository still leaves a missing end open.

## 11. The second look of 2026-12-27

A second review (`docs/reviews/three-comparisons-2.md` on the same branch) found the eight points solved, and four side effects of the solutions. Each has the review's examples as tests that fail on the code before.

| # | Found | Now | Tests |
|---|---|---|---|
| 1 | AI tools: a field with a default was only a note, also when the description has the same name in another spelling that nothing reads (`Number(args.maxResults) \|\| 10` beside `max_results`). What the model asks for is lost then, and nothing said so | The other spelling is looked for first. With one, a person decides, with or without a default | `tool_ends/tests/given.rs` |
| 2 | Messages: any text with the start of a channel (`room:`) hid a real fault | Two loose ends on one channel with nearly the same name stay for a person, whatever else names the channel. The start of a channel counts only where a text may send or receive | `message_ends/tests/supabase.rs`, `mentions.rs` |
| 3 | AI tools: "sets it only on some ways" was said where every way sets the field or leaves | The writes of a field are looked at together: `if` and `else`, `elif`, a `switch` with a default, a `match` with a last case for all, `try` with its handlers, and helpers that do the same | `tool_ends/tests/given.rs` |
| 4 | A comparison worked on after "took too long, not compared" | See section 2, the row on two minutes | `ends_stop/tests.rs`, `more_ends/tests.rs` |

**What counts for the start of a channel** (point 2). No key of a store (`redis.get`, `localStorage.setItem`), no key of a page's queries (`queryKey`), no attribute of a page's own element (`<div id=...>`), and in SQL no access rule and no plain row. A file in another language counts for Supabase only when some such file in the repository shows a sign: `broadcast`, `realtime.send`, or `topic`, `event` and `payload` together. `realtime.send`, `broadcast_changes`, the call over HTTP, a client in another language and, in TypeScript and JavaScript, a helper of another package hide what they hid before. Section 12 says what became of the texts that are passed over.

**Old and new on the same input:**

| Input | Lines that changed |
|---|---|
| 3,000 random programs for messages (Supabase, BullMQ, Socket.IO, Python) | Only those with a text that names the queue or channel. New lines are all "for a person to decide", apart from the ones where the text can't send or receive |
| 12,000 random programs for AI tools, half TypeScript and half Python, held against an answer worked out way by way | Untrue "only on some ways": 1,164 before and 0 now with simple branches, 855 before and 11 now with branches in branches. No true one was lost, apart from 4 with `try { write } catch {}`, which counts as done, as before |
| 56 public packages from npm and PyPI, all five comparisons | None. All 464 lines are the same to the letter |

## 12. After the third look: messages

The third look (`docs/reviews/three-comparisons-3.md`) approved the branch and named two points to solve before the messages are measured on real apps. This is on a branch of its own. Everything stays off.

**1. A large SQL file.** For each place with the start of a channel, the whole statement around it was read again. Now each statement is looked at once. `message_ends/tests/long.rs` compares the steps for two sizes: 3.3 and 13.3 million before, evenly now. Measured in a release build, with one `insert into notes (id, topic) values ...`:

| Size | A row on each line: before | Now | All rows on one line: before | Now |
|---|---|---|---|---|
| 62 KB | 57 ms | 7 ms | 77 ms | 12 ms |
| 250 KB | 829 ms | 13 ms | 1,024 ms | 83 ms |
| 500 KB | 2,898 ms | 21 ms | 3,828 ms | 267 ms |
| 1 MB | 12,280 ms | 36 ms | 16,368 ms | 990 ms |

The times are of the whole program, with its start. The review measured 62 ms, 1.3 s, 5.5 s and 13.9 s on its machine. What is left with all rows on one line is the search for the start of the line, which is older. No file over 1 MB is read, so it ends at about a second for each file.

**2. A firm "nothing sends it" where the text may send after all.** A text that was passed over still hides nothing. But the difference is now "for a person to decide", and its line ends with the place: "Its channel also stands in ...". That goes for a call of a store (`rooms.get(...).send(...)`, `subs.set(...)`), a key of a page's queries, a plain row in SQL, and a file in another language when no such file shows a sign of sending. It stays firm beside an access rule (`create policy`) and an attribute of a page's own element (`<div id=...>`, and an `id` in an HTML file): neither can send. The review's samples are in `message_ends/tests/supabase.rs`. No difference has gone silent.

**3. "Only on some ways"** is no longer said for `process.exit()`, `sys.exit()` and `os._exit()`, nor for a `match` whose last case is a name (`case other:`). Only a single pattern counts: `case other, None:`, `case a, b:`, `case _, None:` and `case a,:` take only a list of that length.

**Old and new on the same input:** of 3,000 random programs for messages, 54 say something else, and all of it is "for a person to decide" with the place. 56 public packages with all five comparisons give the same text to the letter. Every result of the trial sets is the same.

**What ran:** `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` on `camerata-checks`, `camerata-server` and `camerata` are clean. All tests of `camerata-checks`, `more_ends` of the server, `both_comparisons_off` and `more_comparisons` passed: 4,837. Not run: the other tests of `camerata-server` and `camerata`, and the doctests.

**Still open from the third look**

- **When messages are measured on real apps:** count the lines that are "for a person to decide" only because of a passed-over text apart from the others. A cache key with the same start as the channel is common. If there are many, a read of a known store (`get`, `getItem`, `has`) could stay firm as long as nothing is called on its result.
- "Only on some ways" is still said for `exit(1)`, `globalThis.process.exit(1)`, a helper that always throws, `for ... else` and a `break` with a label. The helper would need the function behind a call, which the look at the ways doesn't have.
- Texts that still hide two different names, though they can't send: `redis.setex`, `mget`, `hgetall`, `revalidateTag`, `useSWR`, `invalidateQueries`, `key={...}` of an own element, and a key that is first put in a constant.
- AI tools: a field is set and then the arguments are read anew (`args.t = x; args = JSON.parse(...); use(args.t)`). That stays silent.
- AI tools: a file with 13,000 functions of one line takes 7 to 9 s, growing with the square. The limit covers it.

## 13. AI tools: until it is usable (from 2026-12-29)

The brief is `docs/plans/2026-12-29_comparisons-until-usable.md` on `brief/review-chain-1229`. It asks for the numbers of each round here. The switch stays off.

**What is measured:** nine real open source apps of nine builders, cloned outside this repository (six in TypeScript, three with Python), and 24 faults planted in copies, of seven kinds: a name, a field, a field that may be left out, a type, an allowed value, a tool of the page, a field swapped with an optional one. Each stands beside correct places of the same kind, which are the rest of the app. The nine apps are named nowhere here. They are practice apps: the author has seen them, so their numbers say less than those of the review.

| Round | Tools described | Both ends agree | False reports | "Can't tell" | Planted: certain | Can't tell or a note | Passed over |
|---|---|---|---|---|---|---|---|
| 0, before | 36 | 3 | 0 | 21 | 0 | not counted apart | not counted apart |
| 1, the package `ai` | 244 | 186 | 0 | 33 | 6 | 4 | 14 |
| 2, values in TypeScript | 244 | 187 | 0 | 32 | 16 | 3 | 5 |
| 3, tools of an app's own style | 351 | 293 | 0 | 11 | 22 | 2 | 0 |
| 4, the first review's causes | 351 | 293 | 0 | 11 | 22 | 2 | 0 |
| 5, descriptions that go on out of sight | 351 | 293 | 0 | 11 | 22 | 2 | 0 |

Three more apps came in for round 5, 26 tools described with both ends in one of them before the round and 53 after it:

| App | Tools that agree | "Can't tell" before | "Can't tell" after |
|---|---|---|---|
| A large Python app with a registry of tools | 53 | 43 | 2 |
| A large TypeScript app | 6 | 10 | 10 |
| An app without tools for a model | 0 | 2 | 2 |

In a copy of the Python app six faults were planted in six tools, beside one correct change: 5 certain, 1 "can't tell", and the correct change is not reported. The open one is a wrong name whose right name is still read beside it.

**What round 3 reads now**

- **TypeScript:** an object with a name, a description, a schema and the code that runs it, wherever it is handed; a class for each tool; `tool` of LangChain and `createTool` of Mastra; schemas of `effect`, TypeBox and valibot beside zod.
- **Python:** functions under the decorator of a library, a class for each tool, a class with a method that gives its description, an object of a class with its code, a class of the app that carries a tool call (`ToolCall(name, args)`), and values as in TypeScript.
- **What only looks at the arguments** no longer leaves a tool open: a text made of them, a callback that is told of them, a record such as `metadata`, a check of which fields are set, the answer to the model.
- **Where the arguments go as a whole to code that is not followed**, the tool stays open only when a described field has no place yet. The columns of a table of Drizzle and the keys of a written type count as places. A wrong name always leaves a described field without a place, so this hides no wrong name. It does pass over one kind: code out of sight that reads a field nobody describes, while each described field is read in sight.

**What round 4 reads now.** The nine apps show no change, because the author's apps have none of these ways. Each cause of the first review (`usable-ai-tools-0.md`) was rebuilt in made-up apps instead, with a wrong field and a wrong name in each: `tool_ends/tests/taken_in.rs`.

- **Python: a function that takes in one tool for each call,** or stands above the code as a decorator. The name, the schema and the code are read at the call, and the table the function fills counts as shown once every call to it is read. A tool taken in under another name than its description has is a fault, unless the code gives the description that name.
- **A call that passes a loop which logs, counts or saves it** (`watching.rs`). Code out of sight whose name says that it keeps something, or whose result nobody takes, hides nothing. Code that may give the arguments other keys still does: `args = check(name, args)`, `normalize(name, args)`, `complete(args)`.
- **A list of objects and a map made from it,** also when a copy leaves out the code: `({ execute, ...spec }) => spec`, `{k: v for k, v in tool.items() if k != "run"}`.
- **Lists that are joined, filtered and handed on:** `[...A, ...B]`, `A.concat(B)`, `A + B`, and the ways to ask whose tool a name is (`A.some(..)`, `any(..)`, a set of the names).
- **A name that is handed on to code which does nothing for it** counts as run by nobody.

**What round 5 reads now**

- **A description that goes on where nobody follows it** (a registry object, a cleaning step, a package) used to leave every tool open. Code that renames, adds or removes a field has to write its name somewhere: with a type, near the words of a schema, or in a call with a tool. So such tools are compared as they are written, unless the name in question stands in such a place. One line says how many tools that were and where the first is.
- **A field that code adds to each description** with a literal name counts as described from then on, and code that reads another name is found.
- **A registry of objects in Python:** dataclasses and classes that hold the schema and the code, a call `register_tool(name=, schema=, handler=)` of an object that isn't shown, and keys that a loop names one by one. A function that is only asked about a tool (`check_fn=`) is no longer taken for the code that runs it.

**What round 6 changes: a step that renames every field** (`renames.rs`, `together.rs`). Round 5 rested on the sentence that code which renames a field has to write its name near a schema. The reviewer showed three correct apps where that isn't so and which got a certain report: a loop that puts the same beginning in front of every field, and a list of old and new names in another code file or in a data file. Now:

- A step that puts a value under another key than it had (`props["p_" + key] = props.pop(key)`, a dictionary made anew, `Object.fromEntries(..)`, `mapKeys`) is found, also in a helper of its own that code about tools uses, over three calls.
- Where there is such a step, a difference is certain only with a proof that the step didn't cause it: some field on the same way is still read by the name it is described with (a rule for all fields would have changed that one too), and no file the step can take a list from has both names side by side.
- Otherwise the tool is "can't tell", with the line of the step. The same goes for the name of a tool that is looked up in a list.

On the practice apps nothing opened: 22 of 24 planted faults are certain as before, and 5 of 6 in the large Python app, which does rename fields that a model's API refuses.

**What round 7 reads now.** The two causes the reviewer named as the largest, and what they showed on real apps:

- **Servers of the Model Context Protocol that answer the two messages themselves** (`setRequestHandler(ListToolsRequestSchema, ..)` and `(CallToolRequestSchema, ..)`; in Python the two decorators, or two functions given to `Server(..)`). The list, the code that picks by the name (`switch`, `if`, a table, a class, a function of its own) and schemas made by a helper are read. Two servers in one repository are two. Where the code that runs the tools is not shown, a line of its own says so.
- **A tool that is registered with its code and described once more** for the model that calls it. Each description is held against the code. That needs a call that hands on name and arguments as they are; one that changes them stays "can't tell".
- **A function that several tools share** reads for each of them only the fields that its own call hands over. Before, one correct app got a certain report here, in a version that was never pushed.
- **One tool for several actions** in Python: a field of the arguments picks the function from a table that is shown, and each of them is followed.
- **A class for each tool that hands its name to the class above it** (`super().__init__(NAME)`), in Python.
- **The same answer at every run.** Some of what is said depended on the order in which files came out of an unordered set, so one app could get other lines from one run to the next. The order is fixed now.

| Practice apps, round 7 | Result |
|---|---|
| 17 unchanged apps | 0 false reports, 29 "can't tell", 1.7 for each app (10 and 7 of them in two apps) |
| 4 repositories with such servers, unchanged | 177 tools agree, 0 false reports, 3 "can't tell" |
| 24 faults planted before | 22 certain, 2 open |
| 9 new faults in copies of these servers | 6 certain, 2 open, 1 passed over |

Passed over: a field that the description lets the model leave out, handed as it is to a package that needs it. Open: a wrong name beside a call that runs for every tool, and one whose right name stands in another text of the server.

**What round 8 reads now.** The four further forms of a turn with a model that held most of the "can't tell" in the review. Each was built again as a small made-up app, in both languages where it makes sense, eight in all. Before this round one of the eight reported its planted fault, now all eight do:

- **One object for each tool, looked up in a table by a function that parses a text only when it gets one.** `if isinstance(arguments, str): arguments = json.loads(arguments)` counts as parsed from there on. So does a value that goes into a parameter declared as an object. Before, this app got an untrue note ("the code never reads it").
- **An own form of a call.** A function for each provider gives back `{ id, tool: block.name, params: block.input }`, and other code reads `call.tool` beside `call.params`. That is a tool call when the file may get such an object: it imports the file that makes it, is imported by it, or stands beside it in a file that imports it. The same two keys anywhere else mean nothing.
- **Functions kept by something.** `new Agent({ buildTools, runTool })`, `this.runTool = options.runTool`, `constructor(private runTool)`, a context object, a dataclass. A call through them runs the function when every place that gives one is shown. When one place is not shown, the tool stays "can't tell".
- **The tool is told, a person is asked.** `yield { type: "tool_start", name, input }` tells whoever listens, and a listener that reads the call is followed. `if (!(await approve(name, input))) continue;` only decides. When the code goes on with what `approve` gave back, the tool stays "can't tell".
- **Tables made from a list.** `new Map(TOOLS.map((t) => [t.spec.name, t]))`, `Object.fromEntries(..)` and `{tool.name: tool for tool in TOOLS}`.

| Practice apps, round 8 | Result |
| --- | --- |
| 17 unchanged apps | 0 reports, 29 "can't tell" (1.7 per app), as in round 7 |
| 4 servers of the Model Context Protocol, unchanged | 177 agree, 0 reports, 3 "can't tell" |
| 24 planted faults | 22 certain, 2 "can't tell", 0 passed over |
| 8 rebuilt forms with one fault each | 8 certain (before: 1), and 0 reports on the correct ones |

An app of 85,000 lines takes 1.2 seconds, and took 0.9 before round 1. The largest practice app (5.6 million lines) took 37 seconds then, 103 at the worst, and 68 to 77 now, with the same answers to the letter. The limit is 120.


**What the review of round 7 named, and one more found on the way.**

- **A check that refuses what the model is told.** A server that checks the arguments with a schema (zod, a model of pydantic) refuses a value of another kind, one that its list does not have, and a call without a field it wants. All three are certain now. Before, such a tool counted as "agree". A schema that converts (`z.coerce`, `z.preprocess`, a `before` validator) is no fault, and for pydantic only a list or an object against something else counts, because it makes numbers out of texts by itself.
- **A field the code sets before the check** (`Schema.parse({ ...args, user: session.user })`) was reported as missing in the description although the app is right. None of the practice apps has it. It is no report now, in both languages.
- **Time of the stored data.** Which state of a page holds which key was read anew for every use. It is read once for each file now. On a made-up page with 1,500 keys: 27 seconds before, 4 now. The answers on the 17 practice apps are the same to the letter.

- **Steps that rename some fields.** That another field keeps its name counted as proof that no step renames. For a list or a function it is none. Now each step says what it does to a name: puts something in front, swaps one part for another, goes by a list, or is not understood. The list is looked for: written out in the code, given back by a function, or in a data file that is there (`.csv`, `.tsv` and `.txt` too). A list that is shown and does not have the name leaves the report certain. One that is not shown, and a function that is not read, leave the tool "can't tell". The same for the names of tools. No result on the practice apps changed.

**What round 9 reads now.** Everything since the last review, measured on 54 real apps instead of 17. All were cloned outside this repository, and faults were planted in copies by a small program: it renames a field, lets the model leave one out, changes an allowed value, renames a field inside a field, or renames the tool, one fault at a time and at most 14 for each app.

- **Fields inside a field**, one step deep: `z.object`, JSON schemas and Python classes. Deeper ones are not compared.
- **A field the model may leave out and the code uses all the same** is a fault for certain, unless the code asks somewhere whether it is there. When a check refuses the call without the field, a person decides, because the model gets an answer and can try again.
- **Texts and kinds of values that the code refuses**, also when the check is written by hand.
- **A tool under another name.** When the code gives up at a name it doesn't know (`default: throw`, `if not tool: return error`), a renamed tool is a fault for certain, whoever else gets a copy of the call: a wrapper that logs, a web route, a kept message. Otherwise it stays "can't tell".
- **`tool_choice` that names a tool which isn't in the list beside it** is a fault for certain, if the list is shown in full and gets nothing more later.
- **Wrappers and shared helpers.** What a wrapper does with a field of its own (`args.requestId`) counts for all its tools, and what a helper checks for one tool counts for that tool only. A tool without fields is compared once no code of its own reads one.
- **Two schemas for one tool.** Where a function of the app tells the model one schema and checks the arguments with another, the model's is compared, with the defaults of the other.
- **What a model is told in the text only**, in Python: a docstring that lists a parameter which the function doesn't have is a note.

| 54 unchanged apps, 42 of them with tools besides app 35 below | Result |
| --- | --- |
| Tools described | 2,116, both ends agree for 1,604 |
| Certain reports | 0 |
| For a person | 3, each looked at and a real difference |
| "Can't tell", without app 35 | 165, 3.1 for each of 53 apps. 30 of the 53 have fewer than two |
| of these: the arguments go straight into a network call | 33, 24 of them in one app |
| "Can't tell" in app 35, whose style is not read | 229 |

**The third point of the bar (fewer than two for each app) is not reached.** The two ways out are in section 15, points 6 and 7. The rest are single causes: no other one stands for more than nine tools.

| Planted by the program | Three runs earlier | Now |
| --- | --- | --- |
| Faults | 260 | 249 |
| Certain | 177 | 223 (90 %) |
| For a person | not counted apart | 5 |
| "Can't tell" or a note | not counted apart | 20 |
| Passed over | not counted apart | 1, certain since |

The runs do not hold quite the same faults: at most 14 are taken evenly from each app's list, and the list changes with what is read. At least four faults of the earlier run and three of this one were planted in the wrong place by the program (in a text, in an answer). The three are left out here.

A further set of 37 faults written by hand, the hard forms of the reviews: 31 certain, 6 "can't tell" or a note, none passed over.

**What it does not read.** Fields two steps deep. A field that is compared with something and has no type, when the model may leave it out (`one.line === line` finds nothing then, which may be meant). A description that allows a value more than a `switch` without `default` knows. A function looked up in a table by a field (`T[args.kind](..)`) that has no entry for one of the allowed values.

**What round 10 reads now.** Everything after round 9, measured on 61 real apps instead of 54. The new ones were taken because the author hadn't seen them, and they showed the most.

*What was wrong before, said plainly:*

- **One new app got 13 certain reports that weren't true.** Its code keeps the arguments in a variable outside the function, or runs a tool through a wrapper. All 13 are gone, and each has a test.
- **A false report stood hidden behind an untrue "can't tell".** Repairing the one showed the other. So a "can't tell" is now checked for its reason as well, not only counted.
- **Two forms were passed over without a word:** servers in Python that read the messages `tools/list` and `tools/call` by hand, and an app of six tools whose description stands beside its code in one object. An app that makes its schemas with small helpers hid about 260 tools.
- **The largest app was not compared at all for a while.** It had gone over the limit of 120 seconds, and the measuring list had lost it. It takes 60 seconds now and stands in the list for good.

*New ways the code can be written that are read now:*

- **Where the code stands:** code handed over by a wrapper, a second function for the same tool, code under another key of the object, functions of a package that take a tool as one object, the calls LangChain gives back, a server that reads the protocol's messages by hand.
- **How the arguments travel:** inside another object, in a variable outside, parsed in the place where they are kept, parsed or left as they are depending on their kind, through functions that call each other in a circle or in a long row.
- **How a field is taken out:** by a small function that gets its name (`text(args, "berth")`), in both languages, also when several tools share the function that calls it. When it gives up without the field and the description lets the model leave it out, a person decides.
- **How a description is made:** schema helpers, field names put together by a helper, a description that may have more fields than the code shows.
- **Which tools the code goes on for:** `if (isOwnTool(name)) return runOwnTool(name, args)` is followed into the function.
- **A tool that a list still knows and the code behind it gives up at.** Such a renamed tool got a doubtful note, and one was even counted as agreeing. It is a fault for certain now.
- **Two servers in one repository.** What a server lists and its own code gives up at is a fault, whatever the other server runs. Before, each kept the renamed tools of the other one open.
- **A field renamed in one of two places.** `properties` has the new name and `required` still the old one. That counted as agreeing. It is a fault for certain now, and a required field that nothing describes is "can't tell".

*What no longer leaves a tool open:* a parameter that is only text and so holds no calls, fields of events, a switch for each tool (`toggles.set(name, true)`), and a script in `scripts`, `evals`, `bench` or `benchmarks` that asks a model a question of its own.

*A record of a finished call* (`{ args, result }`) no longer counts as code that sets fields of the next call.

*The coverage line says less that isn't true.* "Not read: tools given to a model through `zod`" stood in 12 of the 61 apps, because a schema there has a field called `tools`. Packages that only describe, keep, show or test values are no longer named, and a folder like `@/store` is no package.

*What became more careful:* a field the code sets on the call itself before the tool runs is "can't tell" with that reason. A check that lets a field be missing, a field with only one allowed value, and a name that gets a new value are no certain fault.

| 61 unchanged apps | Result |
| --- | --- |
| Tools for which both ends agree | 3,073 |
| Certain reports | 0 |
| For a person | 1, looked at and a real difference |
| "Can't tell" in app 35, whose style is not read | 229 |
| "Can't tell" in the other 60 | 489, 8.2 for each |
| of these: in two apps whose tools go to code outside (apps 63 and 65) | 249 |
| of these: in the other 58 | 240, 4.1 for each |

To look for false reports that a "can't tell" hides, the check was built once so that it ignores each reason that leaves a tool open. Over all 61 apps one certain report came up, and there the code really sets the field itself. So the open tools hide no known false report.

| Planted by the program, one at a time in 36 apps, at most 10 in each | Certain | For a person | "Can't tell" | Only a note | Passed over |
| --- | --- | --- | --- | --- | --- |
| A field renamed (124) | 112 | 0 | 11 | 1 | 0 |
| A field the model may leave out now (57) | 41 | 8 | 2 | 5 | 1 |
| A tool renamed (39) | 34 | 0 | 5 | 0 | 0 |
| An allowed value changed (18) | 17 | 0 | 0 | 0 | 1 |
| A field inside a field renamed (6) | 4 | 0 | 0 | 2 | 0 |
| **Together (244)** | **208 (85 %)** | **8** | **18** | **8** | **2** |

The program planted 251. Seven landed in a description text, or changed a value that no code asks for, and are left out. Four of the seven were planted again by hand in the right place, and all four are certain. Of the two passed over, one is an id that the code only looks up in a list and then says "not found", and one a value that the code never asks for by name.

Twelve apps were planted in before and after the repairs of this round, 109 faults each time: 76 certain before, 83 after the first repairs. The repair for two servers and the one for half a rename came later.

The 37 faults written by hand (the hard forms of the reviews): 31 certain, 6 "can't tell" or a note, none passed over, as in round 9.

An app of 85,000 lines takes 0.8 seconds (0.9 before round 1). The three largest, 4.6 to 5.6 million lines, take 42 to 51. The limit is 120. The stored data of 17 apps gives the same answers as before, to the letter.

**The bar, point by point, on the practice apps:** 1 holds (no certain report in 61 apps). 2 holds for the 8 of 10 (85 %). Two of 244 were passed over, both named above. 3 isn't reached. 4 holds as far as it was looked at. 5 holds.

**The third point of the bar (fewer than two for each app) is still not reached.** The seven new apps have more tools that hand everything to code outside the repository. The two ways out are the same as before: section 15, points 6 and 7.

## 14. Stored data: from a count to a comparison (from 2026-12-29)

The first review planted six faults in stored data and none was reported: four were a note among many, two were passed over without a word (`usable-ai-tools-0.md`, causes 6 and 7). So the count became a comparison of cookies, `localStorage` and `sessionStorage`. The switch keeps its name and stays off.

**What is held against each other**

| What | A certain report | No report |
|---|---|---|
| **The key** | A key is read, nothing writes it, and a written key is like it: the same key in the other store, another spelling, the parts in another order, one other word, a version more (`cart:v2`), or a word more or less where the same is stored under both. Two keys that are only alike in their place (both the only ones of their file with one end) are for a person, or certain where the same fields or texts are in both | A key with one end and nothing like it: a flag for finding faults, a key another program sets. It is a note. A key whose other end is only a key with a part that isn't shown (`cart:1` and `cart:{}`) is named in the first line |
| **An old name** | none | The reader looks under the new name first, moves the value, or removes the old key |
| **A key that is removed** | Nothing writes it, a written key is like it, and nobody removes that one | Both names are removed in one function. Where the right one is removed elsewhere, it is a question for a person |
| **A field inside the value** | The code reads it, nothing writes it, and the code needs it, or a written field nobody reads is left over | The code does without it, or reads it beside the new name. It is "Worth knowing", also when a field that nobody reads (`version`, `savedAt`) stands beside it |
| **A text** | The code compares the value with texts of which none is ever written | One of them is written |

Fields are compared at any depth and in the items of a list (`items[].quantity`). What is written is read from the code, from schemas and from TypeScript types; what is read is followed through functions, loops, the state of a page and schemas. Functions of fourteen packages that keep a value under a key count as both ends of it.

**What it can't read is said.** The first line names how many keys the code has, how many have both ends, for how many the fields were compared, and each key whose fields were not. A key whose other end may stand in a file nobody saw, or in a call that is not known, is "can't tell" with that place. Python's side of a cookie is compared by its key only.

**The numbers.** Seventeen real open source apps of seventeen builders, and 22 faults of eight kinds planted in copies of eleven of them, beside 14 correct changes of the same kinds in other copies.

| Round | Keys | Both ends | False reports | "Can't tell" | Planted: certain | For a person | A note | Passed over | Correct changes reported |
|---|---|---|---|---|---|---|---|---|---|
| 0, the count (eight apps) | 397 | 314 | 0 | a list of 487 pairs | 0 | 0 | not planted | not planted | not planted |
| 1, the comparison | 567 | 473 | 0 | 0 | 14 | 0 | 6 | 2 | 0 |
| 2, its own first misses | 567 | 473 | 0 | 0 | 19 | 1 | 2 | 0 | 0 |
| 3, the causes of the second look (all seventeen again) | 574 | 477 | 0 | 0 | 18 | 1 | 3 | 0 | 0 |
| 4, the look at round 3 | 574 | 478 | 0 | 0 | 18 | 1 | 3 | 0 | 0 |

**Round 3** repairs the seven causes and the two small ones that the reviewer named on 2026-12-29, and the typed templates of the third set:

- Two keys that share a file and nothing else are a question for a person. An old field or text beside one that nobody reads is "Worth knowing". That costs one certain report of the 22, on purpose.
- Code in `.vue`, `.svelte`, `.astro` and `.html` files is read: scripts, handlers and what stands in braces.
- A key that a function with a parameter puts together is held against the plain text of the other side.
- A key with a gap takes no key away any more. Where it is the only other end, that is said.
- A file that can't be read opens only the keys that stand in it, or that its text may put together. Its text is looked through up to 16 MiB. A zero sign in a text no longer hides a file.
- Words count as common only when keys that a helper keeps beside each other (`cart:ts`, `theme:ts`) are left out.
- A lone `&` in the text of a page, `import('./x').T['id']` and ``sql<Row[]>`..` `` take no file away.
- A short name for a folder that stands in no `tsconfig.json` (`$lib`, names in the settings of a bundler) is known from the imports themselves. A method that calls another one of its object by `this` is followed.

Two more apps, one written with Svelte and one with Vue, have 125 keys and 102 with both ends, with no report. Five faults were planted there. The first run reported one for certain, three were "can't tell" because of one large file, and one was only a note. After the last three repairs of the list all five are certain. Three correct changes are quiet.

The two notes of round 2: a wrong name that is read in one function with the right one, which looks like an old name; and a value that is written from code which does not show its fields, named in the first line.

The third note of round 3 is a renamed field that the code can do without: it looks like an old field beside a new one that nobody reads.

**Round 4** repairs what the reviewer named after round 3:

- A word more (`session`, `session_hint`), or many instead of one (`app.lang`, `app.langs`), may as well be another key. It is certain only when the same is stored under both: the same fields, the same texts, or one state of the page that is filled from the one key and put under the other. Otherwise it is for a person.
- A function that reads one key and writes the other one looks for no old name. It has to read both, or remove the old one.
- A field that is read behind a condition on the same value (`if (saved.v === 2) .. else ..`) belongs to an older version. It is no fault when the condition asks for a version or for a field, and "Worth knowing" otherwise.
- A file that can't be read hides nothing when its first 8 KiB say that it is no text: more than one byte in twenty is a control sign. Its name no longer matters.
- `visit.{}`, only read, and `session.{}`, only written, are one question for a person when no third key has that form.

**Time.** The check of stored data got faster, because the callers of a function are looked up once for the repository and no longer once for each file: 52 to 17 seconds for the largest app (3.4 million lines), 2.2 to 1.6 for a middle one.

## 15. For the owner

1. **Stored data compares now.** The brief of 2026-12-29 asks for it (causes 6 and 7). The lines still start with "Counted stored data in", because other places know that start. "Compared stored data in" would be truer.
2. **New sentences for the operator, none for clients:** "`cartItems` is read from local storage in ..., and nothing writes it. `cart-items` is written ..., and nothing reads it."; "the code in ... reads `quantity` from it, and nothing writes that"; "compares it with `true`, and only `1` is written"; "Worth knowing: ...".
3. **Two choices that can be taken back.** A folder whose name starts with a dot (`.agents`) hides no code of the product. An old name that is read in the same function as the new one is never a certain report: reporting it would find one more of the 22 planted faults, and accuse every app that still looks under an old name.
   Also from round 3: "Their other end is only a key with a part that the code does not show: ...".
4. **AI tools are compared with their descriptions as written** where the code that changes them later is not followed. New sentences for the operator: "45 tools were compared with their descriptions as written, because what the code does with their descriptions later is not followed, first in ...", and "Worth knowing about ...: ... never reads it, unless ... takes it out of the description." Where a step renames every field, a tool is "can't tell" (round 6). What it could still get wrong: a package that renames fields. That was not met in the practice apps. New in round 7: "Not read: the code a server runs its tools with, in ...".
5. **A renamed field that the code can do without** (`saved.size ?? 12`) loses what the person had stored, without any error. (A) It stays "Worth knowing", as now. (B) It becomes a question for a person when a field of the same value is written and nothing reads it. By the reviewer's count B shows a person two more of 21 faults and one correct app. I kept A, because it accuses nobody and still says it.
6. **Tools that hand all their arguments straight to a network call** (`client.post("/run", args)`). Nothing in the code says which fields the other side reads. (A) They stay "can't tell", as now. In round 9 that made 3.1 for each practice app, above the bar of two, and in round 10 with seven larger apps 8.2 (4.1 without two apps that hand nearly all their tools to code outside). (B) They count as "handed to a service" in the coverage line, with their number and the first place: 2.5 for each app in round 9. With A such a tool gets the same line whether it has a fault or not. With B it has only the count. I kept A, because it hides nothing.
7. **One practice app (app 35) describes its tools in groups and runs them by a name put together from two parts** (`runtime[apiName](args)`). 229 of its tools are "can't tell". (A) A reader for this one style. (B) It stays as it is. I kept B: it was seen in no other of the 61 apps. It is left out of the average above and named here, so that nobody takes the average for all apps.
8. **New sentences for the operator, none for clients** (round 9): "`x` ... as if it were always there. Its description ... lets the model leave it out."; "The code asks for a tool `x` in .... The model gets no tool of that name in ..., but `y`."; "may be one field under two names"; "gives up when `x` is false"; "the code refuses the call without `x`"; "another name that a tool may get while the app runs"; "the code leaves out `v` in `x`, which the description does not allow"; "its text lists `x` as a parameter ...".
9. **New sentences for the operator, none for clients** (round 10): "the code sets `x` itself in the call before the tool runs"; "the description lets the model give fields that it does not name"; "the description says that `x` must be given and does not say what it is".
