# Part 3: comparison of the three reviews, decided on evidence

2026-12-25. Reviewers A, B and C on the 143 points of `UNCLEAR.md`. `COMPARED.md` counts first, with the owner's decisions on it, also 2.28 to 2.30. The changes here come on top.

## Short summary

| Section | Points | TAKE | TAKE CHANGED | REJECT | OWNER |
|---|---|---|---|---|---|
| A, missed or too low | 9 | 1 | 8 | 0 | 0 |
| B, no severity at all | 67 | 19 | 46 | 1 | 1 |
| C, severity with a gap | 39 | 15 | 23 | 0 | 1 |
| D, two rules, one fault | 4 | 0 | 4 | 0 | 0 |
| E, place of the finding | 7 | 3 | 4 | 0 | 0 |
| F, fault or no fault | 10 | 8 | 2 | 0 | 0 |
| G, other wording | 7 | 1 | 4 | 2 | 0 |
| All | 143 | 47 | 91 | 3 | 2 |

No rule about a security weakness is dropped or silenced. The eight rules that report nothing from now on are about style.

**The changes that make the greatest difference**

1. Serious faults that a text excuses today: the user's id from `getSession()` after the check (A1), an automatic step that deletes live data behind a named environment (A8), protective headers on a part of the answers only (A7), an agent loop that only the host's time limit ends (C1) and Supabase settings in `config.jsonc` (G1).
2. A lost save with "saved" on the screen is high, whether nothing was sent or the error was caught, in the browser and in Python (A2, C19, C32).
3. Proposals that would have rated a serious case too low: a script that a link carries (B22), an older event that makes an ended subscription active again (B18), a forged request that gives somebody a role (B19, B34), a key in the bundle behind a login that anybody can create (B1), a customer who is charged twice (B16) and an agent whose way to the live app the files don't show (B28, B31).
4. "High or critical" and "at least" now have a line between them: running commands or code on the server (C11, C14), a secret in a file (C15), an answer with secrets (C21), a payment state that nothing corrects (C12) and guessable values (C13).
5. Correct code that a proposal would have reported: one refused request for each check on each route (G4), every Angular app in a gradual change (G6), pure functions in templates (B59) and logic outside money, access and stored data (B30).

**For the owner**

1. **A page with private data is protected by `proxy.ts` alone: low, or medium like an action in the same situation?** The reason that the rule gives for medium, a changed `matcher` leaves it open, holds for the page too. Recommendation: medium. In 3.06 the end of the sentence then reads "report that as medium" (A6).
2. **Administrators can work with only a password although the app offers a second factor: always high?** Recommendation: yes. Critical stays for what a stranger can do without a stolen password (B4).
3. **Private data in a Firebase database that anybody can read without a login: critical?** Recommendation: yes. The rule on wildcards says so already, and the limits allow it. The rule on stored files still says high for private files that are open to everybody. I would raise that too, but it isn't among these points (C5).
4. **A failed save, payment or deletion is swallowed, and neither the person nor a log hears of it. May that rule go up from low to medium?** The limit of ARCH-OBSERVABILITY-SILENT-FAILURE-1 is low, and Python has medium for the same fault with C19. Recommendation: yes, only for these three. Sentence: "It is medium when a save, a payment or a deletion fails that way, and low otherwise." It isn't in the blocks (A2).
5. **Is running own commands or code on the server critical when it takes an account that anyone can create?** Recommendation: yes, because such an account holds nobody back (C11, C14).
6. **May the rule on state in the browser go up from low to medium when an old value ends up in an order?** Recommendation: yes. Its highest severity then changes with the text (C34).
7. **Should eight rules about style be silent, and should an inspection no longer choose them by itself?** They are F1, F2, F3, F6, F7, F9, F10 and G6. Recommendation: yes. Each text says that both ways are right, and two runs can differ today.

**Test cases that need a change.** They aren't in this folder, so I can name only the points: cases that expect low for a caught error with "saved" (A2), "correct" for a delete step in a named environment (A8), "correct" for headers on files only (A7), a severity from a proposal that changed here (B1, B4 to B9, B11, B12, B14, B16 to B20, B22 to B32, B34, B36 to B40, B43, B44, B46 to B50, B63, B65 to B67, C2, C3, C5, C7, C9, C11, C13, C14 to C16, C19, C21, C23, C31, C32, C36, C37), any finding for the eight rules of question 7 and the place of the finding (E1 to E7). New cases are worth it for A1 with an email address, B18 with a late event, B22 with a link, C5 with a public parent over a private child and G1 with `config.jsonc`.

**Not settled**

- For the rules under "Scope only" the directive isn't in the export. A milder or stricter sentence may stand there already. Compare it before you put the new one in.
- B64: which settings are "the first group" can't be seen here.
- SUPABASE-AUTH-PASSWORD-POLICY-1 (G1) isn't in this folder, so its exact place is open. That version 3 of the Supabase CLI writes `config.jsonc` by itself isn't confirmed.
- G7: whether the inspection skips files that are marked as generated.

**Check.** `check_compared3.py` applies `NEW.md` and `COMPARED.md` first, then this file. It finds each old sentence word for word, compares the points with `UNCLEAR.md` and looks for dashes. It ran without a problem.

**How to read it.** `old` is the exact text, `new` takes its place. `behind` names a text that stays, and `add` comes directly after it. Where `behind` holds the heading of a rule (`### ID: title`), its directive isn't in the export: the sentence goes into the directive of the first option, before "These are correct" or at its end. The letters name the reviewers whose finding the text follows, and "own" is mine.

# A. Something can be missed or rated too low

## SUPABASE-AUTH-GETSESSION-SERVER-1

**3.01 TAKE CHANGED** A1 (A, B, C; serious) · Today's text excuses the fault. Supabase's page says of the user object beside the token "don't rely on the user object it returns for authorization decisions", also after `getClaims()` has passed. The proposal names only id and role, but an email address or another field decides just as often.

```old
`getSession()` together with `getUser()` or `getClaims()` in the same request, when nothing is decided before the check has passed;
```
```new
`getSession()` together with `getUser()` or `getClaims()` in the same request, when nothing is decided before the check has passed and the user's id, email address, role and every other field that something depends on come from the answer of that check or from the server's own data (code that takes them from `getSession()` after the check has the fault, because the check covers the token and not the user object beside it);
```

```old
Code on the server decides on the user or the session from `getSession()`, and nothing checks the token before that.
```
```new
Code on the server decides on the user or the session from `getSession()`, and nothing checks the token before that, or it takes the user's id, role or email address from `getSession()` although only the token was checked.
```

## ARCH-OBSERVABILITY-SILENT-FAILURE-1

**3.02 TAKE CHANGED** A2 (A, B, C; serious) · The same lost save is high when nothing was sent and low when the error was caught. ARCH-MAIN-PATH-COMPLETE-1 lists only "nothing was sent or stored" and hands "an ignored failure" away, so both rules need the sentence. What two other rules already own stays there. What is left here when the app says nothing at all is question 4.

```behind
A failed save whose change the screen already shows belongs to UI-OPTIMISTIC-UNDO-1 alone where that rule is in your list.
```
```add
When a save, a payment or a deletion that a person started failed and the app tells them that it worked, the finding belongs to ARCH-MAIN-PATH-COMPLETE-1 alone where that rule is in your list, also when the error was logged, apart from what the next sentence gives to PYTHON-NO-BARE-EXCEPT-1 and ARCH-STRUCTURED-ERRORS-1.
```

In ARCH-MAIN-PATH-COMPLETE-1:

```old
a handler on the server that answers `{ ok: true }` and does nothing with the values);
```
```new
a handler on the server that answers `{ ok: true }` and does nothing with the values) or although the save, the payment or the deletion failed and its error was caught and dropped or only logged (`catch {}` around the save and then `toast.success('Saved')`);
```

```old
an ignored failure to ARCH-FAILED-CALL-HANDLED-1,
```
```new
a failure that comes back as a value and is never read to ARCH-FAILED-CALL-HANDLED-1, a caught one in Python to PYTHON-NO-BARE-EXCEPT-1, one that the server answers with a wrong status to ARCH-STRUCTURED-ERRORS-1,
```

## UI-IMAGE-COMPONENT-1

**3.03 TAKE CHANGED** A3 (C) · The last accepted way excuses every mix that the first one reports. "The app says" can't be checked, a comment or a document can.

```old
The app has an image component of its own, and screens may use it or show pictures in another way.
```
```new
The project says in a comment or a document that its image component is optional or that its screens are still moving to it, and until then they may show pictures in another way.
```

