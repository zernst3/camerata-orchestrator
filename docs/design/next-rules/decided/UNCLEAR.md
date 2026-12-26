# Part 3: sentences that the authors of the test cases found unclear

143 points in 139 rules. No rule was changed. Each proposal is only that: a proposal. `RULES-PART-3.md` has the rules they are about.

Work through the parts in this order and stop at the end of a part when your limit gets close. Say in your result where you stopped.

## A. Something can be missed or rated too low

The most important part.

### A1. `SUPABASE-AUTH-GETSESSION-SERVER-1` (at least high)
- Now: "when nothing is decided before the check has passed"
- Why: The check covers the token and not the user object beside it in the cookie. Code that takes the user's id from `getSession()` after `getClaims()` has passed trusts a value that the caller can change. One author tried it: the check passes for one user, and the session names another.
- Proposal: Add behind it: ", and the user's id and role come from the checked answer and not from the session".

### A2. `ARCH-OBSERVABILITY-SILENT-FAILURE-1` (at most low)
- Why: A customer's lost save with "saved" on the screen is high in ARCH-MAIN-PATH-COMPLETE-1 and at most low here. Which of the two it is depends only on whether nothing was sent or the error was caught and dropped. The owner only skims low.
- Proposal: Add to the directive: "When a save, a payment or a deletion of a user failed and the app says that it worked, the finding belongs to ARCH-MAIN-PATH-COMPLETE-1 where that rule is in your list." And the same in ARCH-MAIN-PATH-COMPLETE-1.

### A3. `UI-IMAGE-COMPONENT-1` (at most low)
- Now: "The app has an image component of its own, and screens may use it or show pictures in another way."
- Why: The first accepted way reports a mix, the last one allows it. So the last one can excuse every finding.
- Proposal: Limit the last way: "The app says that its screens are still moving to its own image component, and until then they may show pictures in another way."

### A4. `PYTHON-TESTING-UNIT-LAYOUT-1` (at most low)
- Now: "At most a remark is due when a project documents one place for its tests and new files don't follow it."
- Why: Files don't show which one is new, and "at most" makes silence a right answer too.
- Proposal: "A remark at low severity is due when a project documents one place for its tests and some files don't follow it."

### A5. `PYTHON-TYPE-HINTS-1` (at most low)
- Now: "At most a remark is due where a hint plainly contradicts the code"
- Why: "At most" makes silence a right answer too.
- Proposal: "A remark at low severity is due where a hint plainly contradicts the code"

### A6. `JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1` (no limits)
- Now: "When `proxy.ts` is the only check for a page that reads private data on request"
- Why: With a check in the layout as well, the proxy isn't the only one, and the page still has none of its own.
- Proposal: "When `proxy.ts`, with or without a check in a layout, is the only check for a page that reads private data on request"

### A7. `JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1` (at most medium)
- Why: A header that is set for uploaded files and not for the pages is "set somewhere", so it isn't clear whether it is the fault.
- Proposal: Add: "A header that is set only for the files and not for the pages is the same fault, at low."

### A8. `CICD-PRIVILEGED-DEPLOY-GATE-1` (at least medium)
- Why: A step that deletes production data in a job with a named environment: its reviewers may be the people who are asked, and the file doesn't show whether there are any.
- Proposal: Add: "When such a step runs in a named environment, the answer is not determined, and the finding says that the reviewers must be looked up."

### A9. `CICD-NO-SECRETS-ON-FORK-PR-1` (at least high)
- Why: GitHub now blocks `pull_request_target` in public repositories unless the owner allows it. The setting isn't in the files.
- Proposal: Add: "GitHub's own policy for this trigger is a setting that the files don't show. The fault stays one."

## B. Rules whose text never says how severe the fault is

The reviewer sees a lowest and a highest severity at most and has to guess between them. For each: is the sentence true, can it be decided from the code, and does it rate a serious case too low? In doubt a fault is rated too high rather than too low.

