# Test cases that need another severity or a new case

The cases for single rules (`camerata prove-rule`) are on the branch `test/rule-cases` and weren't changed
here. I compared all 222 planted faults and 312 look-alikes of the changed rules there with the new texts.
`lowest_severity` in a key is the lowest severity that passes, so a case that asks for too little still
passes and proves too little. A key also quotes its rule's text in a comment. 73 of these comments quote a
sentence that now reads differently.

## 1. The case is wrong now

These rules report nothing any more (decision 15). A planted fault for them can't be found, so the case has to
go, and the rule needs a place on the list of rules without a case.

| Rule | Planted fault |
| --- | --- |
| ARCH-CURSOR-PAGINATION-1 | diary-by-page-number-among-cursors |
| ARCH-MONOLITH-FIRST-1 | postage-asked-over-the-network |
| JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1 | one-component-declared-in-a-module |
| JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1 | one-card-of-three-as-a-class |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 | units-reducer-by-hand |
| PROC-FEATURE-FLAGS-1 | calendar-file-hidden-by-the-environment |

PYTHON-TESTING-PARAMETRIZE-1 and SQL-AUDIT-COLUMNS-1 have no case and need none. The text of all eight is only
half of what decision 15 wants: the engine still reports a place that departs from the usual way.

## 2. Another lowest severity

| Rule | Planted fault | Now in the key | By the new text |
| --- | --- | --- | --- |
| AI-APP-FAILURE-HANDLED-1 | list-that-broke-off-looks-finished (only shown) | low | medium, half an answer is shown as a whole one |
| ARCH-ATOMIC-UPDATE-1 | last-seat-sold-twice | medium | high |
| ARCH-CURRENCY-CONSISTENCY-1 | yen-charged-a-hundred-times | medium | high |
| ARCH-EXTERNAL-EFFECT-RECORDED-1 | courier-ordered-and-forgotten | medium | high |
| ARCH-PAYMENT-RECONCILIATION-1 | patron-for-life-after-one-payment | medium | high |
| ARCH-STATUS-TRANSITION-1 | refunded-order-back-on-the-packing-table | medium | high |
| ARCH-STATUS-TRANSITION-1 | membership-copied-out-of-the-event | low | high if the membership opens something, otherwise low |
| FIREBASE-RULES-OWNERSHIP-1 | booked-hour-taken-over | medium | high, a booking is a place in a shared list |
| JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1 | volunteer-list-behind-the-proxy-alone | low | medium |
| SEC-NO-SECRET-FILE-1 | settings-of-the-live-server-with-its-secrets | high | critical |
| SEC-NO-UNSAFE-HTML-SINK-1 | review-shown-as-raw-html | medium | high |
| SQL-TIMESTAMPTZ-1 | seven-hours-too-many | medium | high, the drivers pay by it |
| UI-SHARED-STATE-1 | branch-in-the-store-and-in-the-layout | low | medium, an order can go to the wrong branch |

Three keep their severity, but the text allows more when the caller can sign up alone, so the app of the case
should say how people get an account: SEC-NO-COMMAND-INJECTION-1 (title-of-a-clip-read-by-the-shell),
SEC-NO-UNSAFE-DESERIALIZATION-1 (uploaded-draft-read-with-the-full-loader) and
AI-APP-NO-BROWSER-PROVIDER-CALLS-1 (provider-key-handed-to-the-page). For SEC-NO-SENSITIVE-DATA-IN-LOGS-1
(national-insurance-number-in-the-log, medium) the text doesn't say whether such a number is "the number of an
identity document", which is high.

## 3. No severity in the key, and the text gives one now

