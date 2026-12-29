# Cloud review 2 (round 3 of the rule changes)

Head: 1060b745225ccd883cb57e0990bf799049fe7ca0

VERDICT: CHANGES

**One small change is left, in the engine.** Two word lists in `severity_rules.rs` miss some common words. The fix is below and
I tried it.

Everything else is done. All rule texts, all advice texts and all 13 cases are fine, so the owner can already decide on the
sentences in the list below.

"Proven" means that I opened the source or ran the code. "My judgment" is marked as such. Like the first page, this one is on
`claude/review-rule-texts`.

## The seven rows of the first review

| Row | Result now | What I checked |
| --- | --- | --- |
| PYTHON-NO-BLOCKING-IO-ASYNC-1 | Fine | My sentence, word for word. A slow report stays high |
| SUPABASE-STORAGE-OBJECT-POLICY-1, reading a private bucket | Fine | My sentence in all three places of the rule |
| The same, listing a public bucket | Fine | My sentence, word for word |
| The same, the gap `<bucket>` | Fine | The gap is gone from the advice. I ran the four policies on PostgreSQL 16: users reach only their own files and can't move one into another user's folder |
| Commit 41e620128, repaired by efac7a37e | **Fine except for one list** | See below |
| Commit 20b6a4ae1, repaired by a8e6fa6ba | **Fine except for one list** | See below |
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | Fine | The command prints only the version asked for. I ran it for both kinds of tag |

SUPABASE-REALTIME-AUTHORIZATION-1 now says "a person's location". That is fine too.

## What is left to change

### Commit a8e6fa6ba: some secrets and script targets are missing

All ten rows of my first table end at high again, and so do the two findings that are no redirect (proven).

The list came mostly from my first review, and it was too short. These findings, rated medium by the AI, end at high without
commit 20b6a4ae1 and stay medium with it (proven):

| The finding says | Why it isn't a plain redirect |
| --- | --- |
| "with the `code` parameter", "with the one time code" | The usual names of a sign-in code |
| "passes the OTP on", "with the passcode" | A one-time password |
| "passes the SAML response on", "with the state and nonce of the sign-in" | Proof of a sign-in |
| "with the invitation link" | A secret link |
| "redirects with `document.location = next`", "`location = next`", "`window.open(next)`" | A `javascript:` address can run |
| "The invoice list is open without authentication and should redirect to the sign-in." | An open list and no redirect |
| "The admin page loads without authentication; it lacks the redirect to the sign-in." | The same |
| "The proxy requests any address and follows a redirect to internal hosts" | The server itself fetches the address |

The first one matters most: `code` is the standard name of the sign-in code in OAuth, and the rule calls that case high.

**Add these to `MORE_THAN_A_PLAIN_REDIRECT`:**

```text
`code`
code parameter
code=
one time code
passcode
otp
saml
nonce
invitation link
document.location
location =
window.open
should redirect
redirect to the sign-in
redirect to the login
internal host
```

### Commit efac7a37e: use the same list

All four texts with "low" from my first table are repaired, and a leaked token always ends at high (proven).

The second list, which stops "low" for a finding that isn't a plain redirect, has only five words. When the customer's rule says "A
redirect is low." and the AI rates low, these two still stay low (proven). Before the commit they ended at medium:

- "The login ticket and the JWT go along."
- "The page redirects with `window.location.assign(next)`."

**Better:** ask for ` code` and for every word of `MORE_THAN_A_PLAIN_REDIRECT` in place of the five words. Then both lists can't drift
apart.

### I tried both changes

With them every finding above ends at high, or at medium in the second part. A plain redirect on an open route still
stays medium, and "A redirect is low." still works for a plain redirect. All severity tests pass. Please add the rows above as
tests and write the leave-out patches again.

## New and changed cases

All are fine. No expected severity contradicts the texts.

| Case | What I checked |
| --- | --- |
| `season-of-the-rowing-club` | The only difference is `async def` against `def`. The database function runs and counts right, and only the server may call it. The time in the migration is needed, because the text asks that the code shows it |
| `sheets-of-a-paid-course` | On PostgreSQL 16 a visitor sees the sheets only in the faulty version. Everyone who bought the course sees them in both |
| `bed-plans-in-a-public-bucket` | On PostgreSQL 16 a visitor sees the drawings only in the faulty version. In the correct one gardeners see only their own |
| `link-in-the-letter` | It no longer writes anything, so the words "writes" and "updates" don't lift it by chance. The fault is still the only difference |

