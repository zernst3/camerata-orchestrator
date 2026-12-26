# Accurate findings

Tests of single rules, each with one planted fault and one correct look-alike, showed that the finder
misses almost nothing, and that the program then adds or moves rows wrongly. This page records the
decisions behind the five fixes. How the code works is in `docs/TECHNICAL.md`.

No fix changes a rule's text, its default, its kind or its severity limits. Each one has a test that
compares the findings before and after.

## 1. No low note at an accepted way when only the default speaks against it

A rule with several accepted ways gets a low row at each place that uses another way than the
standard. The row goes when the standard is nothing but the rule's default and the place uses a way
the rule accepts. The default is the standard only when no way holds two thirds of the places and
nobody chose one.

- **Rules with one right way and exceptions keep their rows.** For the kind `default_with_exceptions`
  the library says that a deviation is a finding even when it is done consistently. The fix covers the
  kinds `decision` and `decision_with_floor`. This keeps more findings. *Open for the owner:* whether
  an unmarked option of such a rule should be treated as an accepted way too.
- **An accepted way that has a limit keeps its row.** The library never calls it right without a
  condition.
- **A place that could not be checked stays a question.** Nobody showed that it uses an accepted way.
- **The ways in use stay in the report.** The record keeps every place. With no other row under the
  rule, the report has one "no convention" row with the count of each way, and it no longer says that
  the code follows the default with some exceptions.
- **A reviewer who accepts the default chose it.** The places that do it another way come back as
  departures.
