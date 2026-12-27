# Cloud review (four sentences)

Head: 86bb37b4c642631952ff59ad0e110f99c7670f33

VERDICT: APPROVE

The four sentences fit their rules, the redirect rule keeps its limits and the cases are good. I would add two small things
to the build: a maximum for the second redirect rule and a hold for the row for the whole app. Neither needs another look.

"Proven" means that I ran it on this head through `find_repo` and the severity bounds with the real rules. "Read" means that
I read it in the code or the text. No model was called.

## 1. The rest of the rule texts

| Rule | Result (read) |
| --- | --- |
| ARCH-REQUEST-LIMITS-1 | Fits. No case has two severities. |
| SEC-NO-OPEN-REDIRECT-1 | Fits. No case has two severities. |
| PYTHON-NO-BLOCKING-IO-ASYNC-1 | One overlap: the text lists the synchronous Supabase client under database calls (medium). It is also a call to an outside service, which is high without a shorter timeout. |
| SUPABASE-STORAGE-OBJECT-POLICY-1 | One overlap: a SELECT policy over a whole public bucket is fault four, medium. When invoices of single users lie in it, the new sentence says critical. |

The split of fault two reads correctly. "Them" is every signed-in user, and "those users or teams" are the owners.

Both overlaps are my judgement and can wait for the next round. For the first, "a call through the Supabase client to the
app's own database counts as a database query" would do. For the second, fault four could end with "When the files are
sensitive, the severity of fault two holds."

PYTHON-NO-BLOCKING-IO-ASYNC-1 names only high and medium but has no minimum, so a problem that the reviewer rates low stays
low (proven). `min_severity = "medium"` would make it match its text.

## 2. The limit on redirects

**Under its own rule: always medium or high (proven).** I tried nine texts, four severities and these ways to get there: the
rule as the label, a made-up label with the rule cited, the label alone and another rule's label with this rule cited. A
problem that also cites a rule with a lower maximum stays here too. A text that only asks for a confirmation ends at medium
and waits for a person.

**Higher than that maximum: yes, under another rule of the library (proven).**

- **Worth fixing now.** SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 has no `max_severity`, and its text names nothing above high. A
  plain redirect filed there as critical now stays critical. The fixed limit used to stop it at medium or high.
  `max_severity = "high"` in that rule solves it.
- A problem that cites both the redirect rule and SEC-NO-UNSAFE-HTML-SINK-1 goes to the second one and can be critical.
  That is right for a `javascript:` address. For a plain redirect the citation itself would be wrong. I would leave it.

**Medium by the sentence, high in the report (proven).** When the text of a redirect says "without authentication", the
minimum for access without a sign-in lifts it from medium to high. The same happens to fault four of the storage rule. It
doesn't happen in the other two rules. This is an older decision of the owner and not part of this change, but it works
against "An open redirect is medium". A question for the owner, not for this build.

**Can another finding that only mentions a redirect lose severity?** Under a rule of the library no longer. Under a made-up
name or a rule of the customer's own it still can (proven):

| Text beside the redirect | Rated | Ends at |
| --- | --- | --- |
| Anybody can set a new password for any member | critical | high |
| A stranger takes over the account of any user | critical | medium |
| A link with `javascript:fetch('/me')` passes too | critical or high | medium |

The third is a gap in the phrase list. `javascript:` counts only when no letter follows, and `javascript:alert` is the only
exception. Looking for `javascript:` without an end of word closes it. For the first two, "account takeover", "takes over the
account" and "set a new password" could join the list. A rule of the customer's own also has a text that rates the fault, so
I would exempt it like a rule of the library. All of this can wait: it was the same or worse before.

## 3. `deviation_ceiling = "high"`

**A mere departure can't become high through it (proven).** Both rules have one right way and one that is always wrong, so
each departure is the fault itself. A departure is high only when the reviewer rated it high. One rated low stays low.
Without the key, a problem rated high in an app that otherwise does it right would end at medium. So the key is needed.

**Worth fixing now: the row for the whole app (proven).** When the reviewer lists most places under the wrong way and reports
no problem there, the engine writes one asserted row with the fixed severity high (`apply_alternative_decision` in
`ai_audit/routing.rs`). The old maximum turned that into medium. Now it reaches the client as high in both rules:

- limits that are missing only on uploads by the staff, which the text rates low;
- ordinary database queries in async functions, which the text rates medium.

Nobody looked at how serious the places are. At a single wrong place the engine's row starts at the highest severity too, but
it waits for a person. My proposal is the same here: hold the row for the whole app when the rule's text names more than one
severity. It is rare, and other rules with a maximum of high have had it before, so I don't stop the build for it.

## 4. The cases

I count ten: six new ones, two whose key changed and two that only moved. In each, the fault and its right version differ
only at the fault. The severities are right by the text.

| Case | Expected | Does the code show what the sentence asks for? |
| --- | --- | --- |
| recording-from-anybody | high | Yes. No sign-in, no limit on the size, own disk, own server with nothing in front. |
| score-from-the-team | low | Yes. The office makes the accounts. |
| time-limit-switched-off | medium | Yes. Every size has a limit, only the time has none. |
| price-from-another-company | high | Yes. The timeout is 15 seconds. |
| door-opening-written-down | medium | Yes. A wait of at most half a second for a connection and one second for the query. |
| proofs-of-income | critical | Yes. Bucket, table and page all say payslip. |
| folders-of-the-tenants | high | Yes. The path says whose files they are and nothing says what they hold. |
| page-after-the-sign-in | medium | Yes. Nothing secret is in the address. |
| ticket-sent-along | high | Yes. The code that starts a session goes to any address. |
| address-opened-in-the-browser | high | Yes. `window.location.assign` takes the address from the query with no check. |

**Does something give the answer away?** No. The comments tell facts of the business that the severity needs, such as who
makes the accounts. The comment above `requestTimeout = 0` gives a plausible reason and doesn't call it a fault. Several
files do the same thing correctly at a second place. That makes the fault easier to see, but it also tests for false alarms.

**A second fault?** I found none that the rule under test should report. One place could tempt a model: the door case reads
the whole body and computes its signature on the event loop before it knows the sender, in the fault and in the right
version. By the letter that is "a calculation that grows with what a user sends". In practice it isn't: 1 GiB took 0.8
seconds here, and ARCH-REQUEST-LIMITS-1 calls `await request.body()` correct. A check of the length before reading, in both
versions, would remove the doubt. Optional.

## 5. Reading by people without an account: one sentence for the next round

After "overwrite or delete it. High." in fault one:

> When such a policy covers SELECT or ALL on a private bucket whose files belong to single users or teams, people without an
> account can read them, which is high, or critical when the files are sensitive as described under fault two.

"Private bucket" keeps it apart from fault four, and "belong to single users or teams" keeps out a gallery for everybody.

One more gap for the same round, as the author noted: reading files that the code shows and that aren't sensitive has no
severity. I would call it high, as before.

## What I ran

Nine redirect texts with ten combinations of label and citation in four severities, the two rules with the new key in three
versions (now, without the key, with the old maximum), the sentence "without authentication" under all four rules and the
existing tests on severity, which pass. I didn't run the whole test suite.
