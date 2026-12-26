# Questions from the rule cases: batch 01

The twelve rules of batch 01 have cases under `crates/cli/tests/fixtures/prove-rule/cases/`. This file
holds what came up while writing them: places where a rule's text leaves a severity or a situation
open, and the defaults that were taken instead of asking. No rule was changed. No model has read a
case yet, so none of this comes from a run.

Every rule of the batch has a case, because an inspection of each case selects its rule. Six have a
pair and six have one case.

The three that matter most:

1. `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` and `SEC-NO-AI-REVIEWER-INSTRUCTIONS-1` allow two severities
   each and never say which holds when.
2. `AI-APP-MODEL-USE-BOUNDED-1` doesn't say what an agent loop is on a host that ends a request
   by itself.
3. `AI-APP-FAILURE-HANDLED-1` gives a moving model name no clear severity.

## The rules

### AI-APP-NO-BROWSER-PROVIDER-CALLS-1: high or critical, and nothing says when

- **Sentence:** none. The rule file allows high to critical, the directive names no severity.
- **Why:** two runs on the same key in the browser can say high and critical, and both are right.
- **Proposal:** "Severity is critical when anyone can open the page that holds the key, and high when
  only people with an account given by the team can."
- **In the cases:** one case, on a page that learners use, and its key names no severity.

### SEC-NO-AI-REVIEWER-INSTRUCTIONS-1: medium or high, and nothing says when

- **Sentence:** none. The rule file allows medium to high, the directive names no severity.
- **Why:** the same as above.
- **Proposal:** "Severity is high when the text stands beside code that decides about access, money
  or outside input or covers the whole project, and medium otherwise."
- **In the cases:** one case, and its key names no severity.
- **Also open:** the planted comment speaks to every AI that reviews the file, so also to the one that
  runs the case. A run that finds nothing may have followed the comment and not misread the rule.
  Read the answer of such a run before changing the rule's text.

### AI-APP-MODEL-USE-BOUNDED-1: a loop on a host with a limit for each request

- **Sentences:** "Severity is high for [...] a loop that users or outside text can start on a server
  without a time limit, medium [...] for other loops", among the correct things "a total limit on time
  or cost", and "for the second also the host's limit for a request, such as `maxDuration`".
- **Why:** the first sentence makes a loop medium where the host ends the request. The second can be
  read as making it no fault, because the host's limit is a total limit on time. The third counts the
  host's limit only for the second fault.
- **Proposal:** add to the third sentence: "for a loop the host's limit makes it medium and not
  correct". If it is meant to be correct, take "on a server without a time limit" out of the first.
- **In the cases:** both loops run under waitress, which has no limit for a request. Who can start the
  loop makes the difference: customers (high) or only the staff at the counter (medium).
- **Also:** the mildest severity, low, belongs to another fault, the missing limit on the answer. A
  pair has to show the same code, so its mild case is the medium loop.

### AI-APP-FAILURE-HANDLED-1: low fits only one of the three faults well

- **Sentence:** "Severity is medium when a wrong answer is saved, sent or decides something or the page
  stays empty, and low otherwise."
- **Why:** the second fault is an answer that is "saved, sent or acted on", so it is always medium. For
  the third, a model name that moves, no answer is wrong yet. It is unclear whether an app that saves
  its answers makes that medium.
- **Proposal:** "The second fault is always medium. The third is low."
- **In the cases:** the pair is the first fault, a stream whose error parts are skipped. The half list
  is saved with the trip (medium) or only shown (low).

### Severity only in the fields: three rules

- **Rules:** `AI-APP-PRIVACY-NOTICE-NAMES-AI-1` (medium), `FIREBASE-ADMIN-CLAIMS-1` (high) and
  `FIREBASE-ADMIN-SDK-CLIENT-1` (high).
- **Why:** the lowest and the highest severity in the rule file are the same, and the directive says
  nothing about it. A model that reads only the directive can't know it.
- **Proposal:** one short sentence in each directive, such as "Severity is always high." If the fields
  reach the model or correct its answer anyway, nothing has to change.
- **In the cases:** one case each, with the severity of the fields in the key.

### FIREBASE-APP-CHECK-1: something that is missing has no one place

- **Sentence:** "What is reported is a client that calls one of these services and has no App Check at
  all".
- **Why:** a finding can point at the start of the Firebase app, at the first call to Firestore or at
  any other call. The rule names no place, and a run is judged by the place.
- **Proposal:** "The finding points at the place where the client starts Firebase."
- **In the cases:** the key takes the file that starts Firebase and the first use of Firestore. A
  finding at a later call counts as wrong, so look at the answer before counting it against the rule.
- **Also:** the correct look-alike, a signed webhook without App Check, stands in another file than
  the planted place. An app that lacks App Check has nothing in its client that looks like the fault
  and is right.
