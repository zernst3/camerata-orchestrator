Cloud review (start panel fixes 1)
Head: bdb9e99828b331d0932457a53f8623e97dd66b01
VERDICT: CHANGES

The review room is safe: no text differs and no secret gets through. The new pre-flight panel works. The typing guard still loses keys and can leave a wrong spend limit, and a rule that was unticked after the pre-flight is still started.

Point 3 of the author's page is left out, as asked.

## Must fix

**1. The guard hands keys over, but a redraw between two of them undoes the first.** (`typing_guard.js`, `focusout`)

Handing a key over moves the focus to the field and back. Leaving the field makes the guard forget what was typed there. The next late redraw then writes an older text over the newer one, and the next key works on that.

In the real app in Chromium, with no redraw delayed, a press on Inspect and then the keys that were pressed before it:

| Field | Keys | Pause between keys | Field and pre-flight |
|---|---|---|---|
| 700 | Backspace three times | 100 ms | **7** |
| 7000 | Backspace four times | 50 ms | **70** |
| empty | 2, 5, 0 | 70 ms | **20** |

This is the reported fault again. The branch's own test has two keys with no pause, so it doesn't see it.

*Smallest repair:* in the `focusout` listener keep the texts when the field is the one keys are handed to: `if (!left || left.field !== e.target) typed.delete(e.target);`. With it (and 2 and 3) every line above comes out right.

**2. A key that isn't handed over is skipped, and the next one lands in the wrong place.** (`typing_guard.js`, `if (!act) return;`)

Arrow keys, Home, Tab and paste go to the button. The letters after them still go to the field:

| Field | Keys, then a press | Meant | Result |
|---|---|---|---|
| 70 | Arrow left, 5 | 750 | **705**, and the pre-flight runs with $705 (real app) |
| 7 | Tab, 9 | 9 in the next field | **79** |
| 70 | select all, paste, 0 | the pasted text and 0 | **0** |

Before this branch those letters were lost and the old number stayed. Now there is a number nobody typed.

*Smallest repair:* the first such key ends the handover until the next press. Shift, Control, Alt, Meta and Caps Lock alone don't end it. The cases then give 70, 7 and 70: a key can be lost, but none is misplaced.

**3. A deleted limit still comes back in a browser, and two of the four new click-throughs fail now and then because of it.**

The page says this happens only in the desktop window. Here, on Linux with Chromium:

- `a_deleted_spend_limit_stays_deleted_on_a_slow_screen` failed in 3 of 4 runs: 7 was in the field after 70 was deleted with two real Backspaces.
- `a_key_pressed_before_the_press_on_inspect_still_reaches_the_field` failed in 2 of 4 runs: the pre-flight ran with $70. Its redraws are not delayed. A build ran beside some of these runs, so the machine was busy.

A trace of both cases shows the cause. It lies in the part of the guard that is older than this branch:

- The guard doesn't know the text a field held before the first key. A late redraw with that text is written, and the guard forgets everything.
- One text can come in several redraws. The guard forgets a text at the first of them, so the second one is written over the next key.

*Smallest repair:*

- Start the list with the text the field held before the first key. Note it on `focusin`, after each `input` and after each write by the app.
- Keep a text until a later one is seen: `splice(0, at)` and `splice(0, i)` in place of `+ 1`.

The first screen of a fresh app, late redraws, ten runs each:

| | Real Backspaces | Keys overtaken by the press |
|---|---|---|
| As it is | 2 wrong | 1 wrong |
| Repairs 1, 2 and the first half of 3 | 4 wrong | 4 wrong |
| Repairs 1, 2 and 3 | 0 wrong | 0 wrong |

With all three repairs the four tests of `fast_typing.rs` and the four new ones pass (one run).

**4. Old ticks can be started.** (`scan_results.rs`)

I pressed Inspect with two rules ticked, unticked one, and pressed Start. Start was on, the panel said nothing, and the inspection was started with **both** rules. This was so before the branch. But the new panel now says when a choice changed, so its silence reads as "nothing changed", and the run costs money for a rule that was taken out.

*Smallest repair:* put the panel in `Changed` with `ChangedChoice::Other` when the rules Inspect would send now differ from the ones in `pending_start`. Comparing the finished list also covers a rule's chosen alternative and the custom rules. Add a test that unticks after the pre-flight.

## The questions

