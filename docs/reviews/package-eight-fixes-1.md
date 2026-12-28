Cloud review (the eight client package fixes)

Head: b737896226b66350e4ba239b960cfcab8bfc402c

VERDICT: CHANGES

Four must-fixes. Two of them stop an honest export, one prints a false statement on page 2 and one takes a warning out of the advice. The rest of the work holds, see "What was asked".

Line numbers are those of the head. All rows in my tests are made up.

## Must-fixes

### 1. Page 2 says "nobody has to sign in" where the text says the opposite

`crates/server/src/report_export/urgency.rs:35` (`OPEN_TO_ANYONE`) and `:93` (`says`).

I gave twelve texts of a critical problem to the real export. Ten came out wrong. This is not one rare phrase:

| The row says | Page 2 says |
|---|---|
| The admin route checks the session but not the role. An unauthenticated caller gets a 401. | nobody has to sign in |
| The route rejects unauthenticated requests, but a member can change the plan of the team. | nobody has to sign in |
| Only an administrator can reach the report, never an anonymous user. | nobody has to sign in |
| The file it writes is not publicly accessible. | nobody has to sign in |
| Nobody can do this without logging in, but any role can approve its own invoice. | nobody has to sign in |
| It does not work without a login. | nobody has to sign in |

A review of an access problem names the caller who is refused quite naturally, so a denied phrase is a normal sentence there.

The list of rules is wrong by the rules' own texts as well:

- `SUPABASE-RLS-PERMISSIVE-TRUE-1` also covers `to authenticated using (true)`: "everyone who signs up gets that role". That needs an account.
- `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1`: "When the code shows that only server files read the variable, nothing has leaked yet". It stays high, and page 2 then says that nobody has to sign in to use it.
- `SUPABASE-RLS-ENABLED-1` also covers a table that visitors can change only with "an account that anyone can create".

The sentence stands in the first paragraph and beside the three things, and it decides the order. It says something untrue about the client's app.

**Smallest repair:** say it only where it is certain, else `NotRecorded`, which prints nothing.

- Take the three rules above out of the list. A row of theirs then goes by its text like any other. The other two can stay.
- A phrase counts only when its own sentence holds no denial and no refusal: not, never, no, nobody, only, cannot, reject, refuse, block, deny, 401, 403. Phrases that hold a "no" or a "without" themselves ("no authentication", "without a login") are looked at without those words.
- When a text has phrases of both kinds, take the narrower one.
- The same for `SIGNED_IN_WORDS` and `says_across_accounts`.
- A test with the sentences of the table.

A row that loses the statement moves down among those of its severity. That is the safe side.

### 2. Ruling out one advisory makes the package impossible to export

`crates/server/src/release_gate/contradictions.rs:213` (`upgrades`).

Two advisories of lodash 4.17.0, fixed in 4.17.21 and in 4.18.0. The reviewer rules the second out as a false positive, which is a normal decision. The name of the fix comes from the saved group and still says 4.18.0. "What to do" is worked out from what is left and says 4.17.21. The gate refuses:

`the fix is named "Upgrade lodash from 4.17.0 to >= 4.18.0" and its text says 4.17.21`

The message says nothing the operator can do. The only way round is to split the fix off under another name, which nobody can guess. The same refusal comes from:

- a name the reviewer gave when splitting the fix ("Upgrade lodash to 4.18.1"),
- a saved inspection whose stored name has another version than the text has now.

In 350 random packages with random decisions this was the most frequent refusal of the new checks (8).

**Smallest repair:** write the name of an upgrade from the same facts as "What to do" when the package is made, unless the reviewer named the group. A name a person wrote is never compared. Then the check can only find faults of the engine, as the design page says it should.
