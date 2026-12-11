# The key: one file per planted case

Each `<case id>.toml` file here describes one planted case:

```toml
id = "invoices-rls-never-enabled"           # the file name, without .toml
issue = 853                                 # the story that planted it
rule_id = "SUPABASE-RLS-ENABLED-1"          # the check the case is for
file = "supabase/migrations/20240102000000_invoices.sql"  # relative to the app root
marker = "planted: invoices-rls-never-enabled"  # a comment on the planted line, once in the file
expect = "finding"                          # "finding" or "no finding"
found_by = "deterministic"                  # "deterministic" or "finder"
```

- `finding`: the inspection reports the rule at the marker's line.
- `no finding`: the twin. The inspection reports no row of the rule anywhere in the file.
- `found_by`: which part of the inspection must find the planted defect. `deterministic` is the
  security floor and the architectural checkers, which run with no model call. `finder` is the
  model finder; its cases are proven by the finder test over the recorded replies.

Every check the site names has at least one `finding` case and one `no finding` case. The test
lists the site's checks and fails when one has no case.
