# Agent-cage hardening backlog

> The headline claim is "the model cannot touch disk except through the gate." That is
> only as strong as the cage around the agent. This tracks the seams in that cage (from
> a 2026-06-15 architecture review) with honest status, so the claim is defended, not
> assumed.

## 1. The built-in tools of an agent session: CLOSED LIST

Every `claude` call that reads a repository passes `--tools Read,Glob,Grep,LS`
(`READONLY_BUILTINS`), which names the only built-ins the session has. The guarantee is "only
these are permitted", so it does not depend on knowing every tool a CLI version ships. The
denylist (`--disallowedTools`) stays as a second fence. Checked against CLI 2.1.354 with no
network: the session's own tool list held `Read`, `Glob`, `Grep` and the gateway's MCP tools,
nothing else. The tests `the_built_in_tools_are_a_closed_list_in_every_mode` (governed agents) and
`the_tools_of_the_call_are_a_closed_read_only_list` (the two planning calls) and
`the_tools_of_the_call_are_a_closed_list_in_every_shape` (every other model call) hold the argument.
A clean room call also has `Write` and `Edit`, for its own output folder.

What follows is the record of the denylist it replaced as the first fence.

**Live probe (2026-06-15, CLI 2.1.123), the structural-vs-maintenance question, answered.**
Two `claude -p ... --dangerously-skip-permissions` runs in `/tmp` (the flag our driver
passes, [`lib.rs:131`](../crates/agent/src/lib.rs)):

1. `--allowedTools "Read"`, prompt "run `echo` via Bash." → **Bash ran.** Result was
   `CAMERATA_PROBE_EXEC_OK`, `permission_denials: []`. So under `--dangerously-skip-permissions`
   the allowlist is **NOT exclusive** — a tool absent from `--allowedTools` is still live
   and auto-approved. The allowlist buys us nothing in headless mode.
2. `--allowedTools "Read" --disallowedTools "Bash"`, same prompt. → **Bash was gone.** The
   model reported "the Bash tool is not available in this session." `--disallowedTools`
   *removes* the tool from the session entirely; it is structural, not a runtime gate.

Conclusion: the cage is **structurally safe for every tool on the denylist** (removed, not
gated) and the allowlist is decorative under our flags. Therefore cage integrity rests
entirely on the denylist being **complete**, which makes the items below load-bearing, not
hygiene.

- **Done:** `Task` (subagent spawning) is on the explicit denylist alongside
  `Bash`/`Write`/`Edit`/`MultiEdit`/`NotebookEdit`, with a unit test
  (`escape_tools_are_explicitly_denied_and_never_allowed`) asserting the escape set is
  denied AND never on the allowlist. A subagent that could regain `Write`/`Bash` is
  blocked even though `--allowedTools` is not exclusive (now empirically confirmed).
- **Done:** the live probe above confirms `--allowedTools` is non-exclusive under
  `--dangerously-skip-permissions` and `--disallowedTools` is structural.
- **Closed by the closed list above:** a tool a newer CLI ships is not in the session.
- **Open:**
  - Add a live end-to-end test in the app's own harness: a "write via `Bash`" and a
    "spawn a subagent that writes" attempt, both asserted blocked, run against the pinned
    CLI in CI so a denylist regression or a CLI tool-surface change trips the build.

## 2. Guard the guard (config tamper) — CLOSED via code-level jail

The agent's own `rules.json` / `gateway.json` must not be writable by the agent, or the
thing being governed could edit its own governance.

**Why the first answer was wrong.** The earlier "confirmed safe" leaned on `--add-dir`.
But `--add-dir` only scopes the `claude` process's built-in tools, and those are all on
the denylist anyway. The agent's *only* live write path is `gated_write`, and that write
is performed by the **gateway** process, which Camerata launches with its own full
filesystem permissions. `--add-dir` does not constrain the gateway. Nor does the
rule-level `SEC-NO-PATH-ESCAPE-1` close the gap: it matches `..` segments only and misses
absolute paths (`/work/session-1/rules.json`, `/etc/passwd`) entirely.

- **Closed:** the worktree jail is now a structural invariant in `gated_write`'s code,
  independent of any rule. The gateway reads `CAMERATA_WORKTREE_ROOT`; `within_jail()`
  resolves the target (joining relative paths onto the root), lexically normalizes it,
  and asserts it `starts_with` the canonicalized root. It runs FIRST, before rule
  evaluation, and denies with `DENIED [JAIL: outside the worktree]`. The session config
  dir is a sibling of the worktree (`root/session-N` vs `root/crate`), so a write to
  `rules.json` / `gateway.json` is structurally outside the jail and refused — whether
  the agent reaches for it via `..` OR an absolute path.
- **Regression guard (done):** `jail_tests` asserts a `gated_write` targeting the session
  config path (`/work/session-1/rules.json`, `/work/session-1/gateway.json`) is jailed,
  alongside `/etc/passwd`, sibling-crate, and `..`-climb cases; absolute-inside and
  relative-under-root remain allowed. The invariant cannot silently regress on a refactor.

