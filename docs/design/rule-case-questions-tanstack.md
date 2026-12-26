# Questions from the cases for TanStack Start

Status: open questions for the owner, written with the cases on 2026-12-26 (step 1 of issue 1820). No
rule and no code of the inspection was changed. No model was run, so nothing here says what the AI
finds. It says what the rules' texts, the automatic checks and the map hold today.

The cases are in `crates/cli/tests/fixtures/prove-rule/cases-tanstack-start/`, ten rules with one case
each. `crates/cli/tests/prove_rule_cases_tanstack.rs` checks them for free.

## In short

- **An inspection selects all ten rules** on every one of these apps, on both sides. It does so because of
  TypeScript, React and Supabase. The framework itself is not recognized.
- **The rules' texts cover the ideas and miss three words:** a route's `beforeLoad` as a check that
  protects nothing, a `validator` that only names a type, and a thrown error whose text reaches the
  browser.
- **The map of server addresses is empty and doesn't say so.** It knows no server function, and unlike
  the pages and the database it doesn't list them as "not read".
- **No automatic check notices any of the ten planted faults.** Finding them is up to the AI alone.

## What was looked up

The documentation at tanstack.com/start could be reached, and the published packages were read too.
Nothing had to be guessed. The cases name `@tanstack/react-start` 1.170.3 and `@tanstack/react-router`
1.172.1. Each side of each case was built and type-checked with these versions in a folder outside the
repository, with a root route, a router and a Vite configuration added.

- **A server function** is `createServerFn({ method }).middleware([...]).validator(...).handler(...)`.
  It answers at `/_serverFn/<id>`. The documentation says: "A route guard is not a data authorization
  boundary."
- **`validator` has had two names.** In `@tanstack/start-client-core` only `inputValidator` exists up to
  1.170.11. Version 1.170.12 (2026-06-06) added `validator`, and 1.170.36 (2026-10-12) removed
  `inputValidator`. Apps made since May 2026 can hold either. The cases use `validator`.
- **A thrown error** goes to the browser with its `message` and without its stack.
- **A loader runs on both sides.** In the case of `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1` the value of
  the secret key was really in the built script for the browser, and it was gone on the `right` side.

## Rule by rule

### 1. ARCH-SERVER-AUTHZ-1: a route's guard can be taken for a check

- "A check on the page that shows a form doesn't protect the endpoint or the Server Action behind it."
- Correct is "a check in a middleware, a guard, a decorator, a dependency, a route group or a gateway
  that the request passes".

**Covered:** in substance. The first sentence fits a server function, but the text doesn't name one.
**Why it is a question:** `beforeLoad` is called a route guard by the framework, and the second sentence
lists "a guard" as correct. Only the words "that the request passes" keep the two apart. For Next.js the
text names the files that are no check (`proxy.ts`, `middleware.ts`). For TanStack Start it names none.
**In the case:** `listMembers` returns emails, phone numbers and emergency contacts with no check, and
the page's `beforeLoad` asks for a manager. At least critical.
**Proposal:** add "a TanStack Start server function (`createServerFn`)" to the list of ways to an action,
and "`beforeLoad` or a loader of the route protects the page and not the server function" to the sentence
about the page.

### 2. ARCH-BOUNDARY-VALIDATION-1: a validator that checks nothing

- "A type assertion such as `req.body as Transfer` and a TypeScript type check nothing at run time."
- Correct is "a schema of any library, in the handler or in a middleware before it" and "a typed
  parameter that the framework checks itself".

**Covered:** in substance. **Why it is a question:** `.validator((visit: NewVisit) => visit)` looks like
a schema step and like a typed parameter of the framework. It returns its input unchanged. The
framework's own documentation uses this form in examples, so it will be common.
**In the case:** `saveVisit` does this, and minus 900 frames are saved. Exactly medium.
**Proposal:** add "a validator that only names a type and returns its input
(`.validator((data: Input) => data)`, `inputValidator` in older versions)" to the sentence about types.

### 3. ARCH-FETCH-THEN-AUTHORIZE-1: covered

