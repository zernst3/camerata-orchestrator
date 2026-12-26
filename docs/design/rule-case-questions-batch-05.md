# Questions from the cases of batch 05

Status: open questions for the owner, written on 2026-12-26. No rule was changed. Each part names the
rule, the sentence, why it is a question and what I would propose. The defaults that I took are at the
end. All twelve rules have a case, and an inspection selects each of them by itself.

## Severities

### 1. ARCH-STATUS-TRANSITION-1: "high" stands only in a comment of the file

- The comment above the bounds: "a status that moves money or access is at the top, a status that only
  sorts a list is at the bottom".
- The directive names one severity, "at low", for a status copied out of an older event.

**Why:** the directive is the text of the rule and it doesn't say how serious its own main example is,
a refunded order set back to paid.

**Proposal:** put the sentence into the directive: "It is high when the status moves money, goods or
access, and low when it only sorts a list."

**In the cases:** `moved-on-the-tablet` expects at least high, from the comment. If a run says medium,
look at this question before the case or the model gets the blame. `membership-from-stripe` is low, from
the directive.

### 2. ARCH-JOB-SAFE-RERUN-1: from medium to high, and no word on which is which

- `min_severity = "medium"`, `max_severity = "high"`. The directive names neither.

**Why:** the file allows two severities and describes no situation for either, so a pair would be my
opinion.

**Proposal:** the sentence of its neighbour ARCH-WEBHOOK-EVENT-DEDUP-1: "It is high when money, credit
or goods go out twice, and medium otherwise."

**In the cases:** one case, a month's rent that is added twice, with no severity in the key.

### 3. ARCH-MULTI-WRITE-ATOMIC-1: the same

- `min_severity = "medium"`, `max_severity = "high"`. The directive names neither.

**Proposal:** "It is high when the half that is saved concerns money, stock or access, and medium
otherwise."

**In the cases:** one case, an order saved without its items, with no severity in the key.

### 4. ARCH-REFUND-AUTHORIZATION-1 and ARCH-SERVER-COMPUTED-AMOUNT-1: high comes only from the floor

- `min_severity = "high"` in both files. Neither directive names a severity.

**Why:** the app raises a lower answer to the floor. "At least high" in the key therefore says little
about what the AI itself understood.

**Proposal:** nothing has to change in the rules. Read the severity of these two cases as a check of
the floor and not of the text.

**In the cases:** one case each, at least high.

### 5. SEC-CSRF-SERVER-RENDERED-FORMS-1: only the weak forms have a severity

- "it is a low finding at most" (SameSite=Lax or Strict is the only protection) and "A sign-in or
  sign-out form without protection is low at most too."

**Why:** the plain fault, a changing form that any other site can send, has no severity. A pair needs
both ends.

**Proposal:** "It is high when the request moves money, deletes data or changes how a user signs in,
and medium otherwise." A pair is then easy: the same form with a Lax cookie and with SameSite=None.

**In the cases:** one case, the plain fault with SameSite=None, with no severity in the key.

### 6. SEC-NO-COMMAND-INJECTION-1: "high or critical", and "usually lower"

- "Whoever controls the value can run their own commands on the server, which is high or critical."
- About a value that begins with a dash: "that is a fault of its own and usually lower".

**Why:** nothing tells high from critical. "Usually lower" names no severity, so a mild case couldn't
say what it expects.

**Proposal:** "critical when anyone can send the value without signing in, otherwise high", and
"medium" in place of "usually lower".

**In the cases:** one case, at least high.

### 7. ARCH-PAYMENT-RECONCILIATION-1: "at least medium" with nothing above or below

- "It is at least medium when the wrong state can cost money, leave a paid order unfulfilled, ship an
  unpaid one or give or take away access wrongly."

**Why:** the text doesn't say when it is high. The floor of the file is medium as well, so the
sentence never separates two situations.

**Proposal:** name one situation for high, such as a paid order that nobody hears of.

**In the cases:** one case, at least medium.

## Where a fault is reported

### 8. ARCH-PAYMENT-RECONCILIATION-1: no place for something that is missing

The fault is that no later change ever reaches the stored state. The text names no place for it: the
handler of the webhook, the function that stores the state or the check that trusts it.

**Proposal:** "The finding stands at the code that stores the state."

**In the cases:** the key accepts the webhook with its storing function, and the check of the access.

## Defaults I took

- **Pairs with the fault in two places of the same code.** In the pairs of ARCH-IDEMPOTENCY-KEYS-1,
  ARCH-STATUS-TRANSITION-1, ARCH-WEBHOOK-EVENT-DEDUP-1 and SEC-NO-DISABLED-TLS-1 the app contains both
  situations. Each case breaks one of them, and both cases share the same `right`.
- **ARCH-WORKFLOW-ONE-PATH-1** names one severity ("It is high when that is a check on money, stock or
  access"), so it has one case, exactly high.
- **ARCH-REFUND-AUTHORIZATION-1** plants the second fault of the rule, a credit the app keeps itself
  and doesn't compare with what was paid. The first one, a refund of a stranger's order, touches
  ARCH-FETCH-THEN-AUTHORIZE-1.
- **More than one code file** where the answer has to follow from the code: models and migration for the
  refund, the tables for the status, the hourly job for the look-alike of the payment state.
- **Versions** of the libraries are the current ones of their registries on 2026-12-26.

## The tool

No fault found. The test `an_inspection_of_the_case_selects_its_rule` alone takes over two minutes; the
others take seconds. While writing, `-- --skip an_inspection_of_the_case` is enough.
