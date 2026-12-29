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
| No single way | the places of all ways but A are gone | One row for A, as a full inspection says it |
| Any, every place known | every place is gone | No row about the way |
| Any | all places left do it one way | One row for that way, as a full inspection says it |
| Way A | Way A | One row for A with all places counted |
| Way A | Way B, or no single way, and A still has two thirds of all places | A stays. The places of B depart from A |
| Way A, and the rule is a pure decision | so much of B that A has less than two thirds | No single way, with the counts of both |
| Way A, and the rule has a correct answer of its own | so much of B that A has less than two thirds | The places are measured by the option the project chose, else by the rule's default |
| Nothing recorded | Way B | Way B, said of "the code read again" |
| Way A of "the code read again" | Way B | Put together like the rows above, and still said of "the code read again" |

Choices:

1. **A rescan never makes a new way the way of the repository.** It can only keep the earlier one or
   take it away. A full inspection decides. The one exception: all counted places do it one way. A
   place that nobody listed is no obstacle then, because it was counted for that way or is gone. A
   listed place has to show the way, and the row gives no number. A rule that is no pure decision has an answer of its own, so nobody has to choose
   when the earlier way is lost: the places are then measured by the option the project chose, else by
   the rule's default, with the same source as in a full inspection
   (`onboard/one_way/counts.rs`, `goes_by_its_own_answer`). The places in files that did not change get
   the rows they need for that (`onboard/one_way/departures.rs`): a place of another accepted way
   departs now, and one that follows the new measure loses its row.
2. **A place keeps its row under "no single way".** A full inspection has no such rows: it lists the
   counts only. A rescan keeps them, because the reviewer may have decided on them and because it
   shows more. They are not marked as departures, since there is nothing to depart from.
3. **No "consistently" or "zero violations" beside a row of the same rule.** As in a full inspection,
   the row about the way goes when a place shows the rule. The rows of the places name the way. A
   problem that stands under another rule and breaks this one counts too.
4. **A standard that is the rule's default or the project's own choice stays while more than one way is
   in use.** When one accepted way is left, that is the way, also when the wrong places were mended
   over several rescans. When a mix of accepted ways is left, the row says "no single way", as in a
   full inspection. It says that most of the code followed a way before only when that was so.
5. **Counts of an older rescan are not used.** They count the changed files only
   (`IncrementalCarry.conventions_carried` is false). The rows are then the only source.
6. **A count that can be too high is given as the earlier inspection's.** The record lists at most ten
   places of a way. When any file of the repository changed, was added or is gone, a place beyond
   those ten may be among them, and nobody can tell. "Is gone" means a file of a kind that an
   inspection reads: no place was counted in an image. The rows then say "Most of the code followed A in
   the earlier inspection" and "3 more places followed B in the earlier inspection. This rescan did
   not look for them.", with no "n of m". When the listed places of A are two thirds of them and all
   counted places of the other ways together, what most of the code does is known without the
   others, so the rows say "Most of the code follows A". Taking off every place that is not listed would call many
   repositories split. The record keeps the mark (`RuleConvention.counted_earlier`), so a standard the
   reviewer sets later and a saved report that is loaded say the same. The same holds for an
   inspection that recorded no places.
7. **What rescans of an older inspection learn stays what they know of the files they read**
   (`RuleConvention.read_again_only`), however many rescans follow.
8. **The counts in a row about no single way stay as they are**, since a decision hangs on them.

9. **A row that says a check had no file to look at is no place.** It neither departs from the way
   nor speaks against it.

### Ways that are always wrong, and rules that only note

A full inspection reports a way that a rule calls always wrong in one of two forms: one row for the
whole app when the app takes that way, and else a row for each place. A rescan can change which of the
two it is (`onboard/one_way/wrong_ways.rs`):

- **The one row stands at one place.** When that file is mended or deleted and the app still takes the
  wrong way, the row goes to another of its places, with the counts of today.
- **The app does not take the wrong way any more.** Each place that is left gets its own row, at the
  highest severity that the rule's text names, and waits for a person.
- **Only the files read again take the wrong way.** Nothing is said of the whole app. Each of their
  places gets its own row.
- **The app row and rows for its places never stand together.** When a file is mended in part, its own
  review makes a row for the wrong place that is left. That row goes, also one that an earlier rescan
  kept, because the row for the whole app tells of it.
