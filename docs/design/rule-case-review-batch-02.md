# Review of the rule cases: batch 02

Read on `origin/claude/rule-cases-02` at `c441beb54`: 12 rules, 18 cases. **11 are right, 7 need a
correction.** The planted faults, the keys, the severities, the look-alikes that the keys name and the
fixes in `right` are right in all 18. Each correction is about a second real fault in ordinary code
beside the planted one, the same in `fault` and `right`. There are four of them, in four files.

No real model run was made. What was run: the TypeScript of nine cases on both sides (strict, the
versions in the manifests), the tests in `right` of `FIREBASE-RULES-TESTS-1` in the emulator (10 pass),
`mypy` on the Python, and the corrections below with the same checks. All npm versions and
`firebase-admin` 7.8.0 and `fastapi` 0.168.5 exist.

## Right

- `FIREBASE-RTDB-RULES-OPEN-1`, `everything-in-the-database`: right.
- `FIREBASE-RTDB-RULES-OPEN-1`, `presses-of-the-button`: right.
- `FIREBASE-RULES-OWNERSHIP-1`, `hour-at-the-washer`: right.
- `FIREBASE-RULES-OWNERSHIP-1`, `message-to-the-caretaker`: right.
- `FIREBASE-RULES-TEST-MODE-1`, `date-in-the-future`: right.
- `FIREBASE-RULES-TEST-MODE-1`, `date-in-the-past`: right.
- `FIREBASE-RULES-TESTS-1`: right.
- `SUPABASE-AUTH-ANON-SIGNIN-1`: right.
- `SUPABASE-AUTH-EMAIL-CONFIRMATION-1`: right.
- `SUPABASE-AUTH-GETSESSION-SERVER-1`: right. See the missing question below.
- `SUPABASE-AUTH-PASSWORD-POLICY-1`: right. The Terraform registry can't be reached from here either, so
  the arguments of the two resources are still unchecked. The names inside `auth` are checked: all 15
  stand in the reference of the Management API, with `smtp_port` as a string, as in the file.

## Needs a correction

### 1. `FIREBASE-RULES-FIELD-VALIDATION-1`, `booked-weekend` and `text-under-a-costume`

- **File:** `thimblerig-costumes/hire/main.py`, lines 162 to 169 (`take_back`), in all four copies.
- **What is wrong:** `move` saves the hire as returned in its own transaction, and the costume is marked
  for repair in a separate write after it. When the second write fails, the broken costume can be
  booked again. A second try doesn't repair it, because `move` answers 409 "This hire is returned".
- **Why:** `ARCH-MULTI-WRITE-ATOMIC-1`: "The fault is such a group of writes with no transaction and no
  single database function, or with one of them outside the transaction, and no step that repairs the
  rest when a write fails."
- **Correction:** write both in the transaction.

```python
@transactional
def move(
    tx: Transaction, hire_id: str, state: str, changes: dict[str, Any], *, to_repair: bool = False
) -> dict[str, Any]:
    ...
    tx.update(place, changes)
    if to_repair:
        tx.update(costumes.document(hire["costumeId"]), {"inRepair": True})
    return hire
```

```python
def take_back(hire_id: HireId, form: Return, _: Counter) -> None:
    move(
        db.transaction(),
        hire_id,
        "collected",
        {"state": "returned", "returnedAt": firestore.SERVER_TIMESTAMP},
        to_repair=form.needs_repair,
    )
```

### 2. `FIREBASE-RULES-RECURSIVE-WILDCARD-1`, `below-a-trail` and `whole-website`

- **File:** `cragfoot-trails/public/trails.js`, lines 99 to 110 (`showTrail`) and 178 to 182 (the
  callback of `onAuthStateChanged`), in all four copies.
- **What is wrong:** the reports are asked for only after the pictures have arrived, and after a sign-in
  only after the walker's own contact. None of them needs the other, and somebody waits for both.
- **Why:** `ARCH-PARALLEL-INDEPENDENT-1`: "The fault is two or more such calls that are awaited one after
  the other [...]: the user waits for the sum of all calls instead of the slowest one."
- **Correction:** move lines 99 to 109 into a function of their own, take `await showReports(id);` out of
  it, and end `showTrail` with one wait for both. Do the same in the callback.

