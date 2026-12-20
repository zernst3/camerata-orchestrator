# Agent builds on GitHub

`.github/workflows/agent-build.yml` runs a Claude Code builder agent on GitHub's servers, paid from
an Anthropic API key, so a builder can harden Camerata (click-throughs and fixes) without loading
the owner's Mac. It builds one issue and opens a draft pull request. It never merges anything.

## Dispatch a run

The workflow is `workflow_dispatch` only. Nothing else starts it: no push, pull request, issue or
comment event, and never `pull_request_target`.

1. Write the brief as the issue body and put both labels `agent-build` and `refined` on the issue.
   Only a collaborator can add a label, so the labels are the owner's go-ahead. `refined` means the
   PO has refined the body: the body is the whole brief and comments are never read, so anything
   the builder needs must be in the body. The gate refuses an issue without `refined`.
2. Run it from the Actions tab (Agent build, Run workflow) or the command below. Each run's row in
   the Actions list reads `#<issue> | <model> | base <branch>` (plus `| smoke` for a smoke run), so
   the list doubles as a live view of every agent build. Or:

   ```bash
   gh workflow run agent-build.yml --ref main -f issue=1234
   gh workflow run agent-build.yml --ref main -f issue=1234 -f model=claude-haiku-5-5 \
     -f base=feat/audit-report-export -f max_turns=200 -f max_budget_usd=15
   ```

Dispatch again for a retry; do not use "Re-run": a re-run keeps the run id, so the branch name
repeats and the push is rejected.

| Input | Default | Meaning |
|---|---|---|
| `issue` | required | The issue whose body is the brief. |
| `provider` | `anthropic` | `anthropic` or `openrouter`. See "OpenRouter (DeepSeek)" below. |
| `model` | `claude-sonnet-5-5` | `claude-sonnet-5-5` or `claude-haiku-5-5`. Nothing else passes the gate. With `provider=openrouter` leave the default; the model is `openrouter_model`. |
| `openrouter_model` | none | Only with `provider=openrouter`: a slug matching `^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$`. Must be empty with `provider=anthropic`. |
| `base` | `feat/audit-report-export` | The branch the agent builds on and the draft PR targets. A plain branch name that exists; never `main`, never a `refs/` or `heads/` spelling. |
| `max_turns` | 200 | Cap on agent turns, 1 to 1000. |
| `max_budget_usd` | 15 | Cap on the run's spend, above 0 and at most 50. Claude Code's own estimate: for provider `openrouter` it is forced to 50 and `max_cost_usd` decides. |
| `max_cost_usd` | 2 | Provider `openrouter` only: cap in USD on the cost metered at OpenRouter's prices, above 0 and at most 10. |
| `smoke` | false | One turn, a fixed trivial prompt, no commits, no image build, budget 1. The first run to make: it confirms the model id and the flags for a few cents. Publish posts only the usage comment. |

Every input is checked by the gate as a whole string on one line.

**The workflow file must be on the default branch (`main`) before it can be dispatched.** GitHub
lists a workflow for dispatch only once the file is on the default branch; `--ref` then picks which
branch's copy runs. Until this change reaches `main` (it is stacked on the test container PR, which
goes through `feat/audit-report-export` first), there is nothing to dispatch.

## OpenRouter (DeepSeek)

