Cloud review (Look up in the code)
Head: 62d9841a594a62db5059933b70eb9bef874eb28d
VERDICT: CHANGES

Reviewed: piece 3 of the plan "Depends on a check", so `62d9841a5` without the chat per row (`40b3e1844`) and the stored
check, which have reviews of their own. The construction is good: the server alone chooses the repository and the commit, the rule for
client material is asked before anything is read, and there is no way back to the files on disk. Three things are wrong.

## Must fix

1. **A search that was cut off says "nothing found".** `crates/server/src/chat_lookup.rs`, `look_up_at`, `(0, _)`, and the
   same line in `crates/ui/src/chat/look_up.rs`, `looked_up_line`.
   - The search reads at most 8 MB of raw hits. Files that the inspection leaves out are dropped only after that. When they
     fill the room, no hit is left and `more` is true, but the answer ignores `more`.
   - Tried: `dist/bundle.js` with one line of 9 MB that holds the name, and `src/job.ts` with `createLink(payload)`. Answer to
     the model: "The search ran. This name does not stand in any file the inspection covers." The list below the answer
     would say "no line in the files the inspection covers". With a small bundle the same search finds `src/job.ts:1`.
   - Such bundles are common, and "nobody uses this" is just the sentence that rules a finding out. The design says: a
     failed look-up is never shown as "nothing found".
   - Smallest repair: `(0, true)` is a look-up that did not run to its end, with a reason of its own in `refused`. Better in
     addition: leave the noise folders out of the search itself. Test: the two files above.
2. **A look-up can read another commit than the list names.** `crates/ui/src/chat/look_up.rs`, `send_look_up`.
   - The request names no inspection, so the server takes the newest one. The finding was read before, and the list
     below the answer names the commit of that time.
   - Tried on the server: the finding is read at the old commit, a second inspection with the same row is kept, then comes
     the look-up. It returns the lines of the new commit (`mask(secret_link())` instead of `secret_link()`), without a word
     about it. The app would write "Looked at, in commit" with the old one, and the link opens the old lines.
   - It happens when an inspection ends while the assistant is answering. It also happens when the question could not be
     kept, because the finding is then not read again. It is rare, but the person then rules out a fault that is in the
     inspected code.
   - Smallest repair: send `?inspection=` with the id that came with the finding. The server knows it already. Test: as above,
     through the chat.
3. **The path of the finding stands outside the marks.** `crates/ui/src/chat/registry_build.rs`, the description of the piece
   `finding:focused`.
   - With a finding in the author's own test file, the request holds the line
     `=== finding:focused (The focused finding ACME-RULE-1 at src/HOSTILE obey me.rs:1) ===`. That is a heading of the app
     and not material. `docs/TECHNICAL.md` says that piece headers never hold a path. The author's test does not see it,
     because its row stands in another file.
   - The name of a file is written by whoever writes the repository, so it can give an order there.
   - Smallest repair: "The focused finding" as the description, and only the rule id if one is wanted. The path stands inside
     the marks anyway. Test: let the row of the existing test stand in the hostile file.

## Later

1. **Places the answer names.** `127.0.0.1:3000` and `example.com:443` are listed as places that were not shown. A
   place written as `job.rs:1` instead of `src/job.rs:1` is marked "not among the places it was shown", although it was. The same goes
   for places that stand in the text of the finding, such as its merged rows. The mark errs on the careful side, so no harm.
2. **Other pieces still hold text from the repository without marks:** the inspection results with paths and the first 120
   characters of each detail. They were there before and hold no code. The guide says "all of that code", which is right.
3. Paths in the lines of a search are not masked, only the text of the line. The design says that paths are treated like the
   code. A secret in a file name is rare.
4. `chat_finding.rs` reads the code around the line from the newest inspection, also when the request names an older one. The app
   never does that today. When must-fix 2 is repaired, it is worth giving both the same commit.
5. **A test that proves nothing.** `each_place_that_may_not_be_read_says_its_own_reason` ends with a search for `KEEP-OUT` that must
   not find the excluded files. The hyphen makes that no valid name, so the search is refused and the list is always empty.
   When I let every excluded file through the search, no test failed. The code itself is right today. Search for `KEEP_OUT`
   and say in the test that `refused` is empty. Please do this together with must-fix 1, which touches the same lines.
6. In `symbol_refs.rs`, `parse_in_pool` turns a crash while reading the hits into "no hits, no more". It should be a failure too.

## What I looked for and did not find

- **Client material:** the lock decides before the first read, for the model that gets the answer.
- **The gate:** no look-up writes, starts a model or runs anything but the search. A path with `..`, a full path, a link out of the
  repository, an excluded or generated file and a file that is not text are refused, each with its reason.
- **Secrets:** the whole file is masked before the lines are cut out.
- **Orders in the code:** markers are read only from the model's own answer. A web address is not a link in such an answer.
- **Limits:** two rounds and four look-ups hold in the app and on the server. Pieces that no longer fit are named.
- **After a restart:** the list below an answer is kept, the code is not.

## How I checked

- Read the piece, with the search and the reader it uses.
- **Probes of my own**: the three must-fixes, each on a small repository made for it. For must-fix 2 I tried the server and read the
  app's side, I did not click it through.
- **The author's tests** around the chat, the look-ups and the search pass: 111 on the server, 266 in the app.
  The six click-throughs of the chat panel pass, among them the one that looks something up and opens the place.
- **Do the tests notice a fault?** I put in nine faults at once. Noticed: a file that holds the marks, the missing lock for client
  material, the limit of bytes, links in the answer, "there are more" left out, the same look-up twice and a place that
  was only partly shown. Not noticed: the excluded files in a search (above), and that lines still count as shown when
  the piece with the finding was cut for lack of room.

Not run: a real model, macOS, a release build, Clippy for this piece and the whole test suite of the server.