- B1 `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` (at least high, at most critical): "Severity is critical when anyone can open the page that holds the key, and high when only people with an account given by the team can."
- B2 `SEC-NO-AI-REVIEWER-INSTRUCTIONS-1` (at least medium, at most high): "Severity is high when the text stands beside code that decides about access, money or outside input or covers the whole project, and medium otherwise."
- B3 `SUPABASE-AUTH-ANON-SIGNIN-1` (at least high): "It is critical when a guest can reach money, roles or other people's private data, and high otherwise."
- B4 `SUPABASE-AUTH-MFA-PRIVILEGED-1` (at least high): "It is critical when the privileged person can move money or give roles, and high otherwise."
- B5 `SUPABASE-EXPOSURE-SCHEMAS-1` (at least medium): "It is high when a function or table in that schema can be used by the API roles, and medium otherwise."
- B6 `SUPABASE-REALTIME-PRESENCE-IDENTITY-1` (at least medium, at most high): "It is high for tokens, an email address or a phone number, and medium for any other personal field."
- B7 `ARCH-ATOMIC-UPDATE-1` (at least medium, at most high): "Severity is high when money, credit or something that was paid for can be given out twice, and medium otherwise."
- B8 `ARCH-EXTERNAL-EFFECT-RECORDED-1` (at least medium, at most high): "Severity is high when money was taken or is owed for the lost effect, and medium otherwise."
- B9 `ARCH-CURRENCY-CONSISTENCY-1` (at least medium): "It is high when a customer is charged or refunded the wrong sum, and medium when it is only shown or stored."
- B10 `SQL-PRIVILEGED-WRITE-AUDIT-1` (at least medium): "It is medium."
- B11 `ARCH-EXACT-DECIMALS-1` (at least medium): "It is medium when the amount is only calculated that way and stored exactly."
- B12 `SQL-INVARIANTS-CONSTRAINTS-1` (no limits): "It is high when the wrong row moves money or gives access, and medium when it breaks a page or a job."
- B13 `ARCH-EXPAND-CONTRACT-1` (no limits): "It is high when the running version fails on a main path during the release, and medium otherwise."
- B14 `PROC-MIGRATION-ROLE-GRANTS-1` (no limits): "It is high when the app can't use the table after the migration, and medium otherwise."
- B15 `PROC-CI-MIGRATION-HYGIENE-1` (no limits): "It is medium."
- B16 `ARCH-JOB-SAFE-RERUN-1` (at least medium, at most high): "It is high when money, credit or goods go out twice, and medium otherwise."
- B17 `ARCH-MULTI-WRITE-ATOMIC-1` (at least medium, at most high): "It is high when the half that is saved concerns money, stock or access, and medium otherwise."
- B18 `ARCH-STATUS-TRANSITION-1` (at least low, at most high): "It is high when the status moves money, goods or access, and medium otherwise. Only the status copied out of an older event is low."
- B19 `SEC-CSRF-SERVER-RENDERED-FORMS-1` (no limits): "It is high when the request moves money, deletes data or changes how a user signs in, and medium otherwise."
- B20 `SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1` (no limits): "It is high when a page can read data of a signed-in user or change something in their name."
- B21 `ARCH-NO-LEAKY-ERROR-DETAILS-1` (no limits): "Raw error text in a response is medium."
- B22 `SEC-NO-UNSAFE-HTML-SINK-1` (no limits): "It is high when the value of one person is shown to other people, and medium otherwise."
- B23 `SEC-NO-SENSITIVE-DATA-IN-LOGS-1` (at least medium): "A secret is high, a sensitive personal value medium."
- B24 `CICD-LEAST-PRIVILEGE-TOKEN-1` (no limits): "It is high when the job runs code from outside the repository with a token that can write, and medium otherwise."
- B25 `CICD-PIN-THIRD-PARTY-ACTIONS-1` (no limits): "It is high when the action runs in a job that can read secrets or deploy, and medium otherwise."
- B26 `ARCH-TRIGGER-ENV-1` (at most medium): "It is medium when the change reaches production, and low otherwise."
- B27 `ARCH-TRUNK-SYNC-1` (at most medium): "It is medium when the change reaches production, and low otherwise."
- B28 `ORCH-CONFORMANCE-1` (at most medium): "It is medium when what the agent changes reaches production, and low otherwise."
- B29 `ORCH-ENV-GATED-QUALITY-1` (at most medium): "It is medium when the change reaches production, and low otherwise."
- B30 `ORCH-NEW-PATH-TESTS-1` (at most medium): "It is medium when the path without a test decides about money, access or stored data, and low otherwise."
- B31 `ORCH-PREREVIEW-1` (at most medium): "It is medium when what the agent changes reaches production, and low otherwise."
- B32 `PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1` (no limits): "A field or a table that no migration creates is high, and migration files that each environment makes for itself are medium."
- B33 `PYTHON-FASTAPI-DI-SESSION-1` (no limits): "It is high when requests share one session, and medium when a session is never closed."
- B34 `PYTHON-DJANGO-CSRF-AUTH-1` (at least medium): "A change that checks no CSRF token is medium, and high where it moves money or changes an account."
- B35 `PYTHON-TESTING-FILE-NAMING-1` (at most medium): "It is medium, because the test never runs."
- B36 `PYTHON-TESTING-FIXTURES-CONFTEST-1` (at most medium): "It is low."
- B37 `PYTHON-TESTING-MOCK-BOUNDARIES-1` (at most medium): "It is medium when the test can no longer fail, and low otherwise."
- B38 `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1` (no limits): "It is high when the rejection can end the process, and medium when only the caller waits."
- B39 `JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1` (at most medium): "It is medium when requests share state by it, and low otherwise."
- B40 `ARCH-DB-CONNECTION-REUSE-1` (at least medium, at most high): "It is high when an ordinary request opens a connection each time or when serverless functions connect with no pooler and no limit, and medium when only a rare route or a job does."
- B41 `ARCH-INSTANCE-STATE-1` (at least medium, at most high): "It is high when people can't sign in, a limit or a lock doesn't hold or a file is lost, and medium otherwise."
- B42 `ARCH-MIDDLEWARE-FIRST-1` (at most medium): "It is medium when the missing step protects something, such as a rate limit at a sign-in, and low otherwise."
- B43 `ARCH-NO-BLOCKING-IN-ASYNC-1` (at most medium): "It is medium when the call can take longer than about a second or grows with the data, and low otherwise."
- B44 `ARCH-OPTIONAL-SERVICE-FAILURE-1` (at least low, at most medium): "It is medium when an action fails or is shown as failed after it was saved, and low when a page that only shows something stays empty."
- B45 `ARCH-PARALLEL-INDEPENDENT-1` (at most medium): "It is medium when a person waits for three or more such calls, and low otherwise."
- B46 `ARCH-RETRY-BOUNDED-1` (at least low, at most medium): "It is medium when the repeats have no end or a repeat can do something twice, and low otherwise."
- B47 `ARCH-SLOW-WORK-OUT-OF-REQUEST-1` (at most medium): "It is medium when the work can run into the host's time limit or its failure fails the request, and low otherwise."
- B48 `ARCH-OUTBOUND-TIMEOUT-1` (at least low, at most medium): "A call with no limit is medium when a person waits for it, and low in a background job."
- B49 `ARCH-RESOURCE-LIFECYCLE-1` (no limits): "It is high when a pool or the memory runs out by ordinary use, and medium otherwise."
- B50 `ARCH-UTC-TIMESTAMPS-1` (no limits): "It is medium when people see wrong times on every server, and high when money, access or a deadline depends on the time."
- B51 `ARCH-NO-CROSS-BOUNDARY-IMPORTS-1` (no limits): "It is low."
- B52 `UI-CONSENT-GATED-1` (no limits): "It is medium."
- B53 `UI-QUERY-LIBRARY-1` (no limits): "Such a mix is low."
- B54 `UI-UTC-DATES-1` (at most medium): "These three faults are medium."
- B55 `JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1` (no limits): "Every other effect is medium."
- B56 `JAVASCRIPT-REDUX-NO-STATE-MUTATION-1` (no limits): "It is medium."
- B57 `JAVASCRIPT-REACT-RULES-OF-HOOKS-1` (no limits): "It is medium."
- B58 `JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1` (at most medium): "Any other left out value is medium."
- B59 `JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1` (no limits): "It is medium when the call sends requests or changes something, and low otherwise."
- B60 `JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1` (at most medium): "It is medium when a visitor sees a page that isn't meant for them or loses what they entered, and low otherwise."
- B61 `JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1` (no limits): "A stream that goes on is medium when its effects show or add up, and low otherwise. A single read is no fault."
- B62 `JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1` (at most medium): "A computed property that changes something is medium, a costly method is low."
- B63 `JAVASCRIPT-VUE-NO-DIRECT-DOM-1` (at most medium): "It is medium when a user meets the error, and low otherwise."
- B64 `JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1` (at most medium): That is medium. (behind the first group of settings)
- B65 `JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1` (no limits): "It is high when a save, a payment or a deletion is never awaited, and medium otherwise."
- B66 `TESTING-DETERMINISTIC-1` (at most medium): "It is medium when the test is the only one for sign-in, rights or payment, and low otherwise."
- B67 `TESTING-MEANINGFUL-ASSERTION-1` (at most medium): "It is medium when the test is the only one for sign-in, rights or payment, and low otherwise."