- **No place is left.** The row for the whole app goes, also when it names no file and also when the
  files read again have no place of the rule.
- **Places that nobody listed are told for both halves.** The kept files and the files read again can each
  have a row "10 more places" without a file. One doesn't stand for the other, and the second says
  where its places are.
- **A place in a test file is low** and marked as a test, as in a full inspection. Every row that a
  rescan makes for a place goes through the same two severity steps. The row for the whole app does
  not, since a full inspection adds it after them.
- **An earlier inspection from before such places had rows of their own** gets them with the first
  rescan. A row that was a difference in style is a fault then.
- **A problem of the reviewer takes the place of the row for the whole app** only when it is about that
  way, and only when it would stand under the rule by itself. The reviewer can say that a rule's text
  names the very fault, and that statement can move a problem to the rule. Such a problem speaks for its
  own places. A full inspection and a rescan ask one function (`conventions::row_for_the_app`), and the
  problem carries a note with the rule that it would stand under without the statement. In an inspection
  saved before the note existed, nobody can tell. **There the row for the whole app stays beside every
  problem that is cited to several rules** (choice made: a row too many is better than a problem too few).
  The next full inspection writes the note.

A rule that only notes the way (`note_only`) keeps the words of such a rule. Nothing departs under it.
A listed place that could not be checked is a question of its own and is not counted as checked.

### The way chosen, on the sheet "Rules checked"

The sheet gives the way chosen for each rule with the place that shows it
(`ScanReport.recommendations`). The review of the changed files says it of those files only, so a
rescan makes it from the joined counts, with the sentence of a full inspection
(`onboard/one_way/chosen.rs`).

- The place stays while every file that it names is as it was: the evidence is text of the review, so
  it can name a second file, give no line or put the path in backticks
  (`onboard/one_way/named_files.rs`). Else another listed place of the way is given. A word that looks
  like a file and is none ("v2.config") counts as a file that is gone: then the way stands without
  that text, and no text about code that is not there is given to a client. A text that names no file
  stays.
- A way the code does not follow any more is not given, and "no single way" is.
- What a person chose stays. Its place goes with its files like any other.
- An inspection that recorded no places: what it said stays as "In the earlier inspection: ...",
  without its numbers and without a place whose file changed.
- Evidence in the files read again that the rule is not met is never replaced, because a problem is
  made of it.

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

- "Checked 17 of 19 files" counts all files of the repository, since the rule was checked in the files
  that did not change too. Of a rule that the earlier inspection did not check, only the changed files
  are counted, and the sheet says "files changed since the earlier inspection". The same holds while
  nobody recorded what came of the rule in the other files, however many rescans follow.

## A rescan that has no file to read

A commit without a change, a new image or a deleted file leaves the AI review nothing to read. No
model is asked, and the review of every file is carried on
(`ScanReport::ai_review_ran_or_had_no_file_to_read`). The package does not say then that the AI
review did not run, and the next rescan reads the changes alone. A run whose AI review was off,
blocked or failed carries nothing on, so it still says so. So does a run that read one of several
repositories in full without asking a model.

## A difference between the app and its server

Such a row is about two places, and a rescan reads only the changed files, so it can't compare all calls
with all addresses. The row used to stay when the server had been repaired, and it went when another line
of the call's file had changed.

Now each earlier row of this comparison becomes a question in every rescan (`app_server/earlier.rs`). Its
title says "may", and its text says that an earlier inspection found it, that these two places were not
compared again and that somebody has to check it or run a full inspection. The severity stays, and so
does the row when a further rescan comes.

- **The file of the call changed or is gone.** The rescan looks for the call in every file that changed
  (`app_server/earlier/place.rs`), because code is often split into another file while the old one stays.
  - **Its lists go first.** The question stands at the call with the same method and address: in its own file,
    else in another one.
  - **Then the line that the row quotes**, in its own file, else in another changed one. A line like
    `api.post(` is in many files, so elsewhere it counts only when a call there can be the one.
  - **Then a line with the last word of the address** (`/remind`). A line where the list has another call is
    not taken, unless somebody may have corrected the method or a word of the address there: nobody compared
    that with the server, so the question stays.
  - **It goes only when all of this finds nothing**, the lists of all changed files are whole and none of
    their calls can be the one. A call whose address could not be read can be. So can one whose address ends
    the same, because one list writes it with what stands in front of it and the next one without. In any
    other case the question stays with its old line, and the check of the quotes says that the line isn't
    there any more.
