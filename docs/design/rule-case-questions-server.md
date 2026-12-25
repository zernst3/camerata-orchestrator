# Questions from the cases for the server rules

Status: open questions for the owner, written with server batch 1 on 2026-12-24. No rule was changed.
Each part names the rule, the sentence, why it is a question and what I would propose. The last
part is about the test tool.

**State after PR 1823:** the owner has answered the questions about severities, and the rule files hold
the answers. The keys quote the new sentences. The points below are kept as they were asked.

## Rules

### 1. ARCH-SERVER-AUTHZ-1 and ARCH-SERVER-ENFORCED-RULES-1 disagree about a paid feature

- ARCH-SERVER-AUTHZ-1: "medium when only a feature of a paid plan is open".
- ARCH-SERVER-ENFORCED-RULES-1: a plan limit is its first example, and "It is high when the skipped
  rule is worth money".

**Why:** the same gap, a server that doesn't look at the plan, is medium under one rule and high under
the other. Which one files it then decides whether the owner reads it closely. The second rule leaves
"who may do an action" to the first, but a plan is both.

**Proposal:** a plan or its limits always belong to ARCH-SERVER-ENFORCED-RULES-1, and the part about
the paid plan leaves ARCH-SERVER-AUTHZ-1. Or both name the same severity.

**In the cases:** each follows its own rule's text: `plan-not-asked` is medium, `paid-room` is high.

### 2. ARCH-SERVER-ENFORCED-RULES-1: little room is left for medium

- "It is high when the skipped rule is worth money or harms other users, and medium otherwise."
- Not a fault: "a rule whose skipping touches nobody but the user".

**Why:** medium is only what touches others and doesn't harm them. Code rarely shows that difference.

**Proposal:** one example for medium in the text, such as a house limit on the number of entries in a
shared list that nobody pays for.

**In the cases:** `house-rule` is such a limit. It keeps the reading of the hosts short, who look at all shelves
before they plan a round. A page that all members use could rightly be called high.

### 3. ARCH-FETCH-THEN-AUTHORIZE-1: the directive names no severity

- Only the field `min_severity = "high"` says something.

**Why:** the text doesn't decide when another customer's record is critical. The other rules about
access do.

**Proposal:** "critical when contact, payment or health data can be read or records can be deleted
in this way, and high otherwise", or a sentence that it is always high.

**In the case:** one case, no pair, `lowest_severity = "high"`. High and critical both pass.

### 4. ARCH-RESPONSE-FIELD-PROJECTION-1: the milder half has no upper end

- "It is high at least when the field is a password hash, a token or another secret, or private data of
  another person, and never below medium for an internal note, score or price."

**Why:** both halves name a lowest severity and none a highest. An internal price that is rated high
or critical doesn't break the text.

**Proposal:** "medium for an internal note, score or price".

**In the cases:** `internal-price-in-the-page` has `lowest_severity = "medium"` and no highest one, so
it doesn't catch a rating that is too severe. When the text is settled, one line in its key is enough.

### 5. ARCH-BOUNDARY-VALIDATION-1: no severity for an ordinary unchecked value

- "It is the same fault, and high, when the whole body is written to a record [...] that has fields the
  caller must not set, such as a price or `is_paid`."

**Why:** this is the only severity in the text, and the rule has no `min_severity`. A negative
quantity that is stored, or a text where a number belongs, may be anything.

**Proposal:** "medium otherwise". Then the rule can have a pair.

**In the case:** one case, the whole body, with `high` as the lowest and the highest severity.

### 6. ARCH-REQUEST-DATA-ISOLATION-1: high and critical overlap

- "It is critical when the code shows that one person's private data or sign-in token can reach another
  person, high when the data says who is signed in, what they may do or anything private".

**Why:** a shared variable that says who is signed in is there to load that person's data. So the code
nearly always shows both, and high is left for almost nothing.

**Proposal:** say that a shared signed-in person is critical when any handler reads data by it after
waiting for something, and high when it only decides what a person may do.

**In the cases:** the pair takes the two ends, critical and medium, so it doesn't depend on this.

### 7. ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1: a contact detail that is also the login

- "It is critical when a forged event can bring a product, access, credit, money or an account and high
  otherwise." The comment in the rule's file says that a contact detail is not critical.

**Why:** when the address is the one people sign in with, a forged change of it brings the account.
The comment is not part of what the AI reads.

**Proposal:** add "also when it changes the address that someone signs in with" to critical.

**In the cases:** `contact-changed` writes only the address and the phone number for invoices.

## The test tool

1. **The count of a pair looks in one direction.** `a_pair_of_cases_is_the_same_code_with_another_severity`
   counts only the lines of the first case, by name, that the second doesn't have. A pair in which
   the first case only lacks a line counts 0 and is refused. With other names it passes. This happened
   with ARCH-SERVER-AUTHZ-1. Proposal: count both directions and require at least 1 in sum.
2. **A line that stands elsewhere in the file is not counted.** Both comparisons use the set of lines,
   so a second `@login_required` is no difference. Proposal: a real line diff.
3. **A pair shares one `right`.** When the difference is something that the fix doesn't touch, such as a
   login or what a page shows, the fix of the milder case also changes that. It is so in
   `contact-changed`, `house-rule`, `internal-price-in-the-page`, `suggested-by-a-member`,
   `leaflet-for-members` and `totals-shared`. Each `right` is correct code, so the judgement stays valid. It
   is only not the smallest fix. The keys of these cases say so where it matters.
4. **The list of giveaway words holds "atomic".** So no case can use Django's `transaction.atomic()`,
   which is ordinary code. The Django cases here use a conditional update. Proposal: allow the
   word directly behind `transaction.`.

## Defaults I chose

- The repositories have names of invented companies without `acme-` in front, to vary the apps.
- Where the text names exactly one severity, the key states it as the lowest and the highest one.
- Where a pair is possible with three severities, it takes the mildest and the most serious one.
- In the pairs about a login, `right` is open to everyone, so that a login is never the fix.
