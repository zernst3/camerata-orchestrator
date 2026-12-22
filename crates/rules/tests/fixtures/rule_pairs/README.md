# Pairs of rules that must agree (#1707)

One folder for each conflict of `docs/design/2026-12-22_rule-pairs-that-contradict.md`, named after
its number. A folder can be taken out alone.

- `case.toml`: the key. It names the words a rule must say, and what an inspection of each app has
  to report. It stands outside the apps, so its text never reaches the finder.
- every other folder: a small made-up app. It is silent for the rules under `silent_for`, or for
  every rule when `all_rules = true`. Each `[[app.report]]` names a place that has to be reported.

`crates/rules/tests/rule_pairs_agree.rs` holds the key against the rule texts.
`crates/checks/tests/rule_pairs_in_code.rs` runs every check in code over the apps. Neither calls a
model. Whether the rules that a model judges keep to the key is shown by a real run, which is
started by hand. `RUNS.md` lists every app with its expected result and the command for one run over all.
