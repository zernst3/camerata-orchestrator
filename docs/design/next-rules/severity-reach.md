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

**Which tests are red and why**

Four tests on length, in `crates/server/src/ai_audit/agent_finder/run/tests/`. The approved texts are longer than
their limits, and both the texts and the limits are the owner's decision:

- `outside_services::call_limits::the_text_stays_short_enough_to_send_with_every_part`
- `more_than_one_server::instance_state::the_text_stays_short_enough_to_send_with_every_part`
- `data_kept_together::the_three_rules_stay_short_enough_to_send_with_every_part`
- `outside_services::the_eleven_rules_together_stay_short_enough_to_send_with_every_part`

Two tests in `crates/cli/tests/` stay red until the six new rules have their cases, as section 8 of
[CASES.md](decided/CASES.md) says:

- `prove_rule_cases::a_rule_the_ai_reads_has_a_case_or_stands_on_the_shrinking_list`
- `arch_proof_apps::every_architecture_rule_of_the_library_is_proven_or_on_the_frozen_list`

Two tests gave no result: `runner_adoption_tests::a_resumed_30k_site_calibration_resubmits_nothing_already_absorbed` and
its twin with a warm call were still running after 25 minutes on a small machine. All other tests of `camerata-server
--lib` and of `camerata-rules` are green.

**What the owner has to decide**

1. For each row of the three tables below: raise it as proposed or leave it. I changed none of them. Most urgent are the
   14 rules with several ways whose text names high or critical. As soon as most of the app does it right, a fault under
   them counts as a departure and ends at medium, and under JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 and
   JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1 even at low. I propose a `deviation_ceiling` at the highest severity each
   text names. The CORS clamp in the third table is a case of the same kind.
2. When an app takes two ways under one of the eight style rules, the export still waits for a person to choose one.
   That is the owner's ruling of November 20, 2026 for every rule with a choice, so I left it. Since these rules only
   note, I propose to leave them out of it.
3. ARCH-OBSERVABILITY-SILENT-FAILURE-1 stands among the work to do now, and so do its low findings, in the last tier.
   If only the medium ones should, that needs one more condition.
4. The cuts and limits in [length-proposals.md](length-proposals.md).

**When this is merged with `feat/audit-report-export`**

- Set `AUDIT_PROMPT_SCHEMA_VERSION` to 10 and take new pins. Both branches raised it from 8 to 9, each for a change of
  its own. With 9, an answer saved on the other branch would still hold reports under the eight style rules.
- Write the tables again. Pull request 1840 on that branch already lets the rules about tests keep their severity in
  test files, so their nine rows go.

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
500 rules were read. The text of 264 names a severity. For 23 of them the engine
holds a finding below the highest one, in the cases of the first table.
<!-- end of counts -->

## Findings of the AI

