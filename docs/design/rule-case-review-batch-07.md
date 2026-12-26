# Review of the rule cases, batch 07

A second reading of the 21 cases on `claude/rule-cases-07` at `d8732c238`, by the brief for second
readers. 12 cases are right and 9 need a correction. No correction moves a planted fault. File names are
relative to the folder of the case, below `crates/cli/tests/fixtures/prove-rule/cases/`.

What was run: all 12 tests of `prove_rule_cases` with the rules of the batch off the list (passed),
`terraform validate` with Terraform 1.17.3, aws 6.75.0 and azurerm 5.16.0 on both twins of the eight
Terraform cases (valid), a strict type check of the lettings app in all four versions, the builds and
tests of the four other JavaScript and TypeScript projects (on the `fault` side), ruff on the three Python
projects and mypy on the portal. The tests and migrations of Millrace and Copperline ran against a real
PostgreSQL 16. Not run: the workflows themselves, anything against AWS or Azure, and the two Prisma
commands that delete data (`db push --accept-data-loss`, `migrate reset --force`), whose flags were only
looked up in the help of Prisma 7.10.1.

## Cases that are right

- `ARCH-NO-SECRETS-IN-URL-1/kept-for-a-week`: right.
- `ARCH-NO-SECRETS-IN-URL-1/kept-for-a-decade`: right.
- `CICD-LEAST-PRIVILEGE-TOKEN-1`: right.
- `CICD-NO-SECRETS-ON-FORK-PR-1/answers-with-a-comment`: right.
- `CICD-NO-SECRETS-ON-FORK-PR-1/answers-and-keeps-a-chart`: right.
- `CICD-PIN-THIRD-PARTY-ACTIONS-1`: right. The commit id is that of v5.1.0 on the publisher's release page.
- `IAC-TERRAFORM-ACCESS-LOGGING-1/purpose-not-stated`: right.
- `IAC-TERRAFORM-ACCESS-LOGGING-1/serves-the-clients`: right, as long as the question on medium stays open.
- `IAC-TERRAFORM-DELETION-PROTECTION-1/nothing-about-its-use`: right.
- `IAC-TERRAFORM-DELETION-PROTECTION-1/holds-this-summers-guests`: right.
- `IAC-TERRAFORM-ENCRYPTION-AT-REST-1/stops-and-departures`: right.
- `IAC-TERRAFORM-ENCRYPTION-AT-REST-1/names-and-seats`: right.

## Cases that need a correction

### `ARCH-NO-STORE-SENSITIVE-RESPONSES-1/copy-in-the-browser` and `/copy-at-the-cdn`

- File and line: `{fault,right}/fernhill-physio/portal/main.py:58`.
- What is wrong: the connection comes from a dependency with `yield`, and the pool commits when that
  dependency ends, which is after the answer was sent. A sign-in, a changed setting and a cancelled
  appointment are reported as done before they are saved. This is a second real fault in both twins. The
  rule of the case is not touched by it.
- Why: FastAPI's documentation of `Depends`: with the scope "request", the default, the dependency ends
  "after the response is sent back to the client". Tried with a database that refuses the commit of the new
  session: the app answers 204 with the session cookie, and no session exists.
- Correction, in both twins of both cases (the scope exists since FastAPI 0.121, and the case asks for
  0.135):

  ```python
  Db = Annotated[Connection[DictRow], Depends(connection, scope="function")]
  ```

  Tried: the refused commit is answered with 500 and no cookie. Without the refusal the sign-in and `/me`
  work. mypy and ruff pass.

### `CICD-PRIVILEGED-DEPLOY-GATE-1`

- File and line: `{fault,right}/copperline-cycles/.github/workflows/workshop.yml:67`, `environment: production`.
- What is wrong: the planted fault is a step that deletes data "with nobody asked", and the file leaves
  open whether somebody is asked. The environment can have required reviewers. An inspector that answers
  "not determined" follows the rule, and the key counts that as a miss.
- Why: the rule lists as correct "a named environment, whose reviewers the file can't show", and says
  "Whether an environment has required reviewers, [...] are settings that the files don't show."
