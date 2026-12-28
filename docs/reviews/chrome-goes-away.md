Cloud review (flaky click-throughs)

Head: 5a0b550d6df469df46d1da844382f02827a474de

VERDICT: CHANGES

The cause is proven and the repair of the connection is right and complete. One small thing has to change: the new words "it is still running" are wrong for most Chromes that really die.

Compared with 72b6aa1dc, the merge base with `feat/audit-report-export`. Both commits were read whole.

## Must-fix

**A Chrome that was killed is reported as "still running".** I killed Chrome with `kill -9` in the middle of a test, 15 times. Every time the test failed, as it must, but 14 of the 15 messages said "Chrome: it is still running". The same goes for a crash (3 of 4 with SIGSEGV, 3 of 4 with SIGABRT) and for SIGTERM (3 of 4). `docs/UI_TESTING.md` tells the reader what those words mean: "a **connection that was closed, not a Chrome that died**". So the next real crash is taken for the fault that this branch repairs.

The reason: Chrome's connection closes a few milliseconds before the process can be collected, and `ChromeProcess::state` asks once, at once.

The repair I tried: let `state` ask again every 5 ms, for at most 2 seconds, while the answer is "still running". Then 40 of 40 kills (20 with SIGKILL, 20 with SIGSEGV) were named with their signal. The longest wait was 21 ms. A Chrome that is well costs a failed test the 2 seconds, nothing else. Please add a test: kill Chrome under an open page, then the message of `Stack::js` names the signal.

## The five questions

1. **Is the cause proven?** Yes, in three ways.
   - A small C program of my own, 400 processes that end beside a read with a time limit: 400 reads cut short when the starting thread and the main thread both have SIGCHLD blocked. None when only one of them has, none when the reader blocks it and none when the read has no time limit.
   - A system call trace of the new test without the block: the client's reading thread gets one EINTR, SIGCHLD is delivered to that same thread and it never reads again. With the block no reader gets the signal and the client reads on.
   - `headless_chrome` 1.0.22 by reading: every read error but `WouldBlock` and `TimedOut` ends the loop.

   The new test fails 10 of 10 without the block and passes 10 of 10 with it. It fails for the reason named: "underlying connection is closed", with Chrome still up. Its inner half passes without the block when it runs alone, as its comment says, so the outer half is needed.
2. **Is the fix right and complete?** Yes.
   - Only one thread of the client reads the socket, and it starts inside `connect`. In a running program with two stacks opened one after the other, all six threads of the client had SIGCHLD blocked, those for tabs opened later too.
   - Nothing leaks. The main thread, the test's thread, the server's and the proxy's threads had it free. So had every process beside them: Chrome and its helpers, the watchdogs, `camerata-server` and `camerata-ui`. A `git` or Semgrep takes over what its starting thread has, and that is free. After a failed connection the thread has its signals back too.
   - The second connection and the two test servers go on after EINTR. No other read with a time limit is left in the harness.
3. **Is Chrome always ended, does a failed start say why?** Yes.
   - Nothing was left after a normal end, a failed test (its panic included) or `kill -9` of the test program (11 processes before, none 5 seconds later). The eight `cleanup` tests pass. As before, the watchdog ends the shared Chrome, because a static is never dropped.
   - A Chrome that exits at once is reported after 50 ms with its exit status and last words. One that never opens its DevTools is reported after 30 seconds, one that is no program at once and one with a dead address with that address. None was left behind.
   - By reading: the signal calls are plain POSIX and the same on macOS and arm64, and Chrome gets the same switches as before. Only the port is now Chrome's own choice, which removes a race. The new tests run on Linux only, which is right, because the fault is Linux's.
4. **Does anything hide a real loss?** No test passes that should fail. A Chrome killed under an open page failed the test 15 of 15 times, at once. `BrowserLink` goes on only after EINTR and only within its time limit. Only the words are wrong, see the must-fix.
5. **Product code?** None. Tests, `docs/UI_TESTING.md`, one dev-dependency of `camerata-ui` (`nix`, in the lock file already) and its line in `Cargo.lock`.

## Later

1. **Pausing a run still closes the connection.** After Ctrl-Z and `fg` (SIGSTOP and SIGCONT) a read with a time limit gives EINTR whatever is blocked: 5 of 5 in the C program. That needs a change in `headless_chrome` itself, which should go on after `Interrupted`. A report there would be worth it, and with it the block could go one day.
2. **Only "JS failed" says how Chrome is.** Loading a page, pressing, typing and sizing the window fail with the client's words alone. The same half sentence would help there.
3. **`nix` belongs under `[target.'cfg(unix)'.dev-dependencies]`**, as the other crates have it.

## What I ran, and what not

- All 292 tests of `clickthrough` in four programs side by side: all pass. Chromium of this machine, Linux x86_64, as root.
- The visual check's own tests: 9 pass. The comparison with the baselines refuses to run here, because they are a Mac's.
- My trials for the questions above, with test code of my own that is not in the branch.
- Not run: the other 14 click-through programs, arm64 (which the CI uses), macOS, the pinned container and clippy.