<!-- findings of the AI: written by the test -->
| Rule | The text's words | Names | Ends at | The cap | File | Proposal |
| --- | --- | --- | --- | --- | --- | --- |
| ARCH-API-DTOS-1 | req.body })`, `Object.assign(user, body)`, `User(**payload)`), when the record has a field that the caller must not set, such as a price or the status of an order. It is high. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| ARCH-DESTRUCTIVE-MIGRATION-1 | Severity is high when data is lost and the names point to payments, orders, users, files or messages and medium otherwise. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| ARCH-FILTER-IN-DATABASE-1 | One query is one problem, high only when a wrong total decides what someone pays or is paid, medium when a figure or a list can be wrong or a page or a request that people wait for loads the whole table and low otherwise. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| ARCH-STATUS-TRANSITION-1 | It is high when the status moves money, goods or access, also when an older event can overwrite a newer status there, and medium otherwise. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| ARCH-WEBHOOK-EVENT-DEDUP-1 | It is high when money, credit, a longer term or goods go out twice, or when a customer never gets what they paid for. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| ARCH-WORKFLOW-ONE-PATH-1 | The finding names the function and what is left out. It is high when that is a check on money, stock or access. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| CICD-PRIVILEGED-DEPLOY-GATE-1 | A step that deletes production data or infrastructure is at least high. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1 | It is also a fault, and a high one, to save the whole body to a record that has fields the caller must not set, such as a price or the status of an order, when neither `whitelist: | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1 | It is critical when private data can be read or changed, or an administrator's work can be done, without a login, and high otherwise, such as for a route that costs money for each call. | critical | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "critical"` in the rule. |
| JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1 | The next user who calls the same address then gets the first user's data, because guards run before the interceptor and let that user in. That is high, and critical for private data. | critical | low | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "critical"` in the rule. |
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | Both are critical when somebody without a login can read private data that way, and high otherwise. | critical | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "critical"` in the rule. |
| JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1 | Then the other tests don't run, in the same file with Jest and in the whole project with Playwright, and the run can still be green. That is medium. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1 | That is high, and critical for private data or a sign-in token. | critical | low | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "critical"` in the rule. |
| PYTHON-FASTAPI-AUTH-DEPENDENCY-1 | It is critical when private data can be read or changed without a login. | critical | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "critical"` in the rule. |
| PYTHON-NO-BARE-EXCEPT-1 | This third fault is high when a payment, an order or what a customer entered is lost for good that way, medium when the app or a person then acts on the wrong answer, such as a parcel sent to the old address, and low when only the screen is wrong until the next visit. | high | medium | the row counts as a departure from the app's usual way | `crates/rules/src/severity_bounds.rs` | Set `deviation_ceiling = "high"` in the rule. |
| PYTHON-TESTING-FILE-NAMING-1 | two tests with the same name in one file or one class, where the second replaces the first and the first never runs. It is medium, because the test never runs. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| PYTHON-TESTING-FIXTURES-CONFTEST-1 | It is medium when the result of another test depends on what stays behind, and low otherwise. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| PYTHON-TESTING-MOCK-BOUNDARIES-1 | It is medium when the test then calls a real outside service or can no longer fail, and low otherwise. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| TESTING-ARRANGE-ACT-ASSERT-1 | the test then passes without having checked anything. This third form is medium, the other two are low. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| TESTING-DETERMINISTIC-1 | It is medium when the test is for sign-in, rights or payment and low otherwise. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| TESTING-FILES-FOUND-1 | It is medium when the file is the only test for sign-in, rights, payment or another main action and low otherwise. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| TESTING-MEANINGFUL-ASSERTION-1 | It is medium when the test is for sign-in, rights or payment and low otherwise. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
| TESTING-PYRAMID-1 | This second fault is medium when the check that no test runs is a login check or a check of rights, and low when it is a check of the input. | medium | low | every finding in a test file ends at low | `crates/server/src/ai_audit/severity_rules.rs` | Decided already: pull request 1840 takes the rules about tests out of this cap, and the row goes when that work is merged. |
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
| SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 | It is high when a page of another site can read data of a signed-in user | A finding on CORS ends at exactly medium, unless its words name an access with no login. | `crates/server/src/ai_audit/severity_rules.rs` | Let the rule's text decide and take the clamp out for this rule. |
| Every rule on tests | at most high | Critical ends at high. | `crates/server/src/ai_audit/severity_rules.rs` | Keep it: no text of these rules names critical. |
| Every rule whose finding talks of a redirect to an address from outside | its own severity | The finding ends at exactly medium, or at exactly high when the address gets a token or a password. | `crates/server/src/ai_audit/severity_rules.rs` | Apply it only to findings of the rule on open redirects. |
| Every rule whose finding talks of a check of rights in the browser only | its own severity | Critical ends at high, unless the words name an access with no login. | `crates/server/src/ai_audit/severity_rules.rs` | Apply it only when no rule on access rights is cited. |
| Every rule | its own severity | A finding that says of itself "may be intentional" or that only asks for a confirmation ends at low, and so does every finding in a test file. | `crates/server/src/ai_audit/severity_rules.rs` | Keep both, but hold a critical or high one for a person at its own severity. |
| Every rule with a marked fault among its options | its own severity | When the engine itself counts the places that take the way marked as a fault, each row starts at low, as for any other departure. For PYTHON-FASTAPI-DI-SESSION-1 this is a shared session that only the count finds. What the AI reports keeps its severity. | `crates/server/src/conventions.rs` | Start such a row at the highest severity of the rule's text and hold it for a person. |
