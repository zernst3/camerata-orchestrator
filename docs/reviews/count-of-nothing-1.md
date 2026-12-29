Cloud review (count of nothing)
Head: 76532dc72f1c983340f5d6643dd90ef3dc89b885
VERDICT: APPROVE

Reviewed: 247405ee7..76532dc72. The piece is not in the table of the plan. It repairs two "Later" points of my reviews "always wrong way 2" and "text per place 3", and nobody else is named for it, so I took it.

## What holds

- **No listed fault is lost any more.** When the agent writes 0 for every way of a rule and still lists places under a way that is always wrong, the report is now exactly that of an agent that counts what it lists. I compared the two in about 1,200 made-up answers: three kinds of rules, with and without a chosen way, with statements that a place is correct, places that are not in the file, places listed twice, and problems beside them. There was no difference.
- **Nothing else goes or falls.** Against the same answer without any ways, no row disappeared and none had a lower severity. Some problems now stand under another label (for example `AI-MISSING-CHECK` instead of the rule), with the same severity. That is what an honest count does too.
- **The page is right that a number that is too low hides nothing.** In about 1,360 more answers with numbers at or below the listed places, each place under a wrong way had a row, or the wrong way was what the app does and the one row for the whole app told it.
- **When only accepted ways are listed** with a count of 0, only rows of the grades low and info are missing against an honest count, all about a difference in style. The page says that this stays so.
- **A place that is not in the file** no longer ends lower with several entries than with one of them alone. My pairs and sets of three from the last review show no such case at such a place now, in both orders.

## Guards

14 switched off, one at a time. For 12 a test fails. The other two:
- **The order of the two steps in `find_repo`** (`count_when_all_say_nothing` before `take_out_correct_places`): see "Later".
- **The snippet of an entry alone** in `write_on_held`: with the row's old snippet instead, no test fails. The detail holds the same title, so I found no input for which it matters.

## Tests run on this head

- 1,661 server tests (the finder, conventions, checklist, one way, merging, severities, the rescan's carried rows): 1,660 pass. The one that fails, `the_session_runs_in_isolation_with_the_room_as_its_folder`, fails in this container on earlier commits too.
- 16 command line tests (`both_comparisons_off`, `more_comparisons`, `inspect_agent_finder_e2e`): pass. `cargo fmt --check`: clean.
- Not run: the rest of the server and the command line, the interface, `clippy`, a real run.

## Must fix

None.

## Later

1. **A test for the order of the two steps.** Input: all numbers 0, places 4 and 5 under the accepted exception, 10 and 20 under the wrong way, and the agent calls 10 correct. In the order of the code the app follows no way, and 4 and 5 get their low rows. The other way round "exception" becomes what the app does, and the two rows are gone. The code is right; a later change could turn it round without a test noticing.
2. **A 0 can also be meant.** An agent that lists places it looked at, and writes 0 because none is wrong, now gives rows for them. They wait for a person, so this is the safe side. The author says that nobody has measured how often it happens; it is worth a look in the next real run.
