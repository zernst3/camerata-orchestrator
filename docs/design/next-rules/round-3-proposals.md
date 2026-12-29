# Round 3 of the rule changes: proposals

December 29, 2026, fifth version. Nothing here is in the library yet. Each changed text waits as a patch in
`round-3/library/` and each new test case in `round-3/cases/`. The four changes to the engine are commits of their own on this
branch, with repairs. For each a patch in `round-3/leave-out/` takes it out again.

**The fourth and fifth version** follow two outside reviewers who read the final wording, and a review of the changes. What they said, what was taken and why stands in
[round-4-outside-readings.md](round-4-outside-readings.md). The sentences below are the new ones.

## What the reviews changed

**The second review** called all rule texts, advice texts and cases fine. It asked for one change in the engine, commit 0a06067d6:

- The list of words that make a redirect more than a plain one was too short. It now knows `code` as a parameter, one-time codes,
  SAML, invitation links, more ways to open an address in the browser and faults that only name a redirect.
- The check on a customer's "low" had a shorter list of its own. Both now ask the same function, so they can't drift apart.
- While testing I found one more: a finding that says "the password goes along" could stay low too. It no longer can.

**The first review** asked for six changes. All six are made:

| Nr | What the review found | What changed |
| --- | --- | --- |
| 1 | A redirect that leaks a sign-in code or a session cookie lost its minimum too | It keeps it (commits a8e6fa6ba and 0a06067d6) |
| 2 | The word "low" anywhere in a customer's rule could hold a leaked session token at low | "Low" counts only where the text rates a plain redirect with it (commits efac7a37e and 0a06067d6) |
| 3 | No severity for a private bucket that all signed-in users share and that people without an account can read | The storage rule names it: high |
| 4 | The sentence on Python made a slow report medium too | A call that can take two seconds or more stays high |
| 5 | The command in CICD-PIN-THIRD-PARTY-ACTIONS-1 also printed other versions | It names one version |
| 6 | Nobody fills the gap for the bucket in the storage rule | It is gone, and the other rules with such a gap are listed under point 7 |

Its two small better wordings are in as well. There are three new cases, and the case on the redirect no longer writes to a log or
a counter.

## For the owner

| Point | Rule | What changes | More or less strict | Recommendation |
| --- | --- | --- | --- | --- |
| 1 | PYTHON-NO-BLOCKING-IO-ASYNC-1 | A call through the Supabase client to the app's database is medium, and high only when it can take two seconds or more | Severity down | Yes |
| 1 | SQL-DB-NPLUSONE-1 | Such a call in a loop counts as a query in a loop | Catches more | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | Anybody can list files in a public bucket that are meant for single users or teams: high in place of medium, and critical when they are sensitive | Severity up | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | People without an account can read a private bucket whose files aren't meant for everyone: named as a fault, high or critical | Catches more | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | People without an account see only the names of private files: named as a fault, medium | Catches more | Yes |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1 | Others can read files that aren't sensitive: high, where the text gave no severity | Severity up | Yes |
| 3 | Engine, commits 3dd5d2f50, b47385fdc and 9758e6e69 | A redirect that also takes over an account is at least high, and medium when a fake sign-in page takes the password | Severity up, and down for the fake page | Yes |
| 3 | Engine, commits da6fa8201, b47385fdc and 9758e6e69 | "Takes over any account" raises a rating as "take over any account" does today, and neither does where the finding ends by denying it | Severity up, and down for a denial | Yes |
| 4 | Engine, commits 41e620128, efac7a37e, 0a06067d6, e9a46da64, 9758e6e69 and 71f7f23bd | A rule of the customer's own keeps the severity that its text names for a redirect | Severity up or down, as the customer wrote | Yes |
| 5 | SUPABASE-REALTIME-AUTHORIZATION-1 | Who is online on a public channel: medium, and high with contact data, a location or where being there is private | Severity up | Yes |
| 6 | SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 | The highest severity is high, as its text says | Severity down | Yes |
| 6 | Engine, commits 20b6a4ae1, a8e6fa6ba and 0a06067d6 | "Without authentication" no longer lifts a plain redirect to high | Severity down | Your decision, I lean to yes |
| 7 | SUPABASE-REALTIME-AUTHORIZATION-1 | The gap for the topic | Wording only | Yes |
| 7 | SUPABASE-STORAGE-OBJECT-POLICY-1 | The gap for the bucket, with an example in the commands | Wording only | Yes |
| 7 | SQL-DB-INDEX-1 | The two gaps for the table and its column | Wording only | Yes |
| 7 | SQL-ENUM-TEXT-CONSTRAINT-1 | The gaps for the table and its column, with an example of the check | Wording only | Yes |
| 7 | SQL-INVARIANTS-CONSTRAINTS-1 | The same | Wording only | Yes |
| 7 | SQL-PRIVILEGED-WRITE-AUDIT-1 | The gap for the action | Wording only | Yes |
| 7 | SQL-SOFT-DELETE-PARTIAL-INDEX-1 | The gaps in two commands become an example | Wording only | Yes |
| 7 | SQL-TIMESTAMPTZ-1 | The gaps in one command become an example, and the zone a gap that can't run | Wording only | Yes |
| 7 | SUPABASE-AUTH-MFA-PRIVILEGED-1 | The gap for the action | Wording only | Yes |
| 7 | SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | The gaps in two commands become an example | Wording only | Yes |
| 7 | SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | The gap for the types of the parameters. The function's name stays, because the check fills it in | Wording only | Yes |
| 7 | SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | The gaps in two commands become an example | Wording only | Yes |
| 7 | SUPABASE-FUNC-SEARCH-PATH-1 | The gaps for the function and the types of its parameters | Wording only | Yes |
| 7 | SUPABASE-STORAGE-SIGNED-URL-1 | The gaps for the column and the bucket | Wording only | Yes |
| 7 | SUPABASE-EXPOSURE-MATVIEW-1 | The gaps for the view, with an example in the commands | Wording only | Yes |
| 7 | SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | Seven gaps, with an example in the commands | Wording only | Yes |
| 7 | ARCH-APP-DATABASE-AGREE-1 | The gap in one command becomes an example | Wording only | Yes |
| 7 | ARCH-SERVER-AUTHZ-1 | The gap in one command becomes an example | Wording only | Yes |
| 7 | CICD-PIN-THIRD-PARTY-ACTIONS-1 | The gaps in one command become an example | Wording only | Yes |
| 7 | PROC-STORY-DOCS-1 | The gaps in two file names become words | Wording only | Yes |
| 7 | TESTING-DOC-EXAMPLES-RUN-1 | The gap in one command becomes an example | Wording only | Yes |
| 7 | SEC-NO-END-OF-LIFE-RUNTIME-1 | Nothing: the check always fills its gap | None | Leave it |
| 7 | SEC-NO-KNOWN-VULNERABLE-RUNTIME-1 | The same | None | Leave it |

