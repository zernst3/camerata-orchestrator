# Questions from the cases of batch 09

Status: open questions for the owner, written with the cases of batch 09 (Python, Django, FastAPI and
Flask) on 2026-12-26. No rule was changed. Each part names the rule, the sentence, why it is a question
and what I would propose. Every rule of the batch has a case. The last part is about the test tool.

## Rules

### 1. PYTHON-NO-BARE-EXCEPT-1: low and medium are hard to tell apart

- "This third fault is high when a payment or an order is lost for good that way, medium when the app
  then does the wrong thing and low otherwise."

**Why:** the third fault is a step that failed and that the app calls done. So the app always says
something wrong, and a reader can call that "the wrong thing" each time. The text gives no example for
low. The first two faults (a bare `except:`, an error that is dropped with no trace) have no severity.

**Proposal:** "medium when the app or a person then acts on it, such as a parcel sent to the old
address, and low when only the screen is wrong until the next visit". And one severity for the first
two faults.

**In the cases:** `order-not-written` is high. `heart-not-kept` is low: a favourite is shown as saved
and is gone at the next visit, and nothing else in the app acts on it. If a run rates it medium, the
sentence is the more likely reason, not the model.

### 2. PYTHON-EXPLICIT-IMPORTS-1: the severities stand only in a comment

- "It is a small fault of upkeep. It weighs more only where the code shows that an imported name
  replaces another one that the file uses".
- The comment beside `max_severity`: "Medium is for the case that the code shows: an imported name
  replaces another one that the file uses."

**Why:** the model reads the directive and not the comment. The directive never says low or medium. I
read the two together as low for the plain import and medium for the replaced name.

**Proposal:** "It is low, and medium where the code shows that ...".

**In the cases:** `names-apart` is low, `rate-replaced` is medium.

### 3. PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1: the main faults have no severity

- "That one is low, and medium when a write that the project really makes can break it."

**Why:** the sentence covers only a rule of a field that no migration creates. The faults the rule is
named for have none: a missing column, on which every query fails, and migration files that are kept
out of the repository.

**Proposal:** high for a field or a table that no migration creates, medium for files that each
environment makes for itself.

**In the cases:** the pair is about the one fault with severities, a `UniqueConstraint` that no
migration creates.

### 4. PYTHON-FASTAPI-PYDANTIC-MODELS-1: a range, and faults that belong to other rules

- "It is high or critical when the answer gives the caller a password hash, a token, another secret or
  private data they must not see, or when the body lets the caller set a price".
- An answer with such a field and a body that is written whole to a record are left to
  ARCH-RESPONSE-FIELD-PROJECTION-1 and ARCH-BOUNDARY-VALIDATION-1 where those are in the list.

**Why:** nothing says when it is high and when critical, and every other fault of the rule has no
severity. Both neighbours are normally in the list. So a real inspection reports under this rule only
a body that is used unchecked and not written whole, and the text names no severity for most of those.

**Proposal:** one severity for the exposed secret, and medium for the unchecked body.

**In the case:** a password hash in an answer, at least high. The rule is proven alone, so it reports
the answer itself, as `ARCH-SERVER-AUTHZ-1/plan-not-asked` does.

### 5. PYTHON-FLASK-APP-FACTORY-1: a note without a severity

- "Only a mix in one service is worth a note".

**Why:** the text names no severity, and the rule is of the kind `decision`, whose options are all
right. The only fault is described inside the default option. I don't know whether the finder files the
mix as a problem or only notes it as information. No paid run was made.

**Proposal:** a marked option for the mix with the kind `decision_with_floor`, and "low, and medium when
the missing routes are ones that somebody calls".

**In the case:** no severity is expected. If a run doesn't find the mix, look here first.

### 6. Rules that name one severity for one of their faults

- PYTHON-DJANGO-CSRF-AUTH-1: "It is critical when private data can be read or changed without a login."
  A change that checks no CSRF token has none.
- PYTHON-FLASK-ERROR-HANDLERS-1: "All of these are of medium severity at most." Nothing says when it is
  low.
- PYTHON-FASTAPI-AUTH-DEPENDENCY-1 and PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1 say "critical" for private
  data. A protected endpoint whose data isn't private, or a change that harms nobody, has none.

The three rules for the login (Django, FastAPI, Flask) have a limit in a field, `min_severity = "medium"`.
The model reads it as "Severity: at least medium", and the engine applies it. So these faults are never
low, but nothing says when they are medium and when high.

**Proposal:** medium for the missing CSRF check, which agrees with the limit, and high where it moves money
or changes an account.

**In the cases:** one case for each rule, with the one severity that the text names.

### 7. Rules that name no severity in their text

- PYTHON-FASTAPI-DI-SESSION-1 has none at all.
- PYTHON-TESTING-FILE-NAMING-1 and PYTHON-TESTING-FIXTURES-CONFTEST-1 have only a limit, `max_severity =
  "medium"`, which the engine applies.

**Proposal:** medium for a session that all requests share or that nothing closes, low for one test that
never runs or that leaves something behind.

**In the cases:** one case each and no expected severity, so only the finding is proven.

## The test tool

- `an_inspection_of_the_case_selects_its_rule` scans the cases one after the other. With 57 rules it took
  almost 90 seconds on four cores, and 292 rules would take more than seven minutes. Scanning them side by
  side would bring that down. For this batch I ran the same test in four parts at once, each with a share
  of the case folders. Together they covered every case.
