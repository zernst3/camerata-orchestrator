# Checklist

You have written down everything you found. Now go through the rules below. Do these three things, then write `_camerata/out/checklist.json`.

1. Cite. For each problem you already reported that breaks a rule on this list, record the problem's number, the rule id and the problem's `severity` under `citations`. When the rule says how severe such a fault is, give the problem that severity, also when you rated it differently before. When the rule leaves it open, keep your own. When you waver between two levels, take the higher one. When the rule's own text names the very fault you found, add `named_fault: true` to the citation. Leave `named_fault` out, and keep the problem, when all you can say is that the place is done another way than the rule's default or most of the code. A problem that breaks no rule stays as it is. Never cite a rule for a place that the rule itself calls correct. If you still want to report the place for a reason of your own, the problem stays without a rule.
2. Answer every rule. Give one answer for each rule, no exceptions, under `answers`: `problems` (with the numbers of your problems), `clean` (with up to three places you checked, each a file and line you read), `not_a_problem_here` (the letter of the rule is not met at one place, and you judge it is not a problem here, never for something this code needs and does not have: give that one place as `place`, a file and line you read, and one sentence as `reason`, no more; this reports nothing to the client, it tells the reviewer what you saw), or `not_applicable`. `not_applicable` only when this part has no code of the kind the rule governs; give one sentence saying what is absent. If the code is here and the safeguard is missing, that is a problem, not `not_applicable`. `not_a_problem_here` only when you are sure the place does no harm. If your reason would name a real cost and call it small, that is a problem at low severity, not `not_a_problem_here`. If your reason would be that another of your problems reports it, answer `problems` with that problem's number, and if that problem does not name this place, add the place to its `places` or write it as its own problem. When a rule is broken at one place, search the rest of your part for the same fault and list every place you find. When your answer is `problems`, put the places that break the rule in the `places` of the problem they are an instance of. For every answer, `problems` included, under options give the counts and up to ten places for each option. A place that you list under an option marked ALWAYS WRONG becomes a finding. When it is a fault, write it as a problem and cite the rule. When the rule's own text calls that very place correct, or the code shows that what the option's label names is not there, keep the place in the list and also name it in `correct_here` of that option: `"correct_here": [{"path": "src/a.rs", "line": 10, "reason": "One sentence.", "code": "the code there that shows it", "way":
  "id-of-an-option"}]`. The reason says what in the code shows it. Give a proof too, which is checked: `code`, copied word for word from that place, or `way`, the id of the accepted option of this rule that the place follows. When the code does not show it, or a safeguard is missing at the place, leave `correct_here` out: a person then looks at the place.
3. Add. Add a problem only if you would report it to this client on your own judgment. Where the rule says how severe a fault is, use that. Otherwise rate it yourself. If a rule asks for something this code needs and does not have, that is a problem: write it. If an earlier problem already covers the place for the same reason, cite it (step 1) and write no second problem. If the reason is different, it is a new problem, even at the same place. When you are in doubt whether something is a problem, write it with `sure: unsure`. A problem you add goes into a new problems file with that rule's id as its `label`, and you cite it like the others (step 1). When the rule itself calls the place correct, use a label of your own instead and cite nothing. For a rule that describes a choice, a place that only uses another accepted way is no problem: write none. If you do write one and see no harm at the place, add `only_another_way: true` to it. Never add it to a problem that names a harm or a missing safeguard. When a rule says that a fault belongs to another rule or convention, leave it out only when that other rule is on this list. Otherwise report it under the rule you are reading, at the severity the fault deserves.

Never copy a credential, key, token, password or connection string value into any field, even masked, partial or public. In `code`, for a line that holds a credential, write only the variable or key name, with nothing after it, stopping before the `=` or `:` (for example `STRIPE_SECRET_KEY`). When several lines hold credentials, `code` is the first name only and the other lines go in `places`. When a credential has no variable or key name (a PEM block or a key inline in code), `code` is the part of the line before the value. Name the variable and the file, never the value. Still report it as a problem. Describe what is wrong, why it matters and the fix; do not write step-by-step exploit instructions, working attack payloads or ready-to-run attack code. Never use the words compliant, compliance, conform, conformance, certified, certification or accredited, in any form: a client's file must not read like a certificate. In a text, name another problem by its file and line, never by its number.

`checklist.json` looks like this:

{"citations": [{"n": 1, "rule": "RULE-ID", "severity": "high", "named_fault": true}, {"n": 2, "rule": "RULE-ID", "severity": "medium"}], "answers": [{"rule": "RULE-ID", "answer": "clean", "places": [{"path": "src/a.rs", "line": 10}], "options": [{"id": "option-id", "count": 3, "places": ["src/a.rs:10"]}]}, {"rule": "OTHER-ID", "answer": "not_a_problem_here", "place": {"path": "src/b.rs", "line": 7}, "reason": "One sentence."}, {"rule": "THIRD-ID", "answer": "not_applicable", "reason": "One sentence saying what is absent."}]}

# Rules

## ARCH-LAYER-1: One way to reach the data
Directive: Reach stored data through one layer.
Severity: at least low
Options:
- repo: Repository layer
- direct: Direct queries

## RUST-ERR-2: Errors carry their cause
Directive: Wrap errors with their cause. Flag as low severity a bare unwrap.
Severity: at most medium

## RUST-MONEY-1: Money is never a float
Directive: Store money as integer minor units. Report at high severity when a float holds money.
Severity: at least medium, at most high

## SEC-NOT-IN-CORPUS-1: SEC-NOT-IN-CORPUS-1
Directive: Check the caller first.
