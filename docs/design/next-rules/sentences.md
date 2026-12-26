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

## Who has administrator rights (subject C3)

### ARCH-RESPONSE-FIELD-PROJECTION-1

The rule already covers a field that its receiver should not see. It doesn't say whether a role is one.

**File:** `crates/rules/principles/api-layer/arch-response-field-projection-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
It is high at least when the field is a password hash, a token or another secret, or private data of another person, and medium for an internal note, score or price.
```

New:

```text
Who has administrator rights is such a field too, at medium, because it tells an attacker which account is worth the effort: `role` or `is_admin` in a public list of people or a public profile, and an address or a database function that says for any id, name or email address whether that person is an administrator.
```

Text after:

```text
The safest way is a list of the fields to send:
```

**File:** `crates/rules/principles/api-layer/arch-response-field-projection-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
and not an id that opens something by itself, such as an invitation;
```

New:

```text
the caller's own role; the roles of a team on a page for its members; a role that the app shows on purpose, such as a moderator in a forum or the owner of a project; a helper for access policies such as `has_role(user_id, role)`;
```

Text after:

```text
the caller's own email address, phone number or settings;
```

### SUPABASE-RLS-PERMISSIVE-TRUE-1

**File:** `crates/rules/principles/supabase/rls/supabase-rls-permissive-true-1.toml`
**Field:** directive
**Places:** 1

The Supabase guide to roles gives its table of roles no policy for `anon` or `authenticated`, "because nothing
should read them directly"
(https://supabase.com/docs/guides/database/postgres/custom-claims-and-role-based-access-control-rbac,
opened on 2026-12-26).

Text before:

```text
It is critical when visitors can read or change rows that are plainly private, and high or medium otherwise.
```

New:

```text
A table that says who has which role, such as `user_roles` or `admins`, is private in this sense, and a policy that lets everyone or everyone who signs up read it is medium when it holds only ids and roles. Email addresses or names in it make it as grave as other private rows. A role in a table of public profiles belongs to ARCH-RESPONSE-FIELD-PROJECTION-1. A policy that shows people their own role, or a team's roles to its members, is no fault.
```

Text after:

```text
For `authenticated` the same condition is a fault when the rows belong to a user, a customer or a team,
```

### SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1

**File:** `crates/rules/principles/supabase/database-functions/supabase-func-definer-cross-tenant-read-1.toml`
**Field:** directive
**Places:** 1

A pointer only, so that one place has one owner.

Text before:

```text
When the code doesn't show whether the rows are private, the answer is "not determined" too.
```

New:

```text
A function that only answers whether a given person is an administrator, such as `is_admin(p_email)`, returns no rows and belongs to ARCH-RESPONSE-FIELD-PROJECTION-1.
```

Text after:

```text
In a function that both changes data and returns rows, look at the two separately.
```

## A message to anybody (subject C5)

The new rule ARCH-MESSAGE-RECIPIENT-FIXED-1 leaves an Edge Function that checks no caller to
SUPABASE-AUTH-EDGE-JWT-1. That rule calls a contact form correct without a word about its recipient.

### SUPABASE-AUTH-EDGE-JWT-1

**File:** `crates/rules/principles/supabase/auth/supabase-auth-edge-jwt-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
a function that is public on purpose and gives away nothing private, such as a health check, public data or the answer to a CORS preflight;
```

Taken out:

```text
a contact form or a sign-up that anyone is meant to send.
```

New:

```text
a contact form or a sign-up that anyone is meant to send, when the function itself sets who gets a message or what the message says.
```

Text after:

```text
A webhook whose sender nobody checks belongs to ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1 alone where that rule is in your list.
```

## A debug or test address in the live app (subject C6)

### ARCH-NO-TEST-BRANCH-1

The rule already names a route made for tests that gives credits, and its CWE is "Active Debug Code". An
address that skips nothing and only shows the inside of the app is missing. The title and one label change too,
because a report prints them.

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** title
**Places:** 1

Text before:

```text
version = 3
```

Taken out:

```text
title = "Code that goes live has no branch for tests that skips or replaces a step"
```

New:

```text
title = "Code that goes live has no branch and no address that is there only for tests"
```

Text after:

```text
domain = "universal"
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** qualifies
**Places:** 1

Text before:

```text
Applies to code that goes live and acts differently for a test.
```

Taken out:

```text
There are two faults. In the first the live app can reach the branch, through a header, an address, a fixed code, a test route or a setting, and gets past a payment, a check or another step. In the second only a test run enters it, and no test runs the step that customers use.
```

New:

```text
There are three faults. In the first the live app can reach the branch, through a header, an address, a fixed code, a test route or a setting, and gets past a payment, a check or another step. In the second only a test run enters it, and no test runs the step that customers use. In the third the live app answers an address that is there only for finding faults, or runs in a debug mode.
```

Text after:

```text
Settings that choose an address or a key, stand-ins that a test hands in,
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
Code that goes live has no branch that exists only for tests and that skips or replaces a step the app relies on.
```

Taken out:

```text
The fault has two forms.
```

New:

```text
The fault has three forms.
```

Text after:

```text
First, the live app can reach the branch.
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
Name the condition and the step.
```

New:

```text
Third, the live app answers an address that was made only for finding faults or for trying something out, or it runs in a debug mode: `/api/debug` that returns settings, versions or request headers, `/api/test-email`, the example page of an error reporting service (`/sentry-example-page`), `app.run(debug=True)` in the file that the live app is started with, `DEBUG = True` in the Django settings it uses.
```

Text after:

```text
A branch that can be set off from outside is critical when it signs people in
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
One that only a test run enters is low.
```

New:

```text
An address for finding faults or a debug mode is critical when it gives out a secret or lets a caller run code, as the debugger of Werkzeug does, medium when it shows settings, versions or other insides of the app or when it sends or creates something, and low when it only shows a page or raises an error for trying out.
```

Text after:

```text
One way around is one problem, also when several files ask for the same condition.
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
whose data is all made up, also with a fixed code that works for that account alone;
```

New:

```text
an address for finding faults that exists only in development or that asks for an administrator or a secret; a health check, an address that names the running version and pages with the documentation of the API; `app.run(debug=True)` under `if __name__ == "__main__"` when another server starts the live app;
```

Text after:

```text
a captcha or a limit on requests that is skipped for a caller who sends a secret;
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** directive
**Places:** 1

Text before:

```text
such as a test header that stands in for a login, belongs to ARCH-SERVER-AUTHZ-1 alone where that rule is in your list,
```

Taken out:

```text
and so does a route made for tests that asks for no login at all.
```

New:

```text
and so does a route made for tests or for finding faults that asks for no login at all and changes or returns customers' data. A route that shows only the inside of the app is reported here, also without a login, and so is a debug mode, not by ARCH-NO-LEAKY-ERROR-DETAILS-1. A message that a caller can send to anybody through such a route belongs to ARCH-MESSAGE-RECIPIENT-FIXED-1.
```

Text after:

```text
A fixed code or password that was made for tests and that the app takes from anybody
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** label of the option that is a fault
**Places:** 1

Text before:

```text
violates = true
```

Taken out:

```text
label = "A branch made for tests skips a payment, a check or another step in code that goes live"
```

New:

```text
label = "Code that goes live holds a branch or an address that is there only for tests or for finding faults"
```

Text after:

```text
directive = "
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** why of the option that is a fault
**Places:** 1

Text before:

```text
Anybody who finds the header or the code gets the goods without paying or gets past the check.
```

New:

```text
An address that is there for finding faults shows a stranger how the app is built or what its keys are.
```

Text after:

```text
Where only a test run enters the branch, the tests pass although the step that customers use may be broken.
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** remediation of both options
**Places:** 2

Text before:

```text
password or a code that works for it alone.

```

New:

```text
An address for finding faults goes away, exists only in development or asks for an administrator. If it gave
out keys or passwords, treat them as known: create new ones and switch the old ones off. When a debug mode is
on, start the live app with a server made for that, such as Gunicorn, and read the mode from a setting that
means off when it is missing.

```

Text after:

```text
Remove the branch and its setting. Verify on a test copy: send the request with the old header, code or
```

**File:** `crates/rules/principles/universal/arch-no-test-branch-1.toml`
**Field:** sources, after the last one
**Places:** 1

Text before:

```text
title = "Express source code: a missing NODE_ENV counts as development"
```

New:

```text
# The three sources below were opened on 2026-12-26.
[[sources]]
url = "https://flask.palletsprojects.com/en/stable/debugging/"
title = "Flask documentation: Debugging application errors: the debugger lets a visitor run Python code and must not be on in production"

[[sources]]
url = "https://docs.djangoproject.com/en/6.0/howto/deployment/checklist/"
title = "Django documentation: Deployment checklist: debug is never switched on in production"

[[sources]]
url = "https://raw.githubusercontent.com/OWASP/ASVS/v5.0.0/5.0/en/0x22-V13-Configuration.md"
title = "OWASP ASVS 5.0.0, 13.4.2: debug modes are switched off for all components in production"
```

Text after:

```text
[decision]
```

### ARCH-NO-LEAKY-ERROR-DETAILS-1

**File:** `crates/rules/principles/api-layer/arch-no-leaky-error-details-1.toml`
**Field:** directive
**Places:** 1

A pointer only. Without it both rules could claim the error page that a debug mode shows.

Text before:

```text
`process.env.NODE_ENV === 'development'`); a missing correlation id.
```

New:

```text
A framework's debug mode that is on in the live app, such as `DEBUG = True` in Django or `app.run(debug=True)`, belongs to ARCH-NO-TEST-BRANCH-1 where that rule is in your list.
```

Text after:

```text
When the code doesn't show who wrote the text, the answer is "not determined" and no fault is asserted.
```

## A secret compared with plain equality (subject C2)

The new rule SEC-SECRET-COMPARED-SAFELY-1 takes the place that this rule only calls a weakness.

### ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1

**File:** `crates/rules/principles/api-layer/arch-webhook-signature-verification-1.toml`
**Field:** directive
**Places:** 1

A pointer only, so that one place has one owner.

Text before:

```text
An HMAC compared with `==` and a missing check of the time stamp are weaknesses, but not this fault.
```

New:

```text
The plain comparison belongs to SEC-SECRET-COMPARED-SAFELY-1.
```

Text after:

```text
A list of the provider's addresses alone is no proof.
```