A run can use a DeepSeek model through OpenRouter's Anthropic-compatible endpoint instead of an
Anthropic model. The facts come from OpenRouter's Claude Code integration page
(https://openrouter.ai/docs/guides/guides/claude-code-integration, read 2026-12-16).

**What the owner sets**

- The secret `OPENROUTER_API_KEY` in the `agent-pilot` environment (the same environment as the
  Anthropic key).
- Make the key on OpenRouter with its own credit limit. That limit is the last ceiling for these
  runs; the money cap of a run is its `max_cost_usd` input (see "DeepSeek runs: the real cost meter
  and cap" under "Cost and caps"). Rotate the key after the pilot.

**How to dispatch**

```bash
gh workflow run agent-build.yml --ref main -f issue=N -f provider=openrouter -f openrouter_model=<slug>
```

The gate refuses the run unless `openrouter_model` matches `^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$`.
With `provider=anthropic` (the default) `model` must be on the allowed list and `openrouter_model`
must be empty.

**What changes in the agent step.** Only the environment handed to `claude` through `env -i`:
`ANTHROPIC_BASE_URL=https://openrouter.ai/api`, `ANTHROPIC_AUTH_TOKEN` from `OPENROUTER_API_KEY`,
`ANTHROPIC_API_KEY` set to the empty string, `--model` set to the slug, and
`ANTHROPIC_DEFAULT_SONNET_MODEL`, `ANTHROPIC_DEFAULT_OPUS_MODEL`, `ANTHROPIC_DEFAULT_HAIKU_MODEL` and
`CLAUDE_CODE_SUBAGENT_MODEL` all set to the same slug, so no request falls back to an Anthropic model
id. Every flag (`--tools`, `--allowedTools`, `--disallowedTools`, `dontAsk` and the rest) is
identical. With `provider=anthropic` nothing changes: the same environment, and the OpenRouter secret
is never read into that step. The Anthropic key is likewise not read into an openrouter run's step.
The key scan looks only for the run's own provider key (never both: the scan step runs after the
agent had the runner, so it is not handed a key the run did not use). A missing or short secret for
that provider fails closed.

**Auth under `--bare`.** `claude --help` (2.1.345) says of `--bare`: "Anthropic auth is strictly
ANTHROPIC_API_KEY or apiKeyHelper via --settings (OAuth and keychain are never read)". So an
`ANTHROPIC_AUTH_TOKEN` alone may not authenticate. The openrouter run therefore also passes
`--settings` with an inline `apiKeyHelper` that prints `OPENROUTER_API_KEY` from the environment
(which is added to the `env -i` allow list for that provider), and keeps `--bare` so the repository's
own settings and hooks are not loaded. The smoke run is what proves it. If the smoke run fails
auth, try dropping `ANTHROPIC_AUTH_TOKEN` and keeping only the helper, or the reverse, or setting
`ANTHROPIC_API_KEY` to the OpenRouter key (the endpoint takes it as a bearer token); do not drop
`--bare`. The co-author trailer names the model, for example
`DeepSeek via OpenRouter (<slug>)`.

**Cost.** `--max-budget-usd` is still passed (forced to 50 for an openrouter run), but Claude Code
prices by its own table for Anthropic models and is wrong for a DeepSeek model, so it never decides.
The money cap of an openrouter run is its `max_cost_usd` input, checked against the cost the
workflow meters at OpenRouter's prices (see "DeepSeek runs: the real cost meter and cap" under
"Cost and caps"). The OpenRouter key's own credit limit is the last ceiling, and the OpenRouter
dashboard is the source for what was billed.

**Warning from OpenRouter's page.** Claude Code is optimized for Anthropic models and may not work
correctly with others.

**The rule.** Only mechanical Camerata issues go to an openrouter run, and the first run for a slug
is a smoke run (`-f smoke=true`), which confirms the endpoint, the key and the slug for a few cents
before any real brief.

## What happens

1. **gate** (no key, no environment). `scripts/agent-build-gate.sh` fails the run unless the issue is
   open and is an issue (not a pull request), its author is `zernst3`, it has the labels
   `agent-build` and `refined` and both `github.actor` and `github.triggering_actor` are `zernst3`. It validates
   the inputs and checks that `base` is a real branch. The brief saved for the agent is the issue
   **body only**. The gate never asks for comments: anyone can comment on a public repository, so a
   comment is a prompt-injection path.