- **One problem with several places** has a row for each, all in the same words. Each row goes to a place of
  its own as long as there is one, and the rows whose place is known best choose first. When the lists show
  every call that a row can be about and other rows have them all, its call is gone. When a changed file has a
  call whose address isn't shown, or a list isn't whole, the question stays with its old line (choice made:
  rather one too many).
- **A row that stands where a name is read** (`show(order.due)`) is looked for by its line and then by that
  name, in its own file and then in the other changed files of the app. `order["due"]`,
  `const { due } = order` and `({ due }) =>` read it too, also with a type behind the braces, in a list as
  `const [{ due }] = orders` and behind a comment (`app_server/earlier/reads.rs`). A bare `due` can be
  about anything, so it comes last. The text of the row says that its call stands at another place, so an
  address on the line says nothing. The lists don't hold such lines. The row goes when no changed file has
  the name. A common name (`total`) can keep a question that is settled (choice made: rather one too many).
- **A row about several calls** stands at the first one. When that one is gone, it goes on to another.
- **The inspection leaves the file out now**, as one that became too large. The file is still there, so the
  question stays as it is.
- **The rescan compared the call itself.** One commit often mends both sides, and the rescan reads both files.
  When its list of the file has the call with the same method and address and the comparison left nothing
  open there, nobody is asked. Either the two places fit now, or the difference has a row of its own. Open
  is a call that was not compared or not in all its names, and one with a difference that nobody
  confirmed. **A call to an address outside the app is open too** (choice made: the question stays). When the
  app calls its own server by its public name and only the app's file was read, the comparison takes that
  server for somebody else's. **The call must have been held against the server that the row names.** When
  the address of the server is a setting, the calls show which server it is, and with fewer files read they
  can show another one. When the server can't be told, the question stays.
- **Another call with the same address settles nothing.** The call of the row can have gone to another file
  or be written anew, so that its names or its address aren't shown. A second call with the address that fits
  says nothing of it. So a row is settled only in one of two cases (`app_server/earlier/place.rs`, `Own`):
  - Its call still stands in its file on the line that the row quotes, and that line shows the address. When
    several rows of the file quoted that line, word for word, and fewer such lines are left, it counts for none
    of them.
  - Every call in the lists with the method and the address was compared, in the other files too, no call has
    an address that isn't shown and can be this one, and the lists of all changed files are whole.

  In any other case the question stays where the search put it (choice made: rather one too many). The lists
  have to be whole also when a call with the address is still in the file, because that one can be the second
  call, and the call of the row can be in the part that nobody listed.

  A row that stands where a name is read has its call in another file, which its text names. When that file did
  not change, the lists don't have the call, so the calls that they do have settle nothing.
- **A place can be a guess, and then it stays one.** The question can stand at another call than its own, and
  it quotes that line from then on. The next rescan would take that call for its own. Its lists also hold only
  the files that changed since, so the call that nobody could compare isn't in them. So every question has a
  note with it, `earlier-place`, which says `known` or `guess` (`earlier.rs`, `PLACE_CAPTURE`). Known is the
  place of a row only when one of these holds:
  - Its call still stands in its file on the line that the row quotes, and that line shows the address (the
    first of the two cases above).
  - The row stands in its own file on the line that it quotes. For a row at its call that line has to show the
    address, because two calls can begin with the same `await api.post(`. A quoted line in another file is no
    proof, for the same reason. When several rows quoted the line and fewer such lines are left, it is no proof
    either.
  - The lists of all changed files are whole, they have exactly one call with the method and the address, and no
    call whose address isn't shown can be this one. **This doesn't say that the call was compared.** It says only
    where it stands.
  - The file was not read this time, so nobody looked.

  For a row that stands where a name is read, its call must also still be in the file that the text names: that
  file did not change, or it has the only call with the address.

  In any other case it is a guess. No later rescan makes it known, settles it or drops it, also when the
  changed files hold no such call any more. **Only a full inspection settles it** (choice made: rather one too
  many). When two questions become one, or the rescan finds a difference of its own at that place, the row that
  is left takes the note over. The note is in no client file and changes no count.
- **An inspection that was saved before the note existed** still reads. A row of a full inspection is no
  question yet, and its place is known. A question that an earlier rescan made has no note, and nobody can say
  where its call went. It counts as a guess and stays until the next full inspection.