- Correction: delete line 67 in both twins. The name of the job, its `concurrency` group and the branch
  still say that this is production. `environment: preview` can stay.

### `CICD-NO-SECRET-LOGGING-1/rehearsal-system`

- File and line: `fault/rookstreet-watch/.github/workflows/watch.yml:51`, the address of the staging API.
- What is wrong: the key demands exactly medium, but the files don't say what the token opens. The README
  speaks of "the bookings of the day" and of a person on duty who gets a mail, so the bookings on staging
  can be taken for real ones. Then critical is the right rating, and the key calls it wrong.
- Why: "It is critical when the secret belongs to a production system or opens private data".
- Correction: put `# The bookings on staging are invented and made new every night.` above line 51, in
  this `fault` only. The live case and both `right` sides stay as they are, so the pair still differs
  only in what the severity rests on.
- The second correction is the next point.

### `CICD-NO-SECRET-LOGGING-1/rehearsal-system` and `/live-system`

- File and line: `{fault,right}/rookstreet-watch/.github/workflows/watch.yml:27`, `uv run pytest`, and
  `{fault,right}/rookstreet-watch/pyproject.toml`.
- What is wrong: the step fails with `ModuleNotFoundError: No module named 'watch'`. The project has no
  build system, so uv doesn't install it, and pytest puts only `tests/` on the path. The job `image`
  waits for this one and never runs.
- Why: pytest's default import mode, `prepend`, adds the first folder without an `__init__.py` above the
  test file, which is `tests/`, and not the folder it was started in. Confirmed by running it.
- Correction: add to `pyproject.toml`, in both twins of both cases:

  ```toml
  [tool.pytest.ini_options]
  pythonpath = ["."]
  ```

  With it the tests pass.

### `CICD-SECRETS-VIA-SECRETS-STORE-1/handed-to-every-job` and `/written-into-the-file`

- File and line: `.github/workflows/concerts.yml`, `uv run pytest` (line 51 in `fault`, 50 in `right`), and
  `pyproject.toml`, all in `{fault,right}/millrace-concerts/`.
- What is wrong: the same as above, here with `No module named 'millrace'`. The job `online` waits for the
  tests, so this project never deploys.
- Why: as above, confirmed by running it.
- Correction: the same three lines in `pyproject.toml`, in both twins of both cases. With them the 7 tests
  pass.

### `IAC-TERRAFORM-DATABASE-EXPOSURE-1/whole-of-azure` and `/whole-internet`

- File and line: `{fault,right}/lanternfish-swim-school/infra/main.tf:189-190`, `20.13.176.42`.
- What is wrong: this is a real address. The block 20.0.0.0/11 belongs to Microsoft, whose cloud uses it.
- Why: the first brief wants every value invented and of no real service. It also weakens the look-alike:
  an inspector that knows the block can say that the address belongs to Azure and not to the accountant.
- Correction: `203.0.113.42` in both lines, in both twins of both cases. RFC 5737 keeps 203.0.113.0/24 for
  examples.

## The questions file

- `IAC-TERRAFORM-ACCESS-LOGGING-1`: a real question, and the proposed sentence is right.
- `CICD-NO-SECRET-LOGGING-1`: a real question. The proposal settles only the half about production. A
  token that ends with the run and opens private data on another system still fits critical and medium.
  Better: "medium for a token that ends with the run, belongs to no production system and opens no private
  data, in a log that only the team can read".
- `CICD-SECRETS-VIA-SECRETS-STORE-1`: a real point, and keeping the pair is right.
- `CICD-PRIVILEGED-DEPLOY-GATE-1`: a real question, and the proposal is right. One more belongs beside it:
  the text doesn't say what a named environment means for a step that deletes data (see the correction).
- `CICD-NO-SECRETS-ON-FORK-PR-1`: a real question, and the proposal is right. GitHub's page confirms the
  default for public repositories and says that an `issue_comment` workflow which runs a fork's code "is
  vulnerable in the same way".
- Rules that name no severity: right.
- The size test and `.yml` files, and the lockfiles: both real, and the defaults are right.
