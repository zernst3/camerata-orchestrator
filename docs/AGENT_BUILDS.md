# Agent builds on GitHub

`.github/workflows/agent-build.yml` runs a Claude Code builder agent on GitHub's servers, paid from
an Anthropic API key, so a builder can harden Camerata (click-throughs and fixes) without loading
the owner's Mac. It builds one issue and opens a pull request: ready when the in-job critic approved and the precheck is clean, a draft otherwise (see "Warm loop" below). It never merges anything.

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
| `max_budget_usd` | 15 | Cap on the run's spend, above 0 and at most 50. |
| `critic_model` | `claude-sonnet-5-5` | `claude-sonnet-5-5` or `claude-opus-5-5`: the model of the in-job critic ("Warm loop" below). With `provider=openrouter` the critic uses the builder's slug and this input is ignored. |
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
- Make the key on OpenRouter with its own credit limit. That limit is the money cap for these runs
  (see below). Rotate the key after the pilot.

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
`--bare`. How the commits and the PR name the model is in "Commit attribution" below.

**Cost.** `--max-budget-usd` is still passed, but Claude Code prices by its own table for Anthropic
models and misprices a DeepSeek model. No dollar amount is printed anywhere public. The money caps are the
rolling spend caps of "Spend cap" below, worked from tokens times a price table in the repository, and the
OpenRouter key's own credit limit stays as the last backstop.

**Warning from OpenRouter's page.** Claude Code is optimized for Anthropic models and may not work
correctly with others.

**The rule.** Only mechanical Camerata issues go to an openrouter run, and the first run for a slug
is a smoke run (`-f smoke=true`), which confirms the endpoint, the key and the slug for a few cents
before any real brief.

## What happens

1. **gate** (no model key, no environment; it holds the spend ledger key and the cap secrets, see Spend cap). `scripts/agent-build-gate.sh` fails the run unless the issue is
   open and is an issue (not a pull request), its author is `zernst3`, it has the labels
   `agent-build` and `refined` and both `github.actor` and `github.triggering_actor` are `zernst3`. It validates
   the inputs and checks that `base` is a real branch that carries `scripts/in-test-image.sh` (a smoke
   run is not asked). A base from before the test container is refused here, before a runner
   starts, with "this base predates the test container; dispatch from feat/audit-report-export and
   name this branch in a MERGE ROUND brief". When the brief's first line is a `MERGE ROUND` heading
   (any letter case, an optional `#` run in front), it must name an existing branch (a word with a
   slash, an optional `origin/` in front) other than the base; otherwise the gate refuses. Only the
   first line is read, as the prompt reads it. The brief saved for the agent is the issue
   **body only**. The gate never asks for comments: anyone can comment on a public repository, so a
   comment is a prompt-injection path.
2. **agent** (environment `agent-pilot`, `contents: read` and `actions: read`). Builds the test image,
   downloads and verifies the warm run's compile tree ("Compile cache" below; a failure builds cold), then runs
   `claude --bare -p` at a pinned version (`CLAUDE_CODE_VERSION` in the workflow, the npm `stable`
   tag) with `--model`, `--effort high` (both providers), `--max-turns`, `--max-budget-usd` and `--output-format stream-json --verbose`. Tools are
   Bash, Read, Edit, Write, Glob and Grep; WebFetch and WebSearch are removed. The Bash tool's time
   limits are raised to 60 minutes (`BASH_DEFAULT_TIMEOUT_MS`, `BASH_MAX_TIMEOUT_MS`) for a cold
   build. The agent follows `ci/agent-build/prompt.md` and runs every cargo, click-through and
   visual command through `scripts/in-test-image.sh`. It commits on a local branch
   `agent/<issue>-<run_id>`. Claude is stopped after at most 150 minutes a pass by `timeout`, so the
   next steps always run. The step runs the warm loop ("Warm loop" below): a builder pass, an in-job
   critic and at most two fix passes. The agent step's log shows a few short lines while it runs (see "What the log shows"
   below). `scripts/agent-build-collect.sh` then bundles the branch by name (the commits after
   the base commit the agent started from), and the job uploads the bundle, the PR summary, the
   JSON result, claude's stderr and its exit code. The job ends red when the exit code the warm loop
   writes was not 0 (the loop's: 0 after a draft reset to a green checkpoint, 97 on a refusal), after the upload.
3. **publish** (no key, no environment, write token). It runs even when the agent failed.
   `scripts/agent-build-check.sh` checks that the bundle holds only `agent/<issue>-<run_id>`, that
   the recorded start commit is in the history of `base` and under the bundle's tip (so the base may
   have moved on during the run), that there is at least one commit and that no commit touches a
   protected path (`.github/`, `.claude/`, `CODEOWNERS`, `docs/CODEOWNERS`, `scripts/agent-build*`, `scripts/test-agent-build*`, `scripts/red-first*`, `scripts/in-test-image.sh`,
   `scripts/ci-free-disk.sh`, `ci/agent-build/`, `ci/test-image/`, `.agent-out/`, matched in any letter case, and any path with a character outside plain ASCII refuses the bundle, so agent commits may only use plain ASCII file names; paths are read NUL
   separated with renames off, so a rename or any file name is covered). `scripts/agent-build-publish.sh` pushes only that branch, opens a
   PR against `base` (ready when the critic approved and the precheck is clean, a **draft** otherwise; see "Warm loop") with the summary as the body (by `--body-file`, cut to a safe size)
   and comments the usage on the issue. A refused bundle, a rejected push, a failed PR creation or
   a failed agent never skip the comment; they turn the run red after it.

**One PR per story (fix rounds, owner 2026-12-18).** A fix round is dispatched with `base` set to the
story's existing branch, `agent/<issue>-<old_run_id>`. It no longer opens a second PR. Publish treats a
build as a fix round when `base` is `agent/<issue>-<n>` for the SAME issue and the open-PR lookup
(`gh api repos/<repo>/pulls?head=<owner>:<base>&state=open`) answers exactly one PR whose head is that
branch in this repository (not a fork), opened by `github-actions[bot]`, whose base is not an `agent/`
branch or is another round of the SAME story (`agent/<issue>-<m>`, digits only, not `base` itself). The second
case covers stories built before one PR per story, which are chains of PRs, each on the previous
round's branch: a round onto the newest link updates that PR instead of adding another link (the merge
gate squashes the whole chain and closes the older links). Another story's agent branch is never
accepted. Then it pushes the checked tip onto `base` as a plain fast-forward (one explicit refspec, never
forced), opens no PR and comments on the existing PR with the run, the new head sha and the round's
summary (by `--body-file`). It records `agent-precheck` on the new head against the existing PR's body
and dispatches `ci.yml` (light, with the same full-suite fallback) and `script-tests.yml` on `base`,
and `red-first.yml` on the trusted branch picked from the existing PR's base, with that PR's number and
the new head. The usage comment names the PR. Fail closed:
- the branch moved since the build started: the push is rejected, nothing else is pushed, the PR is
  left as it was, the usage comment says so and the run is red; dispatch the round again;
- the lookup cannot be read (refused or not a list): nothing is pushed or opened, the usage comment
  says so and the run is red; it never falls back to a second PR;
