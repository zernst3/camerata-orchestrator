# The key: one file per planted case

Each `<case id>.toml` file here describes one planted case:

```toml
id = "invoices-rls-never-enabled"           # the file name, without .toml
issue = 853                                 # the story that planted it
claim = "rls-on-every-exposed-table"        # the site-checks.toml entry the case proves
rule_id = "SUPABASE-RLS-ENABLED-1"          # the rule the case is for, one of the entry's rules
file = "supabase/migrations/20240102000000_invoices.sql"  # relative to the app root
marker = "planted: invoices-rls-never-enabled"  # a comment on the planted line, once in the file
expect = "finding"                          # "finding" or "no finding"
found_by = "deterministic"                  # "deterministic" or "finder"
why = "public.invoices is created ..."      # why the line is a defect, or why the twin is clean
pruned = true                               # optional: a file the inspection does not read
range = [9, 27]                             # optional, finder cases only: see below
```

- `finding`: the inspection reports the rule at the marker's line.
- `no finding`: the twin. The inspection reports no row of the rule anywhere in the file.
- `found_by`: which part of the inspection must find the planted defect. `deterministic` is the
  security floor and the architectural checkers, which run with no model call. `finder` is the
  model finder; its cases are proven by the finder test over the recorded replies.

- `pruned`: the file is one the inspection does not read (a lockfile, generated code). Only the
  secret search reaches it, and the routing test checks no rule is ever sent it.
- `why`: the explanation. It lives here and never in the app, so the app's text never tells a
  model the answer.

- `range`: for a finder case whose defect is something missing (no signature check, no record of
  the event, a role check only in the interface, no `security_invoker`), the 1-based inclusive
  lines of the smallest function or statement it is planted in; a row of the rule anywhere inside
  counts. A defect that is something present has no range and is matched at its marker line.
  Ranges are declared before any recording and never widened after seeing a result. The finder
  test's module doc lists them, and a test holds that list to the key.

Every rule of every `site-checks.toml` entry has at least one `finding` case and one `no finding`
case that name the entry, and each `finding` case pairs with a twin judged the same way (the same
`found_by` and `pruned`). An entry may be proven by more than one part of the inspection: the
service role key has a variable-name case the deterministic checker reads (`.env.example`) and a
browser-code case the finder judges (`src/lib/adminClient.ts`), each with its own twin. The test reads the list and fails, naming each gap, when one has no
case.
