# Questions from the cases: Supabase, database part

Written with the first twelve cases of the database part (`camerata prove-rule`). Nothing in the
rules was changed. Each point names the rule, the sentence, why it is a question and a proposal.

**State after PR 1823** (commit 67a32d22e): the directives of six of these rules now name their
severities. That settles point 1 for all but `SUPABASE-FUNC-SEARCH-PATH-1`, and point 3 for the
directive. The keys quote the new directives. The points below are kept as they were asked.
Later in the same PR the owner also answered the other questions about severities. Point 6 stays as
it is. The rule files hold the answers.

## 1. The severities of seven rules stand only in a comment that the AI never reads

The finder gets a rule's title, its directive, `min_severity`, `max_severity` and the labels of its
options (`rule_block` in `agent_finder/checklist.rs`), and with the rule index also `qualifies`. The
comments of the rule file never reach it. In these rules a severity that a case expects is written
only there. If a case is found and rated wrong, look here first: the model could not know it.

| Rule | The sentence, in the comment | What the AI reads instead |
|---|---|---|
| `SUPABASE-AUTH-USERS-EXPOSED-1` | "A view that shows other accounts' email or phone is a leak of the account directory and is rated high or critical." | "Email, phone number and metadata make it serious; a view that shows only ids is a smaller fault", suggested medium |
| `SUPABASE-RLS-VIEW-INVOKER-1` | "A view that hands out private rows past the policies of its tables is high or critical. A view that lets a visitor see a few columns too many is less." | suggested medium |
| `SUPABASE-EXPOSURE-MATVIEW-1` | "A rollup by customer that shows little is a smaller leak than one with names or revenue, so the floor is medium and not high." | suggested medium, at most high |
| `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1` | "Injected SQL that a visitor can reach is critical, and one that any signed-in user can reach is high or critical." | "A function that only the server may call has the same fault with less weight", suggested medium. `qualifies` says critical too, but as the severity of the pattern check |
| `SUPABASE-FUNC-SEARCH-PATH-1` | "high would be too much for most apps" | suggested medium |
| `SUPABASE-RLS-USER-METADATA-1` | "which is critical for an admin check. A policy that opens less, such as extra content for a plan, is high." | suggested high |
| `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1` | "sensitive data that visitors can read is critical" | suggested high |

**Why it matters most:** the first three suggest medium for a case that the comment calls high. The
owner only skims medium, so such a fault would count as missed.

**Proposal:** move each sentence into the directive, in the form that
`SQL-SOFT-DELETE-PARTIAL-INDEX-1` uses: "Severity is high when ..., and medium otherwise."

## 2. `SUPABASE-RLS-ENABLED-1`: no severity for a table without private data

**Sentence:** "Any table with private data is critical, in each of the three ways."

**Why:** the text says what a table with private data is and leaves the other case open. A table
whose every row is public is no fault only when the API roles "can only select". So a public table
that every signed-in user can write to is a fault, and its severity is only suggested by
`min_severity = "medium"`. The case `table-of-the-closures` therefore accepts medium and high and
refuses critical.

**Proposal:** add "A table that holds nothing private, but that outsiders can change, is high or
medium." If the owner wants only one of the two, the case can be made narrower.

## 3. `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1`: two severities for the function of the server

**Sentences:** the comment says "The same flaw in a function that only the server may call needs a
second mistake on the server before it hurts (CWE-89), so the floor is medium." `qualifies` says
"critical when anon, public or authenticated can and high when none of them can."

**Why:** for the same function the comment allows medium and `qualifies` says high. The case
`list-of-the-office` accepted both. The two also differ for a function that only signed-in users can
call: "high or critical" in the comment, "critical" in `qualifies`. No case covers that one.

**What is left after PR 1823:** the directive now says medium when only the server can call the
function, and the case accepts only that. `qualifies` still says "high when none of them can", and
with the rule index the AI reads both. The proposal for the pattern check stands.

**Proposal:** one sentence in the directive for all three callers, for example "Critical when a
visitor or any signed-in user can call it, medium when only the server can", and the pattern check
set to the same.

## 4. `SUPABASE-FUNC-SEARCH-PATH-1`: the serious situation has no severity

**Sentence:** "Medium, with no ceiling for databases that untrusted people reach with SQL."

