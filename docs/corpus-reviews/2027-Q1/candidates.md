# New rule candidates, Q1 2027

Part D of issue #1221. Every page named here was opened on 2026-12-22 unless the entry says otherwise.
Nothing here is a rule and nothing was added to the corpus: the owner decides on each entry. The
checks named are ideas that nobody has built or tried.

"Covered by" was found by searching all 456 rule files for the subject and the CWE number and by
reading the titles and check texts of the hits. A rule that covers a subject in other words can have
been missed.

## Summary

| No. | Candidate | Stacks | Deterministic check | Covered today by | Recommended answer |
|---|---|---|---|---|---|
| 0 | A database function never runs an SQL string its caller hands in | Supabase | yes | nothing: SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 misses it | first of all: extend that rule |
| 1 | A Server Action checks the caller itself | React, Next.js | partly | ARCH-SERVER-AUTHZ-1 in general terms, JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 for pages | write the rule |
| 2 | A server never fetches an address a user chose without a check (SSRF) | every server stack | partly | nothing | write the rule |
| 3 | Model output is untrusted input | any app that calls a model | partly | the injection rules, without naming model output | write the rule |
| 4 | A Supabase queue exposed to the API has access rules | Supabase | yes | nothing | write the rule |
| 5 | A search over embeddings is limited to the tenant inside the query | Supabase with pgvector, any vector store | partly | nothing | write the rule |
| 6 | A server endpoint that calls a model has a limit per user and a spending cap | any app that calls a model | partly | AI-APP-NO-BROWSER-PROVIDER-CALLS-1 (browser only) | write the rule, held for review |
| 7 | No secret and no access decision in a system prompt | any app that calls a model | partly | SEC-NO-HARDCODED-SECRETS-1 for the secret itself | write the rule, held for review |
| 8 | A tool a model can call has the least power it needs | any app with tools or agents | no | nothing for client apps | write the rule, held for review |
| 9 | A file path built from user input stays inside its folder | every server stack | partly | SUPABASE-STORAGE-KEY-SANITIZATION-1 (Supabase only) | write the rule |
| 10 | An uploaded file is limited in type and size on the server | every server stack | partly | SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 (Supabase only) | write the rule |
| 11 | An XML parser does not load external entities | Java, C#, Python | yes | nothing | write the rule |
| 12 | A regular expression run on user input cannot hang the server | JavaScript, Python, Java, C#, Ruby | partly | nothing | later |
| 13 | Dependency install scripts are off and the lockfile is enforced in CI | JavaScript | yes | CICD-DEPENDENCY-AUDIT-1 (known vulnerabilities only) | write the rule |
| 14 | A failed security check denies access | every server stack | no | nothing in general terms | later |
| 15 | Supabase advisor checks with no rule | Supabase | mostly | see the entry | take four, leave the rest |
| 16 | Data is stored with the type it is declared with (CWE-1478) | JavaScript, Python, Ruby | no | SQL-INVARIANTS-CONSTRAINTS-1 in part | no rule |

Changes that belong in an existing rule and not in a new one are in the last section.

## Entries

### 0. A database function never runs an SQL string its caller hands in

- **Source:** Supabase docs, Performance and Security Advisors (updated 2026-10-02), lints
  `0031_anon_dynamic_sql_function_executable` and `0032_authenticated_dynamic_sql_function_executable`,
  level ERROR when the function is `SECURITY DEFINER` and a parameter is what `EXECUTE` runs,
  https://supabase.com/docs/guides/observability/advisors. The page says that anyone with the public key
  "can run arbitrary SQL through it".
- **Why it applies:** a helper such as `exec_sql(query text)` is a known shortcut in Supabase projects.
- **Deterministic check:** yes: an `EXECUTE` whose whole argument is a text parameter of the function.
- **Covered by:** nothing. SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 looks for strings built with `||` or
  `%s`. Tried on 2026-12-22 with a throwaway test on `feat` at 563d1cad: a definer function granted to
  `anon` with the body `execute query;` gives 0 findings from that checker, while
  `execute 'select ' || query;` gives 1. So the worse of the two passes.
