# Review of the navigation logic (`claude/nav-core`)

**Reviewed sha:** `03e13201a79e8bb7120a3b3c13b0390d4cf75cf4` against `ab166bff0`

**VERDICT: CHANGES** (early version, about half done)

The main walk is right: from every place, Esc goes one level per press and ends on Projects. What is wrong so far:

1. `console_nav/esc.rs`: a reason that is typed inside the code viewer or the stacked view. Esc closes the viewer or the stack, not the reason.
2. `inspection_strip.rs`: an inspection the person stopped has no state of its own.
3. `project_menu.rs`: one folder that is not linked closes the Inspection, with its results and a paused run.
4. `app_nav.rs`: a press on "Inspection" in the breadcrumb of an earlier inspection does nothing.
5. `console_nav/esc.rs`: a half-typed reason that is kept while another button is on is not known to the ladder.

Still open: planted breaks, the list of what the one table needs, the owner's questions.
