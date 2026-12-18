# Agent builds on GitHub

`.github/workflows/agent-build.yml` runs a Claude Code builder agent on GitHub's servers, paid from
an Anthropic API key, so a builder can harden Camerata (click-throughs and fixes) without loading
the owner's Mac. It builds one issue and opens a draft pull request. It never merges anything.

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

Dispatch again for a retry; do not use "Re-run": a re-run keeps the run id, so the branch name
repeats and the push is rejected.

| Input | Default | Meaning |
|---|---|---|
| `issue` | required | The issue whose body is the brief. |
| `model` | `claude-sonnet-5-5` | `claude-sonnet-5-5` or `claude-haiku-5-5`. Nothing else passes the gate. |
| `base` | `feat/audit-report-export` | The branch the agent builds on and the draft PR targets. A plain branch name that exists; never `main`, never a `refs/` or `heads/` spelling. |
| `max_turns` | 200 | Cap on agent turns, 1 to 1000. |
| `max_budget_usd` | 15 | Cap on the run's spend, above 0 and at most 50. |
| `smoke` | false | One turn, a fixed trivial prompt, no commits, no image build, budget 1. The first run to make: it confirms the model id and the flags for a few cents. Publish posts only the usage comment. |

Every input is checked by the gate as a whole string on one line.

**The workflow file must be on the default branch (`main`) before it can be dispatched.** GitHub
lists a workflow for dispatch only once the file is on the default branch; `--ref` then picks which
branch's copy runs. Until this change reaches `main` (it is stacked on the test container PR, which
goes through `feat/audit-report-export` first), there is nothing to dispatch.

## What happens

1. **gate** (no key, no environment). `scripts/agent-build-gate.sh` fails the run unless the issue is
   open and is an issue (not a pull request), its author is `zernst3`, it has the label
   `agent-build` and both `github.actor` and `github.triggering_actor` are `zernst3`. It validates
   the inputs and checks that `base` is a real branch. The brief saved for the agent is the issue
   **body only**. The gate never asks for comments: anyone can comment on a public repository, so a
   comment is a prompt-injection path.
2. **agent** (environment `agent-pilot`, `contents: read`). Builds the test image, then runs
   `claude --bare -p` at a pinned version (`CLAUDE_CODE_VERSION` in the workflow, the npm `stable`
   tag) with `--model`, `--max-turns`, `--max-budget-usd` and `--output-format json`. Tools are
   Bash, Read, Edit, Write, Glob and Grep; WebFetch and WebSearch are removed. The Bash tool's time
   limits are raised to 60 minutes (`BASH_DEFAULT_TIMEOUT_MS`, `BASH_MAX_TIMEOUT_MS`) for a cold
   build. The agent follows `ci/agent-build/prompt.md` and runs every cargo, click-through and
   visual command through `scripts/in-test-image.sh`. It commits on a local branch
   `agent/<issue>-<run_id>`. Claude is stopped at 150 minutes by `timeout`, so the next steps
   always run. `scripts/agent-build-collect.sh` then bundles the branch by name (the commits after
   the base commit the agent started from), and the job uploads the bundle, the PR summary, the
   JSON result, claude's stderr and its exit code. The job ends red when claude's exit code was not
   0, after the upload.
3. **publish** (no key, no environment, write token). It runs even when the agent failed.
   `scripts/agent-build-check.sh` checks that the bundle holds only `agent/<issue>-<run_id>`, that
   the recorded start commit is in the history of `base` and under the bundle's tip (so the base may
   have moved on during the run), that there is at least one commit and that no commit touches a
   protected path (`.github/`, `CODEOWNERS`, `scripts/agent-build*`, `scripts/in-test-image.sh`,
   `scripts/ci-free-disk.sh`, `ci/agent-build/`, `ci/test-image/`, `.agent-out/`; paths are read NUL
   separated with renames off, so a rename or any file name is covered). `scripts/agent-build-publish.sh` pushes only that branch, opens a
   **draft** PR against `base` with the summary as the body (by `--body-file`, cut to a safe size)
   and comments the usage on the issue. A refused bundle, a rejected push, a failed PR creation or
   a failed agent never skip the comment; they turn the run red after it.