- **Best form:** a wider SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 and not a new rule. This changes what is
  reported.

### 1. A Server Action checks the caller itself

- **Source:** Next.js docs, Data Security (last updated 2026-11-11),
  https://nextjs.org/docs/app/guides/data-security: an exported Server Action is "reachable via a
  direct POST request". React docs, `use server`, https://react.dev/reference/rsc/use-server:
  "authorize any mutations". OWASP Cheat Sheet Series, Next.js Security,
  https://cheatsheetseries.owasp.org/cheatsheets/Nextjs_Security_Cheat_Sheet.html, says that a check
  on the page does not cover the action. CWE-288 is number 17 of the 2026 CWE Top 25 and CWE-306 is
  number 4.
- **Why it applies:** it is the normal way to write data in a Next.js app. Hiding the form does not
  protect the action.
- **Deterministic check:** partly. Find exported async functions in a `"use server"` file or block
  that write data and contain no call to a known sign-in or permission helper. The helper names differ
  per project, so a miss is held for review. A public action, such as a contact form, is a valid case.
- **Covered by:** ARCH-SERVER-AUTHZ-1 asks for checks on the server in general, but its check looks at
  UI code. JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 is about pages and folders.

### 2. A server never fetches an address a user chose without a check

- **Source:** CWE-918 in CWE List 5.1, https://cwe.mitre.org/data/definitions/918.html, number 13 of the
  2026 CWE Top 25. OWASP Cheat Sheet Series, Server Side Request Forgery Prevention,
  https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html.
- **Why it applies:** link previews, avatar addresses, webhooks that a user sets up and image proxies
  are common in web apps. On a cloud host such a request can reach internal services.
- **Deterministic check:** partly. A taint search from request data to `fetch`, `axios`, `requests`,
  `HttpClient` and the like. Whether the address is checked well enough needs a reader.
- **Covered by:** nothing. No rule names SSRF or CWE-918.

### 3. Model output is untrusted input

- **Source:** OWASP LLM10:2026 Improper Output Handling,
  https://genai.owasp.org/llm2026/llm102026-improper-output-handling/: "Treat the model as any other
  user".
- **Why it applies:** apps show model text as HTML or Markdown, put it in a query or run it. A user or a
  document can steer what the model writes.
- **Deterministic check:** partly. The existing searches for HTML sinks, SQL and commands could take the
  return value of a model SDK call as a tainted source.
- **Covered by:** SEC-NO-UNSAFE-HTML-SINK-1, SEC-NO-RAW-SQL-CONCAT-1 and SEC-NO-COMMAND-INJECTION-1 cover
  the sinks. None names model output as a source.

### 4. A Supabase queue exposed to the API has access rules

- **Source:** Supabase docs, Performance and Security Advisors (updated 2026-10-02), lint
  `0019_insecure_queue_exposed_in_api`, level ERROR,
  https://supabase.com/docs/guides/observability/advisors. The fix is row level security on
  `pgmq.q_<queue_name>`.
- **Why it applies:** Supabase Queues is part of a stack we inspect. Without the rule anyone with the
  project address can read or delete messages, by the publisher's own words.
- **Deterministic check:** yes from migrations: a queue created there, the queue schema exposed and no
  `enable row level security` on its table. A queue made in the dashboard is not visible in the code.
- **Covered by:** nothing. No Supabase rule names queues.

### 5. A search over embeddings is limited to the tenant inside the query

- **Source:** OWASP LLM09:2026 Vector and Embedding Weaknesses,
  https://genai.owasp.org/llm2026/llm092026-vector-and-embedding-weaknesses/: "Enforce tenant scoping
  inside the index query, not as a post-retrieval filter".
- **Why it applies:** Supabase projects often keep embeddings in the same database and search them
  through a function. A search that filters afterwards can show one customer's text to another.
