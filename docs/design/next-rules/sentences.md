# Sentences for existing rules

Drafts for review. No rule in the library is changed. Each change names the file, the field and the
number of options in which the same text stands (**Places**), then the text before, the new text and the
text after. Between them stands one space in the file. Where a change replaces words, they stand under
**Taken out**. In the file each `"` inside a directive is written as `\"`. A rule that gets a change goes
up by one version.

The changes were applied to a copy of the library outside the repository, by a script that stops when a
text before or after isn't found exactly as often as stated.

## AI apps

### ORCH-NEW-PATH-TESTS-1: a prompt that decides is logic too (subject A3)

The rule already reports logic about money, access or stored data that no test reaches. A prompt that
decides about them is such logic, and today nothing says so.

**File:** `crates/rules/principles/agentic/orch-new-path-tests-1.toml`
**Field:** directive of the three options that are no fault
**Places:** 3

Text before:

```text
A project without any tests has this fault once and not once for each function.
```

New:

```text
A prompt whose answer decides about money, access or stored data is such logic too, because other words or another model change the decision. A test that replaces the model with a prepared answer runs the code around the prompt and not the prompt. Saved examples with the decision that is expected for each do run it, when a test, a script or an evaluation tool sends them to the real model, also when somebody has to start it by hand. All such prompts of the app are one problem. A prompt that only writes a text for people, or whose answer a person confirms, needs no examples. When the code shows that examples are kept at an outside service, the answer is "not determined".
```

Text after:

```text
These are correct and not a fault: a test at any level that runs the path,
```

**File:** `crates/rules/principles/agentic/orch-new-path-tests-1.toml`
**Field:** remediation of all four options
**Places:** 4

Text before:

```text
never live data, a real card or a real key. When a new test shows that the code is wrong today,
treat the repair as a change of its own: customers may rely on the present result, and rows that
were stored with it may need a correction after a backup. A check of the coverage of changed lines
can follow later, first as a warning. Verify on your own machine by turning the decision around
```

Taken out:

```text
(such as `<` into `>`), confirming that the new test fails and undoing the change.
```

New:

```text
(such as `<` into `>`), confirming that the new test fails and undoing the change.
For a prompt, save twenty or more real examples without names and with the decision you expect,
unusual ones and ones that must be refused included. Send them to the real model with a script or a
test that is off by default, because each run costs a little, and write down how many must be
right. Run it whenever the prompt or the model changes. Verify by taking one rule out of the
prompt: the number of right decisions drops below your limit.
```

Text after:

```text
"""
```

**File:** `crates/rules/principles/agentic/orch-new-path-tests-1.toml`
**Field:** sources, after the last one
**Places:** 1

Text before:

```text
title = "Software Engineering at Google, chapter 11, Testing Overview: test everything that you don't want to break; code coverage can point to untested code and doesn't replace thinking about behaviors"
```

New:

```text
[[sources]]
url = "https://developers.openai.com/api/docs/guides/evaluation-best-practices"
title = "OpenAI: Evaluation best practices: evaluate early and often and run evals on every change"

[[sources]]
url = "https://platform.claude.com/docs/en/test-and-evaluate/develop-tests"
title = "Claude: Define success criteria and build evaluations: test cases from the real task, with its unusual cases, graded automatically where possible"
```

Text after:

```text
[decision]
```

### ARCH-BOUNDARY-VALIDATION-1: an answer of a model that code reads as JSON (subject A4)

There is no rule for a malformed example inside a prompt. A wrong comma in an example is no fault as
long as the answer is checked, and the missing check is what this sentence names. The rule has two
options with the same text.

**File:** `crates/rules/principles/api-layer/arch-boundary-validation-1.toml`
**Field:** directive
**Places:** 2

Text before:

```text
`JSON.parse(message.body)` or `csv.DictReader` checks no field.
```

New:

```text
An answer of an AI model that code reads as JSON counts like such a message: `JSON.parse(text) as Invoice` checks no field, and an example of the form in the prompt is no check either. An answer that a library or the provider holds to a schema, such as `Output.object` in the AI SDK, `responses.parse` or `messages.parse`, is checked.
```

Text after:

```text
It is the same fault, and high, when the whole body is written to a record
```

**File:** `crates/rules/principles/api-layer/arch-boundary-validation-1.toml`
**Field:** qualifies
**Places:** 1

Text before:

```text
qualifies = "Applies to code that takes values from a request (body, query, path, headers), a queue message,
```

New:

```text
an answer of an AI model,
```

Text after:

```text
an imported file or a job argument that comes from outside or from users, and stores them
```

## TanStack Start (subject B, issue 1820)

No group of rules and no new rule. Each sentence stands in the general rule that already covers the
idea. What the framework does was read in its own documentation on 2026-12-26:

- "Server functions are API endpoints reachable independently of whichever route renders the calling UI.
  [...] beforeLoad is useful route UX, but it is not the data boundary."
  (https://tanstack.com/start/latest/docs/framework/react/guide/server-functions)
- "Route loaders are isomorphic - they run on both server and client, not just the server."
  (https://tanstack.com/start/latest/docs/framework/react/guide/execution-model)
- "Errors are serialized to the client" (the page on server functions)
- "Anything the client can send, the client can lie about." (the page on middleware, about `sendContext`)
- `.validator((data: { id: string }) => data)` stands as an example in the page on server functions, so
  the form will be common.

ARCH-FETCH-THEN-AUTHORIZE-1 and ARCH-SERVER-COMPUTED-AMOUNT-1 need no change: "a record whose id comes
from the request" and "taken from the request body, the address or the browser's storage" fit the input
of a server function as they stand.

### ARCH-SERVER-AUTHZ-1

**File:** `crates/rules/principles/permissions/arch-server-authz-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
an older version of the API, a GraphQL resolver, a Server Action,
```

New:

```text
a server function of TanStack Start (`createServerFn`),
```

Text after:

```text
a WebSocket message or an endpoint that starts a job for the user.
```

**File:** `crates/rules/principles/permissions/arch-server-authz-1.toml`
**Field:** directive
**Places:** 1

The second sentence decides something that no text names yet and has a case of its own, below
`cases/ARCH-SERVER-AUTHZ-1/`. The other TanStack cases exist already.

Text before:

```text
A check on the page that shows a form doesn't protect the endpoint or the Server Action behind it.
```

New:

```text
In TanStack Start a check in `beforeLoad` or in a loader protects the page and not the server function behind it, which has an address of its own. A role, a team or a user that the client part of a middleware sends along (`sendContext`) is the caller's word, also when the server reads it from `context`, and is no check until the server compares it with the session.
```

Text after:

```text
It is critical when protected data can be read or changed without a login and high when any logged in user can do it.
```

### ARCH-BOUNDARY-VALIDATION-1

**File:** `crates/rules/principles/api-layer/arch-boundary-validation-1.toml`
**Field:** directive of both options that are no fault
**Places:** 2

A function in `.validator` that looks at the fields and throws is a check by hand and stays correct.

Text before:

```text
and Django's `save()` and `objects.create()` run no validators.
```

New:

```text
A validator that only names a type and returns its input checks nothing either, such as `.validator((data: Input) => data)` of a server function in TanStack Start (`inputValidator` in older versions).
```

Text after:

```text
The same holds for a message from a queue,
```

### ARCH-PRIVILEGED-FIELD-WRITE-1

**File:** `crates/rules/principles/permissions/arch-privileged-field-write-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
a policy decides about rows and not about columns.
```

Taken out:

```text
A handler, a Server Action or a view writes the whole body to such a record (`update({ data: req.body })`, `User(**payload)`, `fields = '__all__'`, a schema that lists `role` or one that lets unknown fields through such as `z.looseObject`)
```

New:

```text
A handler, a Server Action, a server function or a view writes the whole body to such a record (`update({ data: req.body })`, `User(**payload)`, `fields = '__all__'`, a schema that lists `role`, one that lets unknown fields through such as `z.looseObject` or a validator that only names a type)
```

Text after:

```text
or takes the role, the plan or the owner from the request and checks only the login.
```

### ARCH-RESPONSE-FIELD-PROJECTION-1

**File:** `crates/rules/principles/api-layer/arch-response-field-projection-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
Removing the field in the browser's code comes too late.
```

Taken out:

```text
This covers REST and GraphQL responses, Server Actions, what a page hands to code in the browser (props of a Client Component or of `getServerSideProps`, the data of a loader in Remix, React Router or SvelteKit,
```

New:

```text
This covers REST and GraphQL responses, the result of a Server Action or a server function, what a page hands to code in the browser (props of a Client Component or of `getServerSideProps`, the data of a loader in Remix, React Router, SvelteKit or TanStack Start,
```

Text after:

```text
inline JSON, a data attribute)
```

### SUPABASE-KEY-SERVICE-ROLE-CLIENT-1

**File:** `crates/rules/principles/supabase/secrets/supabase-key-service-role-client-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
the key itself or its variable in code that runs in the browser or a mobile app,
```

Taken out:

```text
or handed to such code by a server.
```

New:

```text
or handed to such code by a server, such as in the result of a server function or a loader.
```

Text after:

```text
The first browser file that reads such a variable ships the key to every visitor.
```

### SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1

**File:** `crates/rules/principles/supabase/auth/supabase-auth-service-role-bypass-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
so a handler that people outside can call and that uses one checks itself what the caller may do.
```

Taken out:

```text
The fault is a route, a server action or an Edge Function that reads or changes private data
```

New:

```text
The fault is a route, a server action, a server function or an Edge Function that reads or changes private data
```

Text after:

```text
through such a client,
```

### JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1

**File:** `crates/rules/principles/javascript/javascript-public-env-prefix-secret-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
a database connection string, a payment provider's live secret key) and low for any other secret.
```

New:

```text
The loader and the `beforeLoad` of a route in TanStack Start are no server files: they run in the browser too, so a secret that one of them reads reaches every visitor.
```

Text after:

```text
One secret under one name is one problem, however many files read it.
```

### ARCH-NO-LEAKY-ERROR-DETAILS-1

**File:** `crates/rules/principles/api-layer/arch-no-leaky-error-details-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
a stack trace, a query or a path on the server.
```

New:

```text
An error that a server function of TanStack Start throws and nobody replaces is such a response, because the framework sends its message to the browser.
```

Text after:

```text
It shows an attacker how the app is built.
```

**File:** `crates/rules/principles/api-layer/arch-no-leaky-error-details-1.toml`
**Field:** directive
**Places:** 1

A separate decision and not about TanStack Start: today the text names a severity only for the
log ("one low finding"), so each reader picks one for the response. One severity for all of them is the
proposal of issue 1820. The owner can take the sentence above without this one.

Text before:

```text
because a staging build or an unset variable leaks.
```

New:

```text
Such a response is medium, whichever text it shows.
```

Text after:

```text
The server's log gets the error's code, the name of the constraint and the stack.
```
