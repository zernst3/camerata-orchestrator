Cloud review (next rules drafts, round 4)
Head: 34aaf77907a7b6ffa2d86fe39ebb81e323bb0b2f
VERDICT: CHANGES

# Next rules drafts 4

**The rule texts are good to go.** I found no new sentence that is wrong or argues with its own rule, and the commands do what the page says.

**The program that sets the severity isn't ready.** Three ways are left in which a real problem is rated too low. In two of them the page
promises the opposite. The last must-fix is one sentence on the page.

I read the difference to d09770a5d, ran the severity program with sentences of my own and tried the commands on PostgreSQL. All sentences
are made up. No paid call was made.

## Must-fix

### 1. A customer's sentence about something else lowers a leaked session (proven)

`severities_for_the_same_harm` in `severity_rules.rs` looks for a harm and a severity in one part of a sentence. It doesn't ask whether that part
speaks of a redirect. The finding is always "The handler is an open redirect to any address" with the harm behind it.

| The customer's text | The harm in the finding | Rated | Ends at |
| --- | --- | --- | --- |
| "A missing cookie flag is low. Redirects go only to our own pages." | Leaks the session cookie | critical | **low** |
| "A cookie banner is low. A redirect is medium." | Leaks the session cookie | high | **low** |
| "A build script that fails is low. Redirects go only to our own pages." | A `javascript:` address runs in the page | high | **low** |
| "The ticket system is low. Redirects have to stay on our own pages." | The login ticket stands in the address | high | **low** |
| "A token in a log is medium. A redirect has to stay on our own pages." | Leaks the session token | high | **medium** |

A severity for a narrow or harmless case also counts for the whole harm. Here the finding leaks the session token to any address:

| The customer's text | Rated | Ends at |
| --- | --- | --- |
| "A redirect with a token to our own pages is low, any other is critical." | critical | **low** |
| "A redirect that hands a token to another app of ours is low." | high | **low** |
| "A redirect that leaks an expired token is low." | high | **low** |
| "Rate a leaked token in a redirect as low if it lives under a minute." | high | **low** |
| "Only redirects free of tokens are low." | high | **low** |
| "Redirects that lose the token are low." | high | **low** |

The page says "In other wordings the finding stays high, the safe side". That isn't so. Only a customer's own rule is concerned, and the start page
doesn't hand one over yet. So nobody is hit today, but the change exists for that day.

**Repair:** take a severity below high only from a part that names the redirect itself and says with a verb that the harm happens ("leaks", "hands over",
"runs"). Any limit in the same sentence, such as "if", "only", "expired", "our own" or "to another", leaves the finding high. The simplest safe way is
to let a customer's text only raise such a finding, as in efac7a37e.

### 2. "X prevents account takeover, the code ignores X" no longer counts (proven)

`is_prevented` in `asserted_words.rs` believes the words "prevents", "stops" and "blocks" when no doubt stands before them. What comes after is only
searched for twelve words such as "but" and "unless". A finding is often written just this way: first what the protection is for, then that it
is missing.

| The finding | Rated | Ends at | With "account takeover" counted |
| --- | --- | --- | --- |
| "The state value prevents account takeover, the callback ignores it." | medium | **medium** | critical |
| "A second factor stops account takeover, this route signs in without one." | medium | **medium** | critical |
| "A session that never ends allows full account takeover." | medium | **medium** | critical |
| "The callback is an open redirect. A signed state prevents account takeover, the callback ignores it." | high | **medium** | high |

These lose it as well:

- "Two-factor sign-in blocks account takeover and is skipped for this address."
- "The signature check prevents account takeover. This route returns before it runs."
- "A signed link prevents account takeover, the link here is unsigned."
- "The team stopped account takeover on the web page and left the phone app open."
- "The reset code can be tried without end, allowing an attacker to take over any account."

Of 84 sentences of mine that claim the harm, 23 no longer count. I looked for hard ones, so this isn't a share of real findings. **It concerns every finding and
not only redirects,** because the minimum by wording uses the same words. The page says "In doubt the words count".