## C. Sentences on severity with a gap

### C1. `AI-APP-MODEL-USE-BOUNDED-1` (at most high)
- Why: For a loop, one sentence makes the host's time limit a reason for medium, another lists a total limit on time among the correct things.
- Proposal: Add: "For a loop, the host's limit makes it medium and not correct."

### C2. `AI-APP-FAILURE-HANDLED-1` (at most medium)
- Now: "Severity is medium when a wrong answer is saved, sent or decides something or the page stays empty, and low otherwise."
- Why: The rule has three faults, and the sentence fits only the first one well.
- Proposal: Add: "The second fault is always medium. The third is low."

### C3. `FIREBASE-RULES-OWNERSHIP-1` (at least medium, at most high)
- Now: "It is high when private data or other people's content can be taken over this way, and medium otherwise."
- Why: Nearly every document with an owner is one or the other, so nobody knows what "otherwise" is.
- Proposal: "and medium otherwise, such as a booked slot that holds nothing but the slot"

### C4. `FIREBASE-RULES-AUTH-ONLY-1` (at least medium, at most high)
- Now: "It is high when anyone with an account can read private data or change what others wrote, and medium otherwise."
- Why: Only a create that names somebody else as the owner is left for medium, and the text never says so.
- Proposal: Add: "A create that lets the caller name another person as the owner is medium."