| By the new text | Cases |
| --- | --- |
| critical | AI-APP-NO-BROWSER-PROVIDER-CALLS-1 (unless the team creates the accounts) |
| high | ARCH-API-DTOS-1, ARCH-DB-CONNECTION-REUSE-1, ARCH-EXPAND-CONTRACT-1, ARCH-INSTANCE-STATE-1, ARCH-JOB-SAFE-RERUN-1, ARCH-MULTI-WRITE-ATOMIC-1, ARCH-UTC-TIMESTAMPS-1, CICD-PIN-THIRD-PARTY-ACTIONS-1, JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1, JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1, SEC-CSRF-SERVER-RENDERED-FORMS-1, SEC-NO-AI-REVIEWER-INSTRUCTIONS-1, SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1, SUPABASE-AUTH-ANON-SIGNIN-1, SUPABASE-AUTH-MFA-PRIVILEGED-1 |
| medium | ARCH-HOT-READ-CACHE-1, ARCH-MIDDLEWARE-FIRST-1, ARCH-NO-BLOCKING-IN-ASYNC-1, ARCH-NO-LEAKY-ERROR-DETAILS-1, ARCH-OPTIONAL-SERVICE-FAILURE-1, ARCH-OUTBOUND-TIMEOUT-1, ARCH-PARALLEL-INDEPENDENT-1, ARCH-RESOURCE-LIFECYCLE-1, ARCH-RETRY-BOUNDED-1, ARCH-SLOW-WORK-OUT-OF-REQUEST-1, ARCH-TRIGGER-ENV-1, ARCH-TRUNK-SYNC-1, CICD-LEAST-PRIVILEGE-TOKEN-1 (high if an outside action isn't pinned), JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1, JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1, JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1, JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1, JAVASCRIPT-REACT-RULES-OF-HOOKS-1, JAVASCRIPT-REDUX-NO-STATE-MUTATION-1, JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1, JAVASCRIPT-VUE-NO-DIRECT-DOM-1, ORCH-CONFORMANCE-1, ORCH-ENV-GATED-QUALITY-1, ORCH-NEW-PATH-TESTS-1, ORCH-PREREVIEW-1, PROC-CI-MIGRATION-HYGIENE-1, PROC-MIGRATION-ROLE-GRANTS-1 (high if noting a dose is a main path), PYTHON-FASTAPI-DI-SESSION-1, PYTHON-FLASK-APP-FACTORY-1, PYTHON-TESTING-FILE-NAMING-1, PYTHON-TESTING-FIXTURES-CONFTEST-1, PYTHON-TESTING-MOCK-BOUNDARIES-1, SQL-DB-INDEX-1, SQL-DB-INDEX-2, SQL-DB-NPLUSONE-1, SQL-INVARIANTS-CONSTRAINTS-1, TESTING-ARRANGE-ACT-ASSERT-1 (reduced-total-checked-under-a-condition), UI-CONSENT-GATED-1, UI-UTC-DATES-1 |
| low | ARCH-API-VERSIONING-1, ARCH-LOAD-IN-STEPS-1 (boats-and-duties-wait-for-the-tides), ARCH-NO-CROSS-BOUNDARY-IMPORTS-1, ARCH-READ-NEEDED-COLUMNS-1 (insurance-list-with-the-long-texts), ARCH-REQUEST-LIMITS-1 (score-of-any-size-from-the-team), ARCH-STRUCTURED-ERRORS-1 (sold-out-reported-as-a-server-failure), JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1, PYTHON-EXPLICIT-IMPORTS-1 (freight-names-out-of-nowhere), PYTHON-NO-BARE-EXCEPT-1 (heart-shown-and-forgotten), PYTHON-TESTING-UNIT-LAYOUT-1, PYTHON-TYPE-HINTS-1, SEC-NO-QUERY-GRAMMAR-INJECTION-1 (search-text-pasted-with-policies-behind-it), TESTING-ARRANGE-ACT-ASSERT-1 (three-behaviours-of-the-counter-in-one), TESTING-DETERMINISTIC-1, TESTING-MEANINGFUL-ASSERTION-1, UI-AUTH-TOKEN-STORAGE-1 (session-cookie-without-samesite), UI-ERROR-BOUNDARY-1 (routes-without-an-error-element), UI-QUERY-LIBRARY-1 |

ARCH-OBSERVABILITY-SILENT-FAILURE-1 (price-that-was-not-saved) should be medium by decision 12. The server still
caps every ARCH-OBSERVABILITY rule at low, so a key with medium would fail until that changes.

## 4. The place of the finding

These texts say now where the finding stands. Compare the place in the key: FIREBASE-APP-CHECK-1,
FIREBASE-RULES-TESTS-1, ORCH-CONFORMANCE-1, ORCH-NEW-PATH-TESTS-1, ORCH-PREREVIEW-1, TESTING-FILES-FOUND-1 and
UI-REACT-HOOKS-LINT-1 (3.119 to 3.126).

## 5. Look-alikes

None of the 312 pieces of correct code became a fault, as far as their notes show.

## 6. The cases in `docs/design/next-rules/cases/`

| Rule | Case | Change |
| --- | --- | --- |
| ARCH-MESSAGE-RECIPIENT-FIXED-1 | form-behind-an-open-login | high in place of medium (2.21). The comment in both keys quotes the old sentence. |
| SEC-SECRET-COMPARED-SAFELY-1 | the only case | None. The rule stays at low (decision 1). |
| ARCH-SERVER-AUTHZ-1 | a new case | A secret check that lets everybody in while the setting is missing: medium, and critical when the files show that the live app runs without it (2.31, decision 2). |
| ARCH-RESPONSE-FIELD-PROJECTION-1, ARCH-NO-TEST-BRANCH-1, SUPABASE-RLS-PERMISSIVE-TRUE-1, ORCH-NEW-PATH-TESTS-1, ARCH-BOUNDARY-VALIDATION-1, ARCH-SERVER-AUTHZ-1 | all | The comment quotes the draft. Compare it with the final sentence. The severities fit. |

All six new rules have their cases there. Two tests of the command line crate ask for them in the library's own
folder, see the last section.

## 7. New cases that are worth it

- SUPABASE-AUTH-GETSESSION-SERVER-1: the token is checked and an email address from `getSession()` still decides
  (3.01).
- ARCH-STATUS-TRANSITION-1: an older event that opens access again, at high (3.27).
- SEC-NO-UNSAFE-HTML-SINK-1: a value that a link carries (3.31).
- FIREBASE-RTDB-RULES-OPEN-1: a public parent over a private child whose rule has no effect (C5).
- SUPABASE-AUTH-PASSWORD-POLICY-1: the setting in `config.jsonc` (3.137).
- FIREBASE-RULES-AUTH-ONLY-1: any account may write to the collection of administrators, at critical (decision 4).
- FIREBASE-STORAGE-RULES-OPEN-1: private files that anyone reads without a login, at critical (decision 11).
- ARCH-OBSERVABILITY-SILENT-FAILURE-1: a caught error whose failure isn't a save, at low (decision 12).
- SEC-CSRF-SERVER-RENDERED-FORMS-1, SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 and ARCH-RESOURCE-LIFECYCLE-1: the cases
  that were "low at most", once the owner has looked at MERGED.md.
- The new cases that COMPARED.md asks for: an id that exists and is the wrong one (2.01), one model under two
  names (2.06), a secret check while the setting is missing (2.31) and `app.run(debug=True)` in a container that
  starts the file itself (2.54).

## 8. What stays red until the cases are in

- `crates/cli/tests/prove_rule_cases.rs` wants a case for each new rule or a line in `without-case.txt`, whose
  length may only go down. The six new rules have neither on this branch.
- `crates/cli/tests/arch_proof_apps.rs` wants a planted case in a proof app for each new ARCH rule:
  ARCH-DEPENDENCY-VERSIONS-FIXED-1 and ARCH-MESSAGE-RECIPIENT-FIXED-1. Nobody has written one yet. A single rule
  case doesn't count there.