## PYTHON-TESTING-UNIT-LAYOUT-1

**3.04 TAKE CHANGED** A4 (A, C) · Files don't show which one is new, and "at most" makes silence right too. An exception that the project itself names must stay free.

```old
At most a remark is due when a project documents one place for its tests and new files don't follow it.
```
```new
A finding at low severity is due when the project's own documents name one place for its unit tests and some of them stand elsewhere with no exception named there.
```

## PYTHON-TYPE-HINTS-1

**3.05 TAKE** A5 (A, B, C) · "At most" makes silence right too.

```old
At most a remark is due where a hint plainly contradicts the code
```
```new
A remark at low severity is due where a hint plainly contradicts the code
```

## JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1

**3.06 TAKE CHANGED** A6 (C) · With a check in the layout the proxy is no longer "the only check", and the page still has none of its own. Next.js: a layout "does not control whether the rest of the route renders". The older file name belongs in the sentence, as in the others. Whether low is right is question 1.

```old
When `proxy.ts` is the only check for a page that reads private data on request,
```
```new
When `proxy.ts` (`middleware.ts` before Next.js 16), with or without a check in a layout, is the only check for a page that reads private data on request,
```

## JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1

**3.07 TAKE CHANGED** A7 (A, C; serious) · "Set nowhere" lets every partial setting pass, also the grave ones: `nosniff` on the pages and not on uploaded files is medium by the rule's own sentence. The proposal's flat "low" would contradict that.

```old
The fault is such an app where one of these two is set nowhere in the repository:
```
```new
The fault is such an app where the repository doesn't set one of these two on all the answers that need it:
```

```behind
It is medium when the limit is missing on pages where signed-in people change data or when `nosniff` is missing for uploaded files, otherwise low.
```
```add
A header that is set for a part only, such as helmet on the uploaded files and not on the pages, is missing for the rest, with the severity of what is missing there.
```

## CICD-PRIVILEGED-DEPLOY-GATE-1

**3.08 TAKE CHANGED** A8 (B, C; serious) · Today "a named environment" is in the list of correct code, so `terraform destroy` on the live system passes without a word. "Not determined" and "the finding says" don't fit together, because no fault is asserted then. A note does the job.

```old
a named environment, whose reviewers the file can't show;
```
```new
a named environment, whose reviewers the file can't show, for a step that deletes nothing;
```

```behind
A step that deletes production data or infrastructure is at least high.
```
```add
When such a step runs in a job with a named environment, the answer is "not determined", and the note says that the required reviewers of that environment must be looked up at the platform.
```

## CICD-NO-SECRETS-ON-FORK-PR-1

**3.09 TAKE CHANGED** A9 (B, C; serious) · The fact is true: GitHub's page has "a default event policy that blocks the pull_request_target event in public repositories", and it "does not apply to private or internal repositories". The sentence should hold for any such setting and say plainly that nothing is excused.

```behind
A checkout with `allow-unsafe-pr-checkout: true` is the same fault when something from it runs.
```
```add
A setting at GitHub that can stop this trigger, such as its default policy for public repositories, isn't in the files and doesn't take the fault away.
```

# B. Rules whose text never says how severe the fault is

## AI-APP-NO-BROWSER-PROVIDER-CALLS-1

**3.10 TAKE CHANGED** B1 (A, B, C; serious) · The key is in the bundle, and the bundle of a public site can be loaded without opening the page behind the login. An account that anyone creates isn't "given by the team" either.

```behind
### AI-APP-NO-BROWSER-PROVIDER-CALLS-1: Browser code never holds the app's key for a model provider: no AI SDK client is built there with it and no browser request to a model API carries it
```
```add
It is critical when anyone can load the code that holds the key, which is so for every public site, also for its pages behind a login and when anyone can create an account. It is high only when the code shows a gate in front of the whole app, such as a company login or accounts that the team creates.
```

## SEC-NO-AI-REVIEWER-INSTRUCTIONS-1

**3.11 TAKE CHANGED** B2 (C) · A text beside a secret or a switched-off protection is as grave as one beside access or money.

```behind
### SEC-NO-AI-REVIEWER-INSTRUCTIONS-1: Source code carries no text that tells an AI code reviewer what to report or what to ignore
```
```add
Severity is high when the text covers the whole project or stands beside code that decides about access, money or outside input or that holds a secret or a security setting, and medium otherwise.
```

## SUPABASE-AUTH-ANON-SIGNIN-1

**3.12 TAKE** B3 (A, B, C) · A guest session costs nobody a login, so critical fits.

```behind
### SUPABASE-AUTH-ANON-SIGNIN-1: When guests can sign in anonymously, they can't do what only people with an account may do
```
```add
It is critical when a guest can reach money, roles or other people's private data, and high otherwise.
```

## SUPABASE-AUTH-MFA-PRIVILEGED-1

**3.13 OWNER** B4 (B; question 2) · Nearly every administrator can give roles, so nearly every finding would be critical, for a fault that needs a stolen password first. My recommendation is always high.

```behind
### SUPABASE-AUTH-MFA-PRIVILEGED-1: Where the app offers a second factor, admin and payment actions ask for it
```
```add
It is high, and the finding names what the privileged person can do.
```

## SUPABASE-EXPOSURE-SCHEMAS-1

**3.14 TAKE CHANGED** B5 (A, B, C) · "Can be used" is decided by grants, and those of Supabase's own schemas are never in the repository. The finding has to say so.

```behind
### SUPABASE-EXPOSURE-SCHEMAS-1: An internal schema isn't listed among the schemas that the API exposes
```
```add
It is high when the code gives the API roles (`anon`, `authenticated`) a right on a table or a function in that schema, and medium otherwise. When the grants aren't in the code, the finding says that they must be looked up.
```

## SUPABASE-REALTIME-PRESENCE-IDENTITY-1

**3.15 TAKE CHANGED** B6 (A, C; serious) · A key, a home address or a health detail would be "any other personal field". The usual fault is a whole user object, and that needs a rule too.

```behind
### SUPABASE-REALTIME-PRESENCE-IDENTITY-1: A Presence payload carries no personal data that the feature doesn't use
```
```add
It is high for a token or another secret, an email address, a phone number, a home address, a date of birth and a health or payment detail, and medium for any other personal field. A whole object counts by its gravest field.
```

## ARCH-ATOMIC-UPDATE-1

**3.16 TAKE CHANGED** B7 (A, C; serious) · "Given out twice" misses a lost deposit, a charge that happens twice and an oversold seat. What the value is can be read in the code.

```behind
### ARCH-ATOMIC-UPDATE-1: A value that several requests can change is checked and changed in one step
```
```add
Severity is high when the value is money, credit, stock, seats, a booking or something that was paid for, and medium otherwise.
```

## ARCH-EXTERNAL-EFFECT-RECORDED-1

**3.17 TAKE CHANGED** B8 (A) · A shipment or a booking that nobody finds again harms a customer, also when no money is open.

```behind
### ARCH-EXTERNAL-EFFECT-RECORDED-1: What was done at another service can always be found again
```
```add
Severity is high when the lost effect costs money or somebody waits for it, such as a charge, a refund, an order, a shipment or a booking, and medium otherwise.
```

## ARCH-CURRENCY-CONSISTENCY-1

**3.18 TAKE CHANGED** B9 (A, C; serious) · A wrong payout to a seller and a wrong amount stored as owed are missing, and a comparison has no severity.

```behind
### ARCH-CURRENCY-CONSISTENCY-1: An amount keeps its currency and its unit from where it is computed to the payment provider and into storage
```
```add
It is high when the wrong sum is or will be charged, refunded, paid out or stored as the amount that somebody owes or owns, and medium otherwise, such as when it is only shown.
```

## SQL-PRIVILEGED-WRITE-AUDIT-1

**3.19 TAKE** B10 (B, C) · The change itself was allowed, only its trace is missing.

```behind
### SQL-PRIVILEGED-WRITE-AUDIT-1: A privileged change (a role, a permission, a balance, an action on somebody else's account) leaves a lasting record of who did it
```
```add
It is medium.
```

## ARCH-EXACT-DECIMALS-1

**3.20 TAKE CHANGED** B11 (A, B, C; serious) · The proposal rates one form and leaves out amounts as text, where "9" is larger than "10". A float column alone isn't high, because the wrong cent often never leaves the app.

```behind
### ARCH-EXACT-DECIMALS-1: Money and other values that must be exact aren't calculated or stored as floating-point numbers
```
```add
It is high when amounts are compared or added as text or when a sum that isn't rounded to the smallest unit is charged, paid out or compared with what was paid, and medium otherwise.
```