**Multi-repo read scope rides on this jail.** Since `--add-dir` only widens the
`claude` process's read scope (its built-in writers are denylisted) and never
constrains or widens the gateway, adding the OTHER repos in a multi-repo project to
an agent's read scope (the "every agent reads all the project's repos" invariant —
see `docs/decisions/2026-06-25_all-agents-grounded-in-repo-and-rules.md`) is safe by
the SAME argument that closed this gap. The agent can READ every project repo, but
`gated_write` is still jailed to its single `CAMERATA_WORKTREE_ROOT` worktree, so a
write to a sibling repo is structurally outside the jail and refused.
`session.rs::prepare_session_adds_sibling_repos_to_read_scope_but_not_write_jail`
asserts exactly this: the sibling repo is in the read scope while the write jail
stays the single worktree.

## 3. Two "blocked" signals are distinct — OPEN

A `permission_denial` (the model reached for `Bash`/`Write`/`Task` — an ESCAPE attempt)
is a different signal from a gateway deny (it used `gated_write`, but the content
violated a rule).

- `AgentOutcome` already captures `denials` (Claude's `permission_denials`) separately
  from gateway denies (which surface as tool errors).
- **Open:** track and surface them separately. The escape-attempt rate (how hard the
  model fights the cage) is independently valuable, for UX and for the "is the gate
  doing real work" story.

## 4. Layer 2 is model-agnostic but LANGUAGE-specific — OPEN (scoping)

- Layer 1 (MCP deny-before-execute) governs any MCP-speaking agent; Layer 2
  (`cargo fmt`/`clippy`/`test`) governs any model, but only for RUST.
- A multi-language product needs per-language Layer-2 toolchains (eslint / prettier /
  tsc for JS/TS, etc.) as additional `CheckRunner` implementations.
- "Model-agnostic" must not be heard as "language-agnostic", it is not yet. The corpus
  side of this is tracked in [`RULE_COVERAGE.md`](RULE_COVERAGE.md).

## 5. Client tests in a container: PARTIAL (runner built, run policy wiring pending)

A client Fix run must not run the client's install scripts and tests on the operator's machine
with the operator's environment, which is what the host runners do (`sh -c` in the worktree).
`crates/checks/src/container_runner.rs` (#671) is the runner that does not:

- **No host environment.** The `run` arguments never carry an environment option
  (`command::run_args`), a guard refuses any option it does not expect before every spawn
  (`command::forbidden_arg` is an allowlist: an unknown option could take a value the guard would
  read as the image and hide a later `-e`), and the
  container command line itself starts with `env_clear` plus only the engine address variables
  (`command::cli_env`), so even a bare `-e NAME` would have nothing secret to copy.
- **Network only for install.** Build and tests run with `--network none`.
- **A copy, not the worktree.** Links are copied as links and never followed; `.git` (folder or
  linked-worktree file), host build output and files that are secret by convention stay out
  (the `.env` family, key and certificate files, `id_rsa` and `id_ed25519`, `.git-credentials`,
  `.netrc`, `.pypirc`, the registry configs `.npmrc` and `.yarnrc.yml` and any file with "secret"
  or "credentials" in its name unless it has a known source code extension, so an unlisted
  extension is left out, never let through; no shell or script-runner extension counts as
  source, a dotted `secret`, `secrets` or `credentials` part leaves a name out whatever its
  extension, and a name the rule cannot tell from code (a dotted part that only holds one of
  the words, or `secrets.prod.js`) is left out as unsure, #909). Since #935 every file below a
  secret folder (`secrets/`, `.secrets/`, `.ssh/`, `.gnupg/`, `.aws/`, `k8s-secrets/`) stays out,
  a file below any other folder holding "secret" or "credential" (`secrets.d/`) stays out unless
  it has a source code extension, a file named for a key or token with no source code extension
  stays out (`api_key.sh`), every character that is not a letter or digit separates words as a
  dot does (`prod-secrets.js` and `prod secrets (1).js` are unsure), `.env` and the SSH key names
  match with any suffix after a separator (`.env-production`, `id_rsa.bak`) or a joined digit
  (`.env2`, `id_rsa2`), a dotted `env` part with a common non-source suffix is an env file
  (`app.env.test`, `app.env.txt`) and `env` first counts with an environment or copy word
  (`env.local`), the singular
  `credential` counts as `credentials`, names are read with look-alike letters folded and
  invisible characters dropped (an unreadable character that could be a swapped letter of a
  watched word, an added mark or a separator is unsure), the `d` code role holds only for `.d.ts`, `.d.mts` and
  `.d.cts`, and a file with a second name (a hard link) stays out. A job can opt any named left-out file back in; the
  run record lists every file left out with the rule that matched, every file opted in and every
  opt-in entry that matched nothing. The
  copy carries a marker the container checks first, so an engine that mounts an empty folder in
  place of the copy fails closed instead of testing nothing.
- **Bounded, with one gap (see the open items).** Memory (swap held to the same figure), CPU and
  process (`--pids-limit`, 512 by default; the guard refuses a list without one) limits, a
  per-phase timeout, a copy size cap (10 GiB by default, measured at least a second apart while a
  phase runs; it measures the copy only, not the container's own filesystem) and an output cap
  that keeps the tail while draining the pipe, plus `no-new-privileges`. A phase past its timeout
  or the copy size cap is stopped as "could not run" and its container removed by name; its
  output so far is for the operator only.
- **Stopped means removed, then the copy is deleted.** A check dropped mid-phase (an operator
  stop, a forced stop, a task abort) or a panic in it starts `<command> rm -f <name>` as a child
  process right in `Drop` (`container_runner/stop.rs`), before anything else can fail. A started
  child process outlives the app, which a thread would not: this is proven by
  `a_removal_started_in_drop_outlives_a_process_that_exits_at_once`, which runs a process that
  drops the guard and exits at once. The copy is deleted only after that removal has answered, so
  a container still running cannot write into a folder being deleted; a copy that cannot be fully
  deleted, or a container that could not be removed, is logged and recorded in the run record.
- **The engine is asked first.** Before any copy or container, the container command must answer
  with an engine's version (`info --format '{{.ServerVersion}}'`, or Podman's `version --format
  '{{.Server.Version}}'`). `true` and `echo` exit 0 for everything and answer with no version, so
  they are refused ("not a container engine"); no phase can pass because nothing ran. The run
  record names the command and the version it reported.
- **One container per phase.** Each phase is a new `--rm` container; only `/workspace` carries
  over, so install must write what build and tests need under `/workspace` (the `ContainerJob`
  doc comment and TECHNICAL.md give the contract). One container per job is decided in #659.
- **Fail closed.** Every way the check cannot run is an error with a plain sentence, never a pass.
- **Client never on the host.** `policy::select_check_runner` gives a client or unknown
  engagement the container runner or a refusal.

Open, to settle on the Mac gate's real arm64 run or by the owner:

- **What the install network reaches.** Install runs on the engine's bridge network with the copy
  of the client's source mounted, and it runs client code (package install scripts). That network
  reaches not only package registries: it reaches anything the machine's network can, including
  services on the host itself through the engine's gateway (a local database, a development
  server, the engine's own address) and the local network. This is the main way data could still
  leave during a check. Closing it needs an egress allowlist (a proxy that admits the package
  registries only) or install from a pre-built image with no network at all; to be decided with
  #659.
- **Capabilities and user.** The target is "drop all capabilities, add back only what install
  proves it needs": `--cap-drop ALL` plus the few `--cap-add` entries the real run shows a
  package install as root on a bind mount cannot do without, and a non-root `--user` where the
  image allows it. Until the Mac gate's real run settles that list, neither is applied.
- **Disk outside `/workspace` is not measured.** The copy size cap measures the copy, which is
  the only folder Camerata can see. A client test that writes elsewhere in the container (`dd
  if=/dev/zero of=/tmp/fill`, a cache in the home folder) writes to the container's own
  filesystem, which nothing here watches and the memory cap does not cover. It is freed when the
  container is removed, but until then it can fill the disk: on a Linux engine the host's disk
  directly, on the Mac the engine's disk image, which grows on the host. Two ways to close it,
  decided with #659 on the Mac gate's real arm64 run, because only a real engine shows which
  images break: (1) a read-only root with memory-backed `/tmp` and home folders (`--read-only`
  plus `--tmpfs`), so the memory cap bounds everything that is not `/workspace`; (2) polling the
  container's own size through the engine and stopping the phase past a cap. Until one lands, the
  container runner is not used on a client inspection (#659 makes the bound a gate for client
  work), and the docs say the size cap covers the copy only.
- **Quitting while a removal is under way.** The `rm -f` child runs on when the app exits, but
  the thread that waits for it and then deletes the copy does not: the copy
  (`camerata-container-check-*` in the temporary folder) stays, and so does the record of what
  could not be cleaned up. A sweep of stale copies at startup is for #659, with the run wiring.
- **A process killed outright.** A check dropped or panicking removes its container, but a
  process killed outright (power loss, `kill -9`) runs no code at all: its container (named
  `camerata-check-<pid>-...`) runs on until its own command ends, and its copy
  (`camerata-container-check-*` in the temporary folder) stays. `docker ps -a --filter
  name=camerata-check-` lists such containers. A sweep at startup is for #659, with the run
  wiring.

- A Docker CLI `proxies` entry in `~/.docker/config.json` makes the CLI add proxy variables to
  every container it starts. No run option turns that off; pointing `DOCKER_CONFIG` at an empty
  folder would, but would also drop the context that OrbStack and Colima select there.
- On a Linux engine (not Docker Desktop or OrbStack, which map file owners), files the container
  writes into the copy as root may be left behind when the copy is deleted.
- The job's image is trusted as named; pinning it by digest is the job author's choice.
