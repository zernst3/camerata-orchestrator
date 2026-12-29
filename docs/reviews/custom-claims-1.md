Cloud review (custom claims)
Head: 47ac9bd33bcbd5989350c5e9134d7791330b78ae
VERDICT: CHANGES

**The new check is right in its core and changes no other row of the rule. Two small repairs should
come first: an admin check that the file loads with `const requireAdmin = require("./requireAdmin")`
isn't recognised and gives a wrong row, and the id is lost behind `safeParse`, the most usual way to
read input with a schema. I tried both, each is a line or a few words. A person who gives themselves
rights with claims from the request stays silent. I think that is right for this rule, but no other
rule names it either (question 3).**

Read: the whole change against its parent 318927cae, `functions.rs`, `functions_checker.rs`, the text of
the rule and the rules next to it. Not read: the join with the landing batch.

Paths are in `crates/checks/src/`. The examples are short and made-up code: 160 small function packages,
83 that should give a row and 69 that should not, plus 8 for question 3. No model was run.

## Your questions

**1. Missed.** 50 of the 83 are found. Found are all the plain ways: a variable, destructuring (also in
the parameter list and nested), `Schema.parse`, `parseAsync`, `JSON.parse(req.body)`, a helper as a
function or an arrow function (also two in a row, with an object as argument or with the whole request),
v1 with `region`, `onCall` and `onRequest`, `getAuth()`, `admin.auth()`, `const auth = getAuth()`, a
tenant's auth, `Promise.all` with a list or `map`, a loop, a lookup by email with `await` or `then`, `cors`
around the handler, a router in another file and an admin check behind the write.

| Not found | Grade |
|---|---|
| `safeParse(...).data`, `schema.validate(...)` (Joi, Yup) | must fix 2 |
| `await isAdmin(request);` with the answer unused | Later 1 |
| the answer only logged, stored and never read or used for something else, `if (await isAdmin(request)) return`, `requireAdmin(request).catch(() => null)` | Later 1 |
| a check under a condition without braces, after `&&` or in another `case` of a `switch` | Later 1 |
| `ids.split(",")`, `slice`, `Object.entries(...)`, `[...new Set(...)]`, `getUsers([...])` | Later 3 |
| own validator in the same file that gives the input back | Later 3 |
| v1 with one parameter that isn't called `data`: `(payload) =>`, `({ uid, role }) =>` | Later 3 |
| a method of a class, a helper in another file | Later 3 |
| `const { setCustomUserClaims: give } = getAuth()`, `.bind(auth)` | Later 3 |
| Express: `asyncHandler(async (req, res) => ...)`, a handler imported from another file | Later 3 |
| the id from a header, the path or `rawBody` | Later 3 |
| a function called `toggleAdmin` | older, Later 5 |

All of these were silent before the change too, so nothing got worse.

**2. False alarms.** 50 of the 69 are silent, 19 give a row. Silent are: the caller's own id in v1 and
v2 and over HTTP, also from a token in the body; a claim, a document read by the caller's id, a comparison
of the two ids; an imported helper, one from a namespace and one in the same file that reads
`request.auth`; `adminOnly(...)` and `withAdmin(...)` around the handler; `authPolicy` with a claim or a
function; `requireAdmin` on an Express route; a private `invoker`; triggers for accounts and documents, a
schedule, a task queue, a script, test files, a new account, a fixed id, a comment and a text.

I wrote the packages a second time with a Firestore write in place of the claims. **All 19 give
a row there too**, before and after this change. So the new check is nowhere stricter than the old one, and
in 18 more cases it is quieter. The 19:

- an admin check that the file loads or makes under a name (4): must fix 1
- a shared secret or a key in a header (2), a role helper such as `requireRole(request, "admin")`, also
  around the handler (2), `getCaller(request)` and then `caller.role` (1), the check gets the header and not
  the request (1), `app.use(requireAdmin)`, also with a path, or a list of guards on the route (3), a helper
  in the same file whose parameter has another name than `request`, `req`, `context` or `ctx` (2):
  the measure of the rule as it is, Later 2
- a method or function of the same name on something else (3) and an inner name that hides the outer (1):
  rare, Later 4

**3. The caller's own id with claims from the request: silent, and I think rightly here.** Silent are
`setCustomUserClaims(me.uid, { admin: req.body.admin })` behind `verifyIdToken`, the same with
`request.auth.uid` in a callable, with `authPolicy: isSignedIn()`, and a sign-up that copies `role` from
the form onto the new account. No mechanical check reports it. By text:

- FIREBASE-FUNCTIONS-AUTH-1 asks who is calling. This function knows it, and the record is the caller's.
- FIREBASE-ADMIN-CLAIMS-1 is about roles in documents. Its text calls a custom claim correct because
  "only a server can set" it. A reviewer who reads that may even pass this code.
- ARCH-PRIVILEGED-FIELD-WRITE-1 is the right home: "takes the role, the plan or the owner from the request
  and checks only the login", high, or critical when anyone can become an administrator. It is judged by
  the AI review only, and it doesn't name `setCustomUserClaims` or custom claims as such a write.

