# The next batch of rules, for review

Drafts only. Nothing here is active: no rule of the library, no test and no code was changed. Three reviewers
read this in one round, and the owner then decides about each rule and each sentence.

- `rules/`: six new rules as complete files.
- `sentences.md`: 33 text changes to 14 existing rules, each with its exact place.
- `cases/`: 17 test cases for 12 rules, each with a planted fault, a corrected twin and correct code that
  looks like the fault.

## All subjects

| Subject | Outcome | Reason | Open question |
| --- | --- | --- | --- |
| A1 An AI answer is checked against the app's own data | New rule `AI-APP-ANSWER-FITS-APP-DATA-1`, medium or high | The rules for AI apps check the form of an answer. One of them says that its truth is "not a question of this rule". | Is medium right for a wrong value that only stands in a list? |
| A2 One embedding model for content and questions | New rule `AI-APP-ONE-EMBEDDING-MODEL-1`, medium or high | No rule names embeddings of two models. The fault gives no error, only useless hits. | None |
| A3 Saved test cases for a prompt that decides | Sentences in `ORCH-NEW-PATH-TESTS-1` | The rule already reports logic about money, access or stored data that no test reaches. | A prompt with no case is medium here. Is that too high for small apps? |
| A4 A malformed example in a prompt | A sentence in `ARCH-BOUNDARY-VALIDATION-1`, no rule of its own | The example does harm only where code reads the answer without a check. That missing check is the fault. | None |
| A5 A paid AI call that a second click sends again | Covered already | Three rules share it, see below. | None |
| B TanStack Start | Sentences in 8 existing rules, no group of its own | All ten questions fit into rules that exist. Two of the ten rules need no change. | Should an error text in a response always be medium? That sentence goes beyond TanStack. |
| C1 Dependency versions that are open or differ | New rule `ARCH-DEPENDENCY-VERSIONS-FIXED-1`, medium | `DEP-AUDIT-1` compares lockfiles with known weaknesses. It says nothing about an app without one. | Is `npm:package@2` in an Edge Function correct? The draft says yes. |
| C2 A secret compared with plain equality | New rule `SEC-SECRET-COMPARED-SAFELY-1`, low | One rule calls it a weakness "but not this fault", and no other rule takes it. | Is a low finding worth a rule? This is the weakest of the six. |
| C3 Who has administrator rights | Sentences in `ARCH-RESPONSE-FIELD-PROJECTION-1` and `SUPABASE-RLS-PERMISSIVE-TRUE-1`, a pointer in a third rule | A role is a field that its receiver should not see. The rule only doesn't name it. | None |
| C4 Demo content in migrations | New rule `SQL-NO-DEMO-DATA-IN-MIGRATIONS-1`, low or medium | Rules about migrations judge lost data and order. None asks what a migration inserts. | None |
| C5 A form that sends any text to anybody | New rule `ARCH-MESSAGE-RECIPIENT-FIXED-1`, medium or high, and a sentence in `SUPABASE-AUTH-EDGE-JWT-1` | The rules about logins call an open contact form correct without a word about its recipient. | Should a login that everybody can get lower the severity to medium? |
| C6 A debug or test address in the live app | Sentences in `ARCH-NO-TEST-BRANCH-1`, a pointer in `ARCH-NO-LEAKY-ERROR-DETAILS-1` | The rule stands for active debug code already and names a test route that gives credits. | Its title changes too. Is the new one clear? |

## A1: an AI answer is checked against the app's own data

**What the library says today.** `AI-APP-MODEL-OUTPUT-CHECKED-1` calls "structured output with fixed choices,
numbers or dates from which the code builds a query with parameters" correct and ends with "Whether an answer
is true is not a question of this rule." `AI-APP-FAILURE-HANDLED-1` covers an answer that was cut off.
`ARCH-REFUND-AUTHORIZATION-1` keeps the case it has: "An amount that nothing limits is always reported here".

