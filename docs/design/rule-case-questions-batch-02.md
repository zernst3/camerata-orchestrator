# Questions from the rule cases: batch 02

Twelve rules, all with cases: six pairs, and six rules with one case. No rule was changed. No model has
read a case yet, so none of this comes from a run: the points come from reading the texts while the
cases were written.

The two that matter most:

1. The finder is never told today's date, and `FIREBASE-RULES-TEST-MODE-1` rates by it.
2. `FIREBASE-RULES-OWNERSHIP-1` and `FIREBASE-RULES-AUTH-ONLY-1` say "medium otherwise" and give no
   example of what "otherwise" is.

## The rules

### FIREBASE-RULES-TEST-MODE-1: high or critical against medium depends on today's date

- **Sentences:** "While the date lies ahead this is high, and critical when it covers all data. When the
  date has passed it is medium".
- **Why:** nothing under `crates/server/src/ai_audit` puts the current date into a request (searched for
  `Utc::now`, `Local::now`, "today" and "current date"). The model has to guess the day from its
  training. For a date in the last year or in the next one the guess can be wrong, and then the same
  rule is medium where it is critical or the other way round.
- **Proposal:** give the finder the date of the inspection in one line. Until then the severity of this
  rule can be trusted only for dates that are far away.
- **In the cases:** the dates are far on both sides, May 2024 and May 2031, so that no guess gets them
  wrong. The pair therefore doesn't show this problem.

### FIREBASE-RULES-OWNERSHIP-1: what is neither private data nor people's content

- **Sentence:** "It is high when private data or other people's content can be taken over this way, and
  medium otherwise."
- **Why:** nearly every document with an owner is one or the other. A reader who takes any document
  that a user has written for "content" never gets to medium.
- **Proposal:** an example, such as "medium otherwise, such as a booked slot that holds nothing but the
  slot".
- **In the cases:** the mild one takes over a booked hour at a washing machine (machine, hour and
  program), which every resident can read anyway. The serious one takes over a message to the
  caretaker with a phone number and the place of the key. If the mild one comes back as high, this
  sentence is the likely cause.

### FIREBASE-RULES-AUTH-ONLY-1: only a create is left for medium

- **Sentence:** "It is high when anyone with an account can read private data or change what others
  wrote, and medium otherwise."
- **Why:** the fault is about private data, so each read is high, and each update or delete changes what
  others wrote. Only a create that isn't tied to the caller remains. The text calls a create correct
  when the document names no owner or the rule ties it to the caller, so the third kind is a fault, but
  the text never says so in its own words. A false entry in somebody's health diary can be as bad as a
  changed one.
- **Proposal:** say it: "A create that lets the caller name another person as the owner is medium."
- **In the cases:** the mild one is such a create, exactly medium.

### FIREBASE-RTDB-RULES-OPEN-1: an open read of a private node has no severity

- **Sentences:** "The fault is [...] `.read: true` at the root or on a node whose data isn't meant for
  everyone", and later "An open write at the root is critical and on a named node high. An open read at
  the root is high."
- **Why:** the open read of a named private node is a fault with no severity, and so is the child rule
  that tries to take back what its parent gives. Only the limits medium to critical remain.
- **Proposal:** "An open read of a named node with private data is high. A child rule without effect has
  the severity of the access that its parent gives."
- **In the cases:** both use an open write, which the text decides.

### FIREBASE-RULES-TESTS-1: the text doesn't say where it is reported

- **Why:** the fault is that something is missing. A finding may stand at the rules file, at
  `firebase.json`, at `package.json` or at the tests that are there.
- **Proposal:** "The finding stands at the rules file."
- **In the case:** all four places count as found.

### The five Supabase rules name no severity

- **Why:** the texts of `SUPABASE-AUTH-ANON-SIGNIN-1`, `SUPABASE-AUTH-EMAIL-CONFIRMATION-1`,
  `SUPABASE-AUTH-GETSESSION-SERVER-1`, `SUPABASE-AUTH-MFA-PRIVILEGED-1` and
  `SUPABASE-AUTH-PASSWORD-POLICY-1` have only a `min_severity`. A guest who posts a review and a guest
  who reads the list of members are rated by the model alone.
- **Proposal:** a sentence as in the Firebase rules where two situations differ, first of all for
  guests and for the second factor: critical when money or roles can be reached, high otherwise.
- **In the cases:** one case for each, with no severity in the key.

### SUPABASE-AUTH-GETSESSION-SERVER-1: a use that isn't safe counts as correct

- **Sentence:** among the correct things, "`getSession()` together with `getUser()` or `getClaims()` in the
  same request, when nothing is decided before the check has passed".
