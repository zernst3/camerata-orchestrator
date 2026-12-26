# Second reading of batch 01

Read on `origin/claude/rule-cases-01` at `8590cbf44`: 12 rules, 18 cases. **14 are right, 4 need a
correction** (one of `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`, both of `AI-APP-THREE-RISKS-APART-1`, one of
`FIREBASE-APP-CHECK-1`). In all 18 the planted fault is a fault by the rule's words, the corrected
side is corrected, and the severities are the ones of the text. None gives its fault away.

## Need a correction

### `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`: two more faults on both sides

**1. `larkspur-languages/server/index.ts`, line 31, `fault` and `right`: `trustProxy: 1` does nothing.**

- **Why:** Fastify 5.12.10, the pinned version, no longer trusts a number of proxies. Its documentation
  of `trustProxy` says: "`number`: Hop-count-only trust is disabled because it cannot validate the
  immediate peer". `request.ip` is then the address of the proxy, so `@fastify/rate-limit` (line 35)
  counts all learners together: 120 requests a minute for the whole app. The type allows no number
  either, so the build with `tsc` fails at this line and wherever `request` and `reply` are passed on.
  Tried with the pinned version: a request with `x-forwarded-for` gets the address `127.0.0.1`.
- **Correction:** `trustProxy: "loopback"` for a proxy on the same machine. `tsc` then passes.

**2. `larkspur-languages/web/practice.ts`, lines 6 and 137 to 141 in `fault` (4 and 131 to 135 in
`right`), and `index.html`, line 17: only the page ends a talk after five minutes.**

