# Gate coverage map

Which gate test covers the main path of each item in the
[smoke test checklist](SMOKE_TEST_CHECKLIST.md) (owner direction of 2026-12-11 on #783: close gate
gaps too, not only bugs).

A **gate gap** is a checklist item, or a user flow in USER_GUIDE or the tier walks, whose main path
no click-through or visual baseline in the gate covers. A gap is not a bug: it gets no
`[smoke <item id>]` issue. The PO files gaps as `gate-gap` issues citing the item id, ranked by what
a client sees first: Export, Review, Inspection, then the Console, Settings, Limits and the rest.

## The map

A read-only pass writes one row per checklist item early in the smoke week, and every new gate test
updates its row. "none" means no click-through or visual baseline in the gate covers the item's
main path. Until an item has a row, the walk does not note a gap for it.

| Item | Gate test that covers its main path |
|---|---|
| Inspection estimate, fix model follows the `fix_on_haiku` setting | `crates/ui/tests/clickthrough/estimate_effort.rs` (`a_raised_stage_effort_raises_that_stage_in_the_inspection_estimate`) |

## Gate gaps found in the walk

When an item passes and its row above reads "none", the walk adds a line here.

| Item | Date | What passed with no gate test | Issue |
|---|---|---|---|
