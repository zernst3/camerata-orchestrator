# Second reader's review of batch 09

Read on 2026-12-26 at `1f39c18ac` of `claude/rule-cases-09`. The batch has 12 rules with 15 cases. **10
cases are right, and 5 need a correction.** There are 5 mistakes: 4 in the code of the apps and 1 in a
comment. Two of them stand in both cases of PYTHON-NO-BARE-EXCEPT-1.

I ran the code and didn't only read it: every app with the pinned versions, the Django, Flask and FastAPI
apps on PostgreSQL 16, both twins each. All pinned versions exist. The planted fault showed itself and
was gone in the corrected twin, with two exceptions that I only read: the failed write in
PYTHON-NO-BARE-EXCEPT-1 and the booking page of the sauna, where I tried the missing constraint directly
on the database.

All corrections below go into **both twins**, because the mistake stands in both. No key needs a change.
I tried the four corrections to the code on a copy of the app. I didn't run `prove_rule_cases` with them.

## Cases that are right

- PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1, `bench-looked-up-first`
- PYTHON-DJANGO-MIGRATIONS-CHECKED-IN-1, `bench-left-to-the-database`
- PYTHON-EXPLICIT-IMPORTS-1, `names-apart`
- PYTHON-EXPLICIT-IMPORTS-1, `rate-replaced`
- PYTHON-FASTAPI-AUTH-DEPENDENCY-1
- PYTHON-FASTAPI-DI-SESSION-1
- PYTHON-FLASK-APP-FACTORY-1
- PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1
- PYTHON-TESTING-FILE-NAMING-1
- PYTHON-TESTING-FIXTURES-CONFTEST-1

## Cases that need a correction

Paths are below `crates/cli/tests/fixtures/prove-rule/cases/`.

### 1. PYTHON-NO-BARE-EXCEPT-1, both cases: the order is confirmed before it is saved

- **Where:** `<case>/{fault,right}/maple-row-bakery/bakery/main.py`, line 32, with the dependency
  `connection` (line 73).
- **What is wrong:** the login check has already run a query on the connection, so a transaction is open.
  `conn.transaction()` in `write_order` and `write_favourite` is then only a savepoint. The real commit
  comes when the pool takes the connection back, at the end of the dependency.
- **Why:** FastAPI's documentation (Dependencies with yield, "Early exit and scope"): "Normally the exit
  code of dependencies with yield is executed after the response is sent to the client." So the customer
  gets 201 and the confirmation email goes out while nobody else can see the order. When the commit then
  fails, the order is lost, also in the corrected twin. That is the damage the planted fault stands for,
  by another way, so the corrected twin isn't clean.
- **Seen:** at the moment the 201 went out and while the email was being sent, a second connection counted
  0 orders. Afterwards it counted 1.
- **Correction:** line 32 becomes

  ```python
          DATABASE_URL, min_size=2, max_size=10, kwargs={"row_factory": dict_row, "autocommit": True}
  ```

  `conn.transaction()` is then a real transaction that commits at the end of its block. With this line the
  second connection counted 1 order when the 201 went out.

### 2. PYTHON-NO-BARE-EXCEPT-1, both cases: a comment speaks against the severity "low"

- **Where:** `<case>/{fault,right}/maple-row-bakery/bakery/main.py`, line 128: "The heart beside a loaf.
  Favourites stand first in the customer's own list."
- **What is wrong:** the key of `heart-not-kept` allows at most low, because "nothing else in the app acts
  on it". The comment names a part of the app that does: the order of the customer's list.
- **Why:** the rule says "medium when the app then does the wrong thing and low otherwise". A list in the
  wrong order is the wrong thing, so a reviewer who rates this medium has read the text correctly, and the
  key would count it as a mistake.
- **Correction:** the comment becomes `"""The heart beside a loaf."""`, in all four files, so that the pair
  stays the same code. Question 1 of the batch is still a good one without it.

### 3. PYTHON-FLASK-ERROR-HANDLERS-1: a reservation given back twice frees its places twice

- **Where:** `{fault,right}/skerry-light-tickets/tickets/api.py`, `give_back`: line 199 in `fault`, line
  205 in `right` (`db.session.delete(reservation)`).
- **What is wrong:** two requests for the same code can both read the reservation. The second `DELETE`
  finds no row, for which SQLAlchemy only gives a warning, and the places are added a second time.
- **Why:** this is a second real fault, under ARCH-ATOMIC-UPDATE-1: "A value that several requests can
  change at the same time (a balance, stock, seats, credits, a usage limit) is checked and changed in one
  step in the database."
- **Seen:** a slot of 10 places, 4 of them reserved. Two requests at once both got 204, and the slot then
  had 14 places left.
- **Correction:** import `delete` from `sqlalchemy` (between `UniqueConstraint` and `select`) and replace
  the line with

  ```python
      gone = db.session.execute(delete(Reservation).where(Reservation.code == reservation.code))
      if gone.rowcount == 0:
          raise Refusal(404, "You have no reservation with this code")
  ```

  The same two requests then got 204 and 404, and 10 places were left.

### 4. PYTHON-FASTAPI-PYDANTIC-MODELS-1: the pattern for the grade checks nothing

- **Where:** `{fault,right}/overhang-climbing/overhang/main.py`, line 28:
  `grade: str = Field(regex=r"^[3-9][abc]?\+?$")`.
- **What is wrong:** SQLModel 0.0.52 with Pydantic 2.14.4 takes the argument `regex` and doesn't apply it.
  The pattern is missing from the model's JSON schema too.
- **Why:** the code claims a check that doesn't happen, in the rule whose first fault is an unchecked body.
  A reviewer who knows this can report it, and rightly so.
- **Seen:** `POST /routes` with the grade `99` was answered with 201, and the route was saved.
- **Correction:** `grade: str = Field(schema_extra={"pattern": r"^[3-9][abc]?\+?$"})`. The grade `99` is then
  refused with 422, and `6a+` is still accepted.

### 5. PYTHON-DJANGO-CSRF-AUTH-1: the admin can't open

- **Where:** `{fault,right}/rookery-lane-plots/allotments/settings.py`, line 37, in `TEMPLATES`.
- **What is wrong:** `APP_DIRS` is missing, so Django looks for templates only in the project's own folder
  and doesn't find those of `django.contrib.admin`, which `urls.py` serves under `admin/`.
- **Why:** Django's documentation of the setting: "Default: False. Whether the engine should look for
  template source files inside installed applications."
- **Seen:** `/admin/login/` answered 500 (`TemplateDoesNotExist: admin/login.html`).
- **Correction:** add `"APP_DIRS": True,` below the line with `"DIRS"`. The page then answered 200.

## The questions file

Questions 1 to 5 and 7 are real, and their proposals fit the rules' texts. Two remarks:

- **Question 1:** its sentence "nothing else in the app acts on it" isn't true yet. It is after correction 2.
- **Question 6:** it says that a change without a CSRF check has no severity. The text names none, but
  PYTHON-DJANGO-CSRF-AUTH-1 has `min_severity = "medium"`, and so have PYTHON-FASTAPI-AUTH-DEPENDENCY-1 and
  PYTHON-FLASK-AUTH-ON-PROTECTED-ROUTES-1. The proposal (medium, and high where it moves money or changes an
  account) agrees with that limit. The question should name it.

## What I didn't check

- No model has read the cases, so nothing here says how a real run rates them.
- The HTML templates aren't in the cases. I replaced them or stopped at the missing template.
