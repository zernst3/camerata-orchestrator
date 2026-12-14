# Agent builds on GitHub

`.github/workflows/agent-build.yml` runs a Claude Code builder agent on GitHub's servers, paid from
an Anthropic API key, so a builder can harden Camerata (click-throughs, fixes) without loading the
owner's Mac. It builds one issue and opens a draft pull request. It never merges anything.

## Dispatch a run

The workflow is `workflow_dispatch` only. Nothing else starts it: no push, pull request, issue or
comment event, and never `pull_request_target`.

1. Write the brief as the issue body and put the label `agent-build` on the issue. Only a
   collaborator can add a label, so the label is the owner's go-ahead.
2. Run it from the Actions tab (Agent build, Run workflow) or:

   ```bash
   gh workflow run agent-build.yml --ref main -f issue=1234
   gh workflow run agent-build.yml --ref main -f issue=1234 -f model=claude-haiku-5-5 \
     -f base=feat/audit-report-export -f max_turns=200 -f max_budget_usd=15
   ```

| Input | Default | Meaning |
|---|---|---|
| `issue` | required | The issue whose body is the brief. |
| `model` | `claude-sonnet-5-5` | `claude-sonnet-5-5` or `claude-haiku-5-5`. Nothing else passes the gate. |
| `base` | `feat/audit-report-export` | The branch the agent builds on and the draft PR targets. Never `main`. |
| `max_turns` | 200 | Cap on agent turns, 1 to 1000. |
| `max_budget_usd` | 15 | Cap on the run's spend, above 0 and at most 50. |

**The workflow file must be on the default branch (`main`) before it can be dispatched.** GitHub
lists a workflow for dispatch only once the file is on the default branch; `--ref` then picks which
branch's copy runs. Until this change reaches `main` (it is stacked on the test container PR, which
goes through `feat/audit-report-export` first), there is nothing to dispatch.

## What happens

1. **gate** (no key, no environment). `scripts/agent-build-gate.sh` fails the run unless the issue is
   open and is an issue (not a pull request), its author is `zernst3`, it has the label
   `agent-build`, and both `github.actor` and `github.triggering_actor` are `zernst3`. It also
   validates the inputs. The brief saved for the agent is the issue **body only**. The gate never asks
   for comments: anyone can comment on a public repository, so a comment is a prompt-injection path.
2. **agent** (environment `agent-pilot`, `contents: read`). Builds the test image, then runs
   `claude --bare -p` at a pinned version (`CLAUDE_CODE_VERSION` in the workflow) with
   `--model`, `--max-turns`, `--max-budget-usd` and `--output-format json`. Tools are Bash, Read,
   Edit, Write, Glob and Grep; WebFetch and WebSearch are removed. The agent follows
   `ci/agent-build/prompt.md` and runs every cargo, click-through and visual command through
   `scripts/in-test-image.sh`. It commits on a local branch `agent/<issue>-<run_id>` and the job
   uploads a git bundle of those commits, the agent's PR summary and the JSON result.
3. **publish** (no key, no environment, write token). `scripts/agent-build-check.sh` checks that the
   bundle holds only `agent/<issue>-<run_id>`, sits on top of `base` (a fast-forward), adds at least
   one commit and touches no protected path (`.github/`, `scripts/agent-build*`, `ci/agent-build/`,
   `.agent-out/`). `scripts/agent-build-publish.sh` then pushes only that branch, opens a **draft**
   PR against `base` with the summary as the body, and comments the usage on the issue.

A PR opened with the workflow's own token does not start the repository's other workflows (a GitHub
rule). Close and reopen the PR, or push to it, when you want CI to run on it.

## Trust model

- The only spender is the owner: a dispatch needs write access, and the gate pins the actor, the
  issue author and the label to `zernst3`.
- The model key lives in the `agent-pilot` environment and is read by one step of the `agent` job.
  That step starts Claude Code through `env -i` with a short allow list, so the agent process has
  `ANTHROPIC_API_KEY` and no GitHub token of any kind. The checkout keeps no credentials. The
  agent cannot push, comment or open a PR.
- The `publish` job has the write token and no key, and runs no agent code. It reads the bundle
  with git and refuses anything but one new branch of the computed name on top of `base`.
- The agent's Bash tool can read its own environment, so the key is visible to commands the agent
  runs. The protection is that the brief is owner-written, that the key's balance is capped (below)
  and that the agent has no tool that sends data out other than the runner's network. Claude Code
  has no setting that blocks `curl` from Bash; the prompt forbids it and the cap bounds the loss.
- The trusted scripts and the prompt come from the workflow's own ref, not from the base branch the
  agent builds on.

## Cost cap

- The credit on the API key is prepaid with auto-reload off: that is the hard ceiling.
- `--max-budget-usd` (input `max_budget_usd`, default 15, hard limit 50 in the gate) stops the run
  when Claude Code's estimate reaches it. It is a soft cap: the response that crosses it finishes,
  and the estimate is client-side, so leave headroom.
- `--max-turns` (default 200) and the job's 180 minute `timeout-minutes` stop a run that loops.
- One run per issue at a time (`concurrency` group per issue, nothing cancelled). GitHub gives no
  cheap cap on runs across different issues; dispatch one at a time unless you want several.

## Tokens and cost per feature

After the run, `publish` comments on the issue: model, input, output, cache read and cache write
tokens, turns and cost in USD, read from the JSON result (`modelUsage` summed over models, so
subagents count; `total_cost_usd` for the cost). The cost is Claude Code's own estimate, not the
bill; the Anthropic console has the bill. The comment is posted even when the agent made no commits.

## Tests

`scripts/test-agent-build-gate.sh` and `scripts/test-agent-build-publish.sh` run in the Script tests
job (`scripts/ci-script-tests.sh` finds them by the glob). The workflow itself has not been run.
