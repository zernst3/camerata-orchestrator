# The key: one file per planted case

Each `<case id>.toml` file here describes one planted case:

```toml
id = "literal-model-id"              # the file name, without .toml
issue = 458                          # the story that planted it
rule_id = "AI-APP-EXAMPLE-1"         # only for a rule case
file = "js-service/src/literal.js"   # relative to the sample root
marker = "planted: literal-model-id" # a comment on the planted line, once in the file
expect = "entry"                     # "finding", "no finding", "entry" or "not determined"
```

- `finding` and `no finding` are for rule cases (a planted defect and its twin).
- `entry` means the map must hold a determined entry for the line.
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

## Plain HTTP and Deno import cases (#723)

A case with `issue = 723` is held by the call map (`every_planted_723_case_holds_in_the_sample_app`):

- `expect = "entry"`: one entry at the line, with its provider and its model id determined.
- `expect = "not determined"` with `reason = "<words>"`: one entry at the line, its kind and its
  model id not determined, and the kind's reason contains the words (the helper a provider URL is
  handed to, for example).