- **Deterministic check:** partly. SQL functions that order by a vector distance operator with no
  condition on an owner or tenant column. Whether the app has tenants needs a reader.
- **Covered by:** nothing for search. SUPABASE-RLS-ENABLED-1 covers the table and
  SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 covers some functions that skip row level security.

### 6. A server endpoint that calls a model has a limit per user and a spending cap

- **Source:** OWASP LLM06:2026 Unbounded Consumption,
  https://genai.owasp.org/llm2026/llm062026-unbounded-consumption/: limits per user and hard caps that
  stop the calls, not only a warning.
- **Why it applies:** one open endpoint can run up a large bill for the client.
- **Deterministic check:** partly. An endpoint that calls a model SDK with no rate limiter and no output
  limit in the call. A cap set at the provider or at a gateway is not visible in the code, so a miss is
  held for review.
- **Covered by:** AI-APP-NO-BROWSER-PROVIDER-CALLS-1 covers calls from the browser. ORCH-BUDGET-MONITOR-1
  is about our own agents.

### 7. No secret and no access decision in a system prompt

- **Source:** OWASP LLM08:2026 Hidden Context Exposure,
  https://genai.owasp.org/llm2026/llm082026-hidden-context-exposure/. It advises against secrets in the
  prompt and against relying on it for control.
- **Why it applies:** a system prompt can be read out by a user. Instructions such as "only admins may"
  are not access control.
- **Deterministic check:** partly. A key pattern or an environment secret placed in a prompt string can
  be found. An access decision written as prose needs a reader.
- **Covered by:** SEC-NO-HARDCODED-SECRETS-1 for a key written in the code. Nothing for the rest.

### 8. A tool a model can call has the least power it needs

- **Source:** OWASP LLM03:2026 Excessive Agency,
  https://genai.owasp.org/llm2026/llm032026-excessive-agency/. OWASP Top 10 for Agentic Applications 2026,
  ASI02 Tool Misuse and Exploitation and ASI03 Identity and Privilege Abuse,
  https://genai.owasp.org/top-10-for-agentic-applications-2026/ (only the list was read, not the
  chapters).
- **Why it applies:** client apps now give models tools that write data, send mail or run queries.
- **Deterministic check:** no. A search can list the tool definitions. Whether a tool is too powerful or
  needs a person's approval is a judgment.
- **Covered by:** nothing for client apps. ORCH-AUTOCALLS-LEDGER-1 and CUSTOM-agents-locked-to-gate are
  about our own agents.

### 9. A file path built from user input stays inside its folder

- **Source:** CWE-22, number 7 of the 2026 CWE Top 25,
  https://cwe.mitre.org/top25/archive/2026/2026_cwe_top25.html.
- **Why it applies:** downloads, exports and templates chosen by name exist in every server stack.
- **Deterministic check:** partly. A taint search from request data to file functions with no check that
  the resolved path is still inside the folder.
- **Covered by:** SUPABASE-STORAGE-KEY-SANITIZATION-1 only. Its review entry asks whether "path
  traversal" is the right word there, so the general rule would also be the better home for the CWE.

### 10. An uploaded file is limited in type and size on the server

- **Source:** CWE-434, number 15 of the 2026 CWE Top 25 (address above). OWASP Cheat Sheet Series, File
  Upload, https://cheatsheetseries.owasp.org/cheatsheets/File_Upload_Cheat_Sheet.html: allowed
  extensions, a check of the type that does not trust the `Content-Type` header and a new file name.
- **Why it applies:** every server stack with uploads that do not go to Supabase Storage.
- **Deterministic check:** partly. Known upload helpers (`multer`, `UploadFile`, `IFormFile`,
  `MultipartFile`) with no limit configured. A limit at a proxy is not visible.
- **Covered by:** SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 only.

### 11. An XML parser does not load external entities