## SQL-INVARIANTS-CONSTRAINTS-1

**3.21 TAKE CHANGED** B12 (A, B, C; serious) · Silent damage breaks neither a page nor a job and would have no severity. One customer's data shown to another is missing.

```behind
### SQL-INVARIANTS-CONSTRAINTS-1: What the code relies on in stored data is also enforced by the database
```
```add
It is high when a row that breaks the rule can move money, give access or show one customer's data to another, and medium otherwise.
```

## ARCH-EXPAND-CONTRACT-1

**3.22 TAKE** B13 (A, B, C) · True, and which path uses the column is in the code.

```behind
### ARCH-EXPAND-CONTRACT-1: A schema change that would break the running app is split over releases
```
```add
It is high when the running version fails on a main path during the release, and medium otherwise.
```

## PROC-MIGRATION-ROLE-GRANTS-1

**3.23 TAKE CHANGED** B14 (A, B, C) · The rule is about rows with permissions, so nothing makes a table unusable. The feature is closed to everybody, and which feature it is decides.

```behind
### PROC-MIGRATION-ROLE-GRANTS-1: A new permission is also given to the roles that need it
```
```add
It is high when the closed feature is a step of signing in, paying or another main path, and medium otherwise.
```

## PROC-CI-MIGRATION-HYGIENE-1

**3.24 TAKE** B15 (A, B, C) · A step that deletes live data has its own rule at high.

```behind
### PROC-CI-MIGRATION-HYGIENE-1: Schema changes go through a migration tool that records what has run
```
```add
It is medium.
```

## ARCH-JOB-SAFE-RERUN-1

**3.25 TAKE CHANGED** B16 (A, C; serious) · A customer who is charged twice pays money in, it doesn't "go out". A balance added up twice is missing.

```behind
### ARCH-JOB-SAFE-RERUN-1: A job or a message handler can run twice without doing its work twice
```
```add
It is high when somebody is charged twice, money, credit or goods go out twice or an amount that somebody owes or owns is added up twice, and medium otherwise.
```

## ARCH-MULTI-WRITE-ATOMIC-1

**3.26 TAKE CHANGED** B17 (C; serious) · The missing half counts as well: an order is saved and the balance isn't changed.

```behind
### ARCH-MULTI-WRITE-ATOMIC-1: Writes that only make sense together are saved together or not at all
```
```add
It is high when one of the writes that belong together concerns money, stock or access, and medium otherwise.
```

## ARCH-STATUS-TRANSITION-1

**3.27 TAKE CHANGED** B18 (A, C; serious) · An older event that sets a refunded or ended subscription back to paid gives access away, and the proposal calls exactly that low.

```behind
### ARCH-STATUS-TRANSITION-1: A record with a life cycle only moves along the steps the business allows
```
```add
It is high when the status moves money, goods or access, also when an older event can overwrite a newer status there, and medium otherwise. A status that only shows something and is copied out of an older event is low.
```

## SEC-CSRF-SERVER-RENDERED-FORMS-1

**3.28 TAKE CHANGED** B19 (A, C; serious) · Giving somebody a role is missing, and it is the most useful request for an attacker. B34 gets the same list, so that both stacks agree.

```behind
### SEC-CSRF-SERVER-RENDERED-FORMS-1: A request that changes data is never accepted on the session cookie alone: the server also checks something that a page on another site can't supply
```
```add
It is high when the request moves money, deletes data, gives rights or changes an account or how a user signs in, and medium otherwise.
```

## SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1

**3.29 TAKE CHANGED** B20 (A, B, C; serious) · The rule's second case, an API that only its network protects, has no signed-in user and so no severity.

```behind
### SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1: A server never lets every website send requests with the user's cookies or read answers that are meant only for its own users
```
```add
It is high when a page of another site can read data of a signed-in user, change something in their name or read private data of an API that only its network protects, and medium otherwise.
```

## ARCH-NO-LEAKY-ERROR-DETAILS-1

**3.30 REJECT** B21 (B) · 2.49 in `COMPARED.md` has this sentence already, with the step up to high that the owner approved. A second one would only repeat it.

## SEC-NO-UNSAFE-HTML-SINK-1

**3.31 TAKE CHANGED** B22 (A, B, C; serious) · A script in a link runs in the victim's session and is no "value of one person shown to other people". The proposal calls it medium.

