Cloud review (Navigation learnings)
Head: 2715b5e09a55aad639c932cfc0d06b79bc1302a4
VERDICT: APPROVE

Reviewed: the whole difference to `59199c861`, which `nav-learnings-1.md` approved.

- **A learning that is refused after its form was closed is not lost any more.** The entry opens with what was written and says "Not saved yet." Whoever closes it then has seen it, and from there on the list counts.
- **Two saves of one entry** can be answered in either order. An older text never comes back over a newer one, and a refused older one says nothing about the newer. I went through the four cases in the code, and the tests
  hold them.
- **Another entry** is not touched when a form is closed or refused.
- Opening an entry whose change is on its way or stored shows no "Not saved yet.", so the line is not false there either.

## Later

Nothing new.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,556) and `camerata-ui-core` (1,620) pass, the new ones among them. Clippy and the format are clean.

Not run: this form in the running app, faults put into this difference (the author saw the test fail without the change), macOS, a release build and the reference pictures.
