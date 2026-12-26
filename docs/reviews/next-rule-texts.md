# Review of the changed and new rule texts

## Counts and verdict

| What | Number |
| --- | --- |
| Rule files that differ | 168: 162 changed, 6 new, none removed |
| With a changed or new directive | 168 |
| Must-fix | 3 |
| Small | 20 |
| Fine | 145 |

**Verdict: the texts can land once the three must-fixes are in.** The changes do what was decided. One of the three is
a lost case: a failed save in Python whose error is caught by its name now belongs to no rule. No security case was
lost. None of the small points has to hold up the merge.

Two tests of `camerata-rules` are red on the newest commit of the branch. They are about settings and not about texts,
see the end of this document.

## What was read and how

- Integration branch `feat/audit-report-export` at `631cb198858f8fd7d344023a37a49e421890cd97`.
- Texts on `claude/next-rules-engine` at `54eef3f2838d743df16df18a3185078c4eb184c5`. The branch then moved on to
  `19c00a3071b81811ad330e7cbfc90a6c3d8cbb5a`. That commit changes no directive. It gives twelve of the rules a
  `deviation_ceiling` that fits their text.
- What was decided: `MERGED.md`, `CASES.md`, `round-2-questions.md` and `severity-reach.md` on that branch, and
  `DECISIONS.md`, `COMPARED.md` and `COMPARED-3.md` on `claude/next-rules`.
- By script, every decided text was searched word for word in the rules. All stand there, apart from the differences
  that `MERGED.md` names. The other way round, no changed sentence was found without a decision behind it.
- "Merged" here means that two sentences on severity became one, or that a fault moved to one owner rule. No rule file
  was merged away, so for each fault that moved I looked for the sentence of the new owner. The one that is missing is
  must-fix 1.
- All 168 directives were read in full. An example of code stands only where there is a finding.
- The proposals were put into a scratch copy and `cargo test -p camerata-rules` ran over it. The checks on wording,
  commas and dashes pass. Only the checks that ask for a new version number and a new lock fail, as for any edit. The
  length limits in `camerata-server` were not run.

"Proven" means proven by a publisher's page, by a published package, by a run or by the rule texts themselves.
"Judgment" is mine.

## Must-fix

### 1. ARCH-MAIN-PATH-COMPLETE-1: a failed save in Python belongs to no rule

**Sentence:** "a caught one in Python to PYTHON-NO-BARE-EXCEPT-1,"

**Proven** by the texts. This passes through all four rules:

```python
try:
    order.save()
except IntegrityError:
    pass
messages.success(request, "Order saved")
return redirect("orders")
```

- ARCH-OBSERVABILITY-SILENT-FAILURE-1 gives a failed save that the app calls a success to ARCH-MAIN-PATH-COMPLETE-1
  "alone".
- ARCH-MAIN-PATH-COMPLETE-1 gives every caught failure in Python to PYTHON-NO-BARE-EXCEPT-1.
- PYTHON-NO-BARE-EXCEPT-1 covers only a bare or broad `except` and calls "a named type that is dropped on purpose"
  correct.
- ARCH-STRUCTURED-ERRORS-1 covers a named `except` only where the caller goes by the status. Here a person reads a page.

Before this round ARCH-OBSERVABILITY-SILENT-FAILURE-1 reported it. The customer loses the order, which is high.

**Proposed:** "one that a bare or broad `except` in Python hides to PYTHON-NO-BARE-EXCEPT-1 (one that is caught by its
own type stays here),"

### 2. JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1: the usual leak of an AI key stays below critical

**Sentence:** "A confirmed secret that reaches the browser is high at least, and critical when it opens all data or
moves money."

**Proven** by the texts. Decision 3.10 makes the key of an AI provider critical when anyone can load the code that
holds it. That sentence stands only in AI-APP-NO-BROWSER-PROVIDER-CALLS-1, and that rule hands a key in a variable with
a public prefix to this one. So the most common form gets the weaker rating, and the same key written into the file gets
the stronger one:

```ts
const client = new OpenAI({ apiKey: import.meta.env.VITE_OPENAI_API_KEY, dangerouslyAllowBrowser: true })
```

An AI key spends money but opens no data and moves none, so a careful reader says high.

**Proposed**, behind the sentence: "The key of an AI provider is critical too when anyone can load the code that holds
it, which is so for every public site, and high only when the code shows a gate in front of the whole app."

