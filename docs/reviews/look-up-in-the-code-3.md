Cloud review (Look up in the code, open points)
Head: 9f8470cc61fe8c8781eec2b6f9a16b15f8f33c30
VERDICT: APPROVE

Reviewed: the part of the difference to `b30db7399` that belongs to the look-up. The half-typed forms and the undo of an answer have their own file (`depends-on-a-check-6.md`).

The three points of the second review are repaired:

- **Code of another inspection:** a finding whose own inspection recorded no commit gets no code of another one beside it. The latest inspection with a commit still shows its code.
- **A file whose name cannot be read:** a hit there is no longer "nothing found". With other hits the list says that there are more, and alone it says that the name is there but cannot be shown.
- **"The first 1 lines"** is now "The first line; there are more."

## Later

Nothing new. What the second review left open (an address with a port, a place without its folder) is written down in the design.

## How I checked

- Read the difference and its three new tests.
- **The server tests** around the chat and the look-up pass, and so do all tests of `camerata-ui` and `camerata-ui-core`. Clippy is clean.
- **Two faults** put into the code, code of another inspection and the sentence for one line: both are noticed.

Not run: a real model, macOS and a release build.
