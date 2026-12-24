# Samples for the three rules on saved data (#1664)

Made-up code for `ARCH-MULTI-WRITE-ATOMIC-1`, `ARCH-ATOMIC-UPDATE-1` and
`ARCH-STATUS-TRANSITION-1`. Each rule has one bundle in TypeScript and one in Python.

A bundle holds small files, each under a header line:

`=== case | planted or right | path the finder is shown`

For each line of the rule's text a case has the fault (`planted`) and the same feature done right
(`right`). The header stays outside what the finder is shown, so no name or comment there gives a
fault away. The test is `ai_audit/agent_finder/run/tests/data_kept_together.rs`.