2. **agent** (environment `agent-pilot`, `contents: read`). Builds the test image, then runs
   `claude --bare -p` at a pinned version (`CLAUDE_CODE_VERSION` in the workflow, the npm `stable`
   tag) with `--model`, `--effort high` (both providers), `--max-turns`, `--max-budget-usd` and `--output-format stream-json --verbose`. Tools are
   Bash, Read, Edit, Write, Glob and Grep; WebFetch and WebSearch are removed. The Bash tool's time
   limits are raised to 60 minutes (`BASH_DEFAULT_TIMEOUT_MS`, `BASH_MAX_TIMEOUT_MS`) for a cold
   build. The agent follows `ci/agent-build/prompt.md` and runs every cargo, click-through and
   visual command through `scripts/in-test-image.sh`. It commits on a local branch
   `agent/<issue>-<run_id>`. Claude is stopped at 150 minutes by `timeout`, so the next steps
   always run. The agent step's log shows a few short lines while it runs (see "What the log shows"
   below). `scripts/agent-build-collect.sh` then bundles the branch by name (the commits after
   the base commit the agent started from), and the job uploads the bundle, the PR summary, the
   JSON result, claude's stderr and its exit code. The job ends red when claude's exit code was not
   0, after the upload.
3. **publish** (no key, no environment, write token). It runs even when the agent failed.
   `scripts/agent-build-check.sh` checks that the bundle holds only `agent/<issue>-<run_id>`, that
   the recorded start commit is in the history of `base` and under the bundle's tip (so the base may
   have moved on during the run), that there is at least one commit and that no commit touches a
   protected path (`.github/`, `.claude/`, `CODEOWNERS`, `docs/CODEOWNERS`, `scripts/agent-build*`, `scripts/test-agent-build*`, `scripts/in-test-image.sh`,
   `scripts/ci-free-disk.sh`, `ci/agent-build/`, `ci/test-image/`, `.agent-out/`, matched in any letter case, and any path with a character outside plain ASCII refuses the bundle, so agent commits may only use plain ASCII file names; paths are read NUL
   separated with renames off, so a rename or any file name is covered). `scripts/agent-build-publish.sh` pushes only that branch, opens a
   **draft** PR against `base` with the summary as the body (by `--body-file`, cut to a safe size)
   and comments the usage on the issue. A refused bundle, a rejected push, a failed PR creation or
   a failed agent never skip the comment; they turn the run red after it.