- **Why it is a question:** the check covers the token and not the user object that lies beside it in the
  cookie. Tried with `@supabase/ssr`: with a valid token of the user "me" and somebody else's id in the
  cookie's user object, `getClaims()` passes and names "me", and `getSession()` then returns the other id.
  Code that takes the user from the session after the check lets anyone be somebody else.
- **In the case:** `proxy.ts` calls `getClaims()` in the same request and ignores the answer. The planted
  fault stands, because a check that fails stops nothing there. If a run misses it, look at this sentence
  first.
- **Proposal:** add "and the user's id and role come from the checked answer and not from the session".
- Found by the second reader.

### SUPABASE-AUTH-EMAIL-CONFIRMATION-1 and SUPABASE-AUTH-PASSWORD-POLICY-1: the CLI has a new file

- **Sentence:** both speak of the settings file that `supabase init` writes and of keys "under
  `[auth.email]`" and "in the `[auth]` settings".
- **Why:** the reference of the Supabase CLI says that `supabase init` of version 3 creates
  `supabase/config.jsonc`. There the settings have no section in brackets. It also calls
  `--project-ref` of `supabase config push` deprecated, in favour of `--remote`.
- **Proposal:** add "or the same keys in `config.jsonc`" to both texts.
- **In the cases:** `config.toml` with version 2.67.1 of the CLI, as in the finished cases.

## The tool

### A missing file can't be planted

`every_key_fits_its_files` asks for the same files on both sides. A project without any test of its
rules would most naturally have no test file at all, and the fixed side would have one more. Proposal:
let the key name files that only the `right` side has.

**In the case:** the project has one test file, about booking times and donations, and `right` adds the
tests of the rules to it.

## Defaults that were taken

- **Severities.** Where the text names one level, the key sets both limits to it. At critical and at low
  one limit is enough, since nothing lies beyond.
- **`FIREBASE-RTDB-RULES-OPEN-1`, open root.** The children have no `.write` of their own there. With
  them, each would be a rule without effect, and the text counts that as a fault too.
- **`FIREBASE-RULES-FIELD-VALIDATION-1`.** The serious case leaves the price, the payment state and the
  state of a hire open. The text keeps these here even when `ARCH-PRIVILEGED-FIELD-WRITE-1` is in the
  list.
- **`FIREBASE-RULES-RECURSIVE-WILDCARD-1`.** The stricter rules beneath the wildcard count as places too,
  because a finding may stand at the rule that has no effect.
- **`SUPABASE-AUTH-PASSWORD-POLICY-1`** sets the live value with Terraform, so that the local
  `config.toml` with its 6 characters can be the look-alike.

## What was tried and what was not

- Every Firestore, Realtime Database and Storage rule of the seven Firebase rules ran in the emulator,
  on the fixed side and on each faulty one: the app's main reads and writes work, and a stranger or a
  second user gets exactly what the key says. The Firestore and Storage emulators came from
  `firebase-tools` 14.27.0, because the ones of 16.0.1 need Java 25.
- The migration of the guests ran in Postgres with stand-ins for `auth.uid()` and `auth.jwt()`, the
  server of the theatre against a stand-in for Supabase, and the one of the costumes against the
  emulator.
- The TypeScript passes a strict check against the versions in the manifests, and the Python passes
  `mypy` and `ruff`.
- **Not tried:** the Terraform file against its provider, because the registry can't be reached from
  here. Its format was checked, and the resources were compared with the provider's documentation.
  The names inside `auth` aren't listed there. The second reader compared all 15 with the reference of the
  Management API.

## After the second reading

The review is `docs/design/rule-case-review-batch-02.md` on `claude/rule-cases-01`. Each of its points was
checked against the code, and all of them were right. All four corrections are in, in every copy of the file:

- **`FIREBASE-RULES-FIELD-VALIDATION-1`, `hire/main.py`:** the return of a hire and the mark for repair are
  saved in one transaction. Tried in the emulator: when the second write fails, the hire stays "collected"
  and the return can be tried again.
- **`FIREBASE-RULES-RECURSIVE-WILDCARD-1`, `public/trails.js`:** pictures and reports load together, and so do
  the walker's contact and the reports after a sign-in.
- **`FIREBASE-RULES-AUTH-ONLY-1`, `src/Diary.tsx`:** the page says when the articles can't be shown.
- **`SUPABASE-AUTH-MFA-PRIVILEGED-1`, `web/SignIn.tsx`:** both calls of `listFactors()` look at the error. One more
  place of the same kind was corrected, which the review doesn't name: after the password, the error of
  `getAuthenticatorAssuranceLevel()` was dropped, and somebody with a second factor went on without the code.