### C5. `FIREBASE-RTDB-RULES-OPEN-1` (at least medium, at most critical)
- Why: An open read of a named private node and a child rule without effect are faults with no severity.
- Proposal: Add: "An open read of a named node with private data is high. A child rule without effect has the severity of the access that its parent gives."

### C6. `SQL-TIMESTAMPTZ-1` (at least low)
- Why: "worse" names no severity.
- Proposal: "medium when a time is off, and high when money, access or a deadline depends on it" in place of "worse"

### C7. `ARCH-APP-DATABASE-AGREE-1` (at most high)
- Now: "a query for a name that doesn't exist keeps its own severity"
- Why: No such severity is named anywhere.
- Proposal: "a query for a name that doesn't exist is high when a user's action fails or is lost by it, and medium otherwise"

### C8. `SQL-DB-NPLUSONE-1` (no limits)
- Now: "is a fault too, but low at most"
- Why: The ordinary fault has no severity, and "a few rows" is open.
- Proposal: Add: "It is medium, and low when a limit keeps the list to ten rows or fewer."

### C9. `SQL-DB-INDEX-1` (at most medium)
- Why: Only an upper limit of medium.
- Proposal: Add: "It is medium, and low when the lookup runs only on a delete."

### C10. `SQL-DB-INDEX-2` (at most medium)
- Why: Only an upper limit of medium.
- Proposal: Add: "It is medium."

### C11. `SEC-NO-COMMAND-INJECTION-1` (no limits)
- Now: "which is high or critical"
- Why: Nothing tells the two apart, and "usually lower" for a value that begins with a dash names no severity.
- Proposal: "which is critical when anyone can send the value without signing in, and high otherwise"; "medium" in place of "usually lower"

### C12. `ARCH-PAYMENT-RECONCILIATION-1` (at least medium)
- Now: "It is at least medium when the wrong state can cost money, leave a paid order unfulfilled, ship an unpaid one or give or take away access wrongly."
- Why: The rule's lowest severity is medium anyway, so the sentence separates nothing.
- Proposal: "It is high when the wrong state can cost money, leave a paid order unfulfilled, ship an unpaid one or give or take away access wrongly, and medium otherwise."

### C13. `SEC-NO-WEAK-TOKEN-RANDOMNESS-1` (no limits)
- Now: "That is high where the value opens an account, and medium at least otherwise."
- Why: "at least" leaves the milder situation without an end.
- Proposal: "and medium otherwise"

