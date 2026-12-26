# Comparison of the three reviews, decided on evidence

2026-12-25. Reviewers A, B and C, drafts in `NEW.md` and changed sentences in `CHANGED.md`.

## Short summary

**Counts.** The tables of the reviewers hold 130 points: A 65, B 35 and C 30. Grouped by sentence or question, and with a few finds of my own, that makes 102 entries here.

| | Entries | TAKE | TAKE CHANGED | REJECT | OWNER |
|---|---|---|---|---|---|
| Part 2 | 67 | 8 | 37 | 21 | 1 |
| Part 1 | 35 | 3 | 11 | 19 | 2 |

The owner keeps SEC-SECRET-COMPARED-SAFELY-1, so 2.29 and 2.30 count. Entry 1.04 changes text only if the owner agrees.

**The six new rules**

| Rule | Decision |
|---|---|
| AI-APP-ANSWER-FITS-APP-DATA-1 | in, changed (2.01, 2.02) |
| AI-APP-ONE-EMBEDDING-MODEL-1 | in, changed (2.06 to 2.08) |
| ARCH-DEPENDENCY-VERSIONS-FIXED-1 | in, changed (2.11 to 2.19) |
| ARCH-MESSAGE-RECIPIENT-FIXED-1 | in, changed (2.21 to 2.26) |
| SEC-SECRET-COMPARED-SAFELY-1 | in, always low (decided by the owner), with 2.29 and 2.30 |
| SQL-NO-DEMO-DATA-IN-MIGRATIONS-1 | in, changed (2.33 to 2.35) |

**The most serious points taken**

1. Faults that a draft or a rule excuses today: a model picks a wrong record that exists (2.01), a tool saves a wrong value (2.02), `app.run(debug=True)` below `if __name__ == "__main__"` (2.54), a check of a secret that lets everybody in while the setting is missing (2.31 and 2.32), an open mail address that ends as "not determined" because a limit might stand in front (2.22) and version ranges in Python without a lockfile (2.11).
2. Faults rated too low: a stranger or any new account who can make themselves an administrator (1.03, 1.12, 1.14, 2.64), the debug mode of Django (2.55), sending any text to anybody behind an account that everybody can create (2.21), a secret in an error response (2.49), changing somebody else's payment data (1.06) and a secret key in browser storage (1.15).
3. Common correct code that would be reported: one embedding model under two names (2.06), a message between two users (2.23), an unused second lockfile (2.12), an error with the app's own text (2.48), `has_role(user_id, role)` (2.50), a secret without the public prefix in a loader (2.47), a small entry that an assistant deletes (1.01) and an `httpOnly` cookie without Secure rated like a token in localStorage (1.16).
4. Repairs that could break a live app: deleting rows by ids that differ from one database to another (2.33), Django without `ALLOWED_HOSTS` (2.58), a new lockfile with other versions than the live ones (2.18), old keys switched off too early (2.59) and a search that is switched before its check (2.08).
5. "High or critical" with nothing to choose by, in three rules (1.09, 1.10, 1.14).

**For the owner**

1. **Should the rule about comparing secrets with a special function go?** It asks for a comparison that always takes the same time, so nobody can guess a secret from tiny differences. Recommendation: yes, drop it. Vercel's own guide shows the plain comparison as correct, and the fault that matters at that line is a missing setting (2.28).
2. **A check of a secret lets everybody in while the secret isn't set on the server, and the code can't show whether it is set. Is that medium?** Recommendation: yes, medium, and as grave as no check when the files show that it isn't set (2.31).
3. **Reading contact data or deleting one record of another customer is critical in one rule, while the wider hole, all records open to every account, is high in others. Leave it?** Recommendation: yes, leave it, and raise the wider holes later (1.07).
4. **May the Firebase rule about "every account gets in" go up to critical?** Its limit is high, but where every account can write to the list of administrators, anyone can take over the app. Recommendation: yes (1.04).
5. **Anyone who creates an account can send any text to any address in the app's name. High or medium?** Recommendation: high, because creating an account stops nobody and the other rules already say so (2.21).
6. **Does an import that fixes only the major version, such as `npm:package@2`, stay correct?** Newer versions below 3 still come in by themselves. Recommendation: yes, because Supabase's own guides write it so and nearly every such project would get a finding (2.14).
7. **Is an error text that reaches the visitor always medium?** Recommendation: yes, and high only when the code itself sends a secret, the settings, another customer's data or a whole error object with the request's headers (2.49).
8. **The app is a login server for other apps and lets the path of the return address open. Medium in place of low?** Recommendation: medium, because the standard asks for the exact address (1.17).

**Open questions of `NEW.md`, answered**

| Question | Answer |
|---|---|
| On top: a secret compared with a missing setting | No rule covers it. A sentence in ARCH-SERVER-AUTHZ-1 and three small corrections, no rule of its own (2.31, 2.32). |
| A1: medium for a wrong value that only stands in a list | Yes, if it is saved. |
| A3: medium too high for small apps | No, once the sentence is narrower (2.39). |
| A5: covered already | Yes, all three agree. |
| B: an error always medium | Yes, with one step up (2.49). |
| C1: `npm:package@2` correct | Yes, and the text says why (2.14). |
| C2: a rule at all | No (2.28). |
| C5: does a login that everybody gets lower the severity | No (2.21). |
| C6: is the title clear | No, new title in 2.60. |

**Not settled**

- Two pages of TanStack differ on whether a setting without the public prefix that a loader names gets into the browser. I followed the page that explains the settings. Nothing was built to try it.
- ARCH-CONFIG-CHECKED-AT-START-1, DEP-AUDIT-1 and the other rules outside this folder are known to me only by title or not at all.
- The test cases that `NEW.md` lists aren't in this folder. These change with the decisions: the message behind a login (2.21), the comparison of secrets (2.28) and new cases for 2.01, 2.06, 2.31 and 2.54.

**Check.** `check_compared.py` in this folder finds each old sentence word for word in the drafts or rules, applies all changes together and looks for dashes. It ran without a problem.

# Part 2, by rule

How to read it: each point has a number, a decision and the letters of the reviewers who raised it. `old` is the exact text in the draft (or in the rule as it is today), `new` takes its place. `behind` names a sentence that stays, and `add` comes directly after it. Points marked "own" came up when I fitted the texts together.

## AI-APP-ANSWER-FITS-APP-DATA-1 (new): in, changed

**2.01 TAKE CHANGED** (A, B; serious) · An id that exists passes a foreign key, also when it is the wrong one. The model names invoice 71 in place of 17, both exist, and 71 is marked as paid. The draft calls that correct, although its own remediation says "Limit the lookup to the customer the document or message belongs to." The same goes for a choice from a list. B's text would have reported a customer found by an exact name, which is ordinary code, so that is named too.