A PR opened with the workflow's own token does not start a normal run, but a `workflow_dispatch` made
with that token does ("`workflow_dispatch` and `repository_dispatch` events always create workflow
runs"). So after the draft PR is opened the publish job runs `gh workflow run <file> --ref
agent/<issue>-<run_id>` for `ci.yml`, `ui-checks.yml` and `script-tests.yml` (it holds `actions: write`
for this and nothing else). Each run reports its check runs on the branch head commit, where the agent
review reads them. Each dispatch is separate and non-fatal: a failed one warns, is named in the usage
comment and the run summary, and does not fail the publish or stop the others; start that workflow by
hand from the Actions tab. The one precondition is that the base branch's copy of each of those
workflows carries `workflow_dispatch:` (the dispatch uses the workflow file at the agent branch, which
starts from the base). Until it does, GitHub refuses that dispatch and the publish run logs the
warning. The file does not need to be on the default branch: `ui-checks.yml` and `ci.yml` have been
dispatched on feature branches before they reached `main`. GitHub also creates `pull_request` runs for
the draft PR in an approval-required state; those held runs are expected noise, are never approved and
expire after 30 days. Read the diff before you trust the result: CI runs the agent's code.

## What the log shows

A build can run for over an hour, so the agent step prints short progress lines as it goes
(`scripts/agent-build-progress.sh`, which reads claude's `stream-json` output). Nothing else is
printed: not what the agent says, not file contents and not tool output, except that an ERROR line
shows the first 160 characters of the failed tool's output. The prefix is the time since
the first event.

```
[03:12] turn 10
[03:20] tool Bash: cargo build --release
[03:41] tool Edit: crates/core/src/lib.rs
[04:02] ERROR Bash: exit code 101: error[E0432]: unresolved import ...
[12:34] done: success, 87 turns, 12:34, cost $0.4321 (client estimate)
```

- `turn N` every 10 turns.
- `tool <name>: ...` for Bash (the first 100 characters of the command), Edit, Write and MultiEdit
  (the file path, cut at 100). Read, Grep and Glob print nothing.
- `ERROR <tool>: ...` when a tool result is an error (the first 160 characters of its text).
- `done: <subtype>, <turns> turns, <duration>, cost $<n> (client estimate)` at the end. The cost is
  Claude Code's own estimate, as in the usage comment. An openrouter run has a cost meter: its turn
  lines gain `, cost $x.xx` and its done line shows the metered cost (see "DeepSeek runs: the real
  cost meter and cap" under "Cost and caps").

Every line is masked: `@`, `%40` and the full-width at sign become `[at]`, so an address in a command
or an error never reaches the log, and line breaks and control characters become spaces. `##[` becomes `# #[`, because the runner may read that older command form anywhere in a line. GitHub masks
the secrets on its own. The full stream stays in a file in the runner's temp folder for the length of
the job and is **not** uploaded. The result JSON the publish job and the usage comment read is the
stream's last `result` event, the same object `--output-format json` printed before. The progress
script needs `jq` (the runner has it) and always reads the stream to its end, so a fault in it cannot
stop claude.

## Agent reviews

`.github/workflows/agent-review.yml` runs a read-only Claude Code reviewer on GitHub's servers, paid
from the same Anthropic API key, so reviews of builder PRs do not use the owner's subscription. It
reads 1 to 4 pull requests, posts one review comment per PR and sets a label. It changes no code and
merges nothing. Like the build workflow it is `workflow_dispatch` only and must be on `main` before
it can be dispatched.

**Dispatch**

```bash
gh workflow run agent-review.yml --ref main -f prs="1301 1302" -f model=opus
gh workflow run agent-review.yml --ref main -f prs=1305 -f model=fable -f group=false
```

| Input | Default | Meaning |
|---|---|---|
| `prs` | required | 1 to 4 PR numbers, space separated. Open, from a branch of this repository (a fork is refused), each number once. |
| `model` | `opus` | `opus` maps to `claude-opus-5-5`, `fable` to `claude-fable-5-2` (security, gate and client-facing work). The mapping is in one place, `model_id` in `scripts/agent-review-gate.sh`. **Owner check: confirm both ids are right before the first run**; a wrong id fails the run at the first model call, after the gate. |
| `group` | `true` | `true`: one reviewer session sees every PR (cheaper, and it can see two PRs touching the same file). `false`: one session per PR, each with its own turn and budget cap. |
| `max_turns` | 120 | Cap on agent turns per session. |
| `max_budget_usd` | 10 | Cap on one session's spend (soft: one response can pass it; ceiling 50 in the gate). With `group=false` the run can spend up to the cap times the number of PRs. |

The row in the Actions list reads `review #<prs> | <model>`.

**Grouping limits and `review-alone`.** At most 4 PRs per run. A PR labeled `review-alone`, or whose
linked issue is labeled `review-alone`, must be reviewed on its own: the gate refuses any run with
more than one PR that includes one, whatever `group` says. Use the label for work that needs the
reviewer's whole attention (a security or gate change, a large diff).

**What the gate saves for the reviewer** (plain files, no secrets), per PR: the title, the body, the
base and head refs, the head sha and the age; every linked issue's body (the brief: a closing
reference or `Refs`, `Closes`, `Fixes` or `Resolves #N` in the PR body, at most 5); the PR's
comments and the issues' comments (round history and earlier reviews); and the check conclusions at
the head sha. Only the owner's and the Actions bot's comments are kept (each other one becomes a
`comment by <login> left out` line), and a linked issue not opened by the owner is skipped, with a
note in its place. The agent job then adds, per PR, `diff.patch`, `log.txt`, `merge-tree.txt`,
`changed-files.txt` and each changed file in full under `files/`. The reviewer follows `ci/agent-review/prompt.md`, the EM's checklist: the PR does
exactly the brief; tests are red first and assert; the docs match; the body claims only what was
checked; no em dashes and no serial commas; a round-N PR closes every earlier must-fix; the PR
merges cleanly (the `merge-tree.txt` result against the PR's base branch, naming conflicting files). A PR older
than 10 days also gets `STILL RELEVANT: yes|no|unsure` with why.

**What the comment holds.** Each PR gets one comment that starts with `Automated review (<model>,
API)`, holds that PR's section (what it does, numbered must-fixes as file:line, scenario and fix,
non-blocking notes) and ends with exactly one `VERDICT: APPROVE` or `VERDICT: CHANGES <n>`, then the
Claude Code footer. The label `review:approve` or `review:changes` is set and the other removed. A
PR whose section is missing, empty or without exactly one valid verdict gets no comment and no label
(fail closed: an unfinished review never looks approved); the run is red and the usage comment names
it. Every `@` in model text gets a zero-width space after it, so a mention pings nobody.