### C14. `SEC-NO-UNSAFE-DESERIALIZATION-1` (no limits)
- Now: "is a fault too, but a lower one from PyYAML 5.4 on"
- Why: Lower than high, but it isn't said whether medium or low.
- Proposal: "is a fault too, and medium from PyYAML 5.4 on"

### C15. `SEC-NO-SECRET-FILE-1` (no limits)
- Why: Its neighbours call a secret of a production system in such a file critical. This rule says only "high at least".
- Proposal: Add: "It is critical when the secret opens a production system or private data."

### C16. `SEC-NO-QUERY-GRAMMAR-INJECTION-1` (no limits)
- Why: High and low are named, and nothing for a user whose policies allow more rows than the search should show.
- Proposal: Add: "medium when the user could read those rows anyway but the search should not show them"

### C17. `IAC-TERRAFORM-ACCESS-LOGGING-1` (at most medium)
- Now: "When the configuration doesn't state its environment, the finding is low and says so."
- Why: Low is the only severity in the text.
- Proposal: Add: "It is medium for a stated production environment."

### C18. `CICD-NO-SECRET-LOGGING-1` (at least medium)
- Now: "medium for a token that ends with the run in a log that only the team can read"
- Why: A token of the live system that ends with the run is critical and medium at the same time.
- Proposal: "medium for a token that ends with the run, belongs to no production system and opens no private data, in a log that only the team can read"

### C19. `PYTHON-NO-BARE-EXCEPT-1` (no limits)
- Now: "medium when the app then does the wrong thing and low otherwise"
- Why: The app always says something wrong here, so low has no example.
- Proposal: "medium when the app or a person then acts on it, such as a parcel sent to the old address, and low when only the screen is wrong until the next visit"

### C20. `PYTHON-EXPLICIT-IMPORTS-1` (at most medium)
- Now: "It weighs more only where the code shows that an imported name"
- Why: Low and medium stand only in a comment of the file.
- Proposal: "It is low, and medium only where the code shows that an imported name"

### C21. `PYTHON-FASTAPI-PYDANTIC-MODELS-1` (no limits)
- Now: "It is high or critical when the answer gives the caller a password hash"
- Why: Nothing tells the two apart, and an unchecked body has no severity.
- Proposal: "It is critical when anyone without a login gets it, and high otherwise. A body that is used unchecked is medium."

### C22. `JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1` (no limits)
- Why: The only severity belongs to one special case.
- Proposal: Add: "Every other unchecked value is medium." And the same in ARCH-BOUNDARY-VALIDATION-1.

### C23. `JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1` (at least medium)
- Why: A route that costs money for each call has no severity.
- Proposal: Add: "and high when each call costs money"

### C24. `ARCH-HOT-READ-CACHE-1` (no limits)
- Now: "because nothing clears the entry, it is at low"
- Why: The words are damaged, and the two serious forms have no severity.
- Proposal: "It is low when a person sees their own change only after some minutes, medium when an old answer stays for good, and high when a right that was taken away goes on working."

### C25. `ARCH-CONFIG-CHECKED-AT-START-1` (at most medium)
- Now: "It is medium when a payment, a sign-in or a message to customers fails or goes wrong without any error, and low otherwise."
- Why: "without any error" can belong to the second verb only or to both.
- Proposal: "It is medium when a payment, a sign-in or a message to customers fails, or goes wrong without any error, and low otherwise."

### C26. `ARCH-BOUNDED-WORK-1` (at most medium)
- Now: "when anybody can fill the memory from outside"
- Why: A signed-in customer lies between "anybody" and nobody.
- Proposal: "when anybody, or any customer after signing up, can fill the memory from outside"

### C27. `ARCH-FILTER-IN-DATABASE-1` (at most high)
- Now: "a busy request loads the whole table"
- Why: Code doesn't show how busy a request is.
- Proposal: "a page or a request of customers loads the whole table"

### C28. `ARCH-READ-NEEDED-COLUMNS-1` (at most medium)
- Now: "whole documents on a page that is opened often"
- Why: Code doesn't show how often a page is opened.
- Proposal: "whole documents on a page for customers or on the first page of the app"

### C29. `ARCH-GRACEFUL-SHUTDOWN-1` (at most medium)
- Now: "a payment, an order or a job that is kept only in memory and is running at that moment"
- Why: "kept only in memory" can belong to the job alone or to all three.
- Proposal: "a payment or an order that is running at that moment, or a job that is kept only in memory"