### 3. ARCH-TYPED-PATH-PARAMS-1: a filter that finds nothing is reported as a fault

**Sentence:** "A word from a closed list that the code or the database schema holds is a fixed choice, also when it is
only bound into a query."

**Proven** by a run. Decision 3.138 gives as its reason that such a column "refuses an unknown word with an error 500".
That is true only for a column of an enum type. The same query with the word `nonsense`, run in PGlite (PostgreSQL) on
2026-12-26:

| Column | Result |
| --- | --- |
| enum type | `invalid input value for enum st: "nonsense"` |
| `text` with `check (s in ('open','done'))` | no error, 0 rows |

So this ordinary correct code is reported, and at medium if somebody calls the empty list a wrong result:

```ts
const { data } = await supabase.from('orders').select('id, status').eq('status', params.get('status') ?? 'open')
```

The sentence also stands right behind the list of correct code and can be read as one more entry of it.

**Proposed:** "A word that is compared with a column of an enum type in PostgreSQL is a fixed choice, also when it is
only bound into a query, because the database answers an unknown word with an error. Compared with a text column it only
finds nothing, and that is no fault."

## The four that MERGED.md asks to look at

- **ARCH-EXACT-DECIMALS-1: fine.** Keep the merged sentence. A float column for money that is charged is worth high.
- **SEC-CSRF-SERVER-RENDERED-FORMS-1, SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 and ARCH-RESOURCE-LIFECYCLE-1:** the merged
  sentence rates too high. See small points 1 to 3.

## Small points

**1. SEC-CSRF-SERVER-RENDERED-FORMS-1** (judgment). An app whose session cookie is SameSite=Lax and whose form deletes
data is high now, like one with no protection at all. OWASP calls SameSite an addition and no replacement for a token,
so it should stay a fault. But an attacker needs a page on a sibling subdomain first.
Sentence: "When that is the only protection, the fault stays, because a page on a sibling subdomain can still send the
request. A sign-in or sign-out form without protection is a fault too."
Proposed: "When that is the only protection and no GET handler changes data, the fault stays and is medium, because only
a page on a sibling subdomain can still send the request. A sign-in or sign-out form without protection is a fault too
and medium."

**2. SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1** (judgment). "Two cases are medium, because nothing can be read:" gives a
reason that speaks against its own rating.
Proposed: "Two cases are low, because no page can read anything through them:"

**3. ARCH-RESOURCE-LIFECYCLE-1** (judgment). "A file in Python that nothing refers to any more, such as
`open(path).read()`, is a fault too and medium, although the usual interpreter closes it at once." It has no tie to a
request, although the list before it excuses scripts, and nothing is left open in practice.
Proposed: "In code that runs for each request or job, a file in Python that nothing refers to any more, such as
`open(path).read()`, is a fault too and low, because the usual interpreter closes it at once."

**4. UI-AUTH-TOKEN-STORAGE-1 and 5. ARCH-RESPONSE-FIELD-PROJECTION-1** (proven by the texts). A server route that
returns the key of an AI provider is claimed by AI-APP-NO-BROWSER-PROVIDER-CALLS-1 (critical on a public site) and by
UI-AUTH-TOKEN-STORAGE-1 (high), and ARCH-RESPONSE-FIELD-PROJECTION-1 points to the second "alone".
Proposed for the first: "but one of Supabase by SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 and one of an AI provider by
AI-APP-NO-BROWSER-PROVIDER-CALLS-1, each alone where that rule is in your list."
Proposed for the second: "when it is Supabase's, to AI-APP-NO-BROWSER-PROVIDER-CALLS-1 when it opens an AI provider and
to UI-AUTH-TOKEN-STORAGE-1 otherwise,"
JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 needs the same three owners. Proposed there: "and one that they return belongs to
SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 when it is Supabase's, to AI-APP-NO-BROWSER-PROVIDER-CALLS-1 when it opens an AI
provider and to UI-AUTH-TOKEN-STORAGE-1 otherwise."

**6. SUPABASE-RLS-PERMISSIVE-TRUE-1** (proven by the texts). "and high or medium otherwise" leaves the choice open.
SUPABASE-RLS-ENABLED-1 rates the same hole, a table with nothing private that visitors can change, as high.
Proposed: "It is critical when visitors can read or change rows that are plainly private, high when they can change or
delete other rows and medium when they can only add some."

