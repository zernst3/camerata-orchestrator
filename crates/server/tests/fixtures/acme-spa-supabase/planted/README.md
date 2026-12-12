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

Every rule of every `site-checks.toml` entry has at least one `finding` case and one `no finding`
case that name the entry. The test reads the list and fails, naming each gap, when one has no
case.