The other changes are only in the comments of the keys.

## Strictness

- **No text catches less than before.** The storage rule, the channel rule and the rule on queries in a loop catch more.
- **Every change of severity is named on the proposals page and is a question for the owner.** Three make something less strict:
  Python, the maximum for return addresses and the plain redirect on an open route. "Low" in a customer's rule can lower a
  plain redirect too, as the page says.
- **The two public ratings are right (proven in the CVE records):** 7.1 and 7.9, both high. The page says honestly that it couldn't
  confirm the 9.8 of the American database. I know that number only from
  [a page that quotes it](https://avd.aquasec.com/nvd/2024/cve-2024-52289).

**For later, no condition:** "Rate a redirect low." and "Redirect findings: low" in a customer's rule don't count as a rating yet.
Such a finding stays medium, which is the safe side.

## What the owner has to approve

### Sentences that change what is found or how serious it is

| Rule | Old | New | Why |
| --- | --- | --- | --- |
| PYTHON-NO-BLOCKING-IO-ASYNC-1 | (nothing) | A call through the Supabase client to the app's own database counts as an ordinary database query, unless the code shows that it can take two seconds or more, such as a report over a whole table. | **Less strict.** One fault could be medium or high. Quick queries are now medium and slow ones high |
| SQL-DB-NPLUSONE-1 | (nothing) | A call through the Supabase client to the app's own database counts as a database query. | Catches such calls in a loop |
| SUPABASE-STORAGE-OBJECT-POLICY-1 | (nothing) | When such a policy covers SELECT or ALL on a private bucket whose files aren't meant for everyone, people without an account can read them, which is high, or critical when the files are sensitive as described under fault two. | The rule named only writing without an account |
| The same | When the code shows whose files they are but not what they hold, it stays high. | When the code shows whose files they are, it is high in every other case, also when they aren't sensitive or when the code doesn't show what they hold. | Files that aren't sensitive had no severity |
| The same | (nothing) | When the files are sensitive or meant only for single users or teams, the severity of fault two holds. | Listing private files in a public bucket was only medium |
| The same, text for the first look | (nothing) | one that lets them read private files that aren't meant for everyone | Fits the new sentence |
| The same, short text of the fault | people without an account shouldn't write there | people without an account shouldn't read or write there | Fits the new sentence |
| SUPABASE-REALTIME-AUTHORIZATION-1 | It's high for messages, documents and personal notifications and medium when the channel shares only who is online or typing. | It's high for messages, documents and personal notifications. When the channel shares only who is online or typing, it's medium, also with a name, a picture or a user id, and high when an email address, a phone number or a person's location goes along or when being there tells something private, such as who is a patient of a practice. | Being online can itself be private |
| SEC-SIGNIN-RETURN-ADDRESS-EXACT-1, setting | No maximum | Maximum high | **Less strict.** The text names nothing above high |

### Changes in the engine

| Commits | Old | New | Why |
| --- | --- | --- | --- |
| 3dd5d2f50 | A redirect that also takes over an account ends at medium | It keeps its rating | The worse effect counts |
| da6fa8201 | Only "take over any account" makes a finding critical | "Takes over" and "taking over" do too | The form of the verb shouldn't matter |
| 41e620128 and efac7a37e | A customer's rule can't change the severity of a redirect | The severity that its text names holds, and a leaked credential stays high | The customer wrote the rule. **Wait for the change above** |
| 20b6a4ae1 and a8e6fa6ba | "Without authentication" makes every redirect high | A plain redirect keeps its rating | **Less strict.** The rule says medium. **Wait for the change above** |

### Wording only: gaps that no check fills

Nothing here changes what is found or how serious it is. The reason is the same in every row: a client would read "the affected
resource" or a similar phrase in the middle of a sentence or a command. The table shows only the words that change. "Your own names"
means that the text tells the client to use them.

| Rule | Old | New |
| --- | --- | --- |
| SUPABASE-STORAGE-OBJECT-POLICY-1 | `bucket_id = '<bucket>'` | `bucket_id = 'invoices'`, with the name of your bucket |
| SUPABASE-REALTIME-AUTHORIZATION-1 | for `<topic>` | for the channel's topic |
| SQL-DB-INDEX-1 | index on `<table>.<column>`; `\d <table>` | index on the column that points to the other table; `\d` with the name of the table |
| SQL-ENUM-TEXT-CONSTRAINT-1 | `<table>.<column>`; `CHECK (<column> IN (...)) NOT VALID` | the column; `CHECK (status IN ('open', 'done')) NOT VALID`, your own names |
| SQL-INVARIANTS-CONSTRAINTS-1 | rows of `<table>.<column>`; `CHECK (<column> IS NOT NULL)` | rows; `CHECK (email IS NOT NULL)`, your own names |
| SQL-PRIVILEGED-WRITE-AUDIT-1 | as `<privileged action>` | as the privileged action |
| SQL-SOFT-DELETE-PARTIAL-INDEX-1 | `... ON <table> (<column>)`; `ON CONFLICT (<column>)` | `users_live_email ON users (email)`; `ON CONFLICT (email)`, your own names |
| SQL-TIMESTAMPTZ-1 | `USING <column> AT TIME ZONE '<known-write-zone>'` | `USING paid_at AT TIME ZONE 'America/New_York'`, your own names |
| SUPABASE-AUTH-MFA-PRIVILEGED-1 | for whom `<action>` needs | for whom the action needs |
| SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1 | `<function-name>(<argument-types>)` | `public.read_order(uuid)`, your own names |
| SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1 | `on function <function-name>(<argument-types>)` | `on function ...`, with its name and the types of its parameters |
| SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1 | `<function-name>(<argument-types>)` | `public.close_order(uuid)`, your own names |
| SUPABASE-FUNC-SEARCH-PATH-1 | `alter function <function-name>(<argument-types>)` | `alter function ...`, with its name and the types of its parameters |
| SUPABASE-STORAGE-SIGNED-URL-1 | in `<table>.<column>`; after `/object/sign/<bucket>/` | in a column; after `/object/sign/`, the bucket's name and its slash |
| SUPABASE-EXPOSURE-MATVIEW-1 | `<matview>`; `public.<name>` | the materialized view, `public.totals`; `public.my_totals`, your own names |
| SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1 | `<event>, <topic>`; `<column>`; `<table>`; `grant select (<columns>)` | `'changed', 'order:' \|\| new.id`; the column; the table; `grant select (id, status)`, your own names |
| ARCH-APP-DATABASE-AGREE-1 | `CHECK (<column> IS NOT NULL)` | `CHECK (email IS NOT NULL)`, your own names |
| ARCH-SERVER-AUTHZ-1 | `grant insert (<columns>), update (<columns>)` | `grant insert (name, note), update (name, note)`, the columns users may write |
| CICD-PIN-THIRD-PARTY-ACTIONS-1 | `https://github.com/<owner>/<repo> 'refs/tags/<tag>*'` | `https://github.com/acme/deploy-action 'refs/tags/v4.2.1' 'refs/tags/v4.2.1^{}'`, your own names |
| PROC-STORY-DOCS-1 | `docs/<story-id>/technical/<story-id>-dev.md` and the same for the user's guide | The folders and the endings of the names in words |
| TESTING-DOC-EXAMPLES-RUN-1 | `src/<package>` | `src/orders`, for a package named orders |

## What was run

| Check | Result |
| --- | --- |
| Tests of `camerata-rules` with all 24 patches | Pass |
| Free check of the cases, with the 13 new ones | Pass |
| Tests of `camerata-server` with "severity" in the name | Pass |
| 158 lines of my own made-up findings, each at four ratings | The results above |
| The two changed leave-out patches, each alone | Build, pass the severity tests and take out only their own change |
| The four leave-out patches together, in all 24 orders | Always the engine code from before |

No paid run and no run with a model was made. I didn't run the full tests of the server or build the apps of the cases.
