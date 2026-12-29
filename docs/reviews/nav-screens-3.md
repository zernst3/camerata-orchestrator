# Navigation screens, groups B and C: review 3

Head: 484112229fbeceb735d4300364a20f0e62367bf1

VERDICT: APPROVE

This is the verdict for group C and, with ad9348af7, for group B: that commit is part of this head. All
five must-fixes of `nav-screens-2.md` are repaired, and I found no new one.

## Must fix

None. What became of the five:

1. **The summary for the client** stays with the inspection it was written for. The next one starts
   without it, also after **Set up a new inspection**. **Project title** and **Prepared by** stay for the
   project on purpose; the user guide and the design note say so.
2. **A reason typed over the code** is stored once, on its row, with Enter and with **Commit**, and the
   prompt closes. The state and the reason are both copied before the decision is stored. My proposal in
   review 1 copied only the state. That would not have been enough: I tried it, and both new tests fail.
3. **A setting that is not saved** says "Not saved yet." beside its **Save**, also after another screen.
   The line goes with the save or when the old value is typed back. No form shows it without a reason, not
   even after saving each form of Settings unchanged.
4. **"Set up a new inspection"** on the results is held while only the draft has a decision, and says
   why. It stays held after a trip and when the first press came before the decision. After a restart it
   opens as soon as the server has the decision, and the decision is still there after the new set up.
5. **The guided inspection and the messages** name the menu. No step speaks of a tab any more.

Smaller points of review 2 are repaired too: what is typed while a rule or a ruleset is being saved
stays, and `TECHNICAL.md` is right about the arrow keys.

## Later

- **Complete onboarding** also throws the draft away and does not wait for a decision the server has
  refused. It is lost only when the app is closed before the server takes it. The base does the same, the
  button promises nothing about decisions, and the design note names the case. The hold of
  number 4 would fit there as well.
- "Not saved yet." and the reason beside the held button are dark red on a nearly black page, about 2.8 to
  1. That is hard to read for some people; 4.5 to 1 is the usual minimum. The older save error has the
  same colour. In Limits the line is also far below the first fields.
- From reading: a person who leaves Settings between **Save** and the answer can find "Not saved yet." on a
  value that was saved. Saving again puts it right.
- From reading: the summary for the client is dropped, not kept with its inspection, when the server
  never told the app which inspection was the latest.
- The gallery has no picture state for a paused or failed chip (#1514) and none for the projects list with
  and without a match (#1252).

## How I checked

Everything ran on Linux in debug builds, with a real browser against the running app.

- I read the four commits since 9474a2408 line by line, with their tests and documents.
- **My own click-throughs:** 31 cases on this head, all pass. They include all that failed before, a real
  restart of the app for number 4, a second inspection seen from another screen, stopped and running
  inspections, forms across two projects, quick presses of Esc and a folder that is gone. In one new
  case I had looked for the brief on the wrong screen; corrected, it passes.
- **30,000 findings in many groups:** Esc and back, and leaving while the table is still being read. Both pass.
- **The author's tests:** `camerata-ui` (2,497 and the smaller binaries) and `camerata-ui-core` pass, so do the
  linter with warnings as errors, the format check and the guard scripts. The click-throughs for these
  repairs pass here: the reason over the code with Enter and with **Commit**, the new set up that waits,
  the limit that was not saved, and two of the client delivery.
- **Do the new tests fail without the repairs?** I broke each repair again, in four rounds.
  Eleven new component tests fail: four for the summary and the viewer, three for the new set up, and four
  for the line, the trimmed values and the import field. My breaks did not touch what a twelfth holds
  (an export that meets a newer inspection).
- **Nothing else changed:** no rule file, AI prompt, severity, default, client package template, start
  panel or picture.

## Not run

- **The rest of the author's click-throughs on this head.** They are running now. On ad9348af7 the 69 that had
  finished passed, and on 60574396e all of them did.
- **The rest of my slow machine round** (page slowed six times). Four cases are through and pass. I push
  a note if one of these two finds something.
- The picture comparison (the pictures are taken on macOS) and the desktop window itself.