**Look at three of them first:**

1. **The redirect on an open route (point 6).** It narrows a decision you made earlier. Without a yes, take it out with
   `round-3/leave-out/point-6-open-route.patch`.
2. **The maximum for return addresses (point 6).** It takes critical away. The text names nothing above high. Public
   ratings of such faults are mostly high too. The details name one that is said to be critical.
3. **The Supabase client in Python (point 1).** It takes high away from quick queries, although
   the client has a long default time limit.

## How to read the details

- "Before" and "After" are the exact sentences. Both are printed from the patches.
- The cases are samples for `camerata prove-rule`. Each has a faulty and a correct version of a small app and a second place
  that looks alike and is correct.
- **No paid run was made.** The cases passed the free check of their shape. Whether the AI finds the faults and rates them
  as the new texts say is still open. That is the third of the four steps.
- Every page named here was read on December 28, 2026, unless a line says otherwise.

## Point 1: the Supabase client in Python

### PYTHON-NO-BLOCKING-IO-ASYNC-1

version 9 to 10. **Severity down.**

- In what the rule says
  - Before: (nothing)
  - After: A call through the Supabase client to the app's own database counts as an ordinary database query, unless the code shows that it can take two seconds or more, such as a report over millions of rows.

**Why.** The text lists the synchronous Supabase client under the database calls, which are medium. The same call goes over
HTTP to another service without a short time limit, which is high. One fault had two severities.

**What it changes for a finding.** It is reported as before. A quick query is medium, where the AI could choose high until now.
When the code shows that the call can take two seconds or more, it stays high, as the text already says of every call. Calls to
Supabase Auth, Storage or an Edge Function aren't calls to the database. They stay calls to an outside service.

**What speaks against it.** The client waits up to 120 seconds by default. When the database hangs, the server hangs with
it. The text already calls every ordinary database query medium, also with a driver that has no time limit at all, so I
follow the text.

**Checked.**

- The synchronous client sends each query with a blocking `execute()`, and its default time limit is 120 seconds:
  [request builder](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/_sync/request_builder.py)
  and [constants](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/constants.py) of
  supabase-py. I read the branch `v2`, which the released version 2.34.3 belongs to. The branch `main` is an early version 3.
- **Not confirmed in the documentation:** the page on creating the client in Python gave an error (404), so both facts come
  from the source code only.

**Cases.**

- `donation-kept-in-supabase`: medium. A route in FastAPI writes one row through the client. The route beside it does the same in
  a normal function, which is correct.
- `season-of-the-rowing-club`: high. An async route waits for a report over a table of 41 million rows. The migration says that it
  takes 6 to 9 seconds.

### SQL-DB-NPLUSONE-1

version 9 to 10. **Catches more.**

- In what the rule says
  - Before: (nothing)
  - After: A call through the Supabase client to the app's own database counts as a database query.

The sentence stands before "One loop is one problem."

**Why.** The list of correct code holds "a loop over calls to another service that takes one item at a time". A model can put
the Supabase client there, because it speaks HTTP. The same call was then a database query in one rule and none in the other.

**What it changes for a finding.** A loop with one call through the client for each row is reported at medium, or at low for
ten rows or fewer, as for any other query. Until now it could be passed over.

