# "Rescan changes" tells one story (#1839)

"Rescan changes" and the ordinary incremental inspection read the files that changed and keep what
the earlier inspection said of the others. The reviewer triages the result and sends it to a client,
so no two rows may contradict each other and nothing may read as clean that was not looked at.

This page holds the rules for the join and the choices behind them. Where a choice was open, the one
that shows more to the person was taken.

## The way a repository does it

An inspection counts the places of every way of a rule. The counts are saved
(`ScanReport.conventions`) and now go into a rescan (`ScanManifest.conventions`). The places in files
that changed or are gone are taken off, the places of the files read again are added, and the rows
are made from the sum (`onboard/one_way.rs`).

| Earlier inspection | Files read again | After the rescan |
|---|---|---|
| No single way | anything | No single way, one row. It says which inspection its counts are from. A place in the files read again stays a row and says "The code has no single way for this." |
| No single way, every place known | the places of all ways but A are gone | One row for A, as a full inspection says it |
| Any, every place known | every place is gone | No row about the way |
| Way A | Way A | One row for A with all places counted |
| Way A | Way B, or no single way, and A still has two thirds of all places | A stays. The places of B depart from A |
| Way A | so much of B that A has less than two thirds | No single way, with the counts of both |
| Way A, every place of it changed or gone | Way B | No single way |
| Nothing recorded | Way B | Way B, said of "the code read again" |
| Way A of "the code read again" | Way B | Put together like the rows above, and still said of "the code read again" |

Choices:

1. **A rescan never makes a new way the way of the repository.** It can only keep the earlier one or
   take it away. A full inspection decides. The one exception: every place is known and all of them
   do it one way.
2. **A place keeps its row under "no single way".** A full inspection has no such rows: it lists the
   counts only. A rescan keeps them, because the reviewer may have decided on them and because it
   shows more. They are not marked as departures, since there is nothing to depart from.
3. **No "consistently" or "zero violations" beside a row of the same rule.** As in a full inspection,
   the row about the way goes when a place shows the rule. The rows of the places name the way. A
   problem that stands under another rule and breaks this one counts too.
4. **A standard that is the rule's default or the project's own choice does not depend on counts**,
   so it stays.
5. **Counts of an older rescan are not used.** They count the changed files only
   (`IncrementalCarry.conventions_carried` is false). The rows are then the only source.
6. **A count that can be too high is given as the earlier inspection's.** The record lists at most ten
   places of a way. When any file of the repository changed, was added or is gone, a place beyond
   those ten may be among them, and nobody can tell. The rows then say "Most of the code followed A in
   the earlier inspection" and "3 more places followed B in the earlier inspection. This rescan did
   not look for them.", with no "n of m". Taking off every place that is not listed would call many
   repositories split. The record keeps the mark (`RuleConvention.counted_earlier`), so a standard the
   reviewer sets later and a saved report that is loaded say the same. The same holds for an
   inspection that recorded no places.
7. **What rescans of an older inspection learn stays what they know of the files they read**
   (`RuleConvention.read_again_only`), however many rescans follow.
8. **The counts in a row about no single way stay as they are**, since a decision hangs on them.

What only a full inspection takes away: "no single way", "3 more places follow X" and a fixed problem
that names no file. The user guide names all three.

## Which problem a number means

The AI review numbers its problems anew in every run, and a part of the inspection can have the same
name in two runs (the part that looks at the joints between folders always has). So "problem 9" of a
kept row and "problem 9" of a new one could be taken for one problem: they became one Fix, a decision
on it counted for both, and a text that names "problem 9" could get the wrong place. A kept row now
has the commit in the name of its part (`scan_cache::mark_carried`), and the lookup of a number also
takes the repository into account.

## The severity of a kept row

The code settles the severity after the AI review: wording floors, wording ceilings, then the bounds
of the rule. The key that decides whether a file must be read again (`AiScanKey`) does not know that
code. A kept row is therefore settled again without a model call (`ai_audit/carried_severity.rs`): the
steps of the code are taken back with the help of the row's own notes, then today's steps run.

- What a reviewer stage, a merge or a person did stays, and so does a note that cannot be read. A row
  that another one at its place raised is never lowered below that: the other one is not there any
  more.
- Rows of the Engine finder: their text is written again after the severity is settled, so the words
  prove nothing any more. Only what does not depend on the words is settled again: a row that asks a
  question is not raised, and a rule about tests is not lowered in a test file.
- A problem of the Agent finder that is no deviation today has no cap for one. That is a fault its rule
  names, or one at a place that is always wrong, which the code before filed as a deviation. It is also
  a problem whose way the rescan took away. The cap's own note says what it took off. Whether the agent
  said "only another way" is not saved with a row, so in doubt the higher severity is shown.
- The bounds of the rules run on every row of every scan, kept ones included. A bound that a later
  rule file relaxed is settled where a run is loaded, not here.

If a severity rule changes in the code, nothing else is needed: the next rescan uses it.

## A problem of a check and of the reviewer at one place

The two are shown as one row. The row of the reviewer inside it is saved with the inspection
(`scan_ledger/joined.rs`), so a rescan carries it on and needs not read the file again. A file is
still read again when an older inspection did not save the row. The note says "because a check's
finding there took in another one, which may be the AI review's", since the other row can also be one
of the same check. When nothing is reused, there is no note.

## The same problem of the repository, rated twice

A problem that names no file can be found again with the same words. The earlier row stays, with the
higher of the two severities and a note.

## Not checked, and not counted as clean

- A repository without a file that can be read says "not checked" for every rule of the AI review.
- A rule can be left open though the earlier inspection said "consistently follows", because the row
  that showed it is gone. The reason therefore says that the earlier inspection "does not show that
  they keep the rule", which holds in every case.
- "Nothing to report, not counted as clean" has its reason on the line below, also with one
  repository, and an entry in the Glossary.

## Two groups with one name

Moving a place to a group by a name that another group of the rule prints puts it into that group
(`report_export/overlay/splits.rs`). A name whose own group already has a live decision keeps that
group, so no decision moves.

## What stays open

1. **After a rescan of a commit that only deletes files, the next rescan reads the whole repository
   again** and does not say why. It costs a full inspection. The code is older than #1839.
2. **A text the owner edited can become out of date.** An edited summary on the group of a "no single
   way" stays when the way changes, because `is_decided` looks only at decisions.
3. **The Engine finder can leave places out.** When only the changed files are split, that row is set
   aside, and its places are named only in "1 more place follows B".
4. **A rescan can ask for a decision that a full inspection doesn't.** It keeps "no single way" where a
   full inspection says "mostly follows". This is the careful side.
5. **Notes that the AI review set aside in unchanged files are not carried on.** No problem is among
   them. "Rescan changes" says in its notes how many are missing and which inspection has them. An
   incremental run of the command line does not say it.
6. **Whether the agent said "only another way" is not saved with a row**, so a kept problem can be high
   where a full inspection says medium.