**The cost line.** One more comment on the first PR, `Agent review usage`, with the model, input,
output, cache read and cache write tokens, the turns and the cost, summed over every session
(`scripts/agent-review-usage.sh`, which reuses `agent-build-report.sh`). The cost is Claude Code's
own estimate, not the bill. It is posted on every path: a withheld output, a dead agent and a
missing section all still get it.

**Trust model.** The gate job has read permissions only; the agent job has the key and no GitHub
token in its environment; the publish job has write permissions and no key and runs no agent code.
Unlike a build, the reviewer reads text that anyone can write (PR and issue comments), so the prompt
treats all of it as data, and the reviewer has no shell: its tools are Read, Glob and Grep only, and
Bash, Edit, Write, WebFetch and WebSearch are removed. A Bash allow-list is not enough here: a git
command run on an untrusted repository can run a program (`git log --output=.git/config` writes a
config file that a later `git diff` then runs), so the diff, the log, the merge result and the
changed files of each PR are written into the input folder by a step before the reviewer starts
(`scripts/agent-review-materialize.sh`, no key). Comments and linked issues from anyone but the
owner and the Actions bot are left out of the input (`comment by <login> left out`), because a
stranger's comment on a public PR is the way to inject. With `group=false` only the sections of a
session's own PR are kept from its reply. The key sits in the reviewer's process environment, so its file tools are confined: it
starts in the input folder, and a settings file the workflow writes outside the PR tree
(`scripts/agent-review-settings.sh`) turns on `permissions.blockReadsOutsideWorkingDirectories`
(Read, Grep and Glob refuse every other path, `/proc/self/environ` included), allows only
`Read(//<input folder>/**)` and denies the system folders and every sibling of the input folder and
of its parents. The repository's AGENTS.md and CONVENTIONS.md are copied into the input folder for it.
The comments go to a public repository, so before the upload and before anything is posted the same
key scan as agent-build (`scripts/agent-build-scan.sh`, with `SCAN_ENCODED=true`) searches every
output file for the key and for any 16 character piece of it written plain, reversed, in base64
(all three alignments, standard and url-safe) or in hex, with spaces, punctuation and markdown
between the characters ignored, and withholds the whole output on a match; rotate the key then.
Still not caught: a key re-encoded some other way, chunks shorter than 16 characters with words
between them, or a description of the key in prose. The spend cap and the workspace limit bound
that damage. The model key is prepaid credit, as for builds.

