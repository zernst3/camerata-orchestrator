# Can each rule reach the highest severity that its text names?

## In short

**What changed**

1. Eight style rules only note which way the app does it. One mark in the rule file, `note_only = true`, does that, so
   the next such rule needs no code. The note still stands where the app's conventions are shown. A real fault that
   the AI files under such a rule doesn't vanish: it moves to the next rule that fits or gets an id of its own, keeps
   its severity and is held for a person when it was written from the rule itself. Only a medium or low row of which
   the reviewer itself says that the place just uses another way is refused, and that row is kept and counted.
2. ARCH-OBSERVABILITY-SILENT-FAILURE-1 can be medium and stands among the work to do. The other ARCH-OBSERVABILITY
   rules are as they were.
3. PYTHON-FASTAPI-DI-SESSION-1 can be high as a departure from the app's usual way too.
4. The Firebase checks and the check for calls to an AI provider from the browser say critical where the texts do. In
   seven rules the `qualifies` field fits the text again.
5. The proposals for the texts that are too long are in [length-proposals.md](length-proposals.md).
6. The owner's decision of December 26, 2026: twelve rules with several ways can reach the highest severity of their
   text when the finding counts as a departure from the app's usual way too. Critical: JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1,
   JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 and PYTHON-FASTAPI-AUTH-DEPENDENCY-1. High: ARCH-API-DTOS-1,
   ARCH-DESTRUCTIVE-MIGRATION-1, ARCH-FILTER-IN-DATABASE-1, ARCH-STATUS-TRANSITION-1, ARCH-WEBHOOK-EVENT-DEDUP-1,
   ARCH-WORKFLOW-ONE-PATH-1, CICD-PRIVILEGED-DEPLOY-GATE-1, JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 and
   PYTHON-NO-BARE-EXCEPT-1.
7. The same decision for CORS: a finding of SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 is no longer cut to medium, because its
   text rates the fault itself. One below medium is no longer lifted either, because the text names two low cases. A
   CORS finding with an id the AI made up still ends at medium, and so does one of CSHARP-ASPNETCORE-CORS-EXPLICIT-1,
   whose text names no severity.
8. A way that the rule file marks as a fault never counts as a departure from the app's usual way (the owner's decision
   of December 26, 2026). A finding at such a place is a fault and keeps its severity, so the limits of
   JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 and JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1 hold for the mere habit
   only. The engine reads the mark, not the id of the rule. When it isn't known which way a place takes, the finding
   still counts as a departure.
9. An app that mixes styles under one of the eight rules of item 1 no longer holds up the export (the same decision). It
   replaces the ruling of November 20, 2026 for these rules only. A run saved before the rules had their mark still
   waits for a choice.
10. When the engine itself counts a place of a way marked as a fault, its row used to start at low. It starts at the
    highest severity that the rule's text names now, as far as the rule's maximum allows, and it is held for a person,
    because the engine can't know which case of the text it is (the owner's decision of December 27, 2026: rather too
    high than too low when in doubt). A row stays low when the text names no severity and in a report saved before
    this. What the AI reports under the rule keeps its own severity. The row stays under every ruling on the accepted
    ways, and it gives way to a row that already reports the place, a problem of the AI under another rule or a check's:
    that one stays asserted and keeps its own severity, because somebody rated the place there.
11. This branch holds `feat/audit-report-export` and the cases of `claude/next-rules-cases` now.
12. A problem that was cited to several rules is filed under the one that makes it most severe, within the minimum and
    maximum of each. So a medium problem stays high under SUPABASE-AUTH-MFA-PRIVILEGED-1, whose minimum and maximum
    are both high, also when it was cited to a rule without limits.
13. The row that speaks for the whole app, because most of the code takes a way marked as a fault, is held for a person
    when the rule's text names more than one severity. Nobody looked at how serious the places are. It stays in the
    table and keeps its severity. Under a rule that names one severity or none it is as before.
14. The owner's decisions 23-1 to 23-4 of December 27, 2026: ARCH-REQUEST-LIMITS-1 and PYTHON-NO-BLOCKING-IO-ASYNC-1
    can be high, SUPABASE-STORAGE-OBJECT-POLICY-1 can be critical, and SEC-NO-OPEN-REDIRECT-1 names medium and high.
    The fixed limit on open redirects (medium, or high with a token or a password) holds only for a finding with an id
    the AI made up. It lowers none that names a worse effect beside the redirect, such as cross-site scripting.
    `javascript:` counts as one, also with code right behind the colon. PYTHON-NO-BLOCKING-IO-ASYNC-1 can't end below
    medium any more, because its text names nothing lower.

**Which tests are red**

None. The four tests on length that were red here pass with the shorter texts, and the planted cases that two tests in
`crates/cli/tests/` waited for are there.

**What the owner has to decide**

1. For each row that is still in the tables below: raise it as proposed or leave it.
2. ARCH-OBSERVABILITY-SILENT-FAILURE-1 stands among the work to do now, and so do its low findings, in the last tier.
   If only the medium ones should, that needs one more condition.
