# Cloud review 3 (round 3 of the rule changes)

Head: d09770a5d8cfe1082303a73a63e7a21068683f49

VERDICT: APPROVE

This review covers only what changed since 1060b7452: the longer word list, the one function that both checks now ask, the
tests and the leave-out patches. No rule text and no case changed (proven by the comparison of both commits).

The change from review 2 is made, and nothing is left to do before the owner decides. "Proven" means that I ran the code.

## What I checked

| Question | Result (all proven) |
| --- | --- |
| Do the rows of review 2 end at high? | Yes, all of them. The two rows for a customer's "low" end at medium |
| Does a plain redirect on an open route stay medium? | Yes, also with `status_code=302`, `code=302` or `code=307` in its code |
| Does "A redirect is low." still work? | Yes, for a plain redirect. With a ticket, a password, a one-time password, SAML or a script target the finding ends at medium |
| Do the short words match only as whole words? | They count where a word starts. "Footpath", "hotplate" and "announcement" don't count, while "OTPs", `SAMLResponse` and `user_otp` do. That is right |
| Can the exception for the status code hide a sign-in code? | Not beside a status code. See below |
| Does the new list lose a word of the old one? | No. Words with a hyphen count too now |

**The exception for the status code.** Every `code=` is looked at on its own, so a status code never covers a real one. These all end
at high:

- `redirect(f"{next}?code={code}", code=302)`
- `RedirectResponse(f"{to}?code={code}", status_code=302)`
- "`redirect(to, code=302)`, and the `code` parameter goes along."
- "It goes to `next?code=314159`."

The exception covers only values with exactly three digits that begin with 3. A sign-in code written out as `code=302` or
`code=302abc` would slip through. Real findings name a variable there, so I see no practical risk.

## The leave-out patches

I built each one and ran the severity tests and 217 made-up findings with it.

| Patch | Builds without a warning | What it takes out |
| --- | --- | --- |
| `point-3-account.patch` | Yes | Only a redirect that takes over an account |
| `point-3-any-account.patch` | Yes | Only the other forms of "take over any account" |
| `point-4-own-rules.patch` | Yes | Only the customer's own rules |
| `point-6-open-route.patch` | Yes | Only the open route |
| `points-4-and-6-word-list.patch`, after the two above | Yes | Only the shared list, which nothing uses then |

I tried all 40 orders in which the list comes after points 4 and 6. Each time the engine code is exactly as it was before.

The patch for the list also applies when only point 4 is out. The code can't build then, because point 6 still needs the list. The
page already says to apply it only after both, so nothing has to change.

## For later, no condition

A list of words is never complete. These findings, rated medium by the AI on an open route, still stay medium (proven):

- "The code goes along." without a word that says which code
- "The TOTP goes along."
- `session_id` with an underscore
- `location=next` without spaces

The AI reads the rule, which says high for them, and a high rating stays. So the list is only the second safety net. The words "totp",
"session_id" and "location=" could join it in a later round.

**For the owner:** this remaining gap is part of the question on the open route in the list below. Without a yes,
`point-6-open-route.patch` brings back the old minimum for all of them.

## What the owner has to approve

This is the whole list. Compared with review 2 only the two engine rows on redirects changed. They no longer have to wait.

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
| 41e620128, efac7a37e and its part of 0a06067d6 | A customer's rule can't change the severity of a redirect | The severity that its text names holds. "Low" holds only for a plain redirect, and a leaked credential stays high | The customer wrote the rule. **It can be less strict:** a plain redirect can end at low when the customer wrote so |
| 20b6a4ae1, a8e6fa6ba and its part of 0a06067d6 | "Without authentication" makes every redirect high | A plain redirect keeps its rating. A finding that names a secret, script or another fault stays high | **Less strict.** The rule says medium for a plain redirect |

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
| Tests of `camerata-server` with "severity" in the name | Pass |
| The same with each leave-out patch, as in the table above | Pass, five times |
| 217 lines of my own made-up findings, each at four ratings | The results above |

I didn't run the tests of the rules or the free check of the cases again, because no text and no case changed since review 2. I
also didn't run the full tests of the server. No paid run and no run with a model was made.