**7. SUPABASE-AUTH-GETSESSION-SERVER-1** (judgment). The text names no severity. A user id from a cookie that anybody
can write does the harm of a token that nobody verified, and ARCH-SERVER-AUTHZ-1 calls that critical when it needs no
login.
Proposed, behind "One helper that all of them use is one problem.": "It is critical when a caller without an account can
read or change private data that way, and high otherwise."

**8. ARCH-NO-TEST-BRANCH-1** (judgment). The text names `DEBUG = True`. A line that is just as common slips through or
ends as "not determined":

```python
DEBUG = os.environ.get("DEBUG", "True") == "True"
```

Proposed: "`DEBUG = True` in the Django settings it uses, also as the value for a missing setting
(`os.environ.get("DEBUG", "True")`) that no file sets for the live app."

**9. ARCH-DEPENDENCY-VERSIONS-FIXED-1** (judgment). The four forms leave out a container file with
`RUN pip install flask gunicorn` and no requirements file.
Proposed: "Second, a requirements file, or an install command in a container file, that names packages without an exact
version"

**10. SEC-SECRET-COMPARED-SAFELY-1**, remediation in both options (proven by a run in Node.js 22.24). "Hashes have the
same length, so the function never throws" is true of the comparison. Making the hash of a missing header throws a
`TypeError`, so the step fails the check "a missing header" that the same text asks for.
Proposed: "In Node.js, refuse a request without the value first, because making a hash of nothing throws. Then make a
SHA-256 hash of both values and compare the hashes with `crypto.timingSafeEqual`. Hashes have the same length, so this
function never throws."

**11. AI-APP-MODEL-USE-BOUNDED-1** (proven by the documentation in the package `ai` 7.1.20). `stream()` of a
`WorkflowAgent` "does not apply a default step limit", while `ToolLoopAgent` stops after 20. The text names only the
second, so the first can pass as limited.
Proposed: "`isLoopFinished()` or `stream()` of a `WorkflowAgent` without `stopWhen` in the AI SDK,"

**12. CICD-NO-SECRETS-ON-FORK-PR-1** (the fact is proven, the change is judgment). From version 7 on, `actions/checkout`
refuses a fork's code on `pull_request_target` and `workflow_run` unless `allow-unsafe-pr-checkout` is set. A job with
`actions/checkout@v7` and the head of the pull request fails before anything runs, and the text still makes it critical.
Unlike GitHub's own setting, this stands in the file.
Proposed: "Without that setting `actions/checkout` from version 7 on refuses the code of a fork on `pull_request_target`
and `workflow_run`, so such a job is no fault unless it fetches the code in another way."

**13. ARCH-HOT-READ-CACHE-1** (judgment). The new sentence lost "because nothing clears the entry". Without it a page
with `export const revalidate = 3600` is low by one sentence and correct by another.
Proposed: "It is low when a person sees their own change only after some minutes because nothing clears the entry,"

**14. ARCH-SERVER-AUTHZ-1** (proven by the text). A secret whose setting is missing "is reported here alone", and
further down "a missing check of who is calling, or one that does nothing" goes to the rule of the framework. For a Flask
or FastAPI route both fit, and that rule says critical where this one says medium.
Proposed: "Fourth, a missing check of who is calling, or one that does nothing, that the rule of the framework describes
(a secret whose setting is missing stays here):"

**15. FIREBASE-RULES-OPEN-1**, `qualifies` only (proven by the texts). The directive makes an open read of private data
critical, the scope text stops at high.
Proposed: "A read grant at the root is asserted as high, and the review of the code raises an open read that shows
private data to critical."

**16. ARCH-EXTERNAL-EFFECT-RECORDED-1 and 17. FIREBASE-RTDB-RULES-OPEN-1** (judgment, wording). Without the comma the
second severity reads like the last entry of the list. Two sentences avoid the comma check.
Proposed: "a shipment or a booking. It is medium otherwise." and "such as roles or administrators. It is high on any
other node."

**18. ARCH-API-VERSIONING-1**, five options (judgment, wording). In "This is a choice and not a fault. Report it as
low" the word "it" points to the choice.
Proposed: "Which of these ways the API takes is a choice and not a fault. Report a mix as low, once for the API, when"

**19. JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 and 20. JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1** (judgment,
wording). "No fault and at most a low note" leaves open whether to report.
Proposed: "so the length of an expression is no fault, and low only when a file departs from what the rest of the app
does" and "an Eager component is no fault. It is low when it departs from the rest of the app for no reason and draws a
large list."

