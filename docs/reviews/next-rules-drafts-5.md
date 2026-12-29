Cloud review (next rules drafts, round 5)
Head: 3ceaf39a509eb10741ae1e000a0111cc9598d863
VERDICT: APPROVE

# Next rules drafts 5

**All four must-fixes are repaired, each in the simple and safe way.** The rule texts, patches and cases are the same as in round 4, where I found them good to go. I found no
sentence that rates a real problem too low in a way that has to stop this round. Three narrow ones stand under "Later".

I read the difference to 34aaf7790 and ran the severity program again with all sentences of round 4 and about 45 new ones. All are made up. No paid call was made.

## The four points of round 4

| Point | Now |
| --- | --- |
| 1. A customer's sentence about something else lowers a leaked session | Repaired (proven). A customer's text never brings such a finding below high, and only raises it when one part of a sentence names the redirect, the harm and the severity |
| 2. "X prevents account takeover, the code ignores X" doesn't count | Repaired (proven). All 84 sentences of mine that claim the harm count now, before 23 didn't. The 11 on "never ends" count as well |
| 3. The word phishing lowers a redirect that hands over the session | Repaired (proven). Only a fake sign-in page does so, and not beside a session, a code, a signature or a click |
| 4. "Only these rate less" leaves two out | Repaired (read). Both are in, with a third one that I had missed. I compared the table with the list of proposals and miss nothing |

**The price** is that some denials now rate too high: "PKCE prevents the recipient from taking over any account" makes a finding critical, as "take over any account" does today. The page
says so and why. I agree: the owner sees a rating that is too high, and nobody sees one that is too low.

**Taking a change out still works** (proven). All 24 orders of the four patches apply, then the last three. The folder with the severity program is then the same as before round 3, byte for byte.
All library patches apply together.

## Later

- **A fake page that needs no password** (proven). "A fake sign-in page behind it can take over an account, **with one tap**", "**opening the link is enough**" and "it passes the e-mail address **and its proof** to a fake page"
  go from high to medium. The list knows "click", "session" and "no password", and not these. *Repair:* add "tap", "is enough" and "passes". Or let only a text that says the visitor types
  something in lower it.
- **A denial that only repeats somebody's claim** (proven). A finding that ends with "The docs claim there is no account takeover" or "The code assumes there is no account takeover" isn't raised.
  The rating of the AI stays, so nothing is lowered. *Repair:* put "claim", "claims", "says", "assumes" and "according" beside "should" and "might".
- **Up for the harmless case** (proven). "A redirect that leaks a token is critical." still lifts "It leaks no token" from medium to critical. That is the safe side.

## For the owner

- **Names of files.** The page now carries my question whether names that give away something sensitive should be high, and leans to yes. So do I. The sentence isn't in the patch yet, so a yes needs
  one more change of the text.
- **"Without authentication" and a plain redirect** stays your decision, and the page now shows it among what gets less strict.
- **A test that fails at random** (from the page, not checked by me): two exports of one report as a workbook can differ in a few bytes, also without this change. The page asks that someone look at it.

## What ran and what didn't

- Ran: all 356 severity tests, which pass, my sentences, and the patches in every order.
- Not run: the whole test suite, and `camerata prove`, which calls a paid model.