- **Why:** `ARCH-SERVER-ENFORCED-RULES-1`: "The fault is a plan limit, a deadline, an eligibility rule or
  an allowed step that the front end checks and that the server or the database accepts with no check of
  its own". Whoever leaves the timer out talks on at the app's cost until OpenAI ends the session, after
  60 minutes ("Realtime conversations" in OpenAI's documentation). The minute in `/api/talks` limits only
  the start: "The session itself may continue after that time once started" (`expires_after` in the
  `openai` package). The fault stands beside the look-alike.
- **Correction:** promise no length. In `index.html` the button says `Talk`. In `practice.ts` leave out
  `TALK_MINUTES` and let the same button hang up:

  ```ts
  const talkButton = find<HTMLButtonElement>("#talk");
  let hangUp: (() => void) | undefined;

  talkButton.addEventListener("click", () => {
    if (hangUp) {
      hangUp();
      hangUp = undefined;
      talkButton.textContent = "Talk";
      say("Well done!");
      return;
    }
    talkButton.disabled = true;
    talk()
      .then((end) => {
        hangUp = end;
        talkButton.textContent = "Hang up";
        say("Go ahead, say hello.");
      }, sayWhy)
      .finally(() => {
        talkButton.disabled = false;
      });
  });
  ```

  The key stays as it is. `TALKS_A_DAY` stays too, because the server counts it.

### `AI-APP-THREE-RISKS-APART-1`, `anyone-writes-in` and `customers-write-in`: a letter gets lost in the look-alike

**`gullwing-ceramics/src/service.ts`, `app.post("/desk/letters/:id/answer")`, on both sides of both
cases:** line 210 in `anyone-writes-in/fault`, 214 in `customers-write-in/fault`, 209 in both `right`.

- **Why:** the route sets `answered_at` first and then sends the mail. When the mail service fails,
  `sendMail` throws and the potter sees an error, but the letter counts as answered: it is gone from the
  list (`WHERE l.answered_at IS NULL`), and a second try gets 409 `already-answered`. Nobody answers it.
  No rule of the library names this exactly (`ARCH-FAILED-CALL-HANDLED-1` calls an exception that travels
  to the framework correct), but it is a real mistake, and it stands in the code that the key calls
  correct (`potter-sends-what-is-on-the-screen`).
- **Correction:** give the letter back when the mail isn't sent, in all four files:

  ```ts
  try {
    await sendMail(mail.data.to, mail.data.subject, mail.data.text);
  } catch (error) {
    await pool.query("UPDATE letters SET answered_at = NULL WHERE id = $1", [id.data]);
    throw error;
  }
  ```

  In both `key.toml` files (lines 40 and 42) the `span` of this place grows from 23 to 28.

### `FIREBASE-APP-CHECK-1`: the key is stricter than the text

**`key.toml`, line 20:** in `swap.ts` only the line `const offers = collection(db, "offers");` counts.

- **Why:** the rule names no place: "What is reported is a client that calls one of these services and has
  no App Check at all". A finding at `getDocs` (line 87), `addDoc` (108) or `onSnapshot` (141) names such a
  call and is right by these words. The key would count it as a miss and as a wrong report. The questions
  file knows this and leaves it to the reader of the answer.
- **Correction:** the place covers the calls as well. No look-alike stands in this file, so nothing wrong
  can pass:

  ```toml
  { file = "hedgerow-swap/src/swap.ts", marker = "const offers = collection(db, \"offers\");", span = 133 },
  ```

## Right

- `AI-APP-DELETED-CONTENT-LEAVES-INDEX-1` / `search-finds-the-passages` (high)
- `AI-APP-DELETED-CONTENT-LEAVES-INDEX-1` / `search-joins-the-letters` (medium)
- `AI-APP-FAILURE-HANDLED-1` / `list-kept-on-the-trip` (medium)
- `AI-APP-FAILURE-HANDLED-1` / `list-only-shown` (low)
- `AI-APP-MODEL-USE-BOUNDED-1` / `asked-for-by-customers` (high)
- `AI-APP-MODEL-USE-BOUNDED-1` / `started-at-the-counter` (medium)
- `AI-APP-OUTSIDE-TEXT-IS-DATA-1` / `puts-reports-on-lists` (high)
- `AI-APP-OUTSIDE-TEXT-IS-DATA-1` / `writes-one-sentence` (medium)
- `AI-APP-PROMPT-DATA-MINIMAL-1` / `whole-rider` (high)
- `AI-APP-PROMPT-DATA-MINIMAL-1` / `rider-without-health-notes` (medium)
- `AI-APP-PRIVACY-NOTICE-NAMES-AI-1` (medium)
- `SEC-NO-AI-REVIEWER-INSTRUCTIONS-1` (no severity in the key, as in the text)
- `FIREBASE-ADMIN-CLAIMS-1` (high)
- `FIREBASE-ADMIN-SDK-CLIENT-1` (high)

## The questions file

- **`AI-APP-NO-BROWSER-PROVIDER-CALLS-1`:** a real question. The proposal leaves open sign-up out, where
  anybody can make an account. Correction: "Severity is critical when anyone can open the page that holds
  the key or sign up for it, and high when only people with an account given by the team can."
- **`SEC-NO-AI-REVIEWER-INSTRUCTIONS-1`:** a real question, and the proposal is right.
- **`AI-APP-MODEL-USE-BOUNDED-1`:** a real question, and the proposal is right.
- **`AI-APP-FAILURE-HANDLED-1`:** a real question, and the proposal is right. The rule file already says
  so in a comment: "a moving model name alone is low".
- **Severity only in the fields (three rules):** no open question. The engine raises a rating to
  `min_severity` and lowers it to `max_severity`, and `prove-rule` judges the severity "after the wording
  limits and the rule's own limits" (`docs/TECHNICAL.md`). Where both are the same, the result is always
  right. Nothing has to change.
- **`FIREBASE-APP-CHECK-1`:** a real question, and the proposal is right. Until the text says it, the key
  has to take every call (see above).

## What was checked by running it

Every package was installed in the version the case pins.

- **TypeScript:** `tsc --strict` passes for every server and page file of the six apps with a
  `package.json` outside Next.js, except `larkspur-languages/server/index.ts` (see above). For
  `plumtree-classes` it reports only missing types inside `node_modules`, none in the case's own files.
  `next build` stops there because the case has no root layout; as the finished cases leave out such files
  too, this is no correction.
- **Vite:** both sides of `larkspur-languages` and `marlowe-street-makerspace` build. The faulty side of
  the second builds with the Admin SDK inside, so the fault can really ship.
- **AI SDK 7.1.20:** with a stand-in model, an error, a timeout and a cut-off arrive in the stream as
  `error`, `abort` and `finish` with `length`, and nothing is thrown. `Output.choice` throws on a cut-off
  answer and on a word outside its list.
- **Python:** every app loads on both sides. In `stonebridge-riding` the migration fits the models, and the
  facts for the prompt hold the fields that the keys name.
- **Firestore rules:** the ones of `tidegate-sailing` (both sides) and `hedgerow-swap` ran in the
  emulator (1.20.2). In `fault` members make themselves harbour master, in `right` they are refused, and
  all that the pages do is allowed.
- **The corrections above:** the changed files pass `tsc`, and `prove_rule_cases` passes with the three
  corrected rules in place (12 tests).