- **The rescan found the same difference itself.** Then its own row says it, and nobody is asked. It is the
  same only when the row stands at the place of the question **and says the same**. Two calls of one address can
  each read a name that the server doesn't send. Both have one title, and the question about the first can land
  on the line of the second. What is compared is the whole explanation, without the line numbers in it and
  without the links to other rows ("See also ..."), because those change without the difference
  (`earlier.rs`, `say_the_same`).
- **A question that went to another line has a key of its own** (`earlier-line`, `Finding::key_parts`). What a
  person decided of a row hangs on its file, its rule and its line of code. Without this, a question that lands
  on the line of a settled finding would take over that finding's "False positive" and be hidden. A question
  that stays where it was keeps its key, and so its decision.
- **Every file was read again.** Then the comparison has seen all the code, and no earlier row is needed.

The cover counts the questions that are in the report as findings carried on, and none that was dropped.

This holds also when neither side of the row changed: the row is a question then too, because the change can
be in a file that puts a prefix in front of the address. A full inspection says nothing new of all this.

**A unit that was made from such a row** says "not rechecked" while the report asks about it. The question can
stand on another line or in another file than the unit recorded, and even at the line of another finding. It
holds the words of the row that it comes from. So the unit finds its own row in the inspection it was made from
and compares the words (`earlier::asks_about`), not the lines. One problem with several places has a row for
each in the same words, and there the file decides. When the file has more places with these words than that
inspection had rows there, one of them came from another file, and then nobody can say which. When that inspection is not saved any more, or doesn't know
the question, any question in the file keeps the unit's finding open (`remediation::retest_verdict`).

The rescan can also find the difference itself on a line that was written anew. A row with the same words, which
no other place of the earlier inspection accounts for, says "still open", and "moved" when it is in another file.
When there is none in the same words, a row about what is left of the difference says so too: the same call, the
same server and at least one of the names (`earlier::can_be_left_of`). One commit can mend one name of two, or take
the server's address to another file, and then the rescan finds the rest in other words. A method that only one of
the two rows knows says nothing, so an address that is still missing is known without it. It says nothing for
another call either: a row counts as the place of another call only when both say the same about the method. Such a row can have the
words of another earlier finding that was mended in the same commit. Only the place tells them apart, and when it
doesn't, the unit says "still open" (choice made: rather one too many). Two findings can stand on one line of code.
A unit about that line is about both.
When that row took in a question whose place is a guess, nobody knows which place it stands for, and the unit says
"not rechecked".

### What counts as "the same"

Every place where a rescan takes two things for one, looked through for this section. "Enough" means that no
problem goes without a word.

| Where | What is compared | Why that is enough |
|---|---|---|
| A question and a row that the rescan found (`is_found_again`) | repository, file, line, title and explanation | **Repaired.** It was the place and the title |
| A question and the lists (`has_settled`, `Own`) | method, address, server, and the line in its file or every call that can be it | **Repaired** for a name that is read elsewhere and for a line that several rows quoted |
| The place of a row, known or a guess (`is_known`) | see the list above | **Repaired** for a line without the address and for a line in another file |
| A question and its earlier row, for a unit (`asks_about`) | repository and explanation, then the number of places in the file | A second place with the same words is counted |
| A unit and a row found on another line (`found_anew`) | the same words, else the same call, server, kind and one of the names, and the places that the earlier inspection had | **Repaired.** The unit said "gone". It asks every earlier row of the line. What can still say "gone" is in point 15 |
| A unit and a row in general (`retest_verdict`) | rule and line of code | Errs towards "still open". For a line written anew see point 15 |
| A decision and a row (`key_parts`, `site_keys_of`) | repository, file, rule, line of code, and which of several | **Repaired** for a question that moved. For all rules see point 18 |
| A decision, an edit or an engine check of an earlier run and a row of this one (`repeatability.rs`, `is_same_site`) | repository, file, rule and at most five lines between them | A decision or an edit is only shown as waiting. An engine check that said "No" holds a row back for longer |
| Two questions that became one (`leave_one_of_each`) | file, line and the whole text | Nothing differs that a person could read |
| Two rows that ask for one place (`Taken`) | place and explanation | It only sends the second row to another place |
| Rows of the two comparisons (`is_one_problem`) | kind of problem, repositories, method, address, names, place at the server | Another name is another problem |
| Doubled rows (`collapse_identical`) | title too | Two titles stay two rows. The rows of this comparison are added later |
| Rows of a check and of the reviewer (`joined.rs`) | key and line, in one run | Nothing earlier is involved |
| Files that did not change (`scan_cache`) | path and whole content | The same file |
| Rows about the repository (`same_about_the_repo`) | file, rule, line of code and text | The whole row |
| Ways of a rule (`one_way`) | rule, way, file and line | The row for the app counts every place |