What I think is right: keep it out of this rule. The title doesn't fit, and medium is too low for "anyone
becomes admin". Name the call in ARCH-PRIVILEGED-FIELD-WRITE-1 in a change of its own, with a new
version of the text and both examples as cases (own id behind a login, sign-up with a role). A mechanical
finder can come after that: the reader in `claims.rs` already follows values, it would only have to look at
the second argument. Fixed claims (`{ plan: "free" }`) and a value picked from a fixed list of harmless ones
must stay silent.

The neighbour case, a signed in person who gives rights to somebody else, is silent in a callable that
reads `request.auth` and in every package that has a `verifyIdToken`. The design text says so for callables
and gives the reason. It is the same measure as for other writes. It is also the most dangerous
form that stays silent, so the sentence in ARCH-PRIVILEGED-FIELD-WRITE-1 should cover it as well.

**4. No other finding changes.** The rows, with their whole text, are the same before and after the change
for the 11 rows in the 9 function packages among the repository's test cases, and for my packages with
a Firestore write instead of the claims. A function that writes anything else keeps its sentence. The one
new kind of row beside an old write is meant: `authPolicy: isSignedIn()` with claims for a person of the
request. The text of the rule, its version and its severity are untouched, no file under `crates/rules`
changed. New rows are medium and held for review.

## Must fix

**1. An admin check that is loaded or made under a name counts as "has a body in this file"**
(`firebase/claims.rs:222`).

```js
const requireAdmin = require("./requireAdmin");
exports.give = functions.https.onCall(async (data, context) => {
  await requireAdmin(context);
  await admin.auth().setCustomUserClaims(data.uid, { admin: true });
});
```

Result: a row that says "never checks `request.auth`, so an unauthenticated client can call it". That is
wrong, and it breaks the change's own condition, because the body stands in another file. The same with
`require("./guards").requireAdmin`, with `const isAdmin = require("./isAdmin")` and with
`const requireAdmin = guards.role("admin")`. With `const { requireAdmin } = require("./guards")` it is
silent, but only because the pattern is stored as the name. Files in this style are common in older
functions.

Reason: `decls` holds every variable with a value, not only functions. Fix: ask whether the declaration is a
function, `!self.decls.get(name).is_some_and(|d| is_function_node(*d))`, with a test for `require` with and
without braces. Tried: the four cases become silent, a `requireAdmin` whose body stands in the file and asks
nothing keeps its row, and all 278 Firebase tests pass.

**2. The id is lost behind `safeParse`** (`firebase/claims.rs:34`).

```ts
const parsed = Schema.safeParse(request.data);
if (!parsed.success) throw new HttpsError("invalid-argument", "Check the input");
await getAuth().setCustomUserClaims(parsed.data.uid, { admin: true });
```

Result: no row, while the same function with `Schema.parse` gives one. An endpoint that wants to answer with
400 uses `safeParse`, so this is the usual form and not a rare one. Fix: add `safeParse` and
`safeParseAsync` to `PASSES_ON`, and `validate` for Joi and Yup, with a test. Tried: the four cases are found
(callable and HTTP with Zod, Joi, Yup), and no other of the 160 changes.

## Later

1. **A check whose answer nobody uses** (`claims.rs:215`). `await isAdmin(request);` as a statement of its own
   makes the function silent. For names that start with `is` or `has` a statement of its own is no check. I
   tried this too: it needs a few lines, finds the case and changes no other. It would fit well into the same
   commit. The rest of that row (answer logged, inverted, caught, `&&`, `if` without braces, `switch`) is rarer
   and can wait.
2. **More admin checks**: `requireRole(request, "admin")`, `app.use(requireAdmin)` and a list of guards on the
   route. Better in one step for all writes of the rule, because the Firestore write has the same rows.
3. **More ways of the id**, in the order in which I would expect them in real code: `split` and `slice`,
   `asyncHandler(...)` around a route, a handler from another file, v1 with `({ uid, role }) =>`, an own validator
   in the file, `Object.entries`, `getUsers`, a class method, the renamed method.
4. **A method of the same name** on an object of the file, or a function with that name in the file, counts as
   Firebase's. Names have no scope: `rows.map(({ uid }) => ...)` with an outer `uid` from the request gives a row.
   Both are rare.
5. **Older, not from this change:** the exempt names in `functions.rs` contain `og` as a part of a word (line 990),
   so `toggleAdmin`, `log...` and `catalog...` never get a row, for no kind of write.
6. **Time on a file that is made to be slow** (`claims.rs:168`). Helpers that all call each other are read again on
   every way. In an optimized build 10 of them take under half a second, 20 take 6 seconds, and with 40 (a file
   of 24 KB) I stopped after a minute. The file has to contain the word `setCustomUserClaims`. No ordinary
   file did this. Keeping what was already read (helper and names) would end it.

## How this was checked

- The Firebase tests at this commit: 278 passed, none failed. With the new reader switched off, 6 of the
  author's 12 new tests fail. The other 6 say what must stay silent. Format and clippy are clean for the crate's library.
- 160 packages run with a small program over the checker, before and after the change, and again with a
  Firestore write in place of the claims. Rows compared with their whole text.
- Both must-fix repairs and Later 1 were built together in a scratch copy, then the tests and all packages ran
  again. Nothing of that is in the repository.
- Not run: the server's tests, a full scan, any model. How the AI review judges question 3 is therefore read
  from the text of the rules and not measured.
