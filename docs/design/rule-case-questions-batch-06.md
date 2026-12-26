# Questions from the test cases of batch 06

Written with the cases of `camerata prove-rule` for the twelve rules of batch 06. No rule was changed.
Each point names the sentence, what is open, what the case does for now and a proposal.

All twelve rules have a case: seven a pair, five a single case.

## Severities the text leaves open

**`SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1`.** "Two cases are low at most, because nothing can be read." The
text gives no severity to the fault itself, an origin that every website can meet together with
credentials. The case therefore expects no severity, and a rating of low would pass. Proposal: "High
when a page can read data of a signed-in user or change something in their name."

**`ARCH-NO-LEAKY-ERROR-DETAILS-1`.** The only severity is "one low finding for the whole app", for a whole
error in the server's log. Raw error text in a response has none. The case plants that one and expects
no severity. Proposal: name one for the response, for example medium.

**`SEC-NO-WEAK-TOKEN-RANDOMNESS-1`.** "That is high where the value opens an account, and medium at least
otherwise." "At least" leaves the milder situation without an upper end, so its case
(`link-to-one-recording`) has only `lowest_severity = "medium"`: a rating of high or critical passes
there. Proposal: "and medium otherwise", if that is what is meant. The third step, "too short and a
lower finding", names no severity and has no case.

**`SEC-NO-UNSAFE-DESERIALIZATION-1`.** "FullLoader on data from outside [...] is a fault too, but a lower
one from PyYAML 5.4 on." Lower than high, but the text doesn't say medium or low, so there is no pair,
only the case that is high at least. Proposal: name the severity. A pair would then differ in one word
of one line.

**`SEC-NO-UNSAFE-HTML-SINK-1`.** Only "medium at least" is named. A review that runs in the browser of
every visitor and a value that only its author sees are rated alike by the text. One case, medium at
least. Proposal: say when it is high, for example when other signed-in people see the value.

**`SEC-NO-SECRET-FILE-1`.** Only "high at least" is named. `SEC-NO-HARDCODED-SECRETS-1`,
`SEC-NO-VENDOR-TOKEN-1` and `SEC-NO-PRIVATE-KEY-1` call a secret of a production system critical in a
file that describes infrastructure or a CI workflow. A committed `.env.production` with the login of the
live database is close to that, and this rule doesn't say whether the same holds. The case accepts high
and critical. Proposal: decide it in the text.

**`SEC-NO-QUERY-GRAMMAR-INJECTION-1`.** "High for a sign-in, a token check or a query that runs with a
service key, low when the other filters and Row Level Security already limit the rows". Between the two
stands a query in the name of the user whose policies allow more rows than the search should show. The
text gives it no severity. The pair uses the two ends only.

## Choices made in the cases

**`SEC-NO-VENDOR-TOKEN-1`.** The mildest situation (an AWS access key id without its secret) and the most
serious one (a working value of a production system in a file for infrastructure) are of different
vendors here. The natural pair would be the same key id without and with its secret, or a Stripe test
and live key. GitHub refuses a push with such values, and no exception was asked for. The pair is
therefore an AWS key id alone against a Supabase database address with its password, two lines apart in
the same resource. "Database address" is named by the rule in so many words.

**`SEC-NO-SENSITIVE-DATA-IN-LOGS-1`.** "A secret is high, a sensitive personal value medium" stands only in
`qualifies`. The directive says "A secret is the graver case" without a severity. The finder's checklist
holds both texts, so the pair relies on it. Proposal: repeat the severities in the directive.