```behind
### SEC-NO-UNSAFE-HTML-SINK-1: Data that users or other systems can influence is never put into a page as raw HTML without cleaning it
```
```add
It is high when a value that another person, another system or a model wrote or that a link can carry, such as a query parameter or the part of the address behind `#`, gets into the page, and medium when only what the person typed in the same visit does.
```

## SEC-NO-SENSITIVE-DATA-IN-LOGS-1

**3.32 TAKE CHANGED** B23 (A; serious) · A full card number or a diagnosis in a log is no smaller than a password there.

```behind
### SEC-NO-SENSITIVE-DATA-IN-LOGS-1: A password, token, other secret or highly sensitive personal value never reaches a log in readable form
```
```add
A secret is high, and so are a full card or account number, the number of an identity document and health data. Any other sensitive personal value is medium.
```

## CICD-LEAST-PRIVILEGE-TOKEN-1

**3.33 TAKE CHANGED** B24 (A, B, C) · Nearly every job runs an action from outside the repository, so nearly all would be high. Whether it is fixed to a commit can be read, and code of an outside pull request has a rule of its own.

```behind
### CICD-LEAST-PRIVILEGE-TOKEN-1: The token of a CI job can write only what the job needs to write
```
```add
It is high when a job with such a token runs an action or a script of an outside publisher that isn't fixed to one commit, and medium otherwise. Code of an outside pull request in such a job belongs to CICD-NO-SECRETS-ON-FORK-PR-1 where that rule is in your list.
```

## CICD-PIN-THIRD-PARTY-ACTIONS-1

**3.34 TAKE CHANGED** B25 (A, C; serious) · A job with a token that can write, or one that builds what goes live, can be misused without any secret.

```behind
### CICD-PIN-THIRD-PARTY-ACTIONS-1: Actions by outside publishers are fixed to one commit, in the workflow or by its lockfile
```
```add
It is high when the job can read secrets, has a token that can write or builds or deploys what goes live, and medium otherwise.
```

## ARCH-TRIGGER-ENV-1

**3.35 TAKE CHANGED** B26 (A, B) · The one fault is a moved version tag, and "the change reaches production" says nothing about a tag.

```behind
### ARCH-TRIGGER-ENV-1: It is clear which change goes to which environment, and a published version tag always stands for the same code
```
```add
It is medium when a deployment or other people's installs use the tag, and low otherwise.
```

## ARCH-TRUNK-SYNC-1

**3.36 TAKE CHANGED** B27 (B) · The fix is lost with the next release in every case, so "otherwise" has none.

```behind
### ARCH-TRUNK-SYNC-1: A fix made on a release branch also gets into the main branch
```
```add
It is medium.
```

## ORCH-CONFORMANCE-1

**3.37 TAKE CHANGED** B28 (A, C; serious) · Many projects deploy by a hosting platform, and the files don't show it. The proposal would then say low.

```behind
### ORCH-CONFORMANCE-1: Changes written by a coding agent are checked by a tool or a person before they go into the main branch
```
```add
It is low when the agent can change only what never goes live, such as documents, tests or a branch that isn't deployed, and medium otherwise.
```

## ORCH-ENV-GATED-QUALITY-1

**3.38 TAKE CHANGED** B29 (A, B, C) · The fault is by definition a production deploy, so "otherwise" has no case.

```behind
### ORCH-ENV-GATED-QUALITY-1: A change passes automatic checks before it is deployed to users
```
```add
It is medium.
```

## ORCH-NEW-PATH-TESTS-1

**3.39 TAKE CHANGED** B30 (A, B, C) · The rule lists logic outside money, access and stored data as correct, and "low otherwise" invites a finding for exactly that. Fits 2.39 and 2.40.

```behind
### ORCH-NEW-PATH-TESTS-1: Logic that handles money, access or stored data comes with a test that runs it
```
```add
It is medium.
```

## ORCH-PREREVIEW-1

**3.40 TAKE CHANGED** B31 (A, C; serious) · The same gap as B28. A merge with a narrow limit is accepted here, so only the branch can make it milder.

```behind
### ORCH-PREREVIEW-1: A person decides on an agent's change before it is merged, with or without an AI review first
```
```add
It is low when the automation merges only into a branch that isn't deployed, and medium otherwise.
```

## PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1

**3.41 TAKE CHANGED** B32 (C) · The third fault has no severity when its own rule isn't in the list. It is medium there too.

```behind
This third fault belongs to PROC-CI-MIGRATION-HYGIENE-1 alone where that rule is in your list.
```
```add
A field or a table that no migration creates is high. Migration files that each environment makes for itself and a change by SQL that no migration records are medium.
```

## PYTHON-FASTAPI-DI-SESSION-1

**3.42 TAKE** B33 (A, B, C) · Both can be read in the code.

```behind
### PYTHON-FASTAPI-DI-SESSION-1: Each request uses its own database session, and that session is closed
```
```add
It is high when requests share one session, and medium when a session is never closed.
```

## PYTHON-DJANGO-CSRF-AUTH-1

**3.43 TAKE CHANGED** B34 (A, B, C; serious) · The list has to be the one of B19. The first fault names critical only, and a view without a login gate that costs money or changes something else has no severity.

```old
It is critical when private data can be read or changed without a login.
```
```new
It is critical when private data can be read or changed without a login, and high otherwise.
```

```behind
The default `SameSite=Lax` of the session cookie lowers that risk and doesn't replace the token.
```
```add
This second fault is high when the request moves money, deletes data, gives rights or changes an account or how a user signs in, and medium otherwise.
```

## PYTHON-TESTING-FILE-NAMING-1

**3.44 TAKE** B35 (A, B, C) · The test never runs, whatever it is about.

```behind
### PYTHON-TESTING-FILE-NAMING-1: Each test has a name that the project's test runner collects
```
```add
It is medium, because the test never runs.
```

## PYTHON-TESTING-FIXTURES-CONFTEST-1

**3.45 TAKE CHANGED** B36 (A) · What stays behind can turn another test green or red. That is more than low, and the limit allows it.

```behind
### PYTHON-TESTING-FIXTURES-CONFTEST-1: A test leaves no changed shared state behind for the next one
```
```add
It is medium when the result of another test depends on what stays behind, and low otherwise.
```

## PYTHON-TESTING-MOCK-BOUNDARIES-1

**3.46 TAKE CHANGED** B37 (A, C) · A patch without effect calls the real function, so the usual harm is a real call to a service and not a test that can't fail.

```behind
### PYTHON-TESTING-MOCK-BOUNDARIES-1: A mock replaces the name that the tested code really uses
```
```add
It is medium when the test then calls a real outside service or can no longer fail, and low otherwise.
```

## JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1

**3.47 TAKE CHANGED** B38 (A, B, C; serious) · A throw inside a timer ends the process too and is no rejection, and a handler with three arguments fits neither half of the proposal. Two options hold the sentence.

```behind
and an error handler that is registered before the routes it should serve.
```
```add
It is high when the lost error can end the process, as an uncaught rejection on Express 4 or a throw inside a timer or an event callback does, and medium otherwise.
```

## JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1

**3.48 TAKE CHANGED** B39 (A, B, C) · A second copy splits state and doesn't share it, so the proposal names the opposite. The directive names the real harm.

```behind
The finding names the difference, such as a second pool of connections or a cache that is never filled.
```
```add
It is medium when the second copy opens a second pool of connections, holds a cache or a counter that must exist once, never runs `onModuleInit` or works with a placeholder in place of a dependency, and low otherwise.
```

## ARCH-DB-CONNECTION-REUSE-1

**3.49 TAKE CHANGED** B40 (A) · Code doesn't show how rare a route is. Who may call it does.

```behind
### ARCH-DB-CONNECTION-REUSE-1: Database connections are shared and limited
```
```add
It is high when a route or a message handler opens a connection or a pool each time or when serverless functions connect with no pooler and no limit, and medium when only a job or a route for administrators does.
```

## ARCH-INSTANCE-STATE-1

**3.50 TAKE** B41 (A, B, C) · All three cases are named in the rule and can be read.

```behind
### ARCH-INSTANCE-STATE-1: What must outlive one request is not kept in one server's memory or on its disk
```
```add
It is high when people can't sign in, a limit or a lock doesn't hold or a file is lost, and medium otherwise.
```

## ARCH-MIDDLEWARE-FIRST-1

**3.51 TAKE** B42 (A, B, C) · Which step is missing can be read.

```behind
### ARCH-MIDDLEWARE-FIRST-1: A concern that many routes need reaches each of them in the right order and does the same there
```
```add
It is medium when the missing step protects something, such as a rate limit at a sign-in, and low otherwise.
```

## ARCH-NO-BLOCKING-IN-ASYNC-1

**3.52 TAKE CHANGED** B43 (A, B, C) · Code doesn't show a second, and a password hash of 200 ms stops everybody at each sign-in.

```behind
### ARCH-NO-BLOCKING-IN-ASYNC-1: Work done while a request is served does not stop an async server from serving others
```
```add
It is medium when the work grows with the data or with what the caller sends, hashes a password or runs another program, and low for a small piece of work of fixed size.
```

## ARCH-OPTIONAL-SERVICE-FAILURE-1

**3.53 TAKE CHANGED** B44 (A) · A whole empty page because of a statistics service is more than low.

```behind
### ARCH-OPTIONAL-SERVICE-FAILURE-1: A service the action doesn't need can't stop the action
```
```add
It is medium when an action fails, is shown as failed after it was saved or a whole page stays empty, and low when only a part of a page does.
```

## ARCH-PARALLEL-INDEPENDENT-1

**3.54 TAKE** B45 (B, C) · The calls can be counted.

```behind
### ARCH-PARALLEL-INDEPENDENT-1: Calls that someone waits for and that do not depend on each other run together, not one after the other
```
```add
It is medium when a person waits for three or more such calls, and low otherwise.
```

## ARCH-RETRY-BOUNDED-1

**3.55 TAKE CHANGED** B46 (A) · Fifty tries with no wait have an end and still bring down a service that struggles.

```behind
### ARCH-RETRY-BOUNDED-1: A repeated try has a limit and waits longer each time
```
```add
It is medium when the repeats have no end, follow each other more than about ten times with no wait or can do something twice, and low otherwise.
```

## ARCH-SLOW-WORK-OUT-OF-REQUEST-1

**3.56 TAKE CHANGED** B47 (A) · The host's limit often isn't in the files. The rule's last case, work that is forgotten in a serverless function, has no severity.

```behind
### ARCH-SLOW-WORK-OUT-OF-REQUEST-1: Slow work the user does not need in the answer runs outside the request
```
```add
It is medium when the work grows with the data, when a limit of the host that the files show can cut it off, when its failure fails the request or when it is started and forgotten in a serverless function, and low otherwise.
```

## ARCH-OUTBOUND-TIMEOUT-1

**3.57 TAKE CHANGED** B48 (A, C) · The limit of several minutes while a person waits has no severity, and a queue that stands still is more than low.

```behind
### ARCH-OUTBOUND-TIMEOUT-1: Every call to another service has a time limit
```
```add
A call with no limit is medium when a person waits for it or other work in a queue stands behind it, and low in any other job. A limit of several minutes while a person waits is low.
```

## ARCH-RESOURCE-LIFECYCLE-1

**3.58 TAKE CHANGED** B49 (A, C) · Open files, processes and a full disk end a server too. Whether each request leaves something behind can be read, whether a pool "runs out" can't.

```behind
### ARCH-RESOURCE-LIFECYCLE-1: The app ends the child processes it no longer waits for, closes what it opens for a request or a job and removes the temporary files it creates
```
```add
It is high when each request or message leaves a process, a connection or an open file behind on its ordinary path, and medium otherwise.
```

## ARCH-UTC-TIMESTAMPS-1

**3.59 TAKE CHANGED** B50 (A, B, C) · "On every server" is a condition that the usual case doesn't meet. It should read like C6.

```behind
### ARCH-UTC-TIMESTAMPS-1: A point in time carries its zone or is UTC everywhere, so no part of the app reads it in another zone
```
```add
It is high when money, access or a deadline depends on the time, and medium otherwise.
```

## ARCH-NO-CROSS-BOUNDARY-IMPORTS-1

**3.60 TAKE** B51 (A, B, C) · The case that opens the database has a rule of its own.

```behind
### ARCH-NO-CROSS-BOUNDARY-IMPORTS-1: Imports keep to the module boundaries that the project itself declares
```
```add
It is low.
```

## UI-CONSENT-GATED-1

**3.61 TAKE** B52 (A, B, C) · One fault, one severity.

```behind
### UI-CONSENT-GATED-1: Analytics, advertising and tracking start only after the visitor has agreed
```
```add
It is medium.
```

## UI-QUERY-LIBRARY-1

**3.62 TAKE CHANGED** B53 (A, C) · The rule reports two things, and "such a mix" fits one.

```behind
### UI-QUERY-LIBRARY-1: Browser code loads server data in one agreed way, such as a query library, and shows everywhere that it is loading or has failed
```
```add
Both are low.
```

## UI-UTC-DATES-1

**3.63 TAKE** B54 (A, B, C) · The rule has three faults, all of which show a wrong day or time.

```behind
### UI-UTC-DATES-1: Times are shown in a time zone chosen on purpose, and a plain date is never moved to another day
```
```add
These three faults are medium.
```

## JAVASCRIPT-REDUX-NO-EFFECTS-IN-REDUCERS-1

**3.64 TAKE** B55 (A, B, C) · The clock and a random id are low already. The rest is open.

```behind
Reading the clock or making a random id in a reducer breaks the same rule and is low, because it only shows when actions are run again.
```
```add
Every other effect is medium.
```

## JAVASCRIPT-REDUX-NO-STATE-MUTATION-1

**3.65 TAKE** B56 (A, B, C) · Each form ends in old data on the screen or an error.

```behind
So does changing an instance of a class inside a draft, because Immer doesn't follow classes that aren't marked for it.
```
```add
It is medium.
```

## JAVASCRIPT-REACT-RULES-OF-HOOKS-1

**3.66 TAKE** B57 (A, B, C) · One fault, one severity.

```behind
### JAVASCRIPT-REACT-RULES-OF-HOOKS-1: Hooks are called only at the top level of components or other hooks
```
```add
It is medium.
```

## JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1

**3.67 TAKE** B58 (A, B, C) · The directive names the milder cases. The sentence goes behind them.

```behind
### JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1: A dependency array lists every value from the component that the effect or memo reads and that can change
```
```add
Any other left out value is medium.
```

## JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1

**3.68 TAKE CHANGED** B59 (A, C) · The one fault is a call that sends or changes something. "Low otherwise" would report pure functions, which the rule calls no fault.

```behind
### JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1: Template expressions only read values; how much logic stands in a template is a team style
```
```add
It is medium.
```

## JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1

**3.69 TAKE** B60 (A, B, C) · The server's check is another rule, so medium is enough.

```behind
### JAVASCRIPT-ANGULAR-ROUTE-GUARDS-1: Access to protected Angular routes is decided by a guard in the route configuration, not inside the component
```
```add
It is medium when a visitor sees a page that isn't meant for them or loses what they entered, and low otherwise.
```

## JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1

**3.70 TAKE CHANGED** B61 (C) · "A single read" could also mean one value of an endless stream. The scope calls the single request "at most low" and has to agree.

```behind
### JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1: A subscription to a stream that outlives the component ends when the component is destroyed
```
```add
A stream that goes on is medium when its effects show or add up, and low otherwise. A single request that ends by itself, such as one of HttpClient, is no fault.
```

```old
A missing cleanup of a single HttpClient request is at most low.
```
```new
A missing cleanup of a single HttpClient request is no fault.
```

## JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1

**3.71 TAKE** B62 (A, B, C) · Both faults of the rule, one severity each.

```behind
### JAVASCRIPT-VUE-COMPUTED-OVER-METHODS-1: Costly derived values are computed properties, and computed properties change nothing
```
```add
A computed property that changes something is medium, a costly method is low.
```

## JAVASCRIPT-VUE-NO-DIRECT-DOM-1

**3.72 TAKE CHANGED** B63 (C) · Code can't show whether a user "meets" the error. What the change touches can be read. Same text as in C37.

```behind
Vue doesn't know of the change, so it disappears at a later update or stays when the data says something else.
```
```add
It is medium when a text, a value or a control that people read or use can then be wrong, and low when only its look is, such as a class.
```

## JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1

**3.73 TAKE** B64 (B, C) · The directive names two groups of settings, and the first one has no severity. The sentence goes behind that group and not to the top.

```behind
### JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1: The TypeScript compiler checks the app's code in strict mode, and a type error stops the build
```
```add
That is medium.
```

## JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1

**3.74 TAKE CHANGED** B65 (A; serious) · A failure that ends the server is high in B38, and this rule takes that case over from it. A save that isn't awaited and has a `.catch` that handles the failure is no fault.

```behind
### JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1: Started work is waited for, or its failure is handled
```
```add
It is high when nobody waits for a save, a payment or a deletion and nothing handles its failure or when the failure of started work can end a server process, and medium otherwise.
```

## TESTING-DETERMINISTIC-1

**3.75 TAKE CHANGED** B66 (A, B) · "The only one" can be decided only with all tests at hand. In doubt the higher step.

```behind
### TESTING-DETERMINISTIC-1: A test gives the same result every time it runs on the same code
```
```add
It is medium when the test is for sign-in, rights or payment, and low otherwise.
```

## TESTING-MEANINGFUL-ASSERTION-1

**3.76 TAKE CHANGED** B67 (A, B) · As B66.

```behind
### TESTING-MEANINGFUL-ASSERTION-1: Every test can fail when the code it tests does the wrong thing
```
```add
It is medium when the test is for sign-in, rights or payment, and low otherwise.
```

# C. Sentences on severity with a gap

## AI-APP-MODEL-USE-BOUNDED-1

**3.77 TAKE CHANGED** C1 (C; serious) · "A total limit on time" in the list of correct code excuses the loop that another sentence calls medium. The words belong at that place, or both stay.

```old
`ModelCallLimitMiddleware`, a counter or a total limit on time or cost;
```
```new
`ModelCallLimitMiddleware`, a counter or a total limit on time or cost that the code sets (for a loop, the host's time limit alone makes it medium and not correct);
```

## AI-APP-FAILURE-HANDLED-1

**3.78 TAKE CHANGED** C2 (B) · The proposal leaves the old sentence for all three and adds two that contradict it. A moving model name whose answer decides alone is more than low.

```old
Severity is medium when a wrong answer is saved, sent or decides something or the page stays empty, and low otherwise.
```
```new
The first fault is medium when the page stays empty or shows half an answer as a whole one, and low otherwise. The second is medium. The third is low, and medium when the answer is saved, sent or decides something with no person in between.
```

## FIREBASE-RULES-OWNERSHIP-1

**3.79 TAKE CHANGED** C3 (C) · A booked slot can be somebody's paid appointment. The text has to say what is left for medium.

```old
It is high when private data or other people's content can be taken over this way, and medium otherwise.
```
```new
It is high, and medium only when the document holds nothing private, nothing that somebody wrote or paid for and no right, such as a vote or a place in a shared list.
```

## FIREBASE-RULES-AUTH-ONLY-1

**3.80 TAKE CHANGED** C4 (B, C) · The proposal fits, but behind 1.04 a create in the list of administrators must stay critical.

```behind
It is critical when anyone with an account can write to a collection that gives rights, such as roles or administrators, high when they can read private data or change what others wrote, and medium otherwise.
```
```add
A create that lets the caller name another person as the owner is medium, unless the collection gives rights.
```

## FIREBASE-RTDB-RULES-OPEN-1

**3.81 TAKE CHANGED** C5 (B, C; serious; question 3) · The sister rule on wildcards says "It is critical when private data can be read ... without a login", and the limit here allows it. When a public parent opens a private child, the parent has no severity to hand down, so what counts is what the child holds. FIREBASE-RULES-OPEN-1 has no severity for an open read either and gets the same sentence.

```old
An open write at the root is critical and on a named node high. An open read at the root is high.
```
```new
An open write is critical at the root and on a node that gives rights, such as roles or administrators, and high on any other node. An open read is critical when it shows private data, at the root or on a named node, and high otherwise. A child rule without effect has the severity of what the parent's rule opens in that child.
```

In FIREBASE-RULES-OPEN-1 (part 1), behind the sentence that 1.03 brought:

```behind
An open create alone is medium, high when it covers all documents and critical when it covers a collection that gives rights.
```
```add
An open read is critical when it shows private data, and high otherwise.
```

## SQL-TIMESTAMPTZ-1

**3.82 TAKE CHANGED** C6 (C; serious) · The word "worse" stands only in the scope, which the reviewer never gets. The directive has no severity for times that are really wrong.

```behind
Name the code that reads or writes it.
```
```add
Then it is medium, and high when money, access or a deadline depends on the time.
```

```old
and worse only when the code shows
```
```new
and medium or high only when the code shows
```

## ARCH-APP-DATABASE-AGREE-1

**3.83 TAKE CHANGED** C7 (A) · A nightly job that never bills has no "user's action" and loses more.

```old
a query for a name that doesn't exist keeps its own severity.
```
```new
a query for a name that doesn't exist is high when a user's action or a job with money, access or stored data fails or loses something by it, and medium otherwise.
```

## SQL-DB-NPLUSONE-1

**3.84 TAKE CHANGED** C8 (C) · Added behind the old sentence, both would stand side by side. One sentence replaces it.

```old
A list that a limit keeps to a few rows of a growing table, such as the five newest, is a fault too, but low at most.
```
```new
It is medium. A list that a limit keeps to ten rows or fewer of a growing table, such as the five newest, is a fault too, and low.
```

## SQL-DB-INDEX-1

**3.85 TAKE CHANGED** C9 (A) · Deleting one parent row reads the table once. A job that deletes many reads it each time, and that is no longer low. Three options hold the sentence.

```behind
every such query or delete then reads the whole table. Name the query or the delete.
```
```add
It is medium, and low when the column is used only by the deletion of single parent rows.
```

## SQL-DB-INDEX-2

**3.86 TAKE** C10 (A, B, C) · The fault is already limited to pages, handlers and frequent jobs. Two options hold the sentence.

```behind
it reads the whole table each time. Name the query.
```
```add
It is medium.
```

## SEC-NO-COMMAND-INJECTION-1

**3.87 TAKE CHANGED** C11 (B, C; serious; question 5) · An account that anyone creates holds nobody back. And an option can run a command itself, such as `--upload-pack` in git, so flat medium is too low there.

```old
Whoever controls the value can run their own commands on the server, which is high or critical.
```
```new
Whoever controls the value can run their own commands on the server, which is critical when anyone can send the value, also after signing up by themselves, and high when only staff or invited people can.
```

```old
that is a fault of its own and usually lower.
```
```new
that is a fault of its own, high when the option can run a command and medium otherwise.
```

## ARCH-PAYMENT-RECONCILIATION-1

**3.88 TAKE** C12 (A, B, C; serious) · The lowest severity is medium anyway, so the old sentence tells nobody that a paid order that is never sent is high.

```old
It is at least medium when the wrong state can cost money, leave a paid order unfulfilled, ship an unpaid one or give or take away access wrongly.
```
```new
It is high when the wrong state can cost money, leave a paid order unfulfilled, ship an unpaid one or give or take away access wrongly, and medium otherwise.
```

## SEC-NO-WEAK-TOKEN-RANDOMNESS-1

**3.89 TAKE CHANGED** C13 (A, C; serious) · With "otherwise medium" a guessable link to a stranger's invoice would be medium. The last sentence says "a lower finding", and a six-digit code that nothing limits can be tried out within hours.

```old
That is high where the value opens an account, and medium at least otherwise.
```
```new
That is high where the value opens an account, private data, a payment or a right, and medium otherwise.
```

```old
is too short and a lower finding.
```
```new
is too short. That is high when it is as short as a six-digit code and opens an account, and medium otherwise.
```

## SEC-NO-UNSAFE-DESERIALIZATION-1

**3.90 TAKE CHANGED** C14 (C; serious; question 5) · PyYAML's list of changes for 5.4 names the hole that was closed there, so before it the loader runs code like the others. "High at least" gets the split of C11.

```old
Whoever wrote the data can run their own code on the server, which is high at least.
```
```new
Whoever wrote the data can run their own code on the server, which is critical when anyone can send the data, also after signing up by themselves, and high otherwise.
```

```old
is a fault too, but a lower one from PyYAML 5.4 on.
```
```new
is a fault too, as grave as the others before PyYAML 5.4 and medium from 5.4 on.
```

## SEC-NO-SECRET-FILE-1

**3.91 TAKE CHANGED** C15 (C; serious) · ARCH-IAC-1 has the sentence for the same secret in another file. "High at least" beside it would leave both open.

```old
A working secret of the live app is high at least.
```
```new
A secret that opens a production system or private data is critical, any other working secret is high.
```

## SEC-NO-QUERY-GRAMMAR-INJECTION-1

**3.92 TAKE CHANGED** C16 (A, C; serious) · The proposal closes one gap. Without a policy behind it, a NoSQL or LDAP query shows other people's rows, and no word says how grave that is.

```old
high for a sign-in, a token check or a query that runs with a service key, low when the other filters and Row Level Security already limit the rows to those the user may see.
```
```new
high for a sign-in, a token check, a query that runs with a service key or rows that nothing else limits, medium when the user could read those rows anyway but this search should not show them, and low when it changes only the user's own result, because the other filters and Row Level Security already limit the rows.
```

## IAC-TERRAFORM-ACCESS-LOGGING-1

**3.93 TAKE** C17 (A, B, C) · Low was the only severity in the text.

```old
When the configuration doesn't state its environment, the finding is low and says so.
```
```new
It is medium for a stated production environment. When the configuration doesn't state its environment, the finding is low and says so.
```

## CICD-NO-SECRET-LOGGING-1

**3.94 TAKE** C18 (A, B, C; serious) · A token of the live system that ends with the run was critical and medium at once.

```old
and medium for a token that ends with the run in a log that only the team can read.
```
```new
and medium for a token that ends with the run, belongs to no production system and opens no private data, in a log that only the team can read.
```

## PYTHON-NO-BARE-EXCEPT-1

**3.95 TAKE CHANGED** C19 (C; serious) · What a customer entered and lost is high in ARCH-MAIN-PATH-COMPLETE-1 (A2), so also here. The first two faults had no severity at all.

```old
This third fault is high when a payment or an order is lost for good that way, medium when the app then does the wrong thing and low otherwise.
```
```new
This third fault is high when a payment, an order or what a customer entered is lost for good that way, medium when the app or a person then acts on the wrong answer, such as a parcel sent to the old address, and low when only the screen is wrong until the next visit. The first two are medium when they can hide the failure of a save, a payment, a deletion or a sign-in, and low otherwise.
```

## PYTHON-EXPLICIT-IMPORTS-1

**3.96 TAKE** C20 (A, B, C) · "Small" and "weighs more" name no severity.

```old
It is a small fault of upkeep. It weighs more only where the code shows that an imported name
```
```new
It is low, and medium only where the code shows that an imported name
```

## PYTHON-FASTAPI-PYDANTIC-MODELS-1

**3.97 TAKE CHANGED** C21 (A, C; serious) · "Gets it" fits an answer and not a price that the caller sets. The old sentence stays half in place otherwise.

```old
It is high or critical when the answer gives the caller a password hash, a token, another secret or private data they must not see, or when the body lets the caller set a price or another protected field.
```
```new
It is critical when the answer gives anyone without a login a password hash, a token, another secret or private data of others, high when that takes a login or when the body lets the caller set a price or another protected field, and medium for any other body that is used unchecked and any other field that the caller shouldn't see.
```

## JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1

**3.98 TAKE** C22 (A, B, C) · ARCH-BOUNDARY-VALIDATION-1 has its sentence since part 1 ("An ordinary unchecked value is medium"). Two options hold this one.

```behind
such as a price or the status of an order, when neither `whitelist: true` nor a list of allowed fields removes them.
```
```add
Every other unchecked value is medium.
```

## JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1

**3.99 TAKE CHANGED** C23 (C; serious) · Costly calls are one gap, changing somebody's data that isn't private is another. "Otherwise" closes both.

```old
It is critical when private data can be read or changed, or an administrator's work can be done, without a login.
```
```new
It is critical when private data can be read or changed, or an administrator's work can be done, without a login, and high otherwise, such as for a route that costs money for each call.
```

## ARCH-HOT-READ-CACHE-1

**3.100 TAKE** C24 (A, B, C; serious) · A right that goes on working had no severity. Four options hold the sentence.

```old
When a person saves a change and the next page goes on showing them the old state for minutes, because nothing clears the entry, it is at low.
```
```new
It is low when a person sees their own change only after some minutes, medium when an old answer stays for good, and high when a right that was taken away goes on working.
```

## ARCH-CONFIG-CHECKED-AT-START-1

**3.101 TAKE** C25 (B) · The comma settles it: a payment that fails is medium, with or without an error.

```old
It is medium when a payment, a sign-in or a message to customers fails or goes wrong without any error, and low otherwise.
```
```new
It is medium when a payment, a sign-in or a message to customers fails, or goes wrong without any error, and low otherwise.
```

## ARCH-BOUNDED-WORK-1

**3.102 TAKE** C26 (A, B, C) · An account that anyone creates is no barrier.

```old
when anybody can fill the memory from outside
```
```new
when anybody, or any customer after signing up, can fill the memory from outside
```

## ARCH-FILTER-IN-DATABASE-1

**3.103 TAKE CHANGED** C27 (own) · In an app that only staff use nobody is a "customer", and the page is as slow for them.

```old
or a busy request loads the whole table
```
```new
or a page or a request that people wait for loads the whole table
```

## ARCH-READ-NEEDED-COLUMNS-1

**3.104 TAKE** C28 (A, B, C) · Who a page is for can be read, how often it is opened can't.

```old
or whole documents on a page that is opened often,
```
```new
or whole documents on a page for customers or on the first page of the app,
```

## ARCH-GRACEFUL-SHUTDOWN-1

**3.105 TAKE** C29 (B, C) · A payment is seldom "kept only in memory", and cutting it off still harms.

```old
a payment, an order or a job that is kept only in memory and is running at that moment.
```
```new
a payment or an order that is running at that moment, or a job that is kept only in memory.
```

## ARCH-LOAD-IN-STEPS-1

**3.106 TAKE** C30 (A, B, C) · Requests can be counted, steps can't.

```old
waits through three or more steps
```
```new
waits through three or more requests one after the other
```

## ARCH-REQUEST-LIMITS-1

**3.107 TAKE CHANGED** C31 (A, B, C) · The first form had no severity. An account that anyone creates counts like none, as in C26. One sentence replaces two.

```old
It is medium when people who aren't signed in can send the request and low otherwise. Third,
```
```new
Third,
```

```old
This is medium when people who aren't signed in may upload and low otherwise.
```
```new
In all three forms it is medium when people who aren't signed in, or anybody who can create an account, can send the request or the file, and low otherwise.
```

## ARCH-STRUCTURED-ERRORS-1

**3.108 TAKE CHANGED** C32 (own) · Adding it behind "low when only a text on the screen is wrong" would give one case two severities. What a customer entered is high in the sister rules (A2, C19). Two options hold the sentences.

```old
It is high when a payment or an order is lost for good that way. It is medium when the app then does the wrong thing and low when only a text on the screen is wrong.
```
```new
It is high when a payment, an order or what a customer entered is lost for good that way. It is medium when the app then does the wrong thing or a wrong text leads a person to pay or order twice, and low when only a text on the screen is wrong.
```

## UI-ERROR-BOUNDARY-1

**3.109 TAKE** C33 (A) · True: `lib/hooks.tsx` of React Router has a `DefaultErrorComponent` with "Unexpected Application Error!" that is shown when a data router has no `errorElement` (github.com/remix-run/react-router, opened today). B and C hadn't found it.

```old
when a page that is built into the framework replaces the app, as in Next.js.
```
```new
when a page that is built into the framework replaces the app, as in Next.js or in a React Router app made with `createBrowserRouter`.
```

## UI-SHARED-STATE-1

**3.110 OWNER** C34 (A, B, C; serious; question 6) · A wrong value in an order is more than low, and only the limit keeps it there. My recommendation: raise the highest severity of the rule from low to medium. Then these two sentences change.

```old
A finding is low at most.
```
```new
It is medium when an action can save, order or pay with the copy that wasn't updated, and low otherwise.
```

```old
A recommendation about state in the browser, and low at most.
```
```new
A recommendation about state in the browser, low, and medium when an old copy can end up in a saved record or an order.
```

## JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1

**3.111 TAKE CHANGED** C35 (C) · The proposal is right, and "worth a note" beside it still allows silence.

```old
Worth a low or medium note is only a large feature that is bundled while comparable features of the same app load on demand.
```
```new
The one finding is a large feature that is bundled while comparable features of the same app load on demand. It is medium when the feature brings a library of its own that no other first page needs, and low otherwise.
```

## JAVASCRIPT-VUE-PROPS-DOWN-EVENTS-UP-1

**3.112 TAKE CHANGED** C36 (A, C) · "Can make a feature fail" names no severity either.

```old
The first one can make a feature fail. The other two are low unless a wrong result can be shown.
```
```new
The first one is medium, because the change is lost. The other two are low, and medium when a wrong result can be shown.
```

## JAVASCRIPT-ANGULAR-NO-DIRECT-DOM-MANIPULATION-1

**3.113 TAKE CHANGED** C37 (own) · Two hands that set the same value are hardly a fault, so the example doesn't help. Same text as in B63.

```old
The finding is medium when a user meets the error and low otherwise.
```
```new
The finding is medium when the page fails or a text, a value or a control that people read or use can then be wrong, and low when only its look is, such as a class.
```

## JAVASCRIPT-ANGULAR-ONPUSH-CHANGE-DETECTION-1

**3.114 TAKE** C38 (B, C) · The example shows what is left for low.

```old
It is medium when a user meets it and low otherwise.
```
```new
It is medium when a user meets it and low otherwise, such as a value that something else on the same screen redraws within a second.
```

## TESTING-ARRANGE-ACT-ASSERT-1

**3.115 TAKE** C39 (A, B, C) · A test whose checks can be skipped stays green whatever happens.

```old
This third form is medium at most, the other two are low.
```
```new
This third form is medium, the other two are low.
```

```old
The first two are low, the third is medium at most.
```
```new
The first two are low, the third is medium.
```

# D. Two rules claim the same fault

## PROC-CI-MIGRATION-HYGIENE-1

**3.116 TAKE CHANGED** D1 (C) · One mistake, two findings. A whole table that a script creates is the same case as a column. The sentence goes into ARCH-APP-DATABASE-AGREE-1.

```behind
while a query that names a column no migration creates is still reported here.
```
```add
A table or a column that a script in the repository creates outside the migrations belongs to PROC-CI-MIGRATION-HYGIENE-1 alone where that rule is in your list, also in Django.
```

## ARCH-API-DTOS-1

**3.117 TAKE CHANGED** D2 (B) · The owner is settled already: ARCH-BOUNDARY-VALIDATION-1, and three texts send the case there. That this rule is silent beside it does no harm. What is missing is the severity when it runs alone. Three options hold the sentence.

```behind
when the record has a field that the caller must not set, such as a price or the status of an order.
```
```add
It is high.
```

## ARCH-IAC-1

**3.118 TAKE CHANGED** D3 (C) · Turning the rule around changes no finding, because the text already says which rule gets the secrets. "Low or medium" does need a line between the two.

```old
the next run can undo that change. It is low or medium.
```
```new
the next run can undo that change. It is medium when the resource holds data or decides who gets in, and low otherwise.
```

## ORCH-CONFORMANCE-1

**3.119 TAKE CHANGED** D4 (A, C; serious) · Without it, an agent that may edit only `src/checkout/` counts as narrow and lands in the milder rule. With examples it fits B28. Three options hold the sentence, and ORCH-PREREVIEW-1 needs it too.

```behind
and a job with neither a check nor a person is then reported there alone, unless it merges only a narrow class of the agent's changes, which stays here.
```
```add
A limit on the folders that the agent may edit makes the class narrow only when a wrong change there can't reach customers, such as in documents or tests.
```

In ORCH-PREREVIEW-1:

```behind
### ORCH-PREREVIEW-1: A person decides on an agent's change before it is merged, with or without an AI review first
```
```add
A limit on the folders that the agent may edit makes the class narrow only when a wrong change there can't reach customers, such as in documents or tests.
```

# E. The text does not say where the finding stands

## FIREBASE-APP-CHECK-1

**3.120 TAKE** E1 (B, C) · The place always exists, because the rule needs it.

```behind
### FIREBASE-APP-CHECK-1: An app whose clients call Firebase directly uses App Check to keep out scripts and copies of the app
```
```add
The finding stands at the place where the client starts Firebase.
```

## FIREBASE-RULES-TESTS-1

**3.121 TAKE CHANGED** E2 (A, C) · A project can have three rules files.

```behind
### FIREBASE-RULES-TESTS-1: Security rules that let clients reach data are tested against the emulator
```
```add
The finding stands at the rules file, and at the first one by path when there are several.
```

## ARCH-PAYMENT-RECONCILIATION-1

**3.122 TAKE** E3 (A, B, C) · That code exists in each case.

```behind
It is the same fault when a webhook handles only the first payment and access depends on a stored subscription state that nothing ever takes back.
```
```add
The finding stands at the code that stores the state.
```

## ORCH-NEW-PATH-TESTS-1

**3.123 TAKE CHANGED** E4 (A, B) · A project without any tests has the fault once, and no function is "the" one.

```behind
### ORCH-NEW-PATH-TESTS-1: Logic that handles money, access or stored data comes with a test that runs it
```
```add
The finding stands at the function without a test, and for a project without any tests at its manifest, such as `package.json` or `pyproject.toml`.
```

## UI-REACT-HOOKS-LINT-1

**3.124 TAKE** E5 (A, B, C) · Both cases have a place.

```behind
### UI-REACT-HOOKS-LINT-1: A React project's own lint setup checks the two hook rules: hooks at the top level and complete dependency arrays
```
```add
The finding stands at the lint configuration, or at `package.json` when there is none.
```

## ARCH-ONE-IMPORT-PATH-1

**3.125 TAKE CHANGED** E6 (A, C) · More than two files can import the symbol. The old sentence is quoted in `UNCLEAR.md`, the export doesn't show it.

```old
Make one finding for each symbol, with its places.
```
```new
Make one finding for each symbol, with the imports by both paths as its places and not the definition.
```

## TESTING-FILES-FOUND-1

**3.126 TAKE CHANGED** E7 (A, B, C) · A file that a runner's own defaults don't match is left out by no setting.

```behind
### TESTING-FILES-FOUND-1: Every test file is found by a test command of the project
```
```add
The finding stands at the setting or the test command that leaves the file out, and at the test file when neither does.
```

# F. Rules that call their own finding no fault

## PROC-FEATURE-FLAGS-1

**3.127 TAKE** F1 (A, B, C; question 7) · Report nothing. "No way here is a fault in the app." The sentence in the directive that calls a mix worth a note or a remark goes out.

```behind
### PROC-FEATURE-FLAGS-1: Unfinished features reach the main branch in one agreed way, such as behind a flag that is off
```
```add
Report nothing by this rule.
```

## ARCH-CURSOR-PAGINATION-1

**3.128 TAKE** F2 (A, B, C; question 7) · Report nothing. A list without a limit has its own rule. The sentence in the directive that calls a mix worth a note or a remark goes out.

```behind
### ARCH-CURSOR-PAGINATION-1: How lists are split into pages: by cursor, by offset, whole when they stay small or in both ways
```
```add
Report nothing by this rule.
```

## ARCH-MONOLITH-FIRST-1

**3.129 TAKE** F3 (A, B, C; question 7) · Report nothing. The rule has no fault.

```behind
### ARCH-MONOLITH-FIRST-1: How the app is split for deployment: one service, a message broker between its parts or independent services
```
```add
Report nothing by this rule.
```

## ARCH-API-VERSIONING-1

**3.130 TAKE** F4 (A, C) · Report it as low. Unlike the others here, the mix reaches people outside the team, who can't look into the code, and both ways can be read there.

```behind
### ARCH-API-VERSIONING-1: How the API is versioned: in the URL, in a header, in a query parameter, by date, by content negotiation or not at all
```
```add
Report it as low, once for the API, when endpoints of the same published API carry their version in different ways and nothing says that the API is moving from one to the other. Report nothing else by this rule.
```

## PYTHON-FLASK-APP-FACTORY-1

**3.131 TAKE CHANGED** F5 (C; serious) · No habit at all: the routes on the second app object answer nobody. A and B say low, but a page or an endpoint that is missing in the live app is medium at least.

```old
Only a mix in one service is worth a note:
```
```new
Only a mix in one service is a fault, and it is medium:
```

## JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1

**3.132 TAKE** F6 (A, B, C; question 7) · Report nothing. Files don't show which component is new. The sentence in the directive that calls a mix worth a note or a remark goes out.

```behind
### JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1: New React components are written in one style: as functions with hooks or as classes
```
```add
Report nothing by this rule.
```

## JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1

**3.133 TAKE** F7 (A, B, C; question 7) · Report nothing. The text itself says that the older style "isn't a fault".

```old
At most a low note is due when an app that otherwise uses Toolkit has a single reducer written by hand with action constants and a switch.
```
```new
Report nothing by this rule, also when an app that otherwise uses Toolkit has a single reducer written by hand.
```

## JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1

**3.134 TAKE CHANGED** F8 (B; serious) · Report it. A date that comes back as text and is then asked for `.getTime()` breaks the page. When nobody uses it as a date, low is right.

```behind
### JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1: Redux state that is saved, restored or sent from the server holds only values that survive as JSON
```
```add
Report it as medium when the code uses the value after the restore as if it were still what it was, such as `.getTime()` on a date or `.get()` on a Map, and as low otherwise. Report nothing for values in state that only lives in memory.
```

## PYTHON-TESTING-PARAMETRIZE-1

**3.135 TAKE** F9 (A, B, C; question 7) · Report nothing. "A habit and not a fault." The sentence in the directive that calls a mix worth a note or a remark goes out.

```behind
### PYTHON-TESTING-PARAMETRIZE-1: Cases of one rule are written as one parametrized test or as separate tests
```
```add
Report nothing by this rule.
```

## SQL-AUDIT-COLUMNS-1

**3.136 TAKE** F10 (A, B, C; question 7) · Report nothing. The missing trace of a privileged change is reported by SQL-PRIVILEGED-WRITE-AUDIT-1. The sentence in the directive that calls a mix worth a note or a remark goes out.

```behind
### SQL-AUDIT-COLUMNS-1: The columns that say who changed a row and when fit what the table holds
```
```add
Report nothing by this rule.
```

# G. Other wording

## SUPABASE-AUTH-EMAIL-CONFIRMATION-1

**3.137 TAKE CHANGED** G1 (A, C; serious) · True: "configured by supabase/config.toml, which supabase init creates, or by supabase/config.jsonc. The keys are the same in both formats". That version 3 writes the second one by itself is not on that page, and the text doesn't need it. SUPABASE-AUTH-PASSWORD-POLICY-1 isn't in this folder. It gets the first added sentence at the place where it names its section.

```behind
The same setting under `[auth.sms]` is about phone numbers and isn't meant here.
```
```add
The settings stand in `supabase/config.toml` or, with the same names nested as objects, in `supabase/config.jsonc`, and all that is said here holds for both.
```

```old
The settings of a live project have `enable_confirmations = false` under `[auth.email]`,
```
```new
The settings of a live project have `enable_confirmations = false` under `[auth.email]` in `config.toml` or the same key in `config.jsonc`,
```

## ARCH-TYPED-PATH-PARAMS-1

**3.138 TAKE CHANGED** G2 (A, C) · A column with a fixed list of values refuses an unknown word with an error 500, also when the list stands only in the schema.

```behind
an id that only looks up a record, when a record that isn't found is handled.
```
```add
A word from a closed list that the code or the database schema holds is a fixed choice, also when it is only bound into a query.
```

## ARCH-MAIN-PATH-COMPLETE-1

**3.139 REJECT** G3 (A) · The directive already says "low for a side path", and the reviewer never gets `qualifies`. No finding changes. It can be corrected on the side.

## TESTING-PYRAMID-1

**3.140 TAKE CHANGED** G4 (A, B, C; serious) · "One refused request for each check" would report most sound suites, which test a shared login once. As it stands, one refused login also covers a check of rights that no test reaches.

```old
direct calls next to at least one test that sends a request through the app and is refused (
```
```new
direct calls next to at least one test that sends a request through the app and is refused by the check in question (
```

```old
one shared check that is tested through one of its routes;
```
```new
one shared check, such as the login or a role, that a refused request through one of its routes tests (a refused login doesn't test the check of rights behind it); a check of the input on a route that any test calls through the app;
```

## TESTING-FAST-UNIT-TESTS-1

**3.141 TAKE** G5 (A, B, C) · Such a sleep waits for nothing to get ready.

```old
that waits with a real sleep of about a second or more, or that calls a live service over the internet:
```
```new
that waits with a real sleep of about a second or more, such as a sleep until a cached value has expired, or that calls a live service over the internet:
```

## JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1

**3.142 TAKE CHANGED** G6 (A, C; question 7) · The proposal reports every app in the middle of a gradual change, which the same text calls correct two sentences before. What is "new" doesn't show, as in F6. So the rule reports nothing.

```old
Worth a low note is only a new component declared in an NgModule when all others of the same app are standalone.
```
```new
Report nothing by this rule.
```

## ARCH-GENERATED-CODE-1

**3.143 REJECT** G7 (A, C) · The sentence describes the inspection program and changes no finding, because it goes into `qualifies`. That marked files are skipped can't be checked in this folder.