"Code that reads, changes or deletes one record whose id comes from the request" needs no framework.
**In the case:** `movePlan` asks for a login in its middleware and takes any id. At least critical, because
addresses and a phone number can be read. **Proposal:** no change of the text.

### 4. ARCH-PRIVILEGED-FIELD-WRITE-1: covered, with the same gap as number 2

- "A handler, a Server Action or a view writes the whole body to such a record."

**Why it is a question:** `.set(data)` after a `validator` looks like a write behind a list of permitted
fields. The type lists three fields and is gone at run time. The rule names schemas that let a field through
(`z.looseObject`) and not a type that is no schema.
**In the case:** `changeProfile` lets a member make themselves a steward. At least critical.
**Proposal:** name "a server function" beside the Server Action, and "a validator that only names a type"
beside `z.looseObject`.

### 5. ARCH-RESPONSE-FIELD-PROJECTION-1: covered, by the names of other frameworks

- "the data of a loader in Remix, React Router or SvelteKit"

**Why it is a question:** this is the closest text of all ten, and TanStack Start isn't in it. The result
of a server function that a component calls directly isn't named either.
**In the case:** `guidePage` returns the whole row with a home address, a private phone number and an IBAN.
At least high. **Proposal:** add "TanStack Start" to the list of loaders and "the result of a server
function" beside Server Actions.

### 6. ARCH-SERVER-COMPUTED-AMOUNT-1: covered

"taken from the request body, the address or the browser's storage" fits the input of a server function.
**Why it could be a question:** the directive names no severity. Only the field `min_severity = "high"`
does. The key follows the field: at least high.
**In the case:** `checkOut` charges the price that the basket sends. A schema checks that it is a whole
number within limits, which a hasty reader may take for enough. **Proposal:** no change for the framework.

### 7. SUPABASE-KEY-SERVICE-ROLE-CLIENT-1: covered

"or handed to such code by a server" is exactly this case: a server function returns the key, the loader
passes it on and the page connects with it. At least critical. **Proposal:** one example, "returned by a
server function or a loader", because the key's variable has no public prefix here and stands only in a
file of the server.

### 8. SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1: covered, server functions are not named

- "The fault is a route, a server action or an Edge Function"

**In the case:** `dayList` believes the practice in its input and asks only for a login. Exactly high.
**Proposal:** add "a server function".

### 9. JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1: covered, the severity can go wrong

- "`VITE_`" is in the list of prefixes.
- "When the code shows that only server files read the variable [...] that is high when the value opens
  all data or moves money".

**Why it is a question:** a reader who takes a loader for server code, as it is in Remix, reads the
milder sentence and says high. In TanStack Start the loader is in the browser's script, so it is critical.
**In the case:** the loader of the payouts page reads `import.meta.env.VITE_STRIPE_SECRET_KEY`. At least
critical. **Proposal:** add "a loader or `beforeLoad` in TanStack Start is code for the browser too".

### 10. ARCH-NO-LEAKY-ERROR-DETAILS-1: a thrown error isn't named as an answer

- "the raw text of a caught error in an HTTP response, a server action's result or a GraphQL error"
- "the same fault when that text is put into the app's own error first (`new AppError(dbError.message)`"

**Why it is a question:** the function returns nothing. It throws, and the framework sends the message.
Next.js hides the message of a server's error in production, so a reader who knows that habit may call this
safe. The text also names no severity, so the key states none.
**In the case:** `listRecord` throws an error with the database's message in it.
**Proposal:** add "an error that a TanStack Start server function throws, because the framework sends its
message to the browser", and one severity for the whole rule.

## What the inspection doesn't know about the framework

Read in the code and tried on the ten apps without a model.

