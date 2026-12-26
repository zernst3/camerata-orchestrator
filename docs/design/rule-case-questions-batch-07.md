# Rule case questions, batch 07

What came up while writing the cases of batch 07. No rule was changed. Every rule of the batch has a
case, and each point below names the default that the case took.

## Rules

### `IAC-TERRAFORM-ACCESS-LOGGING-1`: medium is never said

- The sentence: "When the configuration doesn't state its environment, the finding is low and says so."
- Why: low is the only severity in the directive. That a stated production environment is medium follows
  from `max_severity = "medium"` and a comment in the file, which speak of a ceiling and not of a
  rating. A reader of the text alone could call the production load balancer low as well.
- The default: the production case (`serves-the-clients`) expects medium, because low is described as the
  exception and nothing lies between it and the ceiling.
- Proposal: add "It is medium for a stated production environment."

### `CICD-NO-SECRET-LOGGING-1`: a production token that ends with the run fits two severities

- The sentence: "It is critical when the secret belongs to a production system or opens private data,
  high for any other secret that lives longer than the run or whose log outsiders can read, [...] and
  medium for a token that ends with the run in a log that only the team can read."
- Why: a token of the live system that is ended by the last step of the job is critical by the first
  part and medium by the last. "any other" orders critical before high, but not before medium.
- The default: the cases stay clear of the overlap. The critical token (`live-system`) is of the live API
  and lasts for twelve hours. The medium one (`rehearsal-system`) is of the staging API, lasts ten
  minutes and is ended by the job.
- Proposal: "medium for a token that ends with the run, belongs to no production system and opens no
  private data, in a log that only the team can read". The private data needs a word too, because a
  staging system can hold a copy of real data. The medium case says that its bookings are invented.

### `CICD-SECRETS-VIA-SECRETS-STORE-1`: its critical fault belongs to another rule in a full inspection

- The sentence: "Where it is in your list, [...] SEC-NO-HARDCODED-SECRETS-1 alone for any other
  credential."
- Why: a normal inspection has all three of those rules, so this rule then reports only the medium fault,
  a secret that is handed out too widely. A proof of the critical case (`written-into-the-file`) says
  something about the rule alone and nothing about a full inspection.
- The default: the pair is kept, as `ARCH-SERVER-AUTHZ-1` does it with the paid plan. Both cases have the
  same variable at the same place, once from the store and once as plain text. In the critical one the
  value also reaches jobs that don't use it, so one row or two at that line are both right.

### `CICD-PRIVILEGED-DEPLOY-GATE-1`: one severity, so one case

- The sentence: "A step that deletes production data or infrastructure is at least high."
- Why: the other faults (unmerged code in production, a deployment after failed checks) have no severity in
  the text, only the minimum of medium.
- The default: one case with the fault whose severity is stated. The other two faults are not proven.
- Proposal: say how severe a deployment of unmerged code is. Then a pair is possible.

### `CICD-PRIVILEGED-DEPLOY-GATE-1`: a named environment next to a step that deletes data

- The sentences: a named environment, whose reviewers the file can't show, is correct, and the fault is
  an automatic step that deletes data "with nobody asked".
- Why: the text doesn't say what a named environment means for a step that deletes production data. Its
  reviewers may be the people who are asked, and the file doesn't show whether there are any.
- The default: the production job of the case names no environment, so nobody is asked for certain.
- Proposal: say whether such a step in a named environment is a fault or "not determined".

### `CICD-NO-SECRETS-ON-FORK-PR-1`: GitHub's new default for `pull_request_target`

- The sentence: "The fault is a job that starts on `pull_request_target`, `workflow_run` or
  `issue_comment`, fetches the pull request's code [...]".
- Why: GitHub now blocks `pull_request_target` in public repositories unless the owner allows it
  (<https://docs.github.com/en/actions/reference/security/securely-using-pull_request_target>, "Default
  policy for pull_request_target"). The setting isn't in the files, and the text doesn't say what it means
  for a finding.
- The default: the cases start on `issue_comment`, which the policy doesn't cover.
- Proposal: say that the policy is a setting that the files don't show, and that the fault stays one.

### Rules that name no severity

`CICD-LEAST-PRIVILEGE-TOKEN-1` and `CICD-PIN-THIRD-PARTY-ACTIONS-1` name none. They have one case each and
no severity in the key.

## The tool and the tests

- `a_case_has_the_size_of_ordinary_code` doesn't count `.yml` files. The size of a workflow, which is where
  the fault of nine cases stands, is not checked, and such a case needs a file or more of other code
  beside it. Counting workflow files as code, with a smaller lower limit, would fit these rules better.
- The workflows call `npm ci` and `uv sync --locked`, and the lockfiles are left out, as in the cases that
  were there before. They would be thousands of lines that a paid run reads. An inspection may remark on it
  under another rule or none, and such rows decide nothing.