**Neighbours.** Form of the answer: `ARCH-BOUNDARY-VALIDATION-1`. A refund: `ARCH-REFUND-AUTHORIZATION-1`. A
statement, path or address from the model: `AI-APP-MODEL-OUTPUT-CHECKED-1`. Arguments of a tool:
`AI-APP-TOOLS-ACT-AS-USER-1` and `AI-APP-TOOLS-ASK-FIRST-1`. The draft names all of them.

**Cases.** A photo of a water meter becomes a charge (high) or a point in a chart (medium). Correct code that
looks alike: the model picks a subject from a fixed list.

**What speaks against it.** The reader has to find data in the app that would show a wrong value. In a large
app that data can stand in a file the reader doesn't see. The rule then answers "not determined". An app that
sorts text into groups is never a fault, and the draft says so.

## A2: one embedding model

**What the library says today.** Nothing. A search for embedding, vector and index found only rules about the
speed of a search and the rights to its rows.

**Neighbours.** A model name that the provider moves: `AI-APP-FAILURE-HANDLED-1`.

**Cases.** An AI answer from a handbook (high) and a list of articles (medium). Correct code that looks alike:
a second search with a model of its own on both sides.

**What speaks against it.** Whether old passages were embedded again after a change of the model can't be seen
from code. The rule doesn't guess: a change of the name on both sides is no fault. So the second half of the
subject, a rebuilt index after a change, is covered only where one index visibly holds passages of two models.

## A3: saved test cases for a prompt that decides

**What the library says today.** `ORCH-NEW-PATH-TESTS-1` reports "logic about money, access or stored data"
that "no test in the repository reaches". A prompt isn't named.

**Neighbours.** None. A test that replaces the model and checks the code around it stays correct for that
code.

**Case.** A prompt decides who gets a voucher. The faulty side has tests of the code around it and no saved
example for the prompt. Correct code that looks alike: a prompt that writes a note for the team.

**What speaks against it.** Many small apps have no such cases, so this will be reported often. The sentence
limits it to prompts whose answer moves money, gives access or changes stored data. Cases kept in a service of
a provider can't be seen in the repository.

## A4: a malformed example in a prompt

**What the library says today.** `ARCH-BOUNDARY-VALIDATION-1`: "`JSON.parse(message.body)` or `csv.DictReader`
checks no field." An answer of a model isn't named among the sources from outside.

**Outcome.** A broken example alone is no fault: where the provider holds the answer to a schema, nothing
breaks. Where code reads the answer without a check, the missing check is the fault, with or without the
example. The case shows both in one file.

**What speaks against it.** Nothing new is reported for apps that use a schema.

## A5: a paid AI call that a second click sends again

**Covered already.** No draft. `AI-APP-ENDPOINT-CALLER-CHECK-1` asks for a limit for each caller, which bounds
the cost of any repeat. `UI-DOUBLE-SUBMIT-1` reports a button that saves a record twice.
`ARCH-IDEMPOTENCY-KEYS-1` reports credits that a repeat takes twice. What is left is one call paid twice
within the limit, a matter of cents that isn't worth a finding.

## B: TanStack Start

The questions of the ten existing cases became sentences in the general rules. `ARCH-FETCH-THEN-AUTHORIZE-1`
and `ARCH-SERVER-COMPUTED-AMOUNT-1` cover their case as they are. The other eight name server functions, a
route's `beforeLoad`, a validator that only passes its input on and `sendContext` where they name the same
thing of other frameworks.

**Case.** One new case, because one sentence decides something the ten cases don't show: a role that the
browser sends with `sendContext`. Correct code that looks alike: a time zone sent the same way.

**What speaks against it.** The rules get longer by names of one framework. Each name stands in a list that
already holds such names.

## C1: dependency versions

**What the library says today.** `DEP-AUDIT-1` is a check by a tool: it reads lockfiles, looks for known
weaknesses and names a manifest without a lockfile only in its note on coverage.
`SEC-NO-END-OF-LIFE-RUNTIME-1` lists ranges and moving tags of a runtime as "not checked".
`CICD-PIN-THIRD-PARTY-ACTIONS-1` covers actions in workflows and `AI-APP-NO-DANGEROUS-SETTINGS-1` tool
servers.