3. The cuts and limits in [length-proposals.md](length-proposals.md).

**What is still open**

1. A report saved before the eight rules of item 1 had their mark still waits for a choice at the export.
2. When the way of a place isn't known (three or more ways are in use and none lists the place), the finding still
   counts as a departure from the app's usual way, also when the place takes a way marked as a fault. The older step
   `assign_deviation_kinds` doesn't know the way at all.
3. The proof apps hold about 760 KB of new lock files. A dependency scanner may report packages in them, such as
   `next` 15.1.3.
4. When most of the code takes a way marked as a fault, the one row for the whole app is high, also under a rule whose
   text names critical (`apply_alternative_decision` in `crates/server/src/ai_audit/routing.rs`). A person sees it before
   the client does, because every such rule but PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1 names other severities too.

**Kept for the owner or the next round of rules**

They come from the review of the four sentences (December 27, 2026). Nothing of this is changed yet. Where the reviewer
proposed words, they stand here.

1. **A maximum for SEC-SIGNIN-RETURN-ADDRESS-EXACT-1.** The rule has none, and its text names nothing above high. A plain
   redirect filed there as critical stays critical. Proposal: `max_severity = "high"`.
2. **"Without authentication" lifts an open redirect.** When the text of a redirect says so, the minimum for access
   without a sign-in makes it high, although the rule says "An open redirect is medium". The same happens to fault four of
   SUPABASE-STORAGE-OBJECT-POLICY-1. The minimum is an older decision of the owner. The question is which one holds.
3. **Two severities for one case in PYTHON-NO-BLOCKING-IO-ASYNC-1.** The synchronous Supabase client stands under database
   calls (medium) and is also a call to an outside service (high without a shorter timeout). Proposal: "a call through
   the Supabase client to the app's own database counts as a database query".
4. **Two severities for one case in SUPABASE-STORAGE-OBJECT-POLICY-1.** A SELECT policy over a whole public bucket is
   fault four, medium. When invoices of single users lie in it, the new sentence says critical. Proposal, at the end of
   fault four: "When the files are sensitive, the severity of fault two holds."
5. **Reading by people without an account in SUPABASE-STORAGE-OBJECT-POLICY-1.** Fault one names INSERT, UPDATE, DELETE and
   ALL only. Proposal, after "overwrite or delete it. High." in fault one: "When such a policy covers SELECT or ALL on a
   private bucket whose files belong to single users or teams, people without an account can read them, which is high, or
   critical when the files are sensitive as described under fault two."
6. **Files that the code shows and that aren't sensitive.** Reading them has no severity in the same rule. The reviewer
   would call it high, as before.
7. **Account takeover beside a redirect.** Under an id the AI made up, a redirect that also says "Anybody can set a new
   password for any member" ends at high, and one that says "A stranger takes over the account of any user" ends at
   medium. Proposal: "account takeover", "takes over the account" and "set a new password" join the list of worse effects.
8. **Rules of the customer's own under the limit on redirects.** Such a rule has a text that rates the fault too.
   Proposal: leave it out of the limit, like a rule of the library.

## How it is measured

The test `severity_reach_tests` in `crates/server` goes over every rule, finds the highest severity its text names and
sends findings with that severity through the code that sets the final one. It asks no model. It tries five cases: a
plain finding, one that counts as a departure from the app's usual way, one in a test file for the rules about tests,
one told in the rule's own words, and the rows of the checks that are no AI. Caps by the number of places: there is
one, the share of places. A place that differs from two thirds of the app is a departure and ends at
`deviation_ceiling`, which is medium when the rule sets nothing. No other count lowers a severity.

The test writes the numbers and the two tables below, and it turns red when a new rule or cap adds a contradiction or
when a listed one is gone. `UPDATE_SEVERITY_REACH=1 cargo test -p camerata-server --lib severity_reach` writes them
again.

<!-- counts: written by the test -->
500 rules were read. The text of 268 names a severity. For 0 of them the engine
holds a finding below the highest one, in the cases of the first table.
<!-- end of counts -->

## Findings of the AI

<!-- findings of the AI: written by the test -->
| Rule | The text's words | Names | Ends at | The cap | File | Proposal |
| --- | --- | --- | --- | --- | --- | --- |
<!-- end of findings of the AI -->

## Rows of checks that are no AI

Here the check itself gives every row one severity. The AI can still report the same place higher.

