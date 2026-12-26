# Questions from the rule cases of batch 20

Every rule of the batch has a case, and an inspection selects each of them by itself. No rule was
changed. For each point: the rule, the sentence, why it is a question, what the case does now and what
I would propose.

## `TESTING-ARRANGE-ACT-ASSERT-1`: "This third form is medium at most, the other two are low."

- "At most" leaves open when the third form is low. Nothing in the text says it.
- The case `total-only-when-accepted` expects exactly medium. The condition there hides exactly the
  failure the test is named after, and low is what the text gives the other two forms.
- The severity depends on the form of the fault and not on its surroundings. So the pair is not one
  fault in two situations but two forms of it, at two places of one test file: several unrelated
  behaviors in one test (low) and a check that a condition can skip (medium).
- Proposal: "This third form is medium, the other two are low", or a sentence that says when the third
  one is low.

## `TESTING-DETERMINISTIC-1` and `TESTING-MEANINGFUL-ASSERTION-1`: "Medium at most"

- Both name only a maximum, and only in a comment that the reviewer may not see. The directive has no
  sentence on severity.
- The cases accept medium and low and state no lowest severity, so a rating of low passes.
- Proposal: a sentence in the directive that separates medium from low, for example whether the test is
  the only one for sign-in, rights or payment, as in `TESTING-FILES-FOUND-1`.

## `TESTING-PYRAMID-1`: which refused request counts for which check

- The text allows "direct calls next to at least one test that sends a request through the app and is
  refused". A route can have a login check, a check of rights and a check of the input. The text doesn't
  say whether one refused request is enough for all of them, or whether the check of rights is still
  untested when only a request without a login is refused.
- The cases stay clear of it. In each, no test sends a request to the route with the fault. The login
  check that all routes share is tested through a third route, which the text allows ("one shared check
  that is tested through one of its routes").
- Proposal: "one refused request for each check".
- The rule has two faults. The pair covers the second one, because only that one has two severities.
  The first, logic tested only through the browser, "is always low" and has no case. The key format
  takes several cases of one rule only when they share the corrected code, so it would need another
  kind of case.

## `TESTING-FILES-FOUND-1`: where the fault is reported

- The text doesn't say whether the finding belongs to the setting that leaves the file out or to the
  test file that never runs. Both keys accept both places.
- Proposal: name one place, so that the report always points to the same one.

## `TESTING-DOC-EXAMPLES-RUN-1`: examples in a README (a question about the tool)

- The rule speaks of "an example in the README, in the documentation or in the comment of a public
  function". The table `TEXT_ROUTES` in `crates/server/src/scan_routing.rs` lists the rules that a
  Markdown file is judged against, and this rule is not among them. Its comment says that a rule that
  isn't listed "is judged against code and config only". I read the table and didn't test what happens to
  such a finding in a real inspection.
- The case plants its fault in the docstring of a public function, which is a code file.
- Proposal: add the rule to the table for documentation, and then a case with the fault in the README.

## `TESTING-FAST-UNIT-TESTS-1`: a real sleep for something that gets old

- "A sleep that stands in for waiting until something is ready belongs to TESTING-DETERMINISTIC-1 alone
  where that rule is in your list." The case sleeps until kept rates are too old. Nothing gets ready
  there, so I read it as a fault of this rule. A reader could see it otherwise.
- Proposal: name this example in the text ("such as a sleep until a cached value has expired").
