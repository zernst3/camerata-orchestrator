# Cloud review (faster export)

Head: d4a6452f380be25ee6e72e89af33223a5a5c3b8e

VERDICT: CHANGES

A second look, only at what is new since a7da30429 and at the join with the client package. The must-fix of
the first review is gone in the panel, the names of the exports hold and the joined gate is as strict as
the one before it. The case "a new inspection ends while the old export still runs" is right on the
screen but wrong in the saved record. That is one must-fix and it is small.

## Must-fix

### 1. The package of the old inspection is recorded on the new one

**Where:** `crates/server/src/lib.rs`, the end of `export_product` (line 5407). Whether the exported
inspection is the latest is decided when the export begins. When it ends, `set_package` writes the package
on whatever is the latest by then.

**Input:** a project with 150 findings, all decided and a client name.

1. Export the latest inspection, call it A. I did it with its id in the request, as the panel sends it, and
   without.
2. While the PDF is being made, save a new inspection of the project, B.
3. The export ends with 200 and the package of A.

**Result:** B has a delivered package, though nobody exported it. A has none. Without a new inspection
in between, A has it, as it should.

What this record is used for (read in the code, not run):

- `run_import.rs`, `reimport_rechecked`: an inspection with a package "stays frozen as it was released".
  A has none now, so the import of its rechecked run replaces the report the client's package was made
  from.
- The history of inspections answers `packaged` for the wrong one.

The two calls are older than this branch. It is a must-fix here because this branch makes the case an
ordinary one: until now the export ended when its panel went, now the panel says "You can leave this
screen. The export goes on".

**Proposed fix:** the handler already knows the id, from `state.inspections.named(..)` at its start. Keep it
and always call `set_package_of` with it. Test: `route_tests.rs` already saves a new inspection while an
export runs. The same with decided rows, then ask which of the two has the package.

## The questions

### 1. My must-fix, with my own inputs

Gone. I clicked through these with a stub server that knows two projects and names the inspection in each
refusal:

| Case | What the panel shows |
|---|---|
| Refused, a new inspection, its results opened | empty, the button is free |
| The same with the offer of the key value check | empty, no offer |
| Then the new one is exported and refused | only its own refusal, the old one is still under the old one |
| New results come to the same screen while the old export runs | no steps, the button is free |
| Then the new one is exported too, both run | the steps of the new one. The end of the old one changes nothing there |
| Two projects in one panel, both exported | each its own steps and its own refusal, also in the first moment after the change |
| Two presses at once | one export |

Two windows are two apps with a state each, so they meet only in the server: see question 2.

### 2. The routes

No export can be told or taken under the name of another. None can be stopped by name, as no
route stops one. I ran three exports at once, one of an earlier inspection and two of the latest:

| Question | Answer |
|---|---|
| Inspection one, the name of two's export (and the other way round) | names the inspection asked about, `running` is null |
| No inspection, the name of one's export, when two is the latest | two, null |
| Unknown name, or the same name in capitals | null |
| Empty or blank name | as without a name: the last begun export of that inspection |
| Unknown inspection with a name that runs | both null |
| A name of 60,000 letters | works, and one with another last letter is another name |
| The name given twice | 400 |

The package goes to the request that asked for it, so a name decides nothing but which steps are shown. A
long name is kept only while its export runs.

### 3. The join

The checks of the client package go through the fast way as strictly as before.

- **400 random packages, the gate before the join (065efdc1c) and this one: the same answers word for
  word in 397.** In the other three `json/inspection.json` held only `null`: the old gate panicked, this
  one refuses in plain words. I aimed at the new checks: another severity, decision text, unsure mark
  or kind of the same rows in one, two or all three files, a changed count, our own words in texts and in the
  paths of the client's files that excuse them, rows whose severity a rule would move. "Severity as
  reviewed" spoke in 23 packages, "client text style" in 156 and the counts in 227.
- **The kept readings gave what a gate with nothing kept gives**, in all 400.
- **A clean package of 600 findings has the same 26 files** from both, apart from times, the build's
  commit and the hashes of those files. It took 7 seconds instead of 26 (build without optimisation).
- **The merge itself:** I read every conflict in the gate. Nothing of either side is lost. A text is
  remembered as clean only when it is clean with no names of the client's at all, which is right.
- **Planted faults:** 18, one at a time. 15 are noticed, among them all four that nothing noticed last
  time. "Severity as reviewed" switched off is noticed by the recorded refusals only, which is enough.

These pass on this head: 239 tests of the gate and the progress, the 23 tests that drive the package through the routes
(`package_same_as_table_e2e`, `package_says_what_was_decided_e2e`) and 8 of the panel. I did not run the
whole server and ui suites.

## Later, not blocking

1. **Three faults that no test I ran notices.** The first two came with the client package:
   - `counts_check.rs`: the recount no longer looks at `needs_review` when it holds the claim that every
     unsure row is decided against the rows
   - `fix_heading.rs`, `pdf_problems`: the headline of a row is compared with its code marks
   - `text_style.rs`, `archive_problems`: the client's names are left out of what a kept answer is held
     against. An `inspection.json` changed between the passes could then be judged by the old names
2. **When the progress route does not answer**, the panel does not know the inspection and keeps what it
   hears under none. If the route is silent again after a new inspection, the old refusal stands there. It
   takes two silent answers of a server that does answer the export, so I would leave it.
3. **A press followed at once by leaving does nothing.** The button first asks for the words that sound
   like a certificate and that question still ends with the screen. No step and no "You can leave this
   screen" is shown by then, so nothing false is said. It was so before.
