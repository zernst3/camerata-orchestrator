Cloud review (flaky click-throughs)

Head: 110d41c99279fd82b90491741dcb4e83a3d8f115

VERDICT: APPROVE

No must-fixes. The one of `chrome-goes-away.md` is closed, and the join is right.

Compared with fed16bb79 and with 3d1640f5b. I made the join again: `Stack::js` and `Stack::js_within` are the only place git could not join, and everything else is git's own result, line for line.

## What was asked

1. **Is the must-fix closed?** Yes. I killed Chrome under an open page 30 times, 15 with SIGKILL and 15 with SIGSEGV. Each time the test failed and the first message named the signal. The new test waits for that first failure, so it asks at the moment that was wrong before. Together with the connection's own test and the one on a page that never answers it passes 10 of 10.
2. **Is the joined `js_within` right?** Yes, in each case I could make:
   - A page that never answers fails at its limit: "the page never answered", "Chrome itself: Ok(())" and "it is still running". The next question on the same page is answered.
   - A Chrome killed while such a question is open fails the test at once, not after the limit, and the signal is named.
   - A Chrome that hangs (stopped with SIGSTOP) is told apart: "Chrome itself" is then an error and the process "is still running". That takes the limit, 30 seconds for the second connection and 2 more.
   - The page's failure is asked of the second connection first and of the process after it, so the 2 seconds do not change what "Chrome itself" says.
3. **The thread that keeps waiting, and SIGCHLD.** All five threads of the client still have it blocked with two such threads left waiting. Those two have it free, which is harmless: they sleep and look, they never read the connection. After 80 processes that ended beside them the page still answered. They stay while their Chrome runs, also after the test's page is closed, and were gone half a second after that Chrome ended. They hold the page and not Chrome, so they keep no Chrome alive. All this is as on `feat`.
4. **Clippy and the click-throughs.** `cargo fmt` and three clippy runs with `-D warnings` pass: the workspace, the liveview build and the visual check. Of the 418 tests in the 15 click-through programs 417 pass, four side by side. The other is `finish_deleting_removes_the_session_file_the_first_delete_left`: it takes the right to write away from a folder, and root, as which I run, can write there all the same. No test lost its connection. The only two Chromes replaced on the way were those that two tests kill on purpose.

Later 2 and 3 of the first review are done. Later 1 (a paused run) stands in `docs/UI_TESTING.md` as known.

## Later

1. **"Every failed call to the page" is a little too much** in `docs/UI_TESTING.md`: the few tests that call the tab themselves say nothing about Chrome, as the author's commit message notes.
2. **A limit is cut to whole seconds in the message:** 1.5 seconds reads "within 1s". It was so on `feat` already.

## What I ran, and what not

- The runs above, on Linux x86_64 as root with this machine's Chromium. The visual check's own tests: 9 pass. The comparison with the baselines refuses to run here, because they are a Mac's.
- My trials used test code of my own that is not in the branch.
- Not run: arm64 (which the CI uses), macOS, the pinned container and the other tests of the workspace.