A PR opened with the workflow's own token does not start the repository's other workflows (a GitHub
rule). Read the diff first, then close and reopen the PR when you want CI to run on it: CI then runs
the agent's code.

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

## Cost cap

- The credit on the API key is prepaid with auto-reload off: that is the hard ceiling.
- `--max-budget-usd` (input `max_budget_usd`, default 15, ceiling 50 in the gate) stops the run when
  Claude Code's estimate reaches it. It is a soft cap: the response that crosses it finishes, and
  the estimate is client-side, so leave headroom.
- `--max-turns` (default 200), the 150 minute `timeout` on claude and the job's 180 minute
  `timeout-minutes` stop a run that loops.
- One run per issue at a time (a `concurrency` group per issue; nothing is cancelled). GitHub gives
  no cheap cap on runs across different issues; dispatch one at a time unless you want several.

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
estimate, not the bill; the Anthropic console has the bill. The comment is posted on every path:
when the agent made no commits, when it failed or timed out (the comment then says so and gives the
exit code) and when the push or the PR creation failed.

## The red-first job

`.github/workflows/red-first.yml` proves red first for a story labelled `check:script` (#1267, epic
#1265). The PO writes a `toml check-spec` block in the issue body at refinement; the job reads it,
never the PR. It runs on a pull request whose linked issue (a closing keyword, or `Issue #N` in
the PR body) has the label, and stops in seconds on every other pull request. A PR that links two
`check:script` issues, or an issue with no spec or two specs, makes the job red.

- `red_first = "base"`: the job checks out the merge base, adds only the PR's test files (every
  changed file under a `tests/` folder, a fixture or snapshot included, and a `.rs` file named
  `tests.rs`, `*_tests.rs` or `*_test.rs`) and runs
  `new_tests`. Each must fail. A build error there counts as a failure, since a test of a new API
  cannot compile on the base. Then it runs them on the head, where each must pass. Tests written
  inline in a source file cannot be split from the fix, so such a story uses `mutant`.
- `red_first = "mutant"`: it applies each `{ file, find, replace }` to the head. Each `find` must
  match exactly once in its file, or the job fails; a mutant may not touch `.git` or `.github`.
  The new tests must fail with the mutant (a mutant that does not compile is red, because it proves
  nothing), then pass on the clean head.
- A test that passes when it must fail turns the job red and the log names it. A test not found in
  the run is red too.
- Each test name is `binary::test` for an integration test or its full module path for a lib test.
  Only letters, digits, `_` and `::` are accepted, because the names reach a nextest filterset. The
  job tests only the crates that own the test files and the mutant files (`-p`), not the workspace.
