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

## Map rule cases (#726, #727)

A rule case of a check over the AI map reads like any rule case. `not determined` on such a case
means a coverage note on the call site at the line (the map check's "not determined"), never a
finding; `reason` holds words the note must contain. `ai_app/map_planted_tests.rs` holds each case
to its key. A case whose fact no extractor fills yet is listed there in `AWAITING_EXTRACTOR` with
the story that fills it, and must give a coverage note on its call until then.
