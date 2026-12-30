Cloud review (Navigation nothing false)
Head: 56b8488d2830cf43c0f2c12fcdb18e1d9f589f09
VERDICT: CHANGES

Reviewed: the whole difference to `394fea3a4`. The construction is good, and a form that is left between **Save** and the answer loses nothing any
more. But two of the new sentences are not true, and that is what this piece is about. Both repairs are small.

## Must fix

1. **"The inspection starts once it is saved." It does not.** `crates/ui/src/cockpit/scan/scan_results.rs`, `on_start` of the pre-flight.
   - Scenario: the pre-flight stands there. In the settings the person picks another finder, presses **Back** and then **Start inspection** at once.
     The message says that a change is still being saved and that the inspection starts once it is saved. Then the setting is stored, the
     plan is an old one, and nothing starts. Whoever read the message and went away comes back to no inspection.
   - The author's own test shows it: `inspect_and_start_wait_for_a_change_that_is_on_its_way` waits for this very sentence and then asserts
     that there was no start and that the panel says "The choices for this run changed."
   - It is the usual case, because every setting of the inspection changes the project. The promise only holds when something else is on
     its way, such as a rule of one's own or a change that the server refuses.
   - Smallest repair: a sentence without the promise, for example "A change is still being saved. If it changes this run, the pre-flight has to be
     worked out again first." It would be good to say it once more when nothing started, as `setting_not_stored` does. Test: the same one, with
     the assertion that the page does not promise a start.
2. **The page says that a change is not in use when there is none.** `kept_forms.rs`, `use_unsaved`, with the list of excluded files.
   - The settings compare the patterns, so an empty line is no change there. The page compares the two texts letter by letter.
   - Tried: an empty line, or two blanks, in the empty list. Under **Settings** no "Not saved yet.", and on the page "The settings hold a change that is
     not saved. It is not in use." With a saved list a line break after the last pattern does it, which everybody types sooner or later. The person looks for a change
     that is not there, and nothing in the settings shows which one is meant.
   - Smallest repair: the page asks what the form itself asks. Either the field gets its own comparison when it is made
     (`patterns_of` for the list, the formula and the sample size for the review), or the form keeps the list and not the text as what was saved.
     Test: an empty line in the list, and both places say the same.

## Later

1. When a very slow change is stored at last, the controls of the settings are built anew (`key: "{read}"`). The keyboard loses its place then, and an open
   select closes. What was typed stays. I read this in the code and did not try it.
2. The message for a client name without an answer also comes when there was an answer that nobody could read. "The server did not answer" is then not
   quite right. Trying again is still the right advice.
3. The three faults no unit test notices, see below. The one in the limits is worth a test, since a typed value is lost there.

## What I looked for and did not find

- **Lost or doubled texts:** a form that was left hears its answer, what was typed since stays, and an imported ruleset leaves its field.
  Signals of a page that is gone are not touched.
- **A summary for the client in the wrong package:** one that nobody can place is only shown to be copied, never offered for this inspection. An older one
  that gives way is kept as well.
- **A refusal that goes too early:** only one that names the client name first goes when the name is stored. The next export asks everything again.
- **Start without an inspection behind it:** it is off now in both cases, and "Work out the pre-flight again" works.
- **Long texts:** "Prof.", "St.", "No." and "Only" are right.
- Nothing in rule files, prompts, severities, defaults or the client package changed.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,545) and `camerata-ui-core` (1,613) pass.
- **A probe of my own** for must-fix 2, in the author's test page.
- **60 click-throughs** around the settings, the limits, the exports, the spend limit and the long texts pass.
- **Ten faults** put into the code, one run of all unit tests: seven are noticed. These three are not:
  what is typed in the limits while they are being saved, the message "Could not save the entry." and the settings that are read again after a
  very slow change. I did not run the click-throughs with the faults.

Not run: macOS, a release build and the reference pictures.