**Not yet verified.** The workflow has not been run. Whether `--tools "Read,Glob,Grep"` is accepted
at the pinned Claude Code version, and the two model ids, are the first things the first run shows. Make that run a single small PR with `max_turns` 20. Also check in that run that `--settings` is honoured with `--bare` and that a Read outside the input folder is refused (the Claude Code docs say so; it has not been run).

## Self-check

The builder rules (`ci/agent-build/prompt.md`) end with a required self-check, answered in the PR
body under `Self-check`: each done-when item of the issue (met with the test name, or not met and
why); the red-first output (the failing test run before the fix); which doc changed or why none;
a fail-open hunt of five one-line answers (text normalization and look-alikes; latest event,
corrections and rerun retries; identity under a second name or path; every missing or empty input
refuses, with a test; no fallback turns a failure into success); and claims, meaning the body
states only results whose output it shows and anything not run is listed under `Not done`. The
builder also reads every file in the checkout that the brief names before writing code (the
sandbox has no GitHub token and no web tools, so anything from a pull request or comment must
already be pasted into the issue body by the PO) and prefers the approach the brief names. The effort level is `high` for every run.

## Trust model

- The only spender is the owner: a dispatch needs write access and the gate pins the actor, the
  issue author and the label to `zernst3`.
- The model key lives in the `agent-pilot` environment and is read by one step of the `agent` job.
  That step starts Claude Code through `env -i` with a short allow list, so the agent's environment
  holds `ANTHROPIC_API_KEY` and no GitHub token. The checkouts keep no credentials and the agent
  has no push path.
