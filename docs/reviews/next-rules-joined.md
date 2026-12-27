# Cloud review (approved rules)

Head: d145f9a452e4ee1044949a8708460e0ee381c5ff

VERDICT: pending. Parts 1, 3 and 4 are done, part 2 is running.

## Part 1, texts: no fault found

- 500 rule files, 170 differ from the base. I read every sentence that changed since the version I reviewed before
  (`54eef3f2`, 64 files).
- By script, sentence by sentence and field by field: no sentence that one side of a merge added is missing, no
  sentence that one side took out came back and none stands twice.
- Every changed file has a higher version, no unchanged file has one, and `CORPUS_LOCK.toml` holds the version of all
  500 files.
- The cuts in the five rules that were too long are the ones in `length-proposals.md`, word for word.

## Part 3, cases: no fault found

- 25 pairs, drawn at random (seed: the head's hash) from the 226 cases that this branch changed or added. Three
  readers read them with the sides hidden and wrote their answer down before they opened a key.
- All 25 planted faults were found on the right side. The reader's severity was the key's in every case but one, where
  the reader had first taken a neighbouring rule. No corrected side has a fault under its own rule.
- Under other rules some corrected sides do have a small fault, see "Later". It doesn't change a case's result, because
  rows under other rules decide nothing in `prove-rule`.

## Part 4, settings and recorded files: each change has a reason

- `rule_settings.tsv`: six new rows and 19 changed ones. Eight get the note only mark, seven a higher limit for a
  departure and four a new maximum. Each new limit is the highest severity that the rule's own text names.
- `framework_citations/before.json`: the hash of every rule changed because it holds the row number and six rules are
  new. The sources changed in four rules only, and the 23 entries of the sample inspection are unchanged.
- The recorded output with both comparisons off: the new rules, the new prompt version, the three new files of the
  proof app and one finding less, the missing linter for hooks, which the app has now.
