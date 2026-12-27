# Cloud review (approved rules)

Head: d145f9a452e4ee1044949a8708460e0ee381c5ff

VERDICT: CHANGES

Two must-fixes, both small and both in the engine. The rule texts, the cases, the settings and the recorded files are
right. I read only `git diff 7cee07d59...d145f9a45`. "Proven" means that I ran it on this head and on the base or that
the code or text shows it. Everything else is marked as my judgement.

## Must fix

### 1. The Firebase checks call every open read of everything critical, the texts call it high

Proven. With `allow read: if true` at the root and no write, the free checks now give an asserted critical row for
FIREBASE-RULES-OPEN-1, FIREBASE-STORAGE-RULES-OPEN-1 and FIREBASE-RTDB-RULES-OPEN-1. The base gave high. I used a
bucket whose own comment says that it holds only product pictures.

The texts say:

- Firestore: "An open read is critical when it shows private data, and high otherwise."
- Realtime Database: "An open read is critical when it shows private data, at the root or on a named node, and high
  otherwise."
- Storage: "Any other open read of the whole bucket is high unless the code shows that every file in it is public."
- `qualifies` of all three still says that a read at the root "is asserted as high".

The check doesn't know whether private data is there, and the row isn't held, so a client reads critical where the text
says high.

- **Where:** `crates/checks/src/firebase/grant_rules.rs:97` and `severity_of` in
  `crates/checks/src/firebase/rtdb_rules.rs`.
- **Fix:** high for an open read at the root, as before. The review of the code raises it when private data shows, which
  is what `qualifies` promises. The open write at the root and the collections that give rights stay critical, their
  texts say so.
- **Tests that follow:** `open_read_at_the_root_is_critical_and_asserted`, `root_read_true_alone_is_critical`,
  `an_open_read_of_the_whole_bucket_is_critical` and the last line on the broad wildcard in `rule_text_grants.rs`.

### 2. "Leave to the client" removes the engine's row at a place that is always wrong

Proven. When the engine itself counts a place of a way marked as a fault, its row now starts at the text's highest
severity and is held. If the reviewer then rules "leave to the client" for that rule, the row is gone and only the info
note on the open choice is left. I saw it with ARCH-API-DTOS-1, ARCH-EXPAND-CONTRACT-1, ARCH-MULTI-WRITE-ATOMIC-1,
ARCH-STATUS-TRANSITION-1 (all high), ARCH-SLOW-WORK-OUT-OF-REQUEST-1 and UI-UTC-DATES-1 (medium). A direct call with
JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 lost a critical one.

The base dropped the row too, but there it was a low difference in style. Since the decision that such a way is never a
mere difference in style, the ruling answers only which accepted way to use. A place that is wrong in every app must
not leave the report with it. Accepting a way keeps the row and a row of the AI's own survives both rulings.

- **Where:** `resolve_with_discarded` in `crates/server/src/conventions.rs` removes every departure row of the engine,
  and `departure_rows` returns nothing without a usable standard.
- **Fix:** keep or write again the rows for which `is_at_a_wrong_way` is true, also when the choice is left to the
  client. A test for it belongs beside `a_reviewer_who_accepts_the_default_gets_the_departures`.

## Later

1. **Two rows for one fault (proven).** Where a free check and the engine's count name the same line under the same
   rule, both rows stay, one asserted and one held. The base merged them. Example: UI-UTC-DATES-1 with
   `new Date('2000-05-01').toLocaleDateString()` in a page. Nothing is lost, but a person has to settle a held row for a
   fault that is already reported.
2. **The same with another rule (proven).** A problem that the AI files under another rule at a place that is always
   wrong gets a second, held row at the highest severity of the text. Before, that second row was low.
3. **The words of the engine's row (proven).** It still says "This place uses ... Most of the code follows ...", which
   reads like a difference in style for a place that is always wrong.
4. **SUPABASE-AUTH-MFA-PRIVILEGED-1 (proven, rare).** Its text says "It is high". When the AI cites it together with
   another rule and rates the problem low or medium, the row now goes to the other rule and stays low or medium. The
   base raised it to high. The reason is the new maximum: a rule with a maximum gives way to one without.
5. **`qualifies` of the Firebase rules on open and signed in only access.** The check now says critical for a write to a
   collection that gives rights. `qualifies` still says high and leaves critical to the review of the code.
6. **The 54 approved sentences aren't listed anywhere.** `docs/design/next-rules/` holds the earlier decisions and a
   commit names only the number. So I could compare only a part of them with a record. A list would settle it.
   `decided/MERGED.md`, `round-2-questions.md` and `length-proposals.md` still speak of open points that are decided.