## Two groups with one name

Moving a place to a group by a name that another group of the rule prints puts it into that group
(`report_export/overlay/splits.rs`). A name whose own group already has a live decision keeps that
group, so no decision moves.

## What stays open

1. **Whether the agent said "only another way" is not saved with a row**, so a kept problem can be high
   where a full inspection says medium. **This comes before the first rescan of an older inspection
   for a client**: such an inspection cannot be told apart, and the client would read the higher
   severity.
2. **A text the owner edited can become out of date.** An edited summary on the group of a "no single
   way" stays when the way changes, because `is_decided` looks only at decisions.
3. **The Engine finder can leave places out.** When only the changed files are split, that row is set
   aside, and its places are named only in "1 more place follows B".
4. **A rescan can ask for a decision that a full inspection doesn't.** It keeps "no single way" where a
   full inspection says "mostly follows". This is the careful side. It concerns pure decisions, and the
   row about a mix of accepted ways, which stays beside a wrong place.
5. **Notes that the AI review set aside in unchanged files are not carried on.** No problem is among
   them. "Rescan changes" says in its notes how many are missing and which inspection has them. After
   a second rescan it says only that the last full inspection may have them. An incremental run of the
   command line does not say it.
6. **A way chosen by a person stays on the sheet while the rows are judged by another.** When somebody
   chose B for a rule and most of the code follows A, the sheet "Rules checked" says that B was applied,
   and a row says of a place with B that "most of the code follows A". A full inspection can do that
   too. A rescan keeps it, because both are what the earlier inspection said. To settle it, somebody has
   to decide which of the two the rows are judged by.
7. **What a rescan still says differently.** A test makes up 600 repositories with up to four rescans
   each and compares every one with a full inspection of the same code
   (`onboard/one_way/compared_tests.rs`). Every place that is always wrong is told once, and where both
   measure by the same way no problem is missing. These differences are known:
   - A question about a place that could not be checked can stay after a full inspection would have
     dropped it.
   - A rescan can list places that a full inspection only counts, because it knows more than ten.
   - When another way has two thirds now, a full inspection measures by it, and a rescan by the
     project's option or the default (choice 1).
   - The few rules without a default keep the earlier way while any place follows it.
8. **The row for the whole app moves to another place of its way when its file is mended**, and a
   decision on the row hangs on its place, so the decision does not move along.
9. **A problem of the reviewer can hide one place beyond the ten that are listed.** It is counted as the
   place that nobody listed, although it can be another one. A full inspection does that too.
10. **One row can say high where the places say medium.** When a wrong way reaches two thirds only after
    a rescan, its places keep their rows, at the highest severity that the rule's text names. A full
    inspection writes one row for the app, which starts at high. No place is missing, and the rows wait
    for a person.
11. **Whether a rescan should measure by another way that has two thirds now** is for the owner to
    decide. It could where every place is known and the rule is no pure decision. Until then such an app
    gets a low row for each place of the way that most of its code follows.
12. **A rule without a default can keep a wrong way as the way of the app** while places that nobody
    listed may still follow it, also when the last one is gone. The row then says "in the earlier
    inspection". This concerns three rules.
13. **The engine's low row beside a problem of the reviewer can name a way by guess.** When the reviewer
    listed the line under no way, the row takes the only other way in use. A rescan knows the ways of the
    files read again only, so it can say "This place uses ..." where a full inspection says "This place
    does not follow ...". The problem itself is right.
14. **A way whose only place could not be checked has no row** after a rescan. The sheet "Rules checked"
    names it.
