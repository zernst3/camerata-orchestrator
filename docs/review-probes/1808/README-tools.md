# Probes for AI tools and stored data

Review of `claude/pairs-tools-data` at `c8ff1073c`. All code is made up.

| File | What |
|---|---|
| `apps-tools-correct.txt` | 42 correct apps. 19 get a wrong difference (24 rows). |
| `apps-tools-fault.txt` | 36 apps with a real fault. 12 found, 5 said as open, 19 missed. |
| `apps-tools-checks.txt` | Two apps for the sentences the reader gets. |
| `apps-stored-data.txt` | 8 correct apps and 8 with a fault, for a later count. The branch has no code for stored data, so nothing is reported for any of them. |
| `tool_probe.rs.txt` | The program that runs them. It says at the top how. |
| `results-tools.txt` | Its output: correct, fault, checks, stored data. |

Many apps were chosen at weak spots, so the shares are no rates from real life.

## Twelve breaks, one at a time

Run against the 106 tests of `tool_ends`. Ten make a test fail, two do not.

| Break | A test fails |
|---|---|
| `compare.rs`: ignore that code may run any name | yes |
| `compare.rs`: compare two tools of one name with different fields | yes |
| `compare.rs`: never mark a field as spelling only | yes |
| `ecma/roles.rs`: forget the keys beside `{ ...args, userId }` | yes |
| `python/reads.rs`: ignore `"key" in args` and `except KeyError` | yes |
| `mentions.rs`: do not name files that no reader takes | yes |
| `ecma/schema.rs`: ignore `additionalProperties: true` | yes |
| `ecma/dispatch.rs`: give the rest of a function to each of several names | yes |
| `ecma/mod.rs`: do not name files that could not be read | yes |
| `ecma/reads.rs`: say that all reads are shown when the arguments leave | yes |
| `python/roles.rs`: forget the names given beside `**args` | **no** |
| `ecma/reads.rs`: drop the check against `HOLDERS` | **no** |

## Another library

Google Gen AI in JavaScript (fault app 14) is found after four changed lines in three files:
`functionCalls` as a list of calls and `args` as the arguments in `ecma/roles.rs`, and the word
`functionCalls` in `ecma/dispatch.rs` and `mentions.rs`.

# Second review, at `333a450fe`

- `second-apps-ordinary.txt`: 34 made-up apps of a small team, tools joined by hand (O01 to O34).
  17 are correct, 17 have one everyday fault.
- `second-apps-hard.txt`: 32 made-up correct apps, written to provoke a wrong difference (H01 to
  H32). They give no rate, only cases.
- `second-tool_probe.rs.txt`: the probe for this commit. Put it at
  `crates/checks/examples/tool_probe.rs` and run it with the files as arguments.
- `second-results-tools.txt`: what it says about all four files, the old apps included.
- `second-breaks.py.txt`: the breaks. Run it in `crates/checks/src/tool_ends`, build the tests once
  and run them with `MUT=<number>`.

No open source app was measured: downloading the packages was not allowed in this session.

| Apps | Certain | Held | Can't tell or not read | Nothing said |
|---|---|---|---|---|
| 42 old, correct | 0 | 0 | 29 | 13 |
| 36 old, one fault | 13 | 2 | 21 | 0 |
| 17 ordinary, correct | 0 | 0 | 6 | 11 |
| 17 ordinary, one fault | 12 | 0 | 5 | 0 |
| 32 hard, correct | **15 wrong** | 0 | 12 | 5 |

The 15 wrong ones have three causes: the description is changed after it was written (H05, H06,
H07, H17 to H20, H22, H23), `args |= {...}` in Python (H09, H24), and an old field that is read
only where the new one is missing (H15, H27, H29, H30).

| Break | A test fails |
|---|---|
| 1: ignore a name that stands somewhere else | yes |
| 2: ignore that the file with the description could not be read in full | **no** (H32 then gets two wrong differences) |
| 3: treat all services as one | yes |
| 4: call a difference in spelling certain | yes |
| 5: do not ask whether a required field is read | yes |
| 10, 20: a value that may be another one counts as the arguments | yes |
| 11, 21: ignore code that runs for every other name | yes |
| 12, 22: understand a comparison with a name that is not shown | no, only another reason is given |
| 13, 23: understand a test made from the name | no, only another reason is given |
| 14: ignore keys added to the arguments that are not shown | yes |
| 15, 25: every call only adds to a list | yes |
| 16: forget that a `case` falls into the next | yes |

A trial, not on the author's branch: with `hides_fields` true only for `What::Whole` and
`What::Calls` in both `uses.rs`, the 144 tests stay green, O25 agrees, and no app of the four files
gets a new difference.

# Unseen round, at `862860e02`

- `third-apps-unseen.txt`: 30 made-up apps (U01 to U30), 15 correct and 15 with one fault, pushed at
  `5ed06e016` before the code of the trial was read. 28 of them need a question.
- `third-answers-1.txt` to `third-answers-3.txt`: the answers of the three rounds. Each round had
  fresh helpers that got only questions and files, in neutral folders without titles: 8 helpers with
  4 questions each in round 1, 5 helpers with 6 or 7 in rounds 2 and 3.
- `third-tool_trial.rs.txt`: put it at `crates/checks/examples/tool_trial.rs`. It takes the file of
  apps, then `answers` and a file of answers, or `ask` and a folder to write the questions to.
- `third-apps-step1.txt`: 21 new variants for the must-fixes of the second review (S01 to S21).
- `third-results.txt`: what is said about both files.

| Each round | Result |
|---|---|
| Questions | 32, at most 2 for an app |
| Correct apps with a wrong certain difference | 0 of 15 |
| Correct apps with lines left | 3 of 15: U13 (2), U17 (2), U23 (3) |
| Faults: certain / for a person / only "can't tell" / hidden | 6 / 7 / 1 (U24) / 1 (U10) |

## Second unseen set, at e8edb0b91

28 new apps, 16 ordinary and 12 hard, half with one fault. They were pushed (a531b99ee) before the
fix, its commit message or the decisions were read. 26 questions, two rounds, three fresh helpers
each, about 509,000 tokens.

- `fourth-apps-unseen.txt`: the apps. `fourth-answers-1.txt` and `-2.txt`: the answers.
- `fourth-results.txt`: counts for each round, and the lines that are left.
- `fourth-wrong-answers-by-hand.txt`: wrong answers for V16, V18, V20, V22 and V24, written by
  hand to see what the check lets through. No helper gave them.
- `fourth-extra-apps.txt`, `fourth-extra-answers.txt`: X1 and X2 (a file loaded by name that has no
  function of the called name), Y1 to Y3 (a conversion in the same line as the call).
- `fourth-stricter-check.diff.txt`: a trial of three stricter checks, switched by `PROTO`. It is
  not a proposal for the code as it stands. Replayed on the kept answers: `a` (the object has to
  have the called key) costs no line, `b` (a function found by its name has that name) costs 4 lines
  in two apps, `c` (the called part is the name of the function) costs 4 lines in three apps.

V01 has no `tsconfig.json`, so its `@/` paths lead nowhere. That is a gap in the app as written.
With the usual file it agrees without a question. The four lines are still counted.

Build the probe with `third-tool_trial.rs.txt` as `crates/checks/examples/tool_trial.rs`.
