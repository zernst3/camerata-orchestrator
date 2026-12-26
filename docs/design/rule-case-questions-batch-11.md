# Questions from the cases of batch 11

Status: open questions for the owner, written with batch 11 on 2026-12-26. No rule was changed.
Each part names the rule, the sentence, why it is a question and what I would propose. The last
two parts are about the test tool and about the defaults I chose.

Every rule of the batch has a case. Three of them expect no severity, because the text doesn't settle
one (parts 1 to 3).

## Rules

### 1. ARCH-DB-CONNECTION-REUSE-1: medium or high, and no word on which

- `min_severity = "medium"` and `max_severity = "high"`. The directive names no severity at all.

**Why:** the library knows two severities and the text doesn't say what makes a finding high. Each run
may choose another one.

**Proposal:** "It is high when an ordinary request opens a connection each time or when
serverless functions connect with no pooler and no limit, and medium when only a rare route or a job
does."

**In the case:** one case, no pair, no severity in the key. Every scan of a ticket at a gate opens a
connection, so I would expect high after that sentence. (The second reader pointed out that the scanner
belongs to the crew, so the sentence no longer speaks of customers.)

### 2. ARCH-HOT-READ-CACHE-1: the only sentence on severity is damaged and covers the mildest form

- "When a person saves a change and the next page goes on showing them the old state for minutes,
  because nothing clears the entry, it is at low."

**Why:** "it is at low" is probably "it is low" or "it is at most low". And the two serious
forms, an entry that nothing ever renews and a right that is decided from an old copy, have no severity.

**Proposal:** "It is low when a person sees their own change only after some minutes, medium when an old
answer stays for good, and high when a right that was taken away goes on working."

**In the case:** one case, no pair, no severity in the key. The price list has no expiry and the route that
changes a price doesn't clear it, so I would expect medium.

### 3. ARCH-CURSOR-PAGINATION-1: a rule about a choice, with a finding that is no fault

- "This is a choice and not a fault. Worth a note is only that lists of the same kind, for the same
  callers, are split in different ways for no reason that shows."
- `qualifies`: "That is a matter of habit and no fault."

**Why:** an inspection selects this rule by itself, so it needs a case. But the text says that it never
finds a fault, only something worth a note. Whether that note is a finding in the sense of
`prove-rule` is open, and it has no severity.

**Proposal:** decide once for all rules of this kind. Either they are taken out of the list of rules that need a
case, or the text says "Report it as low".

**In the case:** the note is the expected finding, with no severity. All lists of a phone app go on from
the last id, and only the harvest diary takes a page number.

### 4. ARCH-CONFIG-CHECKED-AT-START-1: a failure with a clear error

- "It is medium when a payment, a sign-in or a message to customers fails or goes wrong without any
  error, and low otherwise."

**Why:** "without any error" can belong to "goes wrong" alone or to "fails" as well. A payment that fails
with a clear error because its key is missing is medium in the first reading and low in the second.

**Proposal:** "medium when a payment, a sign-in or a message to customers fails, or goes wrong without
any error, and low otherwise", if the first reading is meant.

**In the cases:** both go wrong without any error, so either reading gives the same result. In the mild one
only the office's own sheet has the wrong link.

### 5. ARCH-BOUNDED-WORK-1: low has no example

- "It is medium when customers' work is lost, when anybody can fill the memory from outside or when the
  list is the whole customer base, and low otherwise."

**Why:** the text doesn't say whether "anybody" includes every signed-in customer. That is the most
common situation, and it lies between the two.

**Proposal:** "when anybody, or any customer after signing up, can fill the memory from outside", and one
example for low, such as a route for the staff.

**In the cases:** the serious one is a public route, and the mild one is a route for the few people of the
workshop. No customer can sign in to either.

### 6. ARCH-FILTER-IN-DATABASE-1: "busy" can't be seen in code

- "medium when a figure or a list can be wrong or a busy request loads the whole table and low otherwise"

**Why:** code shows who may open a page and rarely how often it is opened.

**Proposal:** replace "a busy request" by something that code shows, such as "a page or a request of
customers".

**In the cases:** the mild one has a right sum on a page that only people with the right to see payouts can
open. The serious one adds up the newest 500 sales of all makers, so a maker is paid too little.

### 7. ARCH-ERROR-REPORTING-1: the place is a whole file

- "Report it once for the project, at the file that starts the server or the page"

**Why:** the text names a file and no line. A finding is right at any line of it.

**Proposal:** no change needed. If one line is wanted, "at the line that starts the server or handles
its errors".

**In the cases:** the place spans `src/index.ts`. The correct look-alike therefore stands in another file, a
script that a person runs by hand and whose errors that person sees.

### 8. ARCH-GRACEFUL-SHUTDOWN-1: what "kept only in memory" belongs to

- "medium when the code shows that a cut would hurt a customer: a payment, an order or a job that is kept only
  in memory and is running at that moment"

**Why:** "that is kept only in memory" can belong to the job alone or to the payment and the order as well.
Found by the second reader.

**Proposal:** "a payment or an order that is running at that moment, or a job that is kept only in memory".

**In the cases:** the order is written to the database at the end of its request and is only in memory until
then. So medium is right in both readings.

## The test tool

1. **The list of giveaway words holds "race".** So no case can use `Promise.race`, which is ordinary code
   and the rule's own example in ARCH-CANCEL-ABANDONED-WORK-1. The two cases use a small helper
   `within(ms, work)` that does the same. Proposal: add `Promise.race` to `NO_GIVEAWAYS`
   in `crates/cli/tests/arch_proof_kit/mod.rs`, as was done for `transaction.atomic`.
2. **A look-alike that follows another accepted option may count as a departure.** Where a rule has several
   options and the inspection takes one of them as the project's standard, `departure_rows` in
   `crates/server/src/conventions.rs` writes a row for each checked place of the others. ARCH-CURSOR-PAGINATION-1
   calls a short list that comes whole correct beside a cursor, and still such a list could get a row. I read
   this in the code and didn't see it in a run. For this reason the look-alike in that case goes on from the
   last id too, only with a `Link` header and another name. Proposal: check this with a run, and
   leave out places that the option's own text calls correct.

## Defaults I chose

- Apps carry no sign of a deployment unless the case is about one. Else ARCH-ERROR-REPORTING-1 would rightly find
  a second fault in an app with no error service. The bakery is started by commands in its `package.json`,
  which is enough for ARCH-GRACEFUL-SHUTDOWN-1.
- The guest of the campsite asks for the mail with a button of its own. A mail that goes out while the booking is
  saved would be a fault of ARCH-SLOW-WORK-OUT-OF-REQUEST-1.
- The most serious case of ARCH-FAILED-CALL-HANDLED-1 and of ARCH-FILTER-IN-DATABASE-1 is high and the mildest
  is low. The text also names medium between them, and no case has it.
- Where the serious half is high, the key gives only `lowest_severity`. In the other pairs both cases name one
  exact severity.
- In several pairs the shared `right` belongs to the serious case. The mild fault therefore also differs from
  it in what the page does, such as a star instead of a booking. The keys say so.