```old
a lookup or a foreign key that refuses an unknown id, when the code handles the refusal; a choice from a list that code built from the app's own rows for this case;
```
```new
a name or an email address that fits exactly one customer; a lookup that refuses an unknown id and searches only the records of the customer the document or message belongs to, when the code handles the refusal; a choice from a list that code built from the app's own rows for this case (where such a lookup or choice moves money or gives access, the code also compares the record with another value of the answer, such as the amount);
```

**2.02 TAKE CHANGED** (C; serious) · The last sentence sends every argument of a tool to two rules that don't ask whether a value is true. `execute: ({ meterId, reading }) => db.readings.insert(...)` with a user who may do that is then reported by nobody. C's text would report a chat in which people state the value themselves, so that is exempt.

```old
The arguments of a tool that the model calls itself belong to AI-APP-TOOLS-ACT-AS-USER-1 and AI-APP-TOOLS-ASK-FIRST-1 and are not reported here.
```
```new
Whether the user may do what a tool does belongs to AI-APP-TOOLS-ACT-AS-USER-1, and a tool that deletes, pays, sends or publishes without a confirmation to AI-APP-TOOLS-ASK-FIRST-1. Any other value that a tool saves without a comparison is reported here, but not one that the user states in the same chat.
```

Rejected:
- **2.03 REJECT** (A) "Exclude display-only estimates": already out, the fault needs a value "that code saves as a fact or acts on".
- **2.04 REJECT** (A) High for replacing something that a person entered is too much: this is a severity, the owner's policy, and it can be decided from the code.
- **2.05 REJECT** (B) A pointer to ARCH-PAYMENT-MATCHES-ORDER-1: that rule asks which order a real payment belongs to, not whether a model's word counts as a payment.

Open question, medium for a wrong value that only stands in a list: yes. It is saved as a fact, and later figures build on it. A value that is only shown is no fault.

## AI-APP-ONE-EMBEDDING-MODEL-1 (new): in, changed

**2.06 TAKE CHANGED** (B; serious) · One model often has two names. Supabase's own guides use `gte-small` in an Edge Function and `Supabase/gte-small` elsewhere (`sources/005.txt`, `sources/006.txt`), and that model's page calls itself a "Fork of https://huggingface.co/thenlper/gte-small". The draft exempts only "the same name written twice", so correct code would be reported as high.

```old
one constant, setting or function that both sides use, or the same name written twice;
```
```new
one constant, setting or function that both sides use, or the same name written twice; one model under two names, such as a copy for another runtime, the prefix of a hub or a gateway or the name of a deployment (`Xenova/all-MiniLM-L6-v2` and `sentence-transformers/all-MiniLM-L6-v2`, `openai/text-embedding-3-small` and `text-embedding-3-small`);
```

**2.07 TAKE** (B) · The provider's page confirms it ("embeddings generated from different models can be used interchangeably"), and a reader can't know the case from the code.

```old
two models whose provider documents that their embeddings may be compared with each other;
```
```new
two models whose provider documents that their embeddings may be compared with each other, such as those of the Voyage 4 series;
```

**2.08 TAKE CHANGED** (A) · The remediation switches the live search first and checks it afterwards.

```old
5. Switch the search to the new column, check it as below and only then remove the old one.
```
```new
5. Check a search on the new column as below, then switch the app to it. Remove the old one only when the app has worked with the new one for a while.
```

Rejected:
- **2.09 REJECT** (A) "Neither absence of an error nor uselessness of every hit follows": Supabase says "Comparing embeddings created by different models will yield meaningless results."
- **2.10 REJECT** (A) High only for decisions with consequences: that can't be read from the code, the draft's line can.

## ARCH-DEPENDENCY-VERSIONS-FIXED-1 (new): in, changed

**2.11 TAKE CHANGED** (C; serious) · `openai>=1.0,<2.0` or `fastapi~=0.115` without a lockfile brings other versions with each build, just like `^5.1.0` without one, which the first form reports. The draft names only "a lower limit".

```old
Second, a requirements file that names packages without a version or with a lower limit only (`fastapi`, `openai>=1.0`) and no file of pinned versions that the installation uses.
```
```new
Second, a requirements file that names packages without an exact version (`fastapi`, `openai>=1.0`, `httpx~=0.27`) and no lockfile or file of pinned versions that the installation uses.
```

**2.12 TAKE CHANGED** (A, B; serious) · Two points about the fourth form. A: with `npm ci` in the build an old `yarn.lock` beside it changes nothing, so the draft would report correct code. B: a container file with `COPY package.json ./` and then `RUN npm install` is a common way past a lockfile, and it is missing.

```old
Fourth, a lockfile that the build of the live app passes by: `npm update` or a removed lockfile in the build, `pip install` from an open requirements file beside `uv.lock`, or two lockfiles of different package managers for one `package.json` that name different versions of the same direct dependency.
```
```new
Fourth, a lockfile that the build of the live app passes by: `npm update`, a removed lockfile or a container file that copies `package.json` without its lockfile before it installs, `pip install` from an open requirements file beside `uv.lock`, or two lockfiles of different package managers for one `package.json` that name different versions of the same direct dependency, when nothing shows which one the build uses.
```

**2.13 TAKE CHANGED** (B, C) · Lockfiles of other tools are missing, so a strict reader reports an app that has one. C is right about npm ("As of npm v12, `npm-shrinkwrap.json` is no longer read or written by npm."), but without the name an app on npm 11 would be reported.

```old
a `package.json` with dependencies and no `package-lock.json`, `npm-shrinkwrap.json`, `pnpm-lock.yaml`, `yarn.lock`, `bun.lock` or `bun.lockb` for it, a `pyproject.toml` that an app is installed from with no `uv.lock`, `poetry.lock` or pinned requirements file.
```
```new
a `package.json` with dependencies and no `package-lock.json`, `npm-shrinkwrap.json` (read only by npm before version 12), `pnpm-lock.yaml`, `yarn.lock`, `bun.lock` or `bun.lockb` for it, a `pyproject.toml` that an app is installed from with no `uv.lock`, `poetry.lock`, `pdm.lock`, `Pipfile.lock`, other lockfile or pinned requirements file.
```

**2.14 TAKE CHANGED** (A, B, C) · `npm:package@2` in an Edge Function stays correct: it is the form of Supabase's own guide ("import { createClient } from 'npm:@supabase/supabase-js@2'"), so C's text would report nearly every Supabase project. C is right that it is a range. The text says so, or a reader takes it for a contradiction.

