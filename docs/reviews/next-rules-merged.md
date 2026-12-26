# Review of the 21 merged severity sentences

Read at efa157f84 (`brief/next-rules-written-in`) against `docs/design/next-rules/decided/MERGED.md`. No rule was changed. All
wordings are proposals. The wider review (limits, sample, length, the six new rules) is in
`docs/design/next-rules/decided/REVIEW-MERGED.md` on the same branch.

**Result.** No severity is lower without a decision. Three rules are higher without one (1 to 3). One goes against the reason of its
decision (4) and one is unclear (5). The other 15 rules are fine. No merged text names a severity outside its `min_severity` or
`max_severity`, and none of the 20 rules loses a severity to its `deviation_ceiling`.

## The real points

### 1. SEC-CSRF-SERVER-RENDERED-FORMS-1 (entry 4)

- **Old:** "When that is the only protection and no GET handler changes data, it is a low finding at most: a page on a sibling
  subdomain can still send the request." and "A sign-in or sign-out form without protection is low at most too."
- **Decided (3.28):** "It is high when the request moves money, deletes data, gives rights or changes an account or how a user signs
  in, and medium otherwise."
- **Merged:** the decided sentence, and "When that is the only protection, the fault stays, because a page on a sibling subdomain can
  still send the request. A sign-in or sign-out form without protection is a fault too."
- **What is wrong:** 3.28 speaks of the list of actions and not of the cookie. A form behind a SameSite=Lax or Strict cookie rises
  from low to medium or high. The condition "and no GET handler changes data" is gone. A reader has to guess about a sign-in
  form: "how a user signs in" sounds like high. Many healthy apps would get a high finding.
- **Proposal:** "When that is the only protection and no GET handler changes data, it is low, because only a page on a sibling
  subdomain can still send the request. A sign-in or sign-out form without protection is low too."
- **Neighbour:** PYTHON-DJANGO-CSRF-AUTH-1 is never below medium and says that Lax "lowers that risk and doesn't replace the token".
  With the proposal the same cookie counts for more outside Django. That can be right, because Django has the protection on by
  default and the fault is switching it off. The owner should know it, since 3.28 wants both rules to agree.

### 2. SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1 (entry 5)

- **Old:** "Two cases are low at most, because nothing can be read: a literal `*` header sent together with credentials, which
  browsers refuse, and an API that uses only bearer tokens from a header and no cookies."
- **Decided (3.29):** "It is high when a page of another site can read data of a signed-in user, change something in their name or
  read private data of an API that only its network protects, and medium otherwise."
- **Merged:** the decided sentence, and "Two cases are medium, because nothing can be read:" with the same two cases.
- **What is wrong:** the reason argues for low and the sentence says medium. 3.29 gives a severity to the network case and doesn't
  speak of these two.
- **Proposal:** "Two cases are low, because nothing can be read: ..." with the same two cases.
- **Also:** the server sets a finding of this rule that speaks of CORS to exactly medium, upwards and downwards (R2 in
  `crates/server/src/ai_audit/severity_rules.rs`). Neither high nor low reaches the report until that code follows the text.

### 3. ARCH-RESOURCE-LIFECYCLE-1 (entry 6)

- **Old:** "A file in Python that nothing refers to any more, such as `open(path).read()`, is low at most, because the usual
  interpreter closes it at once."
- **Decided (3.58):** "It is high when each request or message leaves a process, a connection or an open file behind on its ordinary
  path, and medium otherwise."
- **Merged:** the decided sentence, and "A file in Python that nothing refers to any more, such as `open(path).read()`, is a fault too
  and medium, although the usual interpreter closes it at once."
- **What is wrong:** 3.58 rates files that stay open, and this one closes at once. The form is common and would be reported too
  loudly. Inside a request handler the two sentences also compete: high by the first and medium by the second.
- **Proposal:** "A file in Python that nothing refers to any more, such as `open(path).read()`, is a fault too but always low, because
  the usual interpreter closes it at once."

### 4. ARCH-EXACT-DECIMALS-1 (entry 1)

- **Old:** "A column that holds money that is charged, paid, owed or summed in such a type is high at least."
- **Decided (3.20):** "It is high when amounts are compared or added as text or when a sum that isn't rounded to the smallest unit is
  charged, paid out or compared with what was paid, and medium otherwise."
- **Merged:** "It is high when a column keeps money that is charged, paid, owed or summed as a floating-point number, when amounts are
  compared or added as text or when a sum that isn't rounded to the smallest unit is charged, paid out or compared with what was
  paid, and medium otherwise."
- **What is wrong:** the merged text keeps both sentences and lowers nothing that was named. "High at least" left room for critical and
  "high" doesn't, but no text ever said when it would be critical. The reason of 3.20 says that a float column alone isn't high, and the merged
  text says it is.
- **Proposal:** keep the merged text, unless the owner meant the reason of 3.20. In that case take out "when a column keeps money that
  is charged, paid, owed or summed as a floating-point number,". That lowers the column to medium and needs a clear yes.

### 5. JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1 (entry 16)

- **Old, still there:** "The Angular style guide sets no limit, so the length of an expression is no fault and at most a low note when a
  file departs from what the rest of the app does."
- **Decided (3.68):** "It is medium."
- **Merged:** both. The decided sentence stands behind the one real fault, a template expression that sends a request or changes data.
- **What is wrong:** "no fault" and "at most a low note" leave it open whether to report. The reason of 3.68 says no fault. Also
  MERGED.md says that the decided sentence stands before the old one. It stands behind it, which reads well.
- **Proposal:** "The Angular style guide sets no limit, so the length of an expression is no fault."

## Fine

- **2. ARCH-STATUS-TRANSITION-1:** raised by 3.27 as decided. The bracket about late older events and the new sentences agree.
- **3. ARCH-UTC-TIMESTAMPS-1:** raised by 3.59 as decided. Its ceiling is high now, so a departure row isn't cut.
- **7. JAVASCRIPT-ANGULAR-SUBSCRIPTION-CLEANUP-1:** lowered by 3.70 as decided. "No fault" for a single request stands there twice.
- **8. JAVASCRIPT-REDUX-SERIALIZABLE-STATE-1:** lowered by 3.134 as decided. "It is no fault." repeats "Report nothing".
- **9. SUPABASE-REALTIME-PRESENCE-IDENTITY-1:** both sentences agree. Tokens are high in each.
- **10. SEC-NO-UNSAFE-HTML-SINK-1:** both agree. "Medium at least" is covered by the new sentence.
- **11 and 12. ORCH-NEW-PATH-TESTS-1:** both say medium, and the place is clear.
- **13. ARCH-OUTBOUND-TIMEOUT-1:** both agree, because plain `fetch` in Node.js has a limit of minutes, which is low.
- **14. UI-UTC-DATES-1:** "these three faults" are the three above it. The low sentence covers another case.
- **15. JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1:** low for values that stay the same and medium for any other. Nothing is left open.
- **17. JAVASCRIPT-TYPESCRIPT-STRICT-MODE-1:** medium for the two checks and low for any other single one.
- **18. FIREBASE-APP-CHECK-1:** always low, and the new sentence only names the place.
- **19. FIREBASE-RULES-TESTS-1:** always low, and the new sentence only names the place.
- **20. UI-REACT-HOOKS-LINT-1:** low, and the new sentence only names the place.
- **21. TESTING-FILES-FOUND-1:** the severity is unchanged, and the new sentence only names the place.

## Not checked

This is a reading of the texts and of the server's code. No model was run on the merged rules.
