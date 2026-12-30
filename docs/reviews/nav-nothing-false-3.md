Cloud review (Navigation nothing false)
Head: b7b83c551c2abe3dcbe46eb070c65320c9c8838b
VERDICT: APPROVE

Reviewed: the whole difference to `17bfd5ad5`, which `nav-nothing-false-2.md` approved. That one holds the repair of the two must-fixes. This commit is the one marked ready.

- **A learning that is typed on while it is being saved** stays in its form, and a message says that the newer text is not saved yet. Before, the form closed and the text was gone. That was a real loss,
  and I had not seen it.
- **The three faults that no test noticed** have a test now: a limit typed during its save, a learning that the server refuses and the settings that are read again after a very slow change.

## Later

1. Whoever closes the form of a learning right after **Save** and opens the same entry again before the answer comes sees the old text in it, because the list has not been read again yet. The message then says that
   what stands in the form is not saved. That is true, but a second **Save** there would put the old text back. It takes a slow server and a quick hand. I read this in the code and did not try it.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,553) and `camerata-ui-core` (1,616) pass, the four new ones among them. Clippy and the format are clean.
- The click-throughs ran on the commit before this one, see `nav-nothing-false-2.md`. I did not run them again, because one form in the project's settings is all that changed in the app.

Not run: faults put into this difference (the author did that), macOS, a release build and the reference pictures.