**Neighbours.** All four keep their places, and the draft names them.

**Case.** A `requirements.txt` without versions. Correct code that looks alike: ranges in a `package.json`
with a lockfile.

**What speaks against it.** A wrong report is likely when only a part of the repository is shown and the
lockfile isn't in it. The rule then says "not determined". Different versions in two parts that are deployed
by themselves are left correct, because that is common and harmless. Only two lockfiles for one `package.json`
that disagree are a fault.

## C2: a secret compared with plain equality

**What the library says today.** `ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1`: "An HMAC compared with `==` and a
missing check of the time stamp are weaknesses, but not this fault."

**Neighbours.** A signature or secret that nobody checks: `ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1` or
`ARCH-SERVER-AUTHZ-1`. A secret in the code: `SEC-NO-HARDCODED-SECRETS-1`.

**Case.** A secret of a scheduled call and a signature of a machine. Correct code that looks alike: a check of
the length before `timingSafeEqual`, and a session looked up by its hash.

**What speaks against it.** The attack is hard over a network, and OWASP ASVS asks for this only at its
highest level. The rule is therefore low, once for the whole app. If the owner wants no low findings of this
kind, drop it and its pointer sentence.

## C3: who has administrator rights

**What the library says today.** `ARCH-RESPONSE-FIELD-PROJECTION-1` covers fields that a receiver should not
see and rates "an internal note, score or price" medium. `SUPABASE-RLS-PERMISSIVE-TRUE-1` speaks of "rows that
are plainly private, such as email addresses, messages, orders or tokens".
`SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1` calls "a helper for access policies that returns only true or
false, such as `has_role(user_id, role)`" correct. That stays.

**Neighbours.** An open policy on a table of roles: the RLS rule. A role in a public answer, a public profile
or a function that answers for any person: the rule about fields.

**Cases.** A role on the public page of a runner, and a table of roles that everyone with an account can read.
Correct code that looks alike: a person's own role, a badge shown on purpose and a public list of concerts.

**What speaks against it.** Roles shown inside a team are everyday correct code, and both sentences exempt
them. Whether a badge is shown on purpose is a judgment.

## C4: demo content in migrations

**What the library says today.** `ARCH-DESTRUCTIVE-MIGRATION-1` and `ARCH-EXPAND-CONTRACT-1` judge what a
migration takes away. `ARCH-EXPAND-CONTRACT-1` calls inserting reference data correct. The project's own copy
of that rule says "never seed user data in a migration", but the text that an inspection reads doesn't.

**Neighbours.** A sign-in with a known password: `SEC-NO-HARDCODED-SECRETS-1`. Real rows deleted or changed:
`ARCH-DESTRUCTIVE-MIGRATION-1`.

**Cases.** A made-up product that visitors see (medium) and a made-up supplier that only the staff see (low).
Correct code that looks alike: the categories the page needs and samples in the seed file.

**What speaks against it.** Real first products of a shop can look like samples. The rule therefore needs a
sign in the code, such as `example.com` or filler text. Whether the live database still holds the rows can't
be seen.

## C5: a form that sends any text to anybody

**What the library says today.** `SUPABASE-AUTH-EDGE-JWT-1` reports a function that "sends messages or spends
money, and that anyone can call", and calls a contact form correct. `ARCH-SERVER-AUTHZ-1` lists a contact form
as correct too.

**Neighbours.** An Edge Function that checks nobody: `SUPABASE-AUTH-EDGE-JWT-1` alone. A tool of a model:
`AI-APP-TOOLS-ASK-FIRST-1`.

**Cases.** The same form without a login (high) and behind a login that everybody gets (medium). Correct code
that looks alike: a sign-in link sent to a typed address.

**What speaks against it.** Apps whose purpose is writing to others, such as invitations or newsletters, are
correct only with a limit, and a limit at a gateway can't be seen. The rule says "not determined" there.