- **Residual risk, stated plainly.** The agent is the runner user with sudo and docker, which is
  root on the runner for practical purposes. A prompt injection (for example through a file or a
  web page the agent reads) could therefore reach the job's `GITHUB_TOKEN` (read-only on this job),
  the Actions runtime token (this run's artifacts, and the Actions cache) and the API key, and Bash
  has the runner's network. Claude Code cannot block `curl` from Bash; the prompt forbids it. The
  brief is owner-written, but nothing sandboxes the agent. The money cap is the prepaid credit; use
  a key made only for this pilot in its own workspace with a spend limit. Rotate it after.
- Owner decision, 2026-12-14: the ungated builder is accepted. AGENTS.md rule
  CUSTOM-agents-locked-to-gate (agents run with file-writing built-ins stripped and tools limited to
  the gated MCP server) does not apply to these dev builders, which run with Bash, Edit and Write and
  no gate. It still applies to Camerata's product agents.
- `--bare` turns off Claude Code's automatic loading of CLAUDE.md, hooks, skills and MCP servers
  (https://code.claude.com/docs/en/headless, "Start faster with bare mode"), so nothing is loaded
  for the agent. The first line of the `-p` prompt therefore names AGENTS.md and CONVENTIONS.md, and
  the appended prompt repeats it.
- The `publish` job has the write token and no key and runs no agent code. It reads the bundle with
  git and refuses anything but one new branch of the computed name.
- The repository is public, so an artifact can be downloaded by any GitHub user. Before the upload,
  `scripts/agent-build-scan.sh` searches every output file and every agent commit for the literal
  key. On a match it removes everything except the exit code, the start commit and a numbers-only
  usage file, fails the run and publish comments that the output was withheld (no push, no PR).
  Rotate the key then. The key never appears in the scan's output. The scan reads raw git objects
  (binary files, files with a diff attribute and author or committer names included) and fails
  closed: only a clean "no match" passes, so a grep error, a git failure or an empty key withholds
  the output, and the upload step runs only when the scan reports `clean` or `withheld`. **It
  catches accidents, not a deliberate leak:** an agent with Bash and network could send the key out
  another way. The money cap is the prepaid credit.

  One assumption is not verified: a step writes `clean=true` or `withheld=true` to its output file
  and then may exit 1 (a withhold fails the run), and GitHub keeps that output for later steps.
  If it does not, the upload is skipped and the run is red with no artifact; publish then says the
  output was not uploaded. That fails safe: nothing leaks, and the cost is only a missing usage
  artifact. The first real run shows which it is.
- Everything the agent writes is treated as untrusted in publish: the usage numbers are coerced to
  numbers, and the summary reaches GitHub only as the PR body file, with a zero-width space after every `@` so
  a mention pings nobody.
- The trusted scripts and the prompt come from the workflow's own ref, not from the base branch the
  agent builds on.

## Cost and caps

- The credit on the API key is prepaid with auto-reload off: that is the hard ceiling.
- `--max-budget-usd` (input `max_budget_usd`, default 15, ceiling 50 in the gate) stops the run when
  Claude Code's estimate reaches it. It is a soft cap: the response that crosses it finishes, and
  the estimate is client-side, so leave headroom.
- `--max-turns` (default 200), the 150 minute `timeout` on claude and the job's 180 minute
  `timeout-minutes` stop a run that loops.
- One run per issue at a time (a `concurrency` group per issue; nothing is cancelled). GitHub gives
  no cheap cap on runs across different issues; dispatch one at a time unless you want several.

### DeepSeek runs: the real cost meter and cap

Claude Code prices every token at its own Anthropic table, so `--max-budget-usd` ends a long
DeepSeek run at a made-up cost: one long build (#1104) was stopped at an estimate that was many times
the cost at OpenRouter's prices for its token counts. For provider `openrouter` the workflow
therefore meters the run itself:

- **Prices.** The step "Read the model's prices" fetches OpenRouter's public models list
  (`https://openrouter.ai/api/v1/models`, no key is sent) and `scripts/agent-build-prices.sh` takes
  the pinned model's `prompt`, `completion` and `input_cache_read` prices, plus its weekday UTC
  windows (`overrides`, where the price can double). The cache write price is the list's
  `input_cache_write` when it has one, else the prompt price. The log line names the model, the base
  prices, the number of windows and the highest price any window has. If the fetch fails, the list
  is odd (a price that is not a number, or a window bound or window price that is present but not a
  number at or above 0) or the model is missing, `ci/agent-build/openrouter-prices.json` is used:
  the HIGHEST known price of each kind, no time windows, and the log says FALLBACK. A run never starts with no
  price: with no usable fallback the step fails. Refresh the fallback from the list now and then; it
  only matters when a live read fails.
- **Meter.** `scripts/agent-build-progress.sh` counts each assistant message's usage once by
  `message.id` (a repeated id adds only what grew), prices it at the price in effect at that moment
  and prints `turn N, cost $x.xx` every 10 turns. The `done` line shows the metered cost.
- **Cap.** Input `max_cost_usd` (default 2, at most 10, openrouter only). When the metered cost
  passes it the script sends SIGTERM to the claude run (`timeout` passes it on); the last log line is
  `done: stopped at the real cost cap ($x.xx of $y)`. The run is red (claude exits non-zero) and the
  commits made so far are still published. If the signal cannot be sent (the process id file is
  missing or the process is gone) the run keeps going: the last log line then reads `done: passed the
  real cost cap ($x.xx of $y), the stop was not sent (no_pid or failed)` and keeps the result's own
  done line above it, and the usage comment says the run was not stopped by the cap. Claude Code's own `--max-budget-usd` is set to 50 for
  openrouter runs, so its wrong estimate never stops them. Anthropic runs are unchanged.
- **Usage comment.** It leads with `Cost (OpenRouter prices at run time)` as its first bullet, says
  whether the cap stopped the run and labels Claude Code's figure as Anthropic-priced and wrong for
  this model. Its closing paragraph names the metered cost, the cap and the OpenRouter dashboard as
  the bill. The meter
  writes `cost.json` (numbers only) into the agent-out artifact; publish coerces it like the result.
  A run whose output the key scan withheld has no cost line.
- Not covered: the clock for the price windows is the runner's, read when each event arrives, and the
  OpenRouter dashboard is still the bill. `scripts/test-agent-build-cost.sh` tests all of this with a
  stub price list and no network.

## First runs

1. `smoke=true`: one turn, no docker, no commits. It proves the install, the model id, the flags and
   the usage comment for a few cents. Do it once per model id.
2. One tiny real brief (for example "add one sentence to a doc") with `max_turns` 15 and
   `max_budget_usd` 2. Smoke does not exercise docker, the bundle, the push or the PR creation; this
   run does. It needs the test container PR's scripts (`scripts/in-test-image.sh`,
   `ci/test-image/`) on the base branch first.

When you review an agent PR, look first at `CODEOWNERS`, `scripts/in-test-image.sh`,
`scripts/ci-free-disk.sh` and `ci/test-image/` even though the check refuses them: they run in the
next agent job.

## Tokens and cost per feature

After the run, `publish` comments on the issue with the model, the input, output, cache read and
cache write tokens, the turns and the cost in USD, read from the JSON result (`modelUsage` summed
over models so subagents count; `total_cost_usd` for the cost). The cost is Claude Code's own
estimate, not the bill; the Anthropic console has the bill. For an openrouter run with a cost meter
the comment leads with the metered cost and labels this estimate wrong for the model (see "DeepSeek
runs: the real cost meter and cap" under "Cost and caps"). The comment is posted on every path:
when the agent made no commits, when it failed or timed out (the comment then says so and gives the
exit code) and when the push or the PR creation failed.

## When a run fails

When a job of a run fails or hits its timeout, the `report` job runs. It adds the label
`agent-build-failed` to the issue and comments the run link, the failing job and step names (from the
Actions API for that run) and up to 20 lines of the agent's stderr. Those lines come only from the
`agent-out` artifact the key scan cleared; with no artifact, or a withheld one, the comment says so
and shows no tail. It also adds one line (issue, step, run link, date) as a comment on the open issue
titled "Agent build failures", creating it when missing. Pin that issue once by hand (the workflow
token cannot pin). A comment, not a body edit, so two runs failing at once never lose a line. The job
holds only `issues: write` and `actions: read`, no key, and runs no agent code. A gate refusal and a
user cancel are not reported. To recover, rerun if the cause looks temporary, or fix the base and
dispatch again. A later run for the same issue that ends well removes the label (the publish job's last
step). The report script is `scripts/agent-build-failure-report.sh`.

Every build starts from feat (base `feat/audit-report-export`), which has `scripts/in-test-image.sh`.
An old base has no such script, so the "Build or load the test image" step fails and the report job
says so. A merge round starts from feat too: its brief's first line is a `MERGE ROUND` heading naming
the old PR branch, the agent runs `git merge --squash origin/<that branch>` (the one exception to the no-merge
rule; the work checkout uses `fetch-depth: 0`, so every branch is there), resolves conflicts and makes
one ordinary commit, and the publish job opens a new PR into feat. Merge rounds squash-merge the old
branch because the check reads a plain merge commit against each parent and would list every protected
path feat changed since the fork. A merge round whose PR branch itself changes protected paths is refused by design,
and those rounds are merged locally.

## Tests

`scripts/test-agent-build-gate.sh`, `scripts/test-agent-build-publish.sh`,
`scripts/test-agent-build-progress.sh` (a hand-written sample stream, made-up data),
`scripts/test-agent-build-failure-report.sh`, `scripts/test-agent-build-workflow.sh` and
`scripts/test-agent-review.sh` (header `# script-test-runner: linux`; it stubs `gh` and covers the review
gate, the splitter, the label choice, the masking and the usage sum) are run by hand
(`bash scripts/test-agent-build-progress.sh`). At this commit no CI job runs them: there is no
`scripts/ci-script-tests.sh` and no Script tests workflow in the tree, so a new test is not picked up
by any glob. The publish test builds its bundle with
`scripts/agent-build-collect.sh`, the code the workflow runs. The workflow itself has not been run.
