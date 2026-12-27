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
   text rates the fault itself. One below medium is still lifted to medium. A CORS finding with an id the AI made up
   still ends at medium, and so does one of CSHARP-ASPNETCORE-CORS-EXPLICIT-1, whose text names no severity.
8. This branch holds `feat/audit-report-export` and the cases of `claude/next-rules-cases` now. The prompt version is 10,
   because both sides had taken 9, each for a change of its own.

**Which tests are red and why**

Four tests on length, in `crates/server/src/ai_audit/agent_finder/run/tests/`. The approved texts are longer than
their limits, and both the texts and the limits are the owner's decision:

- `outside_services::call_limits::the_text_stays_short_enough_to_send_with_every_part`
- `more_than_one_server::instance_state::the_text_stays_short_enough_to_send_with_every_part`
- `data_kept_together::the_three_rules_stay_short_enough_to_send_with_every_part`
- `outside_services::the_eleven_rules_together_stay_short_enough_to_send_with_every_part`

A fifth test, `every_architecture_rule_of_the_library_is_proven_or_on_the_frozen_list` in
`crates/cli/tests/arch_proof_apps.rs`, wants a planted case in a proof app for ARCH-DEPENDENCY-VERSIONS-FIXED-1 and
ARCH-MESSAGE-RECIPIENT-FIXED-1, and nobody has written one. The cases under `prove-rule` don't count there. The list of
rules without a case and the list of missing shapes are both at their highest allowed length, so it takes six cases for
each of the two rules, or the owner allows a longer list.

`crates/cli/tests/prove_rule_cases.rs`, which also waited for cases of the six new rules, has them now.

**What the owner has to decide**

1. For each row that is still in the three tables below: raise it as proposed or leave it.
   JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 and JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1 keep their limit at low,
   because a higher one would rate the mere habit higher as well. Their marked fault, data of one user that reaches
   another, isn't meant to count as a departure at all. I propose that the engine never counts a finding of an option
   marked as a fault as one.
2. When an app takes two ways under one of the eight style rules, the export still waits for a person to choose one.
   That is the owner's ruling of November 20, 2026 for every rule with a choice, so I left it. Since these rules only
   note, I propose to leave them out of it.
3. ARCH-OBSERVABILITY-SILENT-FAILURE-1 stands among the work to do now, and so do its low findings, in the last tier.
   If only the medium ones should, that needs one more condition.
4. The cuts and limits in [length-proposals.md](length-proposals.md).
5. The two new architecture rules without a planted case in a proof app: write twelve cases or allow a longer list.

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
500 rules were read. The text of 264 names a severity. For 2 of them the engine
holds a finding below the highest one, in the cases of the first table.
<!-- end of counts -->

## Findings of the AI

<!-- findings of the AI: written by the test -->
| Rule | The text's words | Names | Ends at | The cap | File | Proposal |
| --- | --- | --- | --- | --- | --- | --- |
| JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 | The next user who calls the same address then gets the first user's data, because guards run before the interceptor and let that user in. That is high, and critical for private data. | critical | low | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Leave the limit: it is for the mere habit. Never count a finding of the option that is marked as a fault as a departure. |
| JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1 | That is high, and critical for private data or a sign-in token. | critical | low | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Leave the limit: it is for the mere habit. Never count a finding of the option that is marked as a fault as a departure. |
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
| Every rule whose finding talks of a redirect to an address from outside | its own severity | The finding ends at exactly medium, or at exactly high when the address gets a token or a password. | `crates/server/src/ai_audit/severity_rules.rs` | Apply it only to findings of the rule on open redirects. |
| Every rule whose finding talks of a check of rights in the browser only | its own severity | Critical ends at high, unless the words name an access with no login. | `crates/server/src/ai_audit/severity_rules.rs` | Apply it only when no rule on access rights is cited. |
| Every rule | its own severity | A finding that says of itself "may be intentional" or that only asks for a confirmation ends at low, and so does every finding in a test file. | `crates/server/src/ai_audit/severity_rules.rs` | Keep both, but hold a critical or high one for a person at its own severity. |
| Every rule with a marked fault among its options | its own severity | When the engine itself counts the places that take the way marked as a fault, each row starts at low, as for any other departure. For PYTHON-FASTAPI-DI-SESSION-1 this is a shared session that only the count finds. What the AI reports keeps its severity. | `crates/server/src/conventions.rs` | Start such a row at the highest severity of the rule's text and hold it for a person. |