**Repair:** let only "not", "no" and "without" directly before the words deny them. Let "prevents" deny only in the present tense, only when the
finding ends there or the next words say that the protection is in place, and never when the rest says "ignores", "skips", "without", "missing",
"off", "none", "before it runs" or "unsigned". If that list gets long, leave "prevents" out: then a finding is rated too high at times,
and the owner sees it. Take "end" and "ends" out of the words that may stand between "never" and the harm.

### 3. The word phishing lowers a redirect that hands over the session (proven)

`is_where_phishing_ends` holds back only when the finding names a secret from its list. "The session" alone isn't on it.

| The finding | Rated | Ends at |
| --- | --- | --- |
| "The callback is an open redirect that hands the session to any address. Used for phishing, this ends in account takeover." | high | **medium** |
| "The login is an open redirect. One click in a phishing mail is enough for a full account takeover." | high | **medium** |
| "The login is an open redirect. With one phishing mail an attacker takes over any account, no password is typed." | high | **medium** |
| "The login is an open redirect. A phishing mail is enough for account takeover, because the user id and the signature stand in the address." | high | **medium** |

In all four the mail only carries the link, and the takeover comes from the redirect. The page itself gives that reason for other faults.

**Repair:** phishing explains the takeover only when the finding says that the visitor types something into a false page ("fake sign-in page", "enters the
password", "steal the password"). Beside "session", "signature", "one click" or "without a password" the redirect stays high.

### 4. "Only these rate less" leaves two out (read)

The page says of its table "Less strict than today": "Today means the library and the program as they were before round 3. Only these rate less or catch
less than today". Two changes of round 3 are missing there:

- "Without authentication" no longer lifts a plain redirect to high. The proposals mark it as "Severity down" and "Your decision".
- The highest severity of SEC-SIGNIN-RETURN-ADDRESS-EXACT-1 is high.

The owner is asked about the first one in particular. A person who reads only the new page believes that nothing of the kind is left. **Repair:** add both rows, or write
"Of the points on this page only these" with a link to the full list.

## The twelve points

| Point | Is the decision proven? | Marked when less strict? |
| --- | --- | --- |
| 1. Supabase client in Python | Yes. The package of that version has a limit of 120 seconds, tries a read four times and waits 1, 2 and 4 seconds in between | Yes |
| 2. Files in storage | Yes. The policies and the case with names only fit the text | Yes, against the third version |
| 3. Who is online | Yes. The reason against "tells something private" holds | Yes, against the third version |
| 4. Redirect with a takeover | The table of the page is right in the rows I ran. See 3 | Yes, but wider than it says |
| 5. "Any account" | The examples of the page are right. See 2 | Yes, but wider than it says |
| 6. A customer's severity | The examples of the page are right. See 1 | Yes, but wider than it says |
| 7. "Without authentication" | Read, the reason holds | See 4 |
| 8. Pinned actions | Yes. The command works on one line | No need |
| 9. Soft delete | Yes. Without the condition the deleted row changes, with it no row does | No need |
| 10. Realtime payload | Yes. `coalesce(new.id, old.id)` works for insert, update and delete | No need |
| 11. Time zone | Yes, with one exception under "Later" | No need |
| 12. Search path | Read, fine | No need |

**Taking a change out works.** All 24 orders of the four patches apply, and the last three after them in the order of the table. The code of the
engine is then as before round 3. All library patches apply together.

**Tests.** The severity tests ran on 80ac82a47. After it no program code changed on the branch. 2,056 pass and one fails, which is known to
fail only on my machine.

## Later

- **An empty table.** "As long as the dots stand there, PostgreSQL refuses the command" isn't true for a table without rows. There it runs, and no value
  can move. Harmless.
- **Denials that still count.** "It can't be used to take over any account", "Account takeover is not possible" and "is prevented by the state check"
  raise a finding. That is the safe side.
- **Up without a harm.** "A redirect that leaks a token is critical." lifts "It leaks no token" from medium to critical. Also the safe side.

## For the owner

- **Names of files.** A policy that shows only the names of private files is medium. That is right for `12.pdf`. When the names hold
  people or an illness, the list alone tells it. You could add "and high when the names themselves give away something sensitive".