## Facts that were checked

All on 2026-12-26. Where a publisher's site couldn't be reached from here, the publisher's own released package was read
in its place.

| Claim in the texts | Result | Source |
| --- | --- | --- |
| TanStack Start sends the message of an error in a server function to the browser | true | tanstack.com/start/latest/docs/framework/react/guide/server-functions |
| A server function has an address of its own and `beforeLoad` doesn't protect it | true | the same page and .../guide/authentication |
| `sendContext` is the caller's word | true, "you should validate it" | .../guide/middleware |
| `.validator`, and `inputValidator` in older versions | true | package `@tanstack/start-client-core` 1.140.0 and 1.170.42 |
| A variable without the public prefix isn't sent when a loader reads it | true. Two pages of the publisher differ, so I built a small app: the prefixed value is in the browser's code, the others aren't | `@tanstack/react-start` 1.170.3 with Vite 8.4.6 |
| npm reads `npm-shrinkwrap.json` only before version 12 | true | documentation in the package `npm` 12.2.3, and npm's change log |
| `npm install` keeps to a lockfile that fits | true | the same package, `npm-install.md` |
| Yarn `--immutable`, uv `--locked`, `bun.lock` and the older `bun.lockb` | true | yarnpkg.com/cli/install, docs.astral.sh/uv/concepts/projects/sync, package `bun-types` 1.5.0 |
| `npm:@supabase/supabase-js@2` as in the provider's guide | true | supabase.com/docs/guides/functions/dependencies |
| `supabase/config.jsonc` with the same names nested | true | supabase.com/docs/guides/local-development/cli/config |
| `supabase db push` runs the seed only with `--include-seed` | the flag exists. The page doesn't say "only" | supabase.com/docs/reference/cli/supabase-db-push |
| The user object of `getSession()` isn't to be trusted for rights | true | supabase.com/docs/guides/auth/server-side/nextjs |
| Three ways to ask for a second factor | true | supabase.com/docs/guides/auth/auth-mfa |
| GitHub blocks `pull_request_target` by default in public repositories | true since December 2, 2026, but read only through a search result, because the site couldn't be opened | github.blog/changelog/2026-11-02-pull_request_target-blocked-by-default-december-2 |
| `allow-unsafe-pr-checkout`, from version 7 on | true | github.com/actions/checkout |
| `.github/workflows/actions.lock` | true | docs.github.com/en/actions/concepts/security/workflow-dependency-lockfiles |
| Reviewers of an environment aren't in the files | true | docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments |
| Next.js: `proxy.ts` from 16 on, and it shouldn't be the only protection | true | nextjs.org/docs/app/guides/authentication |
| React Router shows a page of its own when a route throws | true, with the error's text and stack also in the live app | package `react-router` 8.5.5 |
| Angular: OnPush is the default from 22 on | true for the default. The page names no version, the installed package is 22.3.4 | angular.dev/roadmap, package `@angular/core` |
| SameSite adds to a token against forged requests and doesn't replace it | true, read through a search result | cheatsheetseries.owasp.org, page on cross-site request forgery |
| Django: `DEBUG` and `ALLOWED_HOSTS` | true | docs.djangoproject.com/en/stable/ref/settings |
| The debugger of Flask and Werkzeug runs code | true, behind a PIN, and the page still calls it a major security risk | flask.palletsprojects.com/en/stable/debugging |
| Express 5 passes a rejected promise on, Express 4 doesn't | true, the second follows from the guide for the move to 5 | expressjs.com/en/guide/migrating-5 |
| PyYAML 5.4 and 6.0 | true | PyYAML's change log |
| `compare_digest` with bytes, `timingSafeEqual` throws for other lengths | true | docs.python.org/3/library/hmac.html, and a run in Node.js 22.24 |
| AI SDK: `isStepCount`, `isLoopFinished`, 20 steps for `ToolLoopAgent` | true | documentation in the package `ai` 7.1.20 |
| `generateObject` holds an answer to a schema | true, but it is marked as deprecated in favor of `Output.object`. The text names both, so nothing is wrong | the same package |
| `messages.parse` and `responses.parse` check the answer | true, both libraries check it again themselves | packages `anthropic` 2.25.0 and `openai` 3.76.1 for Python |
| A mode that only promises JSON checks no field | true | developers.openai.com/api/docs/guides/structured-outputs |
| LangGraph: about 10,000 steps in Python from 1.0.6 on, 25 in JavaScript | true: 25 in 1.0.5, 10,000 in 1.0.6 | packages `langgraph` and `@langchain/core` |
| One series of embedding models shares one space | true, read through a search result of the company that owns the provider | mongodb.com, product updates, January 15, 2026 |
| The two models in the example of AI-APP-ONE-EMBEDDING-MODEL-1 have the lengths that the text needs | true | developers.openai.com/api/docs/guides/embeddings |