<!-- rows of checks: written by the test -->
| Rule | The text's words | Names | Ends at | The cap | File |
| --- | --- | --- | --- | --- | --- |
| ARCH-RESOURCE-LIFECYCLE-1 | It is high when each request or message leaves a process, a connection or an open file behind on its ordinary path, and medium otherwise. | high | medium | the check gives its rows a fixed severity | `crates/checks/src/resource_lifecycle_checker.rs` |
| FIREBASE-FUNCTIONS-AUTH-1 | It is critical when private data can be read or changed with no login, and high when any signed in user can do it. | critical | medium | the check gives its rows a fixed severity | `crates/checks/src/firebase/functions_checker.rs` |
| SEC-NO-AI-REVIEWER-INSTRUCTIONS-1 | Severity is high when the text covers the whole project or stands beside code that decides about access, money or outside input or that holds a secret or a security setting, and medium otherwise. | high | medium | the check gives its rows a fixed severity | `crates/checks/src/ai_reviewer_injection_checker.rs` |
| SEC-NO-COMMAND-INJECTION-1 | Whoever controls the value can run their own commands on the server, which is critical when anyone can send the value, also after signing up by themselves, and high when only staff or invited people can. | critical | high | the check gives its rows a fixed severity | `crates/server/assets/semgrep-rules/security.yml` |
| SEC-NO-HARDCODED-SECRETS-1 | In a file that describes infrastructure or a CI workflow, one that belongs to a production system or opens private data is critical. | critical | high | the check gives its rows a fixed severity | `crates/server/assets/semgrep-rules/security.yml` |
| SEC-NO-RAW-SQL-CONCAT-1 | critical when a text or a column name from a request, a file, a message or another outside source reaches the statement; high for another value from outside whose type is not checked at run time (a TypeScript type is no check); medium for a text that comes from the app's own database. | critical | high | the check gives its rows a fixed severity | `crates/server/assets/semgrep-rules/security.yml` |
| SEC-NO-UNSAFE-DESERIALIZATION-1 | Whoever wrote the data can run their own code on the server, which is critical when anyone can send the data, also after signing up by themselves, and high otherwise. | critical | high | the check gives its rows a fixed severity | `crates/server/assets/semgrep-rules/security.yml` |
| SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | It is critical when visitors without an account can read sensitive data this way, and high otherwise. | critical | high | the check gives its rows a fixed severity | `crates/checks/src/supabase/cross_tenant_definer_read_checker.rs` |
| SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | It is critical when visitors can call the function or when it hands out a role, and high otherwise. | critical | high | the check gives its rows a fixed severity | `crates/checks/src/supabase/privileged_no_authz_checker.rs` |
<!-- end of rows of checks -->

Proposals:

- **SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1:** critical when visitors may call the function (the check for text put into a
  statement already works that out) or when it writes to a table that gives rights. High otherwise.
- **SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1:** critical when visitors may call the function, high otherwise. The
  check can't tell whether the data is sensitive, so in doubt it would say critical.
- **FIREBASE-FUNCTIONS-AUTH-1:** critical when the function has no check at all and reads or changes data, high when
  it only asks for a login.
- **SEC-NO-AI-REVIEWER-INSTRUCTIONS-1:** high when the text stands in a file for the whole project, such as
  `AGENTS.md`, medium otherwise.
- **ARCH-RESOURCE-LIFECYCLE-1:** high when the open file, process or connection is in code that answers a request.
- **The bundled Semgrep patterns:** let a pattern name its own severity, so that a query built from a request can be
  critical. Today "error" is the highest word that Semgrep has, and it is read as high.

## Cases the test can't see

A check can say the right severity in one case and a lower one in another. I found these by reading the code. Nothing
here was changed.

| Rule | The text's words | What the engine does | File | Proposal |
| --- | --- | --- | --- | --- |
| FIREBASE-RULES-OPEN-1, FIREBASE-RTDB-RULES-OPEN-1, FIREBASE-STORAGE-RULES-OPEN-1 | An open read is critical when it shows private data, and high otherwise. | An open read of one named collection, node or folder is medium and held for a person, whatever its name says. | `crates/checks/src/firebase/grant_rules.rs`, `rtdb_rules.rs` | High and still held for Firestore and the Realtime Database. Critical when the name says private data, such as `users` or `messages`. |
| FIREBASE-RULES-OPEN-1 | An open create alone is medium, high when it covers all documents | An open create alone is medium for all documents too. | `crates/checks/src/firebase/grant_rules.rs` | High when it covers all documents. |
| FIREBASE-STORAGE-RULES-OPEN-1 | It is also high when others can read private files with an account or can replace or delete files | A read of the whole bucket with an account is medium. A write to a folder with a public name with an account is medium and held. | `crates/checks/src/firebase/grant_rules.rs` | High for the read of the whole bucket. Leave the public folder as it is: Firebase shows that way in its own example. |
| Every Firebase rule | critical, as above | When the rules file may not be the one in use, such as an example file, critical ends at high and the row is held. | `crates/checks/src/firebase/grants.rs` | Keep it: the doubt is about the file and a person looks at the row. |
| Every rule on tests | at most high | Critical ends at high. | `crates/server/src/ai_audit/severity_rules.rs` | Keep it: no text of these rules names critical. |
| Every rule whose finding talks of a check of rights in the browser only | its own severity | Critical ends at high, unless the words name an access with no login. | `crates/server/src/ai_audit/severity_rules.rs` | Apply it only when no rule on access rights is cited. |
| Every rule | its own severity | A finding that says of itself "may be intentional" or that only asks for a confirmation ends at low, and so does every finding in a test file. | `crates/server/src/ai_audit/severity_rules.rs` | Keep both, but hold a critical or high one for a person at its own severity. |