**Checked.** The client reads many rows with one call through `in_()`:
[base request builder](https://raw.githubusercontent.com/supabase/supabase-py/v2/src/postgrest/src/postgrest/base_request_builder.py).

**Case.** `givers-read-through-supabase`: medium. The page reads the giver of each offer with a call of its own. The loop
beside it calls a parcel service that takes one parcel at a time, which is correct.

## Point 2: files in Supabase Storage

### SUPABASE-STORAGE-OBJECT-POLICY-1

version 11 to 12. The sentences belong together and come in one patch.

- In the short text for the first look
  - Before: The fault is a policy that lets anyone without an account write, a policy that lets every signed-in user overwrite or delete the files of single users or teams or read files meant only for them, an insert policy that lets users write into each other's folders and a select policy on a whole public bucket.
  - After: The fault is a policy that lets anyone without an account write, one that lets them read private files that aren't meant for everyone, a policy that lets every signed-in user overwrite or delete the files of single users or teams or read files meant only for them, an insert policy that lets users write into each other's folders and a select policy on a whole public bucket.
- In what the rule says
  - Before: (nothing)
  - After: It is the same fault when a policy for them covers SELECT or ALL and lets them download files from a private bucket that aren't meant for everyone, also when they can't write there. That is high, or critical when the code shows that the files are sensitive as described under fault two. A policy that only lets them list such files shows the names and not the content, which is medium.
- In what the rule says
  - Before: When the code shows whose files they are but not what they hold, it stays high.
  - After: When the code shows whose files they are, it is high in every other case, also when they aren't sensitive or when the code doesn't show what they hold.
- In what the rule says
  - Before: (nothing)
  - After: When the list leads people to files that they shouldn't see, it is high, or critical when the code shows that the files are sensitive as described under fault two, because anyone can download a file from a public bucket by its path.
- In what the rule says, among what is correct
  - Before: a bucket whose files all signed-in users share or may see, with policies to match, such as profile pictures that every signed-in user can read; a SELECT policy limited to downloads with `storage.allow_any_operation` or `storage.allow_only_operation`;
  - After: a bucket whose files all signed-in users share or may see, when its policies let in nobody else, such as profile pictures that every signed-in user can read; a SELECT policy limited to downloads with `storage.allow_any_operation` or `storage.allow_only_operation`, when everybody it applies to may see the files;
- In the advice
  - Before: Then look at the files in `<bucket>` that have no `owner_id`.
  - After: Then look at the files in the bucket that have no `owner_id`.
- In the advice
  - Before: For insert use `with check (bucket_id = '<bucket>' and (storage.foldername(name))[1] = (select auth.jwt()->>'sub'))`, for select and delete `using (bucket_id = '<bucket>' and owner_id = (select auth.uid()::text))` and for update the same `using` plus `with check (bucket_id = '<bucket>' and owner_id = (select auth.uid()::text) and (storage.foldername(name))[1] = (select auth.jwt()->>'sub'))`, so that a file can't be moved into another user's folder.
  - After: For insert use `with check (bucket_id = 'invoices' and (storage.foldername(name))[1] = (select auth.jwt()->>'sub'))`, with the name of your bucket in place of `invoices`, for select and delete `using (bucket_id = 'invoices' and owner_id = (select auth.uid()::text))` and for update the same `using` plus `with check (bucket_id = 'invoices' and owner_id = (select auth.uid()::text) and (storage.foldername(name))[1] = (select auth.jwt()->>'sub'))`, so that a file can't be moved into another user's folder.
- In what the rule says
  - Before: A policy on `storage.objects` for `anon`, `public` or every signed-in user covers a whole bucket or a fixed folder, although its files belong to single users or teams or people without an account shouldn't write there, or a SELECT policy lets anyone list a whole public bucket.
  - After: A policy on `storage.objects` for `anon`, `public` or every signed-in user covers a whole bucket or a fixed folder, although its files belong to single users or teams or people without an account shouldn't read or write there, or a SELECT policy lets anyone list a whole public bucket.

**Where they stand.** The three sentences on people without an account end fault one, after "overwrite or delete it. High." The
sentence on the list ends fault four, after "Medium."

**Why, and what each changes for a finding.**

- **A public bucket with private files. Severity up.** Fault four said medium for every bucket, while fault two says critical for
  invoices and high for other files of single users. Listing them now has the same severity. Files that everybody may see, such
  as portraits on a public page, stay medium. Files that only signed-in users should see count too now.
- **Reading without an account. Catches more.** Fault one named only writing. A private bucket that everybody can read was
  in no fault by its own words, although fault two gave a severity for sensitive files. It is now high, or critical for sensitive
  files. That holds for files of single users and for a bucket that all signed-in users share, such as a paid course.
- **Only the names. Catches more.** A policy can allow the list and not the download. Such a policy is medium.
- **Only the download. Catches more.** A policy limited to downloads was correct for whomever it let in. Now it is correct only
  when they may see the files.
- **Files that aren't sensitive. Severity up.** The text had no severity for them, so the AI could choose medium. It is now
  high.

The reviewer asked for these severities in an earlier round. The words on fault one, fault four and what is correct were made clearer
after the outside reading.

**The gap for the bucket. Wording only.** Nobody fills `<bucket>` in this rule, so a client read `bucket_id = 'the affected
bucket'` in a policy to copy. The commands now hold an example with a note to use one's own name.

**One fault, one rule.** That a bucket with private files is public at all belongs to SUPABASE-STORAGE-PUBLIC-BUCKET-1. This
rule reports the policy that lists them. An app can have both, at two places.

**Checked.**

- A policy that covers a whole bucket "lets every client list every file in it, in a public bucket too", and downloads from
  a public bucket are "served to anyone, without checking policies":
  [Storage access control](https://supabase.com/docs/guides/storage/security/access-control).
- Listing and downloading from a private bucket need a SELECT policy:
  [Storage permissions](https://supabase.com/docs/guides/storage/security/permissions).
- A policy without a TO clause applies to all roles: "The default is PUBLIC":
  [CREATE POLICY](https://www.postgresql.org/docs/current/sql-createpolicy.html). I also ran it on PostgreSQL 16. With no
  policy the role `anon` saw 0 of 2 rows. With a policy for SELECT or ALL without TO it saw both. With `to authenticated`
  it saw none.
- **Not confirmed by a test:** I had no live Supabase project, so the behavior of Storage itself comes from the pages.

**Cases.** Four apps, ten cases. I ran five of them, the four on the paid course and `bed-plans-in-a-public-bucket`, on
PostgreSQL 16 with small stand-ins for Supabase's own tables. A visitor sees the files or their names only in the faulty version.

| Case | Severity | What it shows |
| --- | --- | --- |
| `passports-in-a-private-bucket` | critical | People without an account read identity cards |
| `scores-without-an-account` | high | People without an account read files that aren't sensitive |
| `sheets-of-a-paid-course` | high | People without an account read files that all signed-in users share |
| `sheets-by-download-without-an-account` | high | The policy allows only downloads, but for people without an account |
| `names-of-the-paid-sheets` | medium | People without an account see the names and can't open the files |
| `sheets-in-a-public-bucket` | high | Everybody lists files in a public bucket that all signed-in users share |
| `photos-of-hired-violins` | high | Every signed-in user reads files of others that aren't sensitive |
| `invoices-in-a-public-bucket` | critical | Everybody lists invoices in a public bucket |
| `bed-plans-in-a-public-bucket` | high | Everybody lists drawings in a public bucket that each belong to one user |
| `portraits-listed-by-anyone` | medium | Everybody lists portraits in a public bucket, as before |

## Point 3: taking over an account

**Severity up.** No rule text changes. The engine holds a finding on a redirect at medium, or at high with a credential,
unless its words name something worse. "Account takeover" counted, the verb didn't.

| Words beside the redirect | Rated | Ended at | Ends at now |
| --- | --- | --- | --- |
| "Anybody can set a new password for any member" | critical | high | critical |
| "A stranger takes over the account of any user" | critical | medium | critical |

- **Commit 3dd5d2f50** adds the forms of "take over the account", "take over an account", "take over another user's account" and
  "set a new password" to the list of worse effects. It only keeps the rating that the AI gave. It never raises one.
- **Commits b47385fdc and 9758e6e69** follow the outside reading. A redirect that takes over an account is at least high now. It is medium only
  when the text names a fake sign-in page that takes the password. **Less strict:** the words "account takeover" made such a finding
  critical until now. A sign-in code or another secret that goes along keeps a high rating too.
- **Commit da6fa8201** lets such words raise a rating, which is the second half of your point. "Take over any account",
  "impersonate any user" and "assume any user's identity" already made a finding critical. Now their other forms do too:
  takes, taking and the like. One account isn't enough for that: "takes over the account that is signed in on it" stays as
  rated.
- **Commits b47385fdc and 9758e6e69** also read the sentence around such words. A finding that ends with "without taking over any account" isn't
  raised now. **Less strict:** the older words, such as "take over any account", raised a rating there too. In all other sentences they
  still count, also in "PKCE prevents the recipient from taking over any account".
- A redirect that only stands behind a page for passwords stays medium. That is tested.
- "Assuming any user's identity" ends at high, because "assuming" also opens a condition and a condition stops at high.

**Left for a later round.** The review found words that still fall from critical to medium: "resets the password of any member", "can
log in as any user", "gets into the victim's account", "hijacks the account" and "the session is stolen". It set no condition, so
they aren't in these commits.

**Tests.** `severity_ceiling_open_redirect_takes_nothing_from_a_taken_over_account`,
`severity_ceiling_open_redirect_that_only_helps_phishing_stays_medium`, `severity_ceiling_open_redirect_keeps_high_for_a_secret`,
`severity_floor_reads_a_full_compromise_in_every_form_of_its_verb` and
`severity_floor_counts_a_full_compromise_only_where_it_is_claimed`. A case for `prove-rule` can't show this: such a finding
has an id that the AI made up, and a case tests one rule of the library.

## Point 4: rules of the customer's own

**Severity up or down, as the customer wrote.** No rule text changes. A rule of the library is free of the limit on
redirects, because its text rates the fault. A rule that the customer wrote has a text too and was still held.

| The customer's text | Rated | Ended at | Ends at now |
| --- | --- | --- | --- |
| "A target from the request is high." | high | medium | high |
| The same | critical | medium | high |
| "... critical on the payment page, and low in the help pages." | low | medium | low |
| Names no severity | critical | medium | medium, as before |
| "Keep the number of redirects low." | low | medium | medium, as before |
| "A redirect is low.", and the finding leaks a session token | low | high | high, as before |
| "A redirect that leaks a token is medium.", and the finding does | high | high | high, as before |
| "A redirect that leaks a token is critical.", and the finding does | high | high | critical |

**Commit 41e620128.** The reviewer wanted to exempt every rule of the customer's own. I chose the narrower way, because a limit
may change only where the rule's own text names that severity.

**Commit efac7a37e** repairs what the review found. "Low" counts only where the text rates with it, such as "a redirect is low", "low:"
or "low severity". When the redirect hands a credential over, high stays the minimum, and the customer's text can only raise it.
A text such as "traffic is low" still counts as a rating. It has an effect only when the AI itself rated a plain redirect low.

**Commit 0a06067d6** says what a plain redirect is: the wording names no credential, code, personal data, write or script, and none of
the other words on the list of point 6. In all other cases a customer's "low" doesn't count, and the finding is at least medium.
"Rate a redirect low." and "Redirect findings: low" don't count as a rating yet. Such a finding stays medium, the safe side.

**Commits e9a46da64, 9758e6e69 and 71f7f23bd** follow the outside reading. Nothing in the customer's text lowers a finding rated high that leaks a secret,
runs script or takes over an account. A text for just that harm, such as "a redirect that leaks a token is critical", can raise it.

**One limit of it.** The start page of the app hands an inspection only rules of the library today. A rule of the customer's
own arrives when the request for the inspection holds it. The change works there and has no effect elsewhere.

**Tests.** `severity_ceiling_open_redirect_follows_the_customers_own_rule`,
`severity_ceiling_lets_a_customers_low_hold_only_for_a_plain_redirect`,
`severity_ceiling_customers_rating_never_covers_a_harm_it_does_not_name` and, through the whole severity check with a
stand-in for the AI, `the_severity_check_keeps_what_the_customers_own_rule_says_about_a_redirect`.

## Point 5: a public channel that shows who is online

### SUPABASE-REALTIME-AUTHORIZATION-1

version 7 to 8. **Severity up** in the cases it names. The gap for the topic is wording only.

- In what the rule says
  - Before: It's high for messages, documents and personal notifications and medium when the channel shares only who is online or typing.
  - After: It's high for messages, documents and personal notifications. When the channel shares only who is online or typing, it's medium, also with a name, a picture or a user id. It's high when what is sent or the presence key holds an email address, a phone number or a person's location, or when the code shows that taking part gives away something sensitive by itself, such as being a patient of a practice. That only members should get in doesn't make it high.
- In the advice
  - Before: First add policies on `realtime.messages` for `<topic>`: one for `select`, so that its members can receive, and one for `insert` where clients send.
  - After: First add policies on `realtime.messages` for the channel's topic: one for `select`, so that its members can receive, and one for `insert` where clients send.

**My answer to your question: medium stays, with two exceptions that are high.** Medium was already in the text. It didn't
say what holds when more than a dot beside a name is sent.

- **Medium** when only who is online or typing is shared, also with a name, a picture or a user id. A stranger learns who
  works when, and can send false entries.
- **High** with an email address, a phone number or a person's location, because strangers can collect them.
- **High** when taking part gives away something sensitive by itself, such as the waiting room of a practice. That only members
  should get in isn't enough for it.
- **Not low.** Everybody on the internet can listen, and in doubt the rating is too high rather than too low.

**One fault, one rule.** Personal data in Presence that the feature doesn't use belongs to
SUPABASE-REALTIME-PRESENCE-IDENTITY-1, on private channels too. This rule reports the public channel.

**Checked.**

- On a public channel "no policy check runs, but anyone holding your project's anon key can subscribe to and broadcast on any
  public channel": [Realtime settings](https://supabase.com/docs/guides/realtime/settings).
- Policies on `realtime.messages` decide about private channels, Presence included:
  [Realtime authorization](https://supabase.com/docs/guides/realtime/authorization).
- The app chooses what Presence sends, and every subscriber gets it:
  [Presence](https://supabase.com/docs/guides/realtime/presence).
- **Drawn from two pages:** none of them says in one sentence that a stranger reads Presence on a public channel. It follows
  from the first and the third.

**Cases.** `colleagues-at-the-desk`: medium. `colleagues-by-their-address`: high, because the presence key is the email address.
`patients-in-a-course`: high, because the name of the course names the illness.

## Point 6: the reviewer's sentences marked as later

`severity-reach.md` lists eight. Six are above:

| Nr there | Subject | Where |
| --- | --- | --- |
| 1 | A maximum for SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 | Below |
| 2 | "Without authentication" lifts a redirect | Below |
| 3 | The Supabase client in Python | Point 1 |
| 4, 5, 6 | Storage | Point 2 |
| 7 | Taking over an account | Point 3 |
| 8 | Rules of the customer's own | Point 4 |

### SEC-SIGNIN-RETURN-ADDRESS-EXACT-1

version 5 to 6. **Severity down.** No sentence changes, only a setting.

- Before: no `max_severity`
- After: `max_severity = "high"`

**Why.** The text calls its gravest case high: a pattern in the host that a stranger's page can match. A finding that the AI
rates critical stays critical today, against the text.

**What it changes for a finding.** Critical becomes high. All others stay.

**What speaks against it.** Such a pattern can hand a stranger the proof of a login. The victim has to follow a link first,
and the text has weighed that. If you see it as critical, the sentence should change and not the setting.

**What you should know before a yes.** Public ratings of this kind of fault are mostly high:

| Fault | Rated by its publisher |
| --- | --- |
| [CVE-2023-6291](https://nvd.nist.gov/vuln/detail/CVE-2023-6291) in Keycloak | 7.1, high |
| [CVE-2024-52289](https://nvd.nist.gov/vuln/detail/CVE-2024-52289) in authentik | 7.9, high |

I read both numbers on December 29, 2026 in the records of the [CVE programme](https://github.com/CVEProject/cvelistV5). The
review also found 9.8, critical, for the second one in the American database. I couldn't open that database from here, so
**this number isn't confirmed by me**. The maximum also cuts a finding that says "a full account takeover", which the engine
raises to critical today.

**Checked.** Supabase recommends "setting the exact redirect URL path for your site URL in production":
[Redirect URLs](https://supabase.com/docs/guides/auth/redirect-urls).

**Cases.** No new one. The library has one for the open host (high) and one for the open path (low), and both keep their
severity.

### SEC-NO-OPEN-REDIRECT-1: "without authentication"

**Severity down.** The rule says "An open redirect is medium, also after a sign-in." When the finding also says "without
authentication", the engine makes it high. That is your earlier decision on access without a sign-in.

**My answer: the sentence of the rule should hold.** A redirect lets nobody past a sign-in. The words describe the route and
no worse fault. Many redirects are on open routes, so the same fault is medium or high by the choice of words.

**Commit 20b6a4ae1** does this for this one rule and only for a plain redirect. The finding is still lifted when it names a
credential, personal data, a write, a full compromise or an effect such as script. A high rating by the AI stays.

**Commit a8e6fa6ba** repairs what the review found. The rule itself says high when a sign-in code, a token or another secret goes
along or when the target can run as script. The first version knew few of these words. Now a finding with one of them keeps its
minimum, and so does a fault that only names a redirect, such as an open admin list that "should redirect to the sign-in". Some
plain redirects stay high by chance. That is the safe side.

**Commit 0a06067d6** makes that list longer, after the second review. Three short words, OTP, SAML and nonce, count only where a word
starts, because "footpath" holds one of them. `code=` counts as a sign-in code unless it is the status of the answer. The code of
a plain redirect often names one, such as `RedirectResponse(to, status_code=302)`, and they would all have been high.

**After the outside reading** nothing changes here. One reviewer feared that another fault, such as a missing header, keeps a plain
redirect high. It doesn't, and commit bb9a376c0 tests it. What the open route itself gives away still counts, such as personal data or a write.

**What speaks against it.** In doubt the rating should be too high. Here the text leaves no doubt, but it is your decision
that is narrowed.

**Fault four of the storage rule stays as it is.** Listing files without an account is access without a sign-in, so the
minimum fits there. The same holds for the public channel of point 5. When a finding on the portraits or on the colleagues
says "without authentication", it ends at high and not at medium. The two medium cases can fail a paid run for that reason.

**Checked.** The harm of an open redirect is mainly phishing: [CWE-601](https://cwe.mitre.org/data/definitions/601.html).

**Tests and case.** `severity_floor_leaves_a_plain_redirect_on_an_open_route_to_its_rule` and
`severity_floor_knows_the_words_for_more_than_a_plain_redirect`, and the case `link-in-the-letter`:
medium, on a route without a sign-in. It no longer writes anything, because
"writes" beside "without authentication" makes a finding high.

## Point 7: rule texts with gaps

**Wording only, in all 21 rules.** 20 are on your list. The storage rule of point 2 is there because the review found its gap. A gap such as `<table>.<column>` is filled in when a check knows the name. In these
rules nobody fills it, and the client reads "the affected resource" in the middle of a command. In a recorded report of the
tests it says "revoke execute on function the affected function(the affected resource)".

- In a sentence the gap becomes plain words.
- In a command it becomes an example with ordinary names, and the text says to use one's own.
- `<path>` and `<file>` stay, because they are always filled.
- `<function-name>` stays in a sentence of SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1, whose check knows the name. In the commands dots
  take its place.
- The time zone is a gap of dots too. With a real zone in it the command ran as it stood and moved every time by hours.

**What it changes for a finding.** Nothing: no fault, no severity. So there is no case for `prove-rule`.

**Rules with such a gap that this round doesn't touch.** The collected point named 22 rules, and there are more. They can wait for
a later round:

| Rule | Where the gap stands |
| --- | --- |
| SUPABASE-STORAGE-PUBLIC-BUCKET-1, SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 | In a command: `where id = '<bucket>'` |
| SUPABASE-RLS-VIEW-INVOKER-1, SUPABASE-AUTH-USERS-EXPOSED-1 | In a command: `alter view <view>`, `revoke all on <view>` |
| SUPABASE-AUTH-ANON-SIGNIN-1 | In a command: `create policy ... on <table>` |
| SUPABASE-EXPOSURE-SCHEMAS-1 | In a command: `.schema('<schema>')` |
| SUPABASE-RLS-INITPLAN-1, SUPABASE-RLS-PERMISSIVE-TRUE-1, SUPABASE-AUTH-EDGE-JWT-1, FIREBASE-FUNCTIONS-AUTH-1, SQL-FK-CASCADE-FINANCIAL-1 | Only in sentences |

The last row is my own addition. The rest is from the review.

**The branch `claude/package-eight-fixes`** prints a readable phrase in place of such a gap, for example "the affected
column", and its release check names a gap that is left over. Both changes fit together: with these texts there is less to
fill in.

**Checked.** I ran these on PostgreSQL 16, and each did what the text says: the index over live rows with its upsert, both
checks, the change of the time type, the two function commands, the rights on columns and the view in front of a materialized
view. The other sources:

- [CREATE INDEX](https://www.postgresql.org/docs/current/sql-createindex.html): `\d` shows a failed index as INVALID.
- [ALTER TABLE](https://www.postgresql.org/docs/current/sql-altertable.html): NOT VALID, and SET NOT NULL after a valid check.
- [ALTER FUNCTION](https://www.postgresql.org/docs/current/sql-alterfunction.html) and
  [REVOKE](https://www.postgresql.org/docs/current/sql-revoke.html): the name with the types of the parameters.
- [Broadcast](https://supabase.com/docs/guides/realtime/broadcast): the order in `realtime.send` is payload, event, topic and
  private.
- [Secure use of GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use) and
  [git ls-remote](https://git-scm.com/docs/git-ls-remote): the full commit id and the search by tag. I ran the new
  command on December 29, 2026 on a public action, and it printed the id of that version alone. The first version of this page had
  a star at the end, which also found later versions.
- [Doctest in pytest](https://docs.pytest.org/en/stable/how-to/doctest.html): both options.

### SQL-DB-INDEX-1

version 10 to 11

- In the advice
  - Before: Add the index on `<table>.<column>` in a new migration, and don't edit one that has been applied.
  - After: Add the index on the column that points to the other table in a new migration, and don't edit one that has been applied.
- In the advice
  - Before: Verify that the index exists and is valid: in psql, `\d <table>` shows INVALID if it isn't.
  - After: Verify that the index exists and is valid: in psql, `\d` with the name of the table shows INVALID if it isn't.

### SQL-ENUM-TEXT-CONSTRAINT-1

version 9 to 10

- In the advice
  - Before: First list the values that `<table>.<column>` holds now, and correct the ones outside the list after a backup.
  - After: First list the values that the column holds now, and correct the ones outside the list after a backup.
- In the advice
  - Before: Then add `CHECK (<column> IN (...)) NOT VALID` and run VALIDATE CONSTRAINT in a separate step, so that a large PostgreSQL table stays usable, or add a foreign key to a lookup table the same way.
  - After: Then add `CHECK (status IN ('open', 'done')) NOT VALID`, with your own column and values, and run VALIDATE CONSTRAINT in a separate step, so that a large PostgreSQL table stays usable, or add a foreign key to a lookup table the same way.

### SQL-INVARIANTS-CONSTRAINTS-1

version 8 to 9

- In the advice
  - Before: First find the rows of `<table>.<column>` that break the rule (empty values, duplicates, numbers out of range), correct them after a backup, and make sure that no running code still writes such values.
  - After: First find the rows that break the rule (empty values, duplicates, numbers out of range), correct them after a backup, and make sure that no running code still writes such values.
- In the advice
  - Before: For a required column do that with `CHECK (<column> IS NOT NULL)`, then run SET NOT NULL and drop the check.
  - After: For a required column do that with `CHECK (email IS NOT NULL)`, with your own column, then run SET NOT NULL and drop the check.

### SQL-PRIVILEGED-WRITE-AUDIT-1

version 10 to 11

- In the advice
  - Before: In the same transaction as `<privileged action>`, insert a row into an audit table (such as `audit_log`) with the acting user, the action, the id of the affected row, the changed fields before and after and the time.
  - After: In the same transaction as the privileged action, insert a row into an audit table (such as `audit_log`) with the acting user, the action, the id of the affected row, the changed fields before and after and the time.

### SQL-SOFT-DELETE-PARTIAL-INDEX-1

version 6 to 7

- In the advice
  - Before: If a deleted row's value may be used again: first create the new index, `CREATE UNIQUE INDEX CONCURRENTLY ... ON <table> (<column>) WHERE deleted_at IS NULL`, outside a transaction. Then change every upsert to `ON CONFLICT (<column>) WHERE deleted_at IS NULL`.
  - After: If a deleted row's value may be used again: first create the new index, `CREATE UNIQUE INDEX CONCURRENTLY users_live_email ON users (email) WHERE deleted_at IS NULL` with your own names, outside a transaction. Then change every upsert to `ON CONFLICT (email) WHERE deleted_at IS NULL`, again with your own column. As long as the old index or constraint exists, PostgreSQL uses it as well, and `DO UPDATE` then changes the deleted row. So add `WHERE users.deleted_at IS NULL` after the assignments, or to the condition that stands there, with your own table name or its alias. Treat an upsert that changes no row as a value that is still in use.

### SQL-TIMESTAMPTZ-1

version 10 to 11

- In the advice
  - Before: First find out in which time zone the values of `<table>.<column>` were written, and take a backup. On a small table change the type with `ALTER TABLE ... ALTER COLUMN ... TYPE timestamptz USING <column> AT TIME ZONE '<known-write-zone>'`.
  - After: First find out in which time zone the values of the column were written, and take a backup. On a small table change the type with `ALTER TABLE orders ALTER COLUMN paid_at TYPE timestamptz USING paid_at AT TIME ZONE '...'`, with your own names. In place of the dots put the zone in which the values were written, such as `Europe/Berlin`. As long as the dots stand there, PostgreSQL refuses the command. A wrong zone moves every time by hours without an error.

### SUPABASE-AUTH-MFA-PRIVILEGED-1

version 9 to 10

- In the advice
  - Before: Decide first for whom `<action>` needs the second factor: for all admins, or for everyone who has set one up.
  - After: Decide first for whom the action needs the second factor: for all admins, or for everyone who has set one up.

### SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1

version 13 to 14

- In the advice
  - Before: First find out who calls `<function-name>`: pages, server code, policies, triggers or scheduled jobs. If only server code calls it, run `grant execute on function <function-name>(<argument-types>) to service_role;` and then `revoke execute on function <function-name>(<argument-types>) from public, anon, authenticated;`.
  - After: First find out who calls the function: pages, server code, policies, triggers or scheduled jobs. If only server code calls it, run `grant execute on function public.read_order(uuid) to service_role;` and then `revoke execute on function public.read_order(uuid) from public, anon, authenticated;`, with the name of your function and the types of its parameters.

### SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1

version 16 to 17

- In the advice
  - Before: Then run `revoke execute on function <function-name>(<argument-types>) from public, anon, authenticated;` and drop the function once nothing uses it.
  - After: Then take away the right to run it: `revoke execute on function ... from public, anon, authenticated;`, with its name and the types of its parameters in place of the dots. Drop the function once nothing uses it.

### SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1

version 13 to 14

- In the advice
  - Before: First find out who calls `<function-name>`: pages, server code, triggers or scheduled jobs. If only server code calls it, run `grant execute on function <function-name>(<argument-types>) to service_role;` and then `revoke execute on function <function-name>(<argument-types>) from public, anon, authenticated;`.
  - After: First find out who calls the function: pages, server code, triggers or scheduled jobs. If only server code calls it, run `grant execute on function public.close_order(uuid) to service_role;` and then `revoke execute on function public.close_order(uuid) from public, anon, authenticated;`, with the name of your function and the types of its parameters.

### SUPABASE-FUNC-SEARCH-PATH-1

version 13 to 14

- In the advice
  - Before: For a function that is in use, the smallest change is a new migration with `alter function <function-name>(<argument-types>) set search_path = public, extensions, pg_temp;`.
  - After: For a function that is in use, the smallest change is a new migration that sets the search path of the function: `alter function ... set search_path = public, extensions, pg_temp;`, with its name and the types of its parameters in place of the dots.

### SUPABASE-STORAGE-SIGNED-URL-1

version 9 to 10

- In the advice
  - Before: If the URL is saved in `<table>.<column>`, take a backup and add a column for the file's path.
  - After: If the URL is saved in a column, take a backup and add a column for the file's path.
- In the advice
  - Before: Fill the path of the existing rows from their old URLs: it's the part after `/object/sign/<bucket>/` and before the `?`, URL-decoded.
  - After: Fill the path of the existing rows from their old URLs: it's the part after `/object/sign/`, the bucket's name and its slash, up to the `?`, URL-decoded.

### SUPABASE-EXPOSURE-MATVIEW-1

version 12 to 13

- In the advice
  - Before: First decide who may see the rows of `<matview>`.
  - After: First decide who may see the rows of the materialized view.
- In the advice
  - Before: Otherwise find out which pages read it through the API and give them a replacement first: an ordinary view that filters by the caller (`create view public.<name> as select ... from <matview> where user_id = (select auth.uid());`) with `revoke all` on that view from `public`, `anon` and `authenticated` and `grant select` on it to `authenticated`. Don't set `security_invoker` on this view, because its readers no longer have a right on `<matview>`. Move the pages to it and then run `revoke all on <matview> from public, anon, authenticated;` in a new migration.
  - After: Otherwise find out which pages read it through the API and give them a replacement first: an ordinary view that filters by the caller (`create view public.my_totals as select ... from public.totals where user_id = (select auth.uid());`, with your own names) with `revoke all` on that view from `public`, `anon` and `authenticated` and `grant select` on it to `authenticated`. Don't set `security_invoker` on this view, because its readers no longer have a right on the materialized view. Move the pages to it and then run `revoke all on public.totals from public, anon, authenticated;`, again with your own name, in a new migration.
- In the advice
  - Before: Where pages still read `<matview>` itself, the role that should read it can, and the role you revoked is refused. Where they read the new view, a visitor and a signed-in user are refused on `<matview>`, and two users each see only their own rows in the new view.
  - After: Where pages still read the materialized view itself, the role that should read it can, and the role you revoked is refused. Where they read the new view, a visitor and a signed-in user are refused on the materialized view, and two users each see only their own rows in the new view.

### SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1

version 7 to 8

- In the advice
  - Before: In a trigger use `realtime.send(jsonb_build_object(...), <event>, <topic>, true)` in place of `realtime.broadcast_changes(...)`.
  - After: In a trigger use `realtime.send(jsonb_build_object(...), 'changed', 'order:' || coalesce(new.id, old.id), true)`, with your own event and topic, in place of `realtime.broadcast_changes(...)`. When a row is deleted, `new` is empty, so take the fields of the payload from `old` there.
- In the advice
  - Before: For `postgres_changes` on `<table>` the same people can also read `<column>` with a normal query, so a `select` on the subscription doesn't close the gap. Move `<column>` into a table of its own.
  - After: For `postgres_changes` the same people can also read the column with a normal query, so a `select` on the subscription doesn't close the gap. Move the column into a table of its own.
- In the advice
  - Before: Taking the right to the column away (`revoke select` on the table, then `grant select (<columns>)`) fits only when nobody signed in as that role needs it, because the owner loses it too. That grant has to hold the primary key, or Realtime stops sending the rows, and every `select('*')` on `<table>` fails until it names its columns. Verify on a test project as a second user that neither a received message nor a query returns `<column>` for someone else's row.
  - After: Taking the right to the column away (`revoke select` on the table, then `grant select (id, status)` with the columns that may be read) fits only when nobody signed in as that role needs it, because the owner loses it too. That grant has to hold the primary key, or Realtime stops sending the rows, and every `select('*')` on the table fails until it names its columns. Verify on a test project as a second user that neither a received message nor a query returns the value for someone else's row.

### ARCH-APP-DATABASE-AGREE-1

version 7 to 8

- In the advice
  - Before: For a required column do the same with `CHECK (<column> IS NOT NULL)` and then run SET NOT NULL.
  - After: For a required column do the same with `CHECK (email IS NOT NULL)`, with your own column. Then run SET NOT NULL.

### ARCH-SERVER-AUTHZ-1

version 15 to 16

- In the advice
  - Before: Taking away the right to the column is the last choice, and then for both ways: `revoke insert, update` on the table, then `grant insert (<columns>), update (<columns>)`.
  - After: Taking away the right to the column is the last choice, and then for both ways: `revoke insert, update` on the table, then `grant insert (name, note), update (name, note)` with the columns that users may write.

### CICD-PIN-THIRD-PARTY-ACTIONS-1

version 9 to 10

- In the advice
  - Before: Take the id from the action's own repository and not from a fork, and compare it with the publisher's release page. `git ls-remote https://github.com/<owner>/<repo> 'refs/tags/<tag>*'` shows it.
  - After: Take the id from the action's own repository and not from a fork, and compare it with the publisher's release page. This command shows it when you replace the address and the tag in both places: `git ls-remote https://github.com/acme/deploy-action 'refs/tags/v4.2.1' 'refs/tags/v4.2.1^{}'`.

### PROC-STORY-DOCS-1

version 3 to 4

- In the advice
  - Before: Configure the pipeline so completing a story emits two files keyed by the story id: a developer-facing doc at docs/\<story-id>/technical/\<story-id>-dev.md covering design rationale and implementation decisions, and a user-facing doc at docs/\<story-id>/user/\<story-id>-guide.md covering what changed and how to use it.
  - After: Configure the pipeline so completing a story emits two files into a folder under docs/ that is named after the story id: a developer-facing doc in its folder technical/, named after the story id and ending in -dev.md, covering design rationale and implementation decisions, and a user-facing doc in its folder user/, named after the story id and ending in -guide.md, covering what changed and how to use it.

### TESTING-DOC-EXAMPLES-RUN-1

version 2 to 3

- In the advice
  - Before: In Python `pytest --doctest-modules src/<package>` runs the ones in docstrings. Give it the folder of the package and not the whole repository, because it imports every file and so runs scripts that do their work when they are loaded. `--doctest-glob='*.md'` runs lines with `>>>` in Markdown, where an empty line has to stand before the closing fence, or the fence counts as output.
  - After: In Python `pytest --doctest-modules src/orders` runs the ones in the docstrings of a package named orders. Give it the folder of your package and not the whole repository, because it imports every file and so runs scripts that do their work when they are loaded. `--doctest-glob='*.md'` runs lines with `>>>` in Markdown, where an empty line has to stand before the closing fence, or the fence counts as output.

## What I would not do

- **Fill the gap in SEC-NO-END-OF-LIFE-RUNTIME-1 and SEC-NO-KNOWN-VULNERABLE-RUNTIME-1.** Only the automatic check reports
  under them, and it always puts the name and version in. Without the gap the client would lose them. If you want it anyway,
  the words are "Move the runtime that `<path>` names to a release line ..." in the first and "Upgrade the runtime that
  `<path>` names to the latest patch release of its line, ..." in the second.
- **Low for a channel that shows only who is online.** Everybody can listen, and in doubt the rating is too high.
- **Free the storage rule or the channel rule from the minimum for access without a sign-in.** Reading without an account is
  just what it is for.
- **Free every rule of the customer's own from the limit on redirects.** One that names no severity would lose the only
  measure there is.
- **Change the limit on CORS for rules of the customer's own.** It has the same gap as the limit on redirects. It isn't in
  the collected points, so I only note it.
- **Follow the other proposals of `severity-reach.md` now,** such as those for the Firebase checks. They are proposals of that
  page and not sentences of the reviewer marked as later.
- **Change the case `door-opening-written-down`.** The reviewer called it optional, and the code already looks at the declared
  length first.

## After your yes

**The engine.** The four changes are on this branch already. To take one out, apply its patch. The first
four work in any order and together. They share some words, so each leaves those in place. The last three patches only clean up what
nothing uses any more. With all seven the code of the engine is as it was before:

| Commit | Patch in `round-3/leave-out/` |
| --- | --- |
| 3dd5d2f50 and its part of b47385fdc and 9758e6e69 | `point-3-account.patch` |
| da6fa8201 and its part of b47385fdc and 9758e6e69 | `point-3-any-account.patch` |
| 41e620128, efac7a37e, e9a46da64 and its part of 0a06067d6, 9758e6e69 and 71f7f23bd | `point-4-own-rules.patch` |
| 20b6a4ae1, a8e6fa6ba, bb9a376c0 and its part of 0a06067d6 | `point-6-open-route.patch` |
| The list in 0a06067d6, only after both patches of points 4 and 6 | `points-4-and-6-word-list.patch` |
| The words for a taken over account, only after `point-3-account` and the one above | `points-3-4-and-6-account-words.patch` |
| What is left of b47385fdc and 9758e6e69 with the row of c5cf74ff9, only after all others | `shared-words.patch` |

```bash
git apply docs/design/next-rules/round-3/leave-out/point-6-open-route.patch
```

**The rule texts and the cases.** Delete the patches and the cases you don't want, then run this from the root of the repository:

```bash
git apply docs/design/next-rules/round-3/library/*.patch
```

The library holds one case of SQL-DB-NPLUSONE-1 without a folder of its own. It needs one before a second case fits:

```bash
cd crates/cli/tests/fixtures/prove-rule/cases/SQL-DB-NPLUSONE-1 && mkdir tenant-of-each-plot && git mv fault right key.toml tenant-of-each-plot/ && cd -
```

```bash
cp -r docs/design/next-rules/round-3/cases/* crates/cli/tests/fixtures/prove-rule/cases/
```

```bash
cargo run -p camerata -- corpus lock
```

```bash
UPDATE_RULE_SETTINGS=1 cargo test -p camerata-rules --test rule_settings
```

```bash
CAMERATA_WRITE_COUNT_SURFACES=1 cargo test -p camerata-server --lib count_surfaces_drift
```

The last one writes a recorded snapshot of the reports again. No count in it moves. 18 texts do, 9 in `inspection.json` and
the same 9 in the workbook. They are the new advice of SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1,
SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 and SUPABASE-FUNC-SEARCH-PATH-1, three times each. No other recorded output changes.

Three tests of the library quote a sentence with a gap. Their new words are in the patches of
SUPABASE-EXPOSURE-MATVIEW-1, SUPABASE-REALTIME-AUTHORIZATION-1 and SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1.

## What was run

Everything ran on December 29, 2026.

On this branch with the last change of the engine, and with the library as it is:

| Check | Result |
| --- | --- |
| Tests of `camerata-rules` | 608 of 608 pass, and the example in the documentation |
| Tests of `camerata-server`, without the two `30k_site` tests | 11,447 of 11,447 pass |
| Free check of the cases of `prove-rule` in the library | 18 of 18 pass |
| `cargo clippy --workspace --all-targets` with `RUSTFLAGS="-D warnings"` | No warning |
| `scripts/ci-script-tests.sh` | 32 of 32 pass |

Each of the four patches for one point in `leave-out` was also tried alone, and points 4 and 6 and then point 3 together with the ones
that clean up. The code builds without a warning each time and the severity tests pass. The patches apply in each of the 226 allowed
orders, and with all seven the engine is as it was before.

With all 24 patches and 17 cases in place, for the time of the test only. This ran on the fourth version. The texts and cases are still
the same, and only the engine changed after it, in 9758e6e69 and 71f7f23bd:

- The lock took 24 new versions, and all 608 tests of `camerata-rules` pass.
- All 11,447 tests of `camerata-server` pass, with the recorded snapshot written again.
- The free check of the cases passes for all of them, the 17 new ones included.

The checks ran on Linux and not on a Mac:

- Three tests of the server start `cargo`, which only the administrator can do on that machine. They passed there on their own.
- The test of the disk guard needs the `df` of a Mac. It ran with a small stand-in for it.

**Not run:** `camerata prove-rule` itself, because it costs money, and the patches one by one. They touch different places and
each applies alone.
