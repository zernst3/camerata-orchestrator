# Review: theme values, preview and converter

Reviewed: `claude/scifi-values` at `7d0750498635a42f8d543f7ef909a48c40f74274`, base `ab166bff0`.

**EARLY VERSION, about half done. VERDICT so far: CHANGES.**

- The converter keeps today's look on `feat/audit-report-export`, `feat/one-singular-table` and
  `claude/bombe-3d` as they are now. Three proofs agree, two of them my own.
- Step 1 of the plan cannot land as written: on the converted file the branch's own test
  `every_variable_of_the_stylesheet_has_a_name_here` fails.
- After `claude/bombe-3d` merges, `today_is_what_the_stylesheet_says` fails on three machine rows.
- "Every declaration says the same" is also printed for some made-up files whose look does change.
- In the two new looks the striped ground of a held row becomes a plain one.

Still open: the new looks on real gallery pages, the order against the navigation plan, the write-up.