```old
an import that names at least the major version, such as `npm:@supabase/supabase-js@2`;
```
```new
an import that names at least the major version, such as `npm:@supabase/supabase-js@2`, because the providers' own guides write it so, although newer versions below 3 still come in;
```

**2.15 TAKE CHANGED** (B) · A map, a captcha or analytics have the same reason as the payment form. "Only offered without a version" doesn't fit all of them.

```old
a script of a provider that is only offered without a version, such as a payment form.
```
```new
a script that belongs to a provider's service and that the provider updates itself, such as a payment form, a map, a captcha or analytics.
```

**2.16 TAKE CHANGED** (B) · `bun.lockb` is binary, so its versions can't be compared.

```old
When the code shows only a part of the repository, or the build may fix the versions in a place that isn't shown,
```
```new
When the code shows only a part of the repository, when versions stand in a lockfile that can't be read, such as `bun.lockb`, or when the build may fix them in a place that isn't shown,
```

**2.17 TAKE CHANGED** (C) · DEP-AUDIT-1 isn't in `LIBRARY.md`. `NEW.md` calls it "a check by a tool", so a reader could assign a finding to a rule that isn't on any list. C's replacement CICD-DEPENDENCY-AUDIT-1 is wrong too: it asks whether the project runs such a comparison.

```old
A fixed version with a known weakness belongs to DEP-AUDIT-1, a runtime or base image to SEC-NO-END-OF-LIFE-RUNTIME-1,
```
```new
A fixed version with a known weakness is found by a check of its own and not reported here. A runtime or base image belongs to SEC-NO-END-OF-LIFE-RUNTIME-1,
```

**2.18 TAKE CHANGED** (A; serious) · A lockfile that is created today takes the newest versions that fit, not those that are live. Step 1 finds out what is live, but step 2 never says to compare.

```old
For JavaScript, create the lockfile with the package manager you use, commit it and delete the lockfiles of others.
```
```new
For JavaScript, create the lockfile with the package manager that the live build uses, compare it with the versions from step 1, set those that differ back and commit it. Delete another lockfile only when no build uses it.
```

**2.19 TAKE** (C) · OWASP names `--frozen-lockfile` for Yarn, and Yarn's own page keeps it only "as an alias for compatibility".

```old
`yarn install --immutable`,
```
```new
`yarn install --immutable` (`--frozen-lockfile` in Yarn 1),
```

Rejected:
- **2.20 REJECT** (A) The title promises too much: the exceptions stand in the text, and no finding changes.

## ARCH-MESSAGE-RECIPIENT-FIXED-1 (new): in, changed

**2.21 TAKE CHANGED** (A, B, C; serious) · A login that everybody can get doesn't lower the severity. The library already decided this in the same way: "also when that takes an account, because anyone can create one" (FIREBASE-STORAGE-RULES-OPEN-1). B's hurdle of a confirmed address doesn't count either, because FIREBASE-RULES-AUTH-ONLY-1 says "anyone can verify their own". What is left for medium is a caller whose words only stand inside the app's own text. The test case behind a login changes from medium to high.

```old
Severity is high when the caller needs no login and may write the whole text, and medium when a login is needed that anybody can get or when the app's own message only repeats a part that the caller wrote.
```
```new
Severity is high when the request sets the subject, the body, the HTML or a link, also behind a login that anybody can get, and medium when the caller's words only stand inside a text that the app wrote, such as a copy of a contact message.
```

**2.22 TAKE CHANGED** (A; serious) · "or whether a limit stands in front of the address" makes the rule answer "not determined" for every open address, because a limit at a gateway can never be ruled out from the code. A limit also doesn't make an open form for spam correct. It matters only for invitations and newsletters.

```old
When the code doesn't show who can get an account or whether a limit stands in front of the address, the answer is "not determined" and no fault is asserted.
```
```new
When the code doesn't show who can get an account or, for an invitation or a newsletter, whether something limits how many are sent, the answer is "not determined" and no fault is asserted.
```

**2.23 TAKE CHANGED** (B; serious) · A message from one user to another in a marketplace takes the recipient's id and the text from the request. That is the purpose of the app and would be reported. B exempts it without a condition, and then `{ userId, html }` to any customer is correct too, so the app's own text has to stand around the words.

```old
such as their customers, their team or the other side of a conversation;
```
```new
such as their customers, their team or the other side of a conversation; a message to another user of the app whom the request names by an id, as in a marketplace, when the server looks the address up and the app's own text stands around the words;
```

**2.24 TAKE CHANGED** (B) · A fixed `to` beside a `cc` from the request is the same fault and easy to overlook.

```old
takes both the recipient and the text from the request (the body, the subject, the HTML or a link),
```
```new
takes both the recipient (also in `cc` or `bcc`) and the text from the request (the body, the subject, the HTML or a link),
```

**2.25 TAKE CHANGED** (C) · `/api/test-email` that sends a fixed text would fall between two rules, because each names the other. The matching half stands in 2.53.

```old
and an address made only for trying out the sending of mail stays here.
```
```new
and an address made only for trying out the sending of mail to ARCH-NO-TEST-BRANCH-1, unless the caller chooses the recipient and the text.
```

**2.26 TAKE** (own) · An address without a login that sends any text to anybody also fits ARCH-SERVER-AUTHZ-1 ("asks for no login at all"). One of them has to own it. This sentence goes into ARCH-SERVER-AUTHZ-1.

```behind
An action that checks the login but not whether the record belongs to the caller belongs to ARCH-FETCH-THEN-AUTHORIZE-1.
```
```add
An address that sends any text to any recipient for anybody belongs to ARCH-MESSAGE-RECIPIENT-FIXED-1 alone where that rule is in your list.
```

Rejected:
- **2.27 REJECT** (A) `replyTo` needs a check of the address and the test needs a test mailbox: the mail libraries check it, and "The form on the page still reaches you" tests the wanted case.

Open question: no, a login that everybody can get doesn't lower the severity (2.21).

## SEC-SECRET-COMPARED-SAFELY-1 (new): in, always low (decided by the owner)

**DECIDED by the owner on December 25, 2026: keep it, at low.** 2.29 and 2.30 are taken, and so is its pointer in ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1. The recommendation below was not followed.

