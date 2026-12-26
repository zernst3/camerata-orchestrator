# Questions from writing the cases of batch 03

No rule was changed. Each entry names the sentence, why it is a question, what the case does now and
what I would propose.

## A rule without a case

### `SQL-AUDIT-COLUMNS-1`

- The sentences: "A choice of the project and no fault by itself" and "Report nothing for the choice of
  columns or their names."
- Why: the rule is a decision with four options, none of them marked as a violation. Every table
  design is right by its own words, and a privileged change without a record is sent to
  `SQL-PRIVILEGED-WRITE-AUDIT-1`. So no code can hold its fault, and a case needs one.
- Now: no case. The rule stays in `without-case.txt`.
- Proposal: let the list of rules without a case take a reason, or leave rules of the kind `decision`
  that say "report nothing" out of what `choose::read_by_the_ai` counts. If such a rule is to be
  proven at all, it needs a case with look-alikes only, which `prove-rule` doesn't know today.

## Severities the AI can't read from the text

The AI gets the title, the directive, the two bounds, the options and when a rule applies. The comments in the
rule's file stay behind. Where a severity stands only in such a comment, the key quotes the comment.

### `SUPABASE-REALTIME-PRESENCE-IDENTITY-1`

- The sentence: "a session also holds the tokens with which others can act as that user, which is the
  worst case and high." Nothing in the directive says what is medium. Only the comment does: "a personal
  field with little value to others sits at the medium floor."
- Why: the comment also says that an email address or a phone number "top out at high", so for these
  two both levels fit, and the AI sees neither sentence.
- Now: a pair. The session itself is high. The mild case sends the time of the last sign-in, which the
  directive names ("sign-in data") and which has little value to others, and expects medium. No case
  sends an email address or a phone number.
- Why the key keeps `highest_severity = "medium"`: the directive calls the session "the worst case and
  high", so a time that lets nobody act as the user is less than that, and the rule's two bounds leave only
  medium below high. The second reader came to the same answer. It stays an indirect reading, so this is the
  one key to loosen first if a run rates the case high.
- Proposal: add to the directive "It is high for tokens, medium or high for an email address or a phone
  number, and medium for any other personal field."

### `SUPABASE-EXPOSURE-SCHEMAS-1`

- The sentence: the directive names no severity. The comment says "Listing an internal schema widens what
  the API can reach, but the API roles still need rights on the objects in it. [...] Medium."
- Now: one case with `lowest_severity = "medium"` and no highest one, since the rule has no ceiling. In
  the case a helper function can really be called by every member, so a rating of high is not wrong.
- Proposal: say in the directive whether it is always medium, and set `max_severity` if so.
- A second question: the directive doesn't say what holds for a list that only serves the local stack.
  `qualifies` says that the file can differ from the hosted project, and
  `SUPABASE-AUTH-SESSION-LIFETIME-1` makes a local file no fault. The case avoids the question: the
  fault stands under `[remotes.production.api]`.

### `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1` and `SQL-FK-CASCADE-FINANCIAL-1`

- High stands in the comment and in `min_severity`. One case each with `lowest_severity = "high"`. This asks
  for no more than the AI is told, because it gets the lower bound with the directive. The same holds for
  `lowest_severity = "medium"` in `SUPABASE-EXPOSURE-SCHEMAS-1`.
- Proposal: none is needed while the floor lifts a lower rating. A sentence on when it is critical would
  help, because neither rule has a ceiling.

### `SQL-DB-INDEX-1` and `SQL-DB-INDEX-2`

- Neither the directive nor a comment names a severity. Only `max_severity = "medium"` is set. The keys
  give no severity, so a rating of low passes too.
- Proposal for `SQL-DB-INDEX-1`: say when it is low, for example when the lookup runs only on a delete.
- Proposal for `SQL-DB-INDEX-2`: "It is medium." The rule is about frequent queries, so the example of the
  delete doesn't fit it.

### `SQL-DB-NPLUSONE-1`

- The sentence: "A list that a limit keeps to a few rows of a growing table, such as the five newest, is a
  fault too, but low at most." It is the only severity in the text.
- Why: the ordinary fault has none, so there is no serious half for a pair. It is also open how many
  "a few rows" are: a page of a hundred is a limit as well.
- Now: one case, the ordinary fault on pages of up to a hundred plots, without a severity in the key.
  The low half has no case.
- Proposal: "It is medium, and low when a limit keeps the list to ten rows or fewer." Then a pair is
  possible with one changed line.

## Notes on single cases

- `SUPABASE-AUTH-SESSION-LIFETIME-1`: the two severities belong to two settings, so the pair is not the
  same line twice but `jwt_exp` in one case and `refresh_token_rotation_enabled` in the other, side by side
  in one block. "High at least" is written as a lowest severity without a highest one.
- `SQL-ENUM-TEXT-CONSTRAINT-1`: `right` is the same for both cases, so it has the constraint and the
  checked import. Drizzle keeps a snapshot of the schema beside the migration. It is generated, differs
  with the constraint and is therefore named in the key.
- `SUPABASE-STORAGE-PUBLIC-BUCKET-1`: the fault has two halves, the bucket and the public addresses that
  the server hands out. `right` changes both, as the remediation says.
- `SQL-FK-CASCADE-FINANCIAL-1`: the size check doesn't count `.prisma` files as code. The case has a
  migration and a server beside the schema, so it passes. A Prisma case with one TypeScript file is held
  to 150 to 300 lines for that file alone.

## After the second reading

The review (`rule-case-review-batch-03.md`) named four corrections in ordinary code. All four hold against
the code, the rules they cite and the source of `realtime-js`, and all four are made. There is no point on
which I disagree. Two are a little wider than proposed:

- `SUPABASE-REALTIME-PRESENCE-IDENTITY-1`: a channel connects again by itself after a failure, and the message
  that the list isn't live then stayed on the page. Both pages clear it once the channel is up.
- `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1`: see the first point below.

One more reading of all 15 cases found these faults, each in `fault` and `right` alike. They are corrected:

- `SUPABASE-REALTIME-PAYLOAD-EXPOSURE-1`: nothing in the app ever ended a ticket, so a customer who had been
  called once could never take another one. `closeTicket` ends it.
- `SQL-ENUM-TEXT-CONSTRAINT-1`, both cases: the return of a bike needs the id of the rental, and no answer
  showed it to the workshop. The board now does. The import also took the state "rented", which left a bike
  that nobody could move or give back. It refuses that state now, as the server did already. The place in
  the key of `import-of-any-state` follows the changed line in `right`.
- `SQL-DB-INDEX-2` and `SUPABASE-STORAGE-PUBLIC-BUCKET-1`: the packages didn't build, because setuptools
  found a second folder beside the code (`db`, `supabase`). The `pyproject.toml` names the package now.
- `SUPABASE-STORAGE-PUBLIC-BUCKET-1`: the form with a referral sent the doctor's name in the address, where
  the access log keeps it. The two fields are form fields now.
- `SQL-FK-CASCADE-FINANCIAL-1`: the first comment of the schema spoke of course places that the shop doesn't
  have.

Left as they are:

- The six points that the review looked at and didn't count. I agree with its reasons.
- The apps have no `tsconfig.json`, although their `build` runs `tsc`. None of the cases that were
  there before has one beside such a script.