- no open PR, more than one or one that fails the trust rule (another author, a fork, another
  story's `agent/` base, another head): a first round as below (a new branch and a new PR, ready or draft as in "Warm loop"); the usage comment
  says why it was not a fix round.

A first round (a `feat/` or `main` base, another issue's agent branch) and a merge round (dispatched
from feat) are unchanged: a new branch `agent/<issue>-<run_id>` and a new PR, ready when the critic approved and the precheck is clean, a draft otherwise ("Warm loop"). The publish job
needs no new permission for this: the push is `contents: write`, the lookup and the PR comment are
`pull-requests: write`.

A PR opened with the workflow's own token does not start a normal run, but a `workflow_dispatch` made
with that token does ("`workflow_dispatch` and `repository_dispatch` events always create workflow
runs"). So after the draft PR is opened the publish job runs `gh workflow run <file> --ref
agent/<issue>-<run_id>` for `ci.yml` and `script-tests.yml` (it holds `actions: write`
for this and nothing else). Each run reports its check runs on the branch head commit, where the agent
review reads them. Each dispatch is separate and non-fatal: a failed one warns, is named in the usage
comment and the run summary, and does not fail the publish or stop the others; start that workflow by
hand from the Actions tab. The one precondition is that the base branch's copy of each of those
workflows carries `workflow_dispatch:` (the dispatch uses the workflow file at the agent branch, which
starts from the base). Until it does, GitHub refuses that dispatch and the publish run logs the
warning. `ci.yml` is dispatched with the input `scope=light` (#1448), so an agent round gets the light
set: the changed crates, their dependents and the crates whose tests use them. If the base's `ci.yml`
has no `scope` input, GitHub refuses that dispatch; the publish step then dispatches the full suite
and says so in the run summary and the usage comment. See "Which branch gets which CI set" under Agent reviews.
The file does not need to be on the default branch: `ui-checks.yml` and `ci.yml` have been
dispatched on feature branches before they reached `main`. GitHub also creates `pull_request` runs for
the draft PR in an approval-required state; those held runs are expected noise, are never approved and
expire after 30 days. Read the diff before you trust the result: CI runs the agent's code.

**Red first (#1395).** The publish job also dispatches `red-first.yml`, but on a trusted integration
branch, never the agent branch and never the build's base input: `main` when the PR's base is `main`,
`feat/audit-report-export` otherwise. A fixed rule in the script picks it, because a round build's
base is the previous agent branch, whose copy of `red-first.py` would grade its own PR. The dispatch
carries `-f pr=<PR number> -f head=<the head sha it just pushed>`.
The red-first check is a guard: run from the trusted branch, the workflow file and `scripts/red-first.py` are
that branch's copy, so a builder's branch cannot change the check that judges it (and `scripts/red-first*`
is a protected path, so a builder cannot edit it on its branch either). The run reads the PR's code
only as the code under test. Its resolve job refuses, with a plain reason, a head that differs from
`head`, a PR that is closed and a PR whose base is neither the trusted branch nor an `agent/` or
`claude/` branch. A PR that is not a
`check:script` story ends green in seconds ("not a check:script story"). The `pull_request` copy of
the job stays for PRs a person opens; on an agent PR it sits at `action_required`, which is expected
and ignored by the EM's readiness check when a green dispatched run exists. This dispatch is separate
and non-fatal like the three above. It needs the trusted branch's `red-first.yml` to carry
`workflow_dispatch:` with the `pr` and `head` inputs, so the red-first feat PR must land first; until
it does, GitHub refuses the dispatch and the publish run logs the warning and names it in the comment.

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
[12:34] done: success, 87 turns, 12:34
```

- `turn N` every 10 turns.
- `tool <name>: ...` for Bash (the first 100 characters of the command), Edit, Write and MultiEdit
  (the file path, cut at 100). Read, Grep and Glob print nothing.
- `ERROR <tool>: ...` when a tool result is an error (the first 160 characters of its text).
- `done: <subtype>, <turns> turns, <duration>` at the end. No dollar amount: the repository is public (see "Spend cap").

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
| `model` | `opus` | `opus` maps to `claude-opus-5-5`, `fable` to `claude-fable-5-2` (security, gate and client-facing work). `prereview` is the cheap pre-review (see "The loop, in order" below). The mapping is in one place, `model_id` in `scripts/agent-review-gate.sh`. **Owner check: confirm both ids are right before the first run**; a wrong id fails the run at the first model call, after the gate. |
| `group` | `true` | `true`: one reviewer session sees every PR (cheaper, and it can see two PRs touching the same file). `false`: one session per PR, each with its own turn and budget cap. |
| `max_turns` | 120 | Cap on agent turns per session. |
| `max_budget_usd` | 10 | Cap on one session's spend (soft: one response can pass it; ceiling 50 in the gate). With `group=false` the run can spend up to the cap times the number of PRs. |
| `allow_red` | `false` | Owner only. `true` lets a review run although a required workflow is missing, running or red at the head. Needs `allow_red_reason`. |
| `allow_red_reason` | empty | Required with `allow_red`: three words or more on why the red is noise. It is printed into `ci.txt` and into the first line of the review comment. |

The row in the Actions list reads `review #<prs> | <model>`.

**Which model reviews what.** The default `model` is `auto`; setting it to `opus`, `fable` or `sonnet`
always wins. `sonnet` maps to `claude-sonnet-5-5` in `model_id`, the one place ids are mapped.

| Review | Model with `auto` |
|---|---|
| First round of a story | `opus`, or `fable` when the repository variable `FIRST_ROUND_MODEL` says so |
| Fix round (an earlier verdict of the Actions bot in the same PR, below; or, for a story from before one PR per story, the issue has a `## ROUND N FIXES` section, N of 2 or more) or merge round (a line of the PR body that is exactly `Replaces PR <n>`, a trailing period allowed) of at most 400 changed code lines | `sonnet` (turn off with `SONNET_FIX_ROUNDS=false`) |
| The same, over 400 changed code lines (tests excluded; `ROUND_MAX_LINES`) | the first-round model |
| A fix round with no earlier PR found to diff against | the first-round model |
| A round whose line count cannot be trusted (the previous head is not an ancestor; the compare holds 300 files or more; the compare could not be read) | the first-round model, with the reason in `round-kind.txt` |
| Only the gate's first read of the PR's comments (the one that looks for an earlier verdict) fails, and the later read succeeds | a first round on the first-round model, with the reason in `round-kind.txt` |
| The PR's comments still cannot be read or parsed on the later read (a persistent error or a malformed list) | no review: the gate refuses with `could not read the comments of #<n>` (for a paid review also when the comments are read again to build the review input) and nothing is spent |
| A same-PR earlier head that is not an ancestor of this head (a force push), or a compare that could not be read | a first round on the first-round model: the whole PR is reviewed and every finding blocks (no round diff, so the converge rule does not apply); the earlier verdict is still given as context |
| A group of PRs | the first-round model unless every PR qualifies for `sonnet` |
| Final round of a story with the label `fable-final`, or a PR touching `.github/`, `ci/`, `scripts/agent-*`, a gate or guard script, `scripts/red-first*` or `scripts/story-check.sh` | `fable` is required (below) |

**How a fix round finds its earlier round (#1480).** With one PR per story a fix round pushes onto
the same PR, so the gate looks there first. The earlier round is the latest verdict the Actions bot
posted on the PR for another head: a comment by `github-actions[bot]` (a comment by anyone else is
ignored, whatever it says) whose first line starts `Automated review (` and does not say
`HEAD MOVED` and whose line 3 is exactly `Head: <sha>` (where `scripts/agent-review-publish.sh`
writes it on every review, paid or pre-review; the same line anywhere else is model text and does not
count). A paid review counts only paid verdicts: a pre-review is never the earlier round of a paid
review, so a story's first paid review stays a first round however many pre-reviews came before it.
A pre-review run also counts earlier pre-reviews (`Pre-review (`). The round is diffed against that
head (`round-kind.txt` says `fix round in this PR against <sha>`) and the verdict's whole body, its
must-fix list, is the first section of `earlier-reviews.md` (`Earlier round in this PR #<n> (head
<sha>)`). The first line of the review comment then carries `| earlier head: <sha>` (a following `| allow_red: ...` part may come after it, and a merge round against another PR's head carries it too; a first round that has no round diff names no earlier head). Only when no such
verdict exists does the gate fall back to the older paths: a merge round (an exact `Replaces PR <n>`
line, diffed against the replaced PR's last head), then a `## ROUND N FIXES` section with a lower
numbered earlier PR. No earlier verdict in the PR, no replaced PR and no earlier round PR means a first
round. Comments are read twice. If only the first read (which looks for the earlier verdict) fails,
the review is a first round on the first-round model with the reason in `round-kind.txt` (fail closed):
never a fix round with no must-fix list and never one of the fallback paths. If the comments still
cannot be read or parsed on the later read, the gate refuses with `could not read the comments of #<n>`
and no review runs. A same-PR earlier head is in the review checkout only as an ancestor of the PR head
(the workflow fetches no other PR for it, since `refs/pull/<n>/head` is the new head now), so when the
compare does not prove it is an ancestor (a force push), or cannot be read, there is no round diff and
the review is a first round in substance: `round-kind.txt` starts `first round (` and names the earlier
head and the reason, the first-round model reviews the whole PR and every finding is blocking (the
"Fix rounds converge" rule of the prompt applies only to a round that starts `fix round` or `merge round`).
The earlier verdict is still the first section of `earlier-reviews.md`, as context. A paid review comment from before PR 1501 has no
`Head:` line and so is not found; such a PR's next review is a first round.

The round diff is the new head against the previous round's head (for a merge round, the replaced PR's
last head), written as `round-diff.patch` next to `earlier-reviews.md`; the gate counts its changed
code lines from the compare API. The count is trusted only when the previous head is an ancestor of
the new head (so the compare and the round diff are the same diff) and the answer holds every file
(the API lists 300 at most); otherwise the more thorough review runs and `round-kind.txt` says why.
Earlier PRs and the previous round count only when they are in this repository (not a fork) and were
opened by the Actions bot or the owner, and a merge round replacing any other PR is refused. A
fix round's `Replaces` line is read only in the body of such a PR, so a stranger's PR cannot change
which model reviews or what diff it reads. The guarded-path rule checks both the old and the new
name of a renamed file.

An approval by any model other than `fable` (`sonnet` and `opus` included) of a story that needs a
Fable final says `needs fable final` in its comment and sets the label `needs-fable-final` instead of
`review:approve`, and removes a stale `review:approve` or `review:changes`; the story is not ready to
merge until a Fable review approves it, which sets `review:approve` and clears the label. The gate
writes `fable-required.txt` with the reason.
`sonnet` still hunts a fail-open or security bug anywhere in the PR (see the fix-round rule).

**No review until CI is green at the head.** A review spends money, so the gate checks first.
It refuses without spending anything unless every required workflow has completed with success at the
exact head sha the review will read. It reads the workflow runs at that sha for every event
(dispatched runs count) and takes the latest run of each workflow, so an earlier failed attempt does
not count against a later green one. The required workflows are one setting, `REQUIRED_WORKFLOWS` in
`scripts/agent-review-gate.sh`, as `Label=file.yml` entries separated by `;`. The default is
`CI=ci.yml;UI checks (Linux)=ui-checks.yml;Script tests=script-tests.yml`.
`ci.yml` is always required; any other entry is required once its file exists on the PR's base
branch. To change the list, set the repository variable `REVIEW_REQUIRED_WORKFLOWS`.

**Runners (owner, 2026-12-18).** Only the `agent` job of `agent-build.yml` runs on the arm runners,
where its build cache lives. The `gate`, `publish` and `report` jobs run only git, jq and gh, so they
run on `ubuntu-latest` (x64) and never wait behind the arm builds.

**UI checks run once, after the pre-review approves (owner, 2026-12-18).** The click-throughs take
about 80 machine-minutes, and on 2026-12-18 they were 23% of all runner time because every round ran
them. So the publish step no longer dispatches `ui-checks.yml`. A pre-review (`model=prereview`) of
an `agent/**` head does not wait for UI checks (missing, running or red; `ci.txt` says so). Once the
pre-review approves a head, UI checks are dispatched on it, and a paid review still requires them
green. A head that is not an agent's still needs them for a pre-review too. The gate runs the full UI
suite before anything reaches the integration branch. Pinned by `scripts/test-agent-review.sh` and
`scripts/test-agent-build-publish.sh`.

**One CI run per head.** `ci.yml` does not trigger on `pull_request`. It triggers on `push` (main,
`feat/`, `fix/`, `test/`, `chore/`, `docs/`, `integrate/` and `claude/` branches, the last being cloud
developer sessions) and on `workflow_dispatch` (the publish job). A pull request opened from one of
those branches already has its push run at the same head sha, so a `pull_request` trigger started the
whole suite a second time and doubled the queue on the account's 20 concurrent jobs. The review gate,
the merge gate and the autopilot find CI by head sha and workflow file, whatever the event, so they
read the push run. `agent/` branches are not listed: the publish job dispatches CI on them. `cloud/**`
is no longer used: no workflow or script creates a `cloud/` branch, so it is not in the push list.
Only a fork or a branch outside those prefixes is not gated until it is renamed or CI is dispatched
on it. A pull request into main from a `feat/` branch has no pull request run of its own now, so it
no longer gets a run that a pull request into main alone used to start; it has its head branch's push
run. `scripts/test-ci-one-run-per-head.sh` pins this.

**Which branch gets which CI set (#1448).** Agent branches get the light set: `ci.yml` is dispatched
with `scope=light`, and on an `agent/**` ref only, `scripts/ci-scope.sh` works out the changed crates
(the same rules as a `claude/**` or `cloud/**` push; every fail-closed case still gives the full
suite). `scope=light` on any other ref is ignored. `[full ci]` in a commit message is ignored on
`agent/**`; there the full suite comes only from a hand-started run, whose default is `full`. The
heavy informational jobs (the full-size rehearsals, the 30,000-row export and strict frontier) are
not conditioned on the event in `ci.yml` (no job there tests `github.event_name`), so they run in
every `ci.yml` run, which is now a push run or a hand dispatch; a pull request no longer starts one.
`scripts/ci-scope.sh` and a `scope` input are not in the tree yet, so `scope=light` is not read here
and every run is the full set until they land. The gate
tells a light run from a full one from the run's jobs alone, never from a title, an input or
anything the branch writes. A run is the light set when the job `Changed crate tests (light set)`
succeeded and every test partition and long test job was skipped. It is the full suite when every
partition and long test job succeeded. The gate accepts a green light run only when the head branch is
`agent/**`; any other mix is refused, and so is a CI run whose jobs cannot be read. `ci.txt` has a
line `CI: light set` or `CI: full suite`, and the first line of the review comment ends with the same
words after `| `. For a light run `ci.txt` also has `CI crates: <n>`, read from the name of a step of the
light job (`Light set crates: <n>`), or `unknown` when that cannot be read; the count never refuses a
run. A light run is refused when an earlier `ci.yml` run at the same head is red and not a light run
(failed or timed out, and the light job did not run: a build that failed before the tests counts as
a red full run). A cancelled earlier run is not counted. The review prompt tells the reviewer
what `CI: light set` means. A light run on an agent head is never the last word: the gate branch runs the full
suite before anything reaches the integration branch.

The commit status `agent-precheck` (`REQUIRED_STATUSES`) is required of every agent PR (head branch
`agent/**`) once `scripts/agent-build-precheck.sh` is on `main`; what the PR's base tip carries does
not matter, because a first round PR's base never has the status. A pending or error status counts
as red. A PR that is not an agent PR is not held to it, and `ci.txt` says so.

Red first is required only of a story with a check script, which the gate reads from the `check:script`
label on the PR's linked issue, never from finding a result. It is matched by the artifact
`red-first-result-<head sha>`, and trust comes from the run behind it, never from the artifact's name
or the result file's own fields. The gate reads the run and requires all of: it is this repository's
`red-first.yml`; it is the run the artifact names; it ran in this repository (not a fork) and its
head repository id and head sha equal the artifact's; its event is `workflow_dispatch` (a
`pull_request` run uses the PR's own copy of the workflow, so it never counts); its branch is in
`RED_FIRST_TRUSTED_REFS` (default `main,feat/audit-report-export`, set in the trusted checkout); and
it completed with success. Any read failure refuses. A check-script story
with no such result is refused, and a story without the label needs none (`ci.txt` says
`not a check:script story`). Red first does not run on `agent/**` bases, so a fix round of a
check-script story uses the result of that story's first-round head: the lowest numbered earlier PR
that names the issue, is in this repository (not a fork), is on an `agent/` branch and was opened by
the Actions bot or the owner. With none, the gate refuses. The first-round PR's current head is
used, so a branch pushed after its Red first run reads as missing and is refused (fail closed), and
result artifacts expire after 14 days. #1434 still adds three things: the one shared check that every future
consumer calls; the tag-named-like-a-branch rule (`ref_type == branch`); the refusal of empty
`EXPECT_HEAD` and `EXPECT_BASE` in `scripts/red-first.py`.

A refusal prints one line per workflow that is missing, running or red, with the names of the
failing jobs (job names, not test names), so the operator can paste them into the next round for the
builder. A query that fails, returns nothing or cannot be parsed refuses too, and a workflow with no
run at the head counts as missing, never as green. The gate reads the PR's head again at the end,
and the publish job reads it once more before it comments: a head that moved is refused by the gate,
and a comment for a head that moved says `HEAD MOVED` in its first line and sets no label.

**The loop, in order.** A story goes through these steps, each one a gate for the next:

1. The builder opens its PR.
2. `agent-precheck` (the check script) runs and its status is success at the head.
3. CI is green at the head (the rule above).
4. A pre-review runs: dispatch with `model=prereview`. It runs the same review prompt on the OpenRouter
   model named by the repository variable `AGENT_OPENROUTER_MODEL` (the one place that model is
   set; it must be a `deepseek/` slug), with the same input folder and the same read-only tools,
   and the OpenRouter key in place of the Anthropic key. Its comment starts `Pre-review (` and
   records `Head: <sha>`. It sets no `review:` label and is never a review round.
5. Fix loop. A pre-review that ends `VERDICT: CHANGES` writes its must-fix list to the top of the
   issue, between `<!-- prereview-fixes:start -->` and `<!-- prereview-fixes:end -->`, as
   `## PRE-REVIEW FIXES <k> for PR <n>`. Each pre-review replaces that section (it never stacks) and
   an approval removes it. The model's text is copied with every marker line dropped and every line
that starts with `#` escaped with a backslash, and round counting reads `## ROUND N FIXES` headings
only outside that block, so model text can never forge a round. Only issues the
   owner opened are edited. The builder fixes, steps 2 to 4 repeat.
6. A paid review (`opus` or `fable`) starts only when the latest pre-review of the PR is by the Actions
   bot (a `Pre-review (` comment from anyone else is ignored), is for the exact head sha and has
   exactly one well formed `VERDICT: APPROVE` line. No pre-review, a CHANGES one, one for an older
   head or one whose verdict does not parse is refused by the gate, which names the pre-review it
   found or says none.

Two things stop the loop. A pre-review that writes an `OWNER QUESTION:` line labels the issue
`needs-po`; the gate refuses a pre-review on such an issue until the label is lifted by hand. And the
safety cap: the gate counts the bot's pre-review comments on all PRs that mention the issue, and at
the cap it refuses. The `label-stuck` job then labels the issue `prereview-stuck` for the EM to decide.
Only PRs of this repository opened by the Actions bot or the owner count: a plain issue, another
repository's PR or a stranger's PR that names the issue changes nothing. A timeline that cannot be
read refuses the pre-review ("could not count"), never counts as zero. The `Head:` line of a
pre-review comment is the sha the review read, and is left out when that is unknown. A verdict line
may be indented, as in the paid review's own check; two verdict lines are unparseable.
The cap is the repository variable `PREREVIEW_CAP` (default 6). A pre-review run that fails or ends
with no verdict line leaves no approval, so it blocks the paid review.

**Owner override.** `allow_red=true` with an `allow_red_reason` of three words or more runs the
review anyway, for a red the owner has ruled is noise. It is owner only in code: the gate refuses
it unless both the actor and the triggering actor are the repository owner. The reason is printed
into `ci.txt` and after `allow_red:` in the first line of each review comment.

**Grouping limits and `review-alone`.** At most 4 PRs per run. A PR labeled `review-alone`, or whose
linked issue is labeled `review-alone`, must be reviewed on its own: the gate refuses any run with
more than one PR that includes one, whatever `group` says. Use the label for work that needs the
reviewer's whole attention (a security or gate change, a large diff).

**What the gate saves for the reviewer** (plain files, no secrets), per PR: the title, the body, the
base and head refs, the head sha and the age; every linked issue's body (the brief: a closing
reference or `Refs`, `Closes`, `Fixes` or `Resolves #N` in the PR body, at most 5); the PR's
comments and the issues' comments (round history and earlier reviews); `ci.txt` (the workflow
results, statuses and check conclusions at the head sha); and `base-ci.txt` (the same workflows and
statuses at the tip of the PR's base branch, marked with that sha, so a red the base shares can be
told from one the PR caused). Only the owner's and the Actions bot's comments are kept (each other one becomes a
`comment by <login> left out` line), and a linked issue not opened by the owner is skipped, with a
note in its place. A fix round now lands on the story's one PR ("One PR per story" above), so its
earlier verdicts are in that PR's own comments and the latest one is put first in `earlier-reviews.md`
(see "How a fix round finds its earlier round" above); stories from before that rule have a PR per round, so for each linked issue the gate also saves the review
comments of that issue's earlier PRs (open or closed, found from the issue's timeline, owner and
Actions bot only, the bot's pre-reviews left out) as `earlier-reviews.md`: a fix round reads the
earlier verdict there. With no earlier PRs the file is the single line `no earlier reviews`; a fetch
that fails refuses the review. The agent job then adds, per PR, `diff.patch`, `log.txt`, `merge-tree.txt`,
`changed-files.txt` and each changed file in full under `files/`. The reviewer follows `ci/agent-review/prompt.md`, the EM's checklist: the PR does
exactly the brief; tests are red first and assert; the docs match; the body claims only what was
checked; no client names, pricing or home-folder paths in public text; a round-N PR closes every earlier must-fix; the PR
merges cleanly (the `merge-tree.txt` result against the PR's base branch, naming conflicting files). A PR older
than 10 days also gets `STILL RELEVANT: yes|no|unsure` with why.

**What is not a must-fix, and fix rounds.** Commit message prose is never a must-fix, a failing
aggregate job is not a second finding from the job it sums and a prose-only slip in a PR body is a
non-blocking note unless it is in shipped docs or user-facing text. Em dashes and serial commas are
never a must-fix anywhere (the owner's rule: prose style is a warning, not a blocker); the reviewer
lists them as non-blocking notes, and a verdict whose only findings are those is APPROVE. The reviewer never asks for a
whole-crate run of `camerata-server`, `camerata` or `camerata-ui` (CI runs the full suite); it may ask
for a missing filtered run or a missing red-first run. In a fix round it first lists each earlier
must-fix as fixed or not fixed, and new must-fixes are allowed only for an earlier must-fix not
fixed, something the round's own diff introduced or a fail-open or security bug anywhere in the PR;
anything else is a non-blocking note. Non-blocking notes stay non-blocking, so whatever must change
goes in Must-fix. The prompt lines are pinned by `scripts/test-agent-review.sh`.

**What the comment holds.** Each PR gets one comment that starts with `Automated review (<model>,
API)`, then `Head: <sha>` (the head the review read, left out when that is unknown; #1480), holds that PR's section (what it does, numbered must-fixes as file:line, scenario and fix,
non-blocking notes) and ends with exactly one `VERDICT: APPROVE` or `VERDICT: CHANGES <n>`, then the
Claude Code footer. The label `review:approve` or `review:changes` is set and the other removed. A
PR whose section is missing, empty or without exactly one valid verdict gets no comment and no label
(fail closed: an unfinished review never looks approved); the run is red and the usage comment names
it. Every `@` in model text gets a zero-width space after it, so a mention pings nobody.

**The usage line.** One more comment on the first PR, `Agent review usage`, with the model, input,
output, cache read and cache write tokens and the turns, summed over every session
(`scripts/agent-review-usage.sh`, which reuses `agent-build-report.sh`). It carries no dollar amount (see
"Spend cap"). It is posted on every path: a withheld output, a dead agent and a
missing section all still get it.

**Trust model.** The gate job has read permissions only on the repository, no model key, but it holds the spend
ledger deploy key (write access to the private ledger repository) and the cap secrets, and in this workflow it also
parses PR text anyone can write, so it runs only repository scripts and never PR code; the agent job has the model
key and no GitHub token in its environment; the publish job has write permissions and no model key and runs no agent
code. The `spend` job (ledger deploy key, no model key, no repository write) writes the ledger entries, and
`spend-alert` (`issues: write`, no key) opens the cap issues.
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
of its parents. The repository's AGENTS.md and CONVENTIONS.md are copied into the input folder for it. Claude
Code runs with `--bare` and a new empty HOME for each session, so a CLAUDE.md, settings file, skill
or `.mcp.json` in a PR's changed files (written under `files/`) or in the checkout never loads; see
"Planted instructions (#1531)" in the Trust model below and `scripts/test-agent-build-isolation.sh`.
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

## Autopilot (GitHub)

`.github/workflows/agent-autopilot.yml` drives the loop above with no machine of the owner's on. Each
pass starts the next one at least 8 minutes after it began (GitHub's timer is best effort: on
2026-12-18 it started 2 of about 36 passes), with the timer every
15 minutes as the restart if the chain breaks (and by hand, with `dry` to print the plan and change nothing) it runs one pass of
`scripts/agent-autopilot.sh` from `main`. The pass makes no model call; it dispatches `agent-build.yml`,
`agent-review.yml` and the three check workflows. Its state is only what GitHub holds: runs at a head,
the bot's comments with their `Head:` line, the `agent-precheck` status, the issue body's first line
and labels. Per issue it works the newest open `agent/<issue>-...` PR opened by the Actions bot or
the owner in this repository, one step per pass:

1. A check (`ci.yml` and `script-tests.yml`, and `ui-checks.yml` only once the pre-review of the head
   approved it) running at the head: wait. None at all:
   dispatch it through the REST endpoint by file name (the CLI finds a workflow only on `main`, and
   these live on the integration branch) (CI with `scope=light`, the full suite when that input is refused). Red once: dispatch
   it again. Red twice: a fix brief from the failing jobs and error lines and a fix round. A red whose
   every error line is the package mirror or the network is run again instead, at most three runs.
2. `agent-precheck` missing or not success: the precheck runs from the `main` checkout against the
   PR's base, with no token in its environment. Exit 0 or 3 (warnings only) records success; exit 1
   writes a fix brief of the blocking hits and dispatches a fix round. A later round whose base is an
   earlier agent round has its merge check (check 7) run against `feat/audit-report-export`
   (`PRECHECK_MERGE_BASE`), where the merge gate lands the story: a conflict the gate found there is
   found again here and goes to a fix round. Against the earlier round it would merge cleanly, record
   success and send the PR back to the gate to conflict again, every pass. The publish step does the
   same for the first status of such a round, and both clear an inherited `PRECHECK_MERGE_BASE` for
   any other base.
3. No bot pre-review of the head: dispatch `model=prereview`. CHANGES: a fix round (the review run
   wrote the fixes block). APPROVE: UI checks (step 1), then one paid review (`model=auto`) per head.
   A fix round pushes onto the same branch, so the story keeps one PR (see "One PR per story"). A paid CHANGES writes a
   brief from its Must-fix section. A paid APPROVE whose `Head:` line is the current head starts the
   merge gate (below) while the repository variable `GATE` is `on`: at most one gate run queued, none
   within 15 minutes of the last one. An approval with no `Head:` line for the head (one written before
   paid reviews carried it) or one that needs a Fable final waits for the owner. The `Head:` line counts
   only as the comment's third line, where the publisher writes it. A head the gate marked
   `Merge gate: not ready` is not sent to it again until something that could change the answer
   happened after the marker (below), and one it marked `Merge gate: timeout` waits an hour. A gate
   dispatch GitHub refuses (the workflow disabled) is not tried again in that pass. It leaves no run
   and no comment, so nothing counts it toward a hold. The same goes for a refused check dispatch.
4. Issues labeled `queue:night`, `refined` and `agent-build` with no open agent PR get a first round on
   `feat/audit-report-export`, lowest `rank:<n>` label first, then by issue number.

A fix brief goes at the top of the issue as `## ROUND <N> FIXES for PR <pr> (autopilot, head <sha9>)`,
written once per PR and head, only on issues the owner opened. Model and log text in it is escaped as
the pre-review fixes block is. A fix round is
`agent-build.yml` with `provider=openrouter`, the `AGENT_OPENROUTER_MODEL` slug, `max_turns=150`,
`max_budget_usd=50` and `base` set to the PR's branch.

**What stops it.** An issue labeled `needs-po`, `prereview-stuck` or `autopilot-hold` is skipped. So
is an issue with a build queued or running. The pass labels an issue `autopilot-hold` (for the
owner) instead of a third attempt at the same step for the same head, when a brief would carry a
leak or hardware string (names that must never appear in this public repository come only from the
optional secret `AUTOPILOT_LEAK_EXTRA`, one extended regex), when a review run ends with no comment, when a verdict cannot be read and
after 3 paid reviews of one PR without an approval. Any answer from GitHub that fails or does not
parse skips that PR for the pass; the lists the whole pass needs fail the run.

**Settings.** The repository variable `AUTOPILOT` is the kill switch: the job runs only while it is
exactly `on` (`gh variable set AUTOPILOT --body off` stops it). `AUTOPILOT_MAX_BUILDS` (default 4)
holds new builds while that many agent builds are queued or running. `AUTOPILOT_PAID_CAP` (default 25)
holds paid reviews once that many were started in the last 24 hours. `MAX_ROUNDS` (default 6) caps the fix rounds of one
story: a seventh brief labels the issue `autopilot-hold` instead. A head whose commit date is in the
future is held (every per-head count is time since that date). A first round takes `queue:night` off
the issue before it is dispatched, so a story whose PR merged never gets a second first round.

**The token.** The job holds `contents: read` only. Both gates require the owner as the actor, so the
pass dispatches and writes with the secret `AUTOPILOT_TOKEN`: a fine-grained token of the owner for
this repository only, with Actions read and write, Issues read and write, Pull requests read,
Contents read and Commit statuses read and write. An empty secret fails the run. Tested by
`scripts/test-agent-autopilot.sh`.

**The runner pool (#1569).** The heavy-run cap above holds what the autopilot starts. How every job of
the account shares the 20 runners, with the measured load, is in [PIPELINE_MODES.md](PIPELINE_MODES.md).
The check workflows run their tests in 2 partitions, not 4, which saves 2 jobs a full CI run (`main`
keeps 4 until #942's fix, commit 0684f997, reaches it). They
can also wait in lanes: job-level concurrency groups that, while the repository variable
`RUNNER_LANES` is `on`, keep the check workflows to 11 jobs at once. With 4 agent builds and the
cache warm that leaves 4 runners for the control jobs. The merge gate's dispatches and CI's run on
its `feat/gate-*` push take the `auto` lanes, never those of pushes and pull requests. The lanes ship
off (ruled 2026-12-20), because by the measured load they cost throughput.

## Merge gate (GitHub)

`.github/workflows/agent-merge-gate.yml` lands approved agent PRs on `feat/audit-report-export` with no
Mac step. It runs `scripts/agent-merge-gate.sh` from `main` and makes no model call. The autopilot
starts it (step 3 above); the owner can also run it from the Actions tab, with `dry` to see the plan.

**What is ready.** A PR whose head is `agent/<issue>-...` in this repository, opened by the Actions bot,
whose base is the integration branch or an older round of the same story (`agent/<issue>-...`, the
stacked PRs from before one PR per story), and:

- no `autopilot-hold`, `needs-po`, `prereview-stuck`, `needs-fable-final` or `review:changes` label on the
  PR, the label `review:approve` on it, and no hold label on its issue (an issue the owner opened);
- the latest paid review (`Automated review (` by the Actions bot) has `Head: <current head>` as its
  third line, where the publisher writes it (the same line in the reviewer's own text does not count),
  no `HEAD MOVED`, no `needs fable final` line and exactly one `VERDICT: APPROVE`;
- the latest `agent-precheck` status at the head is success;
- Red first is success when the issue is labeled `check:script`, by the review gate's own rule
  (`red_first_state` in `scripts/agent-review-lib.sh`; a stacked round uses its first round's head).

The newest PR per issue is taken, oldest issue first, up to `GATE_MAX_BATCH` (repository variable,
default 4, at most 8). A PR with a paid review of its current head that is not ready gets a
`Merge gate: not ready` comment for that head (with `Head:` on its third line), and the autopilot does
not start the gate for that head again while the marker holds. Most reasons clear without a new head,
so a marker goes stale (`gate_marker_state` in `scripts/agent-review-lib.sh`, one rule for the gate and
the autopilot) once any of these happened after it:

- a label added to or removed from the PR or its issue, or the PR's base changed (a hold lifted, a
  `review:approve` that landed just after the review comment);
- a newer paid review comment by the bot;
- a newer Red first result for the head (a Red first run that was run again), from a run in this
  repository (a fork's run can upload an artifact with the same name);
- 24 hours (`GATE_MARKER_HOURS`): the backstop for a reason no event shows, such as a stacked round
  whose Red first is read at its first round's head. At most one gate run a day for such a head.

A ready PR that the squash step skips (nothing to land, its branch fetched at another sha, the
squash failed, the merge test failed) gets the same marker, so the autopilot does not start a gate run
for it every pass. A stale marker lets the gate run again; if the gate still refuses, it writes a new
marker, which holds. The gate writes a marker only when there is none for the head or the latest is stale, so the
two never loop. When the events or artifacts cannot be read, the autopilot does not start the gate
and the gate writes no marker. A precheck that is not yet success leaves no marker, since the
autopilot runs the precheck itself.

**What one run does.**

1. Squashes each ready PR onto the integration branch tip, one commit each: the PR title and number,
   the source head and the trailers of its commits. The squashes happen in a worktree of their own.
   The Actions bot is the author and the committer of each squash; the agent's commits keep theirs on
   the agent branch. The script sets that identity for every git write it makes, the squash merge
   included: a hosted runner has no git identity, and without one the squash merge fails for every
   PR (the first live dry run skipped all six approved PRs that way).
2. A PR that does not apply is never resolved by the gate. When it does not apply on the bare tip
   either, the gate comments `Merge gate: conflict` and sets the PR's `agent-precheck` status to
   failure, so the autopilot runs the precheck again (check 7, merge-tree) and sends the PR back for a
   round. One that only conflicts with an earlier PR of the batch waits for the next batch.
3. The name check: the file paths (old and new names), the added lines and the commit message with its
   trailers of each squash are matched against the secret `AUTOPILOT_LEAK_EXTRA` (one extended regex,
   case-insensitive). The diff headers are dropped by their position in the diff, so an added line
   that itself starts with `++ ` is still checked. A hit drops the PR, holds its
   issue and comments without the matched text; the text is printed nowhere. An empty or broken
   pattern refuses the whole run. Personal paths, `#[ignore]` on bug tests and fmt are not checked
   again here: the full CI at the gate sha runs those gates (`paths`, `ignores`, `fmt`).
4. Reads its own workflow's state (the in-flight stop below), writes the branch name down for the
   cleanup step, then pushes the batch tip to a new branch `feat/gate-<12 hex>` (never forced, never
   reused), dispatches
   `ci.yml` (no scope input: the full suite), `ui-checks.yml` and `script-tests.yml` on it and waits for
   all three (`GATE_WAIT_MINUTES`, default 240, polled every minute). A green CI run counts only when
   it is the full suite (its light set job did not run green); jobs that cannot be read are asked
   again, never read as green.
5. Green: reads each PR again whole (the PR, its labels, its issue, its comments) and runs every rule of
   "What is ready" again, so a hold label or a later paid `CHANGES` that came during the wait stops it.
   An answer that cannot be read is read once more after a short pause (`GATE_RETRY_SECONDS`, 20)
   before it counts as moved; still unreadable, it counts as moved (fail closed).
   Then it reads the workflow's state again and fast-forwards the integration branch to that exact sha
   with a plain push. If the branch moved (a push is rejected and the tip changed), a head moved or a
   PR is no longer ready, it starts over on the new tip, at most twice. A push refused while the branch
   did not move (protection, a hook, a lost token) stops the run, red. Each PR is then closed with a
   `Merge gate: landed` comment that names its commit and lists the three runs, older open rounds of
   the same story (the same issue number, exactly: `agent/70-1` is not a round of story 700) are
   closed as superseded, and the gate branch is deleted. The issue stays open for the owner.
6. Red: each PR gets a comment with the failing workflows, jobs and run links. In a batch the comment
   is `Merge gate: red-batch` and that PR goes alone next time (with no batch to blame, one PR at a
   time is the cheap way to find the cause). Alone, it is `Merge gate: red-alone` and the issue is
   held. A second red-batch at the same head holds it too.
7. Timed out: each PR gets a `Merge gate: timeout` comment for its head. A timeout is mostly the queue
   (on 2026-12-16 to 12-18 the gate CI took 55 to 251 minutes, most of it waiting for x64 runners, up
   to 105 minutes in the queue), so it does not send a PR alone; but the autopilot waits an hour after
   a timeout before it starts the gate for that head again, and the gate holds the issue after
   `GATE_MAX_TIMEOUTS` (2) timeouts at one head, so a head cannot loop forever.
8. Red or timed out: the gate's own runs still going at that sha are cancelled, so a red CI does not
   leave a 95 minute UI run behind it. Only runs of the gate branch are cancelled: after a landing the
   same sha is the integration branch's tip, and a run started there (a Red first run) is not the
   gate's. The run is red; nothing reaches the integration branch.
9. The gate branch is deleted on every exit after its push: landed, red, timed out, a restart, a
   dispatch or a push refused. The workflow's last step (`if: always()`) deletes every branch the run
   wrote down and cancels its runs, which covers a cancelled run and a step or job timeout.

Every GitHub answer that fails or does not parse refuses that PR; the open PR list unreadable ends the
run. The gate never pushes a sha whose three checks it did not see green.

**Settings.** The repository variable `GATE` is the kill switch: a real run happens only while it is
exactly `on` (`gh variable set GATE --body off`). It is read when a run starts, and the job token cannot
read repository variables, so to stop a run in flight disable the workflow
(`gh workflow disable agent-merge-gate.yml`, later `gh workflow enable`): the gate reads its workflow's
state right before the gate push and again right before the fast-forward and stops unless it is
`active` (an unreadable state stops it too). Cancelling the run also works; its last step then deletes
the gate branch. A dry run (`dry`) squashes locally, prints the plan
and pushes, dispatches and writes nothing, whatever `GATE` says. `GATE_MAX_BATCH` caps a batch and
`GATE_WAIT_MINUTES` the wait for the checks (both repository variables).
Only the owner may start a run: the script refuses unless the actor and the triggering actor are the
owner (the autopilot dispatches with the owner's token). One gate runs at a time (concurrency group
`agent-merge-gate`, never cancelled); the job's limit is 350 minutes and no attempt starts that could
outrun 330.

**The token.** The job token does every write: `contents: write` (the gate branch and the
fast-forward), `actions: write` (the dispatches and the cancels), `pull-requests: write` and
`issues: write` (comments, closing, labels) and `statuses: write` (the conflict status). The
integration branch has no branch protection and no ruleset (checked 2026-12-19:
`rules/branches/feat/audit-report-export` answers `[]`, the branch is not protected and the repository
has no rulesets), so the job token may push it; the publish job of agent builds already pushes agent
branches the same way. Pushes made with the job token start no `push` workflows, which is why the gate
dispatches the three checks, and why the fast-forward does not run the whole suite a second time on
the integration branch. The one thing the job token can never do is push a change to
`.github/workflows/` (GitHub gives it no workflows permission). Agent PRs cannot carry one: the build's
publish refuses `.github/`. The owner's `AUTOPILOT_TOKEN` is not used by the gate and needs no new
permission. If branch protection or a ruleset is ever added to the integration branch, the gate's push
is refused and the run is red (fail closed); the protection would then need to allow the Actions bot.

**Trust.** The gate adds one thing to the trust model: after the checks above it pushes the
integration branch. Who may trigger builds and reviews is unchanged. The PRs' code is only merged
with git in the gate job (no hook or filter is configured, so nothing in a PR runs there); the checks
run it in their own jobs.

**What moved to release time.** The private Mac script's per-merge steps that need a Mac (the
full-size rehearsal on the owner's machine, macOS signing and the `.dmg`, keychain and launchd checks,
the native click-throughs and the native visual check) are no longer part of landing a PR. They run at
release time, on the release candidate. The Linux click-throughs and visual check in the pinned test
container (UI checks) and the full-size rehearsals in CI (`feat/gate-*` runs them) stay on every merge.
The Mac script is not in this repository and is not changed here.

Tested by `scripts/test-agent-merge-gate.sh` (gh stubbed, git real against a local bare repository).

## Warm loop

The `agent` job builds, tests, critiques and fixes inside one VM, then hands over: the compile cache,
the test image and the checkout stay warm, so a fix costs a pass, not a new run. The loop is
`scripts/agent-build-loop.sh`, sourced by the "Run the agent" step, which holds the builder's command
line (every flag, env value and isolation rule of the single call it replaced).

**The passes.**

1. Pass 1 is the builder, as before. The builder writes `.agent-out/status.txt` with a first line
   `TESTS: GREEN` or `TESTS: RED` (`ci/agent-build/prompt.md`). A pass is green only when claude exited
   0 and that line says GREEN. The line is a claim, not proof.
2. Before builder pass 1 the loop records a baseline (`agent-build-planted.sh --record`): the paths of
   every untracked or ignored file in the tree whose name matches the rule below. The trusted compile
   cache (`work/target/test-image`) is in the tree, and a dependency there may ship an `AGENTS.md`, a
   `CLAUDE.md`, a `.mcp.json` or a `.claude` folder the builder never touched; the baseline keeps those
   from refusing every run. Before the critic, `scripts/agent-build-planted.sh` checks the work tree
   against it: every commit after the start commit and every uncommitted change counts, and an
   untracked or ignored file counts only when it is not in the baseline, so a file the builder creates
   later (a gitignored one too) is still refused. Names are matched by one bash `case` per path
   before any fork, so a large cache costs one pass. The check uses the same rule `scripts/agent-build-check.sh` applies at
   publish (`scripts/agent-build-planted-lib.sh`). A `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`,
   `.mcp.json` or any `.claude` path the builder added or changed, at any depth and in any letter
   case, refuses the run: outcome `refused`, exit code 97, the critic never starts. Two cases follow.
   When the planted file is uncommitted, the loop commits nothing more and the builder's earlier
   commits are published as a draft. When the builder committed it, the publish check refuses the
   bundle and nothing is pushed. The run ends red either way. A critic reading a planted instruction
   file would be a prompt injection.
3. Only after that check passes is a green pass checkpointed: the loop commits the work tree in the VM,
   ending with the commit trailer, so the publish check's attribution rules still hold.
4. The critic is `claude -p` under `--bare`, with an empty HOME of its own, no MCP,
   `--permission-mode dontAsk` and `--permission-prompts none`. `--tools` and `--allowedTools` are
   Read, Glob and Grep only. `--disallowedTools` names Bash, Edit, Write, MultiEdit, NotebookEdit,
   WebFetch and WebSearch. Its settings are the reviewer's: reads only inside its input folder.
   Its prompt is `ci/agent-build/critic-preamble.md` followed by `ci/agent-review/prompt.md`. Its input
   folder holds `diff.patch` (the whole change against the start commit), `changed-files.txt`, each
   changed file in full, the base's `AGENTS.md` and `CONVENTIONS.md` and `test-evidence.txt` (the
   status line and summary, as claims). There is no PR body, commit message list or pasted log yet,
   and the preamble tells it to ignore all of those. It replies with numbered `MUST_FIX:` lines and a
   last line `VERDICT: APPROVE` or `VERDICT: MUST_FIX`. `scripts/agent-build-critic-verdict.sh` reads
   that strictly: any other shape (no verdict line, two verdict lines, an approve with must-fix
   lines, an empty reply) is MUST_FIX with a named reason, never an approval. A critic that crashes
   or runs out of time is not an approval either, and starts no fix pass.
5. On MUST_FIX the builder runs again, its input being the brief followed by the must-fix list. At
   most 3 builder passes in all (the first and two fix passes). A reply holding an `OWNER QUESTION`
   line starts no fix pass: the loop ends as a draft and the question and the items go into the notes.

**Time and money.** A new fix pass never starts with fewer than 35 minutes left in the job
(`LOOP_MIN_FIX_MINUTES` in the script, counted from the job's first step) or once the run's spend
(builder and critic) has reached `max_budget_usd`. A pass is shortened to what the job has left minus
15 minutes kept for collect, scan and upload. A pass also starts only when that time is strictly more
than its test stop line (`AGENT_TEST_STOP_MINUTES`: 40 for pass 1, 15 for a fix pass) plus 10 minutes of
working time, so a started pass is never already past its own stop line. In practice a fix pass needs
more than 40 minutes left in the job (with 50 left it gets 35 and a stop line of 15); pass 1 needs more
than 65. Otherwise the loop ends as a draft and says so in the notes. The job's `timeout-minutes` is 300 (it was 180), and
`JOB_LIMIT_MINUTES` in the run step must say the same number. A single pass is still capped at 150
minutes by `AGENT_LIMIT_MINUTES`.

**Ready or draft.** The critic approving a green pass gives outcome `ready`; the `agent` job's output
`outcome` carries it to `publish`, which opens a READY pull request, but only when the agent exited 0
and the precheck found nothing. Everything else is a draft: out of time or budget; MUST_FIX after the
last pass; a crashed critic; a pass that was not green. When some pass was green, the tree is
first reset to the last green checkpoint (later work is dropped) and the draft's body lists the open
must-fix items from the loop's notes. A run in which no pass was green keeps the old failure path: no
critic, the builder's own exit code and whatever it left. A fix round onto an existing pull request
opens no pull request, so the outcome only changes its comment.

**Trust boundary.** The critic's verdict is ADVISORY. It never merges anything, it never replaces the
independent review of `agent-review.yml`. The CI run on the pushed head and the merge gate are
still required. The builder never merges either. The planted file check runs before the critic and
again at publish (the check against the bundle), and the rest of the publish check (protected paths,
trailer, ancestry) is unchanged. The `agent` job gained no token and no permission. `outcome.txt` is
written by the loop after the last builder pass; a builder that raced it could at most make a
non-merging pull request ready, which the review and CI still gate. The critic's must-fix text is
data from a model that read the builder's tree: it is passed to the next builder pass and into the
draft body (zero-width space after every at sign), and never run. The loop runs git with no hooks and
no external diff, and with no environment keys, because the builder wrote the repository's config. The
`--allowedTools Read,Glob,Grep` entry is a bare Read, so the read confinement comes from the settings
file (reads outside the input folder blocked and denied), as for the reviewer. Tested by
`scripts/test-agent-build-loop.sh`.

## Precheck

`scripts/agent-build-precheck.sh <base-ref> <head-ref> <body-file>` finds mechanical slips before
any review is paid for. It checks: (1) no em dash or en dash and (2) no serial comma in the added
lines of `*.md` files, the PR body and the commit messages new on the PR (a heuristic that prints
each phrase; a code span counts as one word, fenced blocks are skipped and consecutive added lines
are read as one paragraph, so a list wrapped over two lines is caught); (3) every rule ID cited is
defined in `AGENTS.md` or `CONVENTIONS.md` on the base (`RUSTSEC-`, `CVE-` and `GHSA-` advisory ids
are not rules and are skipped); (4) the body has a `Smoke test:` line and `Self-check`
and `Not done` headings; (5) each cargo or script test command under the `How it was tested` heading
is followed in the same block by a pasted result line; (6) every `#[test]` function the diff removes
is named in the body; (7) `git merge-tree` against the base is clean (against `PRECHECK_MERGE_BASE`
instead, when that is set: the autopilot sets it to the integration branch for a later round based on
an earlier one). Checks 1, 2, 4 and 5 (prose
and proof format) are warnings, never blocking (owner, 2026-12-18: on that day about 80 of 90 hits
in the script-written fix briefs were prose, and each cost a full round of build, CI and UI checks).
They are still listed and fixed later as debt. It exits 0 when clean, 1 when at least one blocking
hit (3, 6 or 7) is found, 3 when the only hits are warnings, with one `check N:` line per hit, and 2
when it could not run. The builder runs it after its last commit with the summary written, and again
until it exits 0 or 3 (the prompt says so; it reads commits, so an earlier run misses the last one). The agent job copies the script from its trusted checkout to
`.agent-out/agent-build-precheck.sh`, because the base the agent builds on may not have it yet.
The publish step runs it again on the pushed head and records the result as the `agent-precheck`
commit status (the publish job holds `statuses: write` for this): success for a clean run and for
warnings only (the warnings go in the usage comment), failure for a blocking hit and for any error,
with the hits in the usage comment. If GitHub refuses the
status call the run is not failed and the usage comment says the status was not recorded. A failed
status never blocks the push; the review gate (#1417, once it lands) refuses a head whose status is
not success. It runs on every agent PR, so fix rounds and merge
rounds are checked too. Tested by `scripts/test-agent-build-precheck.sh`.

## Self-check

The builder rules (`ci/agent-build/prompt.md`) end with a required self-check, answered in the PR
body under `Self-check`: each done-when item of the issue (met only with a pasted output line and
the test name, otherwise not met; "met" next to a gap named under `Not done` is written "not met");
the branch table: every new `match` arm, `if` or `else` branch, early return and fallback with the
test that reaches it, and for each one a mutant (break the line, run the filtered test, paste the
failing line, restore and check the restore with `git diff`). At most 8 branches are proven by
mutant per build (the default), with error, refusal and fallback branches first; the rest name their
test, are marked "test named, mutant not run" and are listed under `Not done`. In a fix round only
what the round lists changes, and any branch a fix adds gets the same line and mutant. The self-check
also holds the red-first output (the failing test run before the fix); which doc changed or why none;
a fail-open hunt of five one-line answers (text normalization and look-alikes; latest event,
corrections and rerun retries; identity under a second name or path; every missing or empty input
refuses, with a test; no fallback turns a failure into success), each answer naming a test or a
`file:line` (an answer with neither counts as "not checked"); and claims, meaning the body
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
- **Planted instructions (#1531).** Without `--bare`, Claude Code 2.1.345 loads CLAUDE.md,
  CLAUDE.local.md and `.claude/CLAUDE.md` from its working folder and its parents, and from every
  folder it reads a file in (a PR's `files/<path>` in the reviewer's input folder included); runs
  the hooks of `.claude/settings.json` and `settings.local.json`; starts the servers of `.mcp.json`;
  lists `.claude` skills and agents. It also loads AGENTS.md wherever it finds no CLAUDE.md. Three
  layers keep all of that out of both agents:
  1. `--bare` on both command lines (the reviewer in `agent-review.yml`, the builder in
     `agent-build.yml`).
  2. HOME is a new, empty folder under `RUNNER_TEMP` for every Claude process (one per reviewer
     session), so the runner's user-level `~/.claude/` (CLAUDE.md, settings, hooks, skills, agents)
     and `~/.claude.json` (MCP servers) never load, even if `--bare` were dropped. If the folder
     cannot be made, no session starts. The builder's cargo commands run in the test container,
     which sets its own HOME and CARGO_HOME, and git takes the author from the checkout's config.
  3. The publish check (`scripts/agent-build-check.sh`) refuses a bundle that adds or changes
     a `.claude` folder at any depth and a CLAUDE.md, CLAUDE.local.md, AGENTS.md or `.mcp.json` in
     any folder, in any letter case (a symlink under one of those names too), so a builder PR cannot
     plant one for a later run that does not use `--bare`. Only the exact name counts:
     `claude.md.txt` or `myCLAUDE.md` passes. The root AGENTS.md is generated by camerata and
     changed by the owner, never by a builder.

  `scripts/test-agent-build-isolation.sh` proves the first two. It cuts the `run:` block of "Run the
  reviewer" and of "Run the agent" out of the workflows and runs each as the runner would, against
  a fake runner whose every folder holds a planted CLAUDE.md, CLAUDE.local.md, AGENTS.md,
  `.claude/CLAUDE.md`, settings with a hook on every event, a skill, an agent, a command and a
  `.mcp.json` server, each with its own marker, plus the same at user level in the runner's HOME.
  A stub `claude` records the command line (`--bare` once, the new empty HOME, no flag that loads
  more config, the allow-listed environment). Then the real Claude Code of the pin runs against a
  fake Messages API on 127.0.0.1 (no key, no network) that records every request and makes the
  agent read files next to the planted ones: no marker reaches the model and no hook or server
  runs. Controls with `--bare` removed show each kind of planted file does load, so the clean run
  is not a blind one, and that the empty HOME alone keeps the user-level files out. It needs the
  pinned Claude Code (`CLAUDE_BIN=<path>`, see the script's header) and makes no paid call.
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

## Test scope and time limit

The agent has a real deadline and a test scope, so a build lands with its tests named instead of
timing out with no commit (#1407). In the first build that showed it, whole-crate runs of the three
largest crates took about two hours of a 150 minute limit.

- **One limit.** `AGENT_LIMIT_MINUTES` in the run step (default 150 minutes) is the only place the
  number lives. The `timeout` that stops claude reads it, and so does the deadline.
- **A deadline the agent can read.** The run step passes `AGENT_DEADLINE_EPOCH` (now plus the limit,
  in Unix seconds) through `env -i`. If it cannot be computed the agent does not start.
- **Order of work.** Red-first test, fix, filtered tests, fmt, clippy, commit and the summary. Only
  then extra filtered tests, if time is left.
- **Stop line.** When fewer than `AGENT_TEST_STOP_MINUTES` minutes remain before
  `AGENT_DEADLINE_EPOCH`, the agent starts no new test run. The warm loop sets the value for each
  pass and passes it through `env -i` like the deadline: 40 minutes for the first pass (the
  default when it is empty) and 15 for a fix pass. The prompt names the variable, not a number. It commits what passes,
  finishes the summary and lists what it did not run under `Not done`.
- **Scope.** The red-first test and the tests for the modules the diff changes, by filter
  (`cargo test --locked -p <crate> <module path or test name>`, or `--test <file>`), plus any test
  file that calls a public function the diff changes. Never a whole-crate run of `camerata-server`,
  `camerata` or `camerata-ui`; smaller crates may run whole. Click-throughs only by the filter the
  story names. No filter named means no click-through, and `Not done` says so. fmt on the workspace
  and clippy with `-D warnings` on the changed crates, all targets.
- **Merge rounds.** Resolve, then run the red-first tests of the story and the filtered tests for the
  files the conflicts touched, with the same stop line.
- **CI runs the light set per round.** CI (the light set) and Script tests run on every agent round;
  UI checks run once the pre-review approves the head, and the gate runs the full suite. A CI red is fixed in the next round, from the failure pasted into the issue.
- **No overclaiming.** "How it was tested" lists each filter and its `test result:` line and never
  says all tests pass. `Not done` always carries "Full suite left to CI." The agent review does not
  count that line as a must-fix, and still flags a missing red-first run or a missing filter for a
  changed module.

## Commit attribution

The workflow decides how a run is credited, and the builder only copies it (#1399).
`scripts/agent-build-trailer.sh` builds the line from the provider and the model id. The run step
passes it to the agent as `AGENT_COMMIT_TRAILER` and in the first line of the prompt.

| Provider | Commit trailer (last line of every commit) |
|---|---|
| anthropic | `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` |
| openrouter | `Model: deepseek/deepseek-v4.1-flash-1214 via OpenRouter` |

A run on another provider gets no `Co-Authored-By` line and no email address at all, because an
address would name a person or a company that did not write the commit. The pull request body keeps
"Generated with Claude Code" (Claude Code is the harness) and gets one more line under it, the same
shape on every provider: `Model: <model id> via <provider>`, for example
`Model: claude-sonnet-5-5 via Anthropic`. Publish adds that line itself and drops any `Model:` line
the agent wrote.

It fails closed. A model id with a character outside letters, digits, `/`, `.`, `-`, `_` and `:`, an
unknown provider or an unknown Anthropic model builds nothing, and the agent does not start. The
publish check (`scripts/agent-build-check.sh`) then refuses a bundle in which any commit does not
end with the expected line, or on a non-Anthropic run carries `noreply@anthropic.com`. A
non-Anthropic run carries no `Co-Authored-By` at all: the publish check refuses any commit whose
message holds that trailer, whatever the address and wherever it sits. The trailer script runs under
`LC_ALL=C`, so a non-ASCII model id is refused under any caller locale. A provider the check cannot
place is refused too.

The commit author and committer address follows the provider too, chosen by the same script
(`agent-build-trailer.sh author-email`) in both places the workflow runs `git config user.email`.
Anthropic runs keep `noreply@anthropic.com`. Any other provider uses `agent-build@camerata.invalid`.
Why `.invalid`: it is a reserved top-level domain (RFC 2606) that no account can verify, so GitHub
links the commit to no one. A `users.noreply.github.com` address would link it to whoever holds that
login, and anyone can register one. The address is held in one place, a constant in
`scripts/agent-build-trailer.sh`; the workflow and the publish check both read it from there. The
author and committer name follows the provider the same way (`agent-build-trailer.sh author-name`):
Anthropic runs keep `camerata-agent`, any other provider uses the model text, for example
`deepseek/deepseek-v4.1-flash-1214 via OpenRouter`. On a non-Anthropic run the publish check refuses a commit whose author
or committer email is anything else, and still refuses an Anthropic address.

## Cost cap

- The rolling spend caps of "Spend cap" below refuse a run before it starts; the rest of this list is the second line.
- The credit on the API key is prepaid with auto-reload off: that is the hard ceiling.
- `--max-budget-usd` (input `max_budget_usd`, default 15, ceiling 50 in the gate) stops the run when
  Claude Code's estimate reaches it. It is a soft cap: the response that crosses it finishes, and
  the estimate is client-side, so leave headroom.
- `--max-turns` (default 200), the 150 minute `timeout` on each pass of claude and the job's 300 minute
  `timeout-minutes` stop a run that loops. Builder and critic passes share `max_budget_usd`.
- One run per issue at a time (a `concurrency` group per issue; nothing is cancelled). GitHub gives
  no cheap cap on runs across different issues; dispatch one at a time unless you want several.

## Spend cap

Every paid pipeline session (a builder pass, the in-job critic, a pre-review, a paid review) is written to a private
spend ledger with its real tokens and a cost worked out from a price table in this repository. Before a new run starts,
the gate checks the rolling 24 hours and the rolling 7 days for the run's provider, and refuses a run that would pass a
cap. **No dollar amount is ever public** (this repository, its logs, comments, issues and branches are readable by
anyone): a refusal names the cap and the reset time, never a total or a cap value, and the public usage comments,
the run log and the build report carry token counts only. Out of scope: the provider-side limits (the owner sets those)
and OpenCode Go. Claude Code's own `total_cost_usd` is never used for a cap: it misprices DeepSeek runs through
OpenRouter by a wide margin.

**Settings.** Four repository secrets hold the dollar caps: `AGENT_SPEND_CAP_ANTHROPIC_DAY`,
`AGENT_SPEND_CAP_ANTHROPIC_WEEK`, `AGENT_SPEND_CAP_OPENROUTER_DAY` and `AGENT_SPEND_CAP_OPENROUTER_WEEK` (a positive
number of dollars with at most two decimals; the values are the owner's, masked in logs). The code carries no dollar
default: **an unset cap, or one that is not a positive number, refuses every run of that provider.** The repository
variable `AGENT_SUBSCRIPTION_REVIEW_CAP` (default 25) caps subscription sessions per rolling 24 hours. The secret
`SPEND_LEDGER_DEPLOY_KEY` is the ledger's deploy key.

**"Would pass the cap."** For a window (24 hours or 7 days), the provider's api spend in it plus the largest single
run's cost for that provider in the last 7 days (a run is all its sessions; zero with no history) is greater than the
cap. That is deterministic and errs to the safe side. The refusal line is
`spend cap reached: <provider> <day|week>, resets at <UTC time>`. The reset is when the window drops back under the cap
if nothing new is spent: the oldest entries leave the window one by one until total plus largest run is at or under
the cap. Charged entries (see below) never count as the largest run, so a run whose output was unreadable cannot make every
later run refuse. The reset is computed over both windows as they will be then, so it names a real time whenever a
window clears at all (when entries leave, and when the run that sets the largest run leaves the 7 days). DeepSeek (`openrouter`) spend
never counts against the Claude (`anthropic`) caps, and the reverse. Subscription entries are not counted in dollars.

**Subscription mode.** A run is a subscription run when the subscription auth secret is present for it (presence only,
never read or printed). Subscription runs are capped by the count of their ledger sessions in the rolling 24 hours (the 25th
runs, the 26th is refused at the default) and never in dollars. No run uses it yet: the scripts and tests carry the path,
and the workflows pass `SUBSCRIPTION_AUTH_PRESENT: "false"` until the Claude step really uses the subscription (a mode
the step does not use would lift the dollar cap while the run still bills the API key).

**The price table**, `ci/spend/prices.json`: USD per million tokens for Claude Code's `modelUsage` model ids (Anthropic)
and the OpenRouter slugs, every row with its `source` and `read` date. Cost is tokens times that table, in whole
units so there is no float error, **rounded up to the next cent**. When the data cannot tell two prices apart the higher is
charged: cache writes (the result JSON does not split 5 minutes from 1 hour) at the 1 hour price; the Haiku row is the
tier for prompts over 100,000 tokens; OpenRouter cache writes (no price is listed) at the input price. OpenRouter's listed
price moves with the provider a request is routed to, so those rows are estimates. **To refresh a row:** read the
Anthropic prices at `platform.claude.com/docs/en/about-claude/pricing` or the OpenRouter ones at
`openrouter.ai/api/v1/models`, change the row's numbers and its `read` date, and run `bash scripts/test-agent-spend-cost.sh`
and `bash scripts/test-agent-spend-check.sh`. The pipeline runs the 5.5 models; the 5.6 rows are there so a later switch
cannot break the cap. **A model with no price row refuses in the gate**, before any session (the gate looks up every model
the run can use: the builder and the critic, or the OpenRouter slug, or the reviewer). A session that later reports a model
with no row (a subagent on another model) is charged as below and opens the alert `Spend ledger: model without a price`.

**The ledger.** The private repository `zernst3/camerata-spend-ledger`, branch `main`. Never a branch or an artifact of this
repository. One file per session, `entries/<run id>-<attempt>-<workflow>-<n>.json`:
`{v, ts (epoch), at (UTC), workflow (build, critic, pre-review or paid-review), provider, model, auth (api or subscription),
run_id, attempt, tokens {input, output, cache_read, cache_write}, cost_cents, basis}`. `basis` is `computed`, or
`charged-max`, `charged-cap` or `charged-covered` (a zero entry of a run whose one charge sits on another session) when the session is charged instead of priced. Names no other run uses mean a rebase never
conflicts and never rewrites another run's entry; a repeat of the append step adds nothing. Entries are never deleted by the
pipeline (the clone is shallow and reads the whole `entries/` folder; prune old months by hand if it grows). A brand new
ledger repository holds only a README and has no `entries/` folder: a clone without the folder is an empty ledger (the gate
passes), and the first append creates the folder. An entry that is not valid JSON, or cannot be read, still refuses.

- **Charged, not skipped (ruling 4).** A session whose tokens cannot be read (killed, timed out, no result JSON), an output
  withheld by the key scan, a model with no price row, and a job that died before it uploaded anything are charged: the
  largest single run's cost for that provider in the last 7 days, or the day cap when there is none (the smallest fallback the
  code has). The charge is made once per run, on its first unreadable session; the run's other unreadable sessions get a zero
  entry (`charged-covered`), and a charged entry never becomes the largest run. Spend that happened is never left out. When the artifact cannot say how many sessions ran (it never arrived, or the key scan withheld it), the run
  is charged the most sessions it could have started: a build three builder passes and three critic runs (`LOOP_MAX_PASSES`), a
  review one session per PR (at most four), or one for a group. A paid start whose artifact exists but holds no session list
  (for example when the commit trailer could not be built) is charged one session, the largest run once. Overcounting is accepted in three places and never the other
  way: a missing artifact when no session had started, a workflow re-run at attempt 2 (it writes new entries for sessions the
  attempt 1 already recorded, since the file names carry the attempt), and the worst-case session count above.
- **The key.** `SPEND_LEDGER_DEPLOY_KEY` is written to a mode 600 file under `RUNNER_TEMP`, used through `GIT_SSH_COMMAND`
  with `IdentitiesOnly=yes`, `StrictHostKeyChecking=yes` and a pinned GitHub host key (`scripts/agent-spend-lib.sh`), and removed
  when the script exits. It is never printed. It exists only in the gate step and the spend job (a job of its own after the
  agent job, with no Claude Code and no builder code). No step that runs Claude Code or the builder's code, and not the agent job
  at all, has the key or a cap in its environment (`scripts/test-agent-spend-workflow.sh` reads the workflows to prove it).
- **Append.** The `spend` job of `agent-build.yml` and `agent-review.yml` runs after the agent job whatever its result, a
  timeout included (`always()`), downloads the output artifact and runs `scripts/agent-spend-append.sh`. The warm loop lists
  every claude call before it runs (`build N`, `critic N`); the collect step writes a numbers-only file per call (no cost
  figure, no text), an empty file for a call that left no result. The review job does the same inside its own step: for each
  session it appends `review N` to `spend/sessions.txt` and creates `spend/review-N.json` EMPTY before claude starts, then fills
  it with the token counts after the session (`scripts/agent-spend-numbers.sh`, the one script both paths use). A session that
  dies at any point after it was listed, a kill, a cancel or a truncated result included, therefore has a file and is charged.
  The review ledger never reads `result-N.json`: the strip may have deleted it. Commit, push to `main`; a rejected push (another run wrote first)
  fetches, rebases and pushes again, at most 8 attempts, then fails the run red.
- **Overshoot bound.** Runs that pass the gate at the same moment do not see each other's spend. The most the caps can be
  exceeded by is the number of runs that can be in flight at once times the largest run (the gate and the append are not one
  transaction). One build run per issue runs at a time and a review run per PR set; across issues there is no cap on
  runs in flight, so the bound is the dispatcher's concurrency times the largest run.
- **Failure modes.**

| Case | What happens |
|---|---|
| `SPEND_LEDGER_DEPLOY_KEY` missing or empty | The gate refuses (fail closed). The spend job fails red and opens `Spend ledger write failed`. |
| The ledger cannot be cloned, or an entry is not valid | The gate refuses. |
| A cap secret unset or not a positive number | The gate refuses, naming the secret. |
| A model with no price row | The gate refuses before any session. A session that reports one is charged and alerts. |
| The cap would be passed | The gate refuses with the cap and the reset time; one alert per cap. |
| The append cannot push after 8 attempts, or cannot clone | The run fails red, `Spend ledger write failed`: unlogged spend undercounts the cap. |
| The job died before it uploaded | The spend job charges the most sessions the run could have started (see "Charged, not skipped"). |
| The ledger repository has no `entries/` folder | An empty ledger; the append creates the folder. |
| Another run pushed first | Fetch, rebase, push again. |

**The alert.** One open issue per cap, titled `Spend cap reached: <provider> <day|week>` (or `subscription count`), and
`Spend ledger write failed`, `Spend ledger: model without a price`, labeled `spend-cap`, with no amounts
(`scripts/agent-spend-alert.sh`, in the `spend-alert` job that holds only `issues: write`). If one is already open for that cap,
a refused run adds nothing. The owner closes it. The owner's digest must list the `spend-cap` label to show them: check it.
A refusal writes nothing else (no ledger entry, no PR, no label).

**Artifacts carry no cost either.** Before the upload step of both workflows, `scripts/agent-spend-strip.sh` deletes every JSON key with
"cost" in its name (`total_cost_usd`, `costUSD`, at any depth, in plain JSON and one-value-per-line files) from the `agent-out`
and `review-out` copy. The warm loop budget reads its pass files inside the job, before the strip, and the ledger reads only the numbers-only
files of the `spend/` folder (token counts, no cost field and no dollar amount, so the strip leaves them as they are). Only `*.json`,
`*.jsonl` and `*.json.pass<N>` files are ever parsed and rewritten. For any other file the rule depends on the name:
prose a reviewer or developer writes (`review*.md`, `reply-*.md`, `pr-summary.md`, `loop-notes.md`) is never deleted: a
cost field with a value (a name with "cost" in it, a colon or an equals sign, then a number, quoted or not) and every dollar
amount (`$` then a number) are replaced by `[amount removed]` and the file is kept, so a plain price in a review of product code is
masked too (the stripper cannot tell it from a run's cost, and a masked figure costs less than a lost review). A file that only
names a field, with no value, is left alone. Any other non-JSON file (stderr, notes) that shows a cost field with a value or a dollar
amount is deleted, not uploaded, and the step fails red naming the file. What is not detected: an amount written in words
(the model never sees the run's cost, so this is a second line, not the first). The key scan's withheld `result.json` has no
cost field either. `scripts/test-agent-spend-strip.sh` proves it.

**The owner's view.** `scripts/spend-ledger-report.sh`, read-only, run on the owner's machine with their own GitHub login
(`gh auth login`); it clones the private repository into a temp folder, prints the 24 hour and 7 day totals per provider and
the subscription count, and deletes the clone. It never runs in a workflow.

Tests: `scripts/test-agent-spend-cost.sh`, `-check.sh`, `-ledger.sh`, `-workflow.sh` and `-strip.sh` (each header `# script-test-runner: linux`;
they use a local bare repository for the ledger and made-up caps), and the spend cases in `test-agent-build-gate.sh` and
`test-agent-review.sh`.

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

## Tokens per feature

After the run, `publish` comments on the issue with the model, the input, output, cache read and
cache write tokens and the turns, read from the JSON result (`modelUsage` summed over models so
subagents count). It carries no cost: the repository is public, so the cost of a run lives only in the
private spend ledger ("Spend cap"). The comment is posted on every path:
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
An old base has no such script, so the gate refuses it before a runner starts (and the "Build or
load the test image" step would fail by name if one got through). To bring an old PR branch up to
feat, dispatch with the default base and name the old branch in a `MERGE ROUND` brief. A merge round starts from feat too: its brief's first line is a `MERGE ROUND` heading naming
the old PR branch, the agent runs `git merge --squash origin/<that branch>` (the one exception to the no-merge
rule; the work checkout uses `fetch-depth: 0`, so every branch is there), resolves conflicts and makes
one ordinary commit, and the publish job opens a new PR into feat. Merge rounds squash-merge the old
branch because the check reads a plain merge commit against each parent and would list every protected
path feat changed since the fork. A merge round whose PR branch itself changes protected paths is refused by design,
and those rounds are merged locally.

## Compile cache

An agent build used to compile the whole workspace cold in the test image, and two builds hit the
150-minute limit on that alone (#1361). Now a trusted workflow builds the tree and uploads it as an
artifact of its own run, and the agent job downloads it, checks it and only then uses it.

**Who builds it.** `.github/workflows/agent-cache-warm.yml` runs on `main`, nightly (06:17 UTC) and by
`workflow_dispatch`. It checks out `feat/audit-report-export` at a fixed ref into `work/`, builds the
test image, runs the commands the agent runs most (`cargo test --locked --workspace --no-run` and
`cargo clippy --locked --workspace --all-targets`, through `scripts/in-test-image.sh run`), fits the
size under a cap, takes a digest and uploads two artifacts of its own run, in this order: `compile-cache`
(`target/test-image` as a gzip tar, because a zip upload drops file modes and build scripts need their
execute bits) and then `cache-manifest` (the digest and the feat SHA). The manifest marks a finished
upload. Both keep for 3 days, so a stale tree ages out. It holds `contents: read`, no model key and
no environment, and runs no agent code. A failed step fails the run.

**Why the agent never saves.** Agent-written code (build scripts, proc macros, tests) runs in the
agent job, so nothing that job writes may reach a later run. The agent job never saves or uploads a
compile cache, and no workflow uses GitHub's cache service for it. `scripts/test-agent-build-cache.sh`
fails on any cache action in either workflow, on any unpinned action and on any flag or cargo command
written outside `scripts/agent-build-cache-key.sh`.

**The compile cache is not a cache entry.** A cache entry is an untrusted transport. A rule in the workflow file cannot bind the agent
process: it is root on its runner and can reach the Actions runtime token (see the trust model), so it
can save a cache entry on `main` itself with no cache action in the YAML. The cache action also unpacks
an archive over the workspace before anything checks it, so an agent-made entry under a free key could
overwrite the trusted scripts the next agent run uses while it holds a model key. An artifact is
different: it can be written only by the run that made it. So:

1. The warm run digests the tree (every name, type, mode, symlink target and file's bytes, sorted; a
   special file or a name or link target with a newline fails it) and uploads the tree and then the
   manifest, both as its own artifacts.
2. In the agent job, "Download the compile cache" reads the successful runs of `agent-cache-warm.yml`
   on `main` (`gh api` on the workflow's runs) and takes the newest one that is a `schedule` or
   `workflow_dispatch` run, whose head repository is this repository and whose path is
   `.github/workflows/agent-cache-warm.yml`. It downloads both artifacts from that run. This is the only
   step that gets the token.
3. "Verify and unpack the compile cache" (the trusted copy of the script, before "Run the agent")
   parses the manifest strictly (three lines: the feat SHA, the tree digest and the archive's own
   sha256), checks the archive's sha256 against the manifest before it reads or unpacks anything,
   refuses an archive that names a path outside its folder, unpacks into
   `work/target/test-image.staging`, recomputes the digest and moves the folder into place only on a
   match. A mismatch, a missing or expired artifact, a bad manifest or an unreadable archive deletes
   everything downloaded, says why in the run summary and builds cold. Only a tree it cannot delete
   fails the run, before the agent starts.

The agent job's token carries `actions: read` for that one download (a job's permissions cannot be
narrower per step), passed to the download step's environment alone; the agent process runs under
`env -i`. The repository is public, so run and artifact data is readable by anyone and `actions: read`
adds no write. A separate download job would need a second hop of the whole tree through an artifact of
the agent run to avoid it, and nothing in the agent job holds `actions: write`.

GitHub, read 2026-12-17:
- Another run's artifacts: `github-token` "is required when downloading artifacts from a different
  repository or from a different workflow run", and the token needs "actions:read permissions on target
  repo" (https://github.com/actions/download-artifact).
- Retention: "By default, GitHub stores build logs and artifacts for 90 days"
  (https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts); the
  upload action's `retention-days` is a number of days, 1 at least (https://github.com/actions/upload-artifact).
- Count: "Within an individual job, there is a limit of 500 artifacts"; no per-artifact size limit is
  stated on that page or on the limits page. The same README says "File permissions are not maintained
  during zipped artifact upload", which is why the tree is a tar.
- Storage: the plan allowances (500 MB on Free up to 50 GB on Enterprise Cloud) are written for private
  repositories ("For private repositories, usage is measured against two parts of your plan",
  https://docs.github.com/en/billing/concepts/product-billing/github-actions). Whether a 6 GB artifact
  in this public repository is accepted is not stated; the first warm run settles it.
- Whether one run can write to another run's artifacts: not stated in the pages read. Artifacts are
  described as belonging to the run ("When a workflow run is deleted all artifacts associated with the
  run are also deleted"). The design relies on it; the owner should confirm.

The residual risk, stated plainly. Branch name and file name alone prove nothing: a stranger can fork
the repository, name the fork's branch `main` and change `agent-cache-warm.yml` in a pull request, and
that run is listed under the same workflow with head branch `main`. It could upload a tree and a
matching manifest of its own, and a digest written by the same run proves nothing. So the download
accepts only a `schedule` or `workflow_dispatch` run of this repository's own workflow file, and the
digest and the archive's sha256 then catch a tree that differs from that run's manifest. (Whether a
repository setting lets other events start the workflow is a GitHub fact the owner should confirm; the
event filter holds either way.) What it does not cover: a feat head that is itself
hostile (the warm run builds reviewed code on feat), and the two facts above that the docs do not state
(a run cannot write another run's artifacts; a 6 GB artifact is accepted). The first warm run and one
agent run after landing should show `hit, digest verified` in the summary.

**Scope and the default branch.** The agent job looks for the warm workflow's runs on `main`, and the
workflow file must be on `main` to be dispatched or scheduled. An artifact is found by run, so none of
GitHub's cache-scope rules apply.

**Flags.** The agent step's cargo env (`RUSTFLAGS=-D warnings`, `CARGO_TERM_COLOR`, `CI`) comes from the
same script the warm build uses, because a different `RUSTFLAGS` is a different cargo fingerprint and a
tree built with other flags is all misses. The warm build's host environment does not matter:
`in-test-image.sh` passes only a short list of variables into the container. If the script cannot be
read the agent step fails before the agent starts. A feat head that moved since the last warm run still
uses the last warm run's tree (cargo recompiles what changed).

**Size.** The artifact is a compressed archive and does not count against the 10 GB cache store that
the `Swatinem/rust-cache` jobs in `ci.yml` use. The warm run still keeps the tree under a cap (input
`max_cache_mb`, default 6144 MiB of uncompressed directory size) so the download stays quick. Over the
cap it drops tiers: the incremental state, then the workspace crates' own artifacts and fingerprints
(a dependency-only tree: the cargo home plus dependency builds; the names come from every package and
every target in `cargo metadata`, so an integration test binary named after its test file goes too),
then the dependency builds as well (the cargo home alone). The warm run's summary logs the size before
and after the fit and the packed archive size. The agent run's summary says hit or cold build and why,
the unpacked size of a verified tree, the download time and the verify time (unpack and digest)
separately.

**Warm it by hand.** `gh workflow run agent-cache-warm.yml --ref main`. Do it after a `Cargo.lock`,
toolchain or test-image change on feat, and before a big batch of dispatches. The workflow file must
be on `main`.

Workspace crates still recompile after a restore, because their sources have newer file times than
the cached build. The saving is the dependencies and the cargo home.

### The prebuilt test image (#1449)

Building the test image from the Debian mirror on every run failed often (nine times on one day), so
the warm run now saves the image it built the tree in and the agent job loads that instead.

- **Where it comes from.** The warm run keeps the image as a tar (`CAMERATA_TEST_IMAGE_ARCHIVE_DIR`, which
  the base's `in-test-image.sh` already writes to) and `scripts/agent-build-cache-key.sh image-package`
  uploads it as the artifact `test-image`, with `test-image-manifest`: three lines naming the image tag
  (the hash of every file the image is built from), the tar's sha256 and the architecture. Both keep 3
  days like the tree. Both go up before the cache manifest, which still marks a complete run. The
  warm run's summary shows the tag with the size and the sha256.
- **How it is checked.** The agent job downloads them in the same step as the tree (the only step with
  a token) from the latest successful warm run on main. `image-check` keeps the tar only when the
  manifest's tag equals the tag the agent's own base computes (`in-test-image.sh tag`), the manifest's
  architecture equals the runner's and the tar's sha256 equals the manifest's. The image's own marker is
  checked again by `in-test-image.sh` after the load. The image never comes from the agent branch, the
  cache service or a registry.
- **How it is used.** A checked tar is put in a folder and `CAMERATA_TEST_IMAGE_ARCHIVE_DIR` points at
  it, so the base's own `in-test-image.sh` loads it before it would build. Its summary says
  `loaded from warm run <id>`.
- **When it is not there.** No warm run, an expired artifact, a malformed manifest, a different tag
  (feat's image files changed since the night), a wrong sha256, a different architecture or a load that
  fails: everything downloaded is deleted and the step builds the image from the mirror as before (with
  the apt retries). A failed load also removes the image tag the load left in Docker, so the build
  really builds. A build that fails fails the step. The steps run from the trusted script's
  `image-check` and `image-load` modes. A base with no `scripts/in-test-image.sh` is told to build and
  then fails at "Build or load the test image", as before. The summary says which case it was. A run never goes on without the test image.

## Tests

`scripts/test-agent-build-cache.sh` covers the compile cache (above).
`scripts/test-agent-build-trailer.sh` covers the commit trailer and the publish check's attribution rules.
`scripts/test-agent-build-isolation.sh` proves two things (#1531): neither agent loads planted
instructions, hooks, skills or MCP servers; each Claude process gets an empty HOME of its own. Its part
B runs the real Claude Code of the workflows' pin against a local fake API: install it with
`npm install --prefix <folder> @anthropic-ai/claude-code@<pin>` and run
`CLAUDE_BIN=<folder>/node_modules/.bin/claude bash scripts/test-agent-build-isolation.sh`.
`scripts/test-agent-build-loop.sh` covers the warm loop with a scripted builder and a stub critic: approve on
pass 1, fix then approve, the three pass limit, the reset to the last green checkpoint, the 35 minute
and budget rules, planted files refused before the critic, unparseable output and the critic's command
line. It also checks the workflow wiring.
`scripts/test-agent-spend-cost.sh`, `scripts/test-agent-spend-check.sh`, `scripts/test-agent-spend-ledger.sh` and
`scripts/test-agent-spend-workflow.sh` cover the spend cap (see "Spend cap").
`scripts/test-agent-build-gate.sh`, `scripts/test-agent-build-publish.sh`,
`scripts/test-agent-build-progress.sh` (a hand-written sample stream, made-up data),
`scripts/test-agent-build-failure-report.sh`, `scripts/test-agent-build-workflow.sh` and
`scripts/test-agent-review.sh` (header `# script-test-runner: linux`; it stubs `gh` and covers the review
gate, the splitter, the label choice, the masking and the usage sum), `scripts/test-agent-autopilot.sh`
and `scripts/test-agent-merge-gate.sh` and `scripts/test-ci-one-run-per-head.sh` (a text test of the
`ci.yml` triggers) are run by hand
(`bash scripts/test-agent-build-progress.sh`). At this commit no CI job runs them: there is no
`scripts/ci-script-tests.sh` and no Script tests workflow in the tree, so a new test is not picked up
by any glob. The publish test builds its bundle with
`scripts/agent-build-collect.sh`, the code the workflow runs. The first run of the workflow was refused by the `agent-pilot` environment's branch rule before any step ran, so the workflow's own end-to-end behaviour is not yet proven; a proof run with the branch allowed once is run 50734706212: its Gate, Agent and Publish jobs concluded success and its Report job was skipped, and pull request 1610 it opened is not a draft (`isDraft` false). What the critic said in that run is not shown by that output and is not claimed here.