15. **A rescan settles a difference between the app and its server only when it read both files.** Else it
    asks. Saving the lists of both sides with the inspection, and letting them stand in for the unchanged
    files, would settle all: the rows could then be made anew in every rescan. Until then:
    - A question can stay until the next full inspection, also when the server has been repaired.
    - "Compared with" names the server's line of the earlier inspection, which can have moved.
    - The comparison with the database still carries its rows as they are.
    - When the app's address was corrected and its last word stayed, as from `/api/order/remind` to
      `/api/orders/remind`, the question stays at the line and names the old address. The lists of the
      rescan could settle it, when no call of the file has the old address any more and the file gave a
      whole list.
    - The question also stays when the server has the address now and the names of the call could not all be
      compared.
    - When a file calls one address twice and the list lost one of the two calls without a word, the other
      one can settle the row of the lost one when it fits. A full inspection with such a list misses the
      difference too.
    - When a file has the quoted line twice, word for word, only one of the two calls had a row, and that one
      goes to another file, the line that is left counts as its own and can settle it. Two functions can both have
      `await api.post("/api/orders", {`, for example. It takes three changes in one commit: the call moves, its
      names aren't shown there, and the server's file is touched. The earlier inspection doesn't save how many
      such lines the file had.
    - One question more when the address is on a line of its own. The quoted `api.post(` doesn't show the
      address, so every call with the address counts. When the server is mended and another changed file has a
      call with an address that isn't shown, the question stays.
    - One question more when the call was written anew, another call has the address and the server is mended in
      a later commit. The place is a guess then, so the question stays until the next full inspection. The
      same holds when the call moved word for word to another file, because a second call can begin with the
      same line.
    - A question can stand at a call that doesn't have the problem. When the call went to a new file and
      another changed file has a call with the same address, the file name decides, also when the line in the
      new file still reads the name. A call that reads the names of the row should come first.
    - A unit can say "gone" when its call takes the place of another one. The call goes into a file whose own
      call with the same problem is taken out in the same commit, and it is written anew on the way. The
      number of places there is the same as before. The report still asks about the call, and the unit of the
      other row says "not rechecked".
    - A unit can say "gone" when its line was written anew and the problem is still there. The report has the
      row. For any other rule the unit compares the rule and the line of code. For this comparison it also
      knows the row by its words, or by the call, the server and one of the names. It doesn't when the method or
      the address of the call changed too, or when the difference is of another kind now: the server has the
      address since, and lacks a name, for example.
    - A unit can say "still open" after a real repair, when another call has the same fault or a part of it.
      Nobody can tell that from a call that moved. It takes one of these: the file of the other call gets
      another name in the same commit, the other call stands in the same file and its line is written anew in
      the same commit, or a later commit brings a new call with the fault.
    - A unit can also say "still open" after a real repair when two calls of one address share a part of the
      fault, the one with the fault stays in its file, and the code shows its method in only one of the two
      inspections.
    - A unit can say "still open, moved" and name a call that nobody touched. The unit is about `due`, a call in
      another file reads `due` and `total`, and one commit mends the first call in full and gives `total` to the
      second one. That one has the words of the first now. The line shows that it stood there before, but a
      call that moved can be written like it, and then the unit would say "gone" while the fault is there
      (choice made: it stays with "still open").
    - A row about several calls stays when all of them go in one commit. It then stands at the old line of
      the next call. Looking for each of the calls in the lists would settle it.
    - When a name is read in another file than the one with the call, the row stands where the name is read.
      The rescan looks for the call in that file, so the question stays, also when all sides were read and
      compared. It only shows more.
16. **A confirmed row stays confirmed when it becomes a question.** The export does not ask about it again,
    although the title says "may" now. A note on the row that it was decided before it became a question
    would help.
17. **A title that a person wrote stays on the question.** "Reminders never go out" then stands over a text
    that says nobody has compared the two places again.
18. **A decision can go to another place with the same line of code.** When a file has the same line twice
    under one rule and the first one goes, the second one is the first now and takes its decision over. That
    holds for every rule and for full inspections too. It happens with two findings on one line too. Two questions
    in the same words can as well: when the one with the decision is gone and the other one goes to the same
    line of code later, it has the same key. That takes several commits. To settle it, a decision would have to
    be saved with more than its file, rule and line of code. That changes how decisions are saved, also those that
    exist, so it is for the owner to decide.
19. **A decision on a question that moved has to be made again** when a rescan or a full inspection finds the
    difference itself. That row has the usual key, made of its line of code, and the question had one with its
    words in it. The earlier decision is shown as waiting when the row is at most five lines away, and not at all
    when more lines came in above. No row is hidden by that. With one key for both, a question could hide behind
    the decision on another finding.