**Why:** the text describes a second, more serious situation and doesn't say how it is rated. A
second case would have needed an opinion, so the rule has one case, on Supabase, at medium.

**Proposal:** add "High when untrusted people have an SQL session in which they can create objects
on the caller's path." Then the rule gets its pair.

## 5. `SUPABASE-FUNC-PRIVILEGED-NO-AUTHZ-1`: when is it critical?

**Sentence:** "High, with no ceiling."

**Why:** the sister rule for reads says when it is critical ("sensitive data that visitors can read
is critical"). This one doesn't, although a visitor who can set roles or balances is at least as
serious. The one case accepts high and critical.

**Proposal:** add "Critical when a visitor can call it, or when it hands out a role."

## 6. `SUPABASE-RLS-NO-POLICY-1`: low is allowed but not described

**Sentence:** "There is no floor: Supabase rates its lint 0008 INFO, and a page that shows an empty
list can be a small matter."

**Why:** nothing says which broken feature is medium and which is low, so code can't decide between
them. The one case accepts everything up to medium.

**Proposal:** leave it. Both are only skimmed, so the difference changes nothing for the reader.

## 7. `SUPABASE-RLS-PERMISSIVE-TRUE-1`: private rows open to every signed-in user

**Sentence:** "It is critical when visitors can read or change rows that are plainly private, and
high or medium otherwise."

**Why:** the text doesn't say which of the two holds when `authenticated` can read all private rows,
although "everyone who signs up gets that role". The comment says "Private rows that everyone can
read are high too", which can be read either way. The cases stay clear of it: the serious one is
open to visitors, the mild one is the update that hands a row to someone else.

**Proposal:** add "and high when every signed-in user can".

## 8. `SUPABASE-RLS-PERMISSIVE-TRUE-1`: handing a row over needs a SELECT policy that allows it

**Sentence:** "An update policy with a real `using` and `with check (true)` is a smaller fault: a user
can hand a row to someone else."

**Why:** this holds only when the SELECT policy lets the caller see the new row. An `UPDATE` that
reads the row (a `WHERE` on a column, or `RETURNING`) also checks the new row against the SELECT
policies (PostgreSQL, `CREATE POLICY`, "Policies Applied by Command Type"). When owners can read only
their own rows, PostgreSQL refuses the hand-over with "new row violates row-level security policy".
Supabase's API refuses an `UPDATE` without a `WHERE`. So on the most common kind of table the
sentence describes a fault that can't happen. In the case `boxes-of-an-owner` it can, because every
customer may read a box that is shown as an example.

**Proposal:** add "when the SELECT policies also let the caller read the new row", and count
`with check (true)` beside an own-rows SELECT policy as no fault, or at most as low.

## Choices made without asking

- A mild case also names the lowest severity where the rule has a minimum, as the example
  `ARCH-NO-PAN-STORAGE-1` does. A rating below the rule's own minimum doesn't fit its text either.
- The test wants the same corrected code for both cases of a pair. Where the two situations can't be
  fixed into the same lines, one app has both places, and each case plants the fault at one of them.
  The other place is then correct code. This holds for `SUPABASE-RLS-ENABLED-1`,
  `SQL-SOFT-DELETE-PARTIAL-INDEX-1`, `SUPABASE-RLS-VIEW-INVOKER-1`, `SUPABASE-EXPOSURE-MATVIEW-1`,
  `SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1`, `SUPABASE-RLS-USER-METADATA-1`,
  `SUPABASE-RLS-PERMISSIVE-TRUE-1` and `SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1`.
- Every table and function names its rights itself (`revoke`, then `grant`), because old and new
  Supabase projects have different defaults.
- `WITHOUT_A_CASE_AT_MOST` in `prove_rule_cases.rs` went down to 240 when the four batches were joined.

## The tool

Done when the batches were joined: the comparison goes line by line now. Before,
`a_pair_of_cases_is_the_same_code_with_another_severity` compared two files as sets of lines. When
the two cases of a pair plant the same line at two places of one file, it counts 0 lines of
difference and fails, although the files differ. It fails closed, so nothing wrong gets through. In
`SUPABASE-FUNC-DYNAMIC-SQL-INJECTION-1` one variable got another name for that reason. A comparison
line by line would end it.
