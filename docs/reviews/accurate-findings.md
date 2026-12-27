Cloud review (more accurate findings)
Head: 68d621a63b3b4d2fee910f79e9f0b18b24820824
VERDICT: CHANGES

First part. The runs of the test suites, the comparison with the base and the check of the guards
follow.

## Must-fix

1. Two different faults on one line under one choice rule become one row, and one of them is gone.
2. A fault that is cited to a choice rule and to the rule it breaks now stands under the choice rule.
3. A named fault is still turned into a deviation, and so ships as medium, where its place uses another
   way than the standard.
4. A shortened quote can join two calls on one line.
