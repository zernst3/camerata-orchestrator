Cloud review (Navigation learnings)
Head: 59199c86189d0335f714bb50652087eab4057be5
VERDICT: APPROVE

Reviewed: the whole difference to `1cf166856`, which `nav-nothing-false-4.md` approved.

- **A learning that is opened again during its save** shows what was sent and no longer the text of before, so a second **Save** can't put the old text back.
- **What was sent stands in for the list only as long as it has to.** Once the server has taken it and the list is read again, the list counts. After a refusal the entry opens with what the server has, and
  "Could not save the entry." says why.
- Two saves one after the other are kept apart, and the last one shows. An entry never gets the text of another one.
- The commit changes no other form and no setting.

## Later

1. Whoever presses **Save**, closes the form and is then refused finds the old text on opening it again. What they had written is gone, although the message says that it was not saved. It was so before. The refused text is known at that moment, so the
   entry could open with it. I read this in the code; the new test holds the present behaviour.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,555) and `camerata-ui-core` (1,616) pass, the new one among them. Clippy and the format are clean.

Not run: this form in the running app, faults put into this difference (the author saw the test fail without the change), macOS, a release build and the reference pictures.