- The result is uploaded as the artifact `red-first-result-<head sha>`: `result.json` (`ok`, the
  reason, each test's status on the first run and on the head, the mode, the issue and
  `spec_sha256`), `plan.json` and both logs. `scripts/story-check.sh` (#1266) reads it. The hash
  is the SHA-256 of the text between the fences with CRLF turned into LF, the last newline
  included; story-check compares it with the PO's `check-spec sha256:` comment, the job does not.
- Trust: `pull_request` and `workflow_dispatch`, never `pull_request_target`, no secret anywhere,
  no `write` permission. The job that runs the PR's
  code holds `contents: read` only (the `pull-requests` and `issues` read access that `gh` needs is
  on the resolve job alone), and its checkout keeps no credentials. On a `pull_request` run the
  helper scripts come from a separate checkout of the PR's base (`grader/`), and on a dispatched
  run (agent PRs, below) from the trusted branch the run was started on. No `red-first.py`,
  `red-first-run.sh` or `ci-*.sh` script is run from the PR's own copy, so a PR that edits
  `scripts/red-first*` changes only the code under test, never the grading code. Two steps keep the
  grader's folder out of the PR's reach: a step before the grader checkout fails the run when
  `git ls-files grader` lists anything (a PR may not track a file under `grader/`), and in mutant
  mode the restore is `git checkout -- . ':(exclude)grader'`, so it cannot put a tracked `grader/`
  file back. Nothing from the PR's tree runs but the tests the story names and the build they need.
- Limits that remain, with their controls:
  - The build the tests need runs the PR's code before the verdict. A `build.rs` in a crate under test
    runs during that build and could write to any file the job can write, `grader/` included, and so
    change what the Verdict step runs. Controls: the job holds no secret and only `contents: read`,
    so the damage is a rigged `result.json`; story-check's `paths` check, which bounds the files a
    script-checked story may change, and the owner's review of the diff are what stop a PR from
    carrying such a change; the spot audit of a script-checked story covers the rest.
  - The PR's own test code runs before the verdict and could tell the first run from the second. A
    mechanical red-first check cannot stop a test that games the two runs, so the spot audit of
    the PR's tests is the control against that.
- The `pull_request` base list includes `ci/**` so a proof PR can be stacked on a branch holding
  the file.

### How agent PRs get the check (#1395)

GitHub holds a `pull_request` run on a PR the workflow token opened, so on an agent PR the
`pull_request` copy of this job stays `action_required` and nothing turns it green. The publish
job in `agent-build.yml` therefore also dispatches this workflow, next to CI, the UI checks and the
script tests. The `pull_request` trigger stays for PRs a person opens; on an agent PR its
`action_required` copy is expected, and the EM's readiness check ignores it when a green dispatched
run of the same workflow exists.

- The dispatch runs on a trusted integration branch, never on the agent branch and never on the
  build's base input: `main` when the PR's base is `main`, `feat/audit-report-export` otherwise. A
  round build's base is the previous agent branch, whose copy of `red-first.py` must not grade its
  own PR. The workflow file and `scripts/red-first.py` come from the trusted branch, so a builder's
  branch cannot change the check that judges it. The run reads the PR's code only as the code under
  test, as the `pull_request` run does. `scripts/red-first*` becomes an agent-build protected path
  with the main side change (the protected-path list lives on `main`, not in this branch's copy of
  the check). The owner's review of `.github/` stays the control on a PR that edits `red-first.yml`,
  since a `pull_request` run uses the PR's merge-ref copy of the workflow file.
- Inputs: `pr` (the PR number) and `head` (the full head sha the publish job just pushed). The
  resolve job reads the PR from the API and goes red with a plain reason, writing no spec, if the PR
  head differs from `head`, if the PR is not open or if its base is neither the branch the run is
  from nor an `agent/` or `claude/` branch. What is graded is the PR's diff against its own base,
  as before; that base tree is code under test only, never grading code.
- `result.json` records `grader_ref` (the branch the grading code came from: the dispatch branch, or
  the PR's base branch on a `pull_request` run), `grader_sha` (its commit) and `grader_trusted`.
  `scripts/red-first.py verdict` refuses a result whose `grader_ref` is not `main` or
  `feat/audit-report-export`: `ok` is false, `grader_trusted` is false, the reason says the grading
  code is not from a trusted ref and the job goes red. So a hand dispatch on another branch, and a
  PR based on any branch but those two (a proof PR stacked on a `ci/` branch included), gets a red
  result even when its tests pass; its per-test lines are still in the log. Whether
  `scripts/story-check.sh` also reads `grader_trusted` is not part of this change.
- The grading code is a separate checkout (`grader/`) of the dispatch ref, or of the PR's base on
  `pull_request`. Resolve, prepare, overlay, mutate, verdict, `red-first-run.sh` and the `ci-*.sh`
  installers all run from it, and the PR head is checked out beside it as the code under test.
  `scripts/test-red-first.sh` pins that every such call is the `grader/` copy.
- A PR that is not a `check:script` story ends green in seconds after the resolve job, and the
  summary says "not a check:script story". A `check:script` story gets the real run; the result
  artifact is still `red-first-result-<head sha>`.
- Concurrency: the group key holds the event name and the PR number (the `pr` input on a dispatch),
  so a dispatched run and a `pull_request` run for one PR never cancel each other.
- Permissions are unchanged: read-only, no secret, no token in the job that runs the PR's code.
- The dispatch only works once this file, with the trigger, is on the trusted branch. Until then the
  publish job's dispatch is refused by GitHub.

`scripts/red-first.py` holds the logic (Python 3.11 or newer, standard library only) and
`scripts/red-first-run.sh` runs nextest once and keeps the output. `scripts/test-red-first.sh` tests
both with throwaway git repos and a stub `gh` and `cargo`, and checks the workflow's trust rules
(no secrets, no `pull_request_target`, no write permission, the run job holding `contents: read`
only, every action pinned to a SHA), the dispatch inputs and the concurrency key. The resolve
step's refusals (a head mismatch, a closed PR, another base) each have a scenario there, as do the
`grader/` guard (a repo that tracks `grader/scripts/red-first.py`), the mutant restore and the
verdict's refusal of an untrusted grader ref.
`scripts/test-workflow-dispatch-triggers.sh` pins the `workflow_dispatch` trigger and the two
required inputs.

## The story check

`scripts/story-check.sh <issue> <pr>` checks a `check:script` story's pull request (#1266, epic
#1265). It runs in a checkout that holds the PR head and base commits, prints one `PASS` or `FAIL`
line per check and exits 0 only when all seven pass. `gh` is the only network tool. The shell
wrapper stays within bash 3.2 and runs `scripts/story-check.py`, which needs Python 3.11 or newer
and the standard library only; it refuses an older Python with one plain line.

1. **Spec trust.** The issue must carry the `check:script` label and exactly one `toml check-spec`
   block in the format #1265 defines, the same one `scripts/red-first.py` reads. The PO posts a
   separate comment whose first line is `check-spec sha256: <hex>`, the SHA-256 of the text
   between the fences with CRLF turned into LF. The script refuses when the comment is missing,
   appears more than once, was ever edited (`lastEditedAt` or `userContentEdits`), was posted after
   the PR opened or its hash differs from the spec. Authorship proves nothing because every agent
   writes as the owner's login; the hash and the timing are the check. Round-fix sections go above
   the spec and never inside it.
2. **Scope.** Every changed file in the PR diff matches one of the `paths` globs.
3. **Tests.** Every `new_tests` and `must_still_pass` name is a full test path as cargo and nextest
   print it (`<test binary>::<module>::<fn>` for a file under `tests/`, `<module path>::<fn>` for
   a unit test) and matches exactly one test function in the head; a name that is missing or
   matches more than one fails. Each named test must pass in the PR's CI run. The script lists the
   branch's runs, keeps those for the head SHA, requires every one to be `completed` with
   `success`, requires a run of the `CI` workflow and downloads the `junit-*` artifacts of every
   CI run. A run without a `headSha`, a missing run or a missing report is a fail.
4. **Red first.** The script finds the `Red first` run for the head SHA (story 2) and downloads the
   `red-first-result-<head sha>` artifact. The `result.json` must name this head, be `ok`, carry
   `spec_sha256` and `issue` that match the spec and the issue. A missing result is a fail.
5. **Nothing weakened.** Compared to the base in the same file, no test function is deleted or
   renamed, no `#[ignore]` (including inside `#[cfg_attr(...)]`) is added, no line is added to
   `.config/test-ignore-allowlist.txt` and no existing test has fewer `assert` macro calls.
6. **Docs.** When `docs_required = true`, at least one changed file is under `docs/` or ends `.md`.
7. **Writing.** No added line has an em dash or an en dash. No added Markdown line has a serial
   comma (a list of three or more ending `, and`). A failure prints the offending line.

`scripts/story-check.py` holds the logic. `scripts/test-story-check.sh` runs throwaway git
repositories with a stub `gh`, failing scenarios for every check and one clean pull request that
passes. It runs in the Script tests job because `scripts/ci-script-tests.sh` finds every
`scripts/test-*.sh` by the glob.

## Tests

`scripts/test-agent-build-gate.sh`, `scripts/test-agent-build-publish.sh`,
`scripts/test-red-first.sh` and `scripts/test-story-check.sh` run in the Script tests job
(`scripts/ci-script-tests.sh` finds them by the glob). The publish test builds its bundle with
`scripts/agent-build-collect.sh`, the code the workflow runs. The workflow itself has not been run.
