# Cloud review (round 3 of the rule changes)

Head: ab823b08c6c6ab349eaca0b21e9c8d8100d47476

VERDICT: CHANGES

This review covers `docs/design/next-rules/round-3-proposals.md`, the 24 patches, the ten cases and the four engine commits
3dd5d2f50, da6fa8201, 41e620128 and 20b6a4ae1.

**Six things to change, the most important first:**

1. **Commit 20b6a4ae1** also takes the minimum away from a redirect that leaks a sign-in code or a session cookie. The rule
   calls that high. Such a finding now stays medium.
2. **Commit 41e620128** lets a redirect that leaks a session token stay low, as soon as the word "low" stands somewhere in the
   customer's rule.
3. **SUPABASE-STORAGE-OBJECT-POLICY-1** gives no severity for a private bucket that all signed-in users share and that people
   without an account can read.
4. **PYTHON-NO-BLOCKING-IO-ASYNC-1** can be read as medium for a slow report query too.
5. **CICD-PIN-THIRD-PARTY-ACTIONS-1**: the new command also prints the ids of other versions.
6. **The gap `<bucket>`** stays in the commands of the storage rule, and nothing fills it.

Everything else is fine. Two texts get a small better wording.

"Proven" means that I opened the source or ran the code. "My judgment" is marked as such.

**Where this page stands.** The request asked for a branch named `claude/round-3-rules-review`. The owner has allowed this
session only `claude/review-rule-texts`, so the page is here.

## Per proposal

| Point | Proposal | Result |
| --- | --- | --- |
| 1 | PYTHON-NO-BLOCKING-IO-ASYNC-1 | Change |
| 1 | SQL-DB-NPLUSONE-1 | Fine |
| 2 | SUPABASE-STORAGE-OBJECT-POLICY-1, reading a private bucket | Change |
| 2 | The same, files that aren't sensitive are high | Fine |
| 2 | The same, listing a public bucket | Change, small |
| 3 | Commit 3dd5d2f50 | Fine |
| 3 | Commit da6fa8201 | Fine |
| 4 | Commit 41e620128 | Change |
| 5 | SUPABASE-REALTIME-AUTHORIZATION-1 | Fine, with one clearer word |
| 6 | SEC-SIGNIN-RETURN-ADDRESS-EXACT-1, maximum high | Fine, with one fact for the owner |
| 6 | Commit 20b6a4ae1 | Change |
| 7 | CICD-PIN-THIRD-PARTY-ACTIONS-1 | Change |
| 7 | The other 19 wording changes | Fine |
| 7 | `<bucket>` in SUPABASE-STORAGE-OBJECT-POLICY-1 | Change, missing on the page |
| 7 | The two runtime rules left as they are | Fine |

Nothing needs to be dropped.

## Point 1: the Supabase client in Python

### PYTHON-NO-BLOCKING-IO-ASYNC-1: change

**The facts are right (proven).** In version 2.34.3 the time limit for database calls is 120 seconds. I ran the client against
a small server that answers after three seconds. Another task on the same event loop had to wait the full three seconds.

**The problem (my judgment).** The page says such a call is "always medium". The rule also says that a call which can hold up
the loop for two seconds or more is high. A report over a whole table, such as `supabase.rpc("monthly_report")`, can do that
and stop every other request. The new sentence pulls it down to medium.

**Better sentence:**

> Otherwise it is medium, also for an ordinary database query. A call through the Supabase client to the app's own database
> counts as an ordinary database query, unless the code shows that it can take two seconds or more, such as a report over a
> whole table.

The case `donation-kept-in-supabase` stays medium with it.

### SQL-DB-NPLUSONE-1: fine

Each `execute()` is one request to the database's API (proven in the source). `in_()`, which the correct version uses, exists
and also works with an empty list.

## Point 2: files in Supabase Storage

The sources say what the page says (proven): a policy without `TO` applies to everyone, reading and listing need SELECT, and a
wide SELECT policy lets people list every file, in a public bucket too.

### Reading a private bucket without an account: change

**The gap.** The new sentence covers only files that "belong to single users or teams". The same rule calls a bucket correct
when all signed-in users share it. If people without an account can read such a bucket, no sentence gives a severity. An example
is a private bucket with a paid course or with papers for all staff. The AI could then choose medium.

**The opposite error.** Profile pictures "belong to single users" too. If the app shows them to everybody, high is wrong.

**Better sentence:**

> When such a policy covers SELECT or ALL on a private bucket whose files aren't meant for everyone, people without an account
> can read them, which is high, or critical when the files are sensitive as described under fault two.

The text for the first look needs the same words: "one that lets them read private files that aren't meant for everyone". The
short text of the fault should end with "or people without an account shouldn't read or write there".

### Files that aren't sensitive are high: fine