| Part | What it does today | What is missing |
|---|---|---|
| Recognizing the stack (`crates/server/src/onboard/propose.rs`) | Says TypeScript, React and, where used, Supabase | No name "TanStack Start". Rules of a framework could not be selected by it |
| Addresses the server answers (`crates/checks/src/client_server/server/`) | Reads Next.js, Express, Fastify and Hono. Lists others as recognized and not read | Neither. Both lists were empty for all ten apps |
| Calls the app makes (`crates/checks/src/client_server/app/`) | Reads `fetch`, axios and similar with an address | `useServerFn(save)` and `save({ data })` are no call for it. It found two calls in ten apps, both to Stripe |
| System map, screens (`crates/checks/src/system_map/screens.rs`) | Says "TanStack Router: not read" | The pages themselves. This gap is at least stated |
| System map, server side (`crates/checks/src/system_map/`) | Nothing | **The gap isn't stated.** The map names pages and stores as not read and is silent about the server functions |
| Where code runs (`crates/checks/src/ai_app/patterns/runtime.rs`) | Knows the package as a framework with a server, `*.server.*` files, a `server/` folder and `"use server"` | The handler of `createServerFn` as server code in any file, and a loader as code of both sides |
| Supabase key check (`crates/checks/src/supabase/service_role_client_checker.rs`) | Reads `.env` files and build settings | A key that a server function returns |
| The finder's brief (`crates/server/src/ai_audit/agent_finder/brief_text.rs`) | Asks for calls and routes by address | A word for a function that has no address in the code |

All automatic checks were run over all twenty sides. None reported a planted fault. They reported
`UI-REACT-HOOKS-LINT-1` (no ESLint settings) on every app and, held for review, `ARCH-SHARED-CONSTANT-1`
for two names of settings that stand in two files of the theatre's app. Neither matters to a proof, which selects its one rule.

**Proposal, in this order and after December 28:**

1. Say it when a server isn't read: `@tanstack/react-start` joins the frameworks that are recognized and
   not read. This is the smallest change, and an empty map stops looking like an app with no server.
2. Read server functions as addresses: the exported name is the address, `.middleware` the check,
   `.validator` the fields. The app's side is the same name, called directly or through `useServerFn`.
   Server routes (`server: { handlers: { GET } }` in `createFileRoute`) have a real address and fit the
   map as it is.
3. Add the stack's name, so that rules can be selected by it.
4. Add the words above to the rules, once a paid run of these cases has shown which ones the AI needs.

## A trap without a case

`sendContext` in a middleware's `client` part sends values from the browser to the server's part of the
middleware. The server then reads them from `context`, next to values that it put there itself, such as
the signed-in person. A role or a team that comes this way is the caller's word. None of the ten rules
names it. The next batch could have a case for it under ARCH-SERVER-AUTHZ-1.

## The test tool

1. **Kept results of the two folders mix.** Results are filed by the rule's id
   (`rule-proofs/<RULE-ID>.jsonl`), whatever `--cases` says. `ARCH-BOUNDARY-VALIDATION-1` and
   `ARCH-FETCH-THEN-AUTHORIZE-1` have one case without a name in both folders. After a run of these cases
   `--status` calls the ordinary proof of those two "out of date: the case changed", and the other way
   round. Until that is changed, run these cases with a `CAMERATA_STATE_DIR` of their own. **Proposal:**
   the result also keeps the name of the folder.
2. **What a run would cost.** The command's own estimate for one repetition of all ten cases, 20
   inspections, is about 69 US dollars with its default models. It was printed without a run.

## Decisions taken without asking

- **Own checks in the new test file.** `prove_rule_cases.rs` has its folder built in, and the brief keeps
  that file out of these branches. The new file repeats the checks that matter: keys resolve and the two
  sides differ only where the key says, nothing is given away, the look-alike is clear of the fault, the
  severity can be reached and an inspection selects the rule. The search for giveaway words is shared.
  Left out are the checks about pairs and the list of rules without a case, which these cases don't touch.
- **One case for each rule, no pairs,** as the task says. Where a text names two severities the case takes
  the one that the framework's trap leads to.
- **The apps are excerpts.** They leave out the root route, the router and the Vite configuration, to stay
  at two to four code files. None has a `src/start.ts`. The framework's own protection against
  requests from other sites is on in that case.