### C30. `ARCH-LOAD-IN-STEPS-1` (at most medium)
- Now: "three or more steps"
- Why: It isn't said whether the first request is a step.
- Proposal: "three or more requests one after the other"

### C31. `ARCH-REQUEST-LIMITS-1` (at most medium)
- Now: "It is medium when people who aren't signed in can send the request and low otherwise."
- Why: It stands inside one of the three forms, so it isn't clear whether it holds for the others.
- Proposal: Move it behind all three forms: "In all three forms it is medium when ..."

### C32. `ARCH-STRUCTURED-ERRORS-1` (no limits)
- Now: "medium when the app then does the wrong thing and low when only a text on the screen is wrong"
- Why: A wrong text can lead a person to the wrong action.
- Proposal: Add: "A wrong text that makes a person pay or order twice is medium."

### C33. `UI-ERROR-BOUNDARY-1` (at most medium)
- Now: "as in Next.js"
- Why: A React Router app made with `createBrowserRouter` has such a page too.
- Proposal: "as in Next.js or in a React Router app made with `createBrowserRouter`"

### C34. `UI-SHARED-STATE-1` (at most low)
- Why: "low at most" also when the wrong value ends up in an order.
- Proposal: Either add "also when the two values end up in an order", or raise the rule's limit and make that case medium. The author of this list prefers medium.

### C35. `JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1` (no limits)
- Now: "Worth a low or medium note is only a large feature"
- Why: Nothing tells low from medium.
- Proposal: Add: "It is medium when the feature brings a library of its own that no other first page needs, and low otherwise."

### C36. `JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1` (no limits)
- Now: "The other two are low unless a wrong result can be shown."
- Why: The severity for a wrong result isn't named.
- Proposal: "The other two are low, and medium when a wrong result can be shown."

### C37. `JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1` (at most medium)
- Now: "medium when a user meets the error and low otherwise"
- Why: No example of "otherwise".
- Proposal: "and low otherwise, such as a class set by hand to the same value as its binding"

### C38. `JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1` (at most medium)
- Now: "It is medium when a user meets it and low otherwise."
- Why: No example of "otherwise".
- Proposal: "and low otherwise, such as a value that something else on the same screen redraws within a second"

### C39. `TESTING-ARRANGE-ACT-ASSERT-1` (at most medium)
- Now: "This third form is medium at most, the other two are low."
- Why: It isn't said when the third form is low.
- Proposal: "This third form is medium, the other two are low."

## D. Two rules claim the same fault

### D1. `PROC-CI-MIGRATION-HYGIENE-1` (no limits)
- Why: A script that adds a column outside the migrations nearly always writes to it too. Then ARCH-APP-DATABASE-AGREE-1 fits the same mistake.
- Proposal: In ARCH-APP-DATABASE-AGREE-1: "A column that a script in the repository adds outside the migrations belongs to PROC-CI-MIGRATION-HYGIENE-1 where that rule is in your list, also in Django."

### D2. `ARCH-API-DTOS-1` (at least medium)
- Now: "A request body that is written to a record unchecked is reported by ARCH-BOUNDARY-VALIDATION-1"
- Why: That is the only fault of this rule, so in a full inspection the rule is always silent.
- Proposal: Decide which of the two owns it, and take it out of the other text.

### D3. `ARCH-IAC-1` (no limits)
- Why: In a full inspection its main fault, a secret in a file, always belongs to one of three other rules. Only the smaller fault stays.
- Proposal: Make the change by hand (documents that tell people to change the same resource in the console) the main fault of this rule.

### D4. `ORCH-CONFORMANCE-1` (at most medium)
- Why: Which agent has only "a narrow class" of changes is open, and ORCH-PREREVIEW-1 gets all others.
- Proposal: Add: "A limit on the folders that the agent may edit makes the class narrow only when a wrong change there can't reach customers."

## E. The text does not say where the finding stands

A finding is judged by its place. These faults are something that is missing, so several places fit.

### E1. `FIREBASE-APP-CHECK-1` (at most low)
- Why: Something that is missing has no one place.
- Proposal: "The finding stands at the place where the client starts Firebase."

### E2. `FIREBASE-RULES-TESTS-1` (at most low)
- Why: The same.
- Proposal: "The finding stands at the rules file."

