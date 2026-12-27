# Changed rules without a case

168 rules are new or have a changed text. 160 of them have a case and stand in `round-2-rules.txt`. These
eight have none. Their text now says "Report nothing by this rule.", so a planted fault can't be found and
the tool can't run a case without one.

| Rule | Why there is no case |
| --- | --- |
| ARCH-CURSOR-PAGINATION-1 | Reports nothing by its text. Its case (a diary paged by number) is removed. |
| ARCH-MONOLITH-FIRST-1 | Reports nothing by its text. Its case (postage asked over the network) is removed. |
| JAVASCRIPT-ANGULAR-STANDALONE-COMPONENTS-1 | Reports nothing by its text. Its case (one component declared in a module) is removed. |
| JAVASCRIPT-REACT-FUNCTION-COMPONENTS-1 | Reports nothing by its text. Its case (one card of three as a class) is removed. |
| JAVASCRIPT-REDUX-TOOLKIT-DEFAULT-1 | Reports nothing by its text. Its case (a reducer written by hand) is removed. |
| PROC-FEATURE-FLAGS-1 | Reports nothing by its text. Its case (a feature hidden by the environment) is removed. |
| PYTHON-TESTING-PARAMETRIZE-1 | Reports nothing by its text. It never had a case. |
| SQL-AUDIT-COLUMNS-1 | Reports nothing by its text. It never had a case. |

SPIRIT-FILE-SIZE-1 has no case either. Its text didn't change.
