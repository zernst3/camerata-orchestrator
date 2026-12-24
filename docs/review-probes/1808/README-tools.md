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