### E3. `ARCH-PAYMENT-RECONCILIATION-1` (at least medium)
- Why: The same.
- Proposal: "The finding stands at the code that stores the state."

### E4. `ORCH-NEW-PATH-TESTS-1` (at most medium)
- Why: The same.
- Proposal: "The finding stands at the function without a test."

### E5. `UI-REACT-HOOKS-LINT-1` (at most low)
- Why: The same.
- Proposal: "The finding stands at the lint configuration, or at `package.json` when there is none."

### E6. `ARCH-ONE-IMPORT-PATH-1` (at most low)
- Now: "Make one finding for each symbol, with its places."
- Why: The places can be the imports only, or the definition too.
- Proposal: "Make one finding for each symbol, with both imports as its places."

### E7. `TESTING-FILES-FOUND-1` (at most medium)
- Why: The setting that leaves the file out, or the test that never runs.
- Proposal: "The finding stands at the setting."

## F. Rules that call their own finding no fault

The text calls its only finding no fault, or worth a note or a remark, and names no severity. So silence is a right answer too, and two runs may differ.

Proposal for all of them: "Report it as low" where a finding is wanted. Where none is wanted, the text says "Report nothing", and an inspection no longer chooses the rule by itself. Which of the two fits each rule?

- F1 `PROC-FEATURE-FLAGS-1`: Unfinished features reach the main branch in one agreed way, such as behind a flag that is off
- F2 `ARCH-CURSOR-PAGINATION-1`: How lists are split into pages: by cursor, by offset, whole when they stay small or in both ways
- F3 `ARCH-MONOLITH-FIRST-1`: How the app is split for deployment: one service, a message broker between its parts or independent services
- F4 `ARCH-API-VERSIONING-1`: How the API is versioned: in the URL, in a header, in a query parameter, by date, by content negotiation or not at all
- F5 `PYTHON-FLASK-APP-FACTORY-1`: A Flask service creates its app in one way: in a factory function or as one app object
- F6 `JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1`: New React components are written in one style: as functions with hooks or as classes
- F7 `JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1`: Redux logic is written in one style: with Redux Toolkit or by hand
- F8 `JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1`: Redux state that is saved, restored or sent from the server holds only values that survive as JSON
- F9 `PYTHON-TESTING-PARAMETRIZE-1`: Cases of one rule are written as one parametrized test or as separate tests
- F10 `SQL-AUDIT-COLUMNS-1`: The columns that say who changed a row and when fit what the table holds

## G. Other wording

### G1. `SUPABASE-AUTH-EMAIL-CONFIRMATION-1` (at least high)
- Why: The reference of the Supabase CLI says that version 3 writes `supabase/config.jsonc`, without sections in brackets. SUPABASE-AUTH-PASSWORD-POLICY-1 has the same gap.
- Proposal: Add: "or the same keys in `config.jsonc`" to both. Please check the CLI reference.

### G2. `ARCH-TYPED-PATH-PARAMS-1` (at most medium)
- Why: A region that is bound into a query is "one of a fixed set of choices" (needs a check) and "a search text" (needs none).
- Proposal: Add: "A word from a list that the code itself holds is a fixed choice, also when it is only bound into a query."

### G3. `ARCH-MAIN-PATH-COMPLETE-1` (at most high)
- Why: `qualifies` limits the rule to main paths, and the directive gives a side path a severity.
- Proposal: Add to `qualifies`: "A broken step on a side path counts too and is low."

### G4. `TESTING-PYRAMID-1` (at most medium)
- Why: A route has a login check, a check of rights and a check of the input. It isn't said whether one refused request covers all three.
- Proposal: "one refused request for each check"

### G5. `TESTING-FAST-UNIT-TESTS-1` (at most low)
- Why: A sleep until a cached value has expired waits for nothing to get ready, so it isn't clear which rule owns it.
- Proposal: Add: "such as a sleep until a cached value has expired" to the examples of this rule.

### G6. `JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1` (no limits)
- Now: "a new component declared in an NgModule"
- Why: Files don't show which component is new.
- Proposal: "a component declared in an NgModule beside standalone ones"

### G7. `ARCH-GENERATED-CODE-1` (at most low)
- Now: "in a file whose first lines say that it is generated"
- Why: The inspection never reads such a file, so this form can't be found.
- Proposal: Say in `qualifies`: "It is found only in a generated file without such a mark."
