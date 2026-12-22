# The key: one file per planted case

Each `<case id>.toml` file here describes one planted case:

```toml
id = "literal-model-id"              # the file name, without .toml
issue = 458                          # the story that planted it
rule_id = "AI-APP-EXAMPLE-1"         # only for a rule case
file = "js-service/src/literal.js"   # relative to the sample root
marker = "planted: literal-model-id" # a comment on the planted line, once in the file
expect = "entry"                     # "finding", "no finding", "entry", "not determined" or "no entry"
twin_of = "literal-model-id"         # only for a "no entry" twin: the case it sits beside
```

- `finding` and `no finding` are for rule cases (a planted defect and its twin).
- `entry` means the map must hold a determined entry for the line.
- `no entry` (#835) means the map must hold no entry for the line. It is the twin of the case
  `twin_of` names, in the same file: beside every case that must give an entry in the map, a
  call site that must give none. Its id is `no-entry-twin-of-<case id>`.
- `not determined` means the map must hold the entry with the fact marked not determined, and
  the coverage statement must count it. On a rule case (one with a `rule_id`), it means the rule
  cannot decide there: a `NotAssessed` row at the line and never a finding (#810).

Each extractor and rule story adds its own cases. The first is #723's
`edge-function-provider-fetch`, which stack detection reads too.

## Runtime cases (#786)

A case with `issue = 786` holds a call site's runtime. It adds one field:

- `runtime = "browser"` (or `"server"`, `"edge function"`, `"worker"`) with `expect = "entry"`:
  the map's call site at the line has that runtime.
- `reason = "app router"` with `expect = "not determined"`: the runtime is not determined and
  its reason contains those words.

## Tools and stores cases (#460)

A case with `issue = 460` holds a call's tools, a vector store or the stores a call retrieves
from. It adds one of these:

- `tools = ["a", "b"]` with `expect = "entry"`: the call site at the line has exactly these
  tools, and its list is complete (`tools = []` for a call that gives the model none).
- `store = "name"` and `access = "read"` (or `"write"`, `"read and write"`) with
  `expect = "entry"`: the map holds a vector store at the line with that name and access.
- `stores = ["name"]` with `expect = "entry"`: the call site at the line retrieves from these
  stores.
- `reason = "..."` with `expect = "not determined"`: the store at the line has its access not
  determined, or else the call site at the line has its tool list not determined, with a reason
  that contains those words.

## Plain HTTP and Deno import cases (#723)

A case with `issue = 723` is held by the call map (`every_planted_723_case_holds_in_the_sample_app`):

- `expect = "entry"`: one entry at the line, with its provider and its model id determined.
- `expect = "not determined"` with `reason = "<words>"`: one entry at the line, its kind and its
  model id not determined, and the kind's reason contains the words (the helper a provider URL is
  handed to, for example).

## Limits cases (#382)

A case with `issue = 382` holds one call to the rule on limits (`AI-APP-MODEL-USE-BOUNDED-1`), with
the usual `finding`, `no finding` and `not determined`. The cases written for the rule are in
`js-service/src/limits/`, `js-service/server/letters/`, `py-service/app/limits/` and `supabase/functions/ask-faq*/`, each fault
with its bounded twin. A key named `limits-at-<case>` holds the call another story planted at
`<case>`: it uses that case's marker, so the file has no second comment.

A new call planted for another story sets its limits (a limit on the answer, and a time limit
where the library has none), or the calibration run asks for a key here.
