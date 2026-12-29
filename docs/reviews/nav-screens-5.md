Cloud review (Navigation screens, group D1: settings overlay, second round)
Head: dcead2839ff0628a7e9eeade491f4fef5fff51de
VERDICT: APPROVE

Reviewed: the difference to `5de146624ac636c51a6a1783fc8e843ff80ea857`, the head of review 4. All three
must-fixes of review 4 are repaired, and so is every point about something that could get lost.

## Must fix

None.

## The three must-fixes of review 4

1. **A change made just before the settings close is stored.** I held each answer for 14 seconds, for the
   finder, the backend, the client engagement, the client name and the excluded files. I closed the
   settings and opened another project before the answer came. The first project got the change. The second
   one kept its own values on the server, in its settings and in the line "This run".
   - When the answer is a refusal or gets lost, a message names the setting. A typed client name and a list
     are there again, with "Not saved yet." beside them.
   - An inspection asked for meanwhile waits up to 5 seconds. After that the app says that a change is
     still being saved. In no case did it start with the old finder, and it never started twice.
2. **Esc closes the settings from a field and from a select.** The client name is sent on the way. A typed
   number of the formula is kept and says "Not saved yet.".
3. **The keyboard is on something** after a refused start is put right: on **Change** beside "This run".

## Later

1. **Settings that open again while a slow change is on its way** wait 5 seconds and then show the old value
   as if it was in use. They don't follow the answer that comes later. With an answer after 9 seconds the
   finder still said Agent while the server had Engine. It is right the next time the settings open. Every
   setting is sent by itself, so nothing is written over, except by **Save list**, which saves the whole list. A
   line "A change is still being saved" would do.
2. **No test notices two of the guards when they are gone:** the one against another project that opened
   meanwhile (`now.id == then.id` in `settings_overlay.rs`), and the wait before the pre-flight and the
   start (`writes.over(..)` in `scan_results.rs`). I took each out and the tests near it passed. Both work in the
   app, but the first one keeps a setting from reaching the wrong project, so it deserves a test.
3. While the start waits for a change, nothing on the page says so. The pre-flight stands there with its
   figures as before.
4. The message for a client name that didn't reach the server ends with the raw error text, with the
   address of the local server in it.

## How I checked

- **15 new click-throughs of my own** for this difference, in the browser. All pass, except the one that shows
  point 1.
- **My click-throughs of the earlier rounds** pass, with three exceptions that are not faults of this change:
  - Three of them now and then press beside a button, because the page still moves after **Propose rules**.
    They pass when run again, and the head of review 4 does the same.
  - The decision that only the old draft holds is counted wrongly by my case, as before. The dialog on
    Projects names it.
  - With 30,000 findings in one group the row and the scroll come back about 5 seconds after the table, in a
    debug build. My case had waited only 3 seconds.
- **30,000 findings:** open and close the settings, a trip to another screen and back, leaving while the rows are
  still read. Half a reason, the row and the scroll are there again.
- **The author's click-throughs** for the overlay, the settings, the limits and the pre-flight pass (20).
- **All tests** of `camerata-ui` and `camerata-ui-core` pass on a clean checkout. Clippy, the format check and the guard
  scripts are clean.
- **Do the tests notice a fault?** I broke the change in nine places, in four rounds. Two rounds failed as they
  should. The other two are point 2.
- Rule files, AI prompts, severities, defaults and the client package are not touched.

Not run: Esc in an open select list (the list is drawn by the system, and the test browser has none), the
rest of the author's click-throughs on this head, macOS and a release build.
