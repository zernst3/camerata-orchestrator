Cloud review (rescan and run joined)
Head: b094392ad4c856b0dbed11a8685efa6ed8696926
VERDICT: CHANGES

**The join is right, and both added conditions are right.** Both sides are kept in all three merges. The repairs for deleted files and for the unit work, and older records load. **Two small things are left.** With two servers in the inspection, a real difference can still go without a word. And a unit can read "not rechecked" although the rescan has settled its finding.

Read: `62a3b02b6..324fb0b4c`, the merges `908f6d03b`, `f807d5006` and `b094392ad`, and the commits `00404429a`, `525d8359a` and `8134b23d6`. The head is the author's merge of `324fb0b4c` into the join. A commit "Rescan and run joined: ready" wasn't there yet. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

### 1. A real difference goes when the rescan held the call against another server (`app_server/earlier.rs:180`, `has_settled`)

**Scenario.** An inspection has two repositories. `acme/app` is the app with a small server of its own. `acme/lib` is the main server. The app calls five addresses at the setting `API_URL`. All five fit the main server, and four of them fit the small one too. The code doesn't show which server the setting means, so the comparison works it out from the calls.

| | Server chosen | Result |
|---|---|---|
| Full inspection | `acme/lib`, it fits more calls | The app reads `due` from `GET /api/orders/late`, and `acme/lib` doesn't send it. One row |
| One commit adds a line to the file of the calls and one to the small server. **Rescan changes** | `acme/app`, because no file of `acme/lib` was read again | The small server does send `due`. **The row is gone** |
| Full inspection of the same commit | `acme/lib` | The row is back |

**Wrong.** Nobody changed anything about the problem, and the report no longer has it. The cover says that no finding was carried. "Rules checked" only says that the rule was not reviewed in every service.

**Cause.** `has_settled` asks whether the call was compared, and not with which server. The row names its server.

**Fix.** A call settles an earlier row only when it was held against the server that the row names. `pair.rs` knows the server of each call already (`whom_they_ask`), so a function beside `outside` can give it. The row has it in `compared_with`, or in its text when there is no closest address ("The server in acme/lib has no such address"). I ran it: the question stays, the cover counts 1, and the two tests with both files changed still pass.

**For the test:** the scenario above. The scripted agent needs calls at a setting for it, and names on both sides.

### 2. A unit reads "not rechecked" although the rescan settled its finding (`remediation.rs:1030`, `is_asked`)

**Scenario.** The file of the calls has two differences, `POST /api/orders/remind` and `PUT /api/orders/late`. A unit is made of the first one only. Its fix is committed, and **Rescan changes** runs. The question about the second call stays in the file, as it should.

| The fix | The report | The unit |
|---|---|---|
| The server gets the first address, and both files are read | No row for the first call: it was compared and fits | "not rechecked" |
| The first call is taken out | No row for the first call: it is gone | "not rechecked" |

**Wrong.** Both were looked at, and both are gone. Before `525d8359a` the unit said "gone" here. An app often has all its calls in one file, so a right fix stays "not rechecked" as long as any other question is open there.

**Cause.** The second half of `is_asked` takes every question of the same file that is about no other finding **of the unit**. It is meant for a line that was written anew. A question about a finding outside the unit fits it too.

**Fix.** Count a question on another line only when it can be about this finding: the line that the unit recorded holds the end of the address that the question names (`end_of_its_address` and `holds_whole` in `earlier.rs`), or it holds no address at all. I ran it: both cases read "gone", and the tests of `525d8359a` still pass.

**For the test:** the scripted review ends with a failed part, and then every missing finding reads "not rechecked" anyway. So the end to end test passes for one of its three cases, the line written anew, without the new code as well. The unit test in `remediation.rs` has no such part. Add a question there whose finding is not in the unit.

## Your questions

### A. The three commits on the rescan

- **A call that goes outside the app keeps the question: right.** When only the app's file is read, its own server under a public name looks like somebody else's. `outside` takes the same steps as the comparison, so the two can't disagree.
- **A difference that nobody confirmed keeps the question: right.** It has no row of its own, so the earlier one must stay.
- **Can a real difference still go without a word?** Yes, in one way that I could run: must-fix 1. A second way needs a mistake of the agent, see Later 1. I found no such way for a missing address or a wrong method: when another inspected server answers the call, a full inspection has no row either.
- **The count on the cover is right** in every case I ran: two questions kept (2), one of two settled (1), one of two gone with its call (1), the only one settled (0), and still missing with both files changed (1). It is counted after the rows are added, so it can't differ from the report.

### B. The join

- **The merges.** `908f6d03b` and `b094392ad` are, file for file, the automatic merges of their parents. `f807d5006` had five conflicts. In each one both sides are kept, and nothing outside the conflicts was changed. The feat branch only brought changes to the UI tests.
- **`files_gone`.** A rescan after a commit that only deletes files says the same straight through and finished with **Run what remains**, in the rows, the record, the sheet and the package. My earlier example now says "Observed in your code in the earlier inspection. 5 places depart." both times.
- **Run what remains, all eight cases.** Straight, base inspection gone, second stop, another rescan pressed in between and a full inspection in between all end as the rescan, with the unit's result. A new commit and an uncommitted change are refused with a clear message, and the next rescan works. A record from before the change ends as a full inspection, as decided.
- **Records and inspections from before still load.** Every saved field that the join adds has a default. I took the new keys out of a saved inspection (it had one), loaded it and ran a rescan: the same rows and the same sheet as with them. A run record without `rescan` loads too, and the author's test covers the baseline without `files_gone`.
- **The unit (`525d8359a`):** right for the finding that the question is about. See must-fix 2 for its neighbour.
- **`8134b23d6`:** the note says what the dialog says now.

## Later

1. **Two calls of one file with the same address, and the list lost one of them.** The other one fits, and it settles the row of the lost one. I ran it on the function alone. A full inspection with such a list would miss the difference too. It would be safer when one of the listed calls has to stand at the row's line.
2. **A name that is read in another file than the call.** The row stands where the name is read, and `has_settled` looks for the call in that file. So the question stays, also when all sides were read and compared. It only shows more. This is by reading, I didn't run it.

## How this was checked

- **My own cases:** the two servers with one and with both files changed, three stories for a unit beside another question, the eight cases of **Run what remains**, four for deleted files, and one inspection without the new keys. Must-fix 1 and 2 were run with and without a trial fix. With both fixes in, the 154 tests about the rescan of app and server, the comparison and the units pass.
- **Server tests at this head:** 1,939 about rescans, runs, app and server, conventions, named faults, fix texts, saved inspections, units and the release gate. 1,930 pass. The 9 others fail here on every branch, because they take away write permission and this container runs as root.
- **Not run:** the full server suite, the CLI tests and the UI tests. The author's full run covers them.