7. **Corrected sides with a small fault under another rule (proven by the texts, all on both sides of the pair).**
   18 cases start a Node.js server with no handler for `SIGTERM` (ARCH-GRACEFUL-SHUTDOWN-1, low). In
   the pairs that I drew these are three: AI-APP-ONE-EMBEDDING-MODEL-1/answer-from-the-handbook,
   SEC-SECRET-COMPARED-SAFELY-1 and ARCH-APP-SERVER-AGREE-1. The last one also misses the header against framing
   (JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1). Both pairs of FIREBASE-RULES-AUTH-ONLY-1 deploy rules without a test of them
   (FIREBASE-RULES-TESTS-1, low). It matters only if the samples are ever inspected with the whole library.
8. **One key is wide (my judgement).** In ARCH-STATUS-TRANSITION-1/membership-from-stripe the place with `span = 39`
   also covers a correct function, so a wrong claim about that function would count as found.

## What I checked

### Part 1, texts: no fault found

- 500 rule files, 170 differ from the base. I read every sentence that changed since the version I reviewed before
  (`54eef3f2`, 64 files).
- By script, sentence by sentence and field by field: no sentence that one side of a merge added is missing, no
  sentence that one side took out came back and none stands twice.
- My three must-fixes from the last review are in word for word.
- Every changed file has a higher version, no unchanged file has one, and `CORPUS_LOCK.toml` holds all 500. The tests of
  the lock file pass.
- The eleven rules fit in 28,400 characters, the test passes. The cuts in the five rules that were too long are the ones
  in `length-proposals.md`.

### Part 2, engine: the two must-fixes, otherwise sound

- I ran the same 63,648 made-up answers of a reviewer through the base and the head: every rule with several ways, the
  usual way with one wrong place, an even split, the wrong way everywhere, an accepted way beside the usual one, all
  four severities, cited to the rule, to another rule, to both or to none. No model was called.
- Silent after the change: only medium rows of the eight note only rules where the reviewer itself says that the
  place just uses another way, and the engine's low notes on accepted ways of these rules. Their texts say "Report
  nothing by this rule." The refused rows are kept and counted.
- A critical or high problem written from a note only rule stays, moves to an id of its own and is held.
- Lower after the change: only SUPABASE-AUTH-MFA-PRIVILEGED-1. Its text says high. For the case beside another rule
  see "Later" 4.
- The rules for one language don't apply to these samples, so I sent every way of all 490 rules through the marking
  step directly as well. No place of a way marked as a fault counted as a difference in style, also not under
  JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 and JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1.
- No limit that a rule file sets stands below or above the highest severity that its text names, apart from the limit on
  the mere habit in those two rules, which is meant. Many rules whose text names less than critical set no maximum, so
  a higher rating of the AI isn't cut there. That was so before.
- The check for calls to an AI provider from the browser says critical, as its text does.

### Part 3, cases: no fault found

- 25 pairs, drawn at random (seed: the head's hash) from the 226 cases that this branch changed or added. Three
  readers read them with the sides hidden and wrote their answer down before they opened a key.
- All 25 planted faults were found on the right side. The reader's severity was the key's in every case but one, where
  the reader had first taken a neighbouring rule. No corrected side has a fault under its own rule.
- A corrected side that is right under every rule: not in all of them, see "Later" 7. Rows under other rules decide
  nothing in `prove-rule`, so no case gives a wrong result.

### Part 4, settings and recorded files: each change has a reason

- `rule_settings.tsv`: six new rows and 19 changed ones. Eight get the note only mark, seven a higher limit for a
  departure and four a new maximum. Each new limit is the highest severity that the rule's own text names.
- `framework_citations/before.json`: the hash of nearly every rule changed because it holds the row number and rows
  moved. The sources changed in four rules only, and the 23 entries of the sample inspection are unchanged.
- The recorded output with both comparisons off: the new rules, the new prompt version, the three new files of the
  proof app and one finding less, the missing linter for hooks, which the app has now.

### Tests

I ran the tests of camerata-rules, camerata-checks, camerata-server and camerata once. All tests on rules, the lock
file, settings, severities, cases, proof apps and recorded output pass. 84 others failed because of my machine: the
program for the PDF report isn't installed, the tests ran as root, the disk was too full for two of them and a file of my
own confused one. The failures name these causes and I found none that points to this branch. camerata-ui wasn't built,
I only read its small change.
