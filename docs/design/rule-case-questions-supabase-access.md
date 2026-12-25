# Questions from the cases: Supabase access, public variables and Terraform

Written on 2026-12-24 with batch 1 of `claude/cases-supabase-access` (twelve rules, twelve pairs). No
rule was changed. Each point says which rule, which sentence, why it matters and what I propose. No
model was run: these points come from reading the texts while the cases were written.

**State after PR 1823:** the owner has answered the questions about severities, and the rule files hold
the answers. The keys quote the new sentences. The points below are kept as they were asked.

## Rule texts

### 1. `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1`: "critical" stands where the AI doesn't see it

- **Sentence.** Only the comment above `min_severity` says it: "A key that a browser file reads is
  critical". The directive says of a name that only server files read that it is "less severe", and
  names no severity for either situation.
- **Why.** The AI gets the title, the directive and "Suggested severity: high". It doesn't get the
  comment. Rating the key in the browser as high would follow what it was given, although the library
  means critical. High is still a level that is read closely, so this is no silent miss.
- **In the case.** `read-by-a-page` expects at least critical, from the comment. `read-by-server-files`
  expects exactly high. If the first one comes back as "rated too low, high", the text is the likely
  cause and not the model.
- **Proposal.** Put it into the directive: "It is critical when a browser file or an app reads the key,
  and high when only server files read the variable."

### 2. `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1` and `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`: two severities for one situation

- **Sentences.** The first has the floor high for a public name that only server files read ("the floor
  is high and not critical"). The second says for the same variable: "that is medium when the value
  opens all data or moves money (a Supabase secret or service_role key [...])".
- **Why.** The same line of code is high when only the first rule is selected and medium when the
  second one is in the list too, because the variable then belongs to the second alone. The owner reads
  high closely and skims medium, so the selection decides whether the finding is read.
- **In the cases.** Each rule is proven alone, so each case follows its own text. The pair of the second
  rule stays clear of this: its mild case is a mail key (low).
- **Proposal.** Choose one severity for "server files only" and use it in both texts.

### 3. `SUPABASE-AUTH-EDGE-JWT-1`: spending money and moving money

- **Sentences.** The fault is a function that "sends messages or spends money"; it is critical when
  "money can be moved with no login, and high otherwise".
- **Why.** Sending a text message costs money. The text most likely means a payment or a refund by "can
  be moved", but it doesn't say so, and the two situations differ by one level.
- **In the case.** `texts-to-drivers` reads it that way: text messages that cost the owner money are
  exactly high.
- **Proposal.** Add: "Messages or calls to a paid service that only cost the owner money are high."

### 4. `SUPABASE-STORAGE-KEY-SANITIZATION-1`: `upsert` with the user's own session

- **Sentence.** With `upsert: true` the second file "replaces the first person's file unless a policy
  prevents it", and "A refused upload is medium and a replaced file is high."
- **Why.** With the user's own session a replacement needs policies for SELECT and UPDATE. When the code
  shows no policies, which are often made in the dashboard, it can't be told whether the file is
  replaced (high) or refused (medium). The text doesn't say which one to report.
- **In the case.** The pair uses a server with a secret key, which no policy stops, and Multer, which
  strips folders from the name. So `upsert` alone decides.
- **Proposal.** Add: "When the policies can't be seen, it is medium and the finding says that a policy
  may allow the replacement."

### 5. `SUPABASE-STORAGE-KEY-SANITIZATION-1`: which of the two faults is a filename from the request

- **Sentences.** The first fault is a server with a secret key that uploads "to a path that comes from the
  request and doesn't check that the place belongs to the caller", and "This one is high." The second is
  files "stored under the client's filename alone (`upload(file.name, file)`, `uploads/${file.name}`)",
  and there "A refused upload is medium".
- **Why.** On a server with a secret key, `orders/${file.originalname}` fits both. The folder is set by
  the server, but the filename comes from the request. When the rule runs alone, no other rule takes the
  first fault away from it, so the same line can be read as high or as medium.
- **In the case.** `second-upload-refused` expects exactly medium, because Multer strips the folders from
  the name. A rating of high there could rightly follow from the first sentence, so it is no proof of a
  mistake of the model.
- **Proposal.** Add: "When the server sets the folder and only the filename comes from the request, with
  its folders stripped, it is the second fault."

## The tool

### 6. Terraform files are not counted as code

`a_case_has_the_size_of_ordinary_code` counts `py ts tsx js jsx sql`. A case with only `.tf` files has
no code file for it and fails. Both Terraform cases therefore have a small app beside the
configuration, and the size of the `.tf` files is not checked. Proposal: add `tf` to `CODE`.

### 7. Changed lines are counted as sets

`a_pair_of_cases_is_the_same_code_with_another_severity` and `every_key_fits_its_files` ask whether a
line is anywhere in the other file. A changed line that also stands elsewhere in the file counts as no
change, so a real pair can fail with "0 lines", and a side with too many changes can pass. Lines that
were only added are not counted either. The pair is also compared in one direction only, in the order of
the folder names. Proposal: count the lines of a real diff.

## What I chose

- **Two places for most pairs.** Both cases of a pair must share one `right`. So most of the apps have
  the same construct twice, once where a mistake is mild and once where it is serious, and each case
  breaks one of them. The other one is then a second correct look-alike. This holds for the pairs of
  `SUPABASE-REALTIME-AUTHORIZATION-1`, `SUPABASE-REALTIME-CHANNEL-SCOPE-1`,
  `SUPABASE-STORAGE-UPLOAD-CONSTRAINTS-1`, `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`,
  `SUPABASE-AUTH-EDGE-JWT-1` and `IAC-TERRAFORM-NETWORK-EXPOSURE-1`. The other six pairs break the same
  place in both cases.
- **`JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`** goes from the mildest to the most serious situation of the
  text, so two things change at once: which secret it is and whether the browser reads it.
- **`WITHOUT_A_CASE_AT_MOST`** in `prove_rule_cases.rs` said 290 (240 since the batches were joined). The list has twelve lines fewer
  now. The number can go down when the four branches are together.
- **The versions** in the manifests are the newest ones on 2026-12-24.