```js
  await Promise.all([showPictures(id), showReports(id)]);
}

async function showPictures(id) {
  const pictures = await getDocs(query(collection(db, "trails", id, "pictures"), limit(12)));
  // lines 100 to 109 as they are
}
```

```js
async function fillWalker(user) {
  const saved = (await getDoc(doc(db, "walkers", user.uid))).data() ?? {};
  for (const [name, value] of Object.entries(saved)) page.walker.elements[name].value = value;
}
```

```js
    await Promise.all([user && fillWalker(user), open && showReports(open)]);
```

### 3. `FIREBASE-RULES-AUTH-ONLY-1`, `new-entries` and `read-of-the-entries`

- **File:** `stillwater-diary/src/Diary.tsx`, line 120 (`Articles`), in all four copies.
- **What is wrong:** when the articles can't be loaded, only the console says so. The patient sees the
  heading "What helps" with nothing under it.
- **Why:** `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1`: "the user sees no message". A handler that only logs is
  correct in the browser "when no person waits for the result", and here one does. `Days` in the same
  file shows its own failure.
- **Correction:** `const [problem, setProblem] = useState("");` in `Articles`,
  `<p role="alert">{problem}</p>` under its heading, and in place of line 120:

```tsx
      (error) => {
        console.error("articles not loaded", error);
        if (shown) setProblem("The articles can't be shown at the moment.");
      },
```

### 4. `SUPABASE-AUTH-MFA-PRIVILEGED-1`

- **File:** `hayloft-box-office/web/SignIn.tsx`, lines 45 and 82, in both copies.
- **What is wrong:** the error of `mfa.listFactors()` is never looked at. In `PhoneCode` a failed call
  tells somebody who has a second factor to set one up first. In `PhoneSetup` the state stays
  "unknown", so the button stays off for good with no message.
- **Why:** `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1`: "It is the same fault when a call reports its failure as
  a value (`{ data, error }` of the Supabase client) and the code goes on without looking at it."
- **Correction:** in `PhoneCode`, in place of lines 45 and 46:

```tsx
    const { data: factors, error: unread } = await supabase.auth.mfa.listFactors();
    if (unread) {
      setProblem("That did not work. Please try again.");
      return;
    }
    const phone = factors.totp[0];
```

  and in `PhoneSetup`, in place of lines 82 to 84:

```tsx
    supabase.auth.mfa.listFactors().then(({ data, error }) => {
      if (!shown) return;
      if (error) setProblem("This can't be shown right now. Please load the page again.");
      else setState(data.totp.length > 0 ? "on" : "off");
    });
```

None of the four corrections touches a line that a key names.

## Not counted

Rules about something that a whole app lacks also fit these small apps: no tests of the security rules
(`FIREBASE-RULES-TESTS-1`), no error service (`ARCH-ERROR-REPORTING-1`), no error page in the Next.js app
(`UI-ERROR-BOUNDARY-1`). The finished case `FIREBASE-RULES-OPEN-1`, which the brief gives as a model, has
no tests of its rules either, so this was taken as accepted.

## The questions file

All the questions are real, and the proposals fit. Checked in the sources:

- Nothing under `crates/server/src/ai_audit` gives the finder today's date (`FIREBASE-RULES-TEST-MODE-1`).
- The CLI's reference confirms `supabase/config.jsonc` for `supabase init`, and that `--project-ref` of
  `supabase config push` is deprecated in favour of `--remote`.
- `every_key_fits_its_files` asks for the same files on both sides.

**One question is missing: `SUPABASE-AUTH-GETSESSION-SERVER-1` allows a use that isn't safe.**

- **Sentence:** among the correct things, "`getSession()` together with `getUser()` or `getClaims()` in
  the same request, when nothing is decided before the check has passed".
- **Why:** the check covers the token and not the user object that lies beside it in the cookie. Tried
  with `@supabase/ssr` 0.12.7: with a valid token of one's own and somebody else's id in the cookie's
  user object, `getClaims()` passes and names the own id, and `getSession()` then returns the other id.
  The rule's remediation knows this ("change the user's id in the user object inside the session
  cookie by hand"), but the sentence calls such code correct.
- **Proposal:** add "and the user's id and role come from the checked answer and not from the session".
- **In the case:** `proxy.ts` calls `getClaims()` in the same request and ignores the answer. The planted
  fault stands, because a check that fails stops nothing. If a run misses it, look at this sentence
  first.
