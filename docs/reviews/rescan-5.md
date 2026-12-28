Cloud review (rescan)
Head: 8f479dd2f6adc354f71aaff7b31b24b5383331de
VERDICT: CHANGES

**My four must-fixes are repaired, and each has a test that fails without its repair.** The repair of the second one brings one new fault: when the wrong places are mended in two rescans and not in one, the rescan goes on measuring by the rule's default. The client's sheet then names a way that no place follows, or lists places as problems that a full inspection finds right. The fix is small, and I tried it.

Read: `b6bfdc60b`, `5b8acce97`, `9cabc2730`, the text of `8f479dd2f` and both merges. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. "Wrong" is a place with a way that is always wrong.

## Must fix

### 1. Mended in two rescans, the app is measured by a way it doesn't use (`onboard/one_way.rs:322`, `:365`)

After the first rescan the rule goes by its default, which is right. From then on the source of the measure is "the rule's default", and `follows_no_way_now` never lets go of that. So `one_way_is_left` is not asked again, also when every place is known and all of them do it one other accepted way.

Four files with one wrong place each. Two are mended, then a rescan, then the other two, then a rescan. All four now use the other accepted way:

| Rule | After the second rescan | Full inspection of the same code, and one rescan for all four |
|---|---|---|
| `ARCH-TYPED-PATH-PARAMS-1` | "Rules checked": **Clean**, way "converted and checked before the handler's own work begins". **Untrue:** none of the four places does that. The report has no row about the way | "Convention noted, no problem", way "Each handler converts and checks its own parameters" |
| `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1` | "Rules checked": **Found 4 places**, four low rows "The rule's default is ..." | "Convention noted, no problem", no such row |

- `JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1` and `SQL-DB-INDEX-2` do the same as the second line.
- It stays in the next rescans until somebody runs a full inspection.
- It is new with this change. In the code before, the first rescan said "no single way", and the second one then found the one way that was left (line 302 there). I read that and did not run it.
- The design's own table says otherwise: "Any, every place known | all places left do it one way | One row for that way, as a full inspection says it".
- `compared_tests.rs:255` passes over it, because the two measures differ.

**The same cause, smaller:** when a mix of accepted ways is left after the second rescan, the row says "Part of the codebase follows ... 2 places do it another way". A full inspection and a single rescan say "No convention has been adopted". Line 365 asks for `has_another_standard`, which is true only in the rescan in which the way was lost. `compared_tests.rs:147` leaves out the rows about the way, so no test sees it.

**Fix**, tried on both rules of the table and on the mix:

1. Ask `one_way_is_left` also when the way was not lost and its source is `RuleDefault`, `EarlierChoice` or `MostCommon`. When it says yes, go on as with `has_another_standard`.
2. Take `has_another_standard` out of the condition in line 365.

With both, all these cases say what a full inspection says, and the tests in `onboard::one_way` and the end-to-end rescan tests of the ways still pass. For the test: two rescans in a row in the end-to-end test, with the other accepted way. In `compared_tests.rs`, compare also when all places are known and do it one way, and compare the kind of the row about the way.

## Your questions

1. **The four must-fixes: yes, all repaired.** My cases from `rescan-4.md`, run again from the inspection to the package, give the rows and the sheet of a full inspection after every rescan:
   - one place of a file is mended: "Found 1 place"
   - all four are mended: "consistently follows"
   - two of four are mended: the two wrong places, and the package goes out
   - the line named is not in the file, which is then mended or deleted: the row for the whole app goes
   - a place in a test file: low and marked as a test

   I switched off each repair on its own, the second one in its three parts. Every time one to three of the author's tests failed.
2. **What the comparison leaves out: nothing that I would stop for beyond the must-fix.** I ran about 70,000 rescans of random code and checked the left out ones against the code itself.
   - **Told twice:** never. No row was left for a mended wrong place either.
   - **Lost:** only with more than ten places of a wrong way, see Later 1 and 2.
   - **Lower severity:** no place row differs. One row for the whole app can be higher than the rows for the places, see Later 3.
3. **The project's option or the default:**
   - **Does it say where the measure comes from?** Yes, every row does: "The rule's default is ..." or "The option your project chose earlier is ...".
   - **Can a right place become a problem?** Yes, in the must-fix. In the first rescan a place of another accepted way becomes a low row too, but there a full inspection does the same.
   - **A place that a person has decided on:** a saved option of the project counts, and saving another one makes the next rescan read every file. A ruling on one inspection never counts for the next one, in a full inspection neither. Before, such a rule asked again after the rescan. Now it goes by the default without asking.
   - **Can it drop a high or critical row?** No. Only the engine's own rows about a place go, and those of accepted ways are always low. In the random runs with critical problems of the reviewer beside them, each problem was there once, with the severity that a full inspection gives it.
4. **The merges: nothing is lost.** I counted the lines of every file that both sides touched. The merged file has the changes of both. The only conflict was in `crates/ui/tests/clickthrough/one_table.rs`, where the two fields left out are the default values.

## Later

1. **The rest of more than ten new wrong places is not told** (`onboard/one_way/wrong_ways.rs:253`). The earlier inspection has a row "1 more place", and the files read again have 20 wrong places of the same way. Ten get rows. The row for the other ten is dropped, because a row without a file counts as told already. So the report says "1 more place" where a full inspection says 21. It happened only where the rule then has no measure or a wrong one. In today's library that leaves five rules: three with a wrong way and no default, and two pure decisions with a way that counts as wrong. The line is older than this change. Fix: compare places with a file only, as `tell_the_rest_apart` keeps the two rows apart.
2. **A reviewer's problem can hide one place beyond the ten.** It is counted as the place that wasn't listed, although it can be another one. A full inspection does that too.
3. **One row can say high where the places say medium.** When a wrong way reaches two thirds only after a rescan, the places keep their rows with the highest severity that the rule's text names. A full inspection writes one row for the app, which starts at high. No place is missing, and the rows for the places wait for a person.
4. **The author's question about two thirds:** I would let a rescan measure as a full inspection does when every place is known and the rule is no pure decision. The count is then as good as that of a full inspection. It would also contain part 1 of the fix above. Today such an app gets a low row for each place of the way that most of its code follows.
5. **Rules without a default** keep a wrong way as the way of the app while unlisted places may still follow it, also when the last one is gone. The row then says "in the earlier inspection". Three rules, a known difference.
6. **The engine's low row beside a reviewer's problem can name a way by guess.** For a problem at a line that the reviewer listed under no way, it takes the only other way in use. In a rescan it knows the ways of the files read again only, so it can say "This place uses ..." where a full inspection says "This place does not follow ...". The problem itself is right. I saw it only with my made-up problems.

Not looked at: the author's Later 3, as you asked.

## How this was checked

- My seven examples of `rescan-4.md` and twelve new ones, end to end or in the engine, each beside a full inspection.
- About 70,000 random rescans of mine: with and without more than ten places, with and without problems of the reviewer.
- 270 of the author's tests around the rescan and the ways pass in my copy. My probes and switches are not in this branch.
- Not run: the full test suite, the app's screens and anything a model would do.
