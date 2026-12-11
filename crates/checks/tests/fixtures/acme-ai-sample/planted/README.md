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

## Prompt and input cases (#459, #461)

A case with `issue = 459` holds a prompt of the call whose line carries the marker (the marker
sits on the prompt's own line, inside the call); a case with `issue = 461` holds the inputs of
the call that line belongs to. Both use `expect = "entry"`, and the exact facts each case must
show (the prompt kind, the template path, the input names, source kinds and hints) are pinned in
`ai_app/extractors/prompts/tests/sample.rs` and `ai_app/extractors/inputs/tests/sample.rs`, by
case id, so the key format stays the same for every story.