- **Source:** OWASP Cheat Sheet Series, XML External Entity Prevention,
  https://cheatsheetseries.owasp.org/cheatsheets/XML_External_Entity_Prevention_Cheat_Sheet.html, which
  names CWE-611. CWE-611 is not in the 2026 Top 25.
- **Why it applies:** Java, C# and Python apps that read XML, SAML or office files.
- **Deterministic check:** yes for known parsers in Java and Python, where the unsafe setup is a missing
  setting next to the constructor. The defaults per version must be checked when the rule is written.
- **Covered by:** nothing.

### 12. A regular expression run on user input cannot hang the server

- **Source:** CWE-1333, https://cwe.mitre.org/data/definitions/1333.html. Not in the 2026 Top 25.
- **Why it applies:** a single request can block a Node.js server.
- **Deterministic check:** partly. Tools for this exist, but none was tried here.
- **Covered by:** nothing. **Why later:** it is not in the Top 25 and no tool was
  tried, so the false alarms are unknown.

### 13. Dependency install scripts are off and the lockfile is enforced in CI

- **Source:** OWASP Cheat Sheet Series, NPM Security,
  https://cheatsheetseries.owasp.org/cheatsheets/NPM_Security_Cheat_Sheet.html: `ignore-scripts` and
  "Enforce the lockfile". OWASP LLM04:2026 and A03:2025 Software Supply Chain Failures name the same
  risk (the A03 title was read in MITRE's view, https://cwe.mitre.org/data/definitions/1450.html). The
  documentation of npm could not be opened.
- **Why it applies:** every JavaScript project with a build pipeline.
- **Deterministic check:** yes. The workflow calls `npm ci` or the frozen form of the other package
  managers, a lockfile is committed and `.npmrc` sets `ignore-scripts`. Some packages need their
  script, so the second half is advice and not a defect.
- **Covered by:** CICD-DEPENDENCY-AUDIT-1 finds known vulnerabilities, which is a different thing.

### 14. A failed security check denies access

- **Source:** OWASP Top Ten 2025, A10:2025 Mishandling of Exceptional Conditions, a new category. Only its
  title was read, in MITRE's view of the list, https://cwe.mitre.org/data/definitions/1450.html, which
  MITRE still labels release candidate 1. The OWASP pages are blocked here.
- **Why it applies:** a `catch` that lets the request continue after a failed permission call.
- **Deterministic check:** no. A search can find empty `catch` blocks around permission calls.
- **Covered by:** ARCH-OBSERVABILITY-SILENT-FAILURE-1 asks for errors to be visible, not for access to be
  denied. **Why later:** read the category's own page first.

### 15. Supabase advisor checks with no rule

Source for all: https://supabase.com/docs/guides/observability/advisors (updated 2026-10-02). The page
lists 32 checks. These have no rule of ours:

| Check | Level | Answer |
|---|---|---|
| `0021_fkey_to_auth_unique`: a foreign key on a constraint in the auth schema that will be removed | ERROR | take: it blocks security updates and shows in migrations |
| `0017_foreign_table_in_api`: row level security cannot protect a foreign table | WARN | take: same shape as SUPABASE-EXPOSURE-MATVIEW-1 |
| `0025_public_bucket_allows_listing`: anyone can list the files of a public bucket | WARN | take: SUPABASE-STORAGE-PUBLIC-BUCKET-1 covers reading a known address and not listing |
| `0026` and `0027`: tables visible through `pg_graphql` | WARN | take as one rule, only if the extension is on |
| `0014_extension_in_public` | WARN | leave: tidiness, low harm |
| `0018`, `0020`, `0022` and `0030`: upgrades, bloat, old extensions and autovacuum | WARN or INFO | leave: they need the live database |

These look new but have a rule: `0015` (SUPABASE-RLS-USER-METADATA-1), `0016`
(SUPABASE-EXPOSURE-MATVIEW-1), `0023` (SUPABASE-RLS-ENABLED-1 reports the open table, without raising it
for sensitive columns), `0024` (SUPABASE-RLS-PERMISSIVE-TRUE-1), `0028` and `0029`
(SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 and SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1, see below). `0031`
and `0032` are entry 0.

### 16. Data is stored with the type it is declared with

- **Source:** CWE-1478 Persistence of Data with Incorrect Type, new in CWE List 5.1 of 2026-12-16,
  https://cwe.mitre.org/data/definitions/1478.html.
- **Why it applies:** languages without fixed types can write a string where a number belongs.
- **Deterministic check:** no. **Covered by:** SQL-INVARIANTS-CONSTRAINTS-1 in part, because a typed
  column refuses the value. **Why no rule:** the entry is a week old and in our stacks the database
  mostly prevents it. Look again in Q2.

## Changes for an existing rule

These came up while comparing sources. The sweep entries have the details where a sweep covered the rule.

| Rule | What changed | Source |
|---|---|---|
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | GitHub has a workflow lockfile, `.github/workflows/actions.lock`. It "supersedes SHA pinning for repositories that adopt it". Calls to reusable workflows still need a full SHA. | https://docs.github.com/en/actions/concepts/security/workflow-dependency-lockfiles |
| SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 and SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | Both wait for a `GRANT EXECUTE`. New functions can be called by default, so the grant is often not there. | sweep 2, both entries |
| SUPABASE-KEY-SERVICE-ROLE-CLIENT-1, SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 and SEC-NO-VENDOR-TOKEN-1 | Supabase deprecates the `anon` and `service_role` keys in early 2027. New projects use `sb_publishable_` and `sb_secret_` keys. | https://supabase.com/docs/guides/getting-started/api-keys |
| ARCH-TOKEN-REFRESH-ROTATION-1, SUPABASE-AUTH-SESSION-LIFETIME-1 and SUPABASE-STORAGE-SIGNED-URL-1 | They cite CWE-613, which is deprecated. CWE-1463 and CWE-1464 take its place. | https://cwe.mitre.org/data/definitions/613.html |
| ORCH-TRAINING-CUTOFF-1, ORCH-AUTOCALLS-LEDGER-1, ORCH-BUDGET-MONITOR-1, SEC-NO-AI-REVIEWER-INSTRUCTIONS-1 and AI-APP-NO-BROWSER-PROVIDER-CALLS-1 | They cite the OWASP LLM Top 10 of 2025. The 2026 list renumbered most entries. | https://genai.owasp.org/top-10-for-llm-applications-2026/ |
| Eight rules that cite A01 or A06 of the OWASP Top Ten 2021 | The 2025 list is out. Outdated components moved from A06:2021 to A03:2025. | https://cwe.mitre.org/data/definitions/1450.html |

## Compared, with no candidate

- **2026 CWE Top 25:** entries 9, 12, 16, 19 and 20 are memory errors that our stacks do not have, apart
  from `unsafe` Rust. Entry 25 (CWE-98) is PHP. Entry 11 (CWE-20) is input validation in general, which
  about 20 rules cover. Entry 2 (CWE-78) and entry 24 (CWE-77) belong to SEC-NO-COMMAND-INJECTION-1.
- **NIST SP 800-218:** the final edition is still 1.1 (February 2022). Version 1.2 is a public draft of
  December 2025 with two new practices, PO.6 and PS.4. No rule cites the document. Look again when 1.2 is
  final.
- **NIST SP 800-218A** (July 2024) is for makers of models, which our clients mostly are not.
- **NIST AI 600-1** (July 2024) has not changed.
- **OWASP LLM05:2026 Data and Model Poisoning and LLM07:2026 Misinformation:** about training data and
  how far to trust answers. Not visible in the code of a client's app.

## Not compared, because the pages are blocked here

OWASP Top Ten 2025 (its own pages), OWASP ASVS, the risk pages of the OWASP API Security Top 10 2023,
SLSA, the CIS Benchmarks and the CISA KEV catalogue. The list of hosts is in `unreachable.md`. A
candidate from these can still turn up.