## C6: a debug or test address in the live app

**What the library says today.** `ARCH-NO-TEST-BRANCH-1` names a route made for tests that gives credits to
everybody who is signed in. `ARCH-NO-LEAKY-ERROR-DETAILS-1` covers the text of errors in a response.

**Neighbours.** A test route without a login that changes or returns customers' data: `ARCH-SERVER-AUTHZ-1`. A
debug mode and an address that shows the inside of the app: this rule. A message to anybody through such an
address: `ARCH-MESSAGE-RECIPIENT-FIXED-1`.

**Cases.** The same address with the whole environment (critical) and with versions only (medium). Correct
code that looks alike: `app.run(debug=True)` under `if __name__ == "__main__"` while the container starts
another server, and a health check.

**What speaks against it.** Whether a gateway hides the address can't be seen. A health check, a version
address and API documentation are everyday correct code and are exempt.

## Decisions taken without asking

- A subject became a new rule only where no existing rule could take it in one or two sentences.
- Severity of C1 is medium only, because nothing in the code tells a mild case from a serious one.
- Names of providers and frameworks stand in the texts only as examples.
- A related fault turned up that has no rule and no draft, because it wasn't asked for: a secret from a
  request is compared with a setting that is missing, so a request without the secret passes.
- `npm:package@2` in an import counts as correct, although it is a range, because the official examples of
  Supabase write it that way.

## What was run

All rules, sentences and cases were put into a copy of the library outside the repository.

- The checks for rule cases (`cargo test -p camerata --test prove_rule_cases`): 12 passed, none failed. In
  that copy a draft for an existing rule took the place of the case it has today.
- The tests of the library (`cargo test -p camerata-rules`): every rule file parses, and the checks of wording
  and format pass. 11 tests fail, all because the new rules and versions aren't registered yet: the lock (5),
  the counts in the documents (2), the areas, the names, the settings and the pairs for AI apps (1 each).
- The TypeScript cases pass the type checker, and the TanStack case was built. The Python cases pass a linter.
  The tests of the voucher case were run without a model. The SQL cases ran on an empty PostgreSQL, where the
  table of roles showed a member two rows on the faulty side and one on the corrected side. The app with the
  debug address ran on both sides.

No model was asked and nothing was paid for. Whether an inspection finds each planted fault is therefore open.

## What has to be done when a rule lands

- A new rule needs its line in the lock of the library (`camerata corpus lock`), in the areas (`areas.rs`), in
  the list of names (`rule_names.rs`) and in `rule_settings.tsv`, and the counts in the README and the
  platform document change. A new `AI-APP` rule also needs a pair in `ai_app_and_behavior_code_cases.rs`. The
  tests that failed above ask for exactly this.
- Each changed rule goes up by one version.
- The cases for new rules fit into the folder of the rule cases as they are. An existing rule that already has
  a case there can't get an unrelated second pair, because today's test asks for the same corrected side in
  all cases of one rule. The cases for `ARCH-SERVER-AUTHZ-1`, `ARCH-BOUNDARY-VALIDATION-1`,
  `ARCH-RESPONSE-FIELD-PROJECTION-1` and `SUPABASE-RLS-PERMISSIVE-TRUE-1` therefore need a folder of their
  own, as the cases for TanStack Start have.

## Sources

Each source in the drafts was opened on 2026-12-26. These sites couldn't be reached from the machine that
drafted this: docs.npmjs.com, pip.pypa.io, api-security.owasp.org, ai-sdk.dev, docs.pinecone.io,
docs.voyageai.com, docs.langchain.com, docs.smith.langchain.com, ai.google.dev, qdrant.tech,
docs.trychroma.com, docs.cohere.com, www.mongodb.com, docs.deno.com, vercel.com, werkzeug.palletsprojects.com,
docs.sentry.io, pnpm.io, bun.com and www.promptfoo.dev. Where the publisher keeps the same text in a public
repository, the draft cites that copy. Nothing is cited from memory.