The reason is clear: the code shows whose files they are, and others can read them.

### Listing a public bucket: change, small

Critical for sensitive files is right. One case is still too low (my judgment): private files that aren't sensitive, such as
the marked scores of the choir, in a public bucket. Their random names protect them only until somebody can list them. The
text says medium, although fault two calls reading the same files high.

**Better sentence:**

> When the files are sensitive or meant only for single users or teams, the severity of fault two holds.

Portraits for a public page stay medium.

## Point 3: taking over an account

### Commit 3dd5d2f50: fine

With the commit a redirect finding rated critical keeps critical when it also says "takes over the account of any user" or
"set a new password". Without it the finding falls to medium (proven).

**For later, no condition.** These words still fall from critical to medium, with and without the commit: "resets the password
of any member", "can log in as any user", "gets into the victim's account", "hijacks the account" and "the session is stolen".
They belong on the same list.

### Commit da6fa8201: fine

"Takes over any account" and "impersonates any user" now end at critical, as "take over any account" did before (proven).
"Nobody takes over any account this way" is raised too. That is too high and not too low, and the older forms do the same.

## Point 4: rules of the customer's own

### Commit 41e620128: change

The upward direction works. If the customer's rule says "A redirect is HIGH", a finding rated high keeps high (proven).

**The problem is the word "low" (proven).** It counts wherever it stands in the rule. I tried a finding that says "the address
leaks the session token to the foreign page", rated low by the AI:

| Text of the customer's rule | Before the commit | With the commit |
| --- | --- | --- |
| "Redirects go only to our pages." | high | high |
| "Keep the number of redirects low." | high | low |
| "Low-traffic pages may redirect. All others go through the list." | high | low |
| "Redirects are checked. It is low effort." | high | low |
| "A redirect is low." | high | low |

Even in the last row the customer rated a redirect and not a leaked session token.

**What to change:**

- When the redirect is chained to a credential, high stays the minimum. The customer's text can only raise it.
- For a plain redirect "low" counts only when the text rates with it, such as "is low", "low:" or "severity low". Other uses
  don't count.

Add the four texts with "low" above as tests. Unclear uses of "high" and "critical" can stay. They only let a rating be too high.

## Point 5: SUPABASE-REALTIME-AUTHORIZATION-1

**Fine.** The Supabase pages confirm that no policy is checked on a public channel and that everyone on it sees who is there
(proven). Both severities have a clear reason.

**One clearer word.** "A place goes along" is hard to understand. Better: "high when an email address, a phone number or a
person's location goes along or when being there tells something private, such as who is a patient of a practice".

## Point 6

### SEC-SIGNIN-RETURN-ADDRESS-EXACT-1, maximum high: fine

The text names nothing above high, and the victim has to follow a link first.

**A fact for the owner, because this makes the rule less strict.** Public ratings of this kind of fault are mostly high:

- [CVE-2023-6291](https://nvd.nist.gov/vuln/detail/CVE-2023-6291) in Keycloak: 7.1, high.
- [CVE-2024-52289](https://docs.goauthentik.io/docs/security/cves/CVE-2024-52289) in authentik: the maker says high, while
  the American database gives [9.8, critical](https://avd.aquasec.com/nvd/2024/cve-2024-52289).

So one serious source does say critical. The maximum also cuts a finding that says "a full account takeover", which the engine
raises to critical today. High is right in my judgment, but the owner should know both facts before saying yes.

### Commit 20b6a4ae1: change

The idea is right: an open route alone doesn't make a redirect worse. But the commit takes more away than that (proven).

**The rule itself says:** "It is high when the address takes a sign-in code, a token or another secret to the foreign page, or
when the target goes into `window.location` and a `javascript:` address can pass." The code doesn't recognize most of these
words. I tried each with "without authentication" or "without logging in" and a rating of medium:

| The finding also says | Without the commit | With the commit |
| --- | --- | --- |
| "appends the sign-in code" | high | medium |
| "appends the authorization code" | high | medium |
| "a one-time code that starts a session" | high | medium |
| "the login ticket in the query" | high | medium |
| "the magic link goes along" | high | medium |
| "leaks the token", "leaks the id token", "leaks the JWT" | high | medium |
| "leaks the session cookie" | high | medium |
| "a secret goes along" | high | medium |
| "redirects with `window.location.assign(next)`" | high | medium |
| "a javascript URL can run code in the page" | high | medium |

Two findings that are no redirect at all lose the minimum too, if the AI files them under this rule. It is enough that the word
"redirect" occurs:

- "The admin list can be reached without authentication and should redirect to the sign-in."
- "The route fetches any address, follows its redirect and returns the body, without authentication."

A finding rated low stays low in this step too. The minimum of the rule can still raise it to medium afterwards, but not to high.

**What to change.** Turn the check around: the minimum falls away only when nothing in the text speaks for more. Besides what it
looks at today, a finding is not a plain redirect when it holds one of these:

- `token`, `jwt`, `cookie`, `secret`, `ticket`, `credential`
- `sign-in code`, `login code`, `authorization code`, `auth code`, `one-time code`, `magic link`, `reset link`
- `window.location`, `location.href`, `location.assign`, `location.replace`, `javascript` without the colon
- `fetches`, `returns the body`, `can be reached without`, `can be opened without`

Then use the rows above as tests. Some plain redirects will stay high by chance, and that is the safe side. If this isn't
wanted, take the commit out.

**A note on the case.** "Writes" and "updates" still lift a redirect to high. The route in `link-in-the-letter` counts clicks and
writes to the log. A finding that mentions either and says "without authentication" ends at high, so this case can fail a paid
run although the AI did well.

## Point 7: rule texts with gaps

I read all changed texts as a client sees them. They read well. On PostgreSQL 16 I ran the commands for the index over live
rows with its upsert, both checks, the change of the time type, the rights on functions and columns, `search_path` and the view
in front of a materialized view. All work and do what the text says (proven). The three dots in the commands on dynamic SQL and
`search_path` stand for the types of the parameters, and the text says so.

### CICD-PIN-THIRD-PARTY-ACTIONS-1: change

The star at the end of `'refs/tags/v4.2.1*'` also matches later versions. For a real action and the tag `v7.0.1` the command
printed three ids, for v7.0.1, v7.0.10 and v7.0.11 (proven). A client could pin the wrong version.

**Better command:**

```bash
git ls-remote https://github.com/acme/deploy-action 'refs/tags/v4.2.1' 'refs/tags/v4.2.1^{}'
```

It prints one line for a simple tag and two for a tag with its own entry. I tried both kinds. The sentence about the second line
that ends in `^{}` stays right.

### SUPABASE-STORAGE-OBJECT-POLICY-1: the gap `<bucket>` was missed

No check fills this gap, and a test in `onboard/architectural.rs` even demands that. The rule's own instruction doesn't name the
gap either, so the AI isn't asked to fill it. A client can therefore read `bucket_id = 'the affected bucket'` in a policy to copy
(proven from the code).

**Better:** "Then look at the files in the bucket that have no `owner_id`." In the three commands write `bucket_id = 'invoices'`
and add once: "with the name of your bucket in place of `invoices`".

**The same gap in rules that this round doesn't touch.** They can wait, but the page should name them, because it reads as if
the list were complete:

| Rule | Where the gap stands |
| --- | --- |
| SUPABASE-STORAGE-PUBLIC-BUCKET-1, SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1 | `where id = '<bucket>'` |
| SUPABASE-RLS-VIEW-INVOKER-1, SUPABASE-AUTH-USERS-EXPOSED-1 | `alter view <view>`, `revoke all on <view>` |
| SUPABASE-AUTH-ANON-SIGNIN-1 | `create policy ... on <table>` |
| SUPABASE-EXPOSURE-SCHEMAS-1 | `.schema('<schema>')` |

### The other 19: fine

The PostgreSQL pages, the Supabase page on Broadcast, the GitHub page on secure use and the pytest page say what the proposals
page says (proven).

## Test cases

**All ten are fine.** Each faulty version differs from the correct one only by the named fault. No text in the apps gives the
fault away.

| Case | What I checked |
| --- | --- |
| The five storage cases | I ran all ten versions of the database on PostgreSQL 16 with small stand-ins for Supabase's own tables. In the faulty version exactly the named bucket is open to the named people. In the correct one each user sees only their own files and visitors see none |
| The two channel cases | In the correct version a patient gets into their own course, another user doesn't and only the team sees the desk |
| `donation-kept-in-supabase` | The route waits on the event loop, and the correct version hands the call to a thread |
| `givers-read-through-supabase` | One call for each offer against one call for all |
| `link-in-the-letter` | Any address passes, and the correct version refuses an unknown one |

- `invoices-in-a-public-bucket` holds a second fault, the public bucket itself. The key says so, and fault four can't exist
  without it.
- With the better sentences above no expected severity changes.
- I didn't build the apps or start them in full.

## What was run

| Check | Result |
| --- | --- |
| Tests of `camerata-rules` with all 24 patches | Pass |
| Free check of the cases, with the ten new ones | Pass |
| Tests of `camerata-server` with "severity" in the name | 348 of 348 pass |
| The same with each leave-out patch alone | Pass, four times |
| 113 lines of my own made-up findings, each at four ratings, with all commits and without each one | Each patch takes out its own change and nothing else |
| The four leave-out patches together, in all 24 orders | Always the engine code from before |
| Each library patch alone | All 24 apply |

No paid run and no run with a model was made. I didn't run the full tests of the server.