Claims in sentences that this round didn't change were not checked again.

## Severities and fields

The branch's own test (`severity_reach_tests`) compares the severity that each text names with what the fields let
through. I read its table and did not run it. At `54eef3f2` it listed twelve of the changed rules whose text says high
or critical while a departure from the app's usual way ended at medium. `19c00a307` gives those twelve a
`deviation_ceiling` of high or critical that fits their text. The rows about tests that remain in the table are decided
already. Rules of the kind `decision` that name a severity for a mix can report it: the text that the AI gets
(`choice_rules.rs`) asks for a mix of the ways and for harm at a place.

Two tests of `camerata-rules` are red on `19c00a307`, without any change of mine (proven by a run):

- `req_w5_q3_every_per_stack_mirror_inherits_its_spine_rules_deviation_ceiling`: it asks that
  JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 has no `deviation_ceiling`, and that commit sets critical. The new value fits the
  text, so the test needs the change.
- `every_rule_has_the_settings_the_table_states`: `tests/rule_settings.tsv` still has the old values for the same twelve
  rules.

## Every rule with a changed directive

| Rule | Result | Point |
| --- | --- | --- |
| AI-APP-ANSWER-FITS-APP-DATA-1 (new) | fine |  |
| AI-APP-FAILURE-HANDLED-1 | fine |  |
| AI-APP-MODEL-USE-BOUNDED-1 | small | small point 11 |
| AI-APP-NO-BROWSER-PROVIDER-CALLS-1 | fine |  |
| AI-APP-ONE-EMBEDDING-MODEL-1 (new) | fine |  |
| AI-APP-TOOLS-ASK-FIRST-1 | fine |  |
| ARCH-API-DTOS-1 | fine |  |
| ARCH-API-VERSIONING-1 | small | small point 18 |
| ARCH-APP-DATABASE-AGREE-1 | fine |  |
| ARCH-ATOMIC-UPDATE-1 | fine |  |
| ARCH-BOUNDARY-VALIDATION-1 | fine |  |
| ARCH-BOUNDED-WORK-1 | fine |  |
| ARCH-CONFIG-CHECKED-AT-START-1 | fine |  |
| ARCH-CURRENCY-CONSISTENCY-1 | fine |  |
| ARCH-CURSOR-PAGINATION-1 | fine |  |
| ARCH-DB-CONNECTION-REUSE-1 | fine |  |
| ARCH-DEPENDENCY-VERSIONS-FIXED-1 (new) | small | small point 9 |
| ARCH-EXACT-DECIMALS-1 | fine |  |
| ARCH-EXPAND-CONTRACT-1 | fine |  |
| ARCH-EXTERNAL-EFFECT-RECORDED-1 | small | small point 16 |
| ARCH-FETCH-THEN-AUTHORIZE-1 | fine |  |
| ARCH-FILTER-IN-DATABASE-1 | fine |  |
| ARCH-GRACEFUL-SHUTDOWN-1 | fine |  |
| ARCH-HOT-READ-CACHE-1 | small | small point 13 |
| ARCH-IAC-1 | fine |  |
| ARCH-INSTANCE-STATE-1 | fine |  |
| ARCH-JOB-SAFE-RERUN-1 | fine |  |
| ARCH-LOAD-IN-STEPS-1 | fine |  |
| ARCH-MAIN-PATH-COMPLETE-1 | must-fix | must-fix 1 |
| ARCH-MESSAGE-RECIPIENT-FIXED-1 (new) | fine |  |
| ARCH-MIDDLEWARE-FIRST-1 | fine |  |
| ARCH-MONOLITH-FIRST-1 | fine |  |
| ARCH-MULTI-WRITE-ATOMIC-1 | fine |  |
| ARCH-NO-BLOCKING-IN-ASYNC-1 | fine |  |
| ARCH-NO-CROSS-BOUNDARY-IMPORTS-1 | fine |  |
| ARCH-NO-LEAKY-ERROR-DETAILS-1 | fine |  |
| ARCH-NO-TEST-BRANCH-1 | small | small point 8 |
| ARCH-OBSERVABILITY-SILENT-FAILURE-1 | fine |  |
| ARCH-ONE-IMPORT-PATH-1 | fine |  |
| ARCH-OPTIONAL-SERVICE-FAILURE-1 | fine |  |
| ARCH-OUTBOUND-TIMEOUT-1 | fine |  |
| ARCH-PARALLEL-INDEPENDENT-1 | fine |  |
| ARCH-PAYMENT-RECONCILIATION-1 | fine |  |
| ARCH-PRIVILEGED-FIELD-WRITE-1 | fine |  |
| ARCH-READ-NEEDED-COLUMNS-1 | fine |  |
| ARCH-REQUEST-LIMITS-1 | fine |  |
| ARCH-RESOURCE-LIFECYCLE-1 | small | small point 3 |
| ARCH-RESPONSE-FIELD-PROJECTION-1 | small | small point 5 |
| ARCH-RETRY-BOUNDED-1 | fine |  |
| ARCH-SERVER-AUTHZ-1 | small | small point 14 |
| ARCH-SERVER-ENFORCED-RULES-1 | fine |  |
| ARCH-SLOW-WORK-OUT-OF-REQUEST-1 | fine |  |
| ARCH-STATUS-TRANSITION-1 | fine |  |
| ARCH-STRUCTURED-ERRORS-1 | fine |  |
| ARCH-TRIGGER-ENV-1 | fine |  |
| ARCH-TRUNK-SYNC-1 | fine |  |
| ARCH-TYPED-PATH-PARAMS-1 | must-fix | must-fix 3 |
| ARCH-UTC-TIMESTAMPS-1 | fine |  |
| ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1 | fine |  |
| CICD-LEAST-PRIVILEGE-TOKEN-1 | fine |  |
| CICD-NO-SECRET-LOGGING-1 | fine |  |
| CICD-NO-SECRETS-ON-FORK-PR-1 | small | small point 12 |
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | fine |  |
| CICD-PRIVILEGED-DEPLOY-GATE-1 | fine |  |
| FIREBASE-APP-CHECK-1 | fine |  |
| FIREBASE-RTDB-RULES-OPEN-1 | small | small point 17 |
| FIREBASE-RULES-AUTH-ONLY-1 | fine |  |
| FIREBASE-RULES-OPEN-1 | small | small point 15 |
| FIREBASE-RULES-OWNERSHIP-1 | fine |  |
| FIREBASE-RULES-TESTS-1 | fine |  |
| FIREBASE-STORAGE-RULES-OPEN-1 | fine |  |
| IAC-TERRAFORM-ACCESS-LOGGING-1 | fine |  |
| JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 | small | small point 19 |
| JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1 | fine |  |
| JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1 | fine |  |
| JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1 | small | small point 20 |
| JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1 | fine |  |
| JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1 | fine |  |
| JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1 | fine |  |
| JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1 | fine |  |
| JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1 | fine |  |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 | fine |  |
| JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 | fine |  |
| JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1 | fine |  |
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | fine |  |
| JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1 | must-fix | must-fix 2 |
| JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1 | fine |  |
| JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1 | fine |  |
| JAVASCRIPT-REACT-RULES-OF-HOOKS-1 | fine |  |
| JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1 | fine |  |
| JAVASCRIPT-REDUX-NO-STATE-MUTATION-1 | fine |  |
| JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1 | fine |  |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 | fine |  |
| JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1 | fine |  |
| JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1 | fine |  |
| JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1 | fine |  |
| JAVASCRIPT-VUE-NO-DIRECT-DOM-1 | fine |  |
| JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1 | fine |  |
| ORCH-CONFORMANCE-1 | fine |  |
| ORCH-ENV-GATED-QUALITY-1 | fine |  |
| ORCH-NEW-PATH-TESTS-1 | fine |  |
| ORCH-PREREVIEW-1 | fine |  |
| PROC-CI-MIGRATION-HYGIENE-1 | fine |  |
| PROC-FEATURE-FLAGS-1 | fine |  |
| PROC-MIGRATION-ROLE-GRANTS-1 | fine |  |
| PYTHON-DJANGO-CSRF-AUTH-1 | fine |  |
| PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1 | fine |  |
| PYTHON-EXPLICIT-IMPORTS-1 | fine |  |
| PYTHON-FASTAPI-DI-SESSION-1 | fine |  |
| PYTHON-FASTAPI-PYDANTIC-MODELS-1 | fine |  |
| PYTHON-FLASK-APP-FACTORY-1 | fine |  |
| PYTHON-NO-BARE-EXCEPT-1 | fine |  |
| PYTHON-TESTING-FILE-NAMING-1 | fine |  |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | fine |  |
| PYTHON-TESTING-MOCK-BOUNDARIES-1 | fine |  |
| PYTHON-TESTING-PARAMETRIZE-1 | fine |  |
| PYTHON-TESTING-UNIT-LAYOUT-1 | fine |  |
| PYTHON-TYPE-HINTS-1 | fine |  |
| SEC-CSRF-SERVER-RENDERED-FORMS-1 | small | small point 1 |
| SEC-NO-AI-REVIEWER-INSTRUCTIONS-1 | fine |  |
| SEC-NO-COMMAND-INJECTION-1 | fine |  |
| SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 | small | small point 2 |
| SEC-NO-QUERY-GRAMMAR-INJECTION-1 | fine |  |
| SEC-NO-SECRET-FILE-1 | fine |  |
| SEC-NO-SENSITIVE-DATA-IN-LOGS-1 | fine |  |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | fine |  |
| SEC-NO-UNSAFE-HTML-SINK-1 | fine |  |
| SEC-NO-WEAK-TOKEN-RANDOMNESS-1 | fine |  |
| SEC-SECRET-COMPARED-SAFELY-1 (new) | small | small point 10 |
| SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 | fine |  |
| SQL-AUDIT-COLUMNS-1 | fine |  |
| SQL-DB-INDEX-1 | fine |  |
| SQL-DB-INDEX-2 | fine |  |
| SQL-DB-NPLUSONE-1 | fine |  |
| SQL-INVARIANTS-CONSTRAINTS-1 | fine |  |
| SQL-NO-DEMO-DATA-IN-MIGRATIONS-1 (new) | fine |  |
| SQL-PRIVILEGED-WRITE-AUDIT-1 | fine |  |
| SQL-TIMESTAMPTZ-1 | fine |  |
| SUPABASE-AUTH-ANON-SIGNIN-1 | fine |  |
| SUPABASE-AUTH-EDGE-JWT-1 | fine |  |
| SUPABASE-AUTH-EMAIL-CONFIRMATION-1 | fine |  |
| SUPABASE-AUTH-GETSESSION-SERVER-1 | small | small point 7 |
| SUPABASE-AUTH-MFA-PRIVILEGED-1 | fine |  |
| SUPABASE-AUTH-PASSWORD-POLICY-1 | fine |  |
| SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 | fine |  |
| SUPABASE-AUTH-USERS-EXPOSED-1 | fine |  |
| SUPABASE-EXPOSURE-SCHEMAS-1 | fine |  |
| SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | fine |  |
| SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | fine |  |
| SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 | fine |  |
| SUPABASE-REALTIME-PRESENCE-IDENTITY-1 | fine |  |
| SUPABASE-RLS-ENABLED-1 | fine |  |
| SUPABASE-RLS-PERMISSIVE-TRUE-1 | small | small point 6 |
| SUPABASE-RLS-VIEW-INVOKER-1 | fine |  |
| TESTING-ARRANGE-ACT-ASSERT-1 | fine |  |
| TESTING-DETERMINISTIC-1 | fine |  |
| TESTING-FAST-UNIT-TESTS-1 | fine |  |
| TESTING-FILES-FOUND-1 | fine |  |
| TESTING-MEANINGFUL-ASSERTION-1 | fine |  |
| TESTING-PYRAMID-1 | fine |  |
| UI-AUTH-TOKEN-STORAGE-1 | small | small point 4 |
| UI-CONSENT-GATED-1 | fine |  |
| UI-ERROR-BOUNDARY-1 | fine |  |
| UI-IMAGE-COMPONENT-1 | fine |  |
| UI-QUERY-LIBRARY-1 | fine |  |
| UI-REACT-HOOKS-LINT-1 | fine |  |
| UI-SHARED-STATE-1 | fine |  |
| UI-UTC-DATES-1 | fine |  |