**1. Can a secret reach a room now?** No, I found no way.

I put the old `Room::build` beside the new one and compared every file of the room, 480 rooms in 160 random repositories. They held every shape of the secrets crate, key blocks over several lines, wallet keys and phrases, values with invisible characters in them, and secrets in comments, signatures and defaults.

| Input | Rooms that are the same | Planted values served, old and new |
|---|---|---|
| Raw text | 480 of 480 | 0 and 0 |
| Masked text, as the app gives it | 480 of 480 | 0 and 0 |
| Raw text, masking switched off by the operator | 480 of 480 | the same number |

- *Outline:* a file is masked whole before its outline is made, so an outline can't cut a key first. Tried with secrets as exported names too.
- *A file outside the list, or added later:* Read, search and folder lists only know the files stored in the room, and those come from the masked set. The files added later are the engine's own (cards, leads, rules, the question sheet), built from masked text as before.
- *The same value under another name in another file:* masking has always looked at one file at a time. Nothing is lost here.
- *Callers:* the finder, the plan, the joints and the comparison all mask the whole repository before they build a room. The room is the second barrier.
- *One difference, harmless:* imports are now read from the raw text. If a caller gave raw text with an invisible character in an import path, a neighbour would be missing from the outline. No caller does.

**2. Can a key end up in the wrong place?** Yes, see 1 to 3. The rest, in Chromium:

- Never twice. A key held down counts once for each repeat.
- Enter, Escape, Tab, undo, paste and other shortcuts are not handed over.
- A field that is gone, disabled or read only gets nothing.
- The number keys of the review table stay with the table.
- A clock that jumps forward does nothing. For one that jumps back see "Later" 2.

**3. Old choices, and Start off for good**

- *Old choices:* no. Limit, checks, mode, Full inspection and Deep switch Start off, and a plan that comes late is thrown away. Old ticks: yes, see 4.
- *Off for good:* no way found. After a limit that is no number, with nothing ticked, and after typing the same number again, **Work out the pre-flight again** brings Start back once the cause is gone.
- *Sentences:* plain and right.

**4. Do the new tests fail without their fix?**

| Break | Noticed by |
|---|---|
| Shown files not masked | both new room tests |
| Whole repository masked for each room | the byte count test |
| Only the files the piece imports not masked | the raw text test |
| Only the files that import the piece not masked | **nothing**, "Later" 1 |
| Start left on after a change | three screen tests and the click-through |
| The held start kept after a change | the late plan test and the click-through |
| "Work out again" does nothing | two screen tests and the click-through |
| Keys not handed over | Backspace leaves 70 (checked on a page of my own, not by running the branch's two tests) |

*Fixed waits:* not free of them. `spend_limit.rs` sleeps 600 ms before it reads the field and 1.5 s before "a late plan can't be started". The second can pass before the late plan has come. The other pauses are the typing speed under test.

## Later

1. The raw text test passes when the files that import the piece are not masked. `src/uses.ts` has its secret in a value, and an outline shows only names. Put a secret in an exported name there. With that break, nine shapes of secrets reached the outline.
2. The last press is remembered for good. If the clock jumps back, letters typed in another field go to the earlier one until the clock has caught up. Forgetting the press at the first key that is not older is enough.
3. After two quick presses (another field, then a button) a key meant for the first field goes to the second. Rare.
4. A field that is disabled by its `fieldset` or hidden can't take the focus, and the key then goes into the field that was pressed. Check that the focus arrived before the edit.
5. A key that belongs to an input method (`isComposing`, key code 229) is typed as a plain letter. Leave such keys alone.
6. The guard's unit test passes without a word when `node` is not installed.

## What I ran and what not

- Run: the room comparison and breaks, the guard in Chromium alone and in the real app, the screen tests of the pre-flight, the four new click-throughs and `fast_typing.rs`. All probes and breaks are thrown away.
- Server tests of the finder, pre-flight and redaction: 939 of 940 pass. The one that fails (`the_session_runs_in_isolation_with_the_room_as_its_folder`) wants a working copy outside `/tmp`, and mine was there.
- Whole screen suite of the app: all 2,416 pass. The guard's trace and repairs were in that build, with the repairs switched off.
- Not run: the desktop window on WebKit or a Mac, the other click-throughs, the timings on the author's page and the byte for byte comparison of the plan text. No model was called.