**2.28 OWNER** (A keep, B and C drop) · My recommendation is to drop it, with its pointer in ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1. The weakness is real, but OWASP asks for this only at its highest level. The current guide of a large host prints `if (!cronSecret || authHeader !== ...)` as its correct example (https://vercel.com/docs/cron-jobs/manage-cron-jobs), so the rule would report code that follows the guide. At the same line it would show a low finding where the fault that counts is a missing setting (2.31). When it goes, the old sentence "An HMAC compared with `==` and a missing check of the time stamp are weaknesses, but not this fault." stays as it is.

If the owner keeps it, two changes are needed:

**2.29 TAKE CHANGED** (B; only if kept) · Correct code of other languages is missing.

```old
`crypto.timingSafeEqual`, `hmac.compare_digest`, `secrets.compare_digest` or `constant_time_compare` in Django;
```
```new
`crypto.timingSafeEqual`, `hmac.compare_digest`, `secrets.compare_digest`, `constant_time_compare` in Django, `crypto.subtle.verify` or the like in another language;
```

**2.30 TAKE CHANGED** (A; only if kept) · Not every provider signs the time. GitHub's signature covers only the content.

```old
It also checks the time of the message.
```
```new
Some of them also check the time of the message.
```

## The question on top: a secret compared with a setting that is missing

No rule covers it. ARCH-CONFIG-CHECKED-AT-START-1 asks for a check at the start and doesn't say that a door opens. ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1 covers it for webhooks already: "while no signing secret is configured, because a missing setting then opens it to everyone". Three other rules call a check of a secret correct without a condition, so today the fault is excused. It is a sentence in ARCH-SERVER-AUTHZ-1 and no rule of its own, because that rule owns a check that does nothing.

I ran the cases in Node.js and Python. `undefined === undefined` passes, "Bearer undefined" passes a comparison with a template text, and `None == None` passes. `Headers.get()` returns `null`, so there `null !== undefined` refuses. That is why the example uses `req.headers[...]`.

**2.31 TAKE CHANGED** (A, B, C; serious; severity is question 2 for the owner) · A and C name no step that can be decided, and B's "medium at least" leaves it open. The same rule already rates a way in that hangs on an unset variable: "is medium at least when it hangs on a setting of the project's own that nothing keeps out of the live app".

```behind
A check on the page that shows a form doesn't protect the endpoint or the Server Action behind it.
```
```add
A secret from the caller is no check when a missing setting lets everybody through: `req.headers['x-cron-secret'] !== process.env.CRON_SECRET` passes a request without the header while the variable isn't set, a comparison with `` `Bearer ${process.env.CRON_SECRET}` `` passes `Bearer undefined`, and `if (secret && header !== secret)` skips the check. It is medium, and counts like a missing check when the files show that the live app runs without the setting. It is reported here alone, also in an Edge Function or a handler with Supabase's secret key, but for a webhook by ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1. It is correct when the code refuses every request while the setting is missing, or when the app doesn't start without it.
```

**2.32 TAKE CHANGED** (B, C) · The three places that excuse it. One rule owns the fault, because the other two can't rate anything below high.

In ARCH-SERVER-AUTHZ-1:

```old
a scheduled call that checks a secret;
```
```new
a scheduled call that checks a secret and is refused while the setting for it is missing;
```

In SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1:

```old
a job that checks a secret (`CRON_SECRET`, `auth: 'secret'`);
```
```new
a job that checks a secret (`CRON_SECRET`, `auth: 'secret'`; a check that a missing setting switches off belongs to ARCH-SERVER-AUTHZ-1);
```

In SUPABASE-AUTH-EDGE-JWT-1:

```old
a comparison with a secret that only the caller knows;
```
```new
a comparison with a secret that only the caller knows (one that a missing setting switches off belongs to ARCH-SERVER-AUTHZ-1);
```

## SQL-NO-DEMO-DATA-IN-MIGRATIONS-1 (new): in, changed

**2.33 TAKE CHANGED** (A, B, C; serious) · "Deletes exactly these rows by their ids": when the database made the ids, the same number is a sample on one system and a customer on another. `on delete cascade` takes real rows along.

```old
Write a new one that deletes exactly these rows by their ids.
```
```new
Write a new one that deletes exactly these rows: by their ids only if the old migration wrote the ids itself, otherwise by the values it wrote, after a look at the rows in the live database. Look first for a foreign key with `on delete cascade`, because it deletes real rows too.
```

**2.34 TAKE CHANGED** (C) · "Move the inserts" contradicts "Don't edit a migration that has already run" one step earlier.

```old
3. Move the inserts into the seed file or script of your tool and check that the live deployment doesn't run it.
```
```new
3. Copy the inserts into the seed file or script of your tool, leave the old migration as it is and check that the live deployment doesn't run the seed.
```

**2.35 TAKE** (B) · A start command such as `prisma migrate deploy && prisma db seed` brings the same content into the live app. The draft only implies it.

```old
Data migrations in Django, Alembic, Prisma, Drizzle or Rails count like SQL files.
```
```new
Data migrations in Django, Alembic, Prisma, Drizzle or Rails count like SQL files, and so does a seed file that the release of the live app runs.
```

Rejected:
- **2.36 REJECT** (A) Names and pictures are only clues: made-up products with pictures from a placeholder service are the most common form, and the owner prefers a finding in doubt.
- **2.37 REJECT** (A) A later deletion proves nothing: the content is gone from the live app, so there is nothing left to do.
- **2.38 REJECT** (C, unsure) `--include-seed`: true, the command's page lists "--include-seed" as "Include seed data from your config."

## ORCH-NEW-PATH-TESTS-1

**2.39 TAKE CHANGED** (A, B, C) · The words "money, access or stored data" fit every prompt whose answer is saved. The rule's own words are narrower: "a rule for what may be changed or deleted". C is right that no severity is named, although `NEW.md` says medium. A sees a conflict with "a test at any level that runs the path", but the draft already says that a test with a prepared answer runs "not the prompt".

```old
A prompt whose answer decides about money, access or stored data is such logic too, because other words or another model change the decision.
```
```new
A prompt whose answer decides who pays or gets how much, who gets access or which stored data is changed or deleted is such logic too, because other words or another model change the decision. A tag or a text that is only saved decides nothing of this kind.
```

```old
All such prompts of the app are one problem.
```
```new
All such prompts of the app are one problem at medium, and part of the one problem of a project without any tests.
```

**2.40 TAKE CHANGED** (A, B; serious) · "Real examples without names" still hold addresses and numbers of customers, and the sentence before says "never live data, a real card or a real key". The number twenty stands in no source, and one rule less doesn't always lower the result.

```old
For a prompt, save twenty or more real examples without names and with the decision you expect,
unusual ones and ones that must be refused included. Send them to the real model with a script or a
test that is off by default, because each run costs a little, and write down how many must be
right. Run it whenever the prompt or the model changes. Verify by taking one rule out of the
prompt: the number of right decisions drops below your limit.
```
```new
For a prompt, write a few dozen examples that look like real ones, with made-up people and numbers
and with the decision you expect, unusual ones and ones that must be refused included. Send them to
the real model with a script or a test that is off by default, with a key of its own that has a
spending limit, and write down how many must be right. Run it whenever the prompt or the model
changes. Verify by taking out a rule of the prompt that several examples depend on: they fail.
```

Open question, is medium too high for small apps: no, not with the narrower sentence.

## ARCH-BOUNDARY-VALIDATION-1 (two options, the same text in both)

**2.41 TAKE** (B; A in part) · A mode that only promises JSON looks like a schema and is none. OpenAI's page: "only Structured Outputs ensure schema adherence". `generateObject` is marked as old in the AI SDK and still common. Both changes also cover A's point that the name of a function alone proves nothing.

```old
An answer that a library or the provider holds to a schema, such as `Output.object` in the AI SDK, `responses.parse` or `messages.parse`, is checked.
```
```new
An answer that a library or the provider holds to a schema, such as `Output.object` or `generateObject` in the AI SDK, `responses.parse` or `messages.parse`, is checked. A mode that only promises JSON, such as `response_format: { type: 'json_object' }`, checks no field.
```

Rejected:
- **2.42 REJECT** (A, B, C) "`inputValidator` in older versions" is in doubt: it is true. TanStack's repository has `.validator` in v1.131, `.inputValidator` in v1.140 and v1.150 and `.validator` again today.
- **2.43 REJECT** (C) `messages.parse` has no source: Claude's page on structured outputs shows `client.messages.parse()` and says it "validates the response".
- **2.44 REJECT** (A) "Count any effective checks elsewhere": the rule says so already, "checks by hand that cover the values in use".

## ARCH-SERVER-AUTHZ-1 (TanStack Start; the missing setting stands above in 2.31)

**2.45 TAKE CHANGED** (A) · A team from `sendContext` that the server looks up in the table of memberships is checked, but the sentence asks for a comparison "with the session".

```old
and is no check until the server compares it with the session.
```
```new
and is no check until the server checks it against its own session or database.
```

Rejected:
- **2.46 REJECT** (C) The page on middleware wasn't among the sources: I opened it. It says "never from sendContext. Anything the client can send, the client can lie about."

## JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1

**2.47 TAKE CHANGED** (A, B, C; serious) · "A secret that one of them reads reaches every visitor" is false for one without the prefix. TanStack's page on settings: "client code can only read variables exposed by your build tool's public prefix". The rule itself says so later: "Also not a fault: a secret without the prefix that code shared by server and browser names, because the browser gets nothing." A line in another guide of theirs is marked "Exposed to client", but it is a comment in an example and explains no way in which the value gets there. C's text claims a returned secret for this rule, and UI-AUTH-TOKEN-STORAGE-1 has that already ("One that a server hands out").

```old
The loader and the `beforeLoad` of a route in TanStack Start are no server files: they run in the browser too, so a secret that one of them reads reaches every visitor.
```
```new
The loader and the `beforeLoad` of a route in TanStack Start are no server files: they run in the browser too, so a secret with a public prefix that one of them reads reaches every visitor. One without the prefix isn't sent when they only read it, and one that they return belongs to UI-AUTH-TOKEN-STORAGE-1.
```

## ARCH-NO-LEAKY-ERROR-DETAILS-1

**2.48 TAKE CHANGED** (A, B, C; serious) · `throw new Error('Choose a date')` is a text for the caller and would be reported. The publisher's own examples are written that way. B adds the count: without it nearly every such app gets one finding for each function.

```old
An error that a server function of TanStack Start throws and nobody replaces is such a response, because the framework sends its message to the browser.
```
```new
An error of a database, a library or another service that leaves a server function of TanStack Start is such a response, because the framework sends its message to the browser: `if (error) throw error` after a database call, or a call whose failure nothing catches. All server functions of an app that do this are one problem. An error that the app throws with a text of its own is none, and neither is one that a middleware replaces.
```

**2.49 TAKE CHANGED** (A, B, C; serious) · One severity is right, because nobody can see in the code which text an error will carry. One step up is needed. `res.status(500).json(err)` with an error of Axios sends its `config` with the request's headers, as the library's source shows (`toJSON`), and those hold the key.

```old
Such a response is medium, whichever text it shows.
```
```new
Such a response is medium, whichever text the error carries. It is high when the code itself puts a secret, the settings, another customer's data or the whole error object of an HTTP client into it, because that object holds the request's headers.
```

Open question, always medium: yes, with this one step up.

## ARCH-RESPONSE-FIELD-PROJECTION-1

**2.50 TAKE** (A, B, C; serious) · Two sentences of the draft claim the same code. A function that says "for any id" whether somebody is an administrator is the fault, and `has_role(user_id, role)` is correct. C wants it reported whenever the API can call it. That would report the usual Supabase pattern in most apps and contradict SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1, which calls it correct. B's line can be decided: a name or an email address can be guessed, a random id can't.

```old
and an address or a database function that says for any id, name or email address whether that person is an administrator.
```
```new
and an address or a database function that says for any name or email address whether that person is an administrator.
```

```old
a helper for access policies such as `has_role(user_id, role)`;
```
```new
a helper for access policies that asks by the id of a user, such as `has_role(user_id, role)`, also when the API can call it;
```

**2.51 TAKE** (own) · A secret key that a loader returns is claimed by three rules: this one, UI-AUTH-TOKEN-STORAGE-1 and SUPABASE-KEY-SERVICE-ROLE-CLIENT-1. The new words for loaders and server functions make that more common.

```behind
Removing the field in the browser's code comes too late.
```
```add
The app's own secret key for a service belongs to SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 when it is Supabase's and to UI-AUTH-TOKEN-STORAGE-1 otherwise, alone where that rule is in your list.
```

Rejected:
- **2.52 REJECT** (A) A role is not always confidential: the draft exempts "a role that the app shows on purpose".

## ARCH-NO-TEST-BRANCH-1

**2.53 TAKE CHANGED** (A, C) · The other half of 2.25. A wants an order of owners for a test route that sends mail. With both halves there is one.

```old
A message that a caller can send to anybody through such a route belongs to ARCH-MESSAGE-RECIPIENT-FIXED-1.
```
```new
A route through which a caller can send a text of their own to anybody belongs to ARCH-MESSAGE-RECIPIENT-FIXED-1.
```

**2.54 TAKE** (A, B, C; serious) · The list of correct code holds the bare item `if __name__ == "__main__"`. Nearly every `app.run(debug=True)` stands below that line, so a container that starts `python app.py` is excused, although Flask says "The debugger allows executing arbitrary Python code from the browser." C's text would report every ordinary program that is started by its file, B's doesn't.

```old
`if __name__ == "__main__"`; a feature flag
```
```new
code under `if __name__ == "__main__"` that switches on no debug mode; a feature flag
```

**2.55 TAKE CHANGED** (A, B, C; serious) · Two corrections in one sentence. B: `DEBUG = True` in Django shows "excerpts of your source code, local variables, settings", and local variables hold customers' data. The draft makes that medium. C: "versions" is a fault here and correct in the exemption. A wants high for Werkzeug because of its PIN. The publisher names no such protection as enough, so critical stays.

```old
as the debugger of Werkzeug does, medium when it shows settings, versions or other insides of the app
```
```new
as the debugger of Werkzeug does, high when it shows source code and the values of variables on an error page, as `DEBUG = True` does in Django, medium when it shows settings, versions of libraries or other insides of the app
```

**2.56 TAKE CHANGED** (A, C; serious) · The two other places of the same contradiction.

```old
`/api/debug` that returns settings, versions or request headers,
```
```new
`/api/debug` that returns settings, versions of libraries or request headers,
```

```old
an address that names the running version and pages with the documentation of the API;
```
```new
an address that names only the app's own version or commit and pages with the documentation of the API;
```

**2.57 TAKE CHANGED** (B) · The start command is as common as the line in the code.

```old
`app.run(debug=True)` in the file that the live app is started with,
```
```new
`app.run(debug=True)` in the file that the live app is started with, `flask run --debug` or `next dev` as its start command,
```

**2.58 TAKE CHANGED** (C; serious) · The remediation breaks a live Django app: "When DEBUG = False, Django doesn't work at all without a suitable value for ALLOWED_HOSTS."

```behind
means off when it is missing.
```
```add
In Django, first set `ALLOWED_HOSTS` and a way to serve the static files, because
with `DEBUG` off the app refuses every request without the first and shows no styles without the second.
```

**2.59 TAKE CHANGED** (A) · Keys that are switched off before the app has the new ones stop it.

```old
out keys or passwords, treat them as known: create new ones and switch the old ones off.
```
```new
out keys or passwords, treat them as known: create new ones, let the app use them and then switch the old ones off.
```

**2.60 TAKE CHANGED** (A, B, C) · The title and the label leave out the debug mode, and a report prints both. The text of the option that names the fault still knows only the first two forms (own), so it changes too.

```old
title = "Code that goes live has no branch and no address that is there only for tests"
```
```new
title = "Code that goes live has no debug mode and no branch or address that is there only for tests or for finding faults"
```

```old
label = "Code that goes live holds a branch or an address that is there only for tests or for finding faults"
```
```new
label = "Code that goes live holds a debug mode, or a branch or an address that is there only for tests or for finding faults"
```

```old
and then leaves out or replaces a step that the app relies on.
```
```new
and then leaves out or replaces a step that the app relies on, or it answers an address that was made only for finding faults or runs in a debug mode.
```

Rejected:
- **2.61 REJECT** (A) "Do not exempt production debug mode": the exemption speaks of an address that asks for an administrator, not of a debug mode.
- **2.62 REJECT** (A) A production server alone doesn't switch the debug mode off: the same sentence goes on "and read the mode from a setting".
- **2.63 REJECT** (A) The `why` is too broad for a harmless page: it changes no finding.

Open question: the title wasn't clear enough, see 2.60.

## SUPABASE-RLS-PERMISSIVE-TRUE-1 (table of roles)

**2.64 TAKE CHANGED** (A, B; serious) · "Is private in this sense" ties the table to "critical when visitors can read or change rows that are plainly private", and the same sentence says medium. B's text also names the change. Whoever can write into such a table becomes an administrator, which the library rates critical elsewhere.

```old
A table that says who has which role, such as `user_roles` or `admins`, is private in this sense, and a policy that lets everyone or everyone who signs up read it is medium when it holds only ids and roles. Email addresses or names in it make it as grave as other private rows.
```
```new
A table that says who has which role, such as `user_roles` or `admins`, counts here too. A policy that lets everyone or everyone who signs up change it is critical, because they can make themselves an administrator. One that lets them read it is medium when it holds only ids and roles, and as grave as for other private rows when it holds email addresses or names.
```

Rejected:
- **2.65 REJECT** (A) Rights and a public list of moderators: covered by "a policy for a command on which the role has no right" and by the sentence on public profiles.

## Changes that stay as drafted

- **2.66 REJECT** (A) SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1, "returns no rows": a yes or no is no row of a table, and the pointer fits 2.50 exactly, because `is_admin(p_email)` asks by an email address.
- **2.67 REJECT** (A) SUPABASE-AUTH-EDGE-JWT-1, the contact form: "when the function itself sets who gets a message or what the message says" is the line that ARCH-MESSAGE-RECIPIENT-FIXED-1 draws too.
- Nobody raised a point against the sentences for ARCH-PRIVILEGED-FIELD-WRITE-1, SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 and SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 (server function), the one for TanStack Start in ARCH-RESPONSE-FIELD-PROJECTION-1, the pointer for the debug mode in ARCH-NO-LEAKY-ERROR-DETAILS-1 and A5 ("covered already"). I agree.

# Part 1, by rule

The numbers 1.xx count the points. A rule that isn't named here has no point that anybody raised, or only points that stand under "Rejected" at the end.

## AI-APP-TOOLS-ASK-FIRST-1

**1.01 TAKE CHANGED** (A; serious) · "A record with text or pictures that the user made is no small entry" takes back the exemption it stands in: a to-do item such as "buy milk" is a record with text that the user made. An assistant that deletes one to-do would be reported. The new words are meant for notes and posts.

```old
(a record with text or pictures that the user made is no small entry)
```
```new
(a note, a post or another longer text of the user and a picture are no small entries)
```

## ARCH-SERVER-ENFORCED-RULES-1

**1.02 TAKE CHANGED** (C; A in part) · The directive now covers a paid plan that nobody checks, also without a page. The option for the fault, which the reader gets too, still says "only in the front end".

```old
A plan limit, a deadline, an eligibility rule or an allowed step is checked only in the front end (this is the fault)
```
```new
A plan limit, a deadline, an eligibility rule or an allowed step is checked only in the front end, or the paid plan is checked nowhere (this is the fault)
```

```old
The front end checks a limit or rule and the server or the database accepts the request without checking it.
```
```new
The front end checks a limit or rule and the server or the database accepts the request without checking it, or the code says that a feature belongs to a paid plan and the server doesn't check the plan.
```

(The words "(this is the fault)" belong to the export and not to the label.)

## FIREBASE-RULES-OPEN-1

**1.03 TAKE CHANGED** (B; serious) · A stranger who may create `admins/{their id}` is an administrator after one request. The library calls that critical elsewhere: "critical when anyone who signs up can become an administrator" (ARCH-PRIVILEGED-FIELD-WRITE-1). B changes only the create. The sentence before it then rates a full open write on the same collection as high, below the create, so both change together.

```old
An open write, update or delete is high, and critical when it covers all documents. An open create alone is medium, and high when it covers all documents or a collection that gives rights, such as roles or administrators.
```
```new
An open write, update or delete is high, and critical when it covers all documents or a collection that gives rights, such as roles or administrators, because its writer can become an administrator. An open create alone is medium, high when it covers all documents and critical when it covers a collection that gives rights.
```

In `qualifies`:

```old
and a create only grant as medium, which the review of the code raises to high at the root and on a collection that gives rights.
```
```new
and a create only grant as medium. The review of the code raises a create only grant to high at the root and every grant on the write side to critical on a collection that gives rights.
```

## FIREBASE-RULES-AUTH-ONLY-1

**1.04 OWNER** (own, from 1.03; serious; question 4) · The same collection, open to every account: here the highest possible severity is high, while ARCH-PRIVILEGED-FIELD-WRITE-1 sends exactly this case here and calls the result critical itself. My recommendation is to raise the limit of this rule to critical and to change the sentence.

```old
It is high when anyone with an account can read private data or change what others wrote, and medium otherwise.
```
```new
It is critical when anyone with an account can write to a collection that gives rights, such as roles or administrators, high when they can read private data or change what others wrote, and medium otherwise.
```

## FIREBASE-STORAGE-RULES-OPEN-1

**1.05 TAKE CHANGED** (A, B) · "Also high ... in the whole bucket" stands two sentences behind "critical when it covers the whole bucket". B's text loses the private folder that is open without a login, because no other sentence rates it. One more sentence is enough.

```behind
It is also high when others can read private files or can replace or delete files, in one folder or in the whole bucket, also when that takes an account, because anyone can create one.
```
```add
A write to the whole bucket without a login stays critical.
```

## ARCH-FETCH-THEN-AUTHORIZE-1

**1.06 TAKE** (B, C; serious) · `PATCH /api/payout-accounts/:id` changes somebody else's bank details. Nothing is read and nothing is deleted, so today it is only high.

```old
It is critical when contact, payment or health data can be read or records can be deleted this way, and high otherwise.
```
```new
It is critical when contact, payment or health data can be read or changed or records can be deleted this way, and high otherwise.
```

**1.07 OWNER** (B; question 3) · The caller of this rule always has an account, and it says critical for contact data. The wider hole, all rows open to every account, is high in ARCH-SERVER-AUTHZ-1 ("high when any logged in user can do it"), SUPABASE-RLS-PERMISSIVE-TRUE-1, SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1 ("critical when private data can be read or changed with no login, and high otherwise") and others. With the secret key the same handler is high, without it critical. My recommendation is to keep this sentence and to raise the wider holes in the other rules later, because lowering it would rate a real leak of contact data or a deletion too low. Nothing changes now.

**1.08 REJECT** (B) Critical only for deletions "in bulk or beyond recovery": a deletion in a database is nearly always final, so the words decide nothing.

## SUPABASE-AUTH-USERS-EXPOSED-1

**1.09 TAKE** (A, B, C; serious) · "High or critical" leaves the choice to the reader. C's text makes a view with ids alone critical for visitors and medium at the same time. B's doesn't.

```old
It is high or critical when the view shows an email address, a phone number, metadata, a password hash or a token, and medium when it shows only ids, because then it only tells which accounts exist.
```
```new
It is critical when the view shows a password hash or a token, or when visitors without an account can read email addresses, phone numbers or metadata, high when reading those takes an account, and medium when it shows only ids, because then it only tells which accounts exist.
```

## SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1

**1.10 TAKE CHANGED** (A, B, C; serious) · The same "high or critical". B decides by `enable_signup`, C by the kind of function. C's line fits the rule's own words: added SQL "runs with the caller's rights or, in a SECURITY DEFINER function, with those of its owner". Without SECURITY DEFINER a signed-in user stays inside their own rights, with it they reach every row.

```old
The fault is critical when visitors without an account can reach it, high or critical when any signed-in user can, and medium when only the server can.
```
```new
The fault is critical when visitors without an account can reach it or when any signed-in user can reach it in a SECURITY DEFINER function, high when any signed-in user can reach it in another function, and medium when only the server can.
```

In `qualifies`:

```old
In a review of the code it is critical when visitors without an account can reach the fault, high or critical when any signed-in user can and medium when only the server can.
```
```new
In a review of the code it is critical when visitors without an account can reach the fault or when any signed-in user can reach it in a SECURITY DEFINER function, high when any signed-in user can reach it in another function and medium when only the server can.
```

**1.11 TAKE CHANGED** (A, C) · The new sentence says that visitors can call a function until `public` and `anon` have both lost the right. That holds in older projects. Supabase: "Default privileges differ between projects". The sister rules answer "not determined" after a revoke from `public` alone. Here the fault exists either way and only its severity is open, so the higher one counts and the finding says why.

```behind
PostgreSQL lets every role call a new function, so in an API-exposed schema visitors can call a function until `execute` is revoked from `public` and `anon`, and signed-in users can until it is revoked from `public` and `authenticated`.
```
```add
After a revoke from `public` alone take the higher severity and say that it depends on the project's default rights.
```

## SUPABASE-RLS-ENABLED-1

**1.12 TAKE CHANGED** (B, C; A in part; serious) · Two points in neighbouring sentences. B: a table of administrators that every account can write to is a takeover, and "high at least" lets a reader stop at high. C: `config.toml` has `enable_signup` under `[auth]` and under `[auth.email]`, and the second closes only the way by email (`sources/109.txt`). Both files describe a live project only when they reach it.

```old
and medium when it takes an account and the settings show that people can't sign up by themselves (`enable_signup = false`). A table that decides rights, prices or settings is high at least, also when changing it takes an account.
```
```new
and medium when it takes an account and the live project's settings show that people can't sign up by themselves (`enable_signup = false` under `[auth]`). A table that decides who has which rights, such as roles or administrators, is critical when visitors or anyone who signs up can change it, because they can make themselves an administrator, and high when people can't sign up by themselves. A table that decides prices or settings is high, also when changing it takes an account.
```

## SUPABASE-RLS-PERMISSIVE-TRUE-1

**1.13 TAKE CHANGED** (B, C) · The last case is graver than the one before it and has no severity, so it reads as medium. B's line (money or rights) needs a guess, C's uses the word that the rule uses anyway.

```old
When one policy with `with check (true)` covers all commands, the caller can also insert rows in someone else's name.
```
```new
When one policy with `with check (true)` covers all commands, the caller can also insert rows in someone else's name, which is high when the rows are private and medium otherwise.
```

## SUPABASE-RLS-VIEW-INVOKER-1

**1.14 TAKE CHANGED** (A, B, C; serious) · "High or critical" twice. The line is the one of 1.09, and a token is critical in both. A view on a table of roles through which people can write is a takeover as in 1.12.

```old
That is high or critical when private rows or anything private about other people gets out, such as contact details, a birthday, a salary, a balance or a token, and medium when the view only shows a few other columns too many.
```
```new
That is critical when visitors without an account can read private rows or anything private about other people, such as contact details, a birthday, a salary or a balance, or when the view shows a password hash or a token, high when reading the rest takes an account, and medium when the view only shows a few other columns too many.
```

```old
That is high or critical too.
```
```new
That is critical when visitors without an account can change the rows or when the rows decide who has which rights, and high otherwise.
```

## UI-AUTH-TOKEN-STORAGE-1

**1.15 TAKE CHANGED** (A, B; serious) · The paragraph also names a secret key that a server hands to the browser. For Supabase's key SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 reports the same place ("a server that hands the key out are reported here") as critical, and this rule now says high without an exception. The severity needs a step and the place one owner.

```old
One that a server hands out or that code
writes to localStorage or a cookie is reported here. Breaking this is high severity, because any script that gets into the page can then use the
login or the key elsewhere.
```
```new
One that a server hands out or that code
writes to localStorage or a cookie is reported here, but one of Supabase by
SUPABASE-KEY-SERVICE-ROLE-CLIENT-1 alone where that rule is in your list. Breaking this is high severity, and critical
for a secret key that opens all data or moves money, because any script that gets into the page can then use the
login or the key elsewhere.
```

**1.16 TAKE** (C; serious) · `res.cookie('sid', token, { httpOnly: true })` lacks Secure and SameSite. "Only lacks Secure" doesn't fit it, so this common cookie becomes high, like a token in localStorage.

```old
a cookie that has HttpOnly and only lacks Secure is medium,
```
```new
a cookie that has HttpOnly and lacks Secure is medium, with or without a SameSite value,
```

## SEC-SIGNIN-RETURN-ADDRESS-EXACT-1

**1.17 TAKE CHANGED** (A, B) · For a login server that serves other people's apps an open path is more than low. The standard asks for the exact text ("authorization servers MUST utilize exact string matching") and describes in 4.11.1 how a page of the client that passes visitors on hands the code to a stranger. A's condition ("demonstrably confined to the same trusted receiver") can't be seen in the code. Medium can.

```old
high when another site can match, such as with a beginning that has no slash after the host, and low when only the path is open.
```
```new
high when another site can match, such as with a beginning that has no slash after the host, and medium when only the path is open, because a page of that app that passes visitors on can hand the code to a stranger.
```

## Rejected, one line each

- **1.18 REJECT** (A) AI-APP-MODEL-OUTPUT-CHECKED-1, an ordinary connection isn't proof of full rights: the next sentences answer it, "When the rights of a separate role ... can't be seen, the answer is "not determined"".
- **1.19 REJECT** (A) ARCH-BOUNDARY-VALIDATION-1, "ordinary" is undefined: the sentences directly before it name the high case.
- **1.20 REJECT** (B) ARCH-REQUEST-DATA-ISOLATION-1, two steps for one case: "When the code shows" and "because the shared value picks whose data is loaded" already decide it.
- **1.21 REJECT** (A) ARCH-RESPONSE-FIELD-PROJECTION-1, a note can hold a person's medical history: then "private data of another person" makes it high.
- **1.22 REJECT** (A) ARCH-SERVER-ENFORCED-RULES-1, harm through a shared list, trials and unused plan constants: "harms other users" is high already, and the code has to show that the feature belongs to a paid plan.
- **1.23 REJECT** (A) FIREBASE-RULES-RECURSIVE-WILDCARD-1, overlapping steps: each combination of login, private data and change falls into one step.
- **1.24 REJECT** (A) FIREBASE-STORAGE-RULES-OPEN-1 `qualifies`, "held" could hide a finding: it describes the mechanical check, and the sentence names the review apart from it.
- **1.25 REJECT** (A) JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1, only medium for a name that hasn't leaked yet: a severity that the owner has just set, and the same as in SUPABASE-KEY-SERVICE-ROLE-CLIENT-1.
- **1.26 REJECT** (A) SUPABASE-KEY-SERVICE-ROLE-CLIENT-1, medium for the name alone, and `env` in next.config.js: the first as in 1.25, and the second belongs to the other rule by the text ("the build setting belong to it alone").
- **1.27 REJECT** (A) ARCH-SERVER-AUTHZ-1, misuse inside a limited role: that is ARCH-FETCH-THEN-AUTHORIZE-1 or still high.
- **1.28 REJECT** (A) ARCH-TOKEN-REFRESH-ROTATION-1, a session that lasts long and can be ended: correct by the text, "also when it lives for weeks".
- **1.29 REJECT** (A) SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1, "sensitive" is undefined: anything private is at least high, so nothing is lost.
- **1.30 REJECT** (A) SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1, harmless roles: the fault needs a function that checks nobody, and in doubt the higher severity counts.
- **1.31 REJECT** (A) SUPABASE-FUNC-SEARCH-PATH-1, an SQL session is only a stand-in: nobody can create an object without one, and the rule says "Where they reach the database only through an API, as on Supabase, it isn't reported."
- **1.32 REJECT** (A) SUPABASE-EXPOSURE-MATVIEW-1, counts for each customer can be private: "anything else private about a person or a customer" makes those high.
- **1.33 REJECT** (A) SUPABASE-RLS-PERMISSIVE-TRUE-1, rights on columns and RETURNING: "a policy for a command on which the role has no right" is exempt, and PostgreSQL's page confirms the sentence about reading a column.
- **1.34 REJECT** (A) SUPABASE-STORAGE-KEY-SANITIZATION-1, a shared logo that is meant to be replaced: a fixed name isn't the client's filename, and only that is the fault.
- **1.35 REJECT** (A) UI-AUTH-TOKEN-STORAGE-1, cookies in development and copies of a library's token: both stand in the text already.