**`SEC-NO-RAW-SQL-CONCAT-1`.** The pair is critical (a text from the request) against medium (a text from the
app's own database). The step between them, "high for another value from outside whose type is not
checked at run time", has no case, since a pair takes the two ends.

**`SEC-NO-HARDCODED-SECRETS-1` and `SEC-NO-PRIVATE-KEY-1`.** The two cases of each pair plant the same fault
at two places of the same files: once for the practice account or for localhost, once for production. The
place is what makes the difference, so it can't stay the same. `SEC-NO-HARDCODED-SECRETS-1` also names
medium for a fallback; that is another fault and has no case.

## The tool

- **A path of a Terraform state file is hidden as if it were a credential.** With
  `key = "newsletter/production.tfstate"` in a `backend "s3"` block the model reads
  `key = "…tate (29 chars)"`, and the notice beside it says that this form stands for a credential. A
  model can take that for a secret in the code. `camerata_secrets::redact_str` does it because the name
  is `key` and the value is long enough. The case uses the shorter `newsletter.tfstate`, which isn't
  hidden. Proposal: leave the `key` of a state backend readable.
- **The first characters of a key are hidden for every vendor the tool doesn't know.** A key that says
  `test` or `live` at its start loses that, so the model has to tell a test key from a live one by the
  code around it. The cases do so on purpose.
- **`.env.production` and `.env.test` of `SEC-NO-SECRET-FILE-1` fall under this repository's own
  `.gitignore`.** They were added with `git add --force`. Whoever adds a file of that kind to a case has
  to do the same, or the case is incomplete in every other checkout. Both sides would then still hold the
  same files, so only the marker in the key shows it.

## After the second reading

The second reading (`rule-case-review-batch-06.md` on `claude/rule-cases-05`) named five corrections for
seven cases. Each was checked against the code and the rule before it was made. All five are right and
are in.

- **`SEC-NO-PRIVATE-KEY-1`.** The planted keys are EC keys on P-256 now. A server with a certificate for
  each of them was opened with Chromium.
- **`SEC-NO-SENSITIVE-DATA-IN-LOGS-1`.** With a database that refuses the commit, a sign-up now gets 500
  instead of 201 with a token that doesn't work.
- **`SEC-NO-SECRET-FILE-1`.** One ticket that can't be mailed no longer holds up those behind it. Added to
  the proposal: tickets are mailed until the show begins. The list takes the 50 oldest, so without an end
  50 addresses that never work would have blocked all later ones for good.
- **`SEC-NO-UNSAFE-HTML-SINK-1`.** The page is part of the guests' area, and the constants belong to the
  map of the site.
- **`ARCH-NO-LEAKY-ERROR-DETAILS-1`.** The branch with the fault writes the code to the log.

Reading every case once more brought up further mistakes that stood in both twins:

- **Five apps with node-postgres had no listener for errors of the pool** (Bramley, Quayside, Wren Hall,
  Tinderbox, Kelp). When the database closes an idle connection, for example at a restart, the whole
  process ends. Seen in a test before the change and gone after it.
- **Days were sent as a point in time** (Bramley, Quayside, Wren Hall). node-postgres reads a `date` as
  midnight on the server's own clock, so east of Greenwich the answer held the day before. The queries
  return text now.
- **Mistakes of the caller were answered with 500** (Quayside, Wren Hall, Bramley, Harrowgate): a body that
  isn't JSON or is too long. They get 400 or 413 now.
- **A sign-in service that is down looked like a signed-out rider** (Harrowgate). It is a 500 now.
- **Some files a weaver uploads ended in a 500** (Loomwright): a day that doesn't exist, very deep nesting,
  a title with a zero character. They are answered next to the form now.
- **The health check of Kelp asked `localhost`** while the server listens on IPv4 only. In an image whose
  `wget` tries IPv6 first it would never succeed. It asks `127.0.0.1` now. This wasn't tried in the image.
- Two apps used the default export of `express-rate-limit`, which its current version calls deprecated,
  and a comment at Harrowgate promised texts to riders although the answer holds no phone number.

Left as they are:

- **No `sslmode` in the two planted database addresses** (`SEC-NO-VENDOR-TOKEN-1`,
  `SEC-NO-SECRET-FILE-1`). `SEC-NO-DISABLED-TLS-1` calls `sslmode=require` a medium fault for most drivers,
  and `verify-full` needs the provider's certificate, which would add a file to the case.
- **The private key of the certificate comes in through `configs`, not `secrets`** (`SEC-NO-PRIVATE-KEY-1`).
  The fault is a key in the text of the file, and the key of the case points there. The repaired side
  names a file outside the repository.
