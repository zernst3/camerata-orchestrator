# Cloud review (prove rule places)

Head: 0e57b12c4e4826e252325b251a9ab96f5d778610

VERDICT: APPROVE

Can a test now pass that should fail? With the 471 cases of today I found no way. The change is
06ad21411..737f1d170, and of the join I read only the places its text names. No must-fix. No model ran.

## The four questions

**1. A real false alarm taken for a further place.** Not on the correct sample: every row of the rule in
`right` stays wrong, also with the number of the problem that was found. In `fault` a row is excused only
when it belongs to a problem that also stands on the planted place. The finder's part and number decide.
Another number or another part under the same headline stays wrong, and so does the look-alike.
The program's own notes on a chosen way carry no number and no headline, so none is excused as a further
place. They stop counting for another reason: the joined tool faults no longer write such a note where
nobody chose the way.

**2. A planted fault that was not found.** A fault found only elsewhere stays missed, and one that is
reported on its place only under another rule does too. In no case does a planted place, 3 lines of slack
included, touch a look-alike in the same file. The three wider keys cover the call around the fault and
nothing of the look-alike.

**3. Severity and held rows.** The severity comes only from a row on the planted place. Tried:

| On the planted place | Further place | Accepted | Result |
| --- | --- | --- | --- |
| low | medium | medium | rated too low |
| medium | critical | medium | passed, at medium |
| held | open | any | found, but held |
| held medium and open low | none | medium | rated too low |

**4. The key file.** It has no list of further places: the finder's numbers decide, not the key. The list
that exists is `places`. An empty one, a missing one, an empty marker, a span of 0, a misspelled field and
an invented field `also_at` are each refused with the reason. The first reads "case a: has no place".
A marker on no line or on several, and a span past the end of the file, are refused in the code (read).

## The third question to the rule fit judge

It can turn "not judged" into "no listed rule fits", but only when the judge names the same unlisted rule
twice in a row. A rule it proposes is still checked against its full text before anything is filed.

## The join

- `conventions.rs`: a place also listed under the followed way has no row, one that is always wrong keeps
  its own. Both sides are there and both are tested.
- `xlsx_export.rs`: the number comes from the report and is said for both standards that nobody chose.
- `accepted_ways.rs`: the tests of both sides are there and pass.
- The open point in the join's text (a place under two accepted ways is counted as done another way) is a
  small matter of wording. The place does use the other way too. It hides no problem.

## Faults planted on purpose

23 in all, 19 noticed. Without a fault, the 48 tests of `prove_rule`, the 105 of `rule_fit` and 345 around
conventions and the workbook pass. I did not run the other tests and did not build the screens.

| Planted | Noticed |
| --- | --- |
| The headline decides although both rows have a number | yes |
| The part of the inspection is ignored | yes |
| The look-alike is excused | yes |
| The correct sample is excused | yes |
| Every row elsewhere is excused | yes |
| Two rows without a headline count as one problem | **no** |
| The headline never decides | yes |
| The severity may come from a further place | yes |
| A held row counts like an open one | yes |
| A problem reported on the place under another rule excuses rows, too | **no** |
| No third question | yes |
| The number of the question is missing | yes, the tests never end |
| A reply with only double answers is thrown away | yes |
| The unlisted rule of the second reply is forgotten | **no** |
| A fourth question | yes |
| Any two unlisted rules count as the same | yes |
| A place under two ways keeps its row | yes |
| An always wrong place loses its row | yes |
| The most common way counts as chosen | yes |
| A row about another way covers an always wrong place | yes |
| The workbook does not name the other places for the most common way | **no** |
| The workbook names no other places at all | yes |
| A place that could not be checked counts as done another way | yes |

## Remarks, none of them blocks

1. **The number does not say which repository.** The step between the parts is called "joints" in every
   repository. So problem 1 of one repository and problem 1 of another would be one problem. I gave the
   judge two such rows in the case with an app and its server: "passed", and the row in the other
   repository was excused. Today it cannot happen, since that step runs only in a repository of several
   parts and the samples are far too small for that. Before a larger sample with two repositories comes,
   compare the repository too for that step.
2. **Two small tests** would hold what is right today: two rows with no headline and no number stay two
   problems, and a problem that stands on the place only under another rule excuses nothing. The first
   matters most, because the program's own notes look like that.
3. **The further places are the finder's word.** If it lists a correct line of `fault` as a further place
   of the found problem, the test passes and the line stands under "also at". That follows from what the
   change is for. When reading a run, look at these lines the first time they appear.
4. The key of the case with the missing parameter now also takes the line that injects `HttpClient`. A
   finding there may be about the other request of the page, which is the look-alike. The same line stands
   in the correct sample and the severity has to be medium, so this rarely gets through.
