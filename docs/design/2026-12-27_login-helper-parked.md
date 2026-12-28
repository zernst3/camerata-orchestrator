# Known login helpers: tried, reviewed three times, parked

December 27, 2026. Nothing of this is in the code. It is written down so that nobody starts from zero.

## The question

`FIREBASE-FUNCTIONS-AUTH-1` reports a callable function that writes with the Admin SDK and never checks
who calls it. A helper counts as that check only by its name (`requireAuth`). A package that calls its
helper `requireHarbourMaster(request)` gets a row for each such function, although the helper throws for a
caller who is not signed in. The row is held at medium and asks a person. So the gain is a few questions
fewer.

## What was tried

The state is commit `c19ec6b53` on the branch `fix/false-criticals`, in `crates/checks/src/firebase/`:

- `refusal.rs` follows the body of the helper, one step deep and in the same package, for a caller without
  an account. Every way through it has to end in a `throw`.
- `login_helper.rs` finds the call in the handler. It has to come before everything the handler does,
  under no condition, with the request itself, and awaited when the helper is `async`.
- `whose_record.rs` asks what a login does not answer: whose record the caller may touch. The first
  version took every further check for an answer. The second went by lists of words. The third accepted
  only a few exact forms: a role, the caller's own id as a whole part of the path, the owner of the very
  record that is changed, or a path that is written in the code.

## Why it is parked

Each review found real faults whose row was gone, also in the third version. A row that disappears is
worse than a question too many, and the gain is small.

Real faults that the last version still hides. Each has to be a test before anybody tries again:

1. **The caller gives himself a right in his own record.** `db.collection("users").doc(uid).update({ role:
   "admin" })`, also with `isAdmin` or `plan`. The record is his own, and what is written is not his to
   decide.
2. **The caller enters himself among those with rights.** `db.doc(`admins/${uid}`).set({})`. His own id in
   the path says nothing about whether the collection is his.
3. **A write to a path that is written in the code.** `db.doc("admins/list").set(...)` or a record with the
   settings of everybody. The path is fixed, and still not every signed in user may write there.
4. **The helper does the damage itself.** It checks the login and then deletes a record that the caller
   names. The code that reads the helper saw a call that it does not know and gave the same answer as for
   a helper that gives nothing back, so only the handler was judged.

Found by the reviews before, and held by tests on that branch: a check of the id, App Check, a limit of
calls or a verified address taken for a right; a role that the caller sends or that everybody has; the
owner of another record compared; an id out of `request.data` with a name of its own; `??`, `||`, a loop or
a `let` in front of the caller's id; a storage path; keys that the caller sends.

One gap is older than this work and still there: `boat.ref.delete()` is not seen as a write with the Admin
SDK, so a function whose only write is that call gets no row. (`setCustomUserClaims` alone gave no row
either. It does now when the request names the person, see `claims.rs`.)

## If somebody tries again

- Keep "not understood" apart from "gives nothing back". The first has to keep the row.
- Judge what is written, not only where: a field about a right or a plan keeps the row.
- An easier step may be enough: leave the row, and let its text name the helper that checks the login. The
  person who reads it is done sooner, and no row disappears.

## Tried and left out at the same time

- **A limit at medium for rows about plans in documents.** What a plan only proposes can't be told by words
  from what is there already. The limit also lowered a leaked login, hidden instructions to an AI reviewer
  and an open page. `document_severity_tests.rs` holds these cases.
- **No raise for a text that merely mentions "unauthenticated".** Every way to recognise a harmless text also
  let a missing check through. `severity_rules_tests.rs` holds the cases.
