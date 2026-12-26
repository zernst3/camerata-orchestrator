# Review of the changed and new rule texts

Status: in progress. The fact checks and the table of all rules follow.

## What was read

- Integration branch `feat/audit-report-export` at `631cb198858f8fd7d344023a37a49e421890cd97`.
- Changed texts on `claude/next-rules-engine` at `54eef3f2838d743df16df18a3185078c4eb184c5`.
- 168 rule files differ: 162 changed, 6 new, none removed. Each of the 168 has a changed or new directive.

## Checked by script

- Every text decided in `COMPARED.md` and `COMPARED-3.md` was searched word for word in the rule files. All stand
  there, apart from the differences that `MERGED.md` names.
- The other way round, no changed sentence was found without a decision behind it.

## First findings, still to be checked

1. ARCH-MAIN-PATH-COMPLETE-1: a named error in Python that is caught and dropped after a failed save seems to belong
   to no rule.
2. JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1: the secret key of an AI provider in the browser can end as high here and as
   critical under AI-APP-NO-BROWSER-PROVIDER-CALLS-1.
