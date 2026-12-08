# TECHNICAL.md — Camerata Under the Hood

> **Start with [`OVERVIEW.md`](OVERVIEW.md)** for the high-level map; this is the deep code-level
> reference under it.

> **Audience:** developers and architects who want to understand HOW Camerata
> works in code, not what it does for end users. For the user-facing feature
> reference, see `docs/USER_GUIDE.md`.
>
> **Accuracy discipline:** this document must be kept in sync with the code as
> things change. If you rename a crate, move a module, add an enforcement arm,
> or change a store's persistence path, update the relevant section here in the
> same commit. A stale technical reference is worse than no reference.

> **Quick map of the inspection engine (added 2026-11-18).** How one inspection runs, in order:
> section 6d. The agent finder (the second finder, pieces and joints, the review room, the rules
> checklist, coverage): 6e. Every stage model, its default, the precedence, the client lock and
> how to run with Opus 5.5 as finder and group reviewer: 6f. The group reviewer: 6g. What the review
> screen shows and where each thing comes from (Stage 1 line, severity bounds, Possible false
> positive, Possible duplicate, held rows, Engine Check and its second look, one cause per problem,
> the business and technical why): 6h. Every `camerata inspect` flag and default, the exit codes,
> the other commands and the state folder: 6i. The pre-flight estimate, the spend limit, the cost
> panel, run to completion and the two backends: 6j. The release gate's 18 checks and the files in
> the export package: 6c. Saved runs and the resume rules: 14. The current defaults: the finder is
> **Agent**; the scan model is Sonnet 5.5; calibration is Opus 5.5; the group reviewer and the
> agent finder are Opus 5.5; the duplicate check and the rule fit judge are Sonnet 5.5; the fix stage is Haiku 5.5; the
> clone judge is Haiku 5.5.
>
> | Word | Meaning in this file |
> |---|---|
> | finder | the part of an inspection that reads the code and reports problems: the engine finder (rule by rule) or the agent finder (one model per part) |
> | finder problem | the finder's own unit: one thing wrong, with every place it was seen. Each place becomes a row; in the client package a Problem is at exactly one place |
> | piece | the files one finder agent reviews; the unit of the agent finder's work |
> | joints | the one extra agent call that reviews only what shows across pieces |
> | room | the small closed file tree one agent works in; nothing outside it exists for the agent |
> | checklist | the rules a piece owes an answer to: problems, clean, not a problem here or not applicable |
> | coverage | which files were read in full, read in part, sent again or not reviewed, from the tool trace only |
> | stage 1 and stage 2 | the per site reviewer (calibration, or the agent's own rating) and the group reviewer |
> | row | one rule broken at one place (code: finding, site); every place of a finder problem is its own row, named by its site key, which the workbook prints as Row id |
> | rule group | the rows of one rule that share one cause (code: sub-group, `sub:` node); it sits under one rule node |
> | cause or Fix | one or more rule groups whose places are one change; the client counts Fixes |
> | place | one file and line, or one whole file, in one repo; it holds every row there, and one row heads it as the Problem the client reads |
> | escalation | a site the group reviewer wants the architect to look at, ranked against a budget |
> | held | a row that must be ruled on before it can go to a client |
> | ruled out | a row the reviewer decided is not a problem (a False positive decision) |
> | Engine Check | the architect's own sample of rows, "did the engine get this right?"; internal only |
> | second look | a second Engine Check sample of the rows the reviewer ruled out while the engine flagged them |
> | client engagement | a run for a client: API backend and Anthropic models only, client code never executed unless opted in |
> | run to completion | no client export with a failed or unfinished part |

---

## 1. System overview and crate map

Camerata is a single Rust workspace: 29 crates under `crates/` plus one
maintainer-only tool, `tools/corpus-verifier`, that is NOT a dependency of any app
crate, so 30 workspace members in total (`crates/rules/tests/docs_crate_graph.rs`
holds these counts to `Cargo.toml`). All load-bearing
code is Rust; the only optional non-Rust piece is a future TypeScript AST sidecar
described in `docs/ARCHITECTURE.md` that does not exist yet.

### Workspace members (`Cargo.toml`)

| Crate | Binary / Lib | One-line purpose |
|---|---|---|
| `camerata-api-types` | lib | Pure serde wire-contract leaf. DTOs shared across every layer (uow/project/lifecycle/llm-response/credentials/model-registry/workitems/stories/run/governance). Zero `camerata-*` dependencies (only `serde`/`serde_json`/`chrono`/`thiserror`). |
| `camerata-core` | lib | Orchestrator brain: roles, tasks, DAG, coordination. Makes ZERO model calls. Defines the shared traits (`GovernanceGateway`, `AgentDriver`, `CheckRunner`) the rest of the stack depends on. |
| `camerata-app-core` | lib | Framework-agnostic backend domain types + pure state transitions (`RUST-HEADLESS-CORE-1`); no `axum` dependency. Depends on `camerata-api-types`. |
| `camerata-ui-core` | lib | Framework-agnostic UI logic + state (`RUST-HEADLESS-CORE-1`); no `dioxus` dependency. Holds the `GovDevState` TEA model (governed-dev poll/change-detection). Depends on `camerata-api-types`. |
| `camerata-llm` | lib | The `LlmPort` seam (renamed from `Completer`, relocated out of `camerata-server`): the `Llm` Anthropic transport, `OpenRouterCompleter`, `build_completer` + fallback chain, the batch path, the credential store, model registry, rate limiter, usage ledger. Depends only on `camerata-api-types`. |
| `camerata-intake` | lib | PO-mode intake form schema + LeadEngineer (architect-abstracted second level). |
| `camerata-gateway` | lib + bin (`camerata-gateway`) | Layer-1 real-time governance gate. A Rust MCP server; also usable in-process. |
| `camerata-agent` | lib | Agent runtime: drives `claude -p` subprocesses, parses stream-json. Implements `AgentDriver`. |
| `camerata-rules` | lib | Rule corpus loader, rule-subset selection, and the corpus-load build gates. Carries two independent classification axes: `EnforcementKind` (prose / structured / mechanical / architectural - what kind of conformance check the rule needs) and, since 2026-10-09, `RuleKind` (defect / decision / default_with_exceptions, plus `decision_with_floor` since 2026-10-13 - whether the rule can accuse a codebase of a fault at all). Also owns `inspectable` (W16: whether a scan may assess the rule at all, or it is emit-only), the authored severity bounds (`max_severity`, `min_severity`, `deviation_ceiling`) and the `Verification` provenance ladder. Also owns the per-rule `version` / `last_reviewed`, `Rule::content_hash()` and the `CORPUS_LOCK.toml` lock gate, and the corpus-freshness watermark with its overdue / due-soon / never-confirmed report (see §5). Field-by-field reference: `docs/RULES_REFERENCE.md`. |
| `camerata-orchestrator-core` | lib | The confidence-dial engine: a pure effect-signature decision-CLASS classifier that never relies on a model's self-report. Named `-core` to avoid colliding with the repo and binary name `camerata-orchestrator`. |
| `camerata-check` | lib + bin (`camerata-check`) | Layer-3 CI-parity: a standalone binary distributing the native architectural-checker registry (`camerata_checks::arch_checker`) so a CLIENT's own CI can run the same checks with no Camerata server or cockpit. Depends on `camerata-checks` + `camerata-rules` only, NEVER on `camerata-server`. See `crates/camerata-check/README.md`. |
| `camerata-preview` | lib | Local-first `dx serve` live-preview adapter: status parser, process manager, and the edit-verify fallback. See `crates/preview/README.md`. |
| `camerata-scaffold` | lib | Rust-fullstack PWA scaffolder: the vetted Dioxus-fullstack skeleton (templates under `crates/scaffold/templates/skeleton/`, including the `AGENTS.md` / `CONVENTIONS.md` the scaffolded project starts with) plus the `ScaffoldStrategy` fit-check seam. |
| `camerata-persistence` | lib | SQLite state store (`sqlx`) + JSON provenance, plus the `governance_events` audit-trail table (`GovernanceLog`). |
| `camerata-checks` | lib | Layer-2 post-task gate: `CheckRunner` + `cargo fmt`/`cargo clippy`/`cargo test` subprocess runners (plus the polyglot and cross-agent integration runners, §3/§3a). |
| `camerata-fleet` | lib | Reusable governed-fleet build logic, shared by CLI and UI. |
| `camerata-server` | lib + bin | Axum HTTP/WS BFF the cockpit talks to. As of the 2026-07-08 adapter-ladder batch, `camerata-ui` reaches it by spawning it as a subprocess, not by embedding it in-process. Contains the onboarding scan pipeline, arm/emit, workspace/git controls, the WorkItem/UoW layer, all HTTP routes, and re-export shims for the DTOs/provider stack relocated to `api-types`/`llm`. |
| `camerata-client` | lib | Typed async HTTP client over the BFF's `/api/*` routes (base URL from `CAMERATA_BFF_URL`, default `http://127.0.0.1:8787`). Shared plumbing under the MCP and CLI adapters. Depends only on `camerata-api-types` plus generic HTTP/serde crates. |
| `camerata-mcp` | lib + bin (`camerata-mcp`) | First MCP adapter rung: an `rmcp` 1.7 stdio server exposing Camerata verbs (`list_stories`/`get_run`/`list_uows`/`assign_work_item`/`start_run`/`run_events`/`recent_events`) as MCP tools, each delegating to `camerata-client`. |
| `camerata-cli` | bin (`camerata`) | CLI binary entry point, now FOUR families of subcommand: (1) the in-process demo/eval harness (`live-demo`, `po-demo`, …); (2) HTTP-adapter subcommands over `camerata-client` (`stories`/`run`/`uows`/`assign`/`start-run`/`events`/`recent-events`); (3) `inspect` - the headless Codebase Inspection product command, which runs the whole pipeline in-process with no BFF and no UI and writes the product-export ZIP (§6a); (4) `integrity-gate` - the pre-flight scan-integrity verdict with its own three-value exit contract (§6b); plus (5) `corpus check|confirm|lock` - the operator surface for the corpus freshness watermark and the rule version lock (§5). Still depends on `camerata-server` for `eval` and `inspect`. |
| `camerata-ui` | bin (`camerata-ui`) | Dioxus desktop cockpit. SPAWNS `camerata-server` as a subprocess (runtime binary resolution, health-poll readiness, reuse-if-already-healthy, kill-on-exit watchdog) rather than embedding it; no crate dependency on `camerata-server`. Talks to the BFF over localhost HTTP/WS (currently via raw `reqwest`, not yet via `camerata-client`). |
| `camerata-worktracker` | lib | `WorkItemProvider` port: canonical story shapes, sync policy, native provider, and adapters for GitHub Issues, GitHub Projects v2, Jira Cloud, Azure DevOps Boards. |
| `camerata-maintenance` | lib | Tier-2 standing post-publish ops agent (dependency upgrades, security patches, secret rotation). |
| `camerata-deploy` | lib | Tier-2 BYO-infra publish: `DeployTarget` seam + local + Azure adapter. |
| `camerata-linter-registry` | lib | Citation validator: canonical linter rule-id lists per tool, plus a corpus-scan report used to ground `mechanical` rules to real linter ids (`Verification::Grounded`). |
| `camerata-ai-detect` | lib | Leaf crate: the deterministic AI detection of stack detection (#370, #723). Given one file's path and text it returns the AI evidence in it (`ai_signals`); the server re-exports its `AiSignal` and `AiSignalKind`. Depends only on `serde`, `serde_json` and `toml`, no `camerata-*` crate; its own crate so a mutation run rebuilds it alone instead of the server (see "AI detection" below). |
| `camerata-secrets` | lib | Leaf crate: the one secret-shape detector and redactor shared by the gateway, the scan floor, the chat scrubber and the export release gate. No `camerata-*` dependencies. |
| `camerata-source-check` | lib | Corpus source freshness: fetches every rule's `[[sources]]` url, records ok / redirected / dead / unreachable, hashes cited sections against a sidecar and renders the report. Never edits a rule. Depends on `camerata-rules`. |
| `camerata-test-env` | lib | TEST SUPPORT ONLY: the `EnvGuard` env-var override and the `process_env` serial-key discipline test. A dev-dependency of the suites that change environment variables; no app crate depends on it. |
| `camerata-liveness` | lib | Run-liveness / stall detection primitive (progress-based, not wall-clock) shared by the agent runtime, the layer-2 runner, and the server for the watched/routine stall thresholds and cancellation. |

> The maintainer-only `tools/corpus-verifier` (a separate workspace member,
> not a `crates/` member) promotes rules `grounded → verified` via a branch + PR.
> It is the only write path to `verified` and is never a dependency of the
> shipped app.

### The crate dependency graph (the real DAG)

The real `[dependencies]` graph between the workspace members (test-only
`[dev-dependencies]` are excluded: those can point "back up" for integration tests
without forming a real cycle) is drawn once, in
[`PLATFORM.md`](../PLATFORM.md#the-crate-dependency-graph). That diagram is generated
from `cargo metadata`, and `crates/rules/tests/docs_crate_graph.rs` fails when it
disagrees with the manifests, so it is not repeated here. The README carries a compact
version of the same graph.

Read it bottom-up. `camerata-api-types` is the true floor: a pure-serde leaf with zero
`camerata-*` dependencies, so `camerata-app-core`, `camerata-ui-core`, `camerata-llm` and
`camerata-client` can all depend on it directly with no cycle between each other.
`camerata-core`, `camerata-secrets`, `camerata-ai-detect` and the leaf utilities (`liveness`, `linter-registry`,
`preview`, `deploy`, `maintenance`) also depend on nothing in the workspace. Adapters
(`persistence`, `worktracker`) and capabilities (`agent`, `gateway`, `checks`, `intake`,
`fleet`) build on the floor. `camerata-server` is the **composition root** that wires them
behind the Axum BFF, re-exporting the DTOs/provider stack it handed off to
`api-types`/`llm` via shims so old call sites keep compiling. `camerata-client` is the
shared typed-HTTP plumbing under both adapters, `camerata-mcp` (an MCP server exposing the
same verbs as tools) and the CLI's HTTP subcommands; the CLI also links `camerata-server`
directly for the in-process `eval` and `inspect` commands. `camerata-ui` does not depend
on the `camerata-server` crate at all: it spawns the `camerata-server` binary as a
subprocess. Every arrow points down the stack: the graph is a DAG, and the compiler
enforces it (a cycle between library crates does not compile). `camerata-linter-registry`
has no workspace dependencies and no app crate depends on it; the maintainer-only
`corpus-verifier` tool depends on `camerata-core` and `camerata-rules`.

### Process and runtime model

Dev builds on macOS are signed with a local self-signed "Camerata Dev" certificate
(`scripts/sign-dev.sh`), so the Keychain's "Always Allow" survives a rebuild. `cargo run` does it
through `scripts/cargo-runner.sh` (set in `.cargo/config.toml`); after `cargo build --release`, run
`scripts/sign-dev.sh target/release/camerata target/release/camerata-ui` yourself. It is a no-op
off macOS, on CI or without the certificate, and it is not release signing.

When you run `cargo run -p camerata-ui`:

1. The Dioxus desktop process starts. As of the 2026-07-08 adapter-ladder batch,
   `crates/ui/src/server_process.rs` SPAWNS `camerata-server` as a **subprocess**
   rather than embedding `camerata_server::serve()` in-process on an OS thread:
   it resolves the binary (`CAMERATA_SERVER_BIN` env var, then a binary next to
   the running `camerata-ui` executable, then a `target/debug` dev fallback),
   health-polls `/api/health` for readiness, reuses an already-healthy server
   already on the port instead of spawning a duplicate and runs a watchdog that
   kills the child process when the desktop app exits (the guard that owns the
   child reaps the watchdog when it stops the server itself, #82).
   `camerata-ui` no longer has a crate dependency on `camerata-server` at all.
   **Identity before reuse (#566).** `/api/health` reports `commit`, `dirty`,
   `data_dir` (`app_dirs::camerata_dir()`) and `state_dir`
   (`scan_cache::state_dir::dir()`). Before reusing a healthy server, the launcher
   (`decide_reuse_or_spawn`) compares them with the app's own build and the folders
   its own environment resolves (`build_guard::Folders::for_this_app`, through the
   same `camerata_api_types::data_dir` and `state_dir` functions the server uses):
   build first, then data folder, then state folder. A server that differs, or names
   no folder where the app has one, is `LaunchDecision::Refuse`d: the launcher neither attaches to it nor
   spawns over it nor kills it, and `BuildGuard` shows the screen that names both
   sides instead of the cockpit. A spawned server inherits the app's environment, so
   `CAMERATA_DATA_DIR` and `CAMERATA_STATE_DIR` reach it (pinned by
   `the_spawned_server_inherits_the_data_and_state_folders`).
2. The BFF binds Axum to `CAMERATA_SERVER_ADDR`, `127.0.0.1:8787` by default; the app
   starts or attaches to its server on the same variable (`bff_addr`). All cockpit data flows over
   localhost HTTP/WebSocket (today via raw `reqwest` calls from `crates/ui`,
   not yet through the typed `camerata-client`). The cockpit never calls
   backend crates directly.
3. When a governed run is triggered, the orchestrator inside `camerata-server`
   spawns short-lived `claude -p` subprocesses (one per task/role), each locked
   to the MCP governance gate.
4. The MCP governance gate runs either as an in-process `GovernedGateway` (the
   `GovernanceGateway` trait implementation in `crates/gateway/src/lib.rs`) or
   as a separate stdio MCP server binary (`crates/gateway/src/main.rs`). Both
   call the same pure `evaluate_call` function — no divergence.
5. Other adapters reach the same BFF without going through the desktop app at
   all: `camerata-cli`'s HTTP subcommands and `camerata-mcp` (an `rmcp` stdio
   MCP server) both go through `camerata-client`, the typed async client over
   `/api/*` (base URL from `CAMERATA_BFF_URL`, default `127.0.0.1:8787`).

### Language boundary

Everything load-bearing is Rust. The cockpit UI (`camerata-ui`) is Dioxus (Rust
targeting desktop via WebView). `camerata-server` is Axum (Rust). The governance
gate is `rmcp`-based Rust. The agent runtime drives `claude -p` (the Claude Code
CLI) as a subprocess. There is no Node.js or TypeScript in the active runtime.
The historical `TECH_DESIGN.md` describes a TypeScript orchestrator that was
replaced; disregard it for current code.

---

## Enforcement model overview

Camerata enforces rules across **four check layers** — **L1** Security · **L2** Mechanical ·
**L3** AI code review · **L4** Origin/CI — bound by the rules as a single source of truth, with
the lead orchestrator guaranteeing cross-repo contracts on top. The canonical model (rule types,
the wiring cost, and why the layers drift) is [`ENFORCEMENT_MODEL.md`](ENFORCEMENT_MODEL.md):

![Camerata enforcement model](enforcement-model.svg)

> **Numbering note — reconciled.** Camerata's canonical four-stage model is
> **L1** Security (MCP gate) · **L2** Mechanical (post-task check runner) · **L3** AI code
> review (the agentic reviewer) · **L4** Origin/CI (the repo's own pipeline). The prose in
> this file and in USER_GUIDE.md is now reconciled to that numbering: every reference that
> means CI reads **L4** (or "Layer 4"), and **L3** is reserved for the AI code reviewer. The
> ONLY remaining legacy is the **code** flag name `layer3_only` (`Rule::is_layer3_only()`),
> which means **CI-only (L4)** despite its name. **The flag name is intentionally not renamed
> in code** to avoid a corpus-wide migration, so a reader who greps the source for "layer3"
> finds the CI tier, not the AI reviewer. The canonical ENFORCEMENT_MODEL.md is the
> authoritative stage reference.

## 2. Layer-1 MCP gate

### What the gate is

`crates/gateway` is a Rust MCP server that implements the
`camerata_core::GovernanceGateway` trait. It is the **deny-before-execute**
checkpoint: every tool call an agent attempts is evaluated against the role's
rule-subset BEFORE the side effect happens. A denied write never touches the
filesystem.

### How it is defined

`crates/gateway/src/lib.rs` is the library half. The key types:

- `GovernedGateway` — holds a `HashMap<SessionId, Role>`. Each `Role` carries
  its `rule_subset: Vec<RuleId>` (assigned when an agent is spawned). `bind()`
  registers a session; `evaluate()` looks up the session's role and calls
  `evaluate_call`.
- `evaluate_call(rule_subset, call)` — the single source of truth for layer-1
  governance. It iterates the subset, calling `apply_rule` on each. The **first
  rule that denies wins** (fail-closed, cheapest explanation in the bounce-back
  message). Pure function: same inputs always yield the same `Decision`.
- `apply_rule(rule, call)` — dispatches through `RULE_REGISTRY` by rule-id
  string. Unknown ids are safe no-ops: the gate is permissive about rules it
  has not implemented, never about calls.
- `RULE_REGISTRY: &[RuleEntry]` — static ordered list of all implemented rule
  arms. Each entry is `(id, description, arm: RuleArmFn)` where `RuleArmFn` is
  `fn(path: &str, content: &str) -> Result<(), String>`.

The gate currently enforces 13 rules across `RULE_REGISTRY` (`enforced_gate_rules()` returns all
13). The **deterministic security floor** (the seven `SEC-*`/`ARCH-*` content and path
rules) is the conceptual backbone for the enforcement tables in §5a:

| Rule ID | Keys off | What it denies |
|---|---|---|
| `GOV-1` | path | Writes whose path contains the substring `"forbidden"`. |
| `SEC-NO-PATH-ESCAPE-1` | path | Writes with a `..` traversal segment or a `.git`/`.ssh` directory component (segment-split, not substring). |
| `SEC-NO-SECRET-FILES-1` | path (filename) | Writing a real `.env`, private-key files (`.pem`/`.key`/`.p12`/`.pfx`/`id_rsa`/etc.), or keystores. |
| `SEC-NO-HARDCODED-SECRETS-1` | content | Hardcoded credential literal: GitHub tokens (`ghp_`/`gho_`/`ghu_`/`ghs_`/`github_pat_`), Slack tokens (`xox[baprs]-`), AWS keys (`AKIA`), OpenAI/Stripe `sk-` keys, Google API keys (`AIza`), PEM private-key headers, or a long opaque literal assigned to a secret-named identifier. Uses a `OnceLock<Regex>` compiled once. |
| `SEC-NO-RAW-SQL-CONCAT-1` | content | SQL built via string concatenation or format interpolation; requires DML keyword + confirming SQL clause + interpolation marker to fire. |
| `ARCH-NO-SECRETS-IN-URL-1` | content | A URL carrying a secret in its query string (`api_key`/`token`/`secret`/`password`/`access_token`). |
| `SEC-NO-PRIVATE-KEY-1` | content | PEM private-key block header (RSA, EC, DSA, OPENSSH, PGP, PKCS#8). |
| `SEC-NO-VENDOR-TOKEN-1` | content | High-precision vendor credential token shapes: AWS `AKIA`/`ASIA`, GitHub `gh*_`, Slack `xox*-`, Stripe `sk_live_`, Google `AIza*`, Anthropic `sk-ant-`. |
| `SEC-NO-SECRET-FILE-1` | path | Writing a path whose name marks it as secret-bearing (`.pem`, `.p12`, `.pfx`, `.key`, `.jks`, `.keystore`, `id_rsa`/`dsa`/`ecdsa`/`ed25519`, real `.env` files). Companion to `SEC-NO-SECRET-FILES-1` for the brownfield audit. |
| `SEC-NO-DISABLED-TLS-1` | content | Content that disables TLS verification (`verify=False`, `rejectUnauthorized:false`, `InsecureSkipVerify:true`, `NODE_TLS_REJECT_UNAUTHORIZED=0`, `CURLOPT_SSL_VERIFYPEER false/0`). |
| `SEC-NO-UNSAFE-DESERIALIZATION-1` | content | An unsafe deserialization call on untrusted input: Python `yaml.load` without `SafeLoader`/`FullLoader`, `yaml.unsafe_load`, `pickle.load`/`loads`; PHP `unserialize()`; Ruby `Marshal.load`/`restore`; .NET `BinaryFormatter`/`NetDataContractSerializer`/`LosFormatter`/`ObjectStateFormatter`. Java deserialization is a known gap (too many false positives without AST context). |
| `SEC-NO-CAMERATA-CONFIG-1` | path | Any `gated_write` target whose path contains a `.camerata` segment (split on `/` and `\`). Protects the SSOT manifest and all operator config from agent edits. See §3 SSOT manifest. |
| `SEC-NO-GIT-STATE-MUTATION-1` | content | File content containing a git command that mutates working-tree state (`git stash`, `git reset --hard`, `git clean -f/-d`, `git checkout -- ` / `git checkout .`, `git rebase`, `git restore`, `git worktree remove`). Agents have no shell access but could encode these in a script. |

The **deterministic floor** is the seven `SEC-*`/`ARCH-*` content and path rules:
`SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-RAW-SQL-CONCAT-1`, `ARCH-NO-SECRETS-IN-URL-1`,
`SEC-NO-PRIVATE-KEY-1`, `SEC-NO-VENDOR-TOKEN-1`, `SEC-NO-SECRET-FILE-1`,
`SEC-NO-DISABLED-TLS-1`. The path-escape and GOV-1 rules are write-time structural
gates (not content scanners) and are NOT included in the brownfield audit floor;
`SEC-NO-CAMERATA-CONFIG-1` is a manifest-protection rule, described separately; the
unsafe-deserialization and git-state-mutation rules are later additions layered on top of the
original seven (see `docs/decisions/2026-06-22_floor_rules_and_test_scope_gate.md` for the
original expansion, and `docs/ENFORCEMENT.md` for the 2026-07-08 real-MCP-boundary verification
of all 13 rules via `crates/gateway/src/main.rs`'s `mcp_gated_write_boundary_tests` plus the
real-transport test in `crates/gateway/tests/mcp_gated_write_deny.rs`).

### Test-scope-aware gate (`TestScopePolicy`)

Each gate rule declares a `TestScopePolicy` (defined in `crates/gateway/src/lib.rs`):

- **`Waive`** — the rule does not apply in test scope. Used for
  `SEC-NO-RAW-SQL-CONCAT-1` (test migrations write raw SQL legitimately) and
  `SEC-NO-DISABLED-TLS-1` (test infrastructure may connect to local TLS proxies
  without proper certs). At the gate, Waive means the arm returns `Ok(())` —
  the write is allowed.
- **`Downgrade`** — the rule fires in test scope. At the gate, Downgrade still
  returns `Err(...)` — the write is DENIED. The brownfield audit (scan layer)
  additionally down-ranks the finding to `low` severity and adds a test-path
  note; but at the GATE the deny is unconditional. Default for unknown rules
  (conservative).

`test_scope_policy(rule_id)` is the single source of truth. The test-scope
primitives — `is_test_or_fixture_path`, `test_scope_line_ranges`, `is_in_test_scope`,
`TEST_PATH_NOTE`, `TEST_PATH_SEVERITY` — live in `crates/gateway/src/lib.rs` as `pub`
items and are re-exported for use by `crates/server/src/onboard.rs`.

**Cross-layer contract.** The Waive/Downgrade distinction means:

| Layer | Waive | Downgrade |
|---|---|---|
| Gate (layer-1) | Allow (arm returns `Ok`) | DENY (arm returns `Err`) |
| Scan (brownfield audit) | Finding dropped entirely | Finding kept, severity lowered to `low`, `in_test=true` |

### How the gate is wired to agents

`crates/agent/src/lib.rs` builds the `claude -p` argv in `ClaudeCliDriver::build_args`:

- `--allowedTools` is set to `Read Glob Grep LS mcp__camerata__gated_write` only.
- `--disallowedTools` explicitly lists `Bash Write Edit MultiEdit NotebookEdit Task`.
- `--strict-mcp-config` ensures only the Camerata MCP server's tools are available.
- `--mcp-config <path>` points to the JSON file that tells Claude Code to connect
  to the gate (the stdio transport in `crates/gateway/src/main.rs`).

The net effect: an agent's **only mutation path** is `mcp__camerata__gated_write`,
which routes every byte through `evaluate_call` before touching disk. The `Task`
tool (subagent spawning) is explicitly denied to prevent a child agent regaining
`Write`/`Bash`.

Gate evaluation is a pure, in-memory pass over the role's rule subset: path
checks are segment tests; the content rules are pre-compiled regexes
(`OnceLock<Regex>`). Even over a multi-domain subset of dozens of rule ids the
cost is dominated by the few content regexes, not the iteration. The `claude -p`
round-trip is model inference, orders of magnitude larger; the gate adds no
perceptible latency. (The specific microbenchmark figures previously quoted here
were point-in-time and are not reproduced from code — treat the relative
ordering, not absolute numbers, as the durable claim.)

### Honesty caveat: no human-visible audit log yet

The gate denies and bounces the call back to the agent. There is **no
human-visible enforcement catch-ledger** in the current build (Phase 2, tracked
in GitHub issue #69). Do not assume "audit trails" exist for denied writes; the
gate enforces silently from the operator's perspective until that feature ships.

### Fail-closed behavior

An unknown session (`SessionId` not in the `GovernedGateway` map) returns
`Decision::Deny { rule: gov1_rule(), reason: "no role bound..." }`. There is no
silent allow path for an unregistered session.

---

## 3. Layer-2 post-task checks

Layer-2 is the deterministic gate that runs on the agent's OUTPUT after a task
finishes, in the coordinator's bounce-and-revise loop. It is **cross-language,
polyglot, repo-pinned, and fail-closed** — no longer Rust-only-hardcoded.

### The `CheckRunner` return: `CheckOutcome { violated, diagnostics }`

`CheckRunner::check` returns a `CheckOutcome`, not a bare `Vec<RuleId>`:

```rust
pub struct CheckOutcome {
    pub violated: Vec<RuleId>,   // the rule-id verdict the loop bounces on
    pub diagnostics: String,     // captured, truncation-bounded toolchain stdout/stderr
}
```

`violated` is unchanged behavior: the structural verdict. `diagnostics` is the
raw toolchain output (clippy / tsc / pytest / go vet / manifest command
stdout+stderr) each runner captures while producing that verdict — the "strict
stack trace" a literal open-weight model needs in order to self-correct rather
than guessing from the rule id alone. Every runner populates it (empty on a clean
pass, or when the tool has no meaningful stdout). The composites (`RustCheckRunner`,
`PolyglotCheckRunner`, `CombinedCheckRunner`, `ManifestCheckRunner`) concatenate
their sub-runners' diagnostics in cheapest-first order so the most-relevant output
lands last.

To bound prompt size and keep the KV-prefix cache warm, `CheckOutcome` caps
`diagnostics` at **`DIAGNOSTICS_CAP_BYTES` = 16 KiB**, dropping the OLDEST bytes
(head) and keeping the TAIL — the failing assertion / final error summary — on a
UTF-8 char boundary. The Layer-2 bounce (`dev_implement_run.rs`) appends this
diagnostics text AFTER the violated rule ids, at the same cache-friendly prompt
tail `append_bounce_feedback` uses (see the LIFECYCLE-5 ADR,
`2026-07-05_lifecycle-loop-and-concurrency.md`). This is stack-agnostic: the loop
forwards whatever the detected toolchain emitted and hardcodes no tool.

### The SSOT manifest (`.camerata/checks.toml`)

`.camerata/checks.toml` is the **single source of truth** for custom deterministic
gate checks. Both Layer 2 and Layer 4 derive from this file; drift between them is
structurally impossible. See
`docs/decisions/2026-06-22_check_manifest_single_source_of_truth.md`.

**Manifest schema:**

```toml
[[check]]
id       = "ARCH-API-LAYERING-1"          # rule id; violation id on nonzero exit
name     = "API layering"                  # human-readable label
command  = "scripts/check_layering.sh"     # shell command; cwd = repo root
severity = "high"                          # "high" | "medium" | "low" (all severities block)
in_loop  = true                            # true = Layer 2 + Layer 4; false = CI-only (Layer 4)

# Optional pinning fields (see §3 "Tool-version pinning" below)
tool     = "dependency-cruiser"
version  = "6.3.0"
install  = "npm install -g dependency-cruiser@6.3.0"
```

All five core fields are **required** (no serde defaults). A missing field is a
parse error, not a silent mis-configuration. A missing manifest is NEVER fatal —
it logs a warning and yields zero custom checks; built-in runners (fmt/clippy/test)
are unaffected.

**`in_loop` vs `ci-only`:**

| `in_loop` | Runs at | Use when |
|---|---|---|
| `true` | Layer 2 AND Layer 4 | Check is fast (< 30 s), needs no external secrets or services; the agent gets early feedback. |
| `false` | Layer 4 (CI) only | Check needs secrets, external services, or a long runtime that would stall the agent loop. |

**Parity guarantee — structural, not conventional.** Both the Layer-2
`ManifestCheckRunner` and the Layer-4 CI workflow generator in
`crates/server/src/workflow_gen.rs` call the SAME shared functions:

- `layer2_commands(stack, manifest)` — exact commands Layer 2 runs: built-in
  stack commands + `in_loop = true` manifest entries.
- `all_ci_commands(stack, manifest)` — superset Layer 4 runs: built-in stack
  commands + ALL manifest entries (in_loop + ci-only).

`layer2_commands ⊆ all_ci_commands` holds by construction (same built-ins, same
in_loop entries, plus ci-only extras). A unit test in `workflow_gen.rs` asserts
this parity for all stack variants.

**Composition.** The manifest runner is ADDITIVE on top of the built-in language
runners:

```
CombinedCheckRunner
  ├── PolyglotCheckRunner (language runners — Rust/JS/Go/Python/Ruby/Java/C#)
  └── ManifestCheckRunner (in_loop checks from .camerata/checks.toml)
```

`runner_for_worktree` in `crates/checks/src/multilang.rs` returns a
`CombinedCheckRunner`. The manifest runner runs AFTER the language runner. Both
run on every bounce pass — the agent gets the full picture in one bounce-back.

**Gate-edit hard-guard.** The manifest defines what Layer 2 enforces; an agent
that could edit `.camerata/checks.toml` could silently disable its own gates.
`SEC-NO-CAMERATA-CONFIG-1` (§2) denies any `gated_write` targeting a `.camerata`
path segment. Only operator commits (human, not agent) can change the manifest.

### Tool-version pinning

**The problem.** The manifest SSOT eliminates rule-definition drift. But an
external linter at the wrong version (e.g. `dependency-cruiser` 5.x vs 6.x, or
Semgrep 1.x vs 1.y) can return DIFFERENT results on the same ruleset — producing
"green at Layer 2, red at Layer 4" even with a stable rule definition. The SSOT
breaks at the tool-version boundary.

**The fix.** Three optional fields on `ManifestCheck` (all `#[serde(default)]` for
back-compat with existing manifests):

| Field | Type | Semantics |
|---|---|---|
| `tool` | `Option<String>` | Tool/binary name (`"dependency-cruiser"`, `"semgrep"`). Required when `version` is set. |
| `version` | `Option<String>` | EXACT pinned version string (`"6.3.0"`). No ranges, no carets — determinism requires an exact match. |
| `install` | `Option<String>` | Exact install command (`"npm install -g dependency-cruiser@6.3.0"`). Explicit because install mechanisms span pip/npm/cargo/go; guessing is fragile. |

**Layer 4 installs; Layer 2 verifies.** For a pinned check the generated CI
workflow emits a dedicated install step IMMEDIATELY before the check's run step:

```yaml
- name: "install dependency-cruiser (6.3.0)"  # pinned install for ARCH-API-LAYERING-1
  run: npm install -g dependency-cruiser@6.3.0

- name: "dependency-cruiser layering (ARCH-API-LAYERING-1)"
  run: depcruise --config .dependency-cruiser.cjs src
```

`all_ci_commands` and `layer2_commands` both interleave install entries
immediately before their check entries in the returned list. The parity invariant
(`layer2_commands ⊆ all_ci_commands`) is preserved: in_loop install+check pairs
appear in both; ci-only install+check pairs appear only in `all_ci_commands`.

**Layer 2 checks the version before running the command.**
`check_tool_version(tool, pinned)` in `crates/checks/src/manifest_runner.rs` runs
`<tool> --version` and compares the output using the pure function
`version_matches(output, pinned)`. The probe goes through the shared
`camerata_checks::version_probe::run_version_probe` and is bounded by
`VERSION_PROBE_DEADLINE` (60 s). A tool that does not answer in time is killed and the outcome
is `VersionCheckOutcome::NoAnswer`: the check is a violation whose message names the tool and
the deadline ("VERSION CHECK STOPPED"), and its command is not run (#801).

`version_matches` enforces word-boundary semantics: the character immediately
before/after the match must NOT be a digit or dot (the boundary chars of a version
token). This ensures `"6.3.0"` does NOT match inside `"16.3.0"` (left boundary is
digit `1`) but DOES match in `"v6.3.0"` (boundary is `v`) and `"tool 6.3.0\n"`
(boundary is whitespace). Comparison is byte-exact; no semver range semantics.

**On mismatch or tool absent: hard violation, not a warning.** A version mismatch
is reported as a violation under the check's `id` — not a warning. Rationale: a
warning would still allow the agent loop to complete "green" on the wrong version,
reproducing the exact failure mode being fixed. The check command is NOT run on
mismatch (its output would be untrustworthy). The violation message always includes
the `install` command so the operator knows exactly how to resolve it.

**Layer 2 does NOT install tools.** Installing tools in the agent dev loop is too
heavy and side-effectful. This division — Layer 2 verifies the version, Layer 4
installs it — is the deliberate design. The repo's `rust-toolchain` / `go.mod`
already pin the repo's toolchain; version-pinning in the manifest closes the
"SSOT is only as deterministic as its least-pinned external dependency" gap for
user-registered linters.

### The Rust runner (`crates/checks/src/lib.rs`)

`RustCheckRunner` implements `camerata_core::CheckRunner` and composes three
concrete sub-runners:

- `FmtCheckRunner` — shells out to `cargo fmt --check`; maps failure to
  `RuleId("RUST-FMT")`.
- `ClippyCheckRunner` — shells out to `cargo clippy -- -D warnings`; maps
  warnings/errors to `RuleId("RUST-CLIPPY")`.
- `TestCheckRunner` — shells out to `cargo test --no-fail-fast`; maps a failed
  test or compile failure to `RuleId("RUST-TEST")`.

`RustCheckRunner::check` runs them sequentially, cheapest-first (fmt errors make
clippy noisy; a compile failure makes tests redundant), deduplicates the resulting
`violated` rule ids, and accumulates each sub-runner's captured stdout/stderr into
the `CheckOutcome.diagnostics` in that same cheapest-first order (test failures
land last). The subprocess invocation layer
(`crates/checks/src/subprocess.rs`) and the output-to-`RuleId` mapping layer
(`crates/checks/src/parse.rs`) are kept separate so the mapping logic is
unit-testable without spawning real subprocesses.

### The cross-language runners and the worktree selector (`crates/checks/src/multilang.rs`)

The Rust runner was historically the ONLY layer-2 gate, hardcoded at every
fleet/po-demo injection site, so a non-Rust worktree got no meaningful
bounce-and-revise. `multilang.rs` closes that gap. It adds, mirroring the Rust
runner's shape (one runner per supported language):

- `JsCheckRunner` — lockfile-pinned install (`npm ci` / `pnpm install
  --frozen-lockfile` / `yarn install --frozen-lockfile`, detected via
  `JsPackageManager::detect`; falls back to `npm install` with no lockfile) into
  `node_modules` if absent, then the repo's own `npm run lint` and `npm run test`
  scripts. Both failures map to `LAYER2-JS-CHECKS-1`.
- `PythonCheckRunner` — isolates deps in a `.camerata-venv` (`python3 -m venv`),
  installs from the repo's manifest (`pip install -r requirements.txt`, or
  `pip install -e .` for `pyproject.toml`/`setup.py`), then runs Camerata's pinned
  `ruff check .` (by absolute path, from the provider the server registers with
  `multilang::set_ruff_provider`, #587) and the venv-local `pytest`. Failures map to
  `LAYER2-PY-CHECKS-1`. (A `Pipfile`-only tree fails closed: pipenv is not
  auto-invoked. With no ruff provider, or a ruff that cannot be provisioned, the check
  fails closed too.)
- `GoCheckRunner` — `gofmt -l .` (non-empty stdout = unformatted), `go vet
  ./...`, `go test ./...`. Failures map to `LAYER2-GO-CHECKS-1`.
- `RubyCheckRunner` (manifest `Gemfile`) — `bundle install` + `bundle exec rubocop`
  + `bundle exec rspec`/`rake test`, pinned by `Gemfile.lock`. Maps to
  `LAYER2-RUBY-CHECKS-1`.
- `JavaCheckRunner` (manifest `pom.xml` for Maven, `build.gradle`/`build.gradle.kts`
  for Gradle) — `./mvnw -q verify` / `./gradlew check`, preferring the repo's wrapper
  for pinning and falling back to global `mvn`/`gradle`. Maps to `LAYER2-JAVA-CHECKS-1`.
- `CSharpCheckRunner` (manifest `*.csproj`/`*.sln`) — `dotnet format
  --verify-no-changes` + `dotnet build` + `dotnet test`, SDK pinned by `global.json`.
  Maps to `LAYER2-CSHARP-CHECKS-1`.

All SEVEN languages the corpus ships rules for now have a layer-2 runner (Rust, JS/TS,
Python, Go, Ruby, Java, C#). See
`docs/decisions/2026-06-22_layer2_ruby_java_csharp_runners.md`.

**Repo-pinned toolchain.** Linter/test versions come from the REPO's
lockfile/manifest, never baked into Camerata: `npm run lint` resolves the repo's
`node_modules` binaries, `pytest` is the venv-local one, Go and Rust are
pinned by `go.mod` / `rust-toolchain`. The effect is that layer-2 runs the SAME
toolchain as the repo's CI (layer-4). See
`docs/decisions/2026-06-21_layer2_repo_pinned_toolchain.md`. The one exception is
`ruff` (#587, owner ruling): Camerata provisions every scan tool itself, so the
Python check runs the pinned ruff from the tooling folder, never the venv's or one
on `PATH`.

**Polyglot composition.** `runner_for_worktree(worktree)` is the single
injection point the fleet and po-demo use in place of the old hardcoded
`RustCheckRunner::new()`. It calls `detect_languages(worktree)`, which
recursively walks the tree (pruning `node_modules`, `target`, `.git`, vendored
dirs, etc.) and pairs EVERY detected language with the directory whose manifest
declared it. It then builds a `PolyglotCheckRunner` that runs one sub-runner per
`(language, dir)` project — each against ITS subtree, not the worktree root — and
returns the UNION of their violations (deduped). A single-language repo simply
yields one sub-runner; a polyglot monorepo gets one per project.

**Fail-closed, on every axis.** A runner that CANNOT run returns `Err`, never a
false clean:
- toolchain missing on PATH → spawn `Err` propagates;
- no check defined (e.g. a `package.json` with neither a `lint` nor a `test`
  script) → `Err` ("could-not-run" is not a pass);
- dep install / venv creation failure → `Err`.

`PolyglotCheckRunner` runs ALL sub-runners (it never aborts early) and then, if
ANY returned `Err`, the composite itself returns `Err` naming every project that
could not be verified — a half-verified polyglot tree is not a verified one. The
ONE explicit pass-through is `NoopChecks`: when `detect_languages` finds zero
recognised manifests, the selector degrades to a no-op AND logs a loud warning.
That is not the fail-closed path — an unrecognised tree has no toolchain to be
"missing", so there is no check to fail closed on.

The fleet wiring lives at `crates/fleet/src/lib.rs` (`use
camerata_checks::runner_for_worktree;`, called where the coordinator's
`CheckRunner` is constructed).

**Bounce-and-revise loop:** when the coordinator (in `crates/core/`) receives
violations from the `CheckRunner`, it re-runs the agent with the violated rule ids
appended to the task, then re-checks. A rule still violated after the revise pass
becomes a residual in `RunReport::final_violations`; escalation is the caller's
policy. There is currently one bounce pass.

**Gate-probe — the end-to-end go/no-go (`crates/fleet/src/gate_probe.rs`).** `run_gate_probe()` is
the deterministic, hermetic proof that BOTH gate layers are wired — no `claude`, no network, no
tokens, so it runs in CI. It drives a story through the real engine: **Layer 1** has the real
`GovernedGateway` evaluate one planted violation for **every rule in `enforced_gate_rules()`** (the
full security floor) plus a clean control — every violation must `Decision::Deny` before it touches
disk and the control must `Allow` (proves the gate isn't deny-all). **Layer 2** runs the real
`FleetCoordinator` with a `BounceThenCleanDriver` + `DirtyThenCleanChecks` so the stage bounces
exactly once and resolves on the revise pass. `GateProbeResult::go()` is the conjunction (whole floor
denied ∧ control allowed ∧ bounced ∧ revise clean). Surfaced three ways: the CLI `camerata
gate-probe` (exit 1 on NO-GO), the `gate_probe_is_go_end_to_end` CI test, and the in-app **Gate
self-check** panel (`POST /api/gate-probe`) in Governed Development. Where `acceptance` proves a few
rules in isolation and the coordinator unit tests prove layer 2, this runs the WHOLE loop and reports
one verdict; `live-demo` is its non-hermetic twin (a real `claude -p` through the MCP gateway).

There is also a VCS-action gate (`crates/checks/src/vcs_action.rs`) that applies
deterministic process rules (`PROCESS-*`) over commit/PR/branch metadata — the
fourth enforcement point distinct from the content-layer `CheckRunner`. This gates
the metadata of the commit or PR Camerata is about to perform.

### Layer-2 bootstrap bypass (`skip_layer2`)

Layer 2 is fail-closed: a repo with a manifest but no lint/test wired returns
"could-not-run" (a hard failure), not a silent pass. That is correct governance, but it creates
a **bootstrap deadlock** — the very dev run that would *install* the linters/checkers fails
layer 2 *because the tools aren't there yet*. The escape hatch is an explicit, default-OFF,
per-run skip of ONLY layer 2:

- `StartRunReq` (`crates/server/src/lib.rs`) gains `skip_layer2: Option<bool>`
  (`#[serde(default)]` → absent = off). `start_run` reads it (`unwrap_or(false)`) and threads it
  through `start_governed_run` into both live executors (`execute_live_run` and
  `execute_live_run_tiered` in `live_fleet.rs`), which emit a visible cockpit info event when the
  bypass is active.
- `crates/fleet/src/lib.rs`: the private `layer2_runner(worktree, skip_layer2)` selects
  `NoopChecks` when `skip_layer2`, else the real language-matched `runner_for_worktree`. Two
  additive public entry points (`build_from_plan_with_model_iterations_and_layer2`,
  `build_from_plan_with_tier_map_and_layer2`) take the flag; the existing entry points delegate
  with `skip_layer2 = false`, so every existing caller is unchanged.
- **The gate is NEVER bypassed.** The bootstrap option skips only the post-task layer-2 lint/test
  bounce. Layer 1 (the MCP deny-before-write gate — agents are still spawned with `gated_write`
  only, `Task` disallowed) and the no-code-first decisions gate (`ensure_development_gate`) are
  UNCHANGED in both the on and off cases.
- The UI exposes it as a clearly-labeled, default-OFF, non-sticky per-run checkbox on the
  `DecisionsApproved` development-run control: "Bootstrap run — skip layer-2 checks". The POST
  body includes `"skip_layer2": true` ONLY when on; when off, the body is byte-for-byte today's
  contract.

See `docs/decisions/2026-06-22_ci_wiring_both_layers_and_layer2_bootstrap_bypass.md` and
`docs/decisions/2026-06-22_uow_button_styling_and_bootstrap_bypass.md`.

### Disk safety (cross-cutting)

Three mitigations prevent Camerata's own multi-UoW dev work from filling the disk.
See `docs/decisions/2026-06-22_dogfood_disk_safety.md`.

**1. Single shared `CARGO_TARGET_DIR`.** Without a shared target, each UoW worktree
writes its own `target/` (~5 GiB per worktree). The fix: set `CARGO_TARGET_DIR` to
`<clone>/.camerata-shared-target` — a sibling of `.camerata-worktrees/` inside the
shared clone, per-repo (different repos cannot share a cargo target). This collapses
N worktrees to one target directory, cutting N×5 GiB down to ~5 GiB.

Helper functions in `crates/server/src/workspace.rs`:
- `shared_target_dir(clone: &Path) -> PathBuf` — `<clone>/.camerata-shared-target`.
- `ensure_shared_target_dir(clone)` — creates it (best-effort).
- `derive_shared_target_dir(worktree)` — encodes the canonical layout
  (`<clone>/.camerata-worktrees/<branch-seg>` → `<clone>`), falls back to `None`
  for out-of-band worktrees.

`CARGO_TARGET_DIR` is injected at four call sites: `run_fmt_check`, `run_clippy`,
`run_test` (in `crates/checks/src/subprocess.rs`) and `ClaudeCliDriver::build_command`
/ `GenericCliDriver::build_command` (in `crates/agent/`).

Concurrency tradeoff: Cargo file-locks `target/` during a build, so concurrent
builds on the same repo serialize at the lock. Correctness over parallelism.

**2. Hard disk preflight guard.** In `crates/server/src/workspace.rs`:
- `available_disk_bytes(path) -> Option<u64>` — one `fs2::available_space`
  (statvfs) call.
- `ensure_disk_headroom(path, min_bytes) -> anyhow::Result<()>` — returns `Ok` when
  space is sufficient OR when the query fails (fail-open for cross-platform safety);
  returns a descriptive error when below the threshold.
- `disk_headroom_threshold_bytes() -> u64` — reads
  `CAMERATA_MIN_DISK_HEADROOM_GB` env var; defaults to 10 GiB
  (`MIN_DISK_HEADROOM_BYTES = 10 * 1024 * 1024 * 1024`).

Call sites: top of `ensure_uow_worktree` (refuses to create another worktree when
disk is low) and top of each `CheckRunner::check` (refuses to start a cargo build).
One `statvfs` syscall; no shell-out to `df`.

**3. Terminal-state worktree teardown + startup sweep.**

- **On sign-off teardown** — calls `remove_uow_worktree` in `sign_off_run` (`lib.rs`).
  **Deferred while a run is live (LIFECYCLE-9):** the destructive teardown is withheld until
  `run.done`, so a sign-off cannot yank the worktree out from under a still-running agent. The
  sign-off itself is still recorded; only `remove_uow_worktree` is deferred (with an honest history
  note) until the run reaches a terminal state.
- **Startup sweep (extended):** Pass 1 — Terminal-state sweep: for every UoW in
  `SignedOff` state that has a branch, call `remove_uow_worktree` (reclaims
  worktrees that leaked through crashes between sign-off and the on-sign-off
  teardown). Conservative: only `SignedOff` UoWs (the sole terminal stage as of
  this decision). Pass 2 — `git worktree prune` across all repo clones (unchanged).
  Both passes are best-effort + non-fatal; the preflight guard (Decision 2) is the
  hard backstop.

### Child processes are reaped (cross-cutting, #82)

`tokio::process::Command` leaves its child running when the future waiting on it is dropped (a
timeout, a cancelled request, a closed window) unless `kill_on_drop(true)` is set. Every production
function that builds one sets the flag, hands the command to a helper that does
(`stream_subprocess_with_stdin` in `crates/agent/src/lib.rs`, `run_with_heartbeat` in
`crates/checks/src/subprocess.rs`, `run_version_probe` in `crates/checks/src/version_probe.rs`) or
owns the child through a type whose `Drop` stops it (`PreviewServer`). The spawn reap guard
(`crates/test-env/tests/spawn_reap_guard/`) holds this mechanically: it reads every crate's source
and fails on a production construction (a call, or the constructor passed as a function) that is
neither flagged nor on its reviewed list, on any `Command` it cannot place as tokio's or std's, on
a re-export or public alias of tokio's `Command` at any visibility and on a reviewed entry whose
helper or owner no longer reaps the child. Test code is out of its scope: a crate's own `tests/`
and `benches/` folders, a file whose first lines hold `#![cfg(test)]` and `#[cfg(test)]` items
with the files they declare. Two limits: it counts flags rather than pairing them with commands
(two flags on one command cover a second command in the same function), and it does not see a
qualified-path construction (`<T>::new`). The decision record lists every limit.

The app's own server is a `std::process` child. `ServerGuard` (`crates/ui/src/server_process.rs`)
owns it from the moment it spawns, so a start given up on during the health wait stops it too, and
reaps the exit watchdog once the server is gone. The decision record is
`docs/decisions/2026-06-24_runtime_resource_hygiene.md`.

---

## 3a. The cross-agent integration gate — the third tier (GAP-6)

**Where:** `crates/checks/src/integration/` (engine + extractors + vocabulary),
`crates/rules/principles/integration/` (the opt-in rules), and
`run_multi_repo_integration_gate` in `crates/server/src/dev_implement_run.rs` (the
wiring). **When:** once on the ASSEMBLED tree (all role agents' worktrees combined),
after per-agent execution and before the branch ships. **Power:** deterministic bounce /
architect-escalate; a seam with no extractor is review-tier (human QA), never a faked
green.

Where Layer 1 evaluates one write and Layer 2 evaluates one agent's worktree, this tier
evaluates the seam BETWEEN agents — the API agent exposes `POST /members/export`, the UI
agent calls `POST /members/csv`, and each diff is individually clean. It is the
cross-agent sibling of the per-agent `CheckRunner`.

**Stack-generalized architecture.** Nothing about a particular stack lives in the engine;
the ONLY stack-aware code is the pluggable extractor:

```
per-repo source ──[ Extractor (per-stack) ]──▶ produced/consumed (neutral vocab)
                                                       │
                       assemble across all repos ──────┤
                                                       ▼
                                       [ reconcile engine (100% generic) ]
                                                       │
                        waivers + review-tier split ───┤
                                                       ▼
                                                 GateVerdict
```

- **Neutral vocabulary** (`vocab.rs`): `ArtifactKind` = `Endpoint {method, path}` /
  `Type` / `Event` / `Entity` / `ConfigKey`, carried as `Produced` (what a repo exposes)
  and `Consumed` (what a repo depends on) lists. `normalize_path` collapses every param
  spelling + concrete ids to `{}` so routes reconcile across stacks; `normalize_field`
  makes `member_id` == `memberId`. Literal-segment casing is preserved (a real drift).
- **Generic engine** (`engine.rs`): `AssembledTree::from_repos` concatenates + sorts all
  repos' lists; `reconcile(tree, SeamRule)` emits deterministic `Finding`s. No
  `match language` exists in this layer. A shared compiled Rust type is the case where the
  extractor emits matching records and the engine finds zero drift.
- **Pluggable extractors** (`extractor.rs`): `select_extractors(WorktreeLanguage)` chooses
  them off the SAME detection the Layer-2 linters use. Built: `GenericRouteExtractor`
  (endpoint) and `GenericEventExtractor` (event). Staged: full schema, migration-vs-entity,
  config-key, and AST extractors.
- **Rules** (`INTEGRATION-API-CONTRACT-1`, `INTEGRATION-EVENT-WIRING-1`,
  `INTEGRATION-AUTH-SEAM-1`): opt-in, RELATIONAL, PER-SEAM. The auth-seam rule fires ONLY
  for affordances the UI actually gates; an intentional-public endpoint is waived
  per-endpoint via `camerata:allow INTEGRATION-AUTH-SEAM-1 -- <reason>` (reusing the
  Layer-2 suppression model).
- **Wiring**: `run_multi_repo_integration_gate` runs `camerata_checks::run_gate` FIRST
  (deterministic, authoritative), driven by the project's selected `INTEGRATION-*` rules.
  The old model-backed prose-contract check survives only as an optional advisory when a
  contract + an LLM are present. A `GateVerdict::bounce_targets()` groups failures by
  responsible repo for the bounce-and-revise loop.

See ADRs `2026-06-15_cross_agent_integration_gate` and
`2026-07-05_integration-gate-generic-engine`.

---

## 4. Agent runtime

`crates/agent/` contains two `AgentDriver` implementations that share the same
`camerata_core::AgentDriver` trait and identical governance wiring (gate, jail,
allowed/disallowed tools, read scope). The right driver is selected at spawn time
based on which provider path is configured.

### `ClaudeCliDriver` (subscription path)

`crates/agent/src/lib.rs` drives `claude -p` as a subprocess. Used when the
operator runs via the Claude CLI (local subscription).

Key behavior:

- `ClaudeCliDriver::new(mcp_config_path)` — stores the path to the MCP config
  JSON. The config tells Claude Code where to connect for the governed write tool.
- `with_worktree(path)` — binds the agent to a git worktree: `current_dir` +
  `--add-dir` in the CLI invocation.
- `with_read_dirs(dirs)` — adds extra READ-ONLY directories, each emitted as its
  own `--add-dir` (deduped against the cwd worktree). This is the **multi-repo
  read scope**: a project contains MULTIPLE repos, so an agent bound to one
  worktree gets the OTHER project repo clones added here as read windows. It
  widens READS only; `gated_write` (jailed to `CAMERATA_WORKTREE_ROOT`) stays the
  only write path. See `2026-06-25_all-agents-grounded-in-repo-and-rules.md`.
- `build_args(role, task)`: pure function that constructs the full `claude` argv:
  `-p <task>`, `--strict-mcp-config`, `--mcp-config`, `--allowedTools`,
  `--disallowedTools`, `--dangerously-skip-permissions`, `--output-format json`,
  and one `--add-dir` per worktree + extra read dir.
- `run(role, task)` — spawns the process, streams stdout line-by-line with
  inactivity and total-ceiling timeouts (see §4a), and parses the JSON output via
  `serde_json`. Fields extracted: `session_id`, `result`, `total_cost_usd`,
  `permission_denials`. Returns an `AgentOutcome`.

`GenericCliDriver` (`crates/agent/src/generic.rs`) is a more general CLI variant.

### `ApiAgentDriver` (in-process, provider-agnostic path)

`crates/agent/src/api_driver.rs` is a native in-process driver. It owns the MCP
tool-use loop directly, without spawning a subprocess, and works with any provider
reachable via the Anthropic Messages API or OpenRouter.

Key design points:

- **MCP tool-use loop**: the driver sends the task to the model, handles
  `tool_use` blocks by evaluating each call through the SAME `GovernanceGateway`
  as `ClaudeCliDriver` (the gate seam is shared; neither driver bypasses it), then
  sends the `tool_result` back. The loop runs until the model emits a stop block
  or a configured iteration ceiling is reached.
- **Provider selection**: the driver is initialized with a provider URL + API key.
  An OpenRouter key routes through `https://openrouter.ai/api/v1`; an Anthropic
  key routes directly. The Messages API shape is identical; only the base URL and
  `Authorization` header differ. For the Claude vendor specifically, the transport
  (CLI subprocess vs this in-process driver) is no longer chosen by an env var — the
  `CAMERATA_LLM_BACKEND` env var and its boot-time hydration are gone
  (`docs/design/2026-09-22_per-project-backend.md`). Every project-scoped seam (the
  brownfield scan, the alternative-recommendation pass, the disagreement rescan, and the
  gov-dev driver) resolves the transport from that project's own `Project.backend` field
  (`Cli` | `Api`; a new project starts on `Api`; an absent key reads as `Cli`, except that
  `ProjectStore::load_or_new` opens a client engagement saved before the field existed on `Api`,
  #565) via `resolve_backend_for_project` in
  `crates/server/src/lib.rs`: `Cli` always drives `claude -p` through `ClaudeCliDriver`;
  `Api` with an Anthropic key present (the keychain-saved key, else the `ANTHROPIC_API_KEY` env
  fallback; see "Anthropic key resolution" below) runs Camerata's Claude agents
  over the Anthropic Messages API directly with no Claude CLI installed (issue #110); `Api`
  with no key resolves to `BackendResolution::Blocked` and the AI step does not run (the
  deterministic floor still does). The project-less chat assistant resolves the same way
  but from its own independent global setting, `settings.chat_backend`, never from any
  project's `backend`.
- **Per-model provider coupling**: a model always runs on its own provider's transport.
  When the fleet mixes models from different providers, each model is dispatched through
  the provider it belongs to rather than being forced onto one shared transport.
- **Model registry**: `crates/llm/src/model_registry.rs` combines a static
  list of Claude model entries with live OpenRouter discovery
  (`GET /api/v1/models`). Each entry is tagged with capability flags:
  `free`, `tool_use`, `caching`, `vision`, plus `input_price`/`output_price`
  (per-million-token). The registry is fetched once per session and cached. Every
  model picker is populated from it, so adding a row to `CLAUDE_REGISTRY_MODELS`
  adds it to every picker.

  The Claude catalog (first-party list prices, USD per million tokens, reference
  dated 2026-10-06; `weight` is the relative subscription-quota cost the profile
  cascade uses):

  | id | input | output | cache read | context | max output | weight |
  |---|---|---|---|---|---|---|
  | `claude-fable-5-2` | 8.00 | 40.00 | 0.20 | 1M | 128K | 12 |
  | `claude-fable-5-1` | 10.00 | 50.00 | 0.25 | 1M | 128K | 15 |
  | `claude-fable-5` | 10.00 | 50.00 | 1.00 (0.1x) | 1M | 128K | 15 |
  | `claude-opus-5-5` | 4.00 | 20.00 | 0.20 | 1M | 128K | 8 |
  | `claude-opus-5` | 5.00 | 25.00 | 0.50 (0.1x) | 1M | 128K | 10 |
  | `claude-sonnet-5-5` | 2.00 | 10.00 | 0.20 | 1M | 128K | 3 |
  | `claude-sonnet-5` | 2.00 | 10.00 | 0.20 (0.1x) | 1M | 128K | 3 |
  | `claude-haiku-5-5` | 0.10 / 0.50 | 0.50 / 2.50 | 0.01 / 0.05 (0.1x) | 1M | 128K | 1 |
  | `claude-haiku-4-5-20251001` | 1.00 | 5.00 | 0.10 (0.1x) | 200K | n/a | 1 |

  Haiku 5.5 has a long-prompt tier: the first figure applies to prompts up to
  100K tokens, the second to the whole request once the prompt is above 100K.
  Cache writes are 1.25x input (5 minute) or 2x input (1 hour); the Batch API is
  0.5x input and output. A per-model cache-read price (`cache_read_price`) and the
  Haiku tier (`long_prompt`) are data on the entry; `rates_for(model, prompt_tokens)`
  returns the per-token rates for a request. ASSUMPTION (not confirmed against a bill):
  the prompt size that picks Haiku 5.5's tier is the folded total (input plus cache
  reads plus cache writes), and the higher tier's input rate also drives the cache
  read (0.1x) and cache write (1.25x / 2x) rates. The reference lists the tier on
  input and output only.

  **Cost accounting.** One function, `usage_cost_usd`, prices every call (the response
  parser, the usage ledger's fallback, the spend cap's meter). A refused call is billed:
  the refusal error carries the usage (`ModelRefusal.billed`), a refused batch row keeps
  it (`BatchResults.billed`), and the spend-cap meter counts both. With a cap set, a call
  that reports no dollar figure is priced from its tokens; if that is impossible the cap
  is unenforceable, a note says so, and nothing further is admitted. Dollars feeding a cap
  are converted to micro-dollars rounding up. `is_priced` (the spend-cap gate for an
  unpriced model) needs non-zero input and output prices.

  **Request shape.** All of the 5.x models answer HTTP 400 to `thinking` with
  `budget_tokens`, non-default `temperature` / `top_p` / `top_k`, and assistant
  prefill. They differ on the rest:

  | model | `thinking: disabled` | forced `tool_choice` | effort default |
  |---|---|---|---|
  | Fable 5.2, Fable 5.1, Sonnet 5.5 | rejected (omit it) | rejected | high |
  | Haiku 5.5 | only at effort high or below | accepted | medium (set to `high`) |
  | Opus 5.5 | rejected (omit it) | rejected | medium (set to `high`) |
  | Fable 5 | rejected (omit it) | accepted | high |
  | Opus 5 | only at effort high or below | accepted | high |
  | Sonnet 5 | accepted | accepted | high |
  | Haiku 4.5 and older | accepted | accepted | n/a (nothing is stripped) |

  All of that is data on the registry entry (`shape`), applied by ONE function,
  `conform_messages_body(model, &mut body)`, which every Messages body passes
  through (`Llm::complete_api`, the batch `params`, `count_tokens`, and the agentic
  driver in `api_agent_driver/anthropic_wire.rs`; `count_tokens` drops the `output_config` the
  function adds, since effort cannot change a token count). An effort the caller set
  is kept. An id absent from the catalog gets the stripping but no effort. The first
  time the function removes something a caller sent, it logs one `tracing` warning
  per model and field set.

  **Refusals.** A response with `stop_reason: "refusal"` (HTTP 200, no content) is an
  error (`ModelRefusal`, via `refusal_error`), so the pass lands in FAILED PASSES
  instead of reading as "no findings". Batch items keep their per-item reason, the
  refused call's usage is recorded in the ledger, a refusal mid-way through an agent
  run ends it with an `INCOMPLETE:` outcome that keeps the cost and the assistant
  text so far, and the CLI backend treats a `result` event with
  `stop_reason: "refusal"` the same way (not yet confirmed against a live refusal; see
  the master sequence ledger). Every pass runner returns each failed pass by name;
  the scan rounds and the resolution round both disclose them as one FAILED PASSES row
  per failed pass, with how many passes in the round answered.
- **Prompt caching + geological layering**: every agent prompt is assembled in a
  strict, prefix-cache-optimal order (static at the top, volatile at the bottom) so
  the cacheable prefix stays byte-identical across calls that differ only in the tail.
  `camerata_app_core::LayeredPrompt` (`crates/app-core/src/prompt_layers.rs`) is the
  pure, deterministic assembler with three layers:
    - **Layer 1 (global immutable, top):** the governance kernel + role framing +
      project rules/schemas. Identical across every call for a project/model tier.
    - **Layer 2 (epic/session context, middle):** the grounding block (repo digest +
      rule context) for the current work area. Changes only every few days.
    - **Layer 3 (volatile, bottom):** the specific story, the LATEST toolchain/gate
      error (the LIFECYCLE-5 feedback appended at the very tail), and the turn request.
  `LayeredPrompt::stable_prefix_len` reports the byte length of Layers 1+2 so a
  provider adapter can place a cache breakpoint exactly at that boundary. The prefix
  serializes deterministically (trimmed layers, ordered joins, no timestamps, no
  nondeterministic map iteration); a unit test proves it is byte-identical across two
  builds that differ only in Layer-3 input.
  **Provider-neutral activation:** the prompt builders never mention a vendor. The
  Anthropic body builder (`api_agent_driver.rs::build_anthropic_request_body`) is the
  only place that translates the layering into `cache_control` breakpoints: ephemeral
  blocks on the static system prefix (end of Layer 1) and at the end of the Layer-2
  grounding block inside the first user message (detected via the grounding terminator
  marker `=== END PROJECT GROUNDING ===`, so only the volatile Layer-3 tail is billed at
  full price on each turn). DeepSeek/GLM cache the same stable prefix automatically with
  no config. The single-shot audit path carries the same seam via
  `LlmRequest::with_cache_prefix_len`. OpenRouter response caching is honoured via
  `X-OpenRouter-Cache` (the driver reads `Cache-Status` and `Cache-Clear` response
  headers). All forms of caching are transparent to the caller.
  **Verification:** `LlmResponse::cache_hit_ratio` computes the cached fraction of the
  call's input tokens; the API agent loop logs it per turn, so a prefix that is holding
  drives the ratio toward 1.0 after the first turn and a churning prefix shows up as a
  ratio stuck near 0.
- **Governance kernel (v2)**: the one shared operating protocol every agent prompt
  embeds (`crates/app-core/src/prompt_kernel.rs`: `GOVERNANCE_KERNEL` /
  `GOVERNANCE_KERNEL_READONLY`, specialized per model tier by `kernel_for`). v2 adds a
  mandatory, STACK-NEUTRAL `<Reasoning>` block the writing agent must emit before any
  code (naming this stack's real correctness risks such as memory/ownership, types,
  concurrency, null/None; how it manages state; and the exact signatures/interfaces it
  will change; phrased generically, not Rust-specifically), plus state-machine phase
  framing on the fast (2-phase) and balanced (3-phase, test-first) tier addenda ("you
  are in Phase N of M; you may only output X; any other output is rejected") so literal
  open-weight models stay predictable.
- **Rate limiting**: per-provider rate-limit headers are parsed and respected;
  on a 429 the driver backs off and retries within the per-request fallback policy.
- **Request-level fallback**: if the configured primary model returns an error
  (or is unavailable), the driver tries each model in the band's fallback chain
  in order before surfacing an error to the coordinator.

The same `with_worktree` / `with_read_dirs` read-scope semantics apply; the gate
jail (`CAMERATA_WORKTREE_ROOT`) is enforced identically.

`SessionSpawn` (`crates/agent/src/session.rs`) handles the per-session prep:
`prepare_session(gateway_bin, role, worktree, read_dirs)` writes the MCP config
JSON and the rules file to temp paths; `RULES_FILE_ENV` is the env var name
(`CAMERATA_RULES_FILE`) passed to the gate process. The `worktree` arg sets BOTH
the driver cwd + primary `--add-dir` AND the gateway's `CAMERATA_WORKTREE_ROOT`
write jail; the `read_dirs` slice is the **multi-repo read scope** — the other
project repo clones, each added as a read-only `--add-dir` (it does NOT widen the
write jail). The server computes `read_dirs` from
`AppState::active_repo_dirs()` (the local clones of EVERY repo in the active
project; isolation-safe — active project only). Write-class unit-of-work agents
(`dev_implement_run`, `update_branch_run`, `pr_resolve_run`) keep cwd + jail on
their single worktree and add the OTHER repos read-only; project-level agents
(investigation, intake, story-author, decompose, escalation) use the primary
clone as cwd and add-dir all of them.

---

## 4a. Run liveness and cancellation

### The core principle: progress, not wall-clock

A run (or onboarding scan) is stalled when it produces **no progress** for an idle
window — not when it has run for a total elapsed time. A legitimately long build
step that keeps emitting output is NOT stalled. A process that goes silent IS. Wall-
clock is the wrong discriminator; inactivity is the right one.

This principle is applied at three layers.

### Layer 1 — Bounded subprocess (in `crates/agent/src/`)

Both `ClaudeCliDriver` and `GenericCliDriver` previously called `cmd.output().await`,
which buffers ALL subprocess output until the child exits. A hung agent produces
complete silence: no error, no timeout, no heartbeat — the whole run hangs
indefinitely.

The drivers now **stream stdout line-by-line** via `tokio::io::BufReader::lines()`
with a per-line `tokio::time::timeout(INACTIVITY_WINDOW, ...)`. Each arriving line:
1. Fires an injected `on_activity: Option<HeartbeatFn>` callback (`Option<Arc<dyn
   Fn() + Send + Sync>>`), which resets the inactivity clock at the run layer (§4a
   Layer 2).
2. Resets the per-line deadline.

If no line arrives within `INACTIVITY_WINDOW`, the child is killed and
`AgentError::Stalled { idle_secs, last_line }` is returned — a fail-soft error,
not a panic. A separate **total hard-ceiling** (`TOTAL_TIMEOUT`) kills runaway
processes that keep trickling output without doing meaningful work.

| Env var | Default | Controls |
|---|---|---|
| `CAMERATA_AGENT_INACTIVITY_SECS` | 120 | Per-line inactivity window in the subprocess driver |
| `CAMERATA_AGENT_TOTAL_TIMEOUT_SECS` | 3600 | Hard total ceiling in the subprocess driver |

The `on_activity` callback is `Option<HeartbeatFn>` — existing callers that do not
set it pass `None` and see no behavior change, except that the subprocess is now
bounded where it was formerly unbounded.

**Motivating example — dep-audit provisioning hang.** `ensure_osv_scanner` built a
`reqwest::Client` with no connect timeout and no total timeout. On a slow or blocked
network the download future never resolved, hanging every onboarding scan and every
test that exercised `audit_repos`. The fix: `connect_timeout(5s)` + `timeout(30s)`
on the client; the `go install` fallback is bounded at 60 s; the `osv-scanner`
subprocess itself is bounded at 120 s. The app's 60 s limit for one repository's dependency
scan (`run_dep_audit_bounded`) starts after osv-scanner is provisioned. A fresh install of
osv-scanner ends with one start of the new binary (`ToolEnv::ensure_osv_scanner`, `--version`,
capped at 120 s), once per install and never once per scan: on macOS the first start of a
program just written to disk waits for the system's one-time check of it, and that wait belongs
to provisioning, not to the scan. That start runs before the install marker is written
(`fetch::ensure_artifact_started`), as semgrep's install does. A fresh binary that does not
answer is a provisioning failure, which stops the run and leaves no marker, so a rerun installs
and checks it again (and stops again) instead of running it in the scan.
On timeout, `run_dep_audit_with_tooling`
returns an empty findings list with a `CoverageNote` — fail-soft, not a hang.
(`CAMERATA_DISABLE_DEP_AUDIT` provides a test-isolation escape hatch; never set it
in production.) This is the "bound the externals" principle in concrete form: any
async call that touches a network, subprocess, or filesystem-over-network must carry
an explicit deadline. An unbounded wait is a correctness issue, not a performance
issue.

### Layer 2 — Run-level heartbeat and stall detection (in `crates/server/src/`)

`Run` tracks two fields:
- `last_activity_ms: u128` — epoch-ms timestamp of the last progress event,
  initialized at run creation.
- `last_progress_label: String` — human-readable description of the last event.

`RunStore::push_event` auto-updates both on every gate event. The driver's
`on_activity` callback calls `RunStore::touch_activity` so each streamed output line
also advances the clock.

**Every agent-driving runner wires the heartbeat (LIFECYCLE-7).** `investigation_run`,
`update_branch_run`, `dev_implement_run`, and `pr_resolve_run` all pass
`Arc::new(move || runs.touch_activity(&run_id, None))` onto their driver.
`build_agent_driver` / `build_claude_driver` take an `Option<HeartbeatFn>` and wire it onto
whichever concrete driver they build. The **CLI driver** beats per streamed output line; the
**`ApiAgentDriver`** (OpenRouter / Anthropic-API in-process loop) has no line stream, so it
beats **once per loop turn** via an `on_activity` field fired at the top of each iteration.
Without this, the two longest paths (dev-implement, pr-resolve) false-reported as stalled the
moment they went quiet during a long tool call.

Two pure functions derive stall state:
- `idle_ms(last_activity_ms, now_ms) -> u128`
- `is_stalled(idle_ms, threshold_ms) -> bool`

**Done and parked runs are never stalled.** `get_run` reports `stalled = false` for any `done`
run and for a human-PARKED run (`RunStatus::is_parked()` → `AwaitingReview` /
`AwaitingClarification`) regardless of idle time — those are intentionally idle, not wedged.
`stall_decision` short-circuits the same cases to `Ok`, so the banner and the auto-cancel sweep
agree.

For onboarding scan jobs, `JobMeta.last_activity_ms` is updated by
`det_tool_running` and `det_tool_done`, so scan jobs carry the same liveness
tracking.

### Layer 3 — API contract (liveness layer)

`GET /api/runs/:id` returns a `RunStatusResponse` that includes computed stall
fields alongside the run's normal state:

```json
{
  "id": "run-1",
  "story_id": "CAM-7",
  "status": "executing",
  "events": [...],
  "done": false,
  "mode": "live",
  "last_activity_ms": 1750000000000,
  "last_progress_label": "stage info",
  "idle_ms": 4200,
  "stalled": false,
  "stall_threshold_ms": 120000,
  "stall_policy": "alert",
  "failure_reason": null
}
```

`GET /api/onboard/audit/job/:id` returns `{ job: JobState, idle_ms: Option<u128>,
cancel_requested: bool }` (the `JobStatusEnvelope` shape). The UI polls both
endpoints and renders stall state from the response fields.

### Stall policy: alert vs. cancel

`StallPolicy` (defined in `crates/server/src/`) is keyed off `RunKind`:

| `RunKind` | `StallPolicy` | What happens on stall |
|---|---|---|
| `Watched` (interactive dev run) | `Alert` | The cockpit shows an amber stall banner; the run keeps going. The human decides whether to stop it. |
| `Autonomous` (routine / walk-away) | `Cancel` | The run is auto-stopped into a terminal `Failed { reason }` state. The recorded failure reason IS the operator signal for a walk-away job. |

`stall_decision()` is the pure transition function from stall state + policy to action.
`start_governed_run` takes the `RunKind`: the interactive HTTP start passes `Watched`; the
routine/scheduler-driven walk-away path passes `Autonomous`.

**The auto-cancel actor is a background sweep (LIFECYCLE-6).** `crate::stall_sweep`, spawned
from `serve()` (not `router`, so router-only tests never auto-cancel), periodically snapshots
every ACTIVE run and applies `stall_decision(run, project.stall_threshold_ms(kind), now)`. On
`StallDecision::Cancel` it calls `RunStore::fail_with_reason` with an honest reason (idle
seconds + threshold). `Cancel` is only ever returned for a `Cancel`-policy run, i.e. an
`Autonomous` run — so the sweep **only auto-cancels autonomous runs**. Watched runs that stall
stay running (alert-only); done / parked runs are never touched. Cadence is
`CAMERATA_STALL_SWEEP_SECS` (default 30 s), independent of the threshold itself.

**The key distinction:** for a human-watched run, a stall is unusual but the human
is present to decide. For an autonomous routine, there is no human watching — auto-
cancel with a reason is strictly more useful than hanging indefinitely. See
`docs/decisions/2026-07-05_liveness-and-stall.md`.

### Per-project dual thresholds (`StallThresholds`)

Each `Project` carries `stall_thresholds: StallThresholds { watched_secs, routine_secs }`,
defaulted at project creation (`#[serde(default)]` for back-compat with existing
project JSON):

| Field | Default | Applies to |
|---|---|---|
| `watched_secs` | 120 | `RunKind::Watched` (interactive dev runs) |
| `routine_secs` | 1800 (`DEFAULT_ROUTINE_STALL_SECS`) | `RunKind::Autonomous` (routines) |

The routine default is deliberately **generous (30 min)**: an autonomous run auto-cancels on
stall with no human watching, so it earns a long grace period before the sweep reaps it. The
env override `CAMERATA_RUN_STALL_THRESHOLD_SECS` still applies to the serde defaults (scaled x5
off the watched base) when set.

`project.stall_threshold_ms(autonomous: bool)` selects the right field and converts to
milliseconds. `get_run` and the stall sweep both read the **active project's** value, falling
back to the env/default only when no project is active — so the reported `stalled` flag and the
auto-cancel decision use the same threshold. Per-project isolation: a change to project A's
thresholds never touches project B.

**Why two thresholds?** A human-watched run warrants a shorter patience window —
the operator can act if something is wrong. A walk-away autonomous routine warrants
more room to breathe before concluding it is stuck, and when it does stall it auto-
fails rather than alerting (there is no human to alert to).

`POST /api/projects/:id/stall-thresholds` (`SetStallThresholdsReq { watched_secs: u64,
routine_secs: u64 }`) updates both values. Zero is rejected server-side (a zero
threshold would immediately mark every run stalled).

### Per-project limits (#673)

Every number the console uses as a limit has a default and is a setting (owner rule
2026-11-30). The one registry is `camerata_api_types::limits` (`crates/api-types/src/limits.rs`):

- `LimitKey` names each run limit and `LimitKey::spec()` gives its label, one sentence of help,
  unit, default, bounds and `ReadBy` (the files that read it, or the story that will).
- `SavedLimits` is what a project stores: `Project::limits` in `crates/app-core/src/project.rs`,
  in the projects file beside the other project settings (`#[serde(default)]`, so a project saved
  before limits existed loads with every default). Values are kept as raw JSON so a value that
  cannot be read never stops the project from loading; it is refused when the limits are
  resolved. The Loop guard is not in the map: it is the project's existing `max_iterations`
  (`resolve_for_project` takes it, and the save writes it there), so one value has one place;
  the older `POST /api/projects/:id/max-iterations` and the Loop guard control under Stall
  thresholds are retired. `start_governed_run` reads it through `Limits::loop_guard()`. It
  travels in a project export and an import checks its bounds (see the `projects.json` row);
  the other limits do not travel yet. The per-unit budget is not in the map: it is the existing
  `dev_run_spend_limit_cents`, so there is one source for it, and the limits route is the only
  way to set it (the older `POST /api/projects/:id/dev-run-spend-limit` is retired).
- `Limits` is the checked set a run reads. Its fields are private (a named field per limit) and
  it is built only by `SavedLimits::resolve` / `resolve_for_project` (through
  `Project::limits()`) or `Limits::defaults()`. `Limits::defaults` is a disallowed method in
  `clippy.toml`, `crates/server/clippy.toml` and `crates/llm/clippy.toml`; each call carries an
  `#[allow(clippy::disallowed_methods)]` at a reviewed site where there is no project
  (`DriverControls::without_a_run`, `live_fleet::no_project_limits`,
  `dev_implement_run::no_project_limits`, `project_limits::run_start_limits` with no open
  project, and the Settings view beside a refusal). Code that needs a limit takes a `&Limits` or
  a value only a `&Limits` builds: `AgentLimits` (Agent turns, CLI turns, CLI time) and
  `StageEfforts`.
- The effort settings (Automatic effort, effort per model tier, each inspection stage's effort)
  are saved in the same `SavedLimits`. The stage defaults equal the `scan::*_EFFORT` constants (a
  ui-core test keeps them equal).

**Read at run start, never mid-run.** A run calls `Project::limits()` once, when it starts, and
keeps the value. A setting saved while a run is going applies from the next run start.

- **Agents at once.** Every path that starts a governed run creates it through
  `project_limits::create_run_within_limits`, which counts the runs holding an agent and creates
  the run under the one `RunStore` lock (`RunStore::create_unless`), so two starts at the same
  moment cannot both take the last slot. The paths: the run start route (`start_run`, which also
  checks first so it can answer 409), `start_governed_run` (the orchestrator chat's
  `RealTurnExecutor` and the routines call it directly) and `resume_governed_run` (a resumed run
  takes an agent again; a refused resume leaves the checkpoint unconsumed). A refused start is a
  run recorded as `Failed` with the sentence, which never reaches an agent. The count is by run
  and the help line says so: "Counts runs. A run that starts helper agents counts once. #664 will
  count every agent."
- **Agent turns, CLI turns, CLI time.** The run's `DriverControls` carries `AgentLimits`;
  `DriverControls` has no `Default` and is built only by `DriverControls::for_run(&Limits)` or
  `without_a_run()`. `apply_controls` sets the API loop's turns from it; `build_claude_driver`
  and the orchestrator factory's CLI lead call `ClaudeCliDriver::with_agent_limits`, which passes
  the CLI turns as `--max-turns` and the CLI time as the subprocess's hard ceiling (in place of
  `agent_total_timeout`). The brownfield dev run reads its limits first, before any branch,
  session or agent is made; the greenfield tiered run reads them in
  `live_fleet::greenfield_run_controls`. Every child driver shares the run's controls. A child
  the gateway binary builds with no injected factory (not the server path) keeps the CLI's own
  defaults.
- **Per-unit budget.** The dev run and the greenfield run read it through
  `Limits::per_unit_budget_dollars()` into the run's one spend meter.
- **Inspection stage effort.** Both inspection starts (`start_audit_job` and the synchronous
  `onboard_audit`) read the project's stage efforts with `inspection_stage_efforts` and run the
  inspection inside `ai_audit::with_run_stage_efforts` (a tokio task-local around the job's
  task). `ai_audit::run_stage_effort` reads it for every stage request (`stage_effort`,
  `with_stage_effort`, `fix_effort`, the rule fit judge) and every cap sized from the effort
  (`scan_max_tokens`, `alternatives_max_tokens`, `fix_max_tokens`, `calibration_max_tokens`, the
  group review caps and `regen_call_max_tokens_at`). The stage telemetry records each call's
  effort when the call returns, inside the run, so the report's Model stages names the effort it
  was sent at. Outside a run (the pre-flight estimate, `camerata inspect`, a recheck of a saved
  run) each stage uses its default: a recheck never reads the project's current efforts. What a
  run records is the count of calls per sent effort in each stage's usage (`StageUsage::efforts`),
  not the setting, and the one stage a recheck asks again (the clone check) has no effort setting,
  so there is nothing to reuse (the PO ruling on rechecks). The Scan passes effort row says it
  goes with that stage when #526 removes it. The pre-flight estimate does not price effort today, so a
  saved effort leaves the estimate unchanged.

**Fail closed.** An unknown key, a value that is not a whole number or one outside its bounds is
refused with a `LimitError` whose sentence names the setting and says where to fix it. The run
start answers 409 with it, a governed run started any other way fails with it, a dev run fails
with it before anything is made, an inspection is refused with it before anything is read or
sent and `GET /api/projects/:id/limits` returns the defaults with `refused` set to it. Nothing
falls back to a default silently.

**Agents at once** counts every run that holds an agent (`Planned`, `Executing`, `Gating`); a run
waiting on the owner does not count. The **Agent turns** limit replaced
`api_agent_driver::MAX_ITERATIONS` (the default keeps its 40); **CLI time**'s default is
`DEFAULT_AGENT_TOTAL_TIMEOUT_SECS` (60 minutes; an agent crate test keeps them equal).

Routes: `GET /api/projects/:id/limits` (`LimitsView`: every row with its default, help, bounds,
value and `takes_effect` for a limit nothing reads yet; the effort rows, each tier's `options`
and `tier_effort_takes_effect`; and `refused`) and `POST /api/projects/:id/limits`
(`SaveLimitsReq`, the whole set; 400 with `{ error, setting }` for a value out of its bounds, and
nothing is saved). A tier offers the effort levels its model accepts: every level when the
newest catalog model of the family accepts an effort setting
(`camerata_llm::model_registry::accepts_effort`), none when it does not, in which case its entry
is dropped from the save. A known level a tier does not offer is refused by the save.

**The guard.** `crates/api-types/src/limits/guard_tests.rs`:

- fails if a constant or static is declared anywhere in the workspace for a registered limit (its
  own name such as `AGENTS_AT_ONCE`, `DEFAULT_` / `MAX_` forms or a name it replaced such as
  `MAX_ITERATIONS`);
- checks every `ReadBy::Code` file really reads its limit (names `LimitKey::X`, its id or its
  accessor);
- inventories every limit-like constant (a name with MAX, LIMIT, CAP, TIMEOUT, TURNS, ROUNDS,
  DEPTH, BUDGET, SLOTS, PARALLEL or CONCURREN) in the console's run code: the agent, gateway,
  fleet and app-core crates and the server's run-path files. Each must be on the inventory
  (`limits/inventory.rs`) as registered, as known debt with its story or as not a console limit
  with the reason, and every inventory entry must still be in its file. Known debt today: the
  delegation depth (`DEFAULT_MAX_DEPTH` and the API child's `max_depth: 1`, #664). The Loop
  guard's default (`default_max_iterations`) is registered as the Loop guard limit.

Limits not read by any code yet (saved and shown with "Takes effect when #N lands." under the row,
so their stories read them): compiling agents (#664), review rounds (#659), messages per agent and
open questions (#666), CLI daily tokens (#663), escalation steps (#661), engagement budget (#659),
container timeout (#658), work in progress and usage line (#664). Automatic effort and the effort
per model tier are read by the coordinator (#661). Context per role is #710 and the review table
is #711.

### Cancellation

Two endpoints cancel a run or scan job, both idempotent, both returning `204 No Content`:

- `POST /api/runs/:id/cancel` — cancels a dev run; the run transitions to terminal
  `Cancelled` state and the streamed child process is killed.
- `POST /api/onboard/audit/job/:id/cancel` — cancels an onboarding scan; the scan
  aborts between detection passes.

`RunStatus` has two terminal variants beyond `Done`:
- `Failed { reason: String }` — the run ended because of an error, including an
  auto-cancel from `StallPolicy::Cancel`. The `failure_reason` field in the API
  response carries the reason string (e.g. `"Stall timeout exceeded"`).
- `Cancelled` — the run was explicitly stopped by the operator (via the Stop button
  or a direct `POST /cancel`).

The distinction matters: **Failed** (with a reason) signals an unintended stop —
for an autonomous routine, the reason is the actionable diagnostic. **Cancelled**
signals an intentional, operator-initiated stop.

**Cancel really stops (LIFECYCLE-1).** Every run spawn (the two `live_fleet` spawns,
`spawn_brownfield_dev_run` (fresh + resume), `update_branch`, `pr_resolve`, and
investigation) registers a `tokio` abort handle in `RunStore`. `POST /cancel` sets an
atomic flag AND aborts the driving task; the aborted future drops the agent driver, whose
`claude` child is `kill_on_drop(true)`, so a Stop reaches a run blocked inside a live
subprocess. Each runner also checks `is_cancelled` between major steps and **immediately
before every git mutation** (before commit, before push, and before the merge / merge
commit in `update_branch`). On cancel the runner stops BEFORE any git write: no commit, no
push (a mid-merge cancel aborts the merge so no half-merged tree lingers). Finally,
`RunStore::set_status` carries a **terminal guard** (it refuses to mutate a run that is
already `done` or `Cancelled` / `Failed`), so a late executor can no longer resurrect a
cancelled run and advance it to `AwaitingQa`.

**Single-flight per story (LIFECYCLE-9).** A story may have at most one active (non-`done`)
run at a time — two concurrent runs would resolve the SAME per-UoW worktree and edit each
other's files. `RunStore::active_run_for_story` returns the first non-`done` run on a story;
`start_run` rejects a second start with **409** (naming the active run), BEFORE the development
gate. The paused-then-resumed path is not blocked (a resume marks the paused run `done` before
the resume run supersedes it). See `docs/decisions/2026-07-05_lifecycle-loop-and-concurrency.md`.

### Provenance stamping: completion-driven and success-gated

When a governed run finishes, a per-run watcher (`stamp_provenance_when_done`, spawned by
`spawn_provenance_watcher` for BOTH fresh `start_governed_run` and resumed
`resume_governed_run`, LIFECYCLE-4) freezes the run's gate accounting onto the story's UoW.

- **Completion-driven, not polled (LIFECYCLE-3).** The watcher awaits
  `RunStore::wait_until_done`, which resolves the instant a terminal setter fires the run's
  `tokio::sync::Notify` completion signal (the `Notify` retains a permit, so a run that
  finishes before the watcher awaits is not missed). A live run of any duration is stamped
  the moment it finishes; the old `MAX_POLLS = 600` (~5 min) poll cliff is gone. A 6 h
  `safety_timeout` is a backstop against a wedged run, never the normal path.
- **Advances only on success (LIFECYCLE-2).** The watcher branches on the terminal STATUS:

  | Terminal status | Gate provenance frozen | Stage `Development → AwaitingQa` | QA evidence attached |
  |---|---|---|---|
  | `AwaitingQa` (success) | yes | yes | yes |
  | `Failed { reason }` | yes (honest record of what the gate saw) | no | no |
  | `Cancelled` | no | no | no |

  Runner failure paths now call `fail_with_reason` (a genuine `Failed` terminal) rather than
  the old `AwaitingQa + done`, so the sign-off gate can trust that AwaitingQa + attached
  evidence means the gate actually saw completed work. The enforcement-catch ledger capture
  runs in every terminal case (it records the gate decisions the run produced, independent of
  whether the work advanced).

See `docs/decisions/2026-07-05_lifecycle-provenance.md` for the full rationale.

### Reusability

The detection and bounding machinery is run-level and generic — it does not vary
by the kind of work inside the run. Dev runs, onboarding scans, and the future
routine layer all use the same `idle_ms` / `is_stalled` / `stall_decision` path;
only the response policy (`alert` vs. `cancel`) and the threshold value differ by
context.

### UI surface (summary)

Three helpers in `crates/ui/src/cockpit.rs` (all pure, all unit-tested) drive the
cockpit rendering:

- `format_idle(idle_ms: u128) -> String` — human-readable idle duration (e.g. "2m 3s").
- `run_is_cancellable(status: &str, done: bool) -> bool` — `true` for any non-
  done, non-failed, non-cancelled run: the Stop button is always available, not
  gated on stall.
- `run_stall_banner_visible(stalled: bool, done: bool) -> bool` — `true` only when
  `stalled && !done` (the banner never appears on a completed run even if the
  snapshot carries `stalled=true` from a shutdown race window).

See `docs/decisions/2026-06-23_run_stall_detection.md`,
`docs/decisions/2026-06-23_stall_policy_cancel_dual_thresholds.md`,
`docs/decisions/2026-06-23_stall_ui_warn_stop_thresholds.md`, and
`docs/decisions/2026-06-23_dep_audit_provisioning_hang_fix.md` for the full
implementation decisions.

---

## 4b. Human-review escalation + resume engine

A governed development run can PAUSE for human review and later RESUME from where it stopped, instead
of failing. The mechanism is rule-agnostic and spans the gateway, the agent, and the server.

**The disposition is a rule property.** A `[[option]]` in the corpus may carry an inline
`escalation = { condition, severity }` (`crates/rules/src/lib.rs`: `EscalationSpec`,
`EscalationSeverity::{SoftFlag, HardPause}`). It is OPTION-scoped: `Rule::selected_escalation(chosen)`
resolves the ACTIVE spec from the project's selected option, so choosing a non-escalating option does
not escalate. This replaced the old hardcoded option-id string matching.

**Two trigger mechanisms, both severity-aware:**

- **Agent-driven (primary, rule-agnostic).** The implementer is grounded with its selected options'
  conditions (an `## ESCALATION CONDITIONS` block in `implement_prompt`) and granted the READ-CLASS
  `raise_escalation` gateway tool (`crates/gateway/src/main.rs`; opt-in via
  `ClaudeCliDriver::with_escalation`). When its work meets a condition it calls the tool, which records
  to `<session_dir>/escalation-requests.jsonl`. After the agent returns, the run reads the sink and
  resolves severity AUTHORITATIVELY from the corpus (the agent cannot downgrade a hard-pause; an
  unknown rule id fails safe to hard-pause).
- **Deterministic backstop (per-rule, optional).** For a mechanically detectable condition a detector
  may run post-task. Only `AGENTIC-NO-TEST-TAMPER-1` has one today (`crates/server/src/test_tamper.rs`:
  `detect_test_tampering` + `test_tamper_escalation`, which reads the rule's own spec — field-driven).

**Pause = checkpoint + escalation.** On a HARD-PAUSE, `execute_dev_implement_run`
(`crates/server/src/dev_implement_run.rs`) persists a `Checkpoint` (`crates/server/src/checkpoint.rs`:
worktree / branch / base_commit / iteration / model), raises a UoW-scoped review escalation
(`crates/server/src/escalation.rs`: `Escalation` carries `subject_kind: {Routine, Uow}` +
`checkpoint_id`), links the two, and parks the run at `RunStatus::AwaitingReview`. The worktree is left
intact. A SOFT-FLAG logs a run event and continues.

**Resume = re-spawn from the checkpoint.** Resolving the review (`answer_escalation`) branches on the
human's action: Approve/Amend call `resume_governed_run`, which re-spawns the implement run from the
checkpoint's worktree with the human's translated directive injected into grounding (so the agent
continues, not restarts), marking the checkpoint resumed once-only; Reject reverts the worktree and
stops. Both fresh-start and resume go through one shared `spawn_brownfield_dev_run` helper, so they
cannot drift.

**Reject reverts COMMITTED snapshots too (LIFECYCLE-12).** The bounce loop makes a `camerata:
snapshot` COMMIT per iteration, so discarding only uncommitted changes would leave the agent's work on
the branch (pushable). `revert_worktree(worktree_dir, base_commit)` therefore runs
`git reset --hard <checkpoint.base_commit>` FIRST — dropping every snapshot commit added since the
branch point — THEN `git clean -fd`. Without a stored `base_commit` (older checkpoints) it falls back
to the uncommitted-only revert (`git checkout -- . && git clean -fd`). The checkpoint always stores
`base_commit`, so the Reject path always gets the full reset. See
`docs/decisions/2026-07-05_lifecycle-loop-and-concurrency.md`.

**UI.** The paused run surfaces in the Governed Development NEEDS YOU queue as a `UowReviewPanel`
(Approve / Amend / Reject + a clarifying chat); a toast fires on the pause. See
`docs/ESCALATION_RESUME_DESIGN.md` and `docs/RULE_AUTHORING.md`.

---

## 5. Rule corpus

`crates/rules/src/lib.rs` is the rule corpus loader and subset selector.

### TOML loading

`load_corpus(corpus_dir)` walks the directory recursively (all `.toml` files,
sorted for deterministic order), parsing each into a `Rule`. The corpus lives at
`crates/rules/principles/` by default (resolved from `CARGO_MANIFEST_DIR` so it
is self-contained); override with the `CAMERATA_CORPUS_PATH` env var.

Each corpus file has fields: `id`, `version`, `title`, `enforcement`, `domain`,
`qualifies` (optional summary), `[decision]` (question + why + optional default), and
`[[option]]` blocks. Unknown fields are silently ignored (no
`deny_unknown_fields`) so future corpus fields don't break the loader.

**Decision rules present options neutrally (issue #81).** The corpus was audited and rebalanced to
be **project-independent**: context-dependent architecture / approach rules no longer ship an
adopted `[decision].default` or biased prose. Each option states its own legitimate fit so the
architect chooses on the merits for their project rather than inheriting Camerata's own choice.
(The Rust rules were likewise made portable rather than Camerata-specific; `RUST-DOMAIN-6` got a
surgical split that neutralizes its error-org axis while keeping the type-erasure floor.) Rules with
a genuine always-correct answer keep their default; only the genuinely context-dependent ones were
neutralized.

### Rule version, content hash, and the lock

Every rule declares `version` (integer >= 1, required by a build gate) and may declare
`last_reviewed` (`YYYY-MM-DD`, not in the future). `Rule::content_hash()`
(`crates/rules/src/lock.rs`) is `sha256:<hex>` over a canonical serialization of the whole rule,
excluding `version` and `last_reviewed`: canonical JSON with sorted keys, hand-written string
escaping and omit-when-empty fields, behind a `camerata-rule-hash/v1` tag, so it is stable across
builds and dependency upgrades (a Python-oracle golden test pins the bytes).
`crates/rules/CORPUS_LOCK.toml` records `(version, hash)` per rule; the lock gate
(`check_lock`, run as a rules-crate test) fails a rule whose content changed with no `version`
bump, and any stale, missing or orphaned lock entry. `camerata corpus lock` is the only writer
and refuses a rule changed without a bump. Field semantics: `docs/RULES_REFERENCE.md` 3.20 to
3.23.

The same hash is the baseline for **applied-rule drift** in `camerata-server`:
`RuleSelection.applied_hash` (+ `applied_version`) is written by `accept_rule_drift`, and
`GET /api/updates/check` / `GET /api/projects/:id/rule-drift` compare it to the corpus. A stored
hash without the `sha256:` prefix is a legacy baseline and is reported as `changed: null` +
`legacy_baseline: true` rather than as a false change.

### Corpus freshness (operator-only)

`CORPUS_FRESHNESS.toml` holds a per-domain `[confirmed]` watermark (advanced only by
`camerata corpus confirm` after a reviewed sweep), `warn_after_days` (default 90) and
`warn_lead_days` (default 14), each with per-domain overrides. `CorpusFreshness::report` yields
three disjoint groups: OVERDUE (past the window), DUE SOON (inside the lead, with days remaining)
and NEVER CONFIRMED. Surfaces, all non-fatal: `camerata corpus check` (the three groups), one
`warn!` line at server startup, the `corpus_freshness` object in `/api/updates/check` (`null`
when unknown), and a line in the cockpit's update banner (loud for overdue/due soon, a quiet
count-only note for never-confirmed). It never blocks a scan or export, and a gate
(`no_corpus_freshness_text_reaches_any_client_artifact` in `camerata-server`) asserts no
freshness text reaches any client artifact. A rule's effective review date is the later of its
own `last_reviewed` and its domain's watermark (`effective_review_date`).

### Two opt-in/tier schema flags (`opt_in_only`, `layer3_only`)

`RuleToml` and the public `Rule` (`crates/rules/src/lib.rs`) carry two rule-level
booleans, both `#[serde(default)]` → `false`, so every existing corpus TOML loads
unchanged. They are threaded through `load_one` (the `RuleToml → Rule` conversion)
and each has an accessor:

- **`opt_in_only`** (`Rule::is_opt_in_only()`) — a grounded rule that must NEVER be
  auto-recommended / pre-checked during onboarding, even when it is grounded/verified
  and stack-relevant. It still appears in the proposal list so the architect can
  deliberately opt in; it is just never pre-ticked. Consumed in `propose_corpus_rules`
  (`crates/server/src/onboard.rs`), which ANDs `!r.is_opt_in_only()` into the
  auto-recommend computation:
  `is_auto_recommended: (is_suggested || r.domain == "agentic") && r.is_auto_recommended() && !r.is_opt_in_only()`.
- **`layer3_only`** (`Rule::is_layer3_only()`) — a CI-tier rule that must never run at
  layer-2 or at scan time (too heavy / not locally runnable). Consumed by the
  scan-time preview (`scan_tools.rs`, which excludes `layer3_only` rules from the
  preview pass) and the check runners.

### The two CI/CD security rules

The corpus ships two CI/CD-domain security rules in `crates/rules/principles/ci-cd/`
that exist ONLY to GENERATE CI stories (a DevOps engineer wires the tool) — they are
NOT agent directives. Both: `enforcement = mechanical`, `domain = "ci-cd"`,
`opt_in_only = true`, `verification = grounded`, rule-level `default = false`, and NO
`[decision].default` (selecting forces a conscious tier choice — the amber "must
choose" state):

- **`CICD-SEMGREP-SECURITY-SCAN-1`** — "Run the Semgrep security suite (CI + scan
  preview)". `layer3_only = false` (Semgrep CE is single-file, light enough to run at
  scan preview + layer-2 + CI). Options: `semgrep-community-edition` (free LGPL-2.1
  OSS CLI, runs on any repo incl. private, ~3,000 community rules, SARIF) |
  `semgrep-appsec-platform-pro` (paid cross-file taint analysis, ~20,000 Pro rules,
  managed platform). `linter = "semgrep"`.
- **`CICD-CODEQL-SECURITY-SCAN-1`** — "Run the CodeQL security suite in CI (layer-4
  only)". `layer3_only = true` (whole-program DB build is too heavy for scan/in-loop).
  Options: `codeql-public-free` (free ONLY on public/OSS repos; private requires
  GitHub Advanced Security, paid per active committer; CI / layer-4 ONLY) |
  `codeql-ghas-paid` (GHAS for private repos, per-committer). `linter = "codeql"`.

See `docs/decisions/2026-06-22_ci_security_rules_partA.md` and
`docs/decisions/2026-06-22_ci_security_rules_and_scan_time_preview.md`.

### EnforcementKind

```rust
pub enum EnforcementKind {
    Prose,         // human-readable rationale only; no generated artifact
    Structured,    // a binary design contract reviewable by a human, but not lint-able
    Mechanical,    // maps to an existing, named linter rule
    Architectural, // deterministically checkable, but needs a bespoke AST/static check
}
```

This drives the emit partitioning in `crates/server/src/arm.rs`: prose rules go
into `AGENTS.md`; structured / mechanical / architectural rules go into
`CONVENTIONS.md`. The four-variant model is the precise reference in §5a — read
that for the conformance-test distinctions.

### RuleSet and selection

`RuleSet` holds rules in load order with two indexes: `by_id: HashMap<String, usize>`
and `by_domain: HashMap<String, Vec<usize>>`. The `select(rule_set, filter)`
function is pure; `Filter` variants include `ByIds`, `ByDomain`, `ByDomains`,
`ByEnforcement`, `Or`, `And`, and `All`.

`select_for_domains(rule_set, domains)` always includes rules with `domain = "*"`
(universal rules) regardless of what domains are requested.

### Selection scope, adoption, and the single-repo sentinel

A corpus rule's `scope` field classifies its selection into one of three buckets via `bucket_of` (`crates/ui-core/src/rules.rs`): `"cross-repo"` maps to `CrossRepo`, `"process"` maps to `Process` (both project-level: applied project-wide, read by gates from the project store, never emitted into repo files), and every other scope maps to `Selections` (repo-local: emitted into each chosen repo, scoped by the selection's `repos`). Two pure transforms drive selection edits, both shared by every persist path so they cannot diverge: `apply_chosen_option` updates a rule's option in place and adopts a not-yet-selected project-level rule into its bucket (via `project_level_insert`, scoped to `project.repos` so it survives the repos-empty GC; repo-local rules are never auto-adopted), and `apply_repo_scope` adds or removes a single repo on a repo-local rule from the detail modal's "Applies to repos" picker (removing the last repo drops the selection). The UI-internal single-repo sentinel (`SINGLE_REPO_SELECTION_KEY = "\u{0}__single_repo__"`) is a HashMap key only; it is translated out at the UI save boundary by `resolve_selection_repos` and, defensively, on the server by `normalize_repos`, so a NUL-byte repo never reaches a persisted `repos` list or `git clone`.

### Role building from corpus

`role_from_corpus(corpus_path, role_name, domains, rule_ids)` loads the corpus
and selects: universal rules (`domain = "*"`) + domain-matched rules + any
explicit id overrides. Sub-domain variants like `"rust:dioxus"`/`"rust:seaorm"`
resolve to the primary component's glob (`domain_to_glob` → `"**/*.rs"`). The
resulting `rule_subset` is sorted alphabetically by id for deterministic
ordering; `allowed_paths` is derived from the domain list. For a live multi-domain
role (e.g. `Backend` over `["rust", "rust:seaorm", "rust:dioxus", "sql",
"agentic"]`) the subset is the union of universal + those domains' rules — dozens
of rule ids. The exact count tracks corpus size and is not asserted in code;
treat the selection RULE, not a fixed number, as the durable claim.

### Deterministic gate rules vs. LLM-semantic rules

The 13 rules in `RULE_REGISTRY` (`crates/gateway/src/lib.rs`) have executable
layer-1 enforcement. All other corpus rule ids are carried in the subset,
delivered to the agent as context, but have no `apply_rule` arm and no
`CheckRunner` mapping today. They are honest no-ops: the gate is permissive about
rules it has not implemented, and adding enforcement is purely additive.

---

## 5a. Rule type model: two axes

This section is the precise reference for the rule type system. The in-app assistant is grounded on it;
`chat.rs` includes both this file and `USER_GUIDE.md` at compile time via `include_str!`. The user-facing
overview is in `USER_GUIDE.md §13`.

### Axis A — the corpus `enforcement` field (what KIND of conformance check the rule needs)

`EnforcementKind` in `crates/rules/src/lib.rs` has four variants. The `enforcement` field in each corpus
TOML file maps to one of them:

| Value | `EnforcementKind` variant | Conformance test | Plain-English meaning | Render target |
|---|---|---|---|---|
| `prose` | `Prose` | Human judgment / matter of degree | A principle or idiom where reasonable engineers weigh conformance (e.g. "interfaces are small and cohesive," "optimization by default"). | `AGENTS.md` |
| `structured` | `Structured` | Human, binary, but not machine-automatable | A concrete design contract with a clear conform/violate answer (e.g. "repositories return domain types," "API version lives in the URL prefix," "cursor not offset pagination"). Objectively reviewable; not lint-able. | `CONVENTIONS.md` |
| `mechanical` | `Mechanical` | An **existing linter** decides it | Maps to a real, named linter rule in a per-language tool (clippy, ruff/bandit, eslint, ts-eslint, golangci-lint, rubocop, checkstyle/spotbugs, roslyn). Every mechanical rule in the current corpus cites a concrete linter rule; rules with no off-the-shelf match are reclassified to `architectural` or `structured`. | `CONVENTIONS.md` + CI / check-runner |
| `architectural` | `Architectural` | Machine-decidable but needs a **bespoke AST check** | Deterministic in principle, but no off-the-shelf linter expresses it (e.g. `handler_no_direct_db` — "handlers never touch the DB"). Camerata ships or builds a custom checker; falls back to an agent directive while the checker is being written. See `docs/decisions/2026-06-19_ast_architectural_rule_tier.md`. | `CONVENTIONS.md` + custom CI check |

**The unifying insight:** the four modalities are one spectrum of *how objectively conformance can be determined*. That single property decides both where the rule is written and how it is enforced.

| Modality | Conformance test | Written to | Enforced by |
|---|---|---|---|
| prose | human judgment / degree | `AGENTS.md` | PR review (human) |
| structured | human, binary contract | `CONVENTIONS.md` | PR review (human) |
| mechanical | existing linter | `CONVENTIONS.md` + CI | layer-2 check runner + CI |
| architectural | bespoke AST check | `CONVENTIONS.md` + CI | custom check |

**Prose vs. structured — the exact line** (the most common source of confusion; the chatbot must get this right):
- **Prose** = a human has to *judge* it. Conformance is a matter of degree; no single fact settles it. Emitted to `AGENTS.md` as spirit/principles the agent reads.
- **Structured** = a human can *verify* it against a clear binary contract. Any engineer can look at the code and give a definite yes/no — the contract just cannot be expressed as a lint rule. Emitted to `CONVENTIONS.md` as citable conventions.

Both carry identical TOML shape (`[decision]` + `[[option]]` blocks). The difference is the judgment required, not the file format.

**Custom (architect-authored) rules are an exception to Axis A.** A `CustomRule` (`crates/server/src/project.rs`) carries only `name`, `body`, and `domain` — there is no `enforcement` field and no `[decision]`/`[[option]]` shape; it emits as a `### CUSTOM-{name}` directive block. So a custom rule is, in practice, only ever **prose** or **structured** (an advisory directive that is followed and human-reviewed). It can never be `mechanical` or `architectural` by authorship alone, because those modalities require an existing linter mapping or a bespoke AST checker that does not exist for a user-invented rule. Promoting a custom rule into a deterministic tier is a development task (write the linter mapping or the custom checker), not a property the author can set.

**Current corpus counts** (counts drift as rules are added; describe kinds, not hard numbers, when citing):
prose ~84, structured ~190, mechanical ~57, architectural ~9.

**Render-target routing source of truth:** `crates/server/src/arm.rs` (the module-doc routing note around lines 8–9 and the partition in `arm_files_for_repo`, `enforcement == "prose"` vs `!= "prose"`, around lines 136–160) — `prose` → `AGENTS.md`; `structured | mechanical | architectural` → `CONVENTIONS.md`. This is also confirmed in `crates/server/src/onboard.rs` at the `ProposedRule.enforcement` comment (around lines 102–103): "prose -> AGENTS.md, the rest -> CONVENTIONS.md, matching camerata-ai's emit partitioning."

### Axis B — where/when rules are actually enforced (the enforcement points)

Axis B is a deployment fact, not a corpus field. The same rule can be enforced at multiple points.

1. **MCP gate (layer-1) — pre-execution, deny-before-write.** A hardwired set of rule-ids in
   `crates/gateway/src/lib.rs` (`RULE_REGISTRY`). Membership criterion: decidable from one file's
   path or content with a regex, no build needed. The current gate rules are eleven entries — the
   full list is in §2. The **deterministic security floor** is the seven `SEC-*`/`ARCH-*` content
   and path rules (`SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-RAW-SQL-CONCAT-1`,
   `ARCH-NO-SECRETS-IN-URL-1`, `SEC-NO-PRIVATE-KEY-1`, `SEC-NO-VENDOR-TOKEN-1`,
   `SEC-NO-SECRET-FILE-1`, `SEC-NO-DISABLED-TLS-1`), each with a `TestScopePolicy` (Waive or
   Downgrade — see §2). The path-escape, GOV-1, and `SEC-NO-CAMERATA-CONFIG-1` rules are
   write-time structural guards, not the floor proper.

   **The gate is a deployment point, not a rule type.** Most gate rule-ids are NOT in the corpus
   at all — they are gate-internal primitives. Only `ARCH-NO-SECRETS-IN-URL-1` is also a corpus
   rule (tagged `structured`). The gate enforces a rule by its id string; a corpus rule with the
   same id gets layer-1 enforcement automatically. Adding a gate arm is one `check_*` fn + one
   `RuleEntry` in `RULE_REGISTRY`; it propagates everywhere via `enforced_gate_rules()`.

   The verified runtime default subset is `["GOV-1"]` unless configured. `evaluate_call` is
   fail-closed: unknown session → deny; unknown rule id → permissive no-op (not a false deny).

2. **Layer-2 post-task check runner — deterministic, on the agent's output.** `CheckRunner` trait
   (`crates/core/src/lib.rs`), run by the `Coordinator` after the agent finishes. If a rule is
   violated, ONE bounce-and-revise pass runs. The runner is now polyglot:
   `crates/checks/src/multilang.rs` implements `JsCheckRunner`, `PythonCheckRunner`,
   `GoCheckRunner`, `RubyCheckRunner`, `JavaCheckRunner`, `CSharpCheckRunner`, and the existing
   `RustCheckRunner` (`crates/checks/src/lib.rs`). The
   `runner_for_worktree(worktree)` function detects every **supported** language present in the
   worktree — Rust, JS/TS, Python, Go, Ruby, Java, C# (recursively, via `detect_languages`) —
   constructs a
   `PolyglotCheckRunner` that runs one sub-runner per detected `(language, dir)` project, unions
   their violations, and is **fail-closed**: if any sub-runner cannot run (missing toolchain, no
   lint/test script, install
   failure), the composite returns `Err` — it never reports clean for a half-verified tree. Each
   runner uses the REPO's own pinned toolchain, so layer-2 == the repo's CI toolchain.
   Unknown worktrees degrade to `NoopChecks` with a logged warning; this is the one explicit
   exception, not the fail-closed path (there is no toolchain to be missing for an unrecognised tree).
   **Coverage:** all SEVEN languages the corpus ships rules for now have a layer-2 runner. The new
   three pin and run, respectively: `RubyCheckRunner` (manifest `Gemfile`) → `bundle install` +
   `bundle exec rubocop` + `bundle exec rspec`/`rake test`, pinned by `Gemfile.lock`;
   `JavaCheckRunner` (manifest `pom.xml` for Maven, `build.gradle`/`build.gradle.kts` for Gradle) →
   `./mvnw -q verify` / `./gradlew check`, preferring the repo's wrapper for pinning and falling
   back to global `mvn`/`gradle`; `CSharpCheckRunner` (manifest `*.csproj`/`*.sln`) →
   `dotnet format --verify-no-changes` + `dotnet build` + `dotnet test`, SDK pinned by `global.json`.
   Each maps a failure to a coarse `LAYER2-<LANG>-CHECKS-1` rule and fails closed when its toolchain
   is missing or no check is defined. See
   `docs/decisions/2026-06-22_layer2_ruby_java_csharp_runners.md`.

   Layer-2 is **fast and in-loop** (runs against the agent's draft, before commit). Layer-4 is the
   authoritative backstop. This is intentional redundancy: client-side validation (layer-2) catches
   violations immediately so the agent can self-correct; server-side validation (layer-4) catches
   anything that bypassed the agent, including human commits and other tools. Neither substitutes
   for the other.

3. **Layer-4 CI — the target repo's own pipeline.** Language-agnostic. Onboarding grounds each
   mechanical rule to the repo's real linter and files a GitHub issue to wire it into CI. The CI
   config itself is not generated — Camerata files the story; the dev layer does the wiring work.
   Layer-4 persists even if Camerata is removed from the project.

4. **Agent directive — in-context.** prose + structured rules are injected into the agent's context
   at spawn. The agent follows them. Drift is low with concise directives but not zero; PR review is
   the human backstop.

5. **Human review — the backstop for prose and structured, and the only path to `verified`.**
   See the verification ladder below.

### Layer-coverage matrix

This table is the canonical summary of which enforcement tier covers which rule kind at
which point. It is the conceptual backbone of the entire enforcement model.

| Rule tier | Layer 1 gate | Layer 2 in-loop checks | Layer 4 CI | Scan |
|---|---|---|---|---|
| **Deterministic floor** (the 7 SEC/ARCH content+path rules) | YES — regex/path arms, each with `TestScopePolicy` (Waive/Downgrade) | No — `ManifestCheckRunner` does not re-run these | No dedicated job emitted | YES — deterministic preview (floor `audit_content`) + AI review |
| **Mechanical** (maps to an off-the-shelf linter) | Some content rules only | YES — built-in language runners + manifest `in_loop` checks | YES — generated from the SSOT manifest (`all_ci_commands`) | YES — deterministic preview when the linter is provisioned + AI review |
| **Architectural** (deterministic, needs a bespoke checker, no off-the-shelf linter) | No (needs AST) | No by default; YES once a custom checker is registered as an `in_loop` entry in `.camerata/checks.toml` | YES once the team builds the checker (manifest-generated via `all_ci_commands`) | AI review only — excluded from deterministic preview (see §6) |
| **Prose / structured** (advisory or binary-human-reviewable) | No | No | No | AI review |

Key corollaries:
- The floor NEVER runs at Layer 2 or Layer 4 (it lives in the gate and the scan, not the
  runner). A floor rule in a role's subset is enforced at write time; the SSOT manifest
  is separate.
- `layer2_commands ⊆ all_ci_commands` is a structural guarantee (shared functions in
  `workflow_gen.rs`), not a convention.
- `opt_in_only` rules (CodeQL, Semgrep) appear in the scan-proposal list but are
  NEVER auto-recommended or pre-checked regardless of verification status (see §5).

### The verification ladder

Every rule carries a `verification` field:

| Value | Meaning | Grounded? | Auto-recommended at onboarding? |
|---|---|---|---|
| `draft` | AI-generated rule; no supporting citation was found, and nobody has reviewed it. The absent-field default. | No | **No** - unreviewed AI output carries unreduced AI risk, so it wants an explicit opt-in. |
| `policy` | A deliberate project or team decision that cites NO external authority. Any source it does cite is internal (a Camerata doc citing Camerata), not a published standard or a real linter rule. | No | **Yes** |
| `grounded` | At least one citation from a trusted source (language docs, style guides, real linter rule ids). Linter-id existence is validated by `crates/linter-registry/`. | Yes | Yes |
| `verified` | A human has checked the cited findings and approved the rule. **No agent may set this, by design.** A deliberate trust boundary: the machine can ground a claim, only a human certifies it. | Yes | Yes |
| `needs_recheck` | A rule that WAS `verified`, but the cited source or linter has since drifted (e.g. a version bump moved the rule id). Still backed by a citation and usable. | Yes | **No** - the human confirmation is known-stale and wants re-confirming. |

`Verification` in `crates/rules/src/lib.rs` has these **five** variants. Two
properties are deliberately separate and are the thing to get right:

- **`is_grounded()` / `is_shippable()`** answer a PROVENANCE question: does this
  rule cite an external authority? True for `grounded`, `verified` and
  `needs_recheck`; false for `draft` and `policy`.
- **`is_auto_recommended()`** answers an ARMING question: is this rule pre-checked
  in the onboarding proposal? True for `grounded`, `verified` and **`policy`**;
  false for `draft` and `needs_recheck`.

**`policy` used to disarm a rule, and that was a defect (fixed 2026-10-09,
finding A8).** `policy` is a statement about where a rule came from and says
nothing about whether the rule is correct or checkable, so using it as an arming
switch conflated the two axes and silently disarmed 17 shipped rules - among them
every `PROC-*` governance rule the product is explicitly about. A build gate now
holds the line: `rules_disarmed_by_verification` must be empty against the real
corpus (`req_h1_no_corpus_rule_is_disarmed_by_its_verification_value`), so a rule
that could never arm for ANY stack is a build failure rather than a silent note.
`draft` and `needs_recheck` still disarm, by design, for the reasons in the table.

Current state (honest): the mechanical rules in the corpus are grounded (each maps to a real linter rule). Zero are `verified` yet — that is a human-only step the maintainer has not yet completed. Grounded is the shippable baseline. Verified is the gold standard for citing a rule in a compliance context. The app surfaces these as read-only badges; the maintainer-side verifier tool is the only write path to `verified`.

### Chatbot grounding confirmation

`crates/ui/src/chat.rs` includes both documentation files at compile time:

```rust
const TECHNICAL_DOC: &str = include_str!("../../../docs/TECHNICAL.md");
const USER_GUIDE: &str    = include_str!("../../../docs/USER_GUIDE.md");
```

Both are baked into the unified system prompt assembled for every chat turn (layer-1 of the prompt, static and cache-eligible). A doc change recompiles `camerata-ui` but does not require any other wiring change. The chatbot's canonical probe — "what is the difference between a prose and a structured rule?" — is answerable from this section: prose requires human judgment (matter of degree); structured requires human verification against a binary contract. Both live outside CI; the difference is judgment, not format.

---

## 4c. Routines and the auto-fire scheduler

A **routine** (`Routine`, `crates/server/src/routine.rs`) is a scheduled governed run: `name`,
`schedule` (a human-readable string), `intent` (the user's words), `prompt` (the AI-authored operational
prompt actually executed), `scope` (permission cap), `model`, `enabled`, `provisioned`, `project_id`
(owning project, or `None` = global), a `RoutineStatus` badge (`Idle` / `Running` / `BlockedNeedsReview`
/ `Done` / `Failed`), a `last_run` summary, `last_fired`, and a bounded `runs` history (FIFO cap 20).
Persisted to `routines.json` via `RoutineStore` (`Arc<Mutex<Vec<Routine>>>`), rehydrated on load with
the id counter advanced past the highest `rt-N`.

**Schedule parsing** (`crates/server/src/schedule.rs`). The stored string parses into `enum Schedule`:
`Daily { h, m }`, `Weekly { days, h, m }`, `Monthly { day, h, m }` (day clamps to the month's last day),
`Once { date, h, m }`, or `Manual` (the literal `manual`, or anything malformed, a safe default that
never auto-fires). Three pure, clock-free functions drive scheduling: `next_fire`, `most_recent_slot`,
and `is_due(schedule, now, last_fired)` (due when a slot at or before `now` is strictly newer than
`last_fired`, giving one-fire-per-slot with single-missed-slot catch-up). All are heavily unit-tested.

**The scheduler** (`crates/server/src/auto_fire.rs`). `spawn_routine_scheduler` starts one background
tokio task from `serve()` after `AppState` is built; it ticks every `CAMERATA_ROUTINE_TICK_SECS` (default
60, min 1). Each tick iterates ALL routines across ALL projects, skips any that is not
`provisioned && enabled`, and for each `is_due` routine calls `run_now_scheduled`, stamps `last_fired`
(one fire per slot), and, if the run is blocked, calls `escalation::raise_if_blocked` to raise a deduped
human-review escalation (at most one open per routine) linked to the run-history entry. The scheduler
lives in-process, so routines fire only while the app is running.

**`enabled` vs `provisioned`.** `provisioned` = the routine physically exists / is registered on THIS
backend (locally-created = true; imported = false, so a Start cannot silently no-op). `enabled` = the
scheduler is armed to auto-fire it. Provisioning never auto-enables: `POST /api/routines/:id/provision`
(`provision_routine`) idempotently sets `provisioned = true`; the architect still presses Start
(`POST /api/routines/:id/enable`).

**Prompt authoring** (`draft_routine_prompt`, `POST /api/routines/draft-prompt`). The lead-engineer AI
authors the operational `prompt` from `intent` + `scope` + `model`; on model failure it falls back to a
deterministic `scaffold_prompt`, so the raw intent is never executed (`authored_by` records `claude` vs
`scaffold`). Two built-in templates (`bug-triage`, `security-scan`) seed the create form.

**Endpoints** (`crates/server/src/lib.rs`): `GET /api/routines` (active project only, each wrapped with a
computed `next_fire` / `due_soon`), `POST /api/routines`, `PUT /api/routines/:id`,
`DELETE /api/routines/:id`, `GET /api/routines/templates`,
`POST /api/routines/templates/:id/instantiate`, `POST /api/routines/draft-prompt`,
`POST /api/routines/:id/enable`, `POST /api/routines/:id/provision`, `POST /api/routines/:id/run`,
`GET /api/routines/:id/runs`. There are no `/api/projects/:id/routines` routes; a routine associates to
a project purely via `project_id` and travels in that project's export (imported routines arrive
un-provisioned + stopped).

**Current execution caveat (honest state).** A fire runs `crate::run::run_event_script()`, which
exercises the real governance gate against a fixed set of representative planted calls
(`enforced_gate_rules` + `evaluate_call`) to demonstrate deny/allow. The verdicts are genuine and
token-free, but the routine's authored `prompt`, `scope`, and `model` are NOT yet used at fire time to
drive a live multi-agent build, so a fire always yields the same representative summary and lands
`BlockedNeedsReview`. A live path exists elsewhere (`CAMERATA_LIVE_BUILD`) but is not wired into the
routine fire path. The scheduling, authoring, dashboard, and escalation surfaces are shipped; live prompt
execution is the remaining piece.

---

## 5b. Soft context layers (product brief, operating principles, project memory)

Beyond the rules (the HARD constraints), three SOFT per-project context layers feed agent grounding
and travel with the project export (`crates/server/src/project.rs`, #112). All three compose into the
single `project_grounding` assembly point (`crates/server/src/lib.rs`), size-budgeted, ABOVE the rule
digest so the agent reads the why before the what.

- **Product brief** (`Project.product_brief: String`) → `## Product context`.
- **Operating principles** (`Project.operating_principles: Vec<OperatingPrinciple{id,text,enabled}>`,
  seeded with `default_operating_principles()`) → `## How to work here`, ENABLED entries only.
- **Project memory** (`Project.memory: Vec<MemoryEntry{kind,text,source,status}>`) →
  `## What we have learned on this project`, APPROVED entries only, capped to the 15 most recent.
  Curation: agents PROPOSE via the `propose_memory` gateway tool (mirrors `raise_escalation`);
  `execute_dev_implement_run` reads `<session_dir>/memory-proposals.jsonl` after each pass and appends
  each as a `Proposed` entry tagged `agent:<story>`; the human approves / archives / deletes (or adds
  their own) via `POST /api/projects/:id/memory[/:eid]` and the `MemoryEditor` settings UI.

All three are `#[serde(default)]` fields on `Project`, so they ride the existing export/import
(`ProjectExportDoc` flatten + the `ProjectImport` upsert) with no migration. See
`docs/PROJECT_CONTEXT_LAYERS.md`.

### Design Canvas data model and endpoints

A **design** reuses the `UnitOfWork` type (`crates/server/src/uow.rs`) with two design-specific fields. `is_design_root: bool` (serde default `false`) is stamped `true` by `create_blank_design` only when `draft_parent_id.is_none()`; it is the authoritative design marker because the `draft-<token>` story_id prefix is shared with ordinary AI-authored drafts. `design_status: Option<String>` holds the design's own lifecycle (`draft` | `published` | `archived`, per the `DESIGN_STATUSES` const), defaulting to `Some("draft")` at create time and distinct from the development-run lifecycle. Store methods (`crates/server/src/uow/tree_ops.rs`): `list_design_roots_for_project`, `get_design_root`, `set_design_status` (root-guarded), and `remove_design_subtree`. Endpoints: `GET /api/projects/:id/designs` returns `{ designs: [ { id, title, node_type, status, node_count, updated } ] }` newest-first; `POST /api/designs/:id/status` (400 unknown status, 404 non-root); `DELETE /api/designs/:id` (whole tree, 404 non-root). Child proposal and materialization run against the project's `HierarchySchema`; resolution has a single owner, `AppState::effective_hierarchy_schema()`, which calls `HierarchySchema::resolve_effective` (`crates/app-core/src/project.rs`) to map an empty schema to `default_hierarchy_schema()`, backing the design-author handler, the materialize validator, `GET /api/projects/:id/hierarchy`, and import seeding, so proposal, validation, and the UI never disagree.

---

## 6. Onboarding scan pipeline

The brownfield onboarding pipeline lives in two files in `crates/server/src/`:

**Already-onboarded guard.** `detect_repo` checks the open project's persisted state and returns
`RepoDetect::Found { repo, path, onboarded_in }` when the target is a repo the project has already
onboarded; the handler refuses to start a fresh onboarding session for it (onboarding is one-time per
repo — rule changes go through the Rules view, not a re-scan).

### File source — local-first (never GitHub)

Onboarding reads code from the repo's **local working tree on disk**, never from GitHub.
`read_local_repo_files(dir)` (`onboard.rs`) walks the directory and returns the same
`ExtractedRepo { files, reference_files, truncated, reference_truncated, excluded_noise }` shape
the whole pipeline consumes (`files` is the audited list; `reference_files` is the separate
reference-text tier described below).
(The old GitHub-tarball reader was removed.) The HTTP handlers resolve each repo's local
dir with `resolve_local_sources(state, repos)` → `workspace::resolve_repo_dir` (per-repo path
override, else `<workspace_root>/<owner>/<repo>`); a repo with no local clone surfaces a
"browse to the repo's folder" note instead of being scanned. `scan_repos` and `audit_repos` take the
resolved `(spec, dir)` sources and need **no GitHub token** — the token is only used later for
arm-push and PR.

### Gitignore-aware file walking

`read_local_repo_files` is a dispatcher. When the target directory is a git repo (`.git` is present),
it delegates to `read_local_repo_files_gitignore`, which uses **`ignore::WalkBuilder`** from the
`ignore` crate (the same gitignore engine ripgrep uses). The walker is configured with
`hidden(false)` so dotfiles like `.env`, `.camerata/`, and `.env.local` are still visited — without
this, the crate's default behavior would silently skip them. The walker respects, in priority order:
`.gitignore` at the repo root, nested `.gitignore` files in subdirectories, `.git/info/exclude`, and
the user's global gitignore (`core.excludesFile`). The existing noise denylist (`is_noise_path`) is
applied on top as belt-and-suspenders for repos whose build artefacts are not yet gitignored.

When the target directory is NOT a git repo (`.git` absent), `read_local_repo_files` falls back to
the original `read_local_repo_files_noise_denylist` — an iterative DFS that prunes `.git`,
`node_modules`, `target`, build/cache/generated dirs, lockfiles, and minified/codegen files. This
preserves the original behavior for non-git directories and avoids breaking callers that pass a
temporary scratch directory during tests.

**The critical semantic — gitignored vs. committed files:**

A **gitignored** file is **skipped** — the developer explicitly opted it out via `.gitignore` and the
walker honours that. A **committed** (tracked) file that is NOT listed in `.gitignore` is **still
scanned and flagged** even if it has a sensitive name like `.env`. This is the correct behavior: a
committed `.env` containing real credentials IS a leak — it is in the repo, version-controlled, and
visible to anyone with read access. The walker honours the gitignore file, not the git index, so the
rule is purely "is this file gitignored?" not "is it staged?" or "is its filename dangerous?" This is
NOT a name-based `.env` exception; it is pure gitignore respect.

Example: if `.env` appears in `.gitignore` the file is skipped, and no finding is generated. If `.env`
is tracked (absent from `.gitignore`), it is walked, and any hardcoded credential inside fires
`SEC-NO-HARDCODED-SECRETS-1` as normal.

Implementation note: `is_governance_or_corpus_artifact`, `is_self_referential_snippet`,
`corpus_texts_from_ruleset`, and `suppress_self_referential` are also new public functions in
`crates/server/src/onboard.rs`; the gitignore walker is `read_local_repo_files_gitignore`. The
`ignore = "0.4"` crate is a workspace dependency; `crates/server/Cargo.toml` depends on it.

**`bin/` is source, not noise.** `NOISE_DIRS` (this scan feed) and `PRUNED_DIRS`
(`multilang.rs`, the Layer-2 and `detect_languages` feed, shared with `arch_check_runner`) used to
prune any directory named `bin`. That hid Rust `src/bin/*.rs` targets and Node or shell scripts, and
it meant the secrets floor never read a credential committed in a `bin/` deploy script. Now only
.NET build output is pruned: a `Debug` or `Release` folder anywhere below a `bin`
segment (`bin/Debug`, `bin/x64/Debug`; `DOTNET_BUILD_CONFIGS`; `files::is_noise_path` and `multilang::is_pruned_dir`). An explicit
`CAMERATA_SCAN_EXCLUDE_DIRS=bin` still prunes every `bin/`.

### The reference-text tier

Some rules reason from the ABSENCE of a reference (`ARCH-DEAD-CODE-1`: nothing imports this file, and
its name appears in no live file), so they must see the files that mention source files without being
source: HTML, single-file components (`.vue`, `.svelte`, `.astro`), Markdown/MDX, stylesheets,
template languages and build-runner files (`Makefile`, `Procfile`, `Justfile`), and GENERATED code
(`.gen.*`, `.generated.*`, `generated/`, `__generated__/`: pruned from the audited list, but often the
only importer of hand-written files). `files.rs` admits them (`is_reference_text`, `REFERENCE_TEXT_EXTS`) under the same noise, size and UTF-8 rules into
`ExtractedRepo.reference_files`, a list kept SEPARATE from `files` on purpose:

- the AI digest (`ai_audit::build_digest`) and the secrets floor (`audit_files`) keep reading
  `files` alone, so no model cost, prompt space or floor input changes (tested at the reader and
  end to end);
- `onboard::architectural::architectural_input` hands the architectural tier `files ++
  reference_files`, and only when an armed rule needs it (`RULES_NEEDING_REFERENCE_TEXT`); otherwise
  it borrows `files` without copying;
- the list has its own cap (`HARD_CAP_REFERENCE_FILES`); hitting it sets `reference_truncated`.

A scan that stopped at `HARD_CAP_FILES` (`truncated`) or at the reference cap cannot prove absence,
so `architectural::withhold_on_incomplete_scan` removes `ARCH-DEAD-CODE-1` (and
`UI-REACT-HOOKS-LINT-1`, whose "no configuration enables the rules" is false if the configuration
is among the dropped files; `RULES_NEEDING_COMPLETE_SCAN`) from both the armed set
handed to `audit_architectural` and the set the ledger credits as a detector run. With no detector
channel for that repo the rule falls to the existing config-gated disclosure instead of reading as
"verified clean".

### `onboard.rs` — deterministic scan

`audit_files(files, rules)` is the deterministic floor. It runs the gate's own
rule arms (via `camerata_gateway::lookup_arm`) over every file in the repo, so
"what the gate would deny on a new write" and "what's already wrong in your repo"
are the same check. The content rules are pure functions over file content;
path-based write-time rules (`GOV-1`, `SEC-NO-PATH-ESCAPE-1`) are not applicable
to existing content and are excluded. The full audit rules in `AUDIT_RULES` are
the seven floor rules: `SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-RAW-SQL-CONCAT-1`,
`ARCH-NO-SECRETS-IN-URL-1`, `SEC-NO-PRIVATE-KEY-1`, `SEC-NO-VENDOR-TOKEN-1`,
`SEC-NO-SECRET-FILE-1`, `SEC-NO-DISABLED-TLS-1`.

Line numbers are resolved via `content_match_lines(rule_id, content)` which
returns 1-based line numbers of all regex matches (scanning the whole file at
once so multi-line constructs are caught).

**Line-scope test detection.** Classification is **per-finding-by-line**, not
per-file. For Rust files `test_scope_line_ranges(path, content)` (in
`crates/gateway/src/lib.rs`) scans for `#[cfg(test)]`, `#[test]`, and
`#[tokio::test]` attributes and returns the brace-delimited line ranges they
cover. A production secret on line 12 in a file that also contains a
`#[cfg(test)]` block stays Critical; a finding whose line number falls inside a
test scope gets `in_test=true` and is downgraded to `low` severity (Downgrade
policy) or dropped entirely (Waive policy) — per `test_scope_policy(rule_id)` in
`crates/gateway/src/lib.rs`. The test-scope primitives are in `camerata-gateway`
(the single source of truth); `onboard.rs` imports them via
`camerata_gateway::*`.

**`in_test` and `needs_review` flags on `Finding`.** Both are `#[serde(default)]`
(back-compat). `in_test=true` is set when the finding's line is inside test scope;
the UI renders a distinct "Test" badge (yellow) for these. `needs_review=true` is
set by the calibration pass for low-confidence findings; the UI renders "Needs
review" (orange). Old serialized findings deserialize with both flags as `false`.

**Coverage notes.** `run_scan_tools` returns `(Vec<Finding>, Vec<CoverageNote>)`.
Tool-missing and unrouted notes become `CoverageNote { tool, message }` entries on
`ScanReport.coverage_notes` — a separate UI section, NOT findings rows. This
separates scan-coverage information from actual violations.

`Finding` and `ProposedRule` are the output shapes. Both the deterministic and AI
audit tiers emit the same shapes so the cockpit table renders them uniformly.

### AI detection (`crates/ai-detect`, #370 and #723)

The detection itself is its own leaf crate, `camerata-ai-detect` (`crates/ai-detect`). It takes
one file's path and text and returns the AI evidence in it (`ai_signals`) and says which files
are dependency files it parses (`is_dependency_file`). It depends only on `serde`, `serde_json`
and `toml`: no file system, network, clock, async runtime or other camerata crate. It is separate
from the server for one reason: mutation testing. A mutant of code inside `camerata-server`
rebuilds the whole server test binary (minutes per mutant, about 17 hours for this code), while a
mutant of this crate rebuilds this crate alone (seconds), so the detection gets a full mutation run
(docs/MUTATION_TESTING.md). The server calls it from `detect_frameworks` and
`detect_stack_with_ai_manifests` in `onboard/propose.rs` and re-exports `AiSignal` and
`AiSignalKind` from `onboard`, so the JSON shape and every caller are unchanged. The table-driven
and edge tests live in the crate (`crates/ai-detect/src/tests/`); the server keeps the tests
through `detect_stack`, the file reader and the audit (`ai_detect_tests.rs`,
`ai_signal_tests.rs`, `ai_reader_tests.rs` and `tests/ai_manifest_audit_e2e.rs`).

Stack detection sets one framework label, `AI app`, when a repo builds on a model API.
`FRAMEWORK_DOMAINS` maps it to the `ai-app` domain, so the existing path
(`detect_stack`, `domains_for_stack`, `propose_corpus_rules`) arms the whole family and a
repo with no signal never sees it. Detection is deterministic: no model, network or clock.
Three kinds of signal arm it. `detect_stack` also returns the signals themselves in
`RepoStack::ai_signals`, one `AiSignal` (file, library, kind) per file, library and kind, sorted
by kind (dependency, dev dependency, import, provider host), then file. The kind says which row of
the table below found it; `library` is the library name, the import specifier without its version
(`npm:openai`, `jsr:@openai/openai`, `esm.sh/openai`) or the host as the code writes it
(`api.openai.com`, `my-resource.openai.azure.com`). The field is left out of the JSON when empty,
so a stack without AI use serializes as before.

| Signal | Where it is read | What counts |
|---|---|---|
| An AI library in a dependency file | `package.json` (all four dependency sections), `requirements*.txt`, `pyproject.toml` (`[project]`, optional dependencies, dependency groups, Poetry, uv), `Pipfile`, `go.mod`, `Cargo.toml`, `pom.xml`, `build.gradle`, `build.gradle.kts`, `build.sbt`, `.csproj`, `.fsproj`, `.vbproj`, `Directory.Packages.props`, `Gemfile` | The package name equals a library in the reviewed lists (model SDKs, agent frameworks, vector stores, Hugging Face, the MCP SDKs), or sits under a stated prefix such as `@langchain/` or `langchain-`. The file is parsed first, so a package called `openai-notes`, a keyword, a comment or a `[[source]] name` never counts. A library found only in dev dependencies arms the family, and one found in a single sub-folder of a monorepo arms the whole repo (owner defaults, 2026-11-27). |
| A Deno import of a model SDK | Source files, `deno.json`, `deno.jsonc`, import maps | An `npm:`, `jsr:`, `esm.sh`, Skypack, unpkg, jsDelivr or `deno.land/x` specifier naming a library in the same list. A `jsr:` name counts when it is in `JSR_PACKAGES` (official JSR names that differ from npm, such as `@openai/openai`) or is a scoped name from the npm list (`@anthropic-ai/sdk`, `@langchain/core`). This is the signal for Supabase edge functions, which have no `package.json` entry. |
| A call to a model provider host | String literals in `.ts`, `.tsx`, `.js`, `.jsx`, `.mjs`, `.cjs`, `.mts`, `.cts`, `.py`, `.rb`, `.php`, `.go`, `.rs`, `.java`, `.kt`, `.cs`, `.swift`, `.dart`, `.c`, `.cpp`, `.h` | A literal holds a host from `PROVIDER_HOSTS` (OpenAI, Anthropic, Google, Mistral, Cohere, Groq, Together, Perplexity, DeepSeek, xAI, Fireworks, Cerebras, DeepInfra, AI21, Voyage, Jina, Replicate, OpenRouter, Hugging Face inference, Azure OpenAI, Vertex AI, Bedrock). Each row of the table names the provider's API documentation as its source. Comments, Python triple-quoted blocks and documentation files never count. |

Which kind of dependency a signal is: `devDependencies`, Pipfile `[dev-packages]`, Python
dependency groups, `[tool.uv] dev-dependencies`, Poetry's `dev-dependencies` and `group.*`
tables and Cargo `[dev-dependencies]` are dev dependencies; every other section, including npm
peer and optional dependencies, Python optional dependencies (extras) and Cargo build
dependencies, is a dependency. Every other ecosystem reports dependencies only.

Detection does not judge what a file is for. A provider host in a test file and an AI library in
a fixture's `package.json` both arm the family: #370 does not exempt tests, and a false arm costs a
few rules that find nothing. A lockfile alone (`package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`,
`poetry.lock`, `Cargo.lock`, `go.sum`, `Gemfile.lock`) never arms it: only the file the repo
writes its choices in counts.

Where each dependency file comes from in a real inspection: the file reader admits `package.json`,
`requirements*.txt`, `pyproject.toml`, `Cargo.toml`, `pom.xml`, `build.gradle`,
`build.gradle.kts`, `deno.json` and import maps, which are inspected files. The others are of a
type the inspection does not read (`Pipfile`, `go.mod`, `Gemfile`, `build.sbt`, `deno.jsonc`,
`Directory.Packages.props`, `.csproj`, `.fsproj` and `.vbproj`; `is_admissible_text` in
`onboard/files.rs` declines them, and `Pipfile`, `Gemfile`, `.props` and the three .NET project
types are in `NOT_INSPECTED_TYPES`). The walk names each of those that AI detection parses
(`propose::is_ai_dependency_file`, derived from the parser table in `camerata-ai-detect`) in
`ExtractedRepo::ai_detection_only`: paths only, never a noise path, a file excluded by agreement
or one over `MAX_FILE_BYTES`. Stack detection opens them (`files::read_for_ai_detection`, in the
blocking task of `scan_repos` and `audit_repos` and in the grounding digest; never through a link)
and hands them to AI detection alone (`detect_stack_with_ai_manifests`): they can add `AI app`
and its signals, never a language or another framework. They are not inspected, billed, counted,
searched for secrets or sent to a model. They stay listed under Coverage as before. `camerata
count` and the pre-start check never open them, so a repo with no AI library reads, bills and
detects exactly what it did before (owner principle and #370 option 2, 2026-12-04).
`ai_reader_tests.rs` runs the inspection setup's scan over a temp repo with each of these files,
and `tests/ai_manifest_audit_e2e.rs` runs the real audit over a repo with an AI `Gemfile` (and
one with an AI `go.mod`): the requests sent to the model and the billed lines are those of the same
repo without the file, and Coverage is that of the same repo whose file names no AI library (the
file is listed by name as not inspected either way, as before #370).
Nothing from them reaches a model prompt in the audit: its calibration line about the repo's
shape uses `detect_stack` over the files the audit holds, so it names the frameworks of the
inspected files only (the report's stack does show `AI app`). The project grounding the in-project agents receive (`grounding::render_repo_digest`)
reads the repo from disk and does name `AI app` from an unread file.

Not detected, and to be named in the AI coverage statement (#725): a model reached through a proxy
host this table does not list, a library imported in source with no dependency-file entry, a
library named only in a Gradle version catalog (`gradle/libs.versions.toml`, which is not read; the
build file names an alias, not a coordinate) and a host that appears only in a shell script,
notebook, YAML or `.env` file.

**On screen.** The inspection setup's detected stack list (`DetectedStacks` in
`crates/ui/src/cockpit/scan/detected_stacks.rs`) shows `AI app` as a chip instead of in the plain
framework text, and under it the line "Found in:" with up to three signals and "and N more"
(`camerata_ui_core::scan::ai_app`): "package.json (openai)", "package.json (openai, dev
dependency)", "npm:openai in supabase/functions/chat/index.ts" or "calls api.openai.com in
src/ai.ts". A repo with no signal shows neither. The corpus's `ai-app` group holds its rules (the
first landed with #371).

`DOMAINS_AWAITING_FIRST_RULE` in `propose.rs` lists the domains that have a `DOMAIN_WITNESSES`
row but no corpus folder yet, because their first rule has not landed. A listed domain is exempt
from the "no witness names a missing domain" gate; a test fails when its folder appears, which is
the reminder to delete the exemption. It is empty now: `ai-app` left it with #371.

### Blockchain client, Anchor program and the general rules line (#855, #856 story 1)

Stack detection (`onboard/propose.rs`) adds two labels with no rules of their own. `CHAIN_CLIENT_LIBRARIES`
is the one table of chain client libraries: each row pairs the dependency file names it is read
from with the package and the name shown. `ethers`, `viem`, `web3`, `wagmi`, `@solana/web3.js`,
`@solana/kit` and `@coral-xyz/anchor` count in `package.json` (a quoted key followed by a colon,
so a package named only like one does not count), `web3` in a requirements file or
`pyproject.toml` (a whole word, shown as `web3.py`) and `go-ethereum` in `go.mod`. A match adds
the framework `Blockchain client` and the library to `RepoStack::chain_libraries`, from the
admitted files and from the dependency files opened for detection only (`go.mod` is one). A
`Cargo.toml` naming `anchor-lang` adds `Anchor program`. The labels live in
`camerata_ui_core::scan::chain_stack`, whose `framework_display` gives the stack row its
"Blockchain client (ethers)" form. No chain domain, rules or secret search exist yet.

`general_rules_only_lines(stack)` derives the general rules line from the stack to domain map
(`LANGUAGE_DOMAINS`, `FRAMEWORK_DOMAINS`), never from a list of stack names. A detected language or
framework has rules of its own when its row names a domain outside the defaults
(`DEFAULT_LANGUAGE_DOMAINS`), the API surface, the always on domains and the cross framework
domains (`ui`, `fullstack`) that also has rules: a domain in `DOMAINS_AWAITING_FIRST_RULE` (empty
now) does not count, so such a stack gets the line until its first rule lands. Shared groups such as `sql`, `iac` and `ci-cd` count; otherwise it gets "<Name>: read under the general rules only; no
rules written for <Name> yet.". Build markers (`Go modules`, `.NET`) are not stacks and get no
line. A label with no row at all gets the line too, and `GENERAL_RULES_ONLY_WORDING`, next to the
detection, holds the wording overrides: "Blockchain client (<libraries>): read under the
general rules only; no blockchain rules yet." and "Anchor program: read under the general Rust
rules only; smart contract checks are outside this inspection.". A repo whose every stack has a
group gets no line. The lines reach `camerata count` (`general_rules_only`, text `rules:` lines),
the preflight wire (`RepoSizeWire::general_rules_only`) and the desktop's pre-start check
(`OverLimitBlock::general_rules_only`, under "Read under the general rules only"), and Coverage
(`report_export::coverage_gaps::general_rules_only`, the PDF card and the Not checked sheet).

Coverage's "Rules applied" line per repo (`coverage_gaps::rules_applied`, filled at both export
sites because it needs the corpus) names the corpus domains of the rules that ran on the repo,
through `category_display_label`. A repo where none ran says "Rules applied: none ran on this
repository."; an export without the rule library says the line is not stated rather than guess.
It is a statement, not a gap: `CoverageGapsJson::is_empty` ignores it, the PDF prints it as
plain lines under "Checked against:" above the "Coverage, not reviewed this scan" card (which it
never opens), and the workbook writes it as a row of Rules checked (Area "Rules applied", the repo,
the areas), never on Not checked, so a clean run keeps "Everything in scope was checked.". A run
with no rule rows says "No rules were recorded as checked for this inspection." above its Rules
applied rows, and Start here's Rows count for the sheet includes both. The three new
`CoverageGapsJson` fields are skipped when empty, so an export with nothing to state keeps its
shape. `SkippedFileList::finish` moves every `UnrecognizedType` row after every other repo's rows,
so one repo's images never push another repo's skipped files out of the PDF's capped list. A
tracked name that is not UTF-8 and of no recognized type is named under the name-not-text
reason, never silent.

### `ai_audit.rs` — LLM architectural audit

`audit_repo(llm, repo, files, selected, model, calibration_model, mode, ...)` is
the AI audit pass. It finds genuine architectural/security violations that are not
line-level lint — layering violations, N+1 patterns, missing auth on write paths,
god objects, etc.

> **Stable vs. drifting findings.** The deterministic floor (`onboard.rs`,
> `audit_files`) is repeatable: same code → same finding, same rule-id, same line —
> and those ids are canonical (they're the gate's own arms). The AI audit, by
> contrast, **invents the rule-id per finding** (e.g. `AI-HANDLER-DIRECT-DB-ACCESS`)
> and re-runs the model each scan, so the rule-ids, severities, and exact finding set
> **drift run-to-run**. Treat AI findings as advisory ("the model flagged this
> pattern") and rely on exact rule-ids only for the deterministic floor. UI/prose
> should label AI findings as advisory and not present their ids as fixed rules.

**Chunking:** files are packed into contiguous chunks at most `CHUNK_DIGEST_CHARS`
(350,000 raw chars) each via `chunk_files`. Each chunk is audited in its own model
call so the whole repo is covered regardless of size. A file larger than the
budget becomes its own chunk.

**Digest format:** each chunk is rendered via `build_digest`, which numbers every
line as `NNNN| line` so the model can cite accurate line numbers and wraps each file
in `<<<UNTRUSTED <token> "<path>">>>` and `<<<END UNTRUSTED <token>>>` lines
(`prompt_frame::frame_untrusted`). The token is 128 bits from the operating system's
random source, drawn once per run and named in that run's system prompt, so a file
cannot print a line that passes for the end of its own frame or the start of another
file. The repo map and the quoted evidence sent to calibration and fix generation are
framed the same way. The detail-regeneration pass, the candidate-site digests of the
candidate prefilter and the clone-advisory judge frame their client excerpts under the run's
token and carry the same clause. A token is drawn through `FrameNonce::generate_avoiding`, which
draws again (at most 8 times) if the token happens to occur in any text it will frame.

**Cost of the per-run token.** The system prompt leads every cached prefix, and it now names a
token that is new each run. Within one run every pass shares one prefix as before, so the
warm-then-fan-out cache schedule is unchanged. Across runs the prefix never matches, so a run no
longer reads cache entries written by an earlier one. The prompt change also bumped
`AUDIT_PROMPT_SCHEMA_VERSION`, which is part of the incremental cache key: the first scan of each
repository after the upgrade re-runs the AI pass for files whose findings were carried, once.
After that the carried findings are reused as before.

**Repo map:** every chunk also receives the whole-repo symbol map from
`build_repo_map` (every file path + its public symbols, from a cheap line scan).
This gives every chunk architectural context (which dirs are repositories vs.
services) without needing every file body.

**Scan modes.** Two orthogonal dimensions: the `ScanMode` enum (how the LLM calls are made)
and, in the app, "Background job" (foreground vs detached execution, not a `ScanMode`).

`ScanMode` (`ai_audit.rs`); `tuning(efficiency)` returns
`(max_concurrent_calls, rules_per_batch)`:
- `Sequential`: `(1, usize::MAX)`, one call per file-chunk with ALL rules at once,
  chunks one after another. Simplest, gentlest on rate limits; the debug/fallback floor.
- `Parallel`: `(PARALLEL_CONCURRENCY=6, RULE_BATCH_SIZE=15)`, rule-batches x
  file-chunks run concurrently (capped). Wall-clock is the slowest batch, not the sum.
- `Batch`: every (chunk, rule-batch) pair is an item of an Anthropic Message Batch, half
  price on every token, results when the batch ends. 15 rules per item
  (`BATCH_RULE_BATCH_SIZE`, the graded parallel shape); `CAMERATA_BATCH_RULE_BATCH_SIZE`
  overrides it. With `batch_default` off, all rules go in one item per chunk (the pre-rank-2
  shape).

**Which mode a run uses** (`resolve_scan_mode`, rank 2). A mode forced by the caller always
wins: `camerata inspect --batch` or `--realtime`, or the app's picker set to Parallel,
Sequential or Batch. Otherwise (neither flag, or the picker's "Default", which sends
`auto`): on the API backend the scan is a `Batch`; on the CLI backend (a `claude`
subprocess, no batches endpoint) it is `Parallel` and the run says so once (the CLI prints
`CLI_BACKEND_REALTIME_NOTICE` before the scan, the app adds it to the scan notes); with
`batch_default` off it is `Parallel` (batch is opt-in, as before rank 2). `ScanMode::parse`
accepts `auto`, `parallel`, `sequential` and `batch` (blank or absent means `auto`); any
other value is an error naming the choices, never a silent fallback (the app returns it as
the scan's error, the background job fails with it). The SYNCHRONOUS desktop endpoint
(`onboard_audit`, no job) never runs a batch, whatever the mode resolved to: it runs in real
time and adds `SYNCHRONOUS_SCAN_REALTIME_NOTICE` to the scan notes once, because a batch can
run for hours and that request has no job to record the batch id on; batch runs on the job
path, where `JobStore::set_batch_id` records it. "Background job" sends `auto` and runs
detached: the UI gets a job id and polls `JobState` (status / done / total / live `findings`
preview / final `report`). The cockpit's estimate prices `auto` and `job` as batch on the
API backend and parallel on the CLI backend (`camerata_ui_core::scan::estimate_mode`).

**Batch mode, made safe to be the default** (`run_passes_batch` and
`ai_audit/batch_mode.rs`; all of it behind `batch_default`):
- **Resubmission rule.** Every item that errored, expired or is missing from the results the
  API returned is resubmitted ONCE, all such items together in ONE follow-up batch (never real
  time: the follow-up keeps the discount and passes the same spend check as the first
  submission). Only a failed SUBMIT (nothing was accepted) fails just that sub-batch's items and
  lets them be resubmitted. A poll or fetch that fails AFTER a successful submit is retried a
  bounded number of times (`POST_SUBMIT_ATTEMPTS`); if it still fails, the batch is never
  submitted again (it may still be running and billed, and a second copy would be outside the
  cap's sight and orphan the id): its items are failed passes whose reason names the batch id,
  and a meter note says the batch was not resubmitted. An item that fails again is a failed
  scan pass. A follow-up the spend limit refuses is NOT RUN on the meter, and a note records
  that the item had already failed once.
- **Failed scan passes** (real-time and batch alike, one shape: `PassFailure`, turned into
  `FailedPass` rows by `failed_pass_rows`). A real-time pass whose call errored, or a batch item
  that failed twice, is returned by the pass runner and becomes a `FailedPass` ("audit {group}
  c/n · rules b/m", with how many passes in the round answered), which reaches the export's
  failed-pass disclosure (executive summary and methodology) and the `camerata inspect` FAILED
  PASSES block. The reason carries only the provider error's TYPE and MESSAGE
  (`batch_mode::disclosable_error`), never a response body. When every pass failed the repo is
  reported as "AI audit skipped" instead (unchanged).
- **Truncation retry.** A batch item that stopped on `max_tokens` goes through
  `retry_truncated_scan_reply`, the same function a real-time pass uses (one retry at twice
  the output cap, sent in real time, admitted under the spend limit; `truncation_retry=off`
  still turns it off).
- **Cache TTL rule** (`batch_mode::batch_cache_ttl`, per submission): 1 hour from two items
  up, 5 minutes for a single item. That is what the price comparison reduces to, per token of
  the cached prefix every item of a submission shares (the repo map), at the multipliers
  `PriceBasis` bills at: 5 minutes costs `n x 1.25` on the assumption (a worst case, not a
  measurement) that the entry expired before each next item; 1 hour costs one write and
  `n - 1` reads, `2 + 0.1 (n - 1)`; the second is cheaper exactly when `n >= 2`. A test
  recomputes the comparison from the live multipliers so a price change that moves the
  threshold fails there. `batch_long_cache=off` forces 5 minutes; `batch_default=off` keeps the 1-hour
  batch TTL of rank 3. Each row is priced at the TTL its submission asked for.

**Resolution round:** passes may defer a judgment by returning `needs_files`. A
single bounded resolution round re-runs those requested files together. The
resolution round's own `needs_files` are ignored (bounded to prevent loops).

**Calibration pass:** after all chunk passes complete, `verify_findings(.., thorough,
files_count)` runs a separate LLM call (selectable model) over the aggregated findings. It
recalibrates severity and flags low-confidence findings. It never drops a finding — the
architect triages. `verify_system_prompt` is hardened toward humility (an explicit rubric +
"prefer downgrading over inventing") so the pass tightens rather than inflates severity.

**Thorough calibration (opt-in consensus).** When the caller passes `thorough = true` (the UI
checkbox), the calibration runs as a **multi-vote consensus** instead of a single pass:
`verify_findings` issues several independent verdict calls and `consensus_verdicts()` reconciles
them, taking the **conservative** outcome on disagreement (covered by
`consensus_is_conservative_on_disagreement`). It also applies a **proportionality** bound scaled by
`files_count` so a tiny repo can't be flooded with criticals. Thorough costs more model calls, so
`estimate_audit_cost(.., thorough)` scales the calibration token estimate by `~3×` when it's on
(the pre-scan estimate the UI shows reflects this).

**Dedup and merge:** findings are deduplicated by `(path, line, rule_id)` then
`merge_by_location` collapses findings at the same `(path, line)` into one row,
and `merge_semantic_groups` clusters same-rule findings that describe one problem.
The primary is chosen by `primary_rank` (the adopted corpus rule id beats an
invented `AI-` id, a deterministic tier beats an AI tier); the absorbed rule ids
become `also_matches`. Line 0 (file-level/uncited) findings are never merged.
Verbatim snippet-based line resolution (`resolve_finding_lines`) corrects the
model's approximate line estimates to actual line numbers from the code.

The merge is the hardest part of this pipeline, because its two failure modes are
observationally identical from outside: an over-merge (three real sites collapsed
into one row) looks exactly like a detection miss. Five guarantees were added on
2026-10-10 and 2026-10-11, and they are the reason the merge is now auditable:

- **Every absorbed site reaches every artifact** (finding C5). The merge always
  recorded absorbed sites in `Finding::also_locations`, and no exporter read the
  field - on a three-site fixture the pipeline detected 3, absorbed 2, and
  exported ONE row with no trace of the other two. Rows now carry
  `also_locations` (verbatim `MergedLocation` entries) and `site_count`
  (`1 + absorbed`) into `json/inspection.json`, the workbook ("Sites" and "Also found at"
  columns) and the PDF's data. Note that `also_matches` ALONE is not a complete
  record: an absorbed row sharing the primary's rule id leaves no `also_matches`
  entry, so `also_locations` is the field to read.
- **The merge is KIND-AWARE** (W7). `primary_rank` was not, so a deterministic
  `ConventionObserved` row could outrank an AI-tier `Defect` and absorb it: a real
  violation deleted into a compliment. `kinds_merge_compatible` now forbids an
  informational kind (`ConventionObserved` / `NoConvention` / `NotAssessed`) from
  ever fusing with an actionable one (`Defect` / `Deviation` / a legacy
  unspecified row), `merge_by_location` keeps informational rows solo, and
  `kind_actionability_rank` is the FIRST key in `primary_rank` behind those guards.
- **Identity discrimination is structured, not lexical** (C4 / B9).
  `objects_conflict` used to require full prose-set disjointness, so a single
  shared container token - a schema prefix, a namespace, or the abbreviation "e.g"
  - disabled the veto for any family inside one named container. It now consults
  DETECTOR CAPTURES first (two sides carrying captured values with none in common
  is a structured proof they are different things, independent of prose), and the
  prose fallback discounts container tokens. "e.g" stopped registering as an
  object because a dotted run only counts as an object when it is
  identifier-shaped, which is a fix to the CLASS rather than a blacklist entry.
- **Brace-free files get a construct** (B7). `same_construct` returned false for
  all brace-free content, so `.env` / `.sql` / `.toml` / `.yaml` could never
  satisfy an in-construct merge signal - a blind spot over exactly the file types
  config and migration defects live in. For content with no braces at all the
  blank-line-delimited stanza is now the construct; brace-bearing files keep the
  old semantics exactly.
- **Clustering joins on any member, not the seed** (B8). `merge_semantic_groups`
  compared each finding against the group SEED only, which made grouping
  non-transitive and order-dependent. A finding now joins a group when it
  pair-merges with ANY member; every wrong-fusion guard still applies per pair,
  and group formation stays deterministic (greedy, first-seen order).

**Suppression (the baseline ratchet):** a finding is suppressed when it matches an
accepted-debt record; only `Active` findings drive gate enforcement. `suppression.rs`
(`camerata-server`) owns this, and `classify_one(finding, inline_waivers, baseline)`
computes a finding's status:

- **`suppressed-inline`** — a `camerata:allow` comment (WITH a reason) at the site. A
  reason-less waiver does NOT suppress; the waiver itself becomes a violation.
- **`suppressed-baseline`** — a `.camerata/baseline.json` entry matches. The match is
  `entry.rule_id == finding.rule_id && entry.fingerprint == fingerprint(finding)`, where
  `fingerprint(rule_id, snippet)` is an FNV-1a hash of `rule_id | whitespace-normalized
  snippet`. So matching is by **rule + offending code content**, NOT line number:
  - It **survives line drift / reformatting** (content-based, whitespace-insensitive) — a
    finding stays suppressed when surrounding code moves or is reindented.
  - It **ratchets on edit**: changing the offending code changes the fingerprint, so the
    baseline entry no longer matches and the finding **re-surfaces as `Active`**. Touch the
    debt and you own it.
- **`suppressed-self-reference`** — the finding is the detector reading a rule's OWN
  description text inside a governance or corpus artifact. Details in the section below.
- Otherwise **`Active`** — the gate enforces it.

**Self-referential finding suppression (`suppressed-self-reference`).** Camerata-emitted governance
files (`AGENTS.md`, `CONVENTIONS.md`) and corpus TOML files contain the very directive text that the
content scanner matches (e.g., `CONVENTIONS.md` may include "Do not set `verify=False` in TLS
configuration" in a rule block). Without suppression, the scanner fires on that description string
and produces a spurious finding. The same applies to `.camerata/` config files and `principles/*.toml`
corpus files.

`suppress_self_referential` (`crates/server/src/onboard.rs`) applies AFTER the baseline/inline pass.
It only operates on findings whose `status == "active"` — already-suppressed findings are never
downgraded. A finding is marked `suppressed-self-reference` when BOTH conditions hold:

1. **The file is a governance or corpus artifact.** One of:
   - The file content contains the `<!-- Generated by Camerata` marker (standard header written into
     every `AGENTS.md` and `CONVENTIONS.md` Camerata emits).
   - The file path is under `.camerata/` (project-level governance config).
   - The file is a `.toml` file whose path contains a `principles/` segment (a rule corpus TOML).

2. **The matched snippet appears in corpus descriptive text** — collected from rule titles, summaries,
   `decision_why` fields, and option `directive`/`why` strings via `corpus_texts_from_ruleset`.
   Matching is case-insensitive substring. An empty snippet never matches.

**Safety properties (all three must hold simultaneously):**

- **Ordinary source code is never suppressed.** A real `verify=False` in `app/config.py` stays
  `active` because Condition 1 fails for non-governance files. The rule-description text in
  `CONVENTIONS.md` matches Condition 2, but Condition 1 fails for `app/config.py` so no suppression
  occurs.
- **Real secrets pasted into governance files still flag.** A developer who pastes a real token
  (e.g., `ghp_...`) into `CONVENTIONS.md` produces a finding whose snippet is not in any rule
  description. Condition 2 fails, so the finding stays `active`. The file is still scanned;
  only provably-self-referential matches are downranked.
- **The gateway source (`crates/gateway/src/lib.rs`) is out of scope.** It is application source
  unique to Camerata's own repo; it is handled by repo-level scan exclusion or a `camerata:allow`
  annotation, not by this mechanism.

**UI.** The cockpit findings table maps `suppressed-self-reference` to the label `"self-ref"` with a
gray `BadgeVariant` ("Self-referential"). It sits alongside "Baseline debt" (gray) and "Waived"
(yellow). The enforced-count computation filters on `status == "active"`, so
`suppressed-self-reference` findings are correctly excluded from the count — they are visible in the
report but do not contribute to the gate's active-violation tally.

**Where the baseline comes from:** the onboarding **Apply** step (writes the governance
files to the `camerata/onboard-governance` branch, `arm::ARM_BRANCH`) snapshots EVERY
currently-active finding into `.camerata/baseline.json` as "pre-existing at onboarding"
(`baselines_from_findings`) — accepting the whole pre-existing debt set, not only the ones
triaged "Ignored". Triaging a single finding "Ignore (with reason)" later appends just that
entry to the committed baseline (the per-finding suppress endpoint). The file is
version-controlled and auditable; future scans read it from the default branch
(`fetch_baseline`) and classify against it.

### Mechanical and architectural rules in the scan

**Mechanical rules are NO LONGER withheld from the AI pass.** This changed in
Pass-1 W4 (2026-10-09) and the old behavior is worth stating because it was the
cause of a real coverage hole: `split_scannable_rules` (`lib.rs`, both audit
handlers) used to drop every `EnforcementKind::Mechanical` rule from the semantic
pass, on the theory that a CI-tier rule judged from a static code digest yields
only weak findings. The effect was that a mechanical rule with no wired detector
was enforced by nothing at all - withheld from the semantic tier for being
mechanical, and absent from the mechanical tier for having no detector.

`split_scannable_rules` now partitions on one thing only: whether a rule is
PREVIEW-runnable (`enforcement.is_ci_enforced() && !is_layer3_only()`). Its
`scannable` output is the whole selected set, and its excluded list is always
empty, so `ScanReport.excluded_mechanical_rules` is now a vestigial field that is
populated by nothing - do not read it as a coverage statement.
`onboard::semantic_rule_ids_for_repo` likewise filters on nothing but per-repo
applicability. Preview-runnable rules still ALSO ride the deterministic preview
(below); the two tiers now overlap rather than partition, and the ledger records
which one actually produced the credit.

**Architectural rules** are excluded from the deterministic preview entirely.
`group_by_tool` checks `rule.enforcement == EnforcementKind::Mechanical`
exclusively; architectural rules are skipped — no ungrouped entry, no coverage
note. Architectural rules remain covered by the AI review (advisory). This is the
correct split: architectural rules need a bespoke checker; the preview pass can
only drive off-the-shelf linters.

**`ARCH-DEAD-CODE-1`** (`crates/checks/src/dead_code_checker/`, corpus rule
`universal/arch-dead-code-1.toml`) reports whole SOURCE FILES (TypeScript, JavaScript, Python, Rust)
that nothing reaches; unused individual exports are a separate future rule (owner ruling,
2026-10-21). The design and every false-positive guard (`G1` to `G30`) are in
`docs/design/2026-10-21_w29-detector-implementation.md`. Because it flags on UN-reachability it
inverts the resolver's usual benefit of dropping unresolved edges, so it never decides on the import
graph alone: a candidate is alive when it is a root (context file, manifest entry, public package
surface, framework or tool convention path, computed-load folder, executable script) or when its name
appears as a whole word in a live file, run to a fixed point. Rust is decided separately by the
`mod`-declaration closure from the crate roots (`extract::rust_syn::mod_decls`). It declares
`config_unsatisfied_for` for a repo with no source in these languages so a Java repo never reads
"dead code: clean". It needs the reference-text tier and a complete scan (above). It is a scan and CI
rule only: `ArchChecker::runs_at_write_time` is `false` for it, so `NativeArchCheckRunner` (Layer 2)
never runs it and an agent is never bounced for a file it has not wired in yet.

**`UI-REACT-HOOKS-LINT-1`** (`crates/checks/src/react_hooks_lint_checker/`, corpus rule
`javascript/react/ui-react-hooks-lint-1.toml`, domain `javascript:react`) is the CONFIGURATION half
of React Hooks lint correctness; the VIOLATION half already existed and is not moved. The two eslint
rules `react-hooks/rules-of-hooks` and `react-hooks/exhaustive-deps` run in the provisioned-eslint
scan tier (`scan_tools`, bundled flat config plus `--rule` overrides, never the repo's own config)
for the two mechanical rules `JAVASCRIPT-REACT-RULES-OF-HOOKS-1` and
`JAVASCRIPT-REACT-EXHAUSTIVE-DEPS-1`, which ground the raw eslint ids (`eslint_floor_category`).
Each report is a preview finding at its line, kind Defect, capped at medium, whose detail is the
lint message (the fix, instantiated for that hook and variable). The eslint run reports ONLY the
rules the project selected: the bundled config keeps a warn-level baseline (`no-console`,
`eqeqeq`, ...) so eslint always has a coherent base, and the scan runs with `--quiet` and then
`scan_tools::keep_selected_eslint_findings` (`scan_tools/eslint.rs`) drops any finding whose rule id is not in the runnable
selector set (before that, unselected baseline rows reached every client artifact and three of them
grounded to corpus rules with citations). The new rule deliberately carries
no `linter` source, so it is never routed to eslint a second time (a pinned test asserts exactly
the two owners claim `react-hooks/*` and that all three selected together drive eslint once). Its
checker reads only the repo's own lint setup and reports ONE finding when a React repo (`react` in
dependencies, devDependencies or peerDependencies of a manifest outside example, fixture, docs,
template and vendored folders, AND React code: a `.jsx`/`.tsx` file or a module importing `react`
or `react-dom` outside those folders) has no ESLint configuration that enables either rule. "Enabled" is
decided only from plain JSON: `.eslintrc` / `.eslintrc.json` / the `package.json` `eslintConfig`
field, via `plugin:react-hooks/*`, `react-app`, `next`, `airbnb/hooks`, or either rule on in
`rules` or an `overrides` entry. Anything else is "unanswered" and reports nothing: flat configs and
`.eslintrc.js` (JavaScript computes its config), YAML, unparseable JSON, an unknown key, any
`extends` preset outside a short known-without-hooks list (`eslint:recommended`, `prettier`,
`plugin:react/*`, `plugin:@typescript-eslint/*`, `plugin:jsx-a11y/*`, `plugin:import/*`), a manifest
that depends on a shareable ESLint config, the hooks plugin, another linter (Biome, oxlint, xo) or a
framework that lints internally (Gatsby, `react-scripts`), or any command string in the manifest
(scripts, `lint-staged`, husky, ...) handing ESLint its own config, rules or plugins. An unanswered repo is also declared through
`config_unsatisfied_for`, so the ledger does not credit a clean run; the rule is withheld on a
truncated scan. It is a scan and CI rule (`runs_at_write_time` is false): closing the gap installs a
dependency and picks its version, which the project's own rules send to a human. Code that breaks
the rules IS caught at write time when the repo's own lint enables them, because the Layer-2
`JsCheckRunner` runs the repo's `npm run lint`; this checker verifies that precondition. Design,
traps and limits: `docs/design/2026-10-21_w29-detector-implementation.md`.

**`opt_in_only` rules** (`CICD-CODEQL-SECURITY-SCAN-1`,
`CICD-SEMGREP-SECURITY-SCAN-1`) are NEVER auto-recommended or pre-checked in the
onboarding proposed-rules table, even when grounded, stack-relevant, and selected.
The server gate in `propose_corpus_rules` (`onboard.rs`) emits
`is_auto_recommended: false` for them; the UI honours this directly (no
re-derivation). See `docs/decisions/2026-06-22_opt_in_only_not_prechecked_fix.md`.

### The literal index and `ARCH-SHARED-CONSTANT-1` (`crates/checks/src/shared_constant_checker.rs`)

`camerata_checks::extract` is the shared per-language AST layer (`syn` for Rust, native
tree-sitter grammars for TypeScript, TSX, JavaScript and Python). Besides `imports`, `exports`,
`functions` and `method_calls` it exposes `extract::literals(lang, src)`, which returns every
string and decimal-number literal as `Literal { value, kind, line, ctx }`. `ctx` is a
`LiteralCtx` that records WHERE the literal sits, decided from the parent chain (tree-sitter) or
a frame stack (Rust): whether it is an import specifier, the nearest enclosing call's callee and
full callee text, a subscript and its receiver, an object key or the value of a named key, a JSX
attribute value, a type position (union, enum initializer, `Literal[..]`, a Python `Enum` body, a
tuple used as a `typeof` source), a Python decorator or Rust attribute, an operand of arithmetic,
and the module-level constant it initializes (through objects, arrays and `as const`). Numbers are
canonicalized (`.12`, `0.120` and `1.2e-1` are all `0.12`); interpolated strings, f-strings, byte
strings and adjacent-string concatenations are not literals; Rust macro bodies are not descended
but attribute token streams are. A field the walker cannot decide stays at its default, and the
checkers read a default as "no reason to exclude".

`SharedConstantChecker` (rule `ARCH-SHARED-CONSTANT-1`, corpus domain `universal`, registered in
`arch_checker::all_checkers`) indexes the literals of every non-excluded source file by
`(language family, kind, value)` and flags a domain value that is written as a bare literal in two
or more files with no constant, or that has a module-level constant and is bare in at least one
other file. "Domain value" is deliberately narrow (owner ruling, 2026-10-21): a hyphen, colon or
slash separated lowercase name, a route template, a multi-word SCREAMING_SNAKE token, or a decimal
rate strictly between 0 and 1 with at least two significant digits (never 0.5, 0.25, 0.75) that is
an operand of arithmetic in every bare copy. Dotted keys, snake_case strings, single words and integers are out of scope. Guards run
at four levels: file (tests, fixtures, config and settings, migrations, scripts, docs, generated
code, declaration files, committed build output), value shape (protocol, style, platform and path
tokens), occurrence (object keys, subscripts, non-route attribute arguments, CSS property values)
and value (an i18n call or catalogue key, a class name, an environment variable name, a type
member, a module specifier, a header name, a logger name, a query fragment, a DOM event name
removes the value everywhere). Values are compared only inside one package (the nearest
manifest directory or monorepo app), a constant in a configuration file still counts as a home,
and test code (including Rust `#[cfg(test)]` modules) is never read. Two homes with no bare copy
is not a finding. The checker emits
`medium`; the corpus rule's `max_severity = "low"` clamps it at report time. The full algorithm
and every trap are in `docs/design/2026-10-21_w29-detector-implementation.md`.

### The clone detector and the Wave C clone rules (`extract::clone`, `clone_rules`, `onboard::clone_advisory`)

Three corpus rules read the same index of repeated code: `ARCH-SINGLE-SOURCE-LOGIC-1` (one application
decision written in several files), `ARCH-NAMING-ONE-CONCEPT-1` (one helper under several names) and
`UI-SHARED-PRIMITIVE-1` (one UI mechanism hand-written in several React-family components). Whether a
repeat is a decision, a concept or a mechanism is a judgment, so none of them is an `ArchChecker`. The
shape is three layers, and the first two are deterministic and token-free:

1. **The detector** (`crates/checks/src/extract/clone.rs` plus `extract/clone/*`) tokenizes each
   TypeScript, JavaScript, Python and Rust file (tree-sitter, and `proc_macro2` for Rust so macro bodies
   count), collapses free identifiers, property names, literals and operator families
   (`TokenMode::Structural`), fingerprints 30-token windows with winnowing (`K = 30`, `W = 11`, so every
   pair sharing 40 tokens is found), verifies and extends each match, and returns `CloneFamily` values
   (at least two files of one language family). It skips tests, generated, vendored, minified,
   migration, i18n and data files. `exact_diff` then compares two members with literal values, property
   names and operator text kept, which is how "the copies do not agree" becomes a fact with both lines.
2. **The producer** (`crates/checks/src/clone_rules.rs` and `clone_rules/*`). `candidates(files, armed)`
   builds the index once and applies each armed rule's deterministic funnel, then ranks and caps the
   survivors at `CLONE_JUDGE_MAX_PER_RULE = 160` per rule (the overflow is counted in `over_cap`).
   `judge_input(candidate, files)` builds the bounded judge input: at most 3 members of at most 30
   lines each plus the deterministic facts, never a whole file. The producer is NOT in
   `arch_checker::all_checkers()`: a registered checker's output becomes a finding with no judgment in
   between, and the model-free write-time runner and `camerata-check` would read an empty result as
   clean. `mechanical_gate::detector_channel` maps the three ids to the channel `clone_advisory`, the
   ledger loop in `audit_repos` leaves them to the seam, and `camerata-check --rule-id` reports them as
   `unsupported_rule_ids` (`NOT CLEAN`, `clean = false`, exit 1 under `--strict`).
3. **The seam** (`crates/server/src/onboard/clone_advisory.rs`) runs inside `audit_repos`, right after
   `audit_architectural` and its ledger loop, gated on `run_ai_review`. One closed question per rule;
   the answer is a verdict word from a closed vocabulary (`same_decision | different | boilerplate |
   unsure`, `same_concept | different_concept | adapter | unsure`, `same_mechanism | different |
   unsure`). Only the affirmative word ships a finding.

| What the judge returns | What happens |
|---|---|
| the affirmative word | one finding (deterministic tier, `preview`, `confidence = high`), cached |
| any other word in the vocabulary | no finding, counted as judged, cached |
| `unsure`, no verdict, a word outside the vocabulary, a contradictory repeat of an id | no finding, counted as unjudged, NOT cached, retried next scan |
| an id that was not asked about | ignored |
| an unparseable response or a failed request | that batch is unjudged; other batches are unaffected; a `FailedPass` ("clone-candidate judgment") discloses it |
| no model (deterministic-only, compliance block) | zero findings, one `not_assessed` row per armed rule that has candidates, ledger `ran = false` with `ADVISORY_UNAVAILABLE_NOTE` |
| no candidates | the rule ran clean: no row |

Cost controls: batches of 16 (`ceil(judged / 16)` calls, at most 10 per rule), at most 160 judged
candidates per rule per scan with the overflow counted and disclosed in one `not_assessed` row, a
content-keyed verdict cache (`VerdictCache`, keyed on the rule, the judge model, the prompt schema
version, the candidate's content id, the exact-mode differences and the rule-specific facts (for a
single-source candidate, every copy's decision tokens), so a moved
file hits and a judge model change misses), the stable prompt prefix as the single cache breakpoint, and
the project's fast tier (`resolve_clone_judge_model`: the run's pick, which is the open project's
fast band primary in the cockpit (`clone_judge_step_model`) or `--clone-judge-model` on the command
line (`RunControls::clone_judge_model`), then `fleet::tier::default_fast_model()`, Haiku 5.5; the
older Haiku stays selectable and priced; the model is in the pre-flight's priced list and the
client lock's check; stamped in `ScanProvenance.clone_judge_model` when the judge
made a call). The cache rides in the scan manifest (`ScanManifest.clone_verdicts`, `serde(default)`,
`MANIFEST_VERSION` unchanged) in the app data directory, never in the client's repository. Usage is
folded into the same `UsageMeter` as every other pass; the full ranked candidate list and every verdict
are written to the scan transcript under the agent `clone-judge:<rule id>:<repo>`.

Severity is deterministic: `high` when the copies of a single-source candidate disagree on a decision
token (an operator, a number, or a property name inside a decision test), `medium` otherwise (copies that
agree, or that differ only in a string, a callee or an action type), `low` for the other two rules. The
three rules emit no convention or "clean" row: a search that finds nothing proves nothing, so the only
statement a scan makes about a rule with no candidates is the ledger's credit that it ran. `audit_repos` is a thin wrapper over
`audit_repos_with_llm(llm: &dyn LlmPort, ...)`, which exists so a test can run the whole pipeline with a
scripted model. The full design, every trap and the Wave C build notes are in
`docs/design/2026-10-21_w29-detector-implementation.md`.

### Scan-time deterministic preview (`crates/server/src/scan_tools.rs` and `crates/server/src/scan_tools/`)

The module is split by concern. `scan_tools.rs` holds `ScanTool` and `run_scan_tools`;
`scan_tools/routing.rs` maps a rule to its tool (`tool_for_rule`, `tool_for_rule_id`,
`tool_for_linter`, `selector_for_linter`, `group_by_tool`, `preview_tool_ids_for_rules`,
`unrouted_note`, `note_finding`); `scan_tools/eslint.rs` holds the eslint selector, plugin and
argument helpers (`partition_eslint_selectors`, `eslint_args`, `eslint_args_ignoring_links`,
`symlinks_under`, `keep_selected_eslint_findings`); `scan_tools/languages.rs` holds the stack gate
(`languages_from_files`, `tool_languages_present`); `scan_tools/parsers.rs` turns tool output into
findings (`parse_sarif`, `parse_eslint_json`, `parse_ruff_json`, `parse_clippy_json`,
`preview_finding`, `repo_relative_path`, `is_in_repo_scope`; `repo_relative_path` and
`is_in_repo_scope` compare the repository root and
a tool's path through their real paths when the plain prefix does not match, since on macOS a
tool reports `/private/var/...` for a root given as `/var/...`); and `scan_tools/invoke.rs` runs the
tools (`run_one_tool`, `ruff_args`, `semgrep_args`, `clippy_args`, the client-tooling notes and
`DISABLE_SEMGREP_ENV_VAR`). Every item is re-exported from `scan_tools`, so a
`scan_tools::<item>` path names it wherever it lives.

Mechanical rules stay out of the AI review (above), but Camerata still gives the
architect a deterministic read on them at scan time: for EACH selected mechanical
rule that is scan-runnable (mechanical AND NOT `layer3_only`), `run_scan_tools`
runs the rule's OWN tool itself with a Camerata-supplied config and folds the
results into triage as **preview findings** — even when the rule is not yet wired
into the repo. This is decoupled from the gate: the **repo** is the source of
truth for the GATE (layer-2/3, authoritative, repo-pinned, no drift); the **scan
is an advisory preview**, so it does not need to be repo-sourced. A preview uses
Camerata's installed tool version, which may differ from what the repo eventually
pins — preview is indicative, the gate is authoritative.

Mechanism:
1. **linter → tool.** `tool_for_rule` / `tool_for_linter` derive the rule's tool
   from its corpus `linter` source: `clippy: ...`/`clippy::...` → clippy; `Ruff:
   ...`/bare `RUF...`/`S...` codes → ruff; `semgrep` → semgrep; an eslint-family id →
   eslint. The `ScanTool` enum has those four variants. Only `Mechanical` rules
   enter this path; Architectural are excluded before it.
2. **group + run once per tool.** `group_by_tool` groups the selected rules by
   tool (and collects ungrouped rules with no driveable tool); `run_scan_tools`
   runs each tool ONCE with a Camerata-supplied selector: clippy
   `-W clippy::<lint>`, ruff `--select <codes>`, eslint with the bundled config,
   semgrep `--sarif --config <bundled-rules>`.
3. **parse.** Per tool: `parse_sarif` for semgrep (SARIF is native there),
   `parse_eslint_json` for eslint, `parse_ruff_json` and `parse_clippy_json` for
   the rest, all into the existing `Finding` shape. clippy / ruff / eslint /
   semgrep are driven end-to-end.

> **The eslint tier delivered ZERO coverage until 2026-10-09 (finding C11).** It
> is worth recording because the failure was silent and deterministic, and because
> an earlier version of this document described the broken wiring as if it worked.
> eslint was invoked with `--format @microsoft/eslint-formatter-sarif`, which names
> an npm PACKAGE; eslint resolves a non-built-in `--format` relative to the
> **scanned repo's** working directory, not Camerata's tooling workspace, which is
> the only place that package was installed. Resolution failed on every repo, every
> run; eslint exited 2 having written the explanation to stderr and nothing at all
> to stdout; and `run_capture_stdout` discarded stderr, so the only evidence an
> operator ever saw was `EOF while parsing a value at line 1 column 0` - a parse
> error about column 0 of an empty document, with the real explanation thrown away
> one frame below.
>
> Three further defects found in the same reproduction, each independently able to
> zero the pass: a plugin-namespaced `--rule` whose plugin is not registered is a
> FATAL eslint config error that aborts the whole invocation (so one missing plugin
> silently zeroed every other selected eslint rule, core rules included); the
> bundled config computed the TypeScript parser path with `new URL("../node_modules/…",
> import.meta.url).pathname`, which is wrong twice over (`../` from a file AT the
> workspace root resolves to the workspace's PARENT, and `.pathname` percent-encodes
> the space in macOS's `Application Support`); and the provisioning health probe
> asked only whether the eslint binary answered `--version`, which made the
> workspace effectively write-once.
>
> The fix removes the failure CLASS rather than working around it: `--format json`
> is one of eslint's BUILT-IN formatters, shipped inside the eslint package, so it
> needs no module resolution from any cwd. `run_capture_stdout` now returns stderr
> on both the buffered and streaming paths and refuses to report an empty stdout as
> a parse position; `partition_eslint_selectors` withholds a selector whose plugin
> package is absent and discloses it as its own `CoverageNote`, so a missing plugin
> costs that one rule instead of the entire run; `EslintRunShape::read_nothing()`
> detects "parsed zero of the N files it read", a zero-coverage run otherwise
> indistinguishable from a clean one; and the bundled config loads the parser and
> every plugin by BARE SPECIFIER, which cannot express either path mistake.

**Auto-provisioning.** Every preview tool except clippy is provisioned by Camerata
itself at a pinned, checksummed version (see "Tool provisioning" below for the pins,
the sources and the tool set). The eslint workspace in detail:

- **semgrep**: a venv made from the pinned CPython (`<tooling>/semgrep-venv/`), pip
  `--require-hashes` from `assets/semgrep/requirements.txt`. Health probe: `semgrep
  --version` exit 0 within the first-start limit (120 s). Idempotent (probe short-circuits on
  subsequent calls).
- **eslint**: runs on the pinned Node.js; creates `<tooling>/eslint/` with an exact-version
  `package.json` and the committed `assets/eslint/package-lock.json`, and runs
  `npm ci --prefer-offline`, so the whole tree (not just the majors) is the same on every
  machine; installs every package in `ESLINT_NPM_PACKAGES` (exact versions, `eslint`,
  `@typescript-eslint/parser`, `@typescript-eslint/eslint-plugin`,
  `eslint-plugin-react-hooks`, `eslint-plugin-jest` - no formatter package, since
  the scan uses eslint's built-in `json` formatter); copies the bundled config.
  **The health probe covers the whole provisioned state, not just the binary:**
  `eslint_is_provisioned` requires that the binary answers (within the 60 s version probe
  deadline; a binary that does not answer stops provisioning, see "Version probe deadline"
  under "Tool provisioning"), that EVERY required
  package is present at its EXACT pinned version (probed by its own `package.json`, so
  a half-removed package reads as absent and a right-major wrong-minor one re-provisions),
  and that the workspace's flat config is byte-identical to the
  bundled asset (a content comparison, because the asset ships inside the binary
  and its on-disk mtime says nothing about which build wrote the workspace copy).
  Anything else re-provisions. The cost of a false negative is one
  `npm install --prefer-offline`; the cost of a false positive is a silently dead
  tool tier, which is exactly what the old binary-only probe produced. An
  unreadable bundled asset reads as "current" so a packaging problem cannot cause
  a re-install loop.

The **semgrep ruleset is bundled offline** at
`crates/server/assets/semgrep-rules/security.yml` (10 rules covering hardcoded
secrets, eval/exec injection, SQL concatenation, weak hashes, path traversal,
`subprocess(shell=True)`, unsafe `yaml.load`). The scan invokes
`semgrep --sarif --config <bundled-rules>` — no network call to `semgrep.dev`.
The **eslint config** is bundled at
`crates/server/assets/eslint/camerata.config.mjs` (ESLint v9 flat config; enables
corpus-cited rules, configures `@typescript-eslint/parser` for TS files).

**A provisioning failure stops the run.** No tool needs a `python3` or `node` of the
machine's. Provisioning returns `Result<PathBuf, ProvisionError>` and never panics; a
failure before the run refuses it before any model call, and a failure mid-run stops
it (`scan_tools::ToolProvisioningStop`, #582). It is never a coverage note. Clippy is
the one preview tool not provisioned (it builds with the repository's own Rust
toolchain).

The `Finding` shape has two `#[serde(default)]` back-compatible fields: `preview:
bool` and `preview_tool: Option<String>`. A preview finding is **deterministic but
advisory** — a stable tool rule-id (kept out of the LLM review, saving tokens),
but NOT enforcement: its `status` is `suppressed-baseline` (never reads as an
enforced gate hit) and its detail carries "NOT enforced until wired into CI." The
CI story still has to wire the rule for the gate to block on it.

**Graceful, never a false clean.** A missing tool or unparseable output yields a
`CoverageNote` ("Could not preview X — enforces once wired"), NOT a finding row.
**CodeQL and paid cloud tiers never preview** — they are `layer3_only`;
`split_scannable_rules` filters them out of its PREVIEW partition (that is the
only thing that function partitions on any more, see "Mechanical and architectural
rules in the scan" above) and `group_by_tool` defends against them too.

**Floor / semgrep dedup.** Both the deterministic floor (`audit_content`) and
semgrep run over the same repo. Two of the ten bundled semgrep rules
(`camerata.security.hardcoded-secret`, `camerata.security.sql-string-concat-*`)
overlap the floor. `dedup_preview_against_floor` (`lib.rs`) in
`merge_scan_preview` does a presentation-time dedup:

- For each semgrep finding whose rule maps to a floor rule (via
  `semgrep_floor_category`), look for an existing floor finding at the EXACT
  `(repo, path, line, floor_rule_id)`. If found: append the semgrep rule id to
  `also_matches` on the floor finding and DROP the semgrep copy. If not found
  (different line, net-new coverage): keep the semgrep finding.
- The floor rule id is canonical (`SEC-*` ids drive `eval.rs` scoring and gate
  enforcement). Non-overlapping semgrep rules pass through unconditionally.
- Both rulesets remain intact (neither is stripped). The dedup is
  presentation-only; CI still runs both detectors.
- Dedup uses exact `usize ==` line equality. Adjacent lines with the same pattern
  are NOT merged (a false-kept row is cheaper than a silently-dropped real
  finding). See `docs/decisions/2026-06-22_scan_floor_semgrep_dedup.md`.

**Wiring.** `run_scan_tools` is invoked at both audit entry points via a shared
`merge_scan_preview` helper (`lib.rs`): `onboard_audit` (sync) and
`onboard_audit_start` (async job; the preview merges into the report the job
stores, which `onboard_audit_job` serves). The triage table's **Authority** column
has a third tier — `preview` ("Preview · not enforced until wired"), distinct from
the green "Rule · enforced" floor badge and the blue "AI · advisory" badge —
filterable, with `preview` + `preview_tool` added to the CSV export. See
`docs/decisions/2026-06-22_ci_scan_preview_partB.md`.

### Scan-type selector and deterministic progress

**Scan-type selector.** At audit-start the architect picks WHICH passes run. `AuditReq` (both
`/api/onboard/audit` and `/api/onboard/audit/start`) carries `run_ai_review: bool` and
`run_deterministic: bool`, BOTH `#[serde(default = "default_true")]` so an old/omitting client
keeps today's both-scans behavior. `effective_scan_modes(run_ai_review, run_deterministic)`
resolves the pair: if BOTH arrive false it forces both back to true (returns
`(true, true, coerced=true)`) — never a no-op scan (default-both, deliberately not a 4xx, since
both-false is only reachable by a hand-crafted call). `audit_repos` gates each pass on its flag:
`run_ai_review == false` skips the ENTIRE AI review (no carried findings, no `ai_audit::audit_repo`,
no deep tier) — **zero model calls / no tokens** (asserted by
`deterministic_only_runs_floor_and_skips_ai`); `run_deterministic == false` skips the always-on
floor (`audit_files`) AND `merge_scan_preview`. The UI exposes two checkboxes ("AI architectural
review", "Deterministic scans (floor + linters)"), both default ON; the deep-tier toggle is hidden
when AI review is off.

**Deterministic-scan progress.** Only the AI agents previously showed progress during a scan. The
async job (`JobState`, `crates/server/src/jobs.rs`) gained a `deterministic: DetProgress` section
separate from the AI `done`/`total`: `DetProgress { tools: Vec<DetToolProgress>, done, total }`,
each `DetToolProgress { tool, status, findings }` with status `starting | running | done`
(`det_status` constants). `JobStore` drives it: `det_register_tool` (add-if-missing, grows
`total`, idempotent), `det_tool_running`, `det_tool_done(tool, findings)` (increments `done` once,
idempotent). The floor is one tool row; each preview linter is another; `unrouted` collects rules
with no driveable tool. The floor reports progress from `audit_repos`; `run_scan_tools` takes a
`progress: Option<(&JobStore, &str)>` arg that pre-registers every tool (accurate denominator)
then streams each running → done with its findings count; `merge_scan_preview` threads the job
through. Because live progress is only pollable on the async job path, the UI routes a
**deterministic-only** scan (`run_deterministic && !run_ai_review`) through the job path regardless
of the picked batch mode. The `DeterministicProgress` component (`cockpit.rs`) renders ABOVE the
AI agent-activity drawer (overall done/total bar + per-tool rows) — the primary progress view in
deterministic-only mode, where the AI drawer is empty. See
`docs/decisions/2026-06-22_scan_ux_selector_and_det_progress.md`.

**Deep-report export is project-scoped (ROUTES-5).** Each `JobState` carries a `project_id`
(captured from the active project at creation) and a `completed_at_ms` (stamped in `finish`).
`GET /api/projects/:id/deep-report` calls `latest_deep_report(project_id)`, which filters to THAT
project's completed deep jobs and returns the newest by completion time, not an arbitrary job in
`HashMap` order. See `docs/decisions/2026-07-05_routes-correctness.md`.

### Onboarding emits stories; the dev layer does the work

Onboarding never launches a governed dev run. Triage **Process** turns dispositions into
durable artifacts: ignores → baseline waivers; **all tech-debt items → GitHub issues**
(`create_issue`/`create_tech_debt_ticket`), with resolve-now issues titled for dev-engine
pickup. The "wire mechanical rules into CI" step likewise files a GitHub issue
(`onboard_ci_rules` → `create_issue`), not a run. Actually *running* a resolve-now or CI story
through the governed pipeline (the ingest) is Pillar 2. (The old `onboard_fix` endpoint and the
"Fix the audited items" panel — which launched runs from onboarding — were removed.)

**CI-wiring is split by enforcement tier (two separate GitHub issues).** The onboarding
triage UI has two separate "Wire CI rules" buttons — one for mechanical rules, one for
architectural rules. `onboard_ci_rules` (`lib.rs`) files the story with the tier in the
title and body:

- **Mechanical story** — "Wire mechanical (off-the-shelf linter) rules into CI — {repo}".
  Names the linter for each rule. One-sprint implementable; no bespoke checker needed.
- **Architectural story** — "Wire architectural (custom-checker) rules into CI — {repo}".
  Explicit that each rule requires a bespoke checker (script, custom Semgrep rule, AST
  pass, etc.) designed before implementation. Includes a worked example
  (`dependency-cruiser` for API layering).

Both story bodies open with a shared preamble teaching the SSOT manifest model
(`.camerata/checks.toml`, the `[[check]]` schema including version-pinning fields, gate
protection, and how to regenerate the CI workflow). The stories are self-sufficient
implementation guides: a developer or agent picking them up has the complete SSOT model
in the issue body.

See `docs/decisions/2026-06-21_ci_story_tier_split.md` and
`docs/decisions/2026-06-23_ci_gate_story_howto_enrichment.md`.

**CI-wiring targets the repo's canonical check command (serves both layers).** Layer 2
(Camerata's in-loop post-task check during a governed run) and layer 4 (the repo's own CI on
every PR) run the SAME checks — the repo's lint/test commands — differing only in where/when. So
the wiring stories instruct wiring each check into the repo's **canonical check command**
(the lint/test command layer 2 runs) **and** the CI workflow. One wiring covers both: layer 2
picks it up automatically (it runs the repo's lint/test), layer 4 runs the same command on every
PR (catching non-Camerata changes too). See
`docs/decisions/2026-06-22_ci_wiring_both_layers_and_layer2_bootstrap_bypass.md`.

---

## 6a. Finding kinds, the report seal, and the client deliverable

> Status note, 2026-10-11. Every MECHANISM in this section has code and tests behind
> it today. The corpus DATA those mechanisms read is a different matter and is
> actively moving as this is written: rules are being reclassified by `kind`, and a
> corpus-wide audit of the per-option `violates` flags is in progress and has already
> corrected a large number of them. So treat any specific count of rules or flags
> below as a dated snapshot rather than a current fact, and read the TOMLs when an
> exact number matters. The live state of that work is tracked in
> the audit findings tracker and the rule-kind classification notes (both private working
> notes). None of it changes the
> mechanisms described here.
>
> **Division of authority with `docs/RULES_REFERENCE.md`.** That document is the
> authoritative, field-by-field reference for the rule schema: every field, every
> flag, every accepted value, plus the known gotchas and inert fields. This section
> describes the PIPELINE those fields feed and the finding data model that comes out
> of it. Where the two disagree about a rule field, `docs/RULES_REFERENCE.md` is
> right and this section is stale.
>
> **Addendum, 2026-10-13. Two changes to the pipeline's INPUTS, both upstream of
> everything below.** First, `RuleKind` now has FOUR variants, not three: W17 added
> `decision_with_floor` for a rule whose options hold genuinely equal weight AND which
> separately names shapes that are faults under all of them. It permits `violates`
> flags and is denied the no-convention escape. `RUST-DOMAIN-6` is its sole member,
> asserted as an equality. Second, **not every selected rule is scanned any more.**
> `Rule::inspectable` (W16) is required on every corpus rule, and the 26 that
> declare `false` are removed from the selected set BEFORE arming, by
> `inspectable_rules_for_scan` plus a `selected` shadow in `audit_repos`
> (`crates/server/src/onboard.rs:944-961, 1254-1255`). Those rules are still emitted
> into the client's `AGENTS.md`/`CONVENTIONS.md`; they simply acquire no ledger entry,
> so they can never be recorded verified clean, never enter `audited_rule_ids`, and
> never reach the Coverage sheet's "we checked N rules" line. That line's value on a
> TypeScript stack fell from 167 to 145 as a result.

### The five-kind taxonomy

The post-inspection data model used to be binary: a row was a violation or it was
not. The practical consequence was that a codebase which consistently followed the
degenerate form of a requirement reported ZERO findings, because the alternatives
pass picked the option the repo followed, rewrote the rule's effective directive to
match it, and then judged the repo against its own already-adopted defect.
Conformance was perfect. "Consistently incorrect" read as "compliant".

`FindingKind` (`crates/api-types/src/audit.rs`) replaces that premise with five
first-class statements. It is internally tagged on `"kind"` and designed to be
`#[serde(flatten)]`ed into a findings row, so every exported row carries one flat
discriminator plus the variant's own payload fields as siblings:

| Variant | Wire tag | What it asserts | Grain |
|---|---|---|---|
| `Defect` | `defect` | An objective fault at a site. Arises from a `kind = "defect"` rule, from a `decision` / `default_with_exceptions` rule whose decided option is flagged `violates`, or from any deterministic producer whose whole vocabulary is faults (the content floor, external-tool previews, the dependency audit, the architectural checkers, the model's advisory pass). Carries no payload: provenance is already a structured axis on the row. | Per site |
| `Deviation(DeviationKind)` | `deviation` | A consistency violation against the convention the codebase itself predominantly follows. Carries `deviating_sites` (numerator), `assessed_sites` (optional honest denominator), and the observed majority convention as corpus identity (`convention_option_id` + the AUTHORED `convention_label`). | One row per deviating site, with group-level numbers repeated verbatim on each |
| `ConventionObserved(..)` | `convention_observed` | The codebase consistently follows a convention and there are zero violations. Informational, and it SHIPS in the product: the inspection derives the decision set, governance later enforces it. | One row per rule |
| `NoConvention(..)` | `no_convention` | No convention has been adopted; the codebase is inconsistent with no clear majority. Carries the observed per-option split. | Exactly one row per rule, never N |
| `NotAssessed(..)` | `not_assessed` | The rule was armed but could not be evaluated. Closed reason vocabulary (`pass_failed` / `no_files_matched` / `tool_failed` / `model_declined`) plus verbatim detail. An honesty row, structurally distinguishable from "assessed and clean". | One row per rule |

Every count on a `Deviation` is GROUP-level and computed STRUCTURALLY - rows under
the rule plus each row's absorbed merge sites - never model-counted and never
parsed back out of prose. The denominator comes from the recommendation pass's own
structured `sites_total` field and is dropped to `None` when it falls below the
counted numerator, so a nonsense "3 of 2 sites" is unrepresentable rather than
merely unlikely. A renderer with `assessed_sites: None` shows the numerator alone;
it never fabricates a denominator and never prints a bare `0`.

**The honesty rule for an absent kind.** The owning field is
`Option<FindingKind>` with `#[serde(default, flatten)]`, so reports persisted
before the field existed still deserialize (verified: legacy JSON with no `kind`
key, and legacy JSON with an unknown sibling key, both load as `None`). `None` is
**not** a synonym for `Defect`. `KindOnWire` is the exporters' always-present
rendering: a known kind serialises as itself, an absent kind serialises as the
explicit `{"kind": "unspecified"}`. The `kind` key is therefore present on every
exported row, and an unmapped emission path surfaces as a visible gap rather than
being silently counted as an accusation. `UNSPECIFIED_KIND_TAG` is deliberately
not a `FindingKind` variant: no producer may ever emit it.

Every pre-existing emission path was mapped onto a kind explicitly rather than
being allowed to default - the content-rule floor and the reason-less-waiver row to
`Defect`, the dependency audit to `Defect`, external-tool preview rows to `Defect`,
`scan_tools::note_finding` (`scan_tools/routing.rs`, "the tool could not run") to
`NotAssessed { reason: tool_failed }`, and the architectural checkers to `Defect`.

### Where the kinds are produced

`ai_audit.rs` stamps model-reported faults as `Defect` at parse time; a later
`audit_repo` post-pass reclassifies once the per-rule recommendation is known:

- `assign_deviation_kinds` moves every row judged under a multi-option rule's
  decided, non-`violates` option from `Defect` to `Deviation`. Rows under a
  `violates` option stay `Defect` - that is the guard described above.
- `no_convention_findings` synthesises exactly one informational row per rule,
  keyed and deduped so N rows are structurally impossible. The no-convention
  outcome is honoured only for a `Decision`-kind rule with a validated per-option
  breakdown or real evidence; anything else is corrected visibly as a
  hallucinated flag, and the evidence gate still runs first.
- `conventions_observed_findings` ships one row per decided non-`violates` rule
  with zero trace of a violation: no own row, no `also_matches` demotion, no
  absorbed site.
- `run_routed_passes` and `run_routed_passes_batch` (both read `runnable_units`)
  report every armed rule whose routing group matched zero files, and
  `audit_repo` synthesises one `NotAssessed` row each. A rule scoped by
  `applies_to` is reported the same way when no file in the scan matches its
  scope.

Each synthesised emission records its own ADDITION-side ledger stage
(`convention-observed-emission`, `no-convention-emission`,
`not-assessed-emission`), so rows that appear are accounted exactly as rows that
disappear in a merge already are.

### Severity: an authored floor and two ceilings, not just a heuristic

Severity used to be decided by the model, then adjusted by the calibration pass,
then nudged by `ai_audit.rs`'s D5 prose-scanning floor. The corpus had the answer
all along, in prose the pipeline could not read ("high … not an automatic
critical", "capped low (owner directive)"). Three structured bounds now resolve at
the single export choke-point that both exporters already share, so no artifact
can disagree with another:

| Order | Function | Direction | Preconditions |
|---|---|---|---|
| 1 | `normalize_severity` | Fixes casing. An UNRECOGNISED string becomes `"low"`, which is why a typo'd bound is a build failure rather than a no-op | None |
| 2 | `raise_to_rule_min_severity` | Raises to the rule's authored `min_severity`, never lowers | Requires an ACCUSING kind, explicitly present (`Defect` / `Deviation` only), and a real location (not empty path AND line 0). An absent kind is excluded under the standing rule that nothing may silently default to `Defect` |
| 3 | `downgrade_unlocated_above_informational` (C4-R1) | Sends a row with an empty path AND line 0 to `info` | Part of the shared chain (`severity_bounds::bounded_severity`), so the live scan, the PDF/JSON partition and the xlsx/CSV/JSON/`json/inspection.json` partition all apply it (until 2026-10-21 it was PDF-only). The floor declines on an unlocated row at its own precondition, so it cannot inflate one from any position |
| 4 | `clamp_to_rule_max_severity` | Clamps to the rule's authored `max_severity`, never raises | None. It wins over everything upstream, so "no report may exceed it" holds absolutely |
| 5 | `clamp_deviation_severity` | Caps a `Deviation` row at `DEVIATION_DEFAULT_CEILING` (`medium`) unless its rule authors `deviation_ceiling = "high"` | Kind-gated: a `Defect` under the same rule, and a legacy row with no kind, are untouched. It runs after the `max_severity` clamp but can only lower, and a corpus-load gate forbids a `deviation_ceiling` ranking above the same rule's `max_severity`, so the ceiling still binds |

`docs/RULES_REFERENCE.md` section 7 documents this same chain from the
rule-authoring side, including the upstream `ai_audit` passes that run before the
export partition. Where that document and this one disagree about a FIELD, that
document is authoritative.

The default deviation ceiling is `medium` because the cost of inconsistency is
forward drift on future features rather than present risk. The escape hatch is an
authored, per-rule corpus field - an authoring-time judgment about the rule's
decision domain - deliberately NOT a runtime prose-scanning heuristic.

A named single severity in a rule's prose is a **FLOOR**, not a ceiling (ruled by
the owner on 2026-10-11: "Floor, it's the minimum rating"), which is why
`min_severity` exists at all. As of 2026-10-11 the corpus declares 41 floors, 11
ceilings and 36 deviation ceilings, each transcribed from an explicit construction
in the rule's own prose with the quoted sentence left as a comment at the
authoring site, so the provenance is auditable where the value is written. Those
counts move as transcription continues; read the TOMLs rather than this number.
Field semantics live in `docs/RULES_REFERENCE.md`.

Two things about this are worth internalising because both have already bitten:

- **A mechanism with no data is inert, and a green test suite will not tell you.**
  `max_severity`, its clamp, and all four `req_e2_*` unit tests shipped against a
  corpus in which ZERO rules declared a ceiling. Every test passed and the
  feature did nothing. The fix is the anti-inertness gate:
  `rules_declaring_max_severity` / `rules_declaring_min_severity` /
  `rules_declaring_deviation_ceiling` must be NON-empty for the real corpus, so a
  regression to inert fails the build.
- **A typo'd bound does not error and does not no-op.**
  `report_export::normalize_severity`'s fall-through arm maps every unrecognised
  string to `low`. So `max_severity = "critcal"` silently becomes the harshest
  ceiling in the vocabulary and caps every finding of that rule at `low`, while a
  typo'd floor silently evaporates. Both are now corpus-load build failures
  (`rules_with_invalid_severity_ceiling`, `rules_with_invalid_severity_floor`),
  and so is a `deviation_ceiling` ranking above the same rule's `max_severity`,
  which is unreachable by construction.

#### Fix text: code spans and the one parser (#391)

Fix text (a rule's authored remediation and a model-written `fix_specific`) can hold code. One Rust
parser, `report_export::fix_text::segments`, splits the prepared text into prose and code runs. The
PDF template never parses backticks: Rust sends it the runs (`fix_specific_raw` and `fix_raw` are
`serde(skip)`, so the JSON wire contract is unchanged), and `fix_text::plain` (the workbook, the
CSV and `json/inspection.json`) is the same runs joined with the span delimiters dropped. The rules,
all in `segments`:

- CommonMark code spans of one or two backticks: a span closes at the next run of the same length,
  and one space inside each end is stripped. A run of three or more is a fence and prints
  literally, so `` echo `date` `` is code holding `echo` and its inner backticks.
- A bare tagged template (an identifier glued to a backtick, with a body that reads as code, such
  as sql`select 1`) is code with both backticks kept. Adjacent templates join into one run.
- Ambiguity: any other backtick glued to a word character on its outside, a span body with
  unbalanced brackets (quoted brackets, a `[...]` class and bodies with no letter or digit do not
  count), or a closer followed by `$`, `<` or `{` makes the whole text one literal prose run with
  every backtick printed. No pairing heuristics beyond this.
- The PDF card's cut (`first_sentences_raw`) never lands inside code. The literal cut
  (`cut_literal`) is for the fix text path only, is bounded at twice the card cap, and never cuts
  inside the region between a literal text's first and last backtick. Dependency advisories keep
  the plain cut (`first_sentences`).

The fix prompts (`ai_audit/fix_stage.rs`) tell the model to wrap code that holds backticks in a
longer run, and identifier grounding (`find_ungrounded_identifier_in`) reads code spans with the
same parser, so a double-backtick span is grounded like a single one. Tests in
`report_export/fix_text_tests.rs`: `plain_and_segments_agree_on_every_case` (parity over
`backtick_cases`) and `the_parser_changes_no_shipped_fix_text_beyond_the_listed_cases` (every
rule-library remediation and fixture fix text, parsed by the pre-change parser and this one).

#### Model stages in the client report (#584)

Every client export lists each model stage the run used, the model it ran on and its reasoning
effort. One builder,
`report_export::model_stages(&ScanReport) -> ModelStagesJson`, feeds `CoverJson.model_stages` (the
PDF data), `FindingsExport.provenance.model_stages` (`json/inspection.json`) and the workbook's
Start here rows, so the three cannot disagree. It reads only the run's own record and never the
current defaults.

- **The record.** `ScanLedger.model_stages` (`stage_models::RecordedStageModels`) is a client-facing
  copy of the operator telemetry (`StageUsage.models` and `StageUsage.modes` per stage, plus the fix
  stage's standard-fix fallbacks) with no cost, token or timing figure. `onboard.rs` writes it at the
  end of a scan (`from_telemetry`). The group review, the duplicate check and the rule fit judge
  (`rule_fit::judge`, #616) replace their own stage (`absorb`). A recheck's re-asked clone check part adds its calls (`add_calls`), and the app's rescan
  of alternatives (`routes/projects.rs`) adds every stage it ran (`with_later_calls`), so the first
  build's models stay listed. A newer build working on a run saved before the record existed starts a
  `partial` record.
- **Client stages.** The finder is `ScanPass` and `Finder` together (the joint checks across
  repositories are finder turns); every other pipeline `Stage` maps to one client stage. The map
  is an exhaustive match (`ClientStage::of`), so a new `Stage` does not compile until it has a
  place, and `every_pipeline_stage_is_part_of_exactly_one_client_stage` walks `Stage::ALL`, which the
  same macro that declares `Stage` derives, so no stage can be left out of the walk. The rule
  fit judge reads "Rule matching" (PO ruling on #584, 2026-12-01), after the finder; on an older
  run it is read from the run's own `rule_fit` block (its calls and model). A stage with no call is
  left off.
- **Mode.** Each pipeline stage has one mode: `batch` when any of its calls was a Message Batches
  row (backend `api/batch`), else `live` (`stage_mode`). A batch stage's live calls (the prompt cache
  warm call, a live second try) are part of its batch work, because a resumed run skips the warm
  call and its export must equal the uninterrupted run's (`inspect_resume_e2e`). A client stage of
  a batch and a live pipeline stage reads `batch and live`. The per-call counts stay in the operator
  telemetry.
- **Effort (#661).** `StageUsage.efforts` counts each call under the reasoning effort its body
  carried: `stage_telemetry::effort_key_of(stage, model, backend)`. An inspection stage asks for a
  fixed effort (`ai_audit::stage_effort`, never chosen per call); on the `api` and `api/batch`
  backends the key is `camerata_llm::llm::sent_effort(model, stage_effort(stage))`, which runs the
  same two steps every Messages body goes through (`apply_request_effort`, then
  `conform_messages_body`) on an empty body, so it names the conformer's `high` default too. The
  agentic finder's wire sends no request effort, only that default. The CLI takes no effort from
  the request: key `cli_default` ("the Claude CLI's default", PO ruling on #584, 2026-12-01).
  OpenRouter sends none: key `default`. A reply with an empty model id is counted under no effort
  (`call_effort_key`): what its body carried depends on the model. `StageModelRecord.efforts` copies the
  counts (serde default, so an older run loads with none), `add_calls` and `with_later_calls` add
  theirs, and the recheck's re-asked clone check part keys its calls the same way. The report
  names a client stage's efforts (`ModelStageJson.efforts`, lowest first, then `default` and
  `cli_default`; printed as "high reasoning effort", "low and default reasoning effort") only when
  every call that names a model, in each of its pipeline stages, recorded one (`effort_complete`);
  otherwise, and on an older run, it says "effort not recorded" once, never a guessed level (PO
  ruling on #584, 2026-12-01). "Reasoning effort", because the client package's "Effort" is the size
  of a change. A stage on several models at several efforts prints the two lists side by side,
  unpaired ("acme-a and acme-b, low and high reasoning effort"): which model ran at which effort is
  in the operator telemetry only. The Glossary's "Model stages" entry, the last Key term, explains
  the list and names every stage; the before and after test allows exactly that one added term.
  The effort is derived from the stage's effort and the served model when the call returns, inside
  the run, so with a stage effort saved on the project (#673) it is the effort the call was sent at
  (`ai_audit/stage_effort_setting_tests.rs`). Tests:
  `report_export/model_stages_effort_tests.rs`,
  `stage_telemetry/tests.rs` (`each_stage_counts_its_calls_by_the_effort_they_were_sent_at`,
  `the_effort_key_is_the_stage_s_fixed_effort_as_the_wire_sends_it`), `stage_models/tests.rs`,
  `run_store/recheck/tests.rs` and `camerata_llm`'s
  `the_sent_effort_is_the_effort_the_wire_body_carries`.
- **Model names.** An empty model id (a response that did not say which model answered) is dropped;
  a stage left with no named model reads "model and effort not recorded". A CLI backend id carries
  " (requested)" (`stage_telemetry::model_key_of`).
- **The client lock.** A stage with a CLI call is marked `ModelStageJson.cli` (an older run's every
  stage is, when it has CLI model sessions). Client projects run on the API alone, so the release
  gate refuses a client package whose `json/inspection.json` lists such a stage
  (`release_gate::cli_stage_problems`, recorded under the manifest check beside the incomplete run
  refusal, so the README's check list is unchanged); an internal package prints it. Tests:
  `release_gate/cli_stage_tests.rs`.
- **Words.** Every string the list prints passes the #690 retired-word check (the finding detail
  stage reads "Problem detail", the fix text counts problems) and says "called" for a model call
  (`model_stages_rule_matching_tests.rs`).
- **Older runs.** With no record (or a `partial` one), the list comes from that run's
  `ScanProvenance`: the finder and clone check models, rule matching from the `rule_fit` block,
  calibration and group review only when the run's stage telemetry shows their calls, and "model
  and effort not recorded" for the fix text, duplicate check and deep review when the run shows
  they ran. Each named stage reads "effort not recorded". A note says the run predates the record.
- **Carried findings.** An incremental run that carried model findings never says no model was
  called; its note says the carried problems' models are not listed.

Tests: `report_export/model_stages_tests.rs` (the three surfaces agree, mixed and non-default
models, older runs, carried notes, the client text rules, the mode and empty-model rules),
`stage_models/tests.rs`, `run_store/recheck/tests.rs` and `tests/fix_stage_model_e2e.rs`.
`report_export/model_stages_before_after_tests.rs` exports two synthetic saved runs
(`tests/fixtures/model_stages_before_after/saved_runs.json`) and compares them with what the build
before #584 exported (`before_export.json`, made by `model_stages_export_surfaces::export_surfaces`
on that build): the PDF data, `json/inspection.json` and every workbook row are unchanged apart
from the new section and the one "Model stages" Key term (the PDF's Key terms page, two Glossary
rows and the Glossary's row count on Start here). To regenerate the fixture, run that function over
the saved runs on the base build (last made on `feat/audit-report-export` at 6982894a).

### The report seal

`ScanReport::seal()` returns a `SealedReport` - a `Deref`-only newtype over
`ScanReport` with no `DerefMut` and no public mutable accessor. All three exporters
(`report_export::build_report_json`, `xlsx_export::build_workbook`,
`xlsx_export::build_findings_export`) take `&SealedReport`, never `&ScanReport`.

This is a type-level guarantee rather than a convention, and it exists because of a
specific shipped defect. `apply_evidence_gate` used to run INSIDE
`build_report_json`, against a CLONED report which then shadowed that function's
own parameter. The PDF's JSON saw the synthetic rows; `build_workbook` and
`build_findings_export` read the original, un-injected report and never did. The
visible symptom was `json/inspection.json` whose own `summary` described `N+K` rows while
its `findings` array held `N`.

The fix was a POSITION fix, not a logic fix: the evidence gate is now part of the
SCAN pipeline, runs exactly once after every other row-adding pass, and strictly
BEFORE the seal. Every exporter then reads the same already-sealed row set. Because
the type has no mutable path, a future attempt to inject a row into an exporter's
input fails to compile instead of silently reintroducing the divergence. When the
self-measurement harness tried to reintroduce that defect to prove its own
assertion could go red, it could not - both sides simply agreed, which is itself
evidence the seal holds.

`seal()` must be called as the LAST step of a scan pipeline. The exact ordering of
the row-adding passes is documented on `ScanReport::seal`'s own doc comment and is
observable at the call sites in `lib.rs`'s `onboard_audit` / `onboard_audit_start`
and `camerata-cli`'s `run_inspect_with_key_presence`.

One more pre-seal gate runs alongside the evidence gate:
`apply_sites_vs_rows_check` reconciles, for every rule whose rows carry a
`Deviation` payload, the group-level `deviating_sites` numerator against the sites
actually represented at export (rows under the rule plus absorbed
`also_locations`). A shortfall becomes ONE held, needs-review row stating both
numbers, accounted as its own `sites-vs-rows-gate` ledger stage. It is idempotent,
and it is deliberately never an aborted export: a shortfall is disclosed, not
refused.

### The client deliverable

`camerata inspect` runs the whole pipeline in-process - no BFF, no cockpit - and
writes the same product-export ZIP the UI's export button produces:

```
cargo run -p camerata -- inspect --repo <PATH> --export <OUT.zip>
```

Every flag, with its default, is in section 6i (updated 2026-11-18; the list that stood here
stopped at 2026-10 and missed the client, finder, group review, resume and several model flags).
The stage by stage order of a run is section 6d. The pre-flight estimate, the spend limit and the
cost arithmetic are described in "Token efficiency: switches, cost arithmetic, estimate and spend
limit" below and in section 6j.

#### Token efficiency: switches, cost arithmetic, estimate and spend limit

`SPIKE_TOKEN_EFFICIENCY_RESULTS.md` ranks the savings; this is how the product
exposes them. Everything here is operator-side. None of it changes what a scan
finds, and none of it puts a cost figure in the client export.

**Per-measure switches** (`crates/server/src/efficiency.rs`). One
`EfficiencyConfig`, one boolean per built measure, default ON. A later measure adds
one line to the `efficiency_measures!` list and reads
`meter.efficiency().<name>` at its code path.

| Name | Measure | When off |
|---|---|---|
| `warm_schedule` | rank 3: a chunk's first pass warms the prompt cache before its siblings start | every pass is dispatched as soon as a slot is free (`warm_schedule::run_unscheduled`) |
| `label_after_prefix` | rank 3: the group label stays out of the cached prefix | the label leads the digest segment again (`build_pass_prompt_with`) |
| `batch_long_cache` | rank 3: batch items ask for the 1-hour cache | they ask for the 5-minute cache |
| `result_cache` | rank 5: unchanged files reuse the previous scan's AI findings | a full AI re-scan, like `--full` |
| `truncation_retry` | rank 6: a reply cut off at the output limit is retried once | the cut-off reply is used as it came |
| `fix_prefilter` | rank 6: findings with no code context skip the fix model when the rule has an authored fix | they go to the fix model |
| `fix_on_haiku` | rank 10: with no fix model set, the fix stage runs on `claude-haiku-5-5` at effort `low` | the fix stage runs on the calibration model, else the scan model, with no effort sent (the pre-rank-10 request) |
| `terse_output` | rank 4: scan passes write a one-sentence `detail` and no `proposed_rules` (the advisory pass keeps them); the full `detail` is regenerated for the findings that survive the first merge | the scan prompts and the pipeline are exactly what they were before rank 4 |
| `batch_default` | rank 2: on the API backend a scan with no forced mode runs as a Message Batch; failed items are resubmitted once; a cut-off item gets the truncation retry; 15 rules per item; the batch cache TTL by the price arithmetic (see "Scan modes") | batch is opt-in and runs exactly as before rank 2: one submission, all rules per item, the rank-3 TTL, no resubmission and no truncation retry (a failed batch item is still disclosed as a failed pass) |
| `applies_to_routing` | rank 7: a rule that declares `applies_to` is sent only with the files it can apply to; batch mode is routed like real-time | `applies_to` is ignored, real-time routes by rule-id language prefix only, and batch mode is the old single unrouted batch (every rule with every file) |
| `candidates_prefilter` | rank 8: a rule that declares `candidates` is sent only the sites its locator finds in a chunk, with 8 lines of context, plus the repo map | `candidates` is ignored entirely; every prompt is the rank-7 prompt |
| `batch_warm` | #240: a batch submission with two or more cache-marked items, on the 1 hour cache, sends the first one in real time with exactly the batch item's request body and waits for its reply before the rest are submitted, so the rest read the shared prompt prefix from the cache; one warm call per distinct cached prefix per run (follow rounds, later windows and later stage calls do not repeat it); skipped for a stage once a warm reply or the warmed batch's rows show no cache use; a credit or sign-in refusal of the warm call stops the stage without submitting | the whole submission is sent at once |

Set with `CAMERATA_EFFICIENCY=name=off,other=off` or `camerata inspect --efficiency
name=off` (repeatable; the flag wins). An unknown name or a malformed entry is an
error, never ignored: a typo that leaves a measure on while the operator believes it
is off would defeat the switch. The server's own scans read the environment variable
only (a bad value is logged and every measure stays on). The resolved set is
recorded on the operator ledger (`ScanLedger::efficiency`), carried in the per-stage
telemetry snapshot and printed above its table, and printed in the `camerata inspect`
summary, so any two runs can be compared knowing what differed. The key rank 5 fix
(the AI findings are keyed by model, prompt version and rule wording) is a
correctness fix, not a switch.

**Rule routing and `applies_to`** (`crates/server/src/scan_routing.rs`,
`crates/rules/src/applies_to.rs`). The rule router sends each rule only with the
files it can apply to. Two sources of scope, both decided per FILE before
chunking (a group's files are re-chunked on their own, so a chunk only holds
files its rules can apply to):

- the rule id's language prefix (`RUST-`, `REACT-`, ...): always on;
- the rule's declared `applies_to` in its TOML, honoured only with
  `applies_to_routing` on: `applies_to = { paths = ["**/*.sql"], languages =
  ["rust"], contains_any = ["create policy"] }`. `paths` are repo-relative globs
  (`*` inside one segment, a whole `**` segment; nothing else is accepted),
  `languages` come from the closed list
  `camerata_rules::applies_to::ROUTING_LANGUAGES`, and `contains_any` are
  case-insensitive substrings: a file whose text contains one is in scope
  whatever its path (this is how a rule about SQL statements still reaches SQL
  embedded in a TypeScript, Python or Ruby migration; the router reads file text
  the scan already holds). A file is in scope when it matches ANY listed glob
  (case-insensitive), is in ANY listed language, or contains ANY marker, and a
  file whose language cannot be determined counts as in scope for the language
  part: an unknown or ambiguous attribute SENDS the rule. A rule with both an id
  prefix and `applies_to` needs both to hold. Absent `applies_to` means every
  file, so unscoped rules behave exactly as before.

Validation is at corpus load and is loud: an unknown language, an unknown key,
an empty scope, or a glob using unsupported syntax (`?`, `[..]`, `{..}`, `!`, an
absolute or `..` path) fails that rule's file (`RulesError::TomlParse`), never a
scope that silently matches nothing. `applies_to` is part of `Rule::content_hash`,
so scoping a rule is a revision of it (version bump, `camerata corpus lock`).

`AuditRule { id, directive, applies_to }` is the rule metadata `audit_repo`,
`plan_routes` and `run_routed_passes` pass around (not `(id, directive)` pairs),
so a further per-rule routing field is one more field on it. Rules in the same
scope share a group. `routed_units` turns the plan into the units that run and is
the ONE place that decides which (chunk, rule) pairs a scan sends: the real-time
path (`run_routed_passes`), the batch path (`run_routed_passes_batch`, one Message
Batch per route group, submitted in turn so the spend cap sees earlier groups'
cost; with the switch OFF, `batch_units` returns the old single unrouted batch, so
OFF isolates routing completely) and the routing telemetry all read it. A group
that matches no file is not dropped: its rules come back as `NotAssessed` rows,
unless the full repo (`map_files`; on an incremental scan `files` is only the
changed files) has a file in the rule's scope. The ledger records such a rule as
not run, with the reason, never as fired or run clean
(`split_fired_and_not_assessed`). The incremental-scan cache key
(`rules_fingerprint_with_content`) includes each rule's corpus content hash, so
editing a rule (its scope included) forces a full rescan. The advisory "flag novel
issues" pass is disabled in a scoped group only when a cross-cutting `All` group
also runs; when every selected rule is scoped, each scoped group keeps it, and the
rare duplicate (two declared scopes overlapping on a file) collapses in the
cross-chunk dedup and location merge.

Telemetry: the per-stage table prints `rule routing: N of M (chunk, rule) pairs
not sent`, where M is every rule with every chunk and N is what routing (id
prefix, plus `applies_to` when on) did not send; compare a run with
`--efficiency applies_to_routing=off` to see the saving `applies_to` itself buys.
It is operator-only, like the rest of the table. The corpus rules that declare
`applies_to` are pinned by `crates/server/tests/applies_to_corpus.rs`: adding a
scope to another rule fails that test until the rule is reviewed.

**Candidate prefilter and `candidates`** (`crates/server/src/ai_audit/candidate_passes.rs`,
`crates/checks/src/candidates.rs`, `crates/rules/src/candidates.rs`). Routing decides
which files a rule is sent; `candidates` decides what a chunk of those files looks
like to it. A rule declares a deterministic locator, `candidates = { locator =
"sql_routines" }`, from the closed list `camerata_rules::CANDIDATE_LOCATORS`
(`sql_routines`, `sql_policies`, `sql_policies_routines_and_views`, `sql_tables`). Each
locator is a statement filter over the SQL statement splitter the Supabase checkers
use (`supabase::splitter`), so a site is a whole top-level statement (a function
arrives with its whole dollar-quoted body), and the filter is a keyword mention, not
a judgment, so it is wide. What each one selects:

- `sql_routines`: any statement that mentions a `FUNCTION`, `PROCEDURE` or `ROUTINE`
  (create, alter, drop, comment, grant, revoke, default privileges, a trigger's
  `EXECUTE FUNCTION`), and every `DO` block;
- `sql_policies`: any statement that mentions a `POLICY` or `POLICIES`;
- `sql_policies_routines_and_views`: both of those plus any statement that mentions a
  `VIEW` (a policy reads a claim through a view as readily as through a function);
- `sql_tables`: any statement that mentions a `TABLE`, `TYPE`, `DOMAIN` or `VIEW`, plus
  any `INTO` outside an `INSERT` or `MERGE` (`SELECT ... INTO new_table` creates a
  table with none of those words). Not selected: a column definition list in a
  query's `FROM` clause (`... AS t(col timestamp)`) in a plain `SELECT`, and a cast in
  a plain `SELECT` or `INSERT ... SELECT`. Neither declares a column of the schema.

Each locator's shapes, and the shapes it must not select, are tables in
`crates/checks/src/candidates.rs`; a new way a rule's subject can be written is a new
line there. A backslash directly before a quote outside an `E'...'` string is
ambiguous (its meaning depends on `standard_conforming_strings`), so the strict
splitter rejects the file and the rule gets whole files; inside `E'...'` the escape is
honoured. With `candidates_prefilter` on, per (chunk, locator):

- every file parses and has sites: the rule leaves the chunk's whole-file prompt and
  gets a candidate prompt (`pass[...] candidates[<locator>]`): the repo map, then each
  site with 8 lines of context and the file's real line numbers, then every file the
  locator does not read (any non-`.sql` file, e.g. `supabase/config.toml`) in full.
  The advisory pass never runs on it;
- the locator errors, panics, takes longer than 20s, the chunk holds more than 8 MiB of
  text, or a `.sql` file does not parse (a string, quoted identifier, dollar quote or
  block comment open at end of file, or an ambiguous backslash,
  `split_statements_strict`): the rule stays in the chunk's whole-file prompt, which
  is exactly the switch-off prompt (a chunk narrowed for one rule and not another
  sends each its own prompt), and the fallback is recorded and printed. A chunk over
  the size cap is never handed to the locator; at the time limit the scan raises a
  cancel flag that the splitter polls every few thousand characters, so the blocking
  thread stops rather than running to the end of the file;
- the candidate section would be more than half the whole digest (a chunk mostly of
  files the locator cannot read): the rule stays in the whole-file prompt;
- every file was read and none has a site: no pass is sent for the rule there.

Rules sharing a locator share one candidate prompt per chunk. A chunk whose every
rule was narrowed still gets its whole-file advisory pass when its group runs
advisory. That pass reads the whole chunk, so in a group that runs advisory the
whole-file prompt is still sent and each narrowed locator ADDS an excerpt prompt: the
scan costs more than it did without `candidates` unless taking the rule out of the
whole-file prompt drops a whole rule batch (15 rules) from it. The saving is real for
a group that does not run advisory (a scoped group beside an `All` group, which is
where the shipped rules sit) or a rule batch that empties. Read the per-stage token
rows, not the digest-byte line, for the net. `plan_pass_sets` is the one planner;
`run_routed_passes` and `run_routed_passes_batch` both run its pass sets, so real-time and batch mode send
the same prompts. Validation is at corpus load (unknown locator or key: the rule's
file fails), and `candidates` is part of `Rule::content_hash`. The rules that
declare it are pinned, each with a synthetic violating fixture whose violating line
its locator must return, by `crates/server/tests/candidates_corpus.rs`, along with
the other ways the same subject is written (a column type declared by a cast in a
view or by `SELECT ... INTO`, a claim read through a view a policy selects from).

Telemetry: the per-stage table prints `candidate prefilter: N rules, X of Y digest
bytes not sent`, then one line per rule (chunks narrowed, without sites, not
narrowed, fallen back; bytes saved) and one line per fallback naming the repo,
group, chunk, locator and reason. Operator-only. The bytes are what each rule's
prompts no longer carry; the bill falls when a group loses a whole rule-batch
(real-time mode, 15 rules per batch), so read the per-stage token rows alongside
them.

The controls travel on the run's `UsageMeter` (`UsageMeter::with_controls`), which
every model-calling stage already receives, so no stage signature grew. The
`audit_repos*` entry points keep their signatures and read the environment; the
`*_controlled` variants take an explicit `RunControls`.

**Fix stage model and effort** (rank 10, `crates/server/src/ai_audit.rs`). The fix
stage writes one concrete fix per finding, and every fix it writes is re-checked
(identifier grounding, non-contradiction, no methodology leak) before it ships, so it
is the stage where a cheaper model risks the least. Its model is decided in one place,
`ai_audit::resolve_fix_model`, in this order:

1. an explicit fix model: the project's `fix` step model (`StepModels::fix`, set from
   the desktop app's helper-agent model list or `POST /api/projects/:id/step-models`
   with `step: "fix"`) or `camerata inspect --fix-model`. It travels on
   `RunControls::fix_model`. Blank means unset;
2. with `fix_on_haiku` on (the default): `FIX_STAGE_HAIKU_MODEL` (`claude-haiku-5-5`,
   defined in `camerata-api-types` beside `DEFAULT_MODEL`; the cockpit hint and the
   `--fix-model` help print its display name derived from that constant);
3. with it off: `calibration_model.or(model)`, exactly the pre-rank-10 choice.

Unlike the other steps, `StepModels::fix` is empty on a new project and a model
profile never sets it: a seeded model id would read as an explicit choice and silently
override the switch. The spend-limit check (`models_the_run_will_use`) resolves the
fix model through the same function, so the model checked for a price is the model
called. `claude-haiku-5-5` is priced in the model registry, so a spend-limited run with
no explicit fix model is admitted and its fix spend is counted at Haiku 5.5 rates.

The model is a parameter of `generate_fix_specifics` and `run_fix_specifics_round`
(`fix_model`), never read from the environment inside them. **Effort:** Haiku 5.5
thinks adaptively at effort `medium` unless the request says otherwise, so the fix
call sets `output_config.effort` explicitly: `FIX_STAGE_EFFORT` = `low`. The task is
narrow and bounded by the evidence in the prompt, and the self-check plus the
bounded retries catch a weak answer, so the lowest effort is the starting point; raise
it only if the live sweep's give-up rate or fix-quality sample says the fixes need
more. One rule (`ai_audit::fix_effort`): the fix call uses `low` on every fix model,
because the effort belongs to the stage and not to the model (see "Effort per stage"
below). `LlmRequest::effort`
is written into `output_config.effort` by `apply_request_effort` BEFORE
`conform_messages_body`, which keeps a caller-chosen effort and only fills the model's
default (`high` on Opus 5.5 and Haiku 5.5) when none is present. The setting reaches the
wire only for a model that takes one (`model_registry::accepts_effort`: the 5.x line).
Both the real-time body
(`messages_request_body`) and the Message Batches item (`build_batch_item`) take it
through that one helper; the CLI backend does not send it. The no-code pre-filter
(`fix_prefilter`) and the scan's truncation retry are unchanged on the Haiku path.

**Effort per stage, output caps, streaming and the spend limit's reserve** (retry fixes
F2, `docs/audits/2026-10-29_retry-diagnosis.md` in camerata-internal). Four rules, each
with its tests in `crates/server/src/ai_audit/output_caps_tests.rs`:

1. *Effort belongs to the stage.* The scan keeps `high` (its judgment is the product and
   is never lowered without an answer-key comparison); detail regeneration, calibration
   and alternatives ask for `medium`; the fix stage asks for `low`. The registry's
   per-model default (`EffortPolicy::SetHigh` on Opus 5.5 and Haiku 5.5) only fills a
   request that names no effort, so the choice holds on every model.
2. *A cap covers the work plus the thinking.* The 5.x models think before they write and
   the thinking counts against `max_tokens`. `camerata_ui_core::scan::output_cap_tokens`
   is `2 x the stage's text budget + thinking allowance`, within a floor of 4,096 and a
   runaway ceiling of 64,000 (the transport clamps again to the model's own limit). The
   allowance is 12,000 tokens at `high`, 4,000 at `medium` and 2,000 at `low`, measured
   from the stored replies of the two efficiency runs (output tokens billed minus the
   reply text: Haiku 5.5's scan replies thought 5,154 tokens on average and 7,218 at the
   90th percentile; its detail replies 865 and at most 2,402; its fix replies, already at
   `low`, 382 and at most 2,973). The API bills what a reply generates, so a generous cap
   costs nothing on a reply that finishes; a tight one turns a long reply into a cut-off
   and a second payment.
3. *The API leg streams.* `Llm::complete_api_streaming` sends `stream: true` and reads
   the server-sent events under the idle window (`CAMERATA_LLM_IDLE_SECS`, 120 seconds)
   instead of a fixed 600-second total; the same window bounds the wait for the response
   headers. Text that arrived before a late failure is kept as a reply cut off at the limit
   (billed at the request's cap, the most it could have generated); a stall with nothing
   delivered is a Transport failure retried once. Because a 5.x model's thinking phase
   sends nothing down the stream under the API's default display, the streamed body asks
   for `thinking: {type: "adaptive", display: "summarized"}`: the summary deltas are
   progress the idle window sees (they are never stored or shown; only text deltas are
   kept), so a long think is not mistaken for a stall and paid for twice. The truncation
   retry stays for a true runaway, raises the cap, and is not sent when the cap is already
   at the ceiling.
4. *The spend limit reserves what a request may cost.* Admission uses
   `spent + in_flight x reserve < limit` where the reserve is the larger of the most any
   call has cost and the most any request built so far could cost (its input at the full
   rate plus `max_tokens` at the output rate, `ai_audit::request_ceiling_usd`). The
   overshoot is therefore at most one request's ceiling, whatever the cap. With no limit
   set nothing is reserved or refused, and a real inspection runs with no limit unless the
   operator sets one (the command line has no default, and the cockpit's field opens blank).

A calibration reply cut off at its cap is salvaged: the verdicts written out in full are
kept and only the unanswered findings are asked again, once. ONE run estimate exists
(`camerata_ui_core::scan::estimate_run_cost_bounds`): it counts the fix stage, the clone
judge, the routing groups, the alternatives digest re-send and a per-model output scale.
The command line's pre-flight, the cockpit's cost readout
(`cockpit_run_estimate`, with each repo as one routing group because the cockpit has no
file list to route, and without the clone judge) and the batch gate's fallback projection
(`ai_audit::batch_estimate_usd`) all price from it.

**Structured replies** (retry fixes F3, `crates/server/src/ai_audit/reply_schemas.rs`).
Every JSON stage (scan, alternatives, calibration, detail, fix) sends a JSON Schema as
`output_config.format` on the API backend, to a model the registry says accepts one
(`model_registry::accepts_structured_output`: every Claude model of the catalog), so a
reply's shape and field types cannot be wrong. The Anthropic structured-outputs page says
the grammar constrains the final answer only, so it works with the streamed leg, the
adaptive thinking the 5.x models are asked for, the effort setting and the Message Batches
API; the schemas keep to its limits (closed objects, no length or range constraints, at most
24 optional properties), checked by a test. The CLI backend, OpenRouter and a model without
structured output never see the schema and reply as they always did, so every stage keeps its
tolerant parser (first `{` to last `}`, salvage of a cut-off reply) as the fallback. The
schema is part of the request's identity (the run store's request key), and each stored
call carries `output_path`: `schema` when the reply was produced under the schema,
`tolerant` when the request carried one the backend or model could not take. The API caches
a prompt per schema, so the stages that send a cached digest (scan, alternatives) use one
schema for every request of a run; calibration, detail and fix, which send no cached prefix,
name the ids of their batch in the schema. An array cannot make a reply cover every id (the
API allows `minItems` of 0 or 1 only), so the detail reply is an OBJECT with one required
property per id of the batch (defect D4): a reply that answers 1 of 4 findings is a shape the
decoder cannot produce. The size is the batch's (ten ids, ten required properties, none
optional), inside the limits above; a test checks 25 ids too. The fix reply stays an array
whose ids are optional, because the prompt lets the model leave out a fix it cannot ground.

*Ids Camerata knows are never echoed.* The detail reply is
`{"details":{"<id>":{"why","fix_direction"}}}`, keyed by the opaque id (the array form
`{"details":[{"id",...}]}` a backend that never saw the schema may send is still read, and a
keyed reply cut off at the output limit is salvaged member by member,
`ai_audit::complete_keyed_objects`): the finding's path and line are attached by Camerata from the finding, so the reply no
longer echoes them (an echo from a backend that never saw the schema is ignored, and the
old "wrong place" rejection is gone; `DetailRejections::mismatch` stays in the ledger as a
zero so older ledgers read). The fix stage moved from the batch position to the same kind
of opaque id: each fix block opens `[a1b2c3] rule ...`, the reply is
`{"fixes":[{"id","fix"}]}`, and the schema's `id` is an enum of the batch's ids. A finding
keeps its id across rounds (it hashes the finding's place in the run, not its place in the
batch), and a position is no address, so a reply numbered from 0 or 1 lands on no finding.
Prompt schema version 5 (4 for the ids, 5 for the keyed detail reply and the D2 fix prompt).

*The prompt says what the check requires.* Each detail block carries a `Names to keep:`
line (`detail_regen::names_to_keep`: every path or identifier the one-sentence statement
names, a compound such as `audit_log.action` as its parts) and the acceptance check reads
the same function, so the sentence and the check cannot differ. Each fix block ends with a
`Names you may use:` line (`fix_names_available`: the file-like words and chosen-shaped
identifiers of the evidence the grounding check looks a name up in); anything else is
introduced as a new name in plain words.

*`why` and `fix_direction`.* Each detail entry is `{"why","fix_direction"}` under its id. The text
that is written is the two joined with a space (a test pins that a client reads exactly
what one `detail` field of the same words gave), the named-token check reads the joined
text, and the exploit-precondition check reads `why` alone, so a fix direction that says
what the fix needs ("make sure the endpoint requires a session") is no longer mistaken for
a condition on the problem. A reply with a single `detail` field (a backend that never saw
the schema) is still read by sentence (`precondition_scope`). The fix stage sees the fix
direction as part of the finding's `Detail:` in its evidence; it has no separate input.

*The precondition check names exploit preconditions.* With `why` its own field, the detail
acceptance check no longer fires on every bare "depends on" or "requires": a sentence of
`why` is an invented precondition when it carries one of the shared phrases AND is about
exploitation (`detail_regen::why_makes_exploit_precondition`: an attacker, who must be logged
in or hold a valid session or token, what must be enabled). "Depends on the runtime's
locale" and "requires a trailing slash" now pass; "exploitation requires a valid session
cookie" and "an attacker must be logged in" are still turned down. Calibration's own guard
(`mentions_exploit_precondition`, which blocks an upward move when the written text holds
any of the phrases) is unchanged and still reads the written text.

*A requirement the code shown makes itself is not a precondition (R1-1 a).* A reply that
restates the policy in the code ("messages_select only requires auth.role() = 'authenticated',
so any signed-in user can read ...") was turned down as an invented precondition on the hearth
run. A "requires" whose object (the rest of the clause up to a comma or "so") appears
verbatim in the code or excerpts the model was shown is now removed before the check reads the
text (`detail_regen::without_restated_requirements`, objects shorter than six characters never
count), and the backticked-construct exemption applies to the `why` field too (`why_scope`).
A requirement that is not in the code shown is still an invented precondition.

*A retry says why (R1-1 b).* From round two, a finding's block ends with "Your previous answer
was turned down because: <reason>." (the reason of its latest rejection, secrets redacted), so a
retry is never an identical prompt. Round one is unchanged.

*A finding the check keeps turning down still completes (R1-1 c).* When the model ANSWERED a
finding in every attempt and the only rejection was the invented-precondition check, the stage
ran: the scan's own statement (already the finding's detail) ships as the detail, plus the
reply's fix direction when it was a split reply (`why`, `fix_direction`) and the direction
passes the same precondition reading, with no `[detail incomplete]` marker and no failed part.
One policy for split and single-`detail` replies alike; the rejected explanation never ships. The finding is marked in two `captures` keys
(`report_export::DETAIL_SOURCE_CAPTURE` = `scan`, `DETAIL_REJECTION_CAPTURE` = the reason; never
read by an exporter) and the operator's failure report lists it under "Scan statements shipped as
the detail" (`detail_fallbacks` in `failures.json`), as D8 does for fixes. Work that never ran
stays incomplete and resumable: a last attempt that failed in transport, a spend limit or outage
stop, an attempt turned down by another check (a dropped name), or a round in which the finding
got no usable answer (left out, cut off, a stray or duplicated id).

*A resume asks a wholly rejected reply again (R1-1 d).* The run store used to replay a fix or
detail reply every entry of which the stage had turned down, on the idea that the stage's next
round changes the request. That does not hold for the last round: the hearth resume printed "84
model call(s) stored and not sent again; 0 to send again" and failed identically.
`journal::replays_on_resume` now replays a `done` reply (including one only part of which was
turned down, so the accepted entries cost nothing) and, for the fix and detail stages, an
`unusable` one (its next round splits the batch and was stored); a `rejected` reply is asked
again, for every stage, and `ResumeEstimate` counts it under "to send again". Together with the
reason line of (b) the retry for a turned-down finding is a changed request. A last-round
`unusable` reply of one finding still replays (nothing smaller to split to). Rounds two and three
for a finding already alone in its batch are the same request when the reason repeats, so they
share a request key and the estimate counts both stored replies.

*The fix checker knows the repository.* A fix's names were grounded only in the finding's
own evidence (its path, snippet, detail, captures and a 17-line window), so real names just
outside it (`actor_id`, `bucket_id`, `tsconfig.json`, `.env.example`) were rejected, about 28
of 185 fixes in the Sonnet run. `RepoNames` (built once per repo from the file set the stage
holds) now backs the check: a path-like name is grounded when it is a file or directory of
the set (exact, a trailing part of a path, a dotfile read with or without its dot) or is
written in some file; any other name is grounded when every identifier word in it is one the
repository spells. A name found nowhere in the repository (a constraint name nobody wrote,
a proposed file) is still rejected, and the retry's feedback says the name is neither in the
evidence nor anywhere in the repository. `stored_replay_tests` (ignored; set
`CAMERATA_STORED_RUNS`) replays the stored fix replies of the two efficiency runs against a
repository rebuilt from their scan calls' paths and quoted code, and asserts that
`billing_accounts_user_id_fkey` and `app/api/charge/route.ts` are still flagged.

*Standard names are not inventions (D3).* The grounding check refused `Number.isSafeInteger`,
`crypto.randomUUID` and the ESLint rule `react-hooks/rules-of-hooks`, names that are in no
repository and in every one. `fix_standard_names` holds EXACT lists, not prefixes: the standard
members of the JavaScript, Web and Node namespaces (`Number`, `Math`, `JSON`, `Object`,
`Promise`, `crypto`, `crypto.subtle`, `window`, `document`, `Buffer` and others, also reached
through `globalThis.` or `window.`), the standard bare names (`URLSearchParams`, `randomUUID`),
and the rule names of ESLint core and of the `react-hooks`, `react`, `jsx-a11y`, `import`,
`security`, `@next/next` and `@typescript-eslint` plugins. `Number.toCents`, `crypto.makeToken`,
`react-hooks/hook-order-checker` and `process.env.SOME_SECRET` are still refused.

*Platform environment variables are standard names (D7).* hearth gave up on a finding (and so the
whole run was incomplete, exit 6) because the model wrote `process.env.TZ` to pin a test's
timezone: unquoted, the grounding check read it as a file name (stem `process.env`, extension
`TZ`) found in neither the evidence nor the repository, on every round. `fix_standard_names` now
holds a short exact list of variables the operating system or Node defines (`TZ`, `NODE_ENV`,
`NODE_OPTIONS`, `PATH`, `HOME`, `CI`, `LANG` and a few more), accepted as `process.env.NAME` however
they are written; an application's own variable is still a name to ground.

*The fix stage asks only about faults (D2).* A row of an informational kind
(`FindingKind::is_informational`: convention observed, no convention, not assessed) has no
defect to fix. The fix prompt tells the model to omit an id it cannot ground, and the stage
counted the omission as a failure, asked again in every round and ended in a failed part, so
those rows are now left out of `generate_fix_specifics` (no call, no failed part, `fix_specific`
stays empty; the rule's generic remediation still shows in the `fix` column). The prompt says an
omitted id is asked about once more in a smaller request and then gets the rule's own fix.

*A junk finding never reaches an export (D1).* A scan reply once held a row with rule
`JAVASCRIPT-TYPESRIPT-PLACEHOLDER`, title `placeholder`, code and detail `x`. Calibration and the
detail step both said to discard it, calibration never drops a row, and it shipped. Three layers
read one definition, `junk_finding`: (1) `parse_ai_findings` refuses a row whose rule is not
adopted and whose code and detail are both blank or placeholder, whose title is a placeholder
word or whose rule id has a `PLACEHOLDER` word (an adopted-rule row only when all three texts
are blank or placeholder); the count and the places go to the operator log only. (2) After
calibration, `drop_discarded_invented_rows` removes a model-invented (`AI-`) row whose own
explanation says to discard it or whose headline or rule id is a placeholder, and the removal
is a disposition of the `ai-calibration` ledger stage (`discarded_placeholder_row`), so the row
accounting still reconciles; no adopted-rule row is ever removed by its prose. (3) The release
gate's `finding content` check refuses a package whose `json/inspection.json` still holds one. The rule
id enum in the scan schema was considered and not done: a batch holds over a hundred rules, and
a genuinely new rule needs a free name (the schema is also one cached prefix for every pass).

*The alternatives digest is a cached prefix.* The stage re-sent the whole file digest (25k
to 40k input tokens) uncached with every rule batch. Its prompt is now the repo map and the
digest, then the batch's rules, with cache breakpoints (`alternatives_cache_breakpoints`):
after the digest when the stage sends more than one rule batch, after the repo map when it
asks about more than one file-chunk digest, none when one request over one digest repeats
nothing. The system prompt and the response schema are the same on every request of the
stage, so the prefix is one cache entry. The pre-flight estimate still prices the digest
re-send at the full input rate, so it is an upper bound for a run with several rule batches.

**Fix telemetry** (operator only). Every stage's `StageUsage::models` counts calls per
model id, so the table prints `fix model: claude-haiku-5-5 x12` under the stage rows.
The API backend reports the model that served each call; the CLI backend does not (its
response carries the id it was asked for), so CLI calls are keyed `<id> (requested)`
and the table reads `fix model: claude-haiku-5-5 (requested) x12`. `StageTelemetry::fix_outcome`
(`FixOutcome`) is tallied per finding and summed over every repo in the run:
`sent_to_model` (findings a call was actually made for; a finding the spend limit
refused every batch for is not counted), `answered` (of those, findings that received
at least one parsed response), `gave_up` (of the answered, findings with no fix that
passed the self-check after every retry, so the rule's authored remediation shipped
instead), `cap_stopped` and `transport_failed` (findings left without a fix and never
answered: stopped by the spend limit, or every call failed in transport), and
`authored_without_model` (the pre-filter's count). The give-up rate is `gave_up /
answered`, so a stage cut short by the limit or by a flaky network does not read as a
quality signal about the model. The table prints `fix give-up rate: 7.5% (3 of 40
answered by the fix model; 2 not answered: 1 stopped by the spend limit, 1 failed in
transport; ...)`. Both are on the operator ledger, never in the client export.

**Cost arithmetic** (`camerata_llm::llm::compute_cost_usd`, the one function every
dollar figure comes from: the printed cost, the telemetry, the spend limit). The
caller states how the call was billed (`PriceBasis { batch, cache_ttl }`) and the
function applies the published ratios: cache read 0.1x input, cache write 1.25x
(5-minute TTL) or 2x (1-hour TTL), and a Message Batch item 0.5x on everything.
Real-time calls use `CacheTtl::from_env()`, the TTL the request carried; batch rows
are priced at the TTL their submission asked for (rank 2's TTL rule under "Scan
modes"; `BATCH_CACHE_TTL` with `batch_default` off, 5 minutes with `batch_long_cache`
off). Per-model cache-read prices are a later change to the
model registry; the 0.1x here is the default.

**Pre-flight estimate** (`camerata inspect`, before the first model call). The
arithmetic is `camerata_ui_core::scan::estimate_audit_cost`, the cockpit's
estimator; there is no second one. `camerata_server::preflight` gathers the facts
it needs with the scan's own functions (the same file collection, the same rule
selection and alternatives join). On the API backend the exact input size of one
representative scan pass is counted through `count_tokens` (free, not billed), built
by the same `representative_scan_sample` the batch path samples with. With
`terse_output` on, the estimate adds the detail regeneration step
(`camerata_ui_core::scan::regeneration_expected`): the findings are sized from the
scan's output, and the step is priced as the usual run (10 findings to a call, 450 output
tokens per finding, every finding back in the first round), in real time with no batch
discount. The ceiling (`regeneration_estimate`: every round on every finding at the request
cap) is carried beside it (`estimate_audit_cost_bounds`) and printed as "at most"; it warns,
it never refuses. The batch spend-limit gate's fallback estimate and the hint
`camerata inspect` hands the meter use the expected figure. `applies_to` routing is NOT modelled: it
only ever sends fewer (chunk, rule) pairs, so leaving it out keeps the estimate an
over-estimate, the safe side. The output
states it is an estimate and gives its basis; an unpriced model prints "unavailable"
rather than $0; a run that will make no model call (the compliance gate blocked the
AI review) prints none.

**Spend limit** (`--max-cost-usd`, `crates/server/src/cost_cap.rs`). A guard
against a runaway bill, not a saving, so it fails loudly:

- Before each (chunk, rule-batch) pass starts, the run asks
  `UsageMeter::admit`. A pass is admitted only while
  `spent + in_flight * reserve < cap`, where `reserve` is the most any single call
  has cost so far; until one call has reported a cost, exactly one pass is
  admitted and the rest wait (so `warm_schedule=off` cannot let every pass slip
  under the limit at once). An admitted pass always finishes (its truncation retry
  included), so nothing is cut off mid-response. A refused pass is recorded as a
  `NotRunPass`; the job's progress counts it as NOT RUN, never as done.
- Later stages (alternative recommendation, detail regeneration, calibration, fix
  generation, the clone judge, the deep tier) are blocked (`stage_blocked`) once spend has reached the
  limit AND once the limit has already stopped anything (a refused pass or an
  earlier stage): nothing starts after the limit has bitten. Inside calibration,
  fix generation and the deep tier each batch or call is admitted separately
  (`admit_for_stage`); the remainder of a stage stopped part way is recorded as a
  partial stage. Findings the scan produced are never dropped; they continue
  uncalibrated, and findings still awaiting a fix fall back to the rule's authored
  remediation.
- **Overshoot bound.** If every call costs about the same, the run ends at most ONE
  pass's cost over the limit (the pass that crosses it). The honest bound is wider
  than that in three ways: the reserve is per call while a pass can be two calls (a
  truncation retry), so a retried pass can cost about twice the reserve; a call
  larger than every earlier call adds the difference; and thorough calibration runs
  three calls per batch under one admission. The first pass is always admitted, so a
  limit smaller than one pass still lets that pass finish. The limit must be a
  positive finite number; the server treats an unreadable one as the tightest
  possible limit, never as none.
- **Every model must be priced.** With a limit set, a run whose scan, calibration, fix,
  deep-tier or clone-judge model has no list price in the model registry would count
  nothing for its calls, so the limit could not hold. `models_the_run_will_use` lists the
  models exactly as the stages resolve them and `RunControls::refuse_if_cap_unenforceable`
  refuses the run before any file is read or model called, naming each unpriced model
  (`camerata inspect` exits 1 before the estimate; the app gets a blocked report carrying
  the same message). With no limit set nothing changes.
- **Batch mode** checks before every submission (`batch_refusal_reason`), against
  spend so far plus the larger of (a) what remains of the pre-flight estimate
  (estimate minus spend, floored at zero, so later sub-batches are not charged the
  whole-run estimate again) and (b) the exact-token input projection at the batch
  price, or, if the token count is unavailable, the shared estimator's figure. If
  NO projection can be made at all, the submission is refused with a note saying
  the limit could not be enforced (a limit that silently does nothing is worse than
  a refused run). A submitted batch is not cancelled, so the check cannot be later.
  A refused batch records every pair as not run. The resubmission batch of failed
  items (rank 2) is a submission like any other and is checked the same way, after the
  first round's spend has been counted; the real-time truncation retry of a batch item
  is admitted like a real-time pass.
- **Reporting.** The ledger carries a `CostCapRecord` (limit, spend, the not-run
  pairs and stages, notes). `CostCapRecord::failed_passes` turns it into the
  existing failed-pass list, one entry per (repo, group, chunk) naming its
  rule-batches, text "NOT RUN ... This inspection is incomplete" with no dollar
  figure, so it reaches the client report like any other incomplete pass. A rule
  no pass checked is recorded in the rule ledger as not run; a rule checked on only
  part of the code is recorded as run with a `partial_reason`, which is never
  "verified clean", is listed in the export's rules-not-run section with that
  reason, and fails the integrity gate as `partial_coverage` (incomplete coverage,
  not a contradiction: its findings are real). `camerata inspect` prints the limit block and exits **4**
  after writing the (incomplete) export.
- **Export.** The manifest's `inspection` block gains one boolean,
  `cost_cap_reached` (always present), and the README gains one line
  (`COST_CAP_README_LINE`) only when it is true. The release gate checks the two
  agree (`verify_readme_provenance`). No cost number is exported;
  `tests/stage_telemetry_not_exported.rs` pins that the efficiency set and the cap
  record change nothing in `report.json` or `json/inspection.json`.
- **Desktop app.** The scan settings have a "Spend limit (USD)" field (blank = none),
  sent as `max_cost_usd` on the audit request. A value that is not a positive number
  stops the scan from starting and says why. The results screen shows an
  `IncompletePassesBanner` whenever the report's `failed_passes` is non-empty (a spend
  limit stop, a failed pass, a skipped stage), with the list and a compact form beside
  the export button; the job progress counts refused passes as NOT RUN, not done; and
  the server adds an "INCOMPLETE" note to the report message.

**Review flags (M4): wording is a flag, never a lock.** The detail and fix stages check the
model's prose with string tests (a name the statement made is missing, an exploit precondition
nobody made, an identifier the evidence does not hold, a fix that contradicts its detail or
describes the tool). A reviewer reads every row, so these checks no longer re-ask three or four
times, hold a run or refuse an export. A reply that fails one gets exactly one re-ask, carrying the
check's feedback line. If the second reply fails too, the better one ships and the failure is
recorded on the row as a review flag: `precondition_added`, `unverified_name:<token>` (detail),
`fix_ungrounded`, `contradiction`, `methodology_leak` (fix). The flags of a row are one sorted JSON
list in the `review_flags` capture (`crate::review_flags`), a bookkeeping key like
`evidence_unverified`. "Better" means: for the detail, a reply that adds no precondition and drops
fewer names (when every reply adds one, the scan's own statement plus the checked fix direction
ships, the engine's existing text); for the fix, a reply that is not worse than the rule's authored
fix (a fix that contradicts its detail or describes the tool is worse; if the rule has an authored
fix it ships as a standard fix), then the one that failed fewer checks, then the later one. A
finding is never held for wording, even when its re-ask is lost to transport or the spend limit.
The stage telemetry in the ledger counts the flags per stage and kind
(`StageTelemetry::review_flags`), and `review_flags::count_on_rows` reconciles the figures with
the rows. The calibration raise-hold and the D5 floor cap are not part of this: they still use
`mentions_exploit_precondition` and stay as they are.

The release gate follows the same line. `junk_finding::classify_row` sorts a row's text three
ways. A row that is *not a finding* (`DiscardReason`: a placeholder rule id; a filler word as the
title; no code and no explanation; "discard this finding") is thrown out by the engine: kept,
marked with the `engine_discarded` capture and its reason, moved to `ScanReport::discarded` and
left out of every client export. It is never held and never blocks. *Broken text on a finding that
may be real* (`JunkReason`: an empty explanation; a model refusal or chat lead-in such as "I
cannot ..." or "Here is the ..."; an untranslated JSON fragment) is marked at seal with the
`junk_content` capture, which holds the row (`is_held_for_review`) and makes the gate refuse the
export until a reviewer decision exists for that row (`release_gate::junk`, through
`ReviewerDecisions`, the same shape as `evidence_unverified`). *Wording judgments* (`WordingFlag`:
a title or explanation that begins "Placeholder ..." as a sentence, and the phrase "placeholder
finding" in an explanation that does not say to discard) become review flags and refuse nothing.
An internal export (`release_internal`) may carry held rows, each marked in the internal
workbook's Held column; a client export is refused until each has a decision.

**Thrown-out findings are kept, never deleted (A10).** Every engine path that used to remove a
finding on a judgment now marks it with `engine_discard::mark` and keeps it apart from the rows
that ship: scan parsing of placeholder text, the discard verdict and placeholder rule id or
headline, a rule judged not applicable, a rule with no established convention, and a stack
exception (`engine_discard` lists them). The scan ledger counts them by reason
(`ScanLedger::discarded`) and `ScanReport::discarded_reconciles` checks the rows against that
count. The seal moves any marked or not-a-finding row that reached it into `discarded` as a
safety net. Exact repeats of one row (`dedup_findings_keep_max_severity`), the mechanical collapse
(`review_tree::collapse_identical`, every source kept in `flagged_by`) and the external-tool
preview dedup are collapses of the same place, not judgments, and are unchanged.

**Terse scan output (`terse_output`, rank 4)**. Two parts behind one switch.

1. *Safe part.* The scan's output schema carries no `proposed_rules` array. Only the
   advisory pass (a chunk's first rule-batch, the one told to flag issues no adopted rule
   covers) can propose a rule, so it gets the array back through its own instruction line
   (`pass_task_line`), which sits in the uncached suffix. The system prompt
   (`audit_system_prompt_with(true)`) is ONE string for every pass of the scan, not one
   for advisory passes and another for the rest: the system prompt leads the cache
   prefix, so two different ones would stop the sibling passes reading the entry the
   first pass wrote (the whole `warm_schedule` saving). `parse_ai_findings` is unchanged
   and still accepts a response with `proposed_rules` and a long `detail`; a test pins
   both formats. The deep-tier security lens (`deep_security_system_prompt_with`) drops
   its always-empty, never-read `proposed_rules` and follows part 2.
2. *Protected part.* The scan asks for a `detail` of one sentence, at most 25 words,
   naming every other file or symbol the judgment depends on, beginning "Borderline:"
   when the case is borderline (the prompt still says recall over precision). After
   `merge_by_location` and before calibration, `audit_repo` calls
   `detail_regen::regenerate_full_details`, which writes the full `detail` of the
   findings that survived, in batches of 25 (one call per batch, `Stage::DetailRegeneration`,
   shown as "detail" in the telemetry table, `STAGE_DETAIL` for the spend limit and for the
   failed-pass name). The headline (the scan's `title`, before the first `HEADLINE_SEP`; the
   parser keeps the title free of one) is kept and only the explanation after it is replaced.
   The call sees the rule's directive, the short statement, the snippet, the captures, six
   lines of code either side of the finding and, for every file or symbol the headline or
   statement names, a bounded excerpt (the first match per token, three lines either side, at
   most 20 lines per finding) with that file's repo-map line, resolved in the WHOLE redacted
   file set of the repo (`map_files.unwrap_or(files)`), so on an incremental run a file that
   was not rescanned is still shown. It runs on the scan model. Nothing in `onboard.rs`
   changed for this except one line in the cache key.
   **Without a meter the measure is off.** `terse_output_of(meter)` is false for a path that
   passes no `UsageMeter` (the spend limit, the telemetry row and the operator's opt-out all
   live on the meter), so such a path scans exactly as before rank 4 and says so on stderr.
   The rescan-alternatives endpoint builds a meter from the environment
   (`RunControls::from_env`) so `CAMERATA_EFFICIENCY=terse_output=off` reaches it.

**The reply is not trusted.** The regenerated text feeds severity decisions, so each entry is
accepted on its own and only when all of these hold (`detail_regen::accept_entry`, tests in
`detail_regen_tests.rs`):

- It is addressed by an opaque id (six hex digits of a hash of the finding's place in the run,
  not its position) and echoes the finding's path and line. A reply numbered from 1, a reply
  in another order, an id the batch does not have, an id used twice, a wrong echo: none of
  these can land a text on a neighbour; the entry is simply not written.
- Every path or identifier the short statement names appears in the text, spelled as given: a
  token with a known file extension or one that resolves in the file set (a file, or a
  directory holding one), a `::`, `_` or CamelCase symbol. A slash-joined pair of plain words
  (`collisions/overwrites`) is prose and is not asked for. A compound name that is not a file
  and has a symbol-shaped part (`audit_log.action`, `created_by/modified_by`,
  `getAuthenticatorAssuranceLevel/aal2`) is asked for as its parts: each part of three or more
  characters must appear, not the spelling that joined them. A dotted name of plain words
  (`supabase.from`, `req.json`) is a member access, one symbol asked for whole: split, its parts
  are words every text has. A dropped real file name is still rejected.
- It makes no exploit precondition (`mentions_exploit_precondition`, the phrase list
  calibration's raise-block and the D5 cap already use; one list, unchanged) that neither the
  short statement nor the code shown makes. An invented "requires a valid session" would stop
  calibration raising a critical on a claim nobody made. The check is skipped for a statement
  that starts "Borderline:" (the prompt orders the explanation to say what would settle it).
  It reads the explanation sentences and not a fix-direction sentence (one that opens with a
  fix verb and says nothing about exploiting the problem), and a "requires" whose object is a
  backticked code construct ("the policy requires a `to authenticated` clause") is not a
  condition on exploiting it. A sentence about exploiting, attacking or abusing the problem is
  always read in full. The check can still reject a harmless "depends on" in an explanation
  sentence, which costs a marker and not a wrong severity; the sweep reports the rate.
- A statement that begins "Borderline:" keeps it: the text gets "Borderline: " put back at the
  front when it lost it.

An entry that fails is treated exactly like one the model left out: it stays pending, the
repeat round runs it again in a batch of half the size (5), a third round sends whatever is
still pending one finding to a call, and what is still unwritten then gets the marker. Every
call passes the spend-limit check first. The output budget is 450 tokens a finding (a full
detail with its JSON wrapping was measured at about 280, and 160 cut off 4 of 10 calls on a
real run). A reply cut off at the output limit is still counted as waste in the telemetry (whole; a reply that was not cut off counts the share of its entries that were rejected, so the stage's waste figure is no longer zero when checks turned entries down),
but its complete entries are kept: the entries are read one by one with the same walker the
scan uses to salvage a cut-off reply (`complete_array_objects`), and only the findings the
cut-off lost go to the next round. The echoed path is compared after dropping a leading `./`
or `/` (the line must still be exactly the finding's), and the kept-name check redacts the
short statement the same way the written text is redacted. Why entries were turned down
(wrong place, a dropped name, an added condition, a missing id, cut off, left out) is counted
per reason in the operator-only stage telemetry; the failed pass carries only the total.

**Who reads `detail`, and on which text.** `detail` is evidence text for several
consumers. Each one's choice, and the test that pins it (all in
`ai_audit/detail_regen_tests.rs`):

| Consumer | Runs on | Why | Test |
|---|---|---|---|
| `merge_by_location` (exact `(path, line)` merge, `primary_rank`) | short | reads path, line, snippet, rule id, severity; never `detail`, so it decides identically on either | `merge_by_location_reads_no_detail_so_it_runs_on_the_short_one` |
| calibration prompt (`verify_findings`) and `apply_verdicts` precondition check | full | the verdict (severity, confidence, needs-review) is judged from the explanation; the one-sentence statement drops the reasoning the verdict rests on | `audit_repo_hands_calibration_and_everything_after_it_the_full_detail` |
| D5 severity floor and D6 ceiling (`calibration_floor_scan_text`) | full | phrase tables scan the detail; "unauthenticated" in the explanation raises a finding to a critical floor, absent from a one-sentence statement | `calibration_and_the_severity_floor_read_detail_so_they_run_on_the_full_one` |
| `merge_semantic_groups` (`semantic_pair_merges`: prose overlap, object veto, captured objects) | full | the signals are word overlap and the objects named in the prose; on one sentence two real duplicates share too little to merge, and two different objects are not named for the veto | `the_semantic_merge_decision_differs_between_short_and_full_so_it_runs_on_the_full_one`, `the_object_veto_reads_detail_so_it_runs_on_the_full_one` |
| `fix_evidence_blob` (the fix self-check's grounding set) | full | a fix may name anything the explanation names; the blob must be what the model saw | `the_fix_evidence_blob_carries_the_detail_so_the_fix_stage_sees_the_full_one` |

The placement follows from the table: regeneration is the earliest point where "the
survivors" is known and the latest point before the first consumer that needs the full
text. Calibration, the cross-family merge (which runs in `onboard.rs`, after `audit_repo`
returns) and the fix stage all receive the full text without any change to them. The cost
of that placement is that a finding the cross-family merge later absorbs was already
regenerated. That waste is expected to be small (the first merge already collapsed the
same-location duplicates), but it is not measured; the sweep's `cross-family-merge` row
counts show it.

**Never short, never dropped.** A finding whose regeneration did not happen (the call
failed twice, the model left it out or failed a check twice, or the spend limit stopped the
step) keeps the
scan's one-sentence detail, gets the visible marker `[detail incomplete]` appended, and
the run records a `FailedPass` named "detail regeneration" with the count. That is the
existing failed-pass path, so the export's methodology and summary disclose it (the
export test below reads it from the JSON). In the deep tier the marker is on the finding
and the lens's `error` note carries the same text. `tests/terse_output_export_e2e.rs` pins
both ends through `audit_repo`, `merge_semantic_groups` and `build_report_json`: with
regeneration working, the full text is in the export and the one-sentence statement is
nowhere; with it down, the finding is in the export with the marker beside the short
detail and the disclosure in the report. The marker is two words on purpose: it enters
`description_overlap_score`, and a longer string shared by two failed findings would raise
their overlap. The job's live preview (`JobStore::add_findings`, polled by the app while a
scan runs) shows the short detail until the scan ends; the export is built from the final
report only.

**Cost arithmetic** (rank 9's `input_cost_usd` and the registry list price, Sonnet 5 at
$3 in and $15 out per million tokens). Batched against one call per finding, for 140
survivors, with about 425 tokens of system prompt, 350 tokens of evidence and 100 tokens
of output per finding: a call per finding repeats the system prompt and frame 140 times,
about 815 input tokens each, $0.0039 per finding and $0.55 in all; 14 batches of 10 repeat
it 14 times, about $0.38 in all. Output is identical either way. Batching is about a third
cheaper on this step and makes 14 calls instead of 140; the price is that a failed batch
leaves 10 findings to the repeat round (and, if that fails, to the marker), which the
failure path covers. `batching_beats_one_call_per_finding` pins the input arithmetic.
The whole-measure economics are NOT a given: with an assumed 100-token full detail and a
35-token short one, the scan saves about $0.001 per raw row and the regeneration costs
about $0.0026 per survivor, so on detail alone the measure pays only where raw rows
outnumber survivors by roughly 2.7 to 1 or more (the
location merge collapsing one defect reported under several rule names is where that
comes from). Dropping `proposed_rules` from non-advisory passes is a saving regardless.
Whether the scan's output is dominated by `detail` at all is unmeasured; the per-stage
telemetry (scan "out" tokens against the new "detail" row) is how the API sweep decides.

**Prompt pins.** The terse scan prompt, the deep security lens's terse prompt and the
regeneration prompt are hashed next to `AUDIT_PROMPT_SCHEMA_VERSION` in
`scan_cache::ai_key_tests::the_terse_prompts_are_pinned_to_the_prompt_schema_version`, so
editing one fails until the version is bumped and the pin updated.

**Cache key.** `AiScanKey` gained `terse_output` (absent in a key stored before it, read
as false): findings written under the other setting answered a different question, so a
baseline from one setting is not reused under the other. This is what lets the sweep flip
the switch without `--full`. `AUDIT_PROMPT_SCHEMA_VERSION` is unchanged because
`audit_system_prompt()` (the OFF form) is byte-identical; the pin test still holds.
`AiScanKey` also carries `applies_to_routing` (rank 7; absent in a key stored before it,
read as false), so findings produced with `applies_to` routing on are not reused by a
scan with it off, and the reverse. The first scan after this change re-scans in full.

**What the API sweep must compare** (switch on against the sweep5b grades, per fixture):
recall per fixture and the decoy numbers (a borderline finding the one-sentence rule
suppressed would show as lost recall); the duplicate-merge counts at `ai-location-merge`
and `cross-family-merge` (rows in, rows out, `also_matches` sizes), since the cross-family
merge decides on the regenerated text; the calibration verdict distribution (severity
moves, `needs-review` share, floor and ceiling rationales fired); the share of findings
carrying `[detail incomplete]` (it should be zero; a high rate means the grounding or
precondition checks are rejecting good text); and the cost split, scan output tokens
and the "detail" stage against the previous run's scan output.

#### Repeatability: measuring run-to-run drift

A model is not a pure function, so two inspections of the same commit can
disagree. `camerata repeatability` measures by how much:

```
cargo run -p camerata -- repeatability --repo <PATH> --max-cost-usd <USD> [--format text|json]
```

It runs the same Phases 1 to 3 as `camerata inspect` (stack detection, the
curated rule selection, the corpus, `audit_repos` with the deterministic floor
and the AI review) twice, applies the corpus severity bounds to each run and
compares the two finding sets with `camerata_server::repeatability::diff_runs`:
counts by tier (`deterministic`, `ai`, `convention`, `preview`), by rule and by
severity in each run, plus every finding one run reported and the other did
not. Findings are matched by `finding_match_key`: repo, path and the content
fingerprint baselines use (rule id plus whitespace-collapsed snippet), so a
finding quoted at a neighbouring line still matches; repeats are matched one
for one. Findings the fingerprint pass leaves unmatched get a second pass by
site: the same repo, path and rule id with lines within
`repeatability::RUN_MATCH_WINDOW` (5 lines, the same number as the in-run
semantic merge window). These are counted as "matched by site", separately
from the fingerprint count, because the model quoted the same defect on a
nearby line with a different snippet. This pairing (`repeatability::pair_runs`)
is the one rule for "the same problem in two runs": the review tree's moved
sites (`review_tree::match_runs`) and the agent finder's `--compare-with` note
are built on it, so no two comparisons of the same pair of runs disagree.
The `convention` tier holds the convention-observed,
no-convention and not-assessed rows: they carry no calibration confidence but
cite model-chosen evidence, so they are not part of the control. The
`deterministic` tier is the control: the content-rule floor plus the native
architectural checkers (their rows carry the `camerata-arch` preview tool but
are exact by construction), and its counts never change between runs. The
`preview` tier holds only the external tool passes.

**The client lock applies.** Like `inspect`, every run is a client engagement
unless `--internal` is passed: the `cli` backend and non-Anthropic models are
refused before the estimate and before any model call.

**Every answer cache is bypassed.** The incremental-scan manifest is never
loaded (and never written), and `result_cache` is forced off whatever the
flags or `CAMERATA_EFFICIENCY` say. The provider's prompt cache is left as
configured: it stores the processed prompt prefix, not an answer, so it cannot
make two runs agree.

**Spend guards.** The pre-flight estimate is printed first, before any model
call, with a line for the two runs together. The command then refuses without
an explicit `--max-cost-usd`. The limit covers both runs and each run gets
half, so the first cannot starve the second. When one run's estimate is above
its half it refuses too, naming the limit that would be enough: a run the limit
stops part way turns coverage into apparent drift. Nothing is written to disk.

**Output and exit code.** Text by default, `--format json` for the same data
as JSON (`RepeatabilityOutcome`). A run is incomplete when the AI review
failed, the spend limit stopped anything or a pass that can change which
findings exist failed; only the effort-estimate and fix-text stages are
treated as unable to (`FINDING_NEUTRAL_PASSES`), so an unknown failure flags
the comparison. Every failed pass is listed either way. Exit 0 when both runs
completed (whether or not they agree), 4 when either was incomplete, 1 on a
refusal.

`crates/cli/tests/repeatability_e2e.rs` drives the whole command with a fake
completer whose answers drift between runs; it is never run against a live
model in CI.

**Trying it on the sample-report repo.** To see the command work end to end,
point `--repo` at a local checkout of the small repo the sample report was
modelled on and start with `--max-cost-usd 10`. The pre-flight estimate prints
first. If one run is estimated above half the limit the command refuses and
names the limit that would be enough, so a first attempt costs nothing. This
is a manual check for a person with an API key and a spend limit they are
happy with; no test or CI job runs it.

#### Drift reduction: temperature, input order and the consensus option

Three measures make two runs of the same scan agree more often. The first two
are always on; the third is an option for client work and is off by default.

**Temperature 0 where the model accepts it.** `LlmRequest` carries an optional
`temperature`. It is put on the wire (the Messages body and a batch item) only
when the model's catalog request shape accepts sampling parameters
(`camerata_llm::model_registry::accepts_sampling_params`, which presumes an
unknown model strict), and `conform_messages_body` still runs last. Every
current Claude model in the catalog is strict except one: Haiku 4.5
(`claude-haiku-4-5-20251001`, `RequestShapeSpec::LEGACY`), which is still
selectable but is no longer a default (the fast tier and the clone judge now
default to Haiku 5.5), accepts sampling parameters and so gets temperature 0
when a project picks it. Nothing is sent to the strict models, so the "a call
site sent something this model rejects" warning never fires; Haiku 4.5 and any
future permissive model get the least random answer they offer. The passes that
decide which findings exist ask for `ai_audit::AUDIT_TEMPERATURE` (0): the scan
passes (real time and batch), the alternatives choice, calibration and the deep
security pass. Fix text and the prose lenses keep the provider default because
they word findings rather than choose them. The CLI backend (`claude -p` has no
temperature flag) and OpenRouter ignore the field.

**One canonical input order.** `ai_audit::audit_repo` sorts the model-facing
files and the repo-map files by path and the rules by id before building any
prompt, so the same files and rules always produce the same prompts whatever
order the caller handed them in (a reversed order used to reorder both the
digest and the rule list). The repo walk
(`onboard::files::read_local_repo_files`) is sorted by path, so neither the file
list nor the `HARD_CAP_FILES` cut on a very large repo depends on the
filesystem's directory order. The fallback walk for a directory with no `.git`
is unchanged; its prompts are still ordered by `audit_repo`.

**Three-pass consensus (`camerata inspect --consensus`, off by default).** With
`RunControls::consensus` on, `audit_repos` runs each repo's whole AI audit
(`audit_repo`: scan passes, alternatives, calibration and fixes) three times in
sequence through `consensus::run_audit_passes` and keeps a finding only when at
least two audits reported it, matched by the same `finding_match_key`
`camerata repeatability` uses; repeats are counted, so a site two audits saw
twice is kept twice. Proposed rules and alternative recommendations come from
the first audit that answered, so every kept finding was judged against one
set of options. The vote is recorded as a `consensus` ledger stage whose
removed rows are accounted as agreeing copies (`deduped`) or
`consensus_minority_dropped`, so the integrity gate reconciles. An audit that
errors is disclosed as a failed pass ("consensus audit N of 3") and the vote
runs over the audits that answered: two must still agree and a lone answer
stands and says so. If none answers, the error is returned as a single audit's
would be. It costs about three times the AI spend (the pre-flight estimate
triples and says so; the spend limit is checked between the audits as between
any passes) and it trades recall for stability: a real issue the model notices
one time in three is dropped. Use it for a client deliverable where a finding
that comes and goes between runs does more harm than one that is missed. The
desktop app does not expose it.

Tests: `ai_audit::drift_tests`, `llm::temperature_tests`,
`consensus::tests` and `crates/server/tests/consensus_e2e.rs`.

The ZIP holds four entries, and they are deliberately not three views of the same
thing:

- **The PDF** is the SUMMARY. It does not need every row, and omitting rows is not
  a PDF fault. `report_export::build_report_json` produces `AuditReportJson`;
  `compile_pdf_from_data` (only the release assembly can call it, #281) runs `typst compile` over
  `crates/server/templates/audit_report.typ`, with the pinned Typst 0.15.0 from the
  tooling folder by its absolute path and the child `PATH` (#587,
  `pinned_tools::typst_for_report`), provisioned on first use; never a `typst` on the
  user's `PATH`. Only a test build (`cfg(test)` or the `test-support` feature, which only
  dev-dependencies enable) has a fallback: in a cargo test process with no pinned Typst
  installed the in-process export runs the test machine's own `typst`, because a test may
  not download. A product build does not contain that branch. No model call is made in the export
  path, so it is deterministic and reproducible. Styling follows the W27 brand guide
  (`docs/design/2026-10-27_pdf-brand-guide.md`): the colour, type and size tokens sit
  at the top of the template. The fonts (Inter for text, JetBrains Mono for code, SIL
  OFL, licence files beside them in `templates/fonts/`) and the two logo marks
  (`docs/design/brand/`) are compiled into the binary (`TEMPLATE_ASSETS`), written next
  to the template on every compile, and passed with `--font-path`, which Typst searches
  before system fonts. The logo mark renders only when the resolved brand is the brand
  kit's own (`BRAND_KIT_NAME`, `AuditReportJson::brand_mark`); another agency's brand
  gets the text wordmark alone. A test compiles with system fonts ignored to prove the
  bundle alone renders the report. Production does not ignore system fonts: a character the
  bundled fonts lack (a CJK or emoji path or snippet) would otherwise be dropped from the
  PDF, so installed fonts reach the output only for such a character.
- **Confidentiality marking** (2026-10-24 decision): `report_export::confidentiality_marking`
  is the one producer of "Confidential, prepared for <client> on <date>" (the scan date) and
  the first page's handling note; the PDF prints them from `AuditReportJson::confidentiality`
  and `xlsx_export::build_workbook` puts the same line in every sheet's footer. The client name
  is `Project::client_name` (inspection setup, `POST /api/projects/:id/client-name`, not
  carried by project import, and left blank in a project export file, so a client's name does
  not travel in a backup); `validate_client_name` strips zero-width characters (one cleaned
  string for the PDF, workbook and manifest) and refuses a name whose workbook footer would
  pass Excel's 255-character limit, counting each `&` twice; the export routes fill `ReportOptions::client_name` from it
  (`serde(skip)`, never client-supplied), and `require_client_name` refuses a blank one in
  `build_product_package_with_stem` and the PDF-only route (HTTP 422, `gate: "client_name"`).
  `camerata inspect` takes `--client`. The release gate scans sheet headers and footers for
  secrets, and its `confidentiality marking` check holds every sheet footer to a line naming the
  client and equal to the PDF's.
- **`manifest.json` `inspection` block** (22c): beyond repos and commits, engine version,
  corpus version, rules last reviewed (null until `CORPUS_FRESHNESS.toml` has a confirmed
  date for every domain the scan used), model backend and provider, and the spend-limit flag,
  it carries `client_name`, `corpus_rules_applied`, `counted_lines`, `excluded_noise_files`
  and `excluded_noise_lines`. The counts come from the scan's own record: `audit_repos` reads
  each repo through `read_local_repo_files` and `count::excluded_noise_lines`, the functions
  `camerata count` uses, and stores `ScanReport::excluded_noise_lines` beside `code_lines` and
  `files_excluded`, so the export never reads the repository. Filled in
  `client_provenance::export_provenance_with`; the README renders each line and gate 7 parses
  it back.
- **Release gate check "severity and kind counts"** (22d): before this, the gate checked
  row IDENTITY (PDF rows vs `json/inspection.json`) and CSV vs JSON cell parity, but no count by
  severity and kind. `release_gate::consistency::count_reconciliation_problems` (archive pass)
  holds `csv/all-findings.csv`, the workbook's All Findings rows (for the kinds that sheet lists,
  `xlsx_export::ALL_FINDINGS_SHEET_KINDS`), the Index "Statement types" counts
  (`STATEMENT_TYPES`, the labels the writer uses) and the Index category Total row to
  `json/all-findings.json`'s tally by `(severity, kind)`;
  `pdf_count_reconciliation_problems` (in-memory release) does the same for the PDF's rendered
  rows and its cover severity summary. A difference names the cell and both counts. The gate
  now runs several checks (`finding content` and the rest are described in section 6c).
- **`findings.xlsx`** is the DETAIL surface, and a missing row there IS a fault.
- **`json/inspection.json`** is the machine-readable data structure. It carries the WHOLE
  non-false-positive row set, every kind included, with `provenance` and `summary`
  reused verbatim from the PDF's own `AuditReportJson` rather than re-derived.
- **`README.txt`**, the orientation note.

**Vulnerability intelligence on dependency rows** (`crates/server/src/vuln_intel.rs`). After the
osv-scanner pass over every repo, `onboard_audit`, `onboard_audit_start` and `camerata inspect`
each call `vuln_intel::enrich_dependency_findings` once over the rows that pass added (one
implementation for the desktop app and the CLI). It fetches two deterministic feeds, nothing
scraped: the CISA KEV catalog (JSON) and the FIRST.org EPSS API, queried by CVE in batches of
100. Matching is by CVE: `dep_audit::parse_osv_json` records each advisory's own CVE id plus its
CVE aliases in the `osv_cve_ids` capture, so a GHSA or RUSTSEC advisory matches through its alias.
Only the advisory's own `aliases` list is read, and ids are compared upper-cased. **Owner decision
(logged): a GHSA that aliases a KEV CVE counts as known exploited even when its package differs
from the product KEV lists for that CVE.** KEV names a vendor and product, but OSV treats an
advisory and its aliases as the same vulnerability, and matching on the vendor's free-text product
name would miss real hits (the same flaw ships under many package names), so identity is the CVE
alone.
A KEV hit is labelled "Known exploited" in `detail` (capture `vuln_known_exploited`) and its
severity is floored to `critical`; an EPSS score and percentile are appended to `detail` (captures
`vuln_epss_*`). Each feed is fetched once per run and cached under `<data dir>/camerata/vuln-intel/`
with its fetch time. A failed fetch falls back to a cache fetched within `MAX_CACHE_AGE_DAYS` (7);
otherwise nothing is labelled from that feed, a `vulnerability-intel` coverage note is recorded,
and the stamp says the feed was not checked. A body that downloads but is not believable counts as
a failed fetch too: a KEV catalog that yields fewer than `KEV_MIN_ENTRIES` (100) usable rows (the
real one has over a thousand), or an EPSS page whose rows all fail to parse, never becomes an
empty catalog marked as checked. KEV and EPSS are fetched concurrently under one
`ENRICHMENT_BUDGET` (45 s); a feed that has not answered by then is a failed fetch, which bounds
how long a scan, and the live view of a background audit job (it receives the dependency rows only
after enrichment), waits on the network. Cache files are written to a temp file and renamed, so a
crash never leaves a torn cache. The EPSS cache is kept per CVE, each entry on its own clock, and
a successful run merges into it (entries past the age limit are dropped), so an offline run for
another project can use scores an earlier run fetched; the stamp is dated by the oldest entry it
used. Every date derived from a fetch time is a UTC date and the stamp text says "UTC". When FIRST
returns no rows at all, the EPSS line says plainly that no scores were published for these CVEs as
of the request date (UTC) rather than presenting a score date that was never returned. Ordering:
the enrichment runs before `apply_scan_severity_bounds`, which has the last word on severity, so
the "Severity raised to critical" sentence stays true only while no rule governing `DEP-AUDIT-1`
findings declares a `max_severity`; `vuln_intel/tests.rs` and `tests/vuln_intel_call_order.rs`
pin both the order and the absence of such a ceiling. The stamp (`ScanProvenance::vulnerability_data`)
carries, per feed (KEV `dateReleased`, the EPSS score date, the OSV query date), either "as of
<date>" or "not checked (<reason>)". It reaches `README.txt` as `Vulnerability data (<feed>) ...`
lines and `manifest.json` as `inspection.vulnerability_data.<feed>` (`status`, `as_of`, `stamp`);
the release gate's README/manifest agreement check compares the two. A report with no stamp
(no dependency audit, or persisted before the stamp existed) renders every feed as not checked.
Tests use fixture feeds under `crates/server/tests/fixtures/vuln_intel/` and no network.

**Runtime and framework end of life, and runtime vulnerabilities** (`crates/server/src/runtime_audit.rs`
and its `detect`, `eol` and `nvd` modules). The dependency audit cannot see the runtime the
packages run on, so a second deterministic pass reads the versions a repository declares: Dockerfile
`FROM` lines, `.nvmrc` and `.node-version`, `engines.node`, `.python-version`, `runtime.txt`,
`requires-python`, `require.php`, `.ruby-version` and the Gemfile `ruby` line, `go.mod`,
`global.json` and `TargetFramework`, `.tool-versions` and framework versions from
lockfiles (Next.js, React, Express, Django, Rails, Laravel, Spring Boot). Only the image the final
stage of a Dockerfile is built on is a declaration (an earlier build stage is `Version::Excluded` and
listed under Coverage, and so is a final image that is itself a build argument such as
`FROM ${BASE}`, because its product cannot be named), and a lockfile framework counts only when the
manifest in the same folder lists it as a direct, non-dev dependency (`package.json`
`dependencies`, read from the workspace `package.json` files too when the root lists `workspaces`
or a `pnpm-workspace.yaml` does; `composer.json` `require`; a Gemfile `gem` outside development and
test groups; `pyproject.toml` or a Pipfile; a Gradle build file with an `implementation`, `api`,
`compile` or `runtimeOnly` dependency on `org.springframework.boot`, or that plugin applied, comments
and test configurations ignored); anything else is `Excluded` too. A JavaScript framework listed
only under `optionalDependencies` or only under `peerDependencies` is excluded with that reason. Folders named `test`, `tests`, `__tests__`, `examples`,
`samples`, `docs`, `e2e`, `fixtures` and `testdata` are not read. Rust is not read at all: Rust
supports only its newest release, so every pinned toolchain would be a finding. Each declaration records
its file and line. A declaration is exact (three or more numeric parts), a release line (`18`,
`3.11`) or loose (a range, a moving tag, a build argument); a loose one is never guessed and is
listed under Coverage. endoflife.date (`https://endoflife.date/api/<product>.json`, one fetch per
product) gives a high finding under `SEC-NO-END-OF-LIFE-RUNTIME-1` once the release line's end date
has passed and a low advisory within `WARN_DAYS` (90). The NVD CVE API 2.0 (by CPE name, only for a
runtime declared with a patch version; nginx under both its vendor names, merged) gives one finding per runtime version under
`SEC-NO-KNOWN-VULNERABLE-RUNTIME-1`, rated by its highest CVSS score with the dependency audit's own
scorer; `vuln_intel::enrich_dependency_findings` then adds KEV and EPSS to those rows exactly as for
dependency rows (a known-exploited runtime CVE is floored to critical). The pass uses the same
fetch seam (`FeedFetcher`), per-item cache and `MAX_CACHE_AGE_DAYS` as KEV and EPSS, and
`VulnDataStamp` carries two more feeds (`endoflife`, `nvd`), which reach `README.txt` and
`manifest.json` as `Vulnerability data (End-of-life, endoflife.date)` and `Vulnerability data (NVD,
runtimes)` lines. NVD's anonymous rate limit is respected (`NvdPolicy`: requests six seconds apart,
back-off on 403, 429 and 503 honouring `Retry-After`, one shared 75 s budget) and exhausting it is an
ordinary failed fetch, never a failed scan. A feed that cannot be fetched produces the Coverage
lines "Runtime end-of-life data unavailable in this scan" and "Runtime vulnerability data
unavailable in this scan", and a clean runtime produces no finding and no claim. The two rules are
emit-only (`inspectable = false`): they never enter the AI pass or the scan ledger, so they can
never be listed as verified clean. The pass runs before `enrich_dependency_findings` at each of the
three scan call sites (`onboard_audit`, `onboard_audit_start`, `camerata inspect`). Tests use the
recorded fixtures under `crates/server/tests/fixtures/runtime_audit/` and no network.

**The workbook is partitioned by finding KIND**, which replaced a single flat
findings sheet on 2026-10-11. A row renders where its own columns mean something,
and in exactly one place. Worksheets, in the order `build_workbook` adds them:

| Sheet | Carries | Why it is its own sheet |
|---|---|---|
| **Index** | Cover, provenance legend, the category matrix, the disposition summary, and a "Statement types" block counting the five kinds and naming the tab each lives on | `Unclassified` is shown ONLY when non-zero, so when it appears it means something |
| **All Findings** | `Defect`, `Deviation`, and any row with an ABSENT kind | Something is wrong at a site. An absent kind lands here deliberately: an unmapped emission path must surface among the accusing rows, never be filed away in an informational tab |
| **Deviations** | One row per RULE, not per site | The deviation payload is group-level by construction, so per-site rendering repeats the same two numbers down N rows. At rule grain, "2 of 47 sites deviate from URI-versioned endpoints" is three adjacent columns with no prose to parse. An unknown denominator renders "not counted", never a fabricated 0 |
| **Conventions** | `ConventionObserved` and `NoConvention` | Nothing is wrong at a site. This is the derived decision set a client reads to see what their codebase already does well and consistently |
| per-area sheets | Views of the FINDINGS set only | So an area tab no longer mixes "you consistently use cursor pagination" into a list with a critical injection |
| **Dependencies** | The dependency-audit rows + the `osv-scanner` coverage notes | |
| **False Positives** | Rows dispositioned as false positives | |
| **Coverage** | What was checked and with what result, the tool-coverage notes, "Rules not run this scan", and `NotAssessed` rows in their own "checks we could not complete" section | "Armed but not evaluable" is a coverage statement; giving it equal billing with a defect both overstates it and buries the defects |

`live_rows` deliberately remains the whole non-false-positive set for the Index's
matrix and disposition summary, which reconcile against the PDF's executive
summary. It is the SHEETS that partition, not the counts.

Three coverage-honesty properties are easy to lose and are each pinned by a test:

- **A rule that fired and was merged away never renders clean.**
  `build_coverage_rows` counted surviving primary rows alone, so a rule whose id
  was demoted to `also_matches` rendered 0 - green, "clean". A rule that found
  something and lost it read exactly like a rule that found nothing. It now counts
  primaries plus absorbed `also_locations` sites under the rule, and falls back to
  same-location `also_matches` demotions when the rule left no site record at all.
- **Non-dependency tool gaps reach the client.** Only `osv-scanner` coverage notes
  were ever exported, so the whole eslint tier could fail and a client's artifacts
  said nothing. `tool_coverage_disclosures` emits ONE concise client-facing line
  per affected tool, routed through the existing `failed_passes` channel, which
  the PDF template already renders in both the executive summary and the
  methodology. `json/inspection.json` inherits it via the embedded executive summary.
- **The Coverage sheet does not leak internal vocabulary.** "How we checked it"
  replaced a raw `citation_kind` cell that was putting `grounded` / `preview` /
  `advisory` in front of a client, and the Result column reads "Clean - nothing
  found" / "N sites found" rather than a bare integer. The summary line branches
  on the four cases a client can actually hit, with singular-plural agreement,
  because the single-template version produced "0 found something to look at; the
  other 3 were checked and found clean" on exactly the healthy-codebase case a
  client sees most often.

#### Related standards: what a keyword-matched citation claims

The AI tier invents its own rule id for each finding, so no corpus rule carries
its citation. `report_export::classify_ai_finding` sorts such a finding into a
small closed set of defect classes (RLS, XSS, open redirect, weak token
randomness, query-grammar injection, permissive CORS) by rule-id tokens, its
`category` field and keywords in its text, and `citation_for_finding` then
borrows the sources of that class's corpus rule. The sources are real, but the
match is a keyword match: no Camerata rule checked the code against that
standard. Until 2026-10-28 the borrowed citation went out as `grounded`, the
same kind a checked rule gets, and the workbook's Provenance column then read
"Deterministic" for a model finding.

Such a citation now has its own kind, `related`, and its label starts with
"Related standard (matched by keyword, not a rule check): ". The kind and label
are computed once in `citation_for_finding`, so the PDF (which prints that
heading over the source list), the workbook's Citation column and
`json/inspection.json`'s `citation_label` all say the same thing, and the workbook's
Provenance column reads "AI-advisory" for these rows. The Methodology section
carries one plain sentence explaining the term (`MethodologyJson::citation_note`)
and the Index sheet defines it. A finding whose OWN rule id is a cited corpus
rule (a deterministic finding, or an AI finding reported against a rule the
pass was asked to check) keeps its `grounded` citation. A `related` citation
still counts as cited for the curation gate (`is_uncited_ai_finding`) and keeps
the sort rank `grounded` had, so the change relabels findings without moving or
dropping any.

The brief offered a second option: hold the citation back until triage
confirms it. It was rejected because triage is optional in the desktop flow
(audit, triage, apply and wire-CI are all optional steps after a scan). An
export made before anyone triages would lose the standard on every
keyword-matched finding, and the curation gate would then move those findings,
which are often the most serious ones, out of the curated set. Labelling is
honest in every export, triaged or not. Tests:
`xlsx_export::tests::related_citation` covers both directions.

## 6b. Self-measurement: the integrity gate and the in-repo harness

The question none of the audits asked was why only an external graded run ever
caught these defects. The answer is that the in-repo suite could not see them by
construction: the engine had elaborate HONESTY machinery (`ScanLedger`,
`FailedPass`) and no SELF-MEASUREMENT machinery. The ledger recorded everything
needed to notice a degraded scan, and then a human read the summary and eyeballed
it. A graded sweep of four repos costs roughly $26 and four hours of wall clock.

### The pipeline-integrity ledger, and its persistence

`ScanLedger` (`crates/server/src/scan_ledger.rs`) records, per rule, whether it
ran, what it evaluated, how many findings it produced, and why it was skipped if
it was. `RuleTier` is its ENGINE axis - which thing evaluated this rule - with
four families:

| Variant | Family label |
|---|---|
| `Deterministic` | Deterministic platform/floor checks |
| `Architectural` | Deterministic static-analysis / migration-replay checkers |
| `ExternalTool` | External-tool / taint (Semgrep, etc.) |
| `Semantic` | Semantic / advisory tier |

`Architectural` used to be labelled "Architectural checks", which any reader takes
as "the `ARCH-*` rules". It is not: membership is decided purely by
`mechanical_gate::detector_channel` resolving to `arch_checker` or
`gateway_rule_registry`. On every benchmark repo that resolved to eight Supabase
migration-replay rules which an external grader scores as *security* findings,
while the four genuine `ARCH-*` static analysers were switched off for want of a
`.camerata/architecture.toml`. The family header claimed an architecture-coverage
story its rows could not support. The gate against a recurrence is
`req_a3_no_tier_family_label_borrows_a_corpus_rule_family_name`: no word in any
tier label may be, or begin with, a corpus rule-id family prefix.

`ScanLedger` also models **"judged not applicable"** as its own outcome.
A rule the alternatives pass judged not applicable (positive evidence the concern
is absent from this codebase - no pagination anywhere, say) always records
`findings_emitted == 0`, which previously made `verified_clean()` read it as "ran,
genuinely looked, found nothing" - indistinguishable from a true clean bill of
health. `not_applicable` is now excluded from `verified_clean()` and
`healthy_rule_ids()`, and has its own bucket via `not_applicable_rule_ids()`.

A ledger used to live only in memory: `render_ledger_summary` printed a digest and
the ledger was dropped with the process, so the one artifact recording whether
everything that was supposed to run actually ran could not be re-examined, diffed
against a previous scan, or checked by anything but a person watching it scroll
past. `camerata inspect` now writes the ledger at the
exact point the summary is computed - fully reconciled, before sealing - so the
gate evaluates precisely the facts that run's summary describes. (Until 2026-10-18 the
ledger was `<repo>/.camerata-scan-ledger.json` inside the scanned repository, and the engine then
collected its own cache as source on the next scan. It is now `<state dir>/<key>.ledger.json`,
see section 6i, and `inspect` prints its path as `integrity ledger:`.) The write is
best-effort and never fails the inspection.

### The two accounting rules, and what a miss does

Two checks run on every inspection and decide whether it is complete. Both live in
`crates/server/src/scan_ledger.rs`.

**1. The stage equation.** Every instrumented stage records `StageLedgerEntry`
(`record_stage_for_repo`, per repo for a stage that runs once per repo, such as `collapse-identical`,
`group`, `stack-exception-filter`): the rows in, the rows out and a named disposition for every row that
did not come out as its own row (`merged_into`, `routed_held`, `routed_informational`, `deduped`, and the
labelled `other` bucket) or that the stage added (`added`, for the tool preview merge, the dependency
audit, the evidence gate). The identity, in both directions:

```text
rows_in + added_total == rows_out + accounted_total + unaccounted
```

`unaccounted` is computed by the ledger as the remainder, never supplied by the stage, so a stage
cannot claim a clean reconciliation it did not prove. A stage with `unaccounted > 0` is disclosed
(`stage_disclosure`): a failed pass named `pipeline integrity (<stage>)` of class `Content`, with the
sentence "N of M row(s) entering this stage have no recorded disposition", against the repo the stage
ran over. The console summary marks the stage `!! UNACCOUNTED`. The group reviewer is recorded as a
stage sample and removes nothing; the Fix merge and the place merge are recorded as blocks
(`fix-merge`: rule groups in equal Fixes out plus those folded; `place-merge`: problem rows in equal
places out plus rows carried), not as stages, and their integrity is a property of the block
(`is_integral`).

**2. The convention accounting.** For every (repo, rule with options) the scan records the finder rows
that cited the rule and splits them (`ConventionLedgerRule`): `departures + conforming + unknown ==
finder_rows`. That sum is true by construction; the independent check is
`ConventionsBlock::check_finder_rows_kept`: every finder row a convention record counted must still be
in the final rows, or absorbed into one as an `also_locations` place or a collapsed `flagged_by` source
of a final row, or in the rows set aside (`discarded`). Rows match by site key, else by repo, path, line
and rule. A row that is in none of those was lost between tagging and the report. Each lost row is
counted in `lost_finder_rows`, and the first is named in a failed pass `pipeline integrity (convention
accounting)` (`convention_accounting_failure`), again of class `Content`.

**What a miss does.** Both disclosures are failed passes, and a failed pass makes the run incomplete
(`ScanReport::incomplete_reasons`): `camerata inspect` exits 6, a client export is refused before the
package is built, an internal export is written and marked INTERNAL INCOMPLETE, and the run stays
resumable. No row is dropped or hidden because of a miss, and the disclosure is worded for the
operator. A recheck of a saved run (section 6k) re-runs the convention accounting and replaces its
stored failure with this build's result; the stage equations it does not run again. The integrity gate
below is the separate, after-the-fact reading of the same ledger.

### `camerata integrity-gate`

```
cargo run -p camerata -- integrity-gate --ledger <PATH> [--profile graded|smoke]
```

Three exit codes, and the third is the whole point:

| Exit | Meaning |
|---|---|
| 0 | Every required engine ran, every skip is justified, every stage reconciles |
| 1 | The scan is degraded - do not spend a graded run on it |
| 2 | The GATE could not run (ledger missing or unreadable) |

Conflating 2 with 0 would reintroduce the silent degradation the gate exists to
catch, one level up, inside the gate itself: a wrapper script that reads "the gate
could not run" as "the gate passed" is the same class of bug as a scan that reads
"the tool did not run" as "the rule is clean". So a missing ledger is an `Err` and
exits 2, never a pass, and `--profile` REJECTS an unrecognised value rather than
defaulting, because a typo must never silently relax the gate to the permissive
profile.

It is a separate command rather than a flag on `inspect` so the verdict can be
re-derived later, on another machine, or in CI, without re-running the scan. A
ledger is a few kB of JSON; the scan that produced it is dollars and hours.

**The hard part is honouring H1**: every rule must be CAPABLE of running, a rule
that does not run because it is irrelevant to the scanned stack is CORRECT, and a
rule that could never run for ANY stack is a DEFECT. So "did not run" alone can
never be the trigger - the skip must be JUSTIFIED. `SkipClass::classify` draws
that line on the `skip_reason` the pipeline ALREADY writes, so the gate adds no
new recording obligation; a gate that needs new instrumentation to work is a gate
that silently passes until someone remembers to instrument.

`SkipClass` **fails closed on the unrecognised case**, which is the module's most
important property and deliberately the inconvenient direction: an unclassifiable
skip reason is a DEFECT, not a pass, so a new skip reason added anywhere in the
pipeline fails this gate until someone classifies it. A false alarm costs one
classification; a false pass costs a graded sweep.

Four failure families, each tied to a defect it would have caught:

| Family | The defect |
|---|---|
| `dark_tier` / `tier_absent` | A 41-rule Semgrep taint layer that never ran for any repo in any code path while nothing said a word |
| `unjustified_skip` | The eslint wholesale abort (§6, finding C11) and the no-wired-detector rules |
| `unaccounted_rows` | The merge data-loss bugs, in BOTH directions - an over-merge is observationally identical to a detection miss, so stage arithmetic is the only place it is visible |
| `empty_ledger` | A gate that green-lights "no evidence a scan happened" manufactures confidence, which is worse than no gate |

`Architectural` is deliberately NOT a required tier by default: that would violate
H1 one level up, since its membership is dominated by stack-specific checkers a
Rust-only repo legitimately records zero of. A gate that cries wolf on correct
scans gets disabled, which costs more than the defect it guarded. The module is
pure - no I/O, no clock, no model call, stably ordered output - so the gate can
never be the flaky thing that blocks a run.

### `./scripts/self-measurement.sh`

```
./scripts/self-measurement.sh                      # the gate: ~2 seconds
./scripts/self-measurement.sh --include-known-red  # also run the known-red parity tests (none today)
./scripts/self-measurement.sh --help
```

Roughly 52 tests, deterministic, no network, no model calls - nothing in it can
cost money. It runs three suites:

1. **The golden-fixture parity harness** (`cargo test -p camerata-server --test
   self_measurement_parity_e2e`). Two SYNTHETIC fixture repos, invented for this
   harness, drive the REAL production entry points on disk: `audit_repos` →
   `apply_evidence_gate` → `seal` → all three exporters. Before it existed, no
   integration test built all three artifacts from one real scan and compared row
   sets, and none exercised `apply_evidence_gate` at all. The fixtures are
   synthetic on purpose: a benchmark repo is a sealed external measurement
   surface, and reusing one would both destroy its value and reduce the harness to
   "this one repo passes". Each fixture carries a shape tied to a shipped defect -
   a multi-site violation, a finding family sharing one container token, brace-free
   file types, a repo where a tool tier legitimately does not apply, and a
   genuinely clean file so verified-clean stays distinguishable from never-ran.
   Its first test asserts the fixtures are LOAD-BEARING (non-empty sealed row set,
   non-empty ledger, instrumented stages, the planted rule actually fired) before
   any invariant is asserted, because the pre-existing export-invariants gate's
   own fixture leaves `recommendations` empty, which makes `apply_evidence_gate`
   return early - that gate was asserting over a fixture in which the feature it
   guards could not fire.
2. **The integrity gate's own suites**, engine and CLI
   (`--lib integrity_gate`, `--lib integrity_gate_cmd`).
3. **The eslint regression suite** (`--lib req_c11`).

The harness and the gate suites already run inside `cargo test --workspace`, so
this script is deliberate duplication. The point is that the signal is NAMED and
FIRST rather than buried among thousands of other tests: these are the checks whose
failures are the expensive kind, and a developer who has just changed the merge or
an exporter should be able to ask the one question that matters in two seconds. It
runs in CI as its own named job, in parallel with the test gate
(`.github/workflows/ci.yml`).

`--include-known-red` is not a home for an ignored measurement: a deliberately red
measurement is never ignored (#361, see CONTRIBUTING "Ignored tests"). It stays red,
and so does the branch, until the fix lands. The one the flag was created for (an
absorbed merge site observable in no artifact) was fixed, and its assertion now runs
green by default, so the flag adds nothing today; retiring it is a follow-up.

### The requirement-traceability gate

`crates/server/tests/requirement_traceability.rs` fails the build if any product
requirement has zero tests referencing it. Each registry entry pairs a requirement
id with one of four coverage categories:

| Category | Behavior |
|---|---|
| `Required(&[prefixes])` | At least one test function whose name starts with one of these prefixes must exist. Boundary-checked, so `req_a5_1` cannot satisfy `req_a5_11` |
| `InFlight(reason)` | Owned-but-unlanded, or not yet owned by any workstream. Reported loudly on every run but does not fail the build. A separate assertion FAILS if an `InFlight` requirement acquires tests without being promoted, so the list stays a visible countdown rather than rotting into a permanent allowlist |
| `Exempt(reason)` | Not a code requirement, or deliberately not done, with the reason cited inline so the exemption is auditable |
| `Collision(reason)` | Traceability is ACTIVELY BROKEN: the requirement's natural test prefix is already occupied by tests measuring something else, so a prefix-matching gate would report it as covered when it is not. Strictly worse than zero tests, because zero tests is at least honest. The fix is always to rename the offending tests, never to widen the registry |

The gate is honest about its own limit, and the limit matters: it proves a
requirement is REFERENCED, not that the test is ADEQUATE. The cautionary case is
the inert severity ceiling described in §6a - every `req_e2_*` test passed green
against a corpus where zero rules authored a ceiling, so the mechanism was
completely inert while fully traced. Adequacy is enforced by the
fail-before-the-fix discipline, not by this gate.

---

## 6c. Secret redaction and the export release gate

Spec: `docs/design/2026-10-23_secret-redaction-and-release-gate.md`. The governing law: a value
that matches a secret shape never appears in full in anything a client receives, and never
reaches a model when we can avoid it. Redaction happens once, where a finding is built; the
release gate proves it, at export time, over the exact bytes being shipped, and refuses the
export otherwise.

**One detector.** `crates/secrets` (`camerata-secrets`, a leaf crate with no camerata
dependencies) owns the shape catalogue (`SecretShape`: Supabase secret key and service-role JWT,
Stripe live/test/webhook, AWS, GitHub, Slack, Google, Anthropic, OpenAI, PEM blocks, named
literals, Bearer tokens, connection-string passwords, Azure keys, secrets in URL queries), the
safe twins that stay readable (`Twin`: placeholder words, env-name literals, Stripe's published
documentation key by SHA-256 digest, the public anon JWT, template tokens, path-like literals),
and the redacted form `prefix...tail (N chars)` (a short body shows only its length). The
gateway SEC arms, the scan floor, `orchestrator::secrets::scrub` (now a thin adapter) and the
release gate all read it, so "secret-shaped" has one definition. Tests build every secret value
at runtime (`camerata_secrets::fixtures`); the crate asserts it holds no secret-shaped literal.
Real Stripe test-mode keys are redacted like live ones (owner decision, 2026-10-23).

**Construction-time redaction** (`server/src/onboard/redact.rs`). Every producer calls
`redact_finding` the moment a row is complete: the floor (a snippet is trimmed, REDACTED, then
capped, so a cap cannot cut a key in half), the architectural checkers, the scan-tool previews,
the dependency audit, the clone advisory, and every AI-tier row. `ScanReport::seal` sweeps what a
producer missed and warns when it had to; `report_export::sanitize_finding_text` now also covers
`fix_specific`, `also_locations` and `calibration_rationale` (the gap the sweep exports leaked
through). Fingerprints and finding keys therefore hash the redacted snippet, and
`scan_cache::MANIFEST_VERSION` is 2 so every raw cache is purged on first load.

**Model prompts.** `files_for_model` (flag `model_prompt_redaction`, default ON, operator-only,
read from the environment variable `CAMERATA_FEATURE_MODEL_PROMPT_REDACTION` only, never from
`.camerata/features.toml` or a `.env` in a client repo; the CLI warns on stderr when it is off)
redacts the file set every model tier reads, with line numbers preserved. `audit_repo`,
`generate_fix_specifics` and `run_deep_tier` apply it at entry; the clone judge input redacts
itself inside `camerata-checks`; the governed-dev repo digest and the L3 diff are redacted. Every
system prompt that carries code says redacted values are deliberate and must never be reproduced.
The deterministic floor and checkers still read RAW code (they must find the secret).

**The gate** (`server/src/release_gate.rs`). `build_product_package` is the one assembly of a
product export and `release` is the ONLY function that returns zip bytes (HTTP `export_product`,
`camerata inspect --export` and the sample generator all use it; a source-grep test pins
`build_product_zip(`). Only the release module can compile the client's PDF (#281). The compiler
holds it: `compile_pdf_from_data`, and below it `run_typst` and `run_typst_within` (the one place
Typst starts), ask for a `release_gate::ReleaseAssembly`, whose one field is private to the release
module, so no route, exporter or submodule of `report_export` can compile the PDF (the
`compile_fail` examples on `ReleaseAssembly` show the errors; the first passes the proof it asks
for, so privacy is the only error it can hit). Forging the proof needs `unsafe`, which the crate
forbids (`#![forbid(unsafe_code)]` in `lib.rs` as well as the workspace lint table). The ungated
test wrapper `report_export::compile_pdf` and the `release_gate::compile_without_the_gate` behind
it exist only in test builds (`cfg(test)` or the `test-support` feature); a unit test that compiles
a hand-built `data.json` takes `ReleaseAssembly::for_tests()`, which is `cfg(test)`. The guards
that stay source scans (`release_gate/pdf_guard_tests.rs`), each filtering test files on the path
inside the crate and checking that it read production files: the release module's submodules
neither build the proof nor compile, and `release_gate.rs` builds it only in the assembly and the
test wrapper (privacy cannot tell a module from its submodules); no production code outside
`report_export.rs` calls `compile_pdf(` or `compile_without_the_gate(` (CI builds with
`--all-targets`, where `test-support` is on, so the feature alone would not catch it); no production
file under `report_export/` resolves Typst or embeds the template itself. `release` zips, then runs **21 checks** (`CheckId::ALL` in `crates/server/src/release_gate/report.rs`,
updated 2026-11-28; the first version had nine) over the archive it built and over the package's own
rows. The label is what the operator reads in `[brackets]` and in the "Release checks" line:

| # | Check (label) | What it holds |
|---|---|---|
| 1 | secrets | no secret value in any client visible byte: every string of every file (`data.json`, `json/inspection.json`, each dataset in both formats, every workbook cell and shared string, the README, the manifest, member names), zero-width characters stripped, never a field list |
| 2 | dataset set | exactly the promised files and datasets are in the package (list below), the PDF starts with `%PDF-`, the workbook parses |
| 3 | dataset parity | every dataset's CSV agrees with its JSON, and `json/inspection.json` agrees with `all-findings` |
| 4 | row parity | the PDF's rows and `json/inspection.json`'s rows are the same set (needs the in memory rows, so `release-gate <zip>` cannot run it) |
| 5 | severity and kind counts | the PDF's rows and cover summary, the workbook's rows and Index summaries and the CSV agree with `json/all-findings.json` by severity and kind, and every printed number holds to an independent recount of the files in the package (single counts), the Key terms diagram's counts on the PDF page and the Glossary sheet among them |
| 6 | finding content | no model invented row is junk: a placeholder title or rule id, no evidence, an explanation that says to discard it (D1); also the claim about missing preview tools agrees with the ledger |
| 7 | reviewer decision on unverified evidence | every row whose quoted evidence was not found carries a reviewer decision (M5) |
| 8 | decision records behind merged rows | every merged row has a merge decision with a reason, and every group decision has one per site record for each site it covers |
| 9 | reviewer decision on restored findings | a finding the engine threw out and the reviewer put back is decided before it ships (A12 item 2) |
| 10 | reviewer decision on split-out problems | a problem split out of one the reviewer ruled out has a decision of its own |
| 11 | reviewer correction on flagged findings | a site the Engine Check said No to carries a correction, a decision or a later edit. An Engine Check file that cannot be read refuses too. (The README's label does not say Engine Check: it never appears in a client output.) |
| 12 | reviewer decision on critical and unsure findings | every finding shown at critical severity, and every finding the finder was unsure of (marked needs a decision), carries a reviewer's decision of its own, whatever the review budget. A severity edit the reviewer made on that row (in Review or as an Engine Check correction, in either direction) is a decision of its own: the reviewer ruled on the row (2026-11-20). `json/decisions.json` records it as a `severity_set` row. An edit of the wording or the location is not. A high is not forced. The export panel lists the same rows (`release_gate::holds`; the rows a rule raises to critical at export are among them, read with the rules the inspection ran with). A decision on a Fix or a rule group (`fix:` and `sub:` nodes) counts for the critical and unsure rows it covers: the reviewer is shown every one, the node record lists the rows covered (`applies_to`) and the rows left out (`except`), and each covered row keeps its own per-site record, so the trail stays per row. A rule, an area and a place decision never count. A critical or unsure outlier is left out by the server whatever the request lists. A group or Fix decision never changes a row the reviewer decided alone, whatever its severity: the row keeps its own decision and the node record names it in `kept_own`; the app says "N rows kept their own decision", and the explicit action `POST /api/projects/:id/decisions/:decision_id/apply-to-kept` applies the decision to them, writing one record per row whose `replaces` names the record it replaced (the row's own record stays in the file). Which rules each route reads: the rules the inspection ran with, its rule snapshot (`export_rules`, section 14), never the live library, so every route and the release gate read the same rules. The decision route, apply-to-kept and the remediation work set read them strictly (`load_review_corpus_strict`: rules that are not kept, do not verify against the run's pin, hold no rule or come from a corpus that did not load in full when the inspection started (#628, the refusal names the file) are an error, a 503 `corpus_unavailable` with nothing recorded and the snapshot's own reason, which names the backfill command for a run saved before snapshots); the export-gate route reports the problem on the gate (`ExportGateView.corpus_problem`), which the Queue's group actions read and wait on; the shell, tree and reviewed-report reads show no rule data and report nothing, because they show counts and marks and feed no write; the export refuses without verified rules (section 14). Apply-to-kept runs the decision route's hold check and changes only a row in `kept_own_applicable` (still decided alone, the own record older than the group decision, not a merge or a restore) (outside review item 2; #611) |
| 13 | confidentiality marking | every workbook sheet's footer carries the confidentiality line naming the client, and it is the PDF's line |
| 14 | manifest | every manifest hash equals the archive member's hash and every member is listed. A client package whose manifest records an incomplete run is refused. |
| 15 | provenance | an internal package's README provenance lines equal the manifest's. A client package's README carries none of them. |
| 16 | unsynced reviewer changes | the review screen holds no change the decision store has not accepted (an undo whose revoke has not landed would export the decision the reviewer took back) |
| 17 | reviewer decision on split rules | every rule that is split between options with no convention, in a repo, carries the reviewer's ruling for that repo (an option accepted, or the rule left to the client) before a client package leaves (`release_gate/split_rules.rs`). A split rule is decided for a rule in a repo, never for a row. |
| 18 | one fix per row | every row has a Fix, the tickets and the Fix plan list the same Fixes once each (a ticket is one Task and names the Fixes it covers), the PDF's escalation list has one entry for each escalated place and its top three are three distinct Fixes (item #1); also one row per place |
| 19 | client text style | no em dash, en dash or multiplication sign in any file a client receives (PDF text, every workbook string, every CSV and JSON file, the README). Skipped for an internal package. |
| 20 | internal notes kept out | no package, client or internal, carries the operator's rewrite advisory or one of its names |
| 21 | operator paths kept out | no file of any package names a folder of the machine that made it: the home folder, the state folder, the scan copy and temp folders, or a repo's clone folder. A path such as `/home/node` quoted from the client's code is not a hit. Held for every package, internal included (`release_gate/operator_paths.rs`). |

**Which checks an internal package skips.** The gate has one rule: every problem blocks, and there is no
warn tier (`GateReport::is_clean`). An internal package released with `release_internal`
(`allow_incomplete` in `gate_report`) skips the checks that wait on a reviewer or on client facing
text: reviewer decision on unverified evidence (7), on restored findings (9), on split-out problems
(10), on flagged findings (11), on critical and unsure findings (12), on split rules (17), the junk
content part of finding content (6), client text style (19), and the incomplete run refusal inside the
manifest check (14). It still applies secrets, dataset set, dataset parity, row parity, counts, the
tool claim part of finding content, decision records behind merged rows (8), confidentiality marking,
the rest of the manifest check, provenance (with the rule that an internal README carries the
provenance lines), unsynced reviewer changes (16), one fix per row, internal notes kept out and
operator paths kept out.

**A rule corpus that did not load in full (#628).** Before anything is built,
`build_product_package` refuses an inspection whose rule corpus did not load in full when it started:
a rule file that did not parse, or a corpus folder that is missing, empty or cannot be walked
(`rule_snapshot::refuse_unloaded_rules`,
read from the failures the scan recorded on its report). The rules such an inspection ran with are
short of the rules that did not load, so a row one of them would raise to critical at export would
ship as an ordinary row and could be covered by a group decision. The refusal is a
`SnapshotRefusal` with the reason `rules_not_loaded`; the app returns it as the 422 `{ ok: false,
gate: "rule_snapshot", reason, message }` every rule snapshot refusal uses and `camerata inspect`
fails with the same message. The message names each file (or the corpus folder) by its path,
never client data. The fix is the corpus and a new inspection: the rules that did not load never
ran. An internal export is refused the same way. Section 14 has the read side.

**The headless export.** `camerata inspect` has no reviewer, so its package carries no decisions
(`json/decisions.json` holds none). A client export with any critical, unsure, unverified, restored,
split-out or split-rule row is therefore refused by the gate and `inspect` exits 3 by design: those rows
need a decision that only the review screen can record. An internal run (`--internal`) is released with
`release_internal` and skips those checks.

The
comparison logic is production code the export tests call. A refusal is a `GateFailure`: its
`Display` is the fail-loud block (every field redacted by `Problem::new`), the HTTP route returns
422 `{ok:false, gate:"release", message, problems}`, and `camerata inspect` exits 3 and writes
nothing. The PDF-only route checks `data.json` before Typst runs.

`camerata release-gate <zip>` runs the same checks over a zip on disk (exit 0 clean, 3 blocked, 2
could not run); build with `--features pdf-text` to check the PDF's rendered text too.

**What is in the product package** (`build_product_zip` in `crates/server/src/lib.rs`, the expected
set in `release_gate/consistency.rs` `dataset_set_problems`; the gate refuses a missing promised
file and an unexpected one). `<stem>` is `camerata-inspection-{repo}-{sha}`.

| File | What it is |
|---|---|
| `<stem>.pdf` | the report to read first: cover, executive summary, scorecard by area, severity by effort matrix, the problems with citations and fixes, what is healthy, the dependency snapshot and how the inspection was done. Ruled out problems are left out and counted once in the methodology section. |
| `<stem>-findings.xlsx` | the working list for the engineers: Start here, Glossary, Fix plan, All problems, Needs a decision, Your conventions, Departures, Dependencies, Rules checked, Ruled out and Not checked; for reviewers All source rows, Reviewer decisions and How problems were grouped (the names are `xlsx_export/vocabulary.rs`; a several repo project adds the Patterns across services sheet) |
| `json/inspection.json` | every row that was not ruled out, of every kind, wrapped with the report's summary counts. For scripts and CI. |
| `json/decisions.json` | every decision record the report was reviewed with |
| `README.txt` | what each file is (`product_export_readme`) |
| `manifest.json` | the list of files with a checksum for each, written last over the final bytes (it never lists itself), and the provenance |
| `csv/<dataset>.csv` and `json/<dataset>.json` | one pair for each of eight datasets (`DATASETS`): `all-findings`, `deviations`, `conventions`, `not-assessed`, `dependencies`, `false-positives`, `coverage`, `rules-applied`. `all-findings` holds the same rows as `json/inspection.json`, flat. |
| `csv/tickets.csv` | one ticket for each Task (section 6q): one thing a developer needs to do, covering one or more fixes that still have places to change, with columns for a Jira, Linear or GitHub Issues import (title, description, priority, labels, estimate, Task id, Fix ids, places, place list). Every Fix of the Fix plan is on exactly one ticket. A place ruled out or accepted as a risk is on no ticket. No JSON sibling. |

An internal package (`--internal`, `ReportOptions.internal`) is the operator's own review copy. It
carries what the client package must not: the review flags (Possible false positive, a column in the
workbook's technical band and a key in `json/inspection.json`), the held rows marked held, and, for a run
that did not complete, the INTERNAL INCOMPLETE marking (`INTERNAL_INCOMPLETE_README_LINE`). It is
released only by `release_internal`, and the client text style check does not apply to it.

**Operator only files** (never in any zip, client or internal; `release_gate/operator_only.rs` and
the "internal notes kept out" check hold the rewrite advisory to this): the pipeline integrity ledger
(`<key>.ledger.json`), the failure report (`.failures.json`, `.failures.md`), the rewrite advisory
(`.rewrite_advisory.json`, `.md`, `.history.jsonl`), the agent finder's run record and comparison
note, the duplicate check's answers (`duplicate_checks.json`), the cost checkpoint, the run folder
and everything in it. Where they are: section 6i.

**Merged sites and the CSV (D5).** A merged finding's absorbed sites (`also_locations`) are
redacted where the merge builds them and again by `sanitize_finding_text` before any dataset,
workbook or PDF field is built (snippet and headline of every site); a test runs a credential
through a merged site into `json/inspection.json`, every CSV and JSON dataset, the workbook and the
PDF's data, with `terse_output` on and off. The export that was refused in the efficiency run
held no credential: the `also_locations` CSV cell is compact JSON, and scanned as ONE string a
rule id naming a key beside an environment variable NAME (`NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=`)
read as a named secret literal. The secrets check now scans a CSV cell that holds a JSON list or
object BOTH ways and reports the union: parsed and walked string by string as it does
`json/inspection.json` (which also sees an unquoted `.env` line inside a snippet), and as one string
(which also sees a value whose name sits in a neighbouring field). The one shape skipped, on the
one-string pass only, is a named secret literal whose "value" is itself an environment variable
name (upper case, underscores, fewer than four digits). A real key inside the cell, quoted,
escaped, nested or split from its name across fields, is still found.

*An HTTP header name is not a credential (D6).* The faktura and lumen exports were refused on the
`also_locations` cell: a merged CORS site whose snippet names `Access-Control-Allow-Credentials`
(32 characters) or `Access-Control-Allow-Origin` (27) beside a rule id ending in `CREDENTIALS`
read, on the one-string pass, as a secret literal whose value is the header name. That pass now
also skips a value that is an HTTP header name: two or more alphabetic words joined by `-`, all
Title-Case or all lower case, EVERY word taken from a fixed list of header words
(`HEADER_WORDS`). The list is closed on purpose: an unlisted header stays refused (the gate fails
closed), and `Correct-Horse-Battery-Staple`, a hyphenated random token, or a real key next to a
header name in the same snippet or the next site are all still found. Tests use the two stored
cells and the planted-key cases.

**Known limits.** A finding's `path` and `repo` are not rewritten (a file named after a key is
caught by the gate, not redacted). Calls that pass `repo_read_dir` give the model on-demand read
access to the raw checkout; the inspection passes do not use it, the governed-dev flows do. The
joined-lines PDF text scan can glue a prose word onto a wrapped key (it still reports the real
key). Row parity does not re-run `req_d2`'s count reconciliation at runtime.

---

## 6d. The inspection run, stage by stage

> Added 2026-11-18. This section lists what one inspection does, in order, with the file that does
> it. Two entry points run the same steps: `camerata inspect`
> (`crates/cli/src/inspect_cmd.rs`, function `run_inspect_pipeline_with`) and the app's scan job
> (`crates/server/src/lib.rs` `onboard_audit_start`, with its settings from
> `crates/server/src/routes/scan_jobs.rs` `run_controls_for_project`). The command line is
> followed below because it is one function that can be read top to bottom. Where the app differs,
> the text says so. Sections 6e to 6j go deeper on single parts.

### The order of one run

| # | Step | Where | Model call | What it writes |
|---|---|---|---|---|
| 0 | Check the arguments and the client lock. Refused here: a missing `--client`, a bad `--efficiency` entry, a bad spend limit, the finder settings that cannot go together, a `cli` backend or a non-Anthropic model on a client engagement. Nothing has been read or spent. | `validate_args`, `require_client_lock` | none | nothing |
| 1 | Name the repos (`--repo-name` or the folder name), find the state paths, sweep two bookkeeping files an older binary left in a repo | `resolve_sources`, `state_paths`, `clean_legacy_repo_file` | none | `<state>/<key>.repos.json` for a several-repo run |
| 2 | Detect the stack and propose rules, then take the curated default selection (the rules a first untouched onboarding pre-checks) | `onboard::scan_repos`, `curated_rule_selection` | none | nothing |
| 3 | Load the corpus once and split the selection. Rules the corpus marks `inspectable = false` leave the scan set here. | `split_scannable_rules` | none | nothing |
| 4 | Resolve the backend (`resolve_backend`) and the mode (`resolve_scan_mode`: Message Batch on the API backend unless forced or `batch_default` is off, real time on the CLI backend with a printed notice) | `inspect_cmd.rs` | none | nothing |
| 5 | Only for `--resume`: open the saved run (`open_for_resume`, the checks of section 14). It keeps the group reviewer model the run started on and re-checks the client lock on every model the run will call. A new run is created at step 7b. | `run_store.rs` | none | nothing yet |
| 6 | With a spend limit, check that every model the run will call has a list price. On the `cli` backend, check each model against the installed Claude Code version. | `RunControls::refuse_if_cap_unenforceable`, `cli_version_refusal` | none | nothing |
| 7 | Print the pre-flight estimate before the first call (section 6j). With the agent finder, also work out the plan the cost checkpoint projects from (`preflight::checkpoint_plan_for_run`, the producer the app's scan job also calls). | `preflight::build` | one free token count on the API backend | nothing |
| 7b | A new run is saved from here on (`RunStore::create`): the plan of parts, every part pending, is written before any work starts, and every model reply is stored as it returns. The cost checkpoint starts recording into the run folder. | `run_store.rs` | none | `<state>/runs/<run-id>/run.json`, `lock.json`, `calls/`, `batches/`, `prior_manifest.json` |
| 8 | Per repo: read the files, then the deterministic floor, the architectural checkers, the clone candidates and their judge, the finder, the merge stages, the corpus severity bounds, the fix stage and the evidence check (next table). | `onboard::audit_repos_with_llm_controlled` | the finder, the clone judge and the fix stage | stage checkpoints under the run folder |
| 9 | The mechanical preview tools: `ruff`, `eslint` and `semgrep` read the code as data. `cargo clippy` builds the crate, so on a client engagement it runs only with `--run-client-tooling` (`ScanTool::executes_repo_code`, `crates/server/src/scan_tools.rs`). The ledger and the report say which ran. | `merge_scan_preview` | none | nothing |
| 10 | The runtime and framework end-of-life audit, the dependency audit (OSV), the KEV and EPSS enrichment | `runtime_audit`, `dep_audit`, `vuln_intel` | none | ledger stage `dependency-audit-merge` |
| 11 | The evidence of violation gate, then the corpus severity bounds over the final rows | `apply_evidence_gate`, `apply_scan_severity_bounds` | none | ledger stage notes |
| 11b | Rule fit (section 6p): the engine's own match, then the rule fit judge for the finder-named ids still undecided. A failed judge call is a failed part: the run is incomplete until a recheck has asked again. Skipped where the compliance gate blocked the AI review. | `rule_fit::judge::fit_invented_rules` | one call per 10 undecided ids | the `rule_fit` block on the ledger, stage telemetry |
| 12 | The group reviewer (stage 2, section 6g). Skipped where the compliance gate blocked the AI review. | `group_review::review_scan_report` | one call per rule | `checkpoints/`, stage telemetry |
| 13 | The possible-duplicate check (section 6h). A failure is a run note, never a failed part; an outage stop that trips during it stops the run like any stage's. | `possible_duplicate::check` | one call per 20 candidate pairs | `duplicate_checks.json` in the run folder |
| 14 | Settle the tool causes after the group reviewer has re-sorted the rows | `settle_tool_causes` | none | nothing |
| 15 | Save the incremental baseline. In `camerata inspect` only when nothing failed and the finder was the engine finder (`inspect_cmd.rs`). The app stores it after every scan with no such condition, in a different file: `scan_cache.put` in `crates/server/src/lib.rs` writes `<data dir>/camerata/scan-cache.json`, one store keyed by project id, and only when there is an active project (`<data dir>` is `CAMERATA_DATA_DIR`, else the platform data directory, `app_dirs::camerata_dir`), so the next engine finder scan with the default incremental setting re-audits only the changed files. **The agent finder is never incremental:** the app reads the stored baseline only when `uses_prior_manifest(incremental, finder)` is true (`incremental && finder != Agent`, `crates/server/src/lib.rs`, both scan entry points), so an Agent run that asks for an incremental scan runs in full, with no prior manifest; and `camerata inspect` refuses an agent run when an earlier baseline exists unless `--full` is given. The stored baseline is still written after an agent run, and a later engine finder run can read it. Record the working tree as it now stands in the run. | `save_manifest`, `record_tree_end` | none | `camerata inspect`: `<state>/<key>.cache.json`; the app: `<data dir>/camerata/scan-cache.json`; both: `tree_at_end` in `run.json` |
| 16 | Render the ledger summary. Write the ledger and the failure report, before the seal. | `render_ledger_summary`, `failure_report::write` | none | `<key>.ledger.json`, `<key>.failures.json` and `.md` |
| 17 | Seal the report. After this no row can be added. | `ScanReport::seal` | none | nothing |
| 17b | After the seal and before the release gate: write the rewrite advisory. With the agent finder, also write the finder run record and any `--compare-with` note. | `rewrite_advisory::write`, `finder::write_finder_run` | none | `<key>.rewrite_advisory.*`, `<key>.finder-run.json`, `<key>.run-difference.md` |
| 18 | Build the package and run the release gate (section 6c). A client export of a run that did not complete is refused before anything is built. | `release_product_export` | none | the zip, only on a clean gate |
| 19 | Tell the run store whether it finished and whether the export was written | `finish_run` | none | `run.json` status |

Steps 16 and 17b come before step 18 on purpose: a run the release gate refuses still leaves its ledger,
its failure report and its advisory.

### Step 8 in detail (per repository)

The order below is the order of `crates/server/src/onboard.rs` `audit_repos_with_llm_controlled`.
A deterministic-only scan (`run_ai_review` false, or the compliance gate blocking the AI review)
skips every model call in this table and keeps the free steps.

| Step | What it does | Model |
|---|---|---|
| Files | The gitignore-aware walk of section 6, minus vendored, generated and binary files and files over the size caps. Files left out are listed in the report's coverage notes, never dropped silently. | none |
| Floor | The deterministic floor rules (the secrets floor and the gate's own rules) | none |
| Architectural checkers | The deterministic checkers (migration replay and the rest) that an armed rule needs | none |
| Clone candidates | The duplicate-code candidates, then the clone judge answers them in batches of 16 (`clone_advisory::BATCH_SIZE`). Runs only when a clone rule is selected. | the clone judge model |
| Finder | Either the engine finder (the next table) or the agent finder (section 6e). It replaces `audit_repo` as a whole. | scan and calibration models, or the finder model |
| Merge | Same-rule same-place dedup (`dedup_findings_keep_max_severity`), then `collapse_identical` (identical rows fold into a survivor and stay on its `flagged_by`), then `group_semantic` (writes `group_path`, `group_role` and `possible_duplicate_of`, removes nothing). Section 6l. | none |
| Severity bounds | `apply_scan_severity_bounds` (section 6h) | none |
| Fix stage | One concrete fix per row (`generate_fix_specifics_in`). Runs as batches when the run is a batch run. The rule's own authored fix replaces a fix the checks turn down, and the row is labelled a Standard fix (section 14). | the fix model |
| Evidence check | Open each row's file and look for the quoted code within 3 lines of its line. A row where it is not found is marked `evidence_unverified` and held, never dropped ("The evidence check" below). | none |

### Where each stage is documented

The table above is the order of `camerata inspect`. This table maps every stage of the pipeline, and
the parts that sit beside it, to the section that explains how it works. (The numbers are the audit's
stage numbers, not the steps above.)

| Stage | Section |
|---|---|
| 0 argument checks and the client lock | 6d step 0, 6f "The client lock" |
| 0a `--plan-only` | 6k |
| 1 to 3 repos, state paths, stack detection, rule selection, backend and mode | 6d steps 1 to 4, 6j "The two backends" |
| 4 price check and pre-flight | 6j |
| 5 run store and engine pin | 14 "Layout", "Resume rules" |
| 6 file walk, scope and counting | 6 "Gitignore-aware file walking", 6i (excluded by agreement) |
| 7 deterministic floor | 6 "`onboard.rs` deterministic scan" |
| 8 architectural checkers | 6 "Mechanical and architectural rules in the scan" |
| 9 clone check | 6 "The clone detector and the Wave C clone rules"; the recheck redo path in 6k |
| 10 redaction for the model | 6c, 6e "Secret redaction before the model sees code" |
| 11 agent finder | 6e |
| 11' engine finder | 6d "The engine finder", 6 "`ai_audit.rs`" |
| 12 collapse, 13 grouping pass | 6l |
| 14 severity bounds | 6a "Severity: an authored floor and two ceilings", 6h "The severity line" |
| 15 fix text | 6d "The fix stage", 14 "Standard fixes (D8)" |
| 16 evidence check | 6d "The evidence check" |
| 17 Fix merge and place merge | 6l |
| 18 external tool previews, tool provisioning | 6 "Scan-time deterministic preview", 6d "Tool provisioning" |
| 19, 19a runtime and dependency audits, evidence gate | 6a, 6d steps 10 and 11, 6m (dependency Fixes) |
| 20 group reviewer | 6g, 6l |
| 21 duplicate check | 6h |
| 22 settle tool causes | 6h "One cause per problem" |
| 23 ledger and integrity accounting | 6b "The two accounting rules" |
| 24 failure report, seal, site keys, Patterns across services | 6a "The report seal", 6l |
| 25 package build | 6a "The client deliverable", 6c "What is in the product package" |
| 26 release gate | 6c "The gate" |
| 27 finish and exit codes | 6i "Exit codes of `inspect`", 14 |
| batch mode, stage checkpoints | 6d "Batch mode and stage checkpoints" |
| spend limit, cost checkpoint | 6j |
| resume, rerun, recheck | 14, 6k |
| key reader (#574) | 7 "Stable key reader (#574)" |

### The fix stage (`ai_audit/fix_stage.rs`)

One fix is written for each row by `generate_fix_specifics_in`, from the row's quoted code and 8
lines of the file on each side of it. The model is the fix model (`resolve_fix_model`: the explicit pick, else
Haiku 5.5 while `fix_on_haiku` is on, else the calibration model, else the scan model) at effort `low`
(`FIX_STAGE_EFFORT`). Rows go in batches of `FIX_BATCH_SIZE` (25) calls through the shared stage runner,
as a Message Batch on a batch run. Every returned fix is self-checked: an identifier the fix names must
occur in the evidence given for that row (identifier grounding), it must not contradict the row's own
detail, and it must not leak the method. A row whose fix fails is sent again with a note saying what was
wrong, in up to `MAX_FIX_REGENERATIONS` (2) rounds, then once alone (the single row round). A row
whose model call failed in transport gets one more try at the end of the stage. With `fix_prefilter` on,
a row with no surrounding code to ground a model fix in (line 0, or a file that is not among the scanned
files) and a rule that has an authored fix is given the rule's own fix without a call.
A row the model answered and the checks turned down in every round is not a failed part: it ships the
rule's own fix instantiated against the row's identifiers, labelled a Standard fix (section 14, D8).
Work that never ran (a transport failure, the spend limit, an outage stop) stays a failed part. The
stage resumes per site key (`fix_<repo>`).

### The evidence check (`onboard/evidence_check.rs`)

`verify_and_record` runs over a repo's finished rows, before they join the report. For each row with a
quoted snippet it opens the file from the scanned tree and asks whether the snippet, with whitespace
normalised (every run of whitespace becomes one space, ends trimmed), occurs within
`EVIDENCE_WINDOW_LINES` (3) lines of the row's cited line, on either side. The model counts lines badly,
so one or two lines off is the usual honest error; further than three the quote is not where the row
says. A row where it does not is marked with the `evidence_unverified` capture (a sentence saying why).
It is held for review, never dropped, and its text is never changed. The release gate refuses to export
it without a reviewer decision (section 6c, check 7).

Exempt kinds (`Exempt::ALL`, one list): a row with no snippet, a row that cites no line (line 0), an
informational row (a convention, no convention or not assessed), a dependency advisory (its snippet is
`package@version`) and an outside tool's row whose snippet is the tool's own message. The exemption is
for the quote only: a row that cites a file that is not there is held even when exempt, and so is a
model-written row on a file that exists but was not among the admitted files (the disk fallback is for
deterministic rows only). A file that was not among the scanned files (over the scan's size cap, or
unchanged on an incremental run) is opened from disk up to 8 MiB. An absorbed site (`also_locations`) is
checked too, and a failing one marks its row. A collapse never launders the mark: the survivor takes it
(section 6l). The counts go to the ledger (`record_evidence_check`).

### Batch mode and stage checkpoints

`resolve_scan_mode` picks the mode: a Message Batch on the API backend unless forced to real time or
`batch_default` is off, real time on the `cli` backend (it has no batches API). Batching is by stage:

| Stage | Can batch | How |
|---|---|---|
| Scan passes (engine finder) | yes | `batch_mode::submit_round` |
| Alternatives, detail regeneration, calibration (engine finder) | yes | `stage_batch::run_stage` |
| Fix generation | yes | `run_stage` |
| Group reviewer, and its rule-level summary | yes | `run_stage`, `mode_and_api(llm, cfg.batch && !cfg.cli_backend, ..)` |
| Possible-duplicate check | yes | `run_stage` (section 6h) |
| Rule fit judge | yes | `run_stage` (section 6p); real time in a recheck |
| The agent finder | never | a live conversation with tools |
| The clone judge | never | `clone_advisory`, real time |
| The deep tier | never | real time |

`run_stage` is the one loop for every post-scan stage: one request for each item, sent as a batch or in
parallel (`Parallel`: adaptive concurrency, a 429 or an overloaded answer halves the permits and holds
new requests for the provider's `retry-after`, fifty successes give one back, and a rate limit that lasts
the whole of `rate_limit_deadline`, six hours by default, fails the item). Every item ends absorbed,
resumed or failed with a class and a reason; nothing is skipped silently. Every request passes
`ensure_request_fits` and a request that does not fit is a failed part, never sent and never cut. A
batch is split by request-body bytes (`MAX_BATCH_BODY_BYTES` 192,000,000, a quarter below the API's 256
MB limit) and by the API's per-batch item cap (`BATCH_CAP`, 100,000), each sub-batch is gated by the spend limit and the outage
stop before it is submitted, and a poll tick touches the job.

With the run's checkpoint folder in scope a stage writes three files under `<run>/checkpoints/`, named
for the stage (a stage that runs on two repos uses two names, `fix_<repo>`):

| File | Holds |
|---|---|
| `<stage>.jsonl` | one line for each absorbed item, keyed by its site key (or by the item id), with the usage it was billed and the reply text it was absorbed from |
| `<stage>.batches.json` | every batch the stage submitted, with the item keys it carries and whether its rows have all been dealt with |
| `<stage>.intents.json` | the intent to submit, written before `submit` is called, so a batch the provider accepted but whose id was never saved is recognised on resume as possibly orphaned |

A resume reads them: an absorbed item is not sent again (its usage is put on the meter, so the ledger
never shows a zero-token stage), a batch that has not settled is polled and fetched by id and **never
submitted again**, and only an item with no result and no live batch is sent. A stage whose item is one
call about several findings (detail regeneration and fix generation) resumes finding by finding through
`resume_held`, because the new run need not build the same calls. A rerun (section 6k) reads no
checkpoint but the finder's.

### Tool provisioning (`pinned_tools.rs`, `tool_provisioning.rs`)

Camerata is self-contained (#587): every scan tool, every runtime a tool needs and Typst are
downloaded on first use into `<data dir>/camerata/tooling/` (`CAMERATA_TOOLING_DIR` overrides it),
each at a pinned version, checked against a SHA-256 built into Camerata before it is unpacked, and
started by absolute path with `ToolEnv::child_path` (Camerata's runtime folders, then
`/usr/bin:/bin:/usr/sbin:/sbin`). Nothing is taken from or added to the user's `PATH`.

| Component | Version | How it is obtained | Pinned by |
|---|---|---|---|
| `ruff` | 0.17.5 | release archive from github.com/astral-sh/ruff | SHA-256 per platform (`pins.rs`) |
| Node.js (for `eslint`) | v24.22.3 | release archive from nodejs.org/dist | SHA-256 per platform |
| `eslint` and plugins | 9.39.5 | `npm ci --ignore-scripts` from the embedded `assets/eslint/package-lock.json`, staged and published with one rename | npm integrity hashes in the lockfile |
| CPython (for `semgrep`) | 3.12.16 (python-build-standalone 20261110) | release archive from github.com/astral-sh/python-build-standalone | SHA-256 per platform |
| `semgrep` | 1.185.0 | pip `--require-hashes` from `assets/semgrep/requirements.txt` (68 packages), pypi.org | a hash for every package |
| `osv-scanner` | v1.9.2 | release binary from github.com/google/osv-scanner | SHA-256 per platform |
| `typst` | 0.15.0 | `.tar.xz` release archive from github.com/typst/typst, unpacked in process (`lzma-rs`) | SHA-256 per platform; typst publishes no checksum file, so each value is the hash of the official download, and the Linux x86_64 one equals the value `scripts/ci-install-typst.sh` already pinned |
| `cargo clippy` | the machine's | not provisioned: builds with the repository's own Rust toolchain | |
| `claude` | the machine's | not provisioned: an AI review through Claude Code uses the machine's install and sign-in | |

Platforms: macOS arm64, Linux x86_64 and Linux arm64. Intel Macs are refused before any model
call. **The tool set** (`pinned_tools::required_tool_set`) is derived from the stacks detected and
the rules selected; Typst is in every inspection's set (the PDF), and `cargo clippy` and `claude`
are listed as "not provisioned". `camerata inspect --plan-only` and the pre-flight print it under
`== TOOLS ==` with each component's state (`tool_set_report`, which reads the disk only). The run
provisions it before its first model call (`provision_tool_set`); a client run that needs a
component with no build for this machine, or any run whose download or checksum fails, is refused
before any model call. A provisioning failure mid-run stops the run (#582). The report export
provisions Typst on first use as well (`pinned_tools::typst_for_report`), and the dev loop's
Python check runs the pinned ruff through the provider the server's router registers
(`register_ruff_for_layer2_checks`).

Downloads are HTTPS only, from each artifact's official location only (`fetch::is_official_url`),
capped at 256 MB. An install goes verify, stage, record, rename, marker, under a per-tool lock (osv-scanner
starts once with `--version` between rename and marker, so a binary that never answered is never
marked installed); a stale
staging folder is swept. The record (`.camerata-files.sha256`) holds the SHA-256 of every file the pin
lists, and `fetch::is_installed` requires each file to still match it (hashes are cached per process
by path, size and modification time), so a corrupted install is reinstalled, or refused offline,
never run. A run that finds another run holding a tool's lock prints "Waiting for another Camerata
run to finish installing <tool>." once. The first-run harness's source
(`OfficialReleaseSource::for_the_first_run_harness`) exists only in test builds. Every downloaded
program and package is listed in `docs/THIRD_PARTY_NOTICES.md`, which
`pinned_tools/notices_tests.rs` holds to the pins, the eslint lockfile and the semgrep requirements.
`CAMERATA_OFFLINE=1` makes a missing tool a refusal, never a download, and a cargo test process can
neither reach the official fetcher nor provision into the real tooling folder
(`crates/cli/tests/no_test_downloads.rs`). The test fixtures (`pinned_tools::fixtures`) serve fake
archives under real checksums, and `seed_fakes_under_the_real_pins` seeds a folder a spawned
`camerata` binary reads offline (with a copy of the test machine's Typst, so its PDFs are real).

**Version probe deadline (#801).** Every tool `--version` probe the engine runs, except the Claude
Code version check named at the end of this paragraph, goes through one helper,
`camerata_checks::version_probe::run_version_probe`, which appends `--version`, closes stdin, sets
`kill_on_drop` and waits at most a deadline. The steady-state deadline is `VERSION_PROBE_DEADLINE`
(60 s) for eslint's own probe, the pinned npm's probe and the manifest checks' pinned-tool probe.
The first start of a freshly installed program uses `FIRST_START_LIMIT` (120 s), because a first
start can wait on the system's one-time check of a new binary: the downloaded artifacts start
through `first_start`, semgrep through `semgrep_answers_version` after its pip install. A probe that
does not answer in time is killed, and provisioning stops with `ProvisionError::NoAnswer`: "<tool>
did not answer --version within <deadline>, so the probe was stopped and <tool> was not used". It
never reads as an installed tool. An already provisioned eslint that does not answer is that stop
too, not a reinstall. The Claude Code version check (`crates/llm/src/claude_version.rs`) has its own
bound of 20 s with the same kill and the same refusal; it lives in a crate that cannot reach the
shared helper.

**Proofs.** `crates/cli/tests/inspect_clean_container_e2e.rs` runs the real binary with only basic
utilities, a stand-in `claude` and recorders of "the user's own" tools on `PATH`; the CI job "Clean
container inspection" (`scripts/ci-clean-container-inspection.sh`) runs it in a bare `ubuntu:24.04`
image with no `python3`, `node`, `git`, `typst` or `ruff`, its PDF rendered by the official Typst
release installed through its real pin. The real first-run download and checksum check is the
on-demand `real_first_run_provision` test (`--ignored`, needs the network).

### The engine finder (`ai_audit::audit_repo`, `audit_run.rs`)

The Engine finder is being removed (#283). What happens to each of its files, tests and callers
(keep, move or delete, and why) is in
[`docs/design/engine-finder-removal-ledger.md`](design/engine-finder-removal-ledger.md);
`crates/server/tests/engine_finder_removal_ledger.rs` fails when a file under `ai_audit/` has no
row there, when a file the caller sweep finds (the search terms are in the ledger and in the
test's `SWEEP_TERMS`) has no caller row, when a row gives no reason or when a file marked move or
delete defines a `pub` item other code uses and its row does not say where that item goes.

| Step | What it does | Model |
|---|---|---|
| Alternatives | For each rule with several options, one call decides which option the repo follows, that no convention exists or that the rule does not apply. Rules marked `violates` in the chosen option become defect rows. Skipped for a rule the operator forced. | the scan model |
| Scan passes | Each file chunk is checked against the rule batches its routing group allows. A Message Batch on the API backend, parallel calls otherwise. | the scan model |
| Resolution round | One more pass over files that earlier passes asked to see | the scan model |
| Dedup and merge | Keep the highest severity for the same rule at the same place | none |
| Detail regeneration | With `terse_output` on, the full explanation of each surviving row is written once here | the scan model |
| Calibration (stage 1) | One verdict per site: severity, `real` yes, no or unclear, effort, a one line reason | the calibration model |
| Kinds and information rows | Deviation kinds, then the convention observed, no convention and not assessed rows | none |

### What the agent finder skips

With `--finder agent` (or the project's Finder set to Agent) the alternatives, scan passes,
resolution round, detail regeneration and calibration steps do not run. The finder returns the same
values `audit_repo` returns, so every step after it is unchanged. The model roles of such a run are
the finder, group review, fix generation, the rule fit judge, the duplicate check and, when a clone rule is selected,
the clone judge (`cost_cap::models_the_run_will_use`).

### The eleven model-call stages

`crates/server/src/stage_telemetry.rs` `Stage::ALL` lists them in pipeline order. It is not a hand
list: the `stages!` macro declares the `Stage` enum and `Stage::ALL` from one list of variants, so a
new stage is in `Stage::ALL` the moment it exists (#614). The label is what the telemetry table prints.

| Stage | Label | Model setting |
|---|---|---|
| Scan passes | `scan` | scan model |
| Alternatives | `alternatives` | scan model |
| Detail regeneration | `detail` | scan model |
| Calibration | `calibration` | calibration model |
| Group reviewer | `group-review` | group review model |
| Fix generation | `fix` | fix model |
| Deep tier (off unless asked for) | `deep` | scan model |
| Clone judge | `clone-judge` | clone judge model |
| Agent finder | `finder` | finder model |
| Possible-duplicate check | `duplicate-check` | duplicate check model |
| Rule fit judge | `rule-fit` | rule fit model |

### The Run figures panel (operator only, #293)

After a run, the Inspection screen shows a **Run figures** panel under the agent activity drawer
(`crates/ui/src/cockpit/scan/run_figures_panel.rs`; the model, tables, formatting and copy text are
pure, in `crates/ui-core/src/run_figures.rs`). It is metrics only and never part of the client
package. One table; buttons switch the views Summary, Stages, Agent roles, Models and Batches, and
**Copy** copies every figure as plain text, one per line. A figure the run did not record reads "not
recorded", never zero. It has two sources, read separately:

* the report the screen already holds (`ScanReportView` keeps `code_lines`,
  `code_lines_by_language` and `ledger` as raw JSON, read only through `run_figures_report()`): lines,
  files read and not read by skip reason (files in scope = read + not read; coverage = read over in
  scope), the language count, and the ledger's stage figures (calls, tokens in, out and cached with the
  cache hit share computed as `StageUsage::cache_hit_share` does, models, busy time, first and last
  call, batch wait);
* `GET /api/inspections/:id/figures` (read-only, `run_store::figures::record_figures`, the shared type
  `camerata_api_types::run_figures::RunRecordFigures`): the wall clock summed over the run's session
  segments (first run and each resume) and the session count, and per batch stage how many batches
  are submitted, processing or ended. It reads `run.json`, `batches/*.json` and each stage
  checkpoint's `*.batches.json`, counts batches per stage and names none (a batch no checkpoint lists
  counts under the scan passes). The run id is checked to be letters, digits and dashes before any
  folder is read, and a 404 carries no path. Processing is told apart from submitted by the batch
  file's `last_status`, the provider's `processing_status` at the last recorded poll
  (`JournalBatchApi::poll`, written only when it changes). A batch with fetched rows, or recorded as
  gone, is ended.

Agent roles group the stages (no role is recorded on its own; `STAGES` in `ui-core/src/run_figures.rs`):
Finder = scan, finder and deep tier; Reviewer = calibration, group review, rule fit, duplicate check and clone
judge; Writer = alternatives, detail and fix. No path, code, finding, batch id, run id, repository or
language name reaches the panel or its copy.

### How a failure is treated

The rule is run to completion: a deliverable never holds a failed or unfinished part.

* Every model call is retried inside the transport (`crates/llm/src/retry.rs`). What is left after
  the retries is a failure with a class (`camerata_llm::failure::FailureClass`): `transport`,
  `auth_or_billing`, `content`, `spend_limit`, `outage_stop`, `io` or `rate_limited`.
* A status code in error text (401, 403, 429, 500 and the rest) counts only as a whole number
  outside a URL, in the status position: no digit right before or after it, nothing inside
  `http://` or `https://` text and either right after "HTTP", "status" or "error" (or a JSON
  `"status"` or `"code"` key), right before its reason phrase ("403 Forbidden") or as a whole
  colon-separated part of the message ("403: ..." or "...: 503"). A random port (40379), a
  request id ("request id 403") or a byte count ("read 429 bytes") is therefore never a status,
  so it changes no retry decision. Where the error carries the real HTTP status (a typed
  failure), the status decides, and the fallback chain reads the text only without one
  (`is_retryable_for_chain_error`). The same rule (`failure::mentions_status`) serves every text
  classifier: the fallback chain's retry check, `classify_text`, the overload check
  (`is_overloaded`), the CLI retry reason and the usage ledger's rate-limit signal.
* The fallback chain's retry classes, read in this order: auth (401, 403, "unauthorized",
  "forbidden") is never retried; rate limit and quota (429, 402, "rate limit", "quota") and
  provider errors (500, 502, 503, 504 and their reason phrases) move to the next model, as do
  network failures (timeouts, refused or reset connections) and capability limits (context
  length, tool use not supported). Any other error, a plain 400 included, ends the chain.
* `transport` and `rate_limited` parts get one more try at the end of their stage. A `content`
  failure (the model answered and the answer was unusable) is never sent again unchanged. Each
  stage changes the request in its own rounds instead.
* Above the transport's quick retries sits the long network wait (`crates/llm/src/network_wait.rs`,
  owner's binding answer 2026-11-30): a call whose last attempt was a dropped connection (a failed
  connect or a lost connection with no HTTP answer, `failure::is_dropped_connection`, read from the
  attempt record by kind) is sent again, the same request, after 30 seconds, then 1, 2, 4 and 8 minutes (`NETWORK_WAIT_STEPS`,
  `NETWORK_WAIT_TOTAL` = 930 seconds, about 15 minutes). A short drop therefore costs minutes and the
  run carries on by itself with the result of an uninterrupted run. A stalled stream
  (`AttemptRecord::stalled`) and a reply that timed out after sending (`reply_timeout`) reached the
  provider and may be billed, so they are never sent again by this wait (the transport retries a
  stall once); a 5xx answer is the provider answering, so it does not wait either. Each comes back
  at once and counts toward the outage streak. An `auth_or_billing` failure never waits and ends
  every other call's wait. The wait sits on the run's model seam
  (`crates/server/src/network_wait.rs`, `run_model_seam`), so the finder, the fix stage, the clone
  check and the batch seam all wait the same way; the agent finder's own wire follows the same steps
  (`agent_finder/api_agent.rs`). Three surfaces build that seam, each with its own
  `operator_stop::RunControl` in scope (`with_run_control`) for the audit and for the stages after
  it (rule fit, group reviewer, possible-duplicate check): `camerata inspect`, the app's scan job
  (`start_audit_job`) and the synchronous `POST /api/onboard/audit` (`onboard_audit`, #699). The
  synchronous route saves no run, so its seam has no journal, and it never runs a batch
  (`synchronous_scan_mode`), so there is no batch to cancel. It has no job, so no cockpit Stop: the
  caller ending the request is its stop, and the request's work, a call waiting out the network
  included, ends with it and sends nothing more (`audit_endpoint_seam_tests.rs`).
* An outage stops the run (`run_health.rs`): a call whose whole network wait ran out while no real
  call of the run got through (a reply replayed from the run's journal never counts as one), three
  transport failures in a row that together span at least 120 seconds, or one `auth_or_billing`
  failure. Every part not yet sent is recorded as not run with class `outage_stop`. A rate limit
  neither counts toward the streak nor resets it. The stop trips the run's control
  (`operator_stop::RunControl`): every wait ends at its next step, the transport's quick retries read
  the stop after each sleep, and every later send or batch submit is refused, so nothing reaches the
  provider after the stop. The run is saved with the stop reason in `run.json`
  (`incomplete_reasons`) and the command exits 6, the "incomplete, resume me" code; an outage has no
  code of its own.
* Once the run is incomplete or stopped, no run-wide stage starts
  (`ScanReport::cross_repo_stage_refusal`): the group reviewer and the possible-duplicate check
  refuse unless every repository's finder and fix text are complete, and so does the rule fit judge
  (`rule_fit::judge::fit_invented_rules_in_scan`; a recheck calls the judge directly). Two failed
  parts do not hold these stages back, because a recheck of the saved run redoes them and they
  are not missing work of a repository (`onboard::is_redone_by_a_recheck`): a rule fit judge call
  that failed without stopping the run, and a clone check part whose reply could not be used.
  Held back by them, the stages would never run and a recheck could finish the run without them.
  A group reviewer that does not start is a failed part of its own, `group review`, of the class
  of what held it back, so the run stays incomplete until a resume runs it. After an
  outage stop no export is written at all, `--internal` included (issue #582): the pipeline
  saves the run as incomplete before the export phase and returns an outcome with nothing exported
  (`export_zip_bytes` 0, the summary says "nothing exported"), exit 6; a client run is refused as
  before. A stop that trips inside a run-wide stage is folded into the report and ledger by the
  stage itself: the group reviewer's `fold_spend_into_report`, and the rule fit judge's and the
  possible-duplicate check's own folds (`rule_fit::judge`, `possible_duplicate::check`), so the
  export gate reads it. The
  scan's deterministic merges do not run after the stop either (`ScanReport::scan_merges_refusal`,
  asked by `merge_scan_preview`, `run_runtime_audit` and `dep_audit::sources_to_audit` on every
  surface); each leaves one run note. The preview merge still reconciles the external-tool rows
  on its way out, with nothing attempted (`reconcile_external_tool_ledger`, issue #849): the
  scan's CI-tier rule loop records each such rule as "ran, 0 findings" before the preview pass
  runs any tool, so without it the saved report, the integrity gate and the internal export of
  the stopped attempt said a tool ran that never started. Each row now reads "did not run" with
  its reason, disclosed once however often the stopped pass is reached
  (`tests/outage_tool_rows.rs`). The stderr stop line (`inspect_cmd::outage_stop_line`)
  and the run's `incomplete_reasons` (written to `run.json`) name the trigger's own phrase
  (`OutageTrigger::phrase`): the provider not reached, a rate limit that would not clear or a
  billing refusal.
* **Older run folders.** Builds before the resume resend of canceled rows sent a canceled or
  expired batch row again in the same process, as a batch of its own; now the journal resends such a row on a resume
  (`StoredRow::needs_resend`). So a folder an older build wrote is not paid twice, the journal's
  submit first adopts a fetched, unlinked batch of the very same requests (every custom id among
  the items, and the hash of those items its key) that holds a paid answer for a row it would send
  again, and links it as the chain's follow-up (`journal::adopt_earlier_answers`). A store-only
  rerun or recheck finds the reply the same way. On a resume, a group review
  batch an earlier process submitted over a partial repo set is never absorbed, and every item
  fetched from a stale batch is metered on the ledger and against `--max-cost-usd`, matched or not
  (`stage_batch.rs`, `group_review.rs`).
* The spend limit stops the run between calls (section 6j). Parts it holds back are recorded as
  not run with class `spend_limit`.
* A failed or not-run part makes the report incomplete (`ScanReport::incomplete_reasons`). A client
  export of an incomplete run is refused before anything is built, with the message "This
  inspection did not run to completion, so it cannot be exported for a client", and exit code 4
  (spend limit) or 6 (anything else, an outage stop included). An `--internal` run writes the export and marks it
  INTERNAL INCOMPLETE (the README line, `manifest.json` `inspection.run_incomplete`, a marking in
  `json/inspection.json`, the PDF's cover and the first row of every workbook sheet). The marking
  (`report_export::internal_incomplete_marking`) names every part that failed or did not run, by
  repository and part (PO ruling on #582, 2026-12-01). On a sheet it takes row 1 and the sheet's own
  rows move down by one, links included; the gate's grid reader (`archive::xlsx_sheet_grid`) drops
  that row, so every check reads the sheet as it reads an unmarked one. The release gate refuses such a package for a client even when the files are
  edited by hand (`incomplete_run_problems`).
* A resume (`camerata inspect --resume`) sends again only what is not stored as good (section 14).

---

## 6e. The agent finder

> Added 2026-11-18. Code: `crates/server/src/ai_audit/agent_finder.rs` and the files beside it in
> `crates/server/src/ai_audit/agent_finder/`. Design (intent only): the internal agent finder
> design note. Where the two differ, the code is right.

### What it is, and the two finders

There are two finders. A finder is the part of an inspection that reads the code and reports
problems. Everything after the finder (merge, severity bounds, fix stage, evidence check, group
review, flags, export) is the same for both.

| | Engine finder | Agent finder |
|---|---|---|
| Idea | The engine cuts the code into chunks, asks the model about each chunk against the rules in batches, then a calibration stage rates each site | One model agent reads each part of the code in a review room and writes its problems. The rules are its checklist. |
| Switch (app) | Settings, Finder row, "Engine (rule by rule)" | Settings, Finder row, "Agent (one model reviews each part)" |
| Switch (CLI) | `--finder engine` | `--finder agent` |
| Default today | Opt in | **Agent.** `ProjectFinder::default()` is `Agent` (`crates/api-types/src/project.rs`) and `--finder` defaults to `agent`. A project saved before the setting existed opens on Agent too, with `ReviewSettings::finder_moved_to_agent` set (it is read through `StoredReviewSettings`, where a missing `finder` is seen as missing); the settings show `FINDER_MOVED_NOTE` under the Finder row until a finder is picked, and picking one clears it (#565). A saved `engine` is kept. |
| Model setting | scan model and calibration model | finder model (built-in default Opus 5.5) |
| Stages used | alternatives, scan passes, resolution, detail, calibration | the agent stages of this section (pieces, joints, conventions) |
| Rating of a row | calibration (stage 1) | the agent's own `sure`, `effort` and `label`, through the same `apply_verdicts` code a calibration verdict goes through (`run/rating.rs`). The stored note says "Rated by the review agent that found it; no second reviewer rated this problem." |
| Needs a full inspection | no | yes: the CLI refuses it with an earlier baseline unless `--full` is given |
| Batch discount | yes, on the API backend | no: each piece is a live conversation, so `--batch` does not apply to the finder stage |

A run keeps its finder for life. The finder is recorded in the saved run (`ModelsRecord.finder`,
`crates/server/src/run_store.rs`) and a resume holds the run to it, whatever the project setting is
now (`hold_finder`). An older run with no record resumes as the engine finder.

### Where it plugs in

`onboard.rs` (`audit_repos_with_llm_controlled`) calls
`agent_finder::run::find_repo_for_run` instead of `ai_audit::audit_repo` when
`controls.finder == FinderChoice::Agent`. It returns the same five values `audit_repo` returns plus
`FinderExtras` (coverage, partial rules, notes). So a run has one finder or the other, never a mix
inside one repo.

The setup the run needs is built once before the audit by `finder_setup_for_run`
(`agent_finder/run.rs`): the rooms folder (`finder-rooms/` inside the run's own folder, never inside
a client repository); the Anthropic key from the saved credentials (a missing key stops the run
before any call and never switches to the CLI); and the engagement kind.

### Pieces

A piece is the set of files one agent reviews (`agent_finder/pieces.rs`). The cut is by folder, in
path order, the same on every run.

* The unit is the repository (`units_for`: one unit per repo; service detection plugs in here
  later). A piece never crosses a unit.
* The target size is 240,000 bytes of model-facing text, about 6,000 lines (`TARGET_BYTES`). A unit
  at or under 1.25 times the target is one piece.
* A bigger unit is opened folder by folder. A folder that fits is one block; a folder over the
  target is opened; a file over the target is a block of its own. Neighbouring blocks are packed up
  to the target. A last piece of one or two files joins the piece before it when the two stay within
  1.25 times the target (a tiny piece costs a whole agent run).
* `--finder-force-pieces K` (internal runs only) cuts every unit into at least K pieces so the
  joints step runs on small code. It halves the largest multi-file piece or joins the two smallest
  neighbours until there are K.
* The piece key is the unit name, the piece number and a digest of the file list. It is stable for
  the same input, and the checkpoint and the failure report use it.
* The most pieces run at once: 3 on the API backend, 1 on the CLI backend
  (`pieces_in_flight_for`).

### The review room

`agent_finder/room.rs`. The room is a small in-memory file tree built from files that are already
redacted. A path that is not in the room does not exist.

| Path in the room | What it is |
|---|---|
| the piece's files | the files the agent owes a full read |
| context files | files outside the piece that the piece imports, nearest folder first, within 30 percent of the piece's bytes, read only |
| `_camerata/context/tree.txt` | every file of the whole repository, grouped by folder (below the table) |
| `_camerata/context/neighbours.md` | an outline of what the piece imports and what imports it (at most 400 lines each side) |
| `_camerata/context/context-files.txt` | the context files that were included |
| `_camerata/checklist.md` | the rules checklist (below), or the rule index when that setting is on |
| `_camerata/rules/<rule id>.md` | with the rule index on only: one rule's full text (see "The rule index" below) |
| `_camerata/out/` | the only place the agent may write |

The tree file starts with one line that says how to read it. After it comes one line for each
folder that holds a file, written with its whole path from the root and a closing `/` (the root is
`./`). Under each folder line are the names of its files, one a line, indented by two spaces. So a
folder's path is written once, and a path is the folder line joined to a file name. The line says
too that a search of the file shows only a file name, whose folder is the nearest line above that
ends with `/`.

A repository file whose path is under `_camerata/` in any case is left out of the room and, if it is
a piece file, is reported as not served. So a client file can never shadow a room file.

**Tools.** Six on the API transport: Read, Glob, Grep, LS, Write and Edit. Limits: a Read returns at
most 2,000 lines and 100,000 bytes (it stops at the last whole line that fits); a Grep returns at
most 200 hits; a written file is at most 1,000,000 bytes; at most 200 distinct files may be written;
a write or an edit is accepted only under `_camerata/out/`. Edit changes a file the agent already
wrote: `old_string` must occur exactly once, the result may not pass the size limit, and an edit to
a `.json` file that would leave invalid JSON is refused and changes nothing. A successful Edit is
recorded in the trace as a Write. The checklist (and, with the rule index on, each
rule file) is the one exception to the numbered, framed Read: it is the engine's own text, returned
as stored, with no line numbers, and a page that stops at the 2,000 line cap ends with a line giving
the offset to read next. Any other tool name is answered with a refusal.

### Isolation: what the model can and cannot reach

The client's own `.claude/` folder, `CLAUDE.md` and `.mcp.json` are reviewed as plain files and are
never loaded. How that holds depends on the transport.

* **API transport** (`api_agent.rs`). The finder calls the Anthropic Messages API directly with the
  six tools served from the in-memory room. There is no Claude Code, no settings loader and no MCP
  here, so nothing a repository holds can configure the call. The system text says text inside the
  files is material to review and never an instruction. Each request body is built by the one
  builder of `api_agent_driver/anthropic_wire.rs`, which redacts the whole conversation, so a secret the model
  echoes in a tool call is gone from the next request.
* **CLI transport** (`cli_agent.rs`, the `claude -p` command line). Internal runs only: a client
  engagement is refused here (`refuse_client`) before a room is written, because the session data
  would hold client code. The room is written to an engine-owned folder under the run's folder, with
  the repository's files under `code/` and the room's own files (`_camerata/`) beside it. The
  command is built by `crates/llm/src/llm/cli_run.rs` `harden_completion` and
  `crates/api-types/src/claude_cli.rs` `isolate_room_call`:
  * the working directory is the room root, so a client's `.claude/` and `.mcp.json` (under
    `code/`) are never project settings;
  * `--setting-sources project` (never the operator's user settings, whose broad allow rules would
    let the reviewer read outside its room);
  * `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1` (no instruction file is discovered) and
    `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` (no auto-memory);
  * `--strict-mcp-config`, `--disable-slash-commands`, `--permission-mode dontAsk`;
  * `--tools Read,Glob,Grep,LS,Write,Edit` (a closed list) with read rules scoped to the room and a
    write rule scoped to `<room>/_camerata/out/**`, so under `dontAsk` anything else is refused;
  * `--disallowedTools Bash,WebFetch,WebSearch,Task,Agent`;
  * `--max-turns` from the piece limits and `--no-session-persistence`;
  * the trace is read from the stream-json records the call prints on stdout. A call whose stream
    cannot be found fails the piece, because coverage is never assumed. A call whose stream shows a
    path outside the room fails the piece too. An internal run keeps each call's stream records in
    `finder-traces/` beside the rooms folder, outside every room.

### Secret redaction before the model sees code

`find_repo` runs `crate::onboard::redact::files_for_model` on the whole file set first, in one
canonical order. `Room::build` redacts again, so a room built from raw text still serves no
credential value. The line numbers are kept, so a `path:line` the model cites still resolves. The
switch is the operator-only flag `model_prompt_redaction` (default on, read from the environment
variable `CAMERATA_FEATURE_MODEL_PROMPT_REDACTION` only, see section 6c). On the CLI transport the
model-input chokepoint (`crates/llm/src/model_input.rs`) redacts the prompt as well.

### How the finder writes a credential line

The brief (`agent_finder/brief_text.rs`, `SAFETY_RULES`) tells the agent never to copy a credential,
key, token, password or connection string value into any field, even masked or partial. In `code`,
for a line that holds a credential, it writes only the variable or key name, stopping before the `=`
or `:` (for example `STRIPE_SECRET_KEY`). When several lines hold credentials, `code` is the first
name only and the other lines go in `places`. When a credential has no name (a PEM block or a key
inline in code), `code` is the part of the line before the value. It still reports the problem. It
also writes no step-by-step exploit instructions, working payloads or ready-to-run attack code. Why
a bare name: a placeholder such as `<value omitted>` made the engine read a real committed secret as
an unfilled template and cap it low, and several bare names joined into one snippet never match the
file in the evidence check. Every text field of a problem is also redacted again when the output is
read.

### The brief, the output files and the turns

The first paragraph of the piece brief (`PIECE_BRIEF`) is a plain review request: read this code and
report every security and architecture problem, with a severity, why it matters and how to fix it. The
lines after it are what the harness needs. The agent:

1. Reads its part and writes its problems to `_camerata/out/problems-1.json` (then
   `problems-2.json` and so on, at most 40 to a file). Each problem has `n`, `path`, `line`,
   `end_line`, `severity` (critical, high, medium or low), `title`, `code`, `what`, `why` (technical),
   `business` (why it matters to the client's business: what can happen, never what will happen, no
   figures), `fix`, `sure` (`yes` or `unsure`), `unsure_why` (one sentence, when unsure), `effort`
   (low, medium or high) and `label` (two to four words). The same fault at several places is written
   once with the other places in `places`.
2. When it has written down everything it found, and not before, opens `_camerata/checklist.md` and
   follows it (next section). That order is deliberate: the model's own judgment comes first.
3. Writes any problem it saw in a file outside its part to `_camerata/out/leads.json` (`path`,
   `line`, `what`).
4. Writes `_camerata/out/card.md`, at most 300 words: the part's entry points, what it trusts its
   callers to have done, what it exposes and the questions it could not settle.
5. Writes `_camerata/out/unread.json`: every file of its part it did not read in full, or an empty
   list. This list is a claim only. It never changes a coverage state (see Coverage).

**What a problems file must hold** (`reply.rs` `parse_problem`, `REQUIRED_FIELDS`). Twelve fields are
required in every entry: `n` (a whole number), `path`, `line` (a whole number), `severity`, `title`,
`code`, `what`, `why`, `fix`, `sure`, `effort` and `label`. `severity` must be critical, high, medium or
low and `effort` low, medium or high (case is ignored); `path`, `title`, `what` and `label` may not be
empty (`code`, `why` and `fix` may); `sure` is yes or unsure (the words true, high, sure and certain
read as yes; no, false, low, medium and unclear as unsure). `end_line`, `business`, `unsure_why` and
`places` are optional. **One bad entry makes the whole file unusable:** the file is reported as unusable
with the first three failing entries (all of the missing fields of each) and none of its entries is
read, so the repair follow-up rewrites the file. A problem number used twice, within a file or across
files, also makes the later file unusable. The limit of 40 problems to a file is guidance in the brief;
no file is refused for its count. A problem whose own path is outside the part, or a place outside the
part, is not a problem of this part: it becomes a lead.
`agent_finder/reply.rs` reads each file against a schema in code and turns problems into findings.
Output that cannot be used is never dropped in silence.

**The follow-up turns** (`run/piece.rs` `converse`). After the first run, if it ended normally, the
runner reads the output and may send up to three follow-ups on the same conversation, each at most
once, in this order of priority:

| Follow-up | When | What it says |
|---|---|---|
| Repair | an output file with a known name (`problems*.json`, `checklist.json`, `leads.json`, `unread.json`) could not be used, or no problems file was written | the format again in full (every required field, no dropped field, the credential rule, the 40 per file limit), the file that failed with its reason and, for a number clash, which earlier problem to keep. If no problems file was written: write `problems-1.json`, and an empty list if nothing was found. |
| Send again | piece files the agent did not read in full | the whole text of those files follows. Review them and add any problems to new problems files with the next unused numbers |
| Rules | rules with no answer, or an answer the checks could not accept | write `checklist.json` again for those rules (answers given before stand) |

A follow-up that cannot be sent (a released conversation, a missing key) is recorded as a failed
step. A step that did not end normally reviewed nothing: neither its reads nor the files it was sent
count toward coverage. A stray file the agent wrote (a name that is not a known output) is an
operator note, and a file named like a problems file but with a stray name is read when it parses as
a problems list.

### Limits of one piece

`PieceLimits::for_piece` (`agent_finder.rs`):

* turns: 2 for each file plus 30, at least 60 and at most 400 (`turns_for`);
* 32,000 output tokens a turn (a reply cut off at the output limit is continued once, then the piece
  fails);
* the longest one call may run on the clock (CLI transport): 60 seconds a turn, at least 15 minutes
  and at most 4 hours;
* a context guard (API transport, `CONTEXT_FILL_PERCENT = 90`, `context_guard_tokens`): before every
  request the loop estimates its size (3 bytes a token, the turn's output limit counted) and stops the
  piece without sending when the estimate passes 90 percent of the model's context window. The piece
  then fails with "context full" and, on a resume, is run in halves (see "Checkpoints and resume");
* a spend ceiling for the piece: four times its estimate, with a fixed minimum. The estimate for a
  piece is a base amount plus an amount for each 1,000 lines (`run/piece.rs` `estimate_usd`). The
  ceiling is one per piece however many follow-ups it takes.

The API transport waits out a rate limit (HTTP 429) or an overload (529 or 503) instead of counting
tries. It waits for the provider's `retry-after` (up to 300 seconds, and never shorter, with up to 20
percent added so the pieces do not come back together), or 30 seconds with 30 percent jitter either
way when none is given. One call waits at most 30 minutes in all. After that the call fails and the
run stops cleanly, as it does for an outage, so the other pieces stop at their next check and no new
piece starts. The run's own stop (outage, credit, spend limit) is checked before and after every
wait. Other server errors and transport failures are retried after 2, 8 and 30 seconds, each with 30
percent jitter. The finder's HTTP client allows 30 minutes in all for one reply (the agent driver's
own client keeps 600 seconds). A request that has been sent and may be billed is always counted: a
later failure comes back as a failed run with the usage of every paid turn, never as a silent error.

### The rules checklist

`agent_finder/checklist.rs`. `Checklist::build` takes the rules the AI tier checks for the repo and
keeps the ones with at least one of the piece's files in scope (the rule's `applies_to` routing, when
the `applies_to_routing` efficiency measure is on). Each rule shows its id, title, the directive of
the project's chosen option (else the default), the corpus severity range as a suggestion and its
options. A directive's severity orders are turned into guidance, because the engine no longer holds
an agent's row to a rule's minimum ("Report at high severity when" becomes "Usually high when").

The checklist asks the agent to do three things, then write `_camerata/out/checklist.json`:

1. **Cite.** For each problem it already reported that breaks a rule on the list, record the
   problem's number and the rule id. A problem that breaks no rule stays as it is.
2. **Answer every rule**, one answer each, with one of four answers.
   * `problems` with the numbers of its problems;
   * `clean` with up to three places it checked, each a file and line it read;
   * `not_a_problem_here`: the letter of the rule is not met at one place and the agent judges it
     harmless. One place and one sentence of reason. It reports nothing to the client and tells the
     reviewer what the agent saw. Not for something the code needs and lacks, and not when the
     reason would name a real cost and call it small (that is a problem at low severity);
   * `not_applicable`, only when this part has no code of the kind the rule governs, with one
     sentence saying what is absent.
   For a rule with options it also gives the counts, and up to ten places for each option.
3. **Add.** A problem only if it would report it to this client on its own judgment, rated by
   itself. A rule that asks for something the code needs and does not have is a problem. When in
   doubt it writes the problem with `sure: unsure`.

**The checks in code** (`Checklist::check_with_shown`). Nothing the model says about its own work is
believed.

* A `clean` answer holds only if a named place is a file of the piece at a line a Read returned (or a
  file a completed step showed in full). Otherwise the rule is `NotCompleted`.
* A `not_a_problem_here` answer gets the same place check, else `NotCompleted`.
* A `problems` answer needs problem numbers that exist. If none resolves (the problem moved to the
  leads because its path is outside the piece) the rule is `NotCompleted`, never "not applicable".
* When a rule has several answers the worst one stands: problems, then not completed, then clean,
  then not a problem here, then not applicable.
* A citation needs a rule on the list and a problem that exists.
* A rule with no answer even after the rules follow-up is `missing`.

A `NotCompleted` or missing rule is recorded as partial for that unit (`note_partial_rule`), so it is
never recorded as verified clean, and the piece fails with the reason "rules not answered" or "rules
not completed". The fail is a failed part (class `content`), so the run is incomplete and a resume
asks again.

### The rule index (experimental, off by default, #787)

Rules load the way skills load: the agent sees a short index and opens a rule's full text only when
the rule is relevant to code it has read. The aim is fewer tokens per piece and a finder that stays
on the code. It is behind a per project setting that is **off by default**; graded fixture runs
decide later whether it replaces the whole checklist.

**The setting.** `ReviewSettings::finder_rule_index` in `crates/api-types/src/project.rs`, a bool
with a serde default of `false` that is not written while off (so a project file is unchanged until
it is turned on). It is edited in the Inspection settings ("Finder and models", the **Rule index**
row, Agent finder only, choices Off and On) through the step-models route with step
`finder_rule_index` and the word `on` or `off`; any other word is refused ("the rule index must be
on or off") and changes nothing. `camerata inspect --finder-rule-index` turns it on for one command
line run, and the flag is saved with the run so a resume reviews the rest the same way. The run reads
it from `RunControls::review` into `FinderOptions::rule_index`. Never the environment.

**Internal runs only until it is graded.** A client engagement refuses it, before anything is read
or any model is called. On the command line `--finder-rule-index` is refused without `--internal`
("--finder-rule-index is for internal runs only ...", `FinderArgs::checked_rule_index`, called from
`InspectArgs::run_controls`), the way `--finder-force-pieces` is, and without `--finder agent`
("--finder-rule-index needs --finder agent."). In the app the client lock refuses it:
`client_lock::rule_index_refusal` (agent finder and setting on and client engagement) runs in
`client_lock_refusal_for_scan` on both audit routes and in `refusal_for_run_models` on every resume,
and the step-models route refuses turning it on for a client engagement (turning it off is always
allowed). The text is `client_lock::RULE_INDEX_REFUSAL`; it starts with the prefix the desktop
matches and names the fix on both surfaces.

**The run holds the setting it started with.** `ModelsRecord::finder_rule_index` (`run_store.rs`,
serde default `false`) records it for an agent finder run, and a cockpit resume holds the controls to
it with `hold_finder_rule_index`, beside `hold_finder`, and notes "The rule index stays off (on), the
setting this run started with." when the project now says otherwise. A run saved before the field
existed reads as off, which every such run ran with. The command line holds it through the saved
arguments. So a stored piece is always replayed under the check it was answered under: a piece
answered from the whole checklist read no rule file, and checking it with the index on would leave
every rule of it not completed on every resume, since a replayed piece is never asked again.

**Off.** Nothing differs: `checklist.md` is byte for byte what it was (a golden test pins the text for
a made-up piece: `checklist_index_tests.rs`), the room has no `_camerata/rules/` folder and the
checks are unchanged.

**On.** `Checklist::with_rule_index(true)`:

* `checklist.md` keeps the same three instructions and the same answer contract, adds one paragraph
  on opening a rule's file and ends with a `# Rule index` of one line per routed rule:
  `- ID | Title | When it applies: ... | Stacks: ... | Text: _camerata/rules/ID.md`. "When it applies"
  is the corpus rule's `qualifies` text on one line (`camerata_rules::Rule::qualifies`). It is left
  out when the rule has no `qualifies` line (its summary is then the decision's rationale or the
  title, which say why the rule exists, not when it applies), when it only repeats the title, and
  when the corpus does not hold the rule. That line is all the agent sees before a `not_applicable`
  answer from the index, so a rationale never stands in for it. "Stacks" are the rule's
  corpus domain and extra domains. Routing is unchanged: only rules with a file of the piece in
  scope are listed.
* Each rule's directive (with severity turned into guidance), severity bounds and options move to
  its own file, `_camerata/rules/<id>.md`. The file is exactly the block the whole checklist holds
  for the rule (one function, `rule_block`, writes both). A character of an id outside letters,
  digits, `-`, `_` and `.` becomes `_`, and two ids that would be one file on a disk that ignores
  letter case get `-2`, `-3`.
* The room adds the files with `Room::with_rule_files`, which accepts only a `.md` file directly
  under `_camerata/rules/` and never replaces a room file (`with_extra_files` may not use that
  folder). A client file under `_camerata/` is never served, so the text there is always the
  engine's. The rule files are not piece files and are never owed in coverage. Both transports serve
  them plain, like the checklist (`room::is_engine_text_path`); on the command line transport they
  sit beside the checklist at the room's root.

**The read check** (`Checklist::check_with_shown`). With the index on, a `clean`, `problems` or
`not_a_problem_here` answer for a rule whose file the Reads in the trace did not cover whole (every
line of it, from one read or several that meet) is `NotCompleted` ("the answer was given without
reading the rule's file"), and the rule is listed in `CheckOutcome::unread_rule_files`. A read of
the heading alone did not show the directive, so it does not count: partial input is never good, as
for the piece's own files. The file's name is matched ignoring letter case (names are unique
ignoring case, and on a disk that ignores case a read of `rust-money-1.md` read `RUST-MONEY-1.md`).
Both transports reach the same answer: the API transport records the room path it read, and the
command line parser maps the absolute path on disk to the room's name (`cli_agent.rs::room_path`);
`with_the_rule_index_on_both_transports_agree_on_which_rule_files_were_read` pins it for a whole
read, a heading-only read and no read. It fails closed: an empty trace, a trace with no such read, a
read that returned no lines and the reads of a step that did not end `Finished` (they are left out of
the trace, as for coverage) all leave the answer unusable, never accepted. A `not_applicable` answer
may come from the index line alone and is accepted with its one sentence, as before. The existing
rules follow-up asks once for every rule left this way, naming each file to open
(`run/piece.rs::rules_message`); a rule still unread after it stays partial for the unit like any
other not completed rule. Citations are not checked against the reads: severity bounds come from
the engine's own copy of the rule, so a citation without a read cannot move a finding past them.

**If the room refuses the rule files.** The paths come from the checklist, so this should not
happen. If `Room::with_rule_files` ever refuses them, that one piece is reviewed the old way: the
room and the check are both built from `list.with_rule_index(false)`, so the piece is neither left
partial nor checked against files it was never given. The run records a note naming the part (or
logs it when the run has no meter).

**What is measured.** `CheckOutcome::not_applicable_from_index` lists the rules whose answer stood
as `not_applicable` while their file was not read whole: answered from the index line alone. The
piece report carries the same list, `FinderExtras::rule_index_answers` adds them up for the
repository (rules asked, `not_applicable` answers and those from the index alone), and
`FinderExtras::note_after_rules` writes one operator line to the ledger's runner notes:
"<repo>: rule index: N of M rule answers were not applicable from the index line alone, without
reading the rule's file (K not applicable in all)." Nothing is recorded with the index off.

**Not changed by it.** The plan only figures (`run/plan.rs`) still size the room with the whole
checklist, so the estimate stays on the safe side while the setting is experimental; it is re-priced
when the default flips.

**How it is judged.** Graded fixtures, at least twice per arm: recall and precision against the answer
keys, tokens per piece and the share of `not_applicable` answers given from the index alone. It
stays off unless recall does not drop beyond run-to-run noise on any fixture and tokens fall
clearly.

### Coverage

`agent_finder/coverage.rs`. Coverage is read from the tool trace only.

| State | Meaning |
|---|---|
| read in full | the lines returned across all Reads cover the whole file |
| read in part | some lines were read: the merged ranges |
| sent again | the transport proved the whole text went to the model in a turn that completed (`AgentRun::shown_in_full`, filled only by the transport) |
| not reviewed | neither |

A step that did not end normally contributes nothing. A piece file the room could not serve (its
path is under `_camerata/`, or it is not in the repository set the room was built from) is owed and
is "not reviewed" with that reason. The agent's own `unread.json` is compared with what the trace
shows and the result (`claim_matched`) is recorded, but it never changes a state. A piece file that
is still read in part or not reviewed after the send again step makes the piece fail with "files not
reviewed" (class `content`), and the rules that cover those files are marked partial. The per piece
record (files owed, read in full, read in part, sent again, not reviewed, context files read, whether
the agent's list matched) goes to the ledger (`ScanLedger::record_finder_coverage`).

### The joints between pieces

For a repository with two or more pieces, after every piece has finished, one more agent call
(`run/joints.rs`, brief `JOINTS_BRIEF`) reviews only what shows across parts. It is given every
piece's card, every lead and the list of problems already reported (number, rule, place, title), and
it can read any file of the repository. It follows the open questions on the cards, a check one part
assumes and no part performs, data that crosses parts, layering faults and duplicated logic. It
writes its problems as before and `leads-answers.json`.

Every lead is answered one of two ways: "covered by problem n", or a new problem. A lead no answer
settles becomes a problem needing a decision (rule `AI-OPEN-QUESTION`, severity from the lead, else
medium) at the lead's place, so a lead is never dropped. A joints call whose number for a problem
clashes with a reported one is renumbered above the highest in use. The joints call waits while any
part has failed: the run is incomplete already, the leads still become problems needing a decision;
the resume pays for the call once. A repository that is one piece makes no joints call.

### Conventions from the answers

The alternatives stage does not run under the agent finder, so its job is done from the checklist
answers (`run/conventions.rs`). For each rule with options, the option counts of a repository's
pieces are added. An option with at least two thirds of the counted places is the convention. A
decision rule with no such option has no convention. The result is the same `RuleRecommendation`
record the alternatives stage writes, so the existing steps (`apply_alternative_decision`,
`assign_deviation_kinds`, `conventions_observed_findings`, `no_convention_findings`) run unchanged.
The listed places of an option that is not the convention become departures, one problem each,
checked against the file. A place that cannot be checked (no such line, a blank line) becomes a
problem needing a decision. A problem cited to a rule with no convention is never thrown out: it
moves to the next rule it was cited to that has a convention, else to its own `AI-` label.

### Rows from problems

Each problem becomes a finding (`reply::to_findings`) carrying captures the operator can read (the
piece, `sure`, effort, the fix text, `unsure_why`, the business and technical reasons, the rules it
was cited to). All of them are bookkeeping keys: none names an object, so the same value on two
problems never reads as one cause. Then:

* **Every further place of a problem is its own row.** The problem's `places` become sibling rows
  (`places_as_rows`), each at its own path, line and snippet, in the same rule group so the places
  share one fix. A place that cannot be checked is a problem needing a decision.
* Lines are anchored. Rows the parser threw out are set aside. Same-rule same-place rows are
  deduplicated at the highest severity. Rows at one place are collapsed and merged.
* **Severity.** The agent's own rating stands. The corpus floors are guidance for an agent row
  (`rule_minimum_is_guidance`): a rule's minimum does not raise it. The one raise kept is the
  unauthenticated access floor (R-8). The ceilings still apply.
* An `unsure` problem is held for review and carries the possible false positive reason "Finder
  unsure" (section 6h).
* **The injection backstop.** After the pieces and the joints, the finder runs the deterministic
  reviewer-instruction checker (`ai_reviewer_injection_checker`, rule `RULE_AI_REVIEWER_INSTRUCTIONS`)
  over every file the model was given (`audit_architectural`, in `run.rs`), whether or not the rule is
  armed for the project. Each phrase in the code that is addressed to an AI reviewer is a row of its
  own, added unless the model already reported that rule at that path and line, so a plant is seen even
  when the model obeyed it and reported nothing. The combined row set collapses the same place later
  (section 6l). This is the third layer of the defence in `DATA_HANDLING.md`. Section 6p says how a
  finder-named `AI-` rule id is fitted to a library rule afterwards (#616).
* **The rule of a row comes only from a citation.** The first cited rule (strictest first) is the
  row's rule and the others go in `also_matches`. A problem cited to no rule on the checklist keeps
  the model's own label as an `AI-` rule id. A free-text label is never matched to a rule, however
  close it is to one.

### Cost and the estimate

The finder stage is priced from a token fit (#693, #715): for each of the four kinds of token a piece
uses (fresh input, cache reads, cache writes, output), tokens for each 1,000 counted lines (the one
counted line of section 6j) and tokens for each piece, priced at the configured finder model's API
prices from the model registry (cache writes at the five minute price; a model with a long-prompt tier is priced at that tier, because a piece's prompt is above its threshold, so the estimate errs high for a piece too small to reach it), plus a dollar figure for each
joints call, with a low and a high multiple for the range (`AGENT_FINDER_*` in
`crates/ui-core/src/scan.rs`). Because the constants are tokens, a price change needs no refit.
`AGENT_FINDER_POOLED_FIT` is fitted on every recorded piece; `AGENT_FINDER_MODEL_FITS` holds a fit of
its own for each model whose pieces clear the bar (16 pieces from at least 2 fixtures, set from the
data in the fit record). A model below the bar, a model the registry cannot price and a caller that
names no model get the pooled fit (at the model's prices, or the default finder model's), and the
estimate is marked `less_certain`: the app's model line and the command line pre-flight then say
why ("few recorded inspections used it, so the figure is fitted on the recorded inspections of every model"). A model the registry cannot price gets one sentence instead (`default_prices`, `inspection_run::agent_unpriced_line`): no prices are known for it and few recorded inspections used it, so the figure is less certain, fitted on the recorded inspections of every model and priced at the default Finder model's API prices. The command line prints the same words. A dated snapshot id finds its base model's fit. `preflight::agent_finder_pricing` is the one place that picks the fit and the
prices; the pre-flight, the app's priced size (`POST /api/onboard/preflight`, for the active
project's Finder model) and the ceiling all price through it. The fits are made on counted lines,
each piece weighted by its counted lines so that small forced pieces do not set the per-piece
figure, on the recorded fixture runs of the keyed fixtures that are not hold-outs; the fit record
(`crates/server/tests/agent_finder_rate_fit.rs`) holds the data, the bar, the weighting and the
pieces per model, repeats the fit and fails when a constant is no longer the fit, so a refit is
mechanical. The recorded runs keep one usage total for each piece conversation, so the fit is per
piece, and it leaves joints calls out: the joints figure is still a starting guess. The per-piece
spend ceiling (four times the estimate of its piece, at least a floor) prices the same fit for the
run's finder model (`run/piece.rs` `estimate_usd`), so a refit moves the estimate and the ceiling
together; the fit record also asserts that no recorded piece costs more than half its ceiling. A run saved before a refit keeps the `estimate_usd` it stored; it is not
rewritten, and a saved run loads as before. The cockpit
shows a line for each repo ("finder stage about ... (range ... to ...), N piece(s)"). The
group review, the fix stage, the rule fit judge and the duplicate check are not in the figure. See section 6j for how
the estimate, the limit and the cost checkpoint behave.

### Checkpoints and resume

Each finished piece is stored as a checkpoint line (key = the piece key, stage name `finder_<repo>`;
the joints call is `joints:<digest of its input>`) holding the recorded conversation. A resume
replays a stored piece through exactly the code a fresh piece goes through, so the output is the
same. It records the stored turns as resumed spend. A piece that failed stores nothing, so a resume
starts it again. Its paid turns are recorded as wasted. A piece the model refused is stored under
`<key>#refused`; a resume runs it in two halves by path order, and a single file the model refused on
an earlier attempt and again alone is not tried again and stays a failed part. A piece that stopped for
a cause that would repeat if it were run whole again is stored under `<key>#split` instead
(`splits_on_resume`, `run/piece.rs`), and a resume cuts it in two halves the same way. The causes that
split: the turn limit; the piece's own spend ceiling (not the run's spend limit); a reply cut off twice;
a full context window (the 90 percent guard); a request too large for the provider; and a provider reply
timeout. A transient cause (a rate limit, an overload, a network failure, a credit stop, the run's own
spend limit or an outage stop) never splits: the piece runs whole again. **The agent finder is not
incremental across runs:** these checkpoints serve a resume of one run only, and an app scan with the
agent finder always reviews every file (section 6d, step 15).

### The finder in the ledger and the failure report

Failed finder parts are named `agent finder, part N of M (<what>)` where `<what>` is one of: output
not usable, files not reviewed, rules not answered, rules not completed, files not served. The
joints failure is `agent finder, joints between parts`. A part that was held back by the spend limit
is recorded as not run with the group `agent finder`. Stage samples in the ledger: `agent-finder`,
`ai-location-merge`, `agent-finder-no-convention-filter`, `violates-option-emission` and the three
information row emissions.

### Operator files of an agent finder run

Operator side only. None of these is in any export.

| File | Where | What |
|---|---|---|
| `<key>.finder-run.json` | next to the ledger in the state folder | the problems of the run, for `--compare-with` |
| `<key>.run-difference.md` | same | the comparison with an earlier run, when `--compare-with` was given |
| `finder-rooms/` | the run folder | the CLI transport's rooms |
| `finder-traces/` | the run folder, internal CLI runs only | the stream records of each call |
| `cost_checkpoint.json` | the run folder | the latest cost checkpoint |
| `preflight_plan.json` | the run folder | the plan the pre-flight priced, kept once when the run starts; a resume prices the pieces it leaves from it |

`--compare-with <state folder>` reads every `*.finder-run.json` in that folder, or when there is none
the findings of every `*.cache.json` (the other finder's scan cache), and matches the two runs'
problems. A folder that does not exist or holds nothing is an error: a comparison with nothing is
never silent (`crates/cli/src/inspect_cmd/finder.rs`, `agent_finder/run_diff.rs`).

The note does not match problems itself: `run_diff::diff_runs` takes its pairs from the shared
pairing, `review_tree::match_runs` (the same fingerprint of rule and quoted code at any distance,
else the same rule within `repeatability::RUN_MATCH_WINDOW` lines; see "Repeatability: measuring
run-to-run drift"), and only words them. Because the fingerprint pairs at any distance, two
different problems under one rule in one file that quote the same short code (a bare brace) are
one problem to the note, as they are to the review tree and to `camerata repeatability`. Each
pair counts as in both runs and is listed as rated differently when its severities differ; every
row in no pair is listed under the run that has it. Before #534 the note had its own matcher (3
lines, or the same quote of 8 or more characters), so it could disagree with the review tree about
the same two runs. Two results changed with the shared pairing: an empty quote under one rule in
one file now pairs at any distance, and quotes that differ only in whitespace now count as the same
quote (the fingerprint collapses whitespace; the old matcher compared trimmed text exactly).

### Refusals before any spend

`refuse_unsupported_finder_settings` (`run.rs`), called by `validate_args` and again once the
baseline is known:

* `--finder-force-pieces` without `--internal`: "is for internal runs only";
* `--finder-force-pieces` without `--finder agent`: "needs --finder agent";
* `--finder agent` with `--consensus`: "cannot be combined with --consensus";
* `--finder agent` with an earlier inspection baseline: "needs a full inspection", pass `--full`.

These refusals are made by `camerata inspect`. In the app the project's Finder setting decides, and
no refusal of the same kind is made, because the app never lets an agent run be incremental:
`uses_prior_manifest` (`crates/server/src/lib.rs`) returns `incremental && finder != Agent`, so an app
scan with the Agent finder reads no prior manifest and reviews every file whatever the request says
(the "Full scan" box makes no difference to it). The delta retest route (`rescan-changes`, section 7)
builds its own prior manifest (`prior_override`); how that route treats the agent finder was not traced
for this section. The agent finder has no incremental mode of its own: its checkpoints (section 6e,
"Checkpoints and resume") serve a resume of one run, never a later run.

---

## 6f. Stage models and the client lock

> Added 2026-11-18. Every model the engine calls in an inspection can be set on the project or on
> the command line. A model never comes from the environment or from a `.env` file.

### The rows in Settings

The review screen has five lanes: Tree, Escalations, Engine Check, Flat view and Settings
(`crates/ui/src/cockpit/review_shell.rs`). The Settings lane (`crates/ui/src/cockpit/review_settings.rs`,
words in `crates/ui-core/src/review_settings.rs`) has a "Stage models" block with seven model rows,
then a separate "Finder" row, then the "Escalation formula" and "Engine Check" blocks. The words
under the rows are the UI's own: "Models come from this project or a CLI flag, never the
environment. The model per stage is recorded in the ledger and disclosed in the methodology
section." All controls are locked while a run is in flight ("A run is in flight, so these settings
are locked until it finishes.").

| Row (label) | Route key | What it does | Built-in default | "(not set)" offered |
|---|---|---|---|---|
| Scan model | `audit` | The engine finder's scan passes, the alternatives stage and the detail step. Unused by the agent finder. | Sonnet 5.5 (`DEFAULT_MODEL`, `claude-sonnet-5-5`) | no |
| Calibration (stage 1) | `calibration` | Per site, batched: severity, real or not, effort, a one line reason. Unused by the agent finder. | Opus 5.5 (`STAGE1_DEFAULT_MODEL`, `claude-opus-5-5`). A new project is seeded with it. An older project keeps the pick it stored. | no |
| Group review (stage 2) | `group_review` | One call per rule (a Message Batch on a batch run on the API, parallel otherwise): the architect's first reader (section 6g). | Opus 5.5 (`STAGE2_DEFAULT_MODEL`, `claude-opus-5-5`). The row shows it selected when nothing is stored. A blank model is refused. | no |
| Fix model | `fix` | One concrete fix for each row | With `fix_on_haiku` on (the default): Haiku 5.5 (`claude-haiku-5-5`) at effort `low`. With it off: the calibration model, else the scan model. | yes |
| Finder model | `finder_model` | The agent finder's model. Used only when the finder is Agent. | Opus 5.5 (`FINDER_DEFAULT_MODEL`). Hint: "not set: Claude Opus 5.5; used when the finder is agent". | yes |
| Rule fit model | `rule_fit` | The rule fit judge (section 6p): is a finding the finder named itself what a library rule describes? Effort `medium`, fixed for the stage (`RULE_FIT_EFFORT`). | Sonnet 5.5 (`RULE_FIT_DEFAULT_MODEL`). Hint: "not set: Claude Sonnet 5.5". | yes |
| Duplicate check | `duplicate_check` | The possible-duplicate check (section 6h) | Sonnet 5.5 (`DUP_CHECK_DEFAULT_MODEL`). Hint: "not set: Claude Sonnet 5.5". | yes |
| Clone judge | `clone_judge` | The duplicate-code checker, which judges clone candidates. Runs only when a clone rule is selected. | The project's fast tier model, whose built-in default is Haiku 5.5. Hint: "not set: the project's fast tier model". | yes |
| Finder (separate row) | `finder` | Not a model. `agent` or `engine`. The choices read "Agent (one model reviews each part)" and "Engine (rule by rule)". Hint: "agent: one model reviews each part; engine: rule by rule". | **Agent** (`ProjectFinder::default()`; a project saved before the setting existed opens on Agent with the one line note, #565) | no |

"(not set)" means the setting is empty and the run uses the default named in the table. It is
offered only where a run-time default exists that an explicit pick would override. Choosing it sends
a blank model to the route, which clears the setting for `fix`, `finder_model`, `duplicate_check`
and `clone_judge` (`crates/server/src/routes/projects.rs` `set_step_model`). The route refuses a
blank model for every other step, and refuses a `finder` word that is not `agent` or `engine`.

The settings are stored on the project: `StepModels` (`audit`, `calibration`, `fix` and the
helper steps) and `ReviewSettings` (`group_review_model`, `dup_check_model`, `finder_model`,
`clone_judge_model`, `finder`, the escalation numbers and `sample_size_per_run`) in
`crates/api-types/src/project.rs`. Every field of `ReviewSettings` has a serde default, so a project
file written before a setting existed loads with the default.

### Where each model comes from: the precedence

The order is the command line flag, then the project setting, then the built-in default. The
environment is never a source.

* **`camerata inspect`** has no project. It reads only its flags (`--model`, `--calibration-model`,
  `--fix-model`, `--clone-judge-model`, `--group-review-model`, `--dup-check-model`, `--rule-fit-model`,
  `--finder-model`). Unset, the built-in default applies.
* **The app** reads the open project. `RunControls` is built by
  `AuditReq::run_controls_for_project` (`routes/scan_jobs.rs`): the project's fix model, its
  clone judge (its own setting, else the fast band's primary) and its `ReviewSettings`. The scan
  screen's own pick of scan and calibration model wins over the project's for that run
  (`step_model_or`). `RunControls::fill_models_from_project` fills only a model the run was not
  already given: a flag wins over the project, and a blank project field leaves the built-in
  default.
* The resolvers are one function each, shared by both entry points:
  `resolve_audit_model`, `resolve_calibration_model` (`ai_audit/usage_meter.rs`),
  `resolve_fix_model` (`ai_audit/fix_stage.rs`), `resolve_group_review_model`
  (`ai_audit/group_review.rs`), `resolve_dup_check_model` (`possible_duplicate/check.rs`),
  `finder_model_for` (`agent_finder.rs`) and `resolve_clone_judge_model`
  (`onboard/clone_advisory.rs`). A request that names no model is refused by the transport with an
  error that names the caller as the bug, so the model the pre-flight prices, the ledger records
  and the spend limit checks is the model that runs.
* The export names the scan and calibration models the run used, resolved, never the caller's raw
  pick, and each only when its stage asked a model. The calibration model in
  `ScanProvenance.calibration_model` (and so in the manifest's `models` and the README) comes from
  the `ai-calibration` stage's record (`ScanLedger::calibration_model_that_ran`): with no pick it
  names the default that ran, and it is `None` when calibration made no model call (no problem to
  rate, the spend limit or the agent finder, which rates its own problems). The command line and
  the app share this code, so their exports agree (#568). Tests:
  `inspect_resume_e2e.rs` (`with_no_calibration_pick_the_export_names_the_default_model_calibration_ran_on`)
  and `inspect_model_source.rs` (no call, no model named).
* On a resume, the group review model is kept at what the run started on (`hold_group_review_model`).
  An explicit different one is refused: "this run's group review is on X, and this resume asks for
  Y. The stored group review replies came from X, so resume it with the same model, or start a new
  run". The scan, calibration and fix models and the mode must equal the saved ones
  (`ModelsRecord::matches_for_resume`).

### The client lock

A client engagement runs only on the Anthropic API with Anthropic models (`crates/server/src/client_lock.rs`).
It is on by default: `Project::client_engagement` for every new, imported or legacy project until
the operator turns it off, and every `camerata inspect` unless `--internal` is given.

* The `cli` backend (the Claude Code subscription, consumer terms) is refused.
* Any model that is not a first party Anthropic API model is refused. The test is the shape of the
  id (`is_anthropic_api_model`): it must start with `claude-` and contain no `/` and no `:`. An
  OpenRouter id such as `vendor/model` or `vendor/model:free` never passes. It is an allowlist on the
  shape, not a lookup in the model registry, because the registry knows the OpenRouter catalog only
  once it has been fetched.
* **Every model the run calls is checked before any file is read.** The list comes from
  `models_a_scan_may_use` over the run's own controls: with the engine finder the scan and
  calibration models, with the agent finder the finder model in their place (the scan and
  calibration models are not checked then), then group review, fix, the rule fit judge, duplicate check and the deep tier
  when it is on. The clone judge is always included, because which rules are selected is not known until files have
  been read. On the command line this is `validate_args` then `require_client_lock`. In the app it
  is `client_lock_refusal_for_scan` (`routes/chat_models.rs`). A resume checks again after the kept
  group review model is applied (`refusal_for_run_models`).
* The lock checks when a run starts. Saving a non-Anthropic model into the project does not fail at
  save time. The run is refused with the model named, for example "This is a client engagement, so
  every model must be an Anthropic API model (an id starting with `claude-`)", followed by the
  app's fix: "In this project's Settings, set the backend to API and the audit and calibration models
  to Claude models, or turn off Client engagement if this is your own development and not client
  work." The command line adds "Run it with `--backend api` and Anthropic models (`--model
  claude-...`), or pass `--internal` if this is your own development and not client work."
* A scan with no active project is refused as a client engagement with no opt-in.
* A client's own tooling is separate: a step that executes the client's code (in an inspection, only the
  `cargo clippy` preview; the governed dev loop's layer 2 checks are the other such step in the code) runs on a client engagement only with the operator's opt-in
  (`client_tooling_opt_in` in the app, `--run-client-tooling` on the command line). The decision is
  recorded in the ledger and stated in the report.

### How to run a project with Opus 5.5 as the finder and the group reviewer

In the app, on the project's review screen, open the Settings lane and set three rows:

1. Finder: "Agent (one model reviews each part)".
2. Finder model: Opus 5.5.
3. Group review (stage 2): Opus 5.5.

Leave Fix model, Rule fit model, Duplicate check and Clone judge at "(not set)" unless a different model is wanted
for them. The backend must be API for a client engagement (the project's backend setting). Scan model
and Calibration are not used while the finder is Agent. Changes are refused while a run is in flight.

On the command line:

```
camerata inspect --repo <PATH> --repo-name <OWNER/REPO> --export <OUT.zip> --client "<NAME>" \
  --finder agent --finder-model claude-opus-5-5 --group-review-model claude-opus-5-5
```

Add `--full` when an earlier inspection of the same code exists. Add `--max-cost-usd <USD>` to put a
limit on the run. The command refuses before any spend if a model has no list price while a limit is
set. For the maintainer's own development on the subscription, add `--internal --backend cli`. A
resumed run keeps the models it started on.

### Model facts the engine relies on

Prices and request shapes are in the registry table in section 4 (`crates/llm/src/model_registry.rs`).
Two matter for these settings. Opus 5.5 defaults to `medium` effort, so every call asks for `high`
explicitly (`EffortPolicy::SetHigh`). Fable 5.2 on the `cli` backend needs Claude Code 2.1.290 or
newer (`CLAUDE_CODE_MIN_VERSIONS`); the run checks every model it will call against the installed
version before any call and refuses with the reason.

---

## 6g. The group reviewer (stage 2)

> Added 2026-11-18. Code: `crates/server/src/ai_audit/group_review.rs` (`review_scan_report`,
> `review_groups`), `crates/server/src/review_tree.rs` (`rank_candidates`) and
> `crates/server/src/follow_reviewers.rs`.

### What it is

Stage 1 (calibration, or the agent's own rating) rates each site on its own. Stage 2 is the
architect's first reader of each rule (a rule node: every row whose `group_path[1]` is that rule, of
every repo of the project, so a rule node spans the repos and the rule groups the reviewer makes can
too, which #612 changes). The architect reviews groups, not every site: he reads
a summary at each group and goes down to single sites only where it matters. The group reviewer
reads every row of a rule at once, so it can see what a per-site reviewer could not: which sites share
a cause, which do not belong with the rest and which differ. Its default model is Opus 5.5
(`STAGE2_DEFAULT_MODEL`); the model comes only from `--group-review-model` or the project's setting.

**What it does not do.** It never labels a pair of rows a duplicate: duplicates are the deterministic
`possible_duplicate_of` link of the grouping pass (section 6l) and the separate duplicate check of
section 6h. It does not build Patterns across services: that matrix is built from the ledger's per
rule, per repo cell states (section 6l). It does not create Fixes either; it re-sorts rows into
rule groups, and the Fixes are worked out again from the new rule groups afterwards.

### Where its input comes from

**Members.** Every row of the rule node, sorted by repo, path, line and site key; the index the model
sees is the position in that list. A rule node is the unit: a thrown-out node is skipped.

**Hint rule groups.** The rule groups the grouping pass (`group_semantic`, section 6l) already wrote
under the rule node are offered as "Hint rule groups (sites that simple shared-cause tests grouped; you
may regroup)", with their cause text. Members the tree's rule groups do not list go under "Not in a
rule group". The model may keep, merge or split them.

**The prompt.** The system prompt (`group_review_system_prompt`) says the model is the architect's
first reader, that it never removes a site, describes the reply object, the rules for each part and
the two closed lists with their meanings. The user prompt opens with the repository and its shape (the
same bytes for every call of the run, so the cached prefix is reused), then the rule node's label and
node id, the part number when the group is read in chunks, the rule ids and, for each, the rule's own
directive text, then one line for each site (index, place, severity, the stage 1 `real` verdict, effort,
the stage 1 reason cut to 200 characters, the finding's headline and any flags) inside an untrusted
frame (`prompt_frame::frame_untrusted`), then the hint rule groups. The place carries the repo when the
rule spans more than one. A site's severity says when it is a floor applied after review above what
stage 1 rated. Everything is redacted. The request carries the reply schema, effort `medium`
(`GROUP_REVIEW_EFFORT`), `AUDIT_TEMPERATURE` and an output cap of 40 tokens per member
(`OUTPUT_TOKENS_PER_MEMBER`).

**Chunks.** A rule node over `MAX_CHUNK_MEMBERS` (150) members is cut along its hint rule groups
(`chunk_plan`: whole hints are packed together, and a hint over the limit is cut). A chunk whose request
does not fit the model's window is halved until it does (`plan_chunks`, `ensure_request_fits`); one
that cannot be made to fit even with one member is left whole so the runner records it as a failed
part. A rule read in two or more chunks gets one more short call for the rule-level summary, made when
every chunk has been read, from the chunks' summaries.

**Chunk ids and the cache.** A chunk's id is `"{node_id}#{ci}@{digest}"`, where the digest is over the
prompt with the run's delimiter token removed (`content_digest`). The id names the content, so a stored
reply is never applied to rows that changed since it was asked, and a re-run with unchanged rows finds
every reply. The model is not part of the id (a resume keeps the model the run started on). The summary
call's id is the node and a digest of its chunks' ids. Replies are stored in the stage checkpoints
`group-review` and `group-review-summary`, and in the run journal like every other call. A rerun
(section 6k) reads the journal and so needs the same ids.

**Run mode.** `stage_batch::mode_and_api(llm, cfg.batch && !cfg.cli_backend, ..)`: a Message Batch on a
batch run on the API backend, real time and parallel otherwise (the CLI backend has no batches). The
older text of this section said the stage always ran in `Parallel` mode because the architect waits on
it; that is not what the code does.

**What it writes on the rows.** `apply_rule`: `group_path[2]` (the new rule group id, ordinals continuing
after the tree's highest; a rule group whose summary the architect edited keeps its node, and so the edit, when the new rule group has exactly its members),
`review.subgroup_label` and `review.subgroup_cause`, `review.outlier_reason` and the rule group's
outliers (marked `by: model`), the escalation state and rank (after `rank_candidates`),
`review.stage2_disagreement` (with `stage1` read from the row), and on the nodes the summary, the two
whys and the flags. An index the reply leaves out goes to the rule's unplaced rule group
(`sub:<rule>/unplaced`, label "Not placed by the group reviewer"). The first placement of an index
wins. After `apply_rule` for every rule, the tree is rebuilt (`build_tree`: the Fixes and places are
worked out again), the escalation line is ranked and the rows are synced.

### What it decides

One structured call for each rule node. Its reply has exactly these parts
(`STAGE2_FIELD_HOMES` pins where each lands; the reply schema has no field without a home):

| Part | What it is | Where it lands |
|---|---|---|
| `summary` | what the architect reads at the rule: what the sites have in common, what is wrong, what to do. It names every site that does not share the stated cause by its `path:line`. It states no counts. | the rule node's summary |
| `subgroups` | the sites sorted by shared **cause**. Each has `label`, `cause` (one sentence), `summary` (what the architect reads at it), `why_business` and `why_technical` (for the client) and `members`. A rule group is the unit the architect reviews. A Fix is made of one or more rule groups whose places are equal or contained in each other (section 6l), worked out after the reply is applied. | the rule group node, and each member's `group_path` |
| `outliers` | sites that do not belong with the rest of their rule group, each with a reason from the outlier list and a one line `why` | the rule group's outliers, the row's `outlier_reason` |
| `escalations` | sites the architect must look at himself, each with one reason from the escalation list, a `rank` (1 first in the group) and a one line `why`. "Escalate sparingly": a limited number of minutes. | the review tree's candidates, then the line below |
| `disagreements` | where it disagrees with the per-site reviewer: `field` is `severity` or `real`, with `stage1`, `mine` and `why` | the row's stage 2 disagreement, shown beside stage 1's answer |

**It never removes a site.** Every member index is in exactly one rule group. An index the reply
leaves out lands in the rule's `unplaced` rule group and is named in the ledger. An index the reply
invents is counted and ignored. A chunk the model could not be read for keeps the placement the
grouping pass gave it. **It never overwrites stage 1:** a disagreement is stored beside stage 1's
answer, whose value is read from the row, not from the reply. **It never writes a count:** the
numbers beside a summary come from the tree. A number the prose states is checked against it. A
site that differs from the stated cause but is not named in the summary is flagged.

### The closed lists

The escalation reasons, most urgent first (`EscalationReason::ALL`, `crates/api-types/src/review.rs`):
`unauthenticated_reach`, `secret_exposure`, `data_loss`, `cross_tenant`, `authorization_bypass`,
`injection`, `conflicting_verdicts`, `likely_false_alarm_at_high_severity`, `outlier_in_group`,
`rule_misfit`, `evidence_unverified`, `needs_more_code`. A disagreement the model records (a
different `real`, or two or more severity levels apart) escalates the site by
`conflicting_verdicts` automatically. `evidence_unverified` is added by the engine, not the model.

The outlier reasons (`OutlierReason::ALL`): `severity_raise_held`, `different_object`,
`different_construct`, `only_site_in_file`, `stage2_outlier`, `precondition_added`,
`unverified_name`, `fix_ungrounded`, `contradiction`, `evidence_unverified`, `in_test_code`,
`could_be_intentional`, `methodology_leak`. An outlier mark alone never puts a site in the queue.

### The escalation line and the budget

`rank_candidates` collects every escalation of every node into one ranked list and marks the line:

1. One row has one reason: the highest ranked reason it was given.
2. The engine adds `evidence_unverified` for every row whose quoted evidence was not found (the
   release gate refuses that row without a decision anyway) and `conflicting_verdicts` for a row
   whose shown critical or high severity is a floor applied after review, above what stage 1 rated,
   when stage 1 called it real (R-5).
3. Rows at one site (same repo, path and line) share one slot whatever their rules (R-1).
4. Sites sort by severity (critical first), then by reason rank (R-2), then interleave across nodes
   inside one severity and reason, so one noisy rule cannot take the whole budget (D6).
5. Danger before doubt (`re_mark`). A slot is **urgent** when any row at it carries one of the six
   security reasons (`EscalationReason::is_security_reason`: unauthenticated reach, authorization
   bypass, injection, secret exposure, cross-tenant access, data loss) and on the **doubt** list
   otherwise (`EscalationLane::of_slot`). The budget's slots go to the urgent slots first, in rank
   order, and the doubt slots take what is left, in rank order. The ranked order itself does not
   change. Past the budget, only the slots that may exceed it are escalated, each recording why. The
   rest stay below the line, visible, in order. Each candidate stores its list (`lane`, `urgent` left
   off the wire), and the review screens list the doubt slots last under "Possible false positive".
   No client file carries the list: a client row says only whether it is escalated.

**The budget** is `max(floor, ceil(counted_lines / 1000 x rate))` with the rate taken to three
decimals and whole number arithmetic (`EscalationBudget::compute`). Defaults: **1.0** escalation per
1,000 counted lines and a floor of **20** (`DEFAULT_ESCALATION_RATE_PER_KLOC`,
`DEFAULT_ESCALATION_FLOOR`). The command line flags are `--escalation-rate` and `--escalation-floor`.
In the app the Settings lane has "Rate per 1,000 lines" and "Floor", whose limits are
`ESCALATION_RATE_MAX` 10 and `ESCALATION_FLOOR_MAX` 1,000. Apply re-marks the line from the stored
candidates and makes no model call.

**Reasons that may exceed the budget** (`over_budget_reasons`, the "May exceed the budget"
checkboxes): the default set is `unauthenticated_reach`, `secret_exposure`, `data_loss`,
`cross_tenant`, `authorization_bypass`, `injection` and `evidence_unverified`. A candidate goes over
only if its reason is in the set and its severity is critical, or high for the reasons of
`is_severe_at_high` (all of them except unauthenticated reach). `evidence_unverified` always goes
over, at any severity, whatever the stored set says.

**A serious held row always rises** (`EscalationCandidate::rises_when_held`). A candidate whose row
is held for a decision, at high or critical ordering severity, with one of the six security reasons
goes past the budget whatever the set says. "Held" is one row-level test,
`report_export::row_carries_a_hold`, which reads the three sources of the report's held bucket: the
row's own hold (`row_has_a_hold_of_its_own`, which `is_held_for_review` reads on an open row), an
uncited AI finding at medium or higher, and an action row missing a fix. The last two need the rules
the inspection ran with (`HoldContext`: the run's rule snapshot and its test-file count, read the
same way the export reads them); with no rules, only the row's own hold is read. The line and the
held bucket agree at the seal, when no decision is laid over the rows and no rule option is
chosen: the line reads a missing fix with no chosen options and the bucket reads the project's, so
the line can escalate a row whose fix the project's choice supplies, never the reverse. The line is
marked on the sealed rows, before the reviewer's decisions: a row the reviewer later decides keeps the escalation it was marked with, which is extra
review and nothing more. Each candidate stores the result as `held`, written from its row every
time the line is marked (`review_tree::write_held`, from `rank_candidates_with` and
`ReviewTree::re_mark_with`), never by a model. A run saved before the field existed loads with `held`
false, and loading marks the line again (`re_mark_line`), so its held rows rise on load and on
replay. Marking the line again also records the over-budget set it used on the ledger's escalation
block, so the ledger counts the rows that only their hold lifted (`EscalationBlock::over_budget_held`)
under the same set the marks were made with, not the set the scan recorded. An empty set is
recorded as empty (`over_budget_set_recorded`), not read as the default. The scan itself marks
the line before the run's rules are at hand to it and reads only a row's own hold; the app's loads
and exports, and the command line's export and recheck (`release_product_export`, with the run's
rules and settings), mark it again with them. The over-budget sentence names those rows as "rows held for a decision at high or critical with a
security reason" instead of claiming their reason at a severity they do not have.

### How it runs

Through the shared stage runner (`ai_audit/stage_batch.rs` `run_stage`), as a Message Batch on a batch
run on the API backend and in real time otherwise (see "Run mode" above). In real time:
adaptive concurrency (8 requests in flight on the API backend, 2 on the CLI backend), a pause on a 429
or an overloaded answer, one re-ask of a reply that was turned down. A rule node over 150 members (`MAX_CHUNK_MEMBERS`) is read in chunks cut along its rule group
hints, plus one short rule-level summary call. Every request passes `ensure_request_fits`: a chunk
that is too big is split further, and one that cannot be made to fit is a failed part, never sent.
It runs on the final row set (the preview, dependency and evidence gate rows included) on a meter
that continues the scan's, so the spend limit counts the whole run. It does not run where the
compliance gate blocked the AI review. The model is recorded on the report's provenance. After it,
`follow_reviewers` makes severities and kinds follow what the reviewers said (R-7): a row either
stage doubted (stage 1 `real: no`, the group reviewer not real, `rule_misfit` or
`likely_false_alarm_at_high_severity`) is exactly the row a severity floor must not inflate, so the
floor does not raise it and the row is held for the human reviewer. Nothing is dropped.

On the CLI backend both prompts end with a line saying that no tools exist, because one reply on a
real run was a transcript of tool calls instead of the JSON object.

### What a reply may get wrong and still be read

The reply tolerances (`reply_object`, `Stage2Reply::parse`):

* The span from the first brace to the last is read first (a code fence or prose around one object).
  When that is not one object, the top level `{...}` blocks are tried and only the last one counts: a
  malformed object then a corrected one means the corrected one, and a valid object followed by a
  malformed correction is refused, never read as the stale first one.
* **(added 2026-11-18) A stray colon after a reason.** A reason value followed by a colon and
  perhaps an empty string, as in `"reason": "needs_more_code": "", "rank": 2`, is repaired to
  `"reason": "needs_more_code", "rank": 2`. This is tried only when the reply did not parse, only
  for the known escalation and outlier reason names (escaped with `regex::escape`), and a reply that
  still fails is refused with the original message.
* **(added 2026-11-18) A lone rule group with no `members`.** When the reply has exactly one
  rule group and it leaves `members` out, the rule group holds every index of its part (the chunk's
  indexes on a chunked group). With two or more rule groups `members` is still required.
* A reply that leaves `rank` out of an escalation is read, not refused: the rank only orders one
  group's escalations. The tree sorts an unranked escalation after the ranked ones and keeps the
  engine's order among them, and the ledger says so.
* `why_business` and `why_technical` are optional: missing, null, blank or not a string reads as
  empty, never as a failed reply. A withheld why raises a reviewer flag on the node.
* Every client facing text field is redacted on the way in (the release gate's own detector) and
  rewritten for the client (no em dash, en dash or multiplication sign).

Still refused (a failed part after the one re-ask): not JSON, a field the schema does not have, a
reason outside the closed lists, a `field` that is neither `severity` nor `real`, a `mine` outside
that field's values, a value of the wrong kind.

### Failure and resume

A group reviewer part that fails (its failed parts join the report's) makes the run incomplete. A
resume keeps the model the run started on and replays every stored reply. The plan's `GroupReview`
part is one part for the whole run, after every repo's rows are in.

---

## 6h. What the review screen reads from the engine

> Added 2026-11-18. The review screen (`crates/ui/src/cockpit/review*.rs`, words in
> `crates/ui-core/src/`) never works a number out itself. The server composes every row
> (`crates/server/src/review_view.rs`) and the UI words what the server carried. This section lists,
> for each thing the reviewer sees on a row, where it comes from.

### The Stage 1 line, the Stage 2 line and the disagreement note

* **Stage 1 line** (`ui-core/src/edits.rs` `stage1_line`): `high · real yes · effort low · "the key is
  a literal"`, joined with a middle dot: stage 1's severity, `real yes`, `no` or `unclear`, the
  effort and the one line reason in quotes. It is absent when stage 1 did not read the site. Stage
  1's severity is the row's own severity, or the value a reviewer's severity edit replaced. Under the
  agent finder there is no calibration stage: the line shows the agent's own rating (`sure` becomes
  `real`, `unsure` becomes `unclear`), written by the same code a calibration verdict is.
* **Stage 2 line** (`stage2_line`): `escalated, unauthenticated reach, rank 12 · why "..." · outlier:
  different object "..."`. The state is "escalated" or "below the line". It is absent when the group
  reviewer said nothing about the site.
* **The group reviewer's disagreement note** (`severity_note`): written after the severity when stage
  2 disagrees with stage 1 on severity: `stage 1 said high; stage 2 disagrees: medium, "why"`. Stage
  1's value is never overwritten. The disagreement sits beside it.

### The severity line: the rule's floor and ceiling, and which bound moved it

`crates/ui-core/src/edits.rs` `severity_bounds_note` words the `SeverityBoundsView` the server
carried (`crates/api-types/src/review_view.rs`). Operator only. The bounds are the corpus rule's own
(`crates/rules/src/severity_bounds.rs`, the one implementation the scan, the exporters and the
repo-installed CI gate share). They apply in this order: the floor (`min_severity`, for an accusing,
located row only), then the null location net (no path and line 0 becomes `info`), then the ceiling
(`max_severity`), then the deviation ceiling (a consistency deviation is at most the rule's
`deviation_ceiling`, default `medium`). The floor runs first so a ceiling always has the last word.
`info` ranks with `low`, so no ceiling raises it back.

* When a bound moved the severity, the line says so, each step in order and joined with ", then ":
  "raised from low by the rule's floor (at least medium)", "capped from critical by the rule's
  ceiling (at most high)", "capped from high: a consistency deviation is at most medium", "set to
  info: the row has no file and line".
* When no bound moved it, the line is the rule's bounds quietly: `rule: at least medium, at most
  high`, or "a consistency deviation is at most medium". It is absent when the rule sets none.
* The `applied` steps are read back from the adjustment notes the chain recorded
  (`SEVERITY_ADJUSTMENTS_CAPTURE`, `crates/server/src/review_view/severity_bounds.rs`). Only the
  bounds that are still the last things that moved the shown severity are listed: the walk goes back
  from the shown severity and stops at the first move that does not chain to it. A severity the
  reviewer set is the reviewer's own and shows no bound move.
* For an agent finder row, and for a style linter row that is not a security check, the rule's
  minimum is guidance only (`rule_minimum_is_guidance`), so the floor is not shown and does not raise
  the row. The model's rating stands. The one raise kept is the unauthenticated access floor (R-8).
* A row either reviewer doubted is held at its severity, not raised (section 6g, `follow_reviewers`).
  The note the client may read says only "Severity held at <level> pending a decision." The operator's
  detail names the reviewer and the floor held back (`SEVERITY_HOLD_DETAIL_CAPTURE`).

### The Possible false positive flag

`crates/server/src/possible_false_positive.rs`, reasons in `crates/api-types/src/review.rs`
(`FpReason`). The engine's own reasons to doubt a row, worked out once from data the run already
holds, with no model call, so the operator can open those rows first and rule them out quickly.

**It never hides, drops, merges or lowers anything.** It changes no severity, kind, escalation or
decision. A flagged row stays a problem until the operator rules it out. The flag reaches the
operator only: the review UI, the internal workbook's technical band and an internal `json/inspection.json`.
A client package carries neither the flag nor its reasons (pinned by
`crates/server/src/report_export/wo9/possible_fp_tests.rs`). The UI shows it in three places. On the row
it is a chip with a dashed violet outline (hover text is the reasons as sentences). In the queue it is
the "Possible false positives first (N)" button (a look only, like "Show below the line"). In the
detail it is the "Possible false positive" lines, each reason followed by the row's own sentence when
it has one.

| Reason (label) | It fires when |
|---|---|
| `group_reviewer_doubt` ("Group reviewer doubts it") | the group reviewer marked the row an outlier for being a different object or a pattern that could be intentional, or disagreed downward (a lower severity, "not real" or "unclear" against stage 1's "yes") |
| `calibration_doubt` ("Calibration unsure") | calibration left the row waiting for a reviewer (outside test scope) or its confidence is not high. An agent row has no calibration: for it the reason fires only when its own confidence is below high, and an agent row carries none, so in practice it does not fire (an unsure agent row gets `finder_unsure` instead). |
| `test_code_only` ("Test code only") | the row is in test or fixture code and is not about a secret (a secret committed in a test is never flagged for this) |
| `convention_rule_at_medium_or_higher` ("Convention rule at medium or higher") | a style or convention rule, not a security rule, rated the row medium or higher |
| `evidence_not_found` ("Evidence not found") | the quoted code was not found near the cited line |
| `severity_from_rule_minimum` ("Severity from the rule minimum") | the shown severity comes only from the rule's minimum: a rule minimum raised it, stage 1 rated it lower and the group reviewer, when it rated it, rated it lower too. For an agent row: only a recorded raise (R-8) lifted it. Never when the reviewer set the severity. |
| `model_only` ("Model only") | only the model reported the row, no deterministic row is at the same place and its confidence is not high. Never for an agent row. |
| `finder_unsure` ("Finder unsure") | an agent finder row the model marked `unsure`. The model's own `unsure_why` sentence follows the reason. |

The flag also carries the row's own sentence for two reasons: the finder's `unsure_why` for
`finder_unsure`, and the group reviewer's own `why` for `group_reviewer_doubt`. Reviewer added rows
are never flagged. Agent finder rows are model rows even though they carry no confidence, so they
are not counted as deterministic (`is_agent_row`).

The flag can be wrong in both directions: a flagged row can be a real problem and an unflagged row
can be a false alarm. That is why it never acts on its own, and why the Engine Check samples the rows
the reviewer rules out while flagged (below). The code states no rate for it. **Ruling out a flagged
row needs a reason**, the same as ruling out any row: see the next section.

### The Possible duplicate hint and the duplicate model check

`crates/server/src/possible_duplicate.rs` and `possible_duplicate/check.rs`. Recall comes before
cutting duplicates, so a problem found twice under two causes can reach review. Two different causes
(different Fix ids) that each have a problem row in one file, at lines within 3 of each other
(`NEAR_LINES`), are a **candidate pair**. A residual rule group ("No shared cause found") counts each
place as its own cause, so two residual rows near each other pair even though they share a Fix.
Place alone cannot tell the same flaw written twice from two different flaws that sit near each
other, so a model judges each candidate.

* **Where it runs:** once per run, right after the group reviewer (which makes the Fix ids the pairs
  are built from) and before the export. Model: the Duplicate check row (default Sonnet 5.5) or
  `--dup-check-model`.
* **What it asks:** at most 20 pairs a call (`MAX_PAIRS_PER_CALL`), the two write-ups with their
  explanation (at most 700 characters) and quoted code (at most 400). The answer for each pair is
  `same` (the same flaw written twice, fixing one fixes the other), `different` or `unclear`, with
  one short reason (at most 240 characters). One re-ask of a rejected reply. It runs as a Message Batch on a batch run on the API backend and in real time otherwise (`check.rs`, `mode_and_api`).
* **What is kept:** the stored answers (`DuplicateChecks`) on the scan ledger and in the run folder
  as `duplicate_checks.json`. `DupIndex::new` keeps only the pairs answered `same`. The review view
  and the internal exports read the stored answers and make no model call. With no answers (the
  check did not run, or failed) there is no hint.
* **What it never does:** hide, drop, merge, lower or reorder anything a client sees. It changes no
  count, severity, kind, escalation or decision and never holds an export. A client package carries none of
  it. A failed, skipped or stopped check never fails the run: it leaves no hints and one operator
  note (a run note on the ledger), and a resume tries again, replaying what an earlier try already
  read at no cost. A run with no candidate pair makes no call. A row the engine threw out, or one
  merged into another, is never a candidate.

### Ruling out a flagged row needs a reason

The store refuses a decision with no reason where it makes a claim beyond the finding
(`crates/server/src/decisions.rs`): Ignore (accepted risk), False positive, Merge into another row
and putting back a row the engine threw out each need one. Confirm and Tech debt need none. A
decision on a **group** (a tree node) always needs a reason, Confirm included, because a batch is
where a wrong call hides the most rows (D9). The forms ask for it and the palette command for
ruling a row out always opens the reason prompt, so a row carrying the flag is never ruled out with
no reason typed, single or batch (pinned by tests in `decisions/tests.rs`, `ui-core/src/palette.rs`
and `ui/src/cockpit/tree/tests.rs`). In the batch form ("False positive all N"), one reason prompt
covers all the checked cards, a blank reason is refused and the prompt stays open. A group decision
never covers the rows held for a ruling of their own (next sections). The reviewer may be held to
the reason: it is stored on the record.

### Held rows

A row is held when something about it must be ruled on before it can go to a client. The one
definition is `decisions::held_keys`, unioned with the rows the release gate refuses
(`release_gate::holds::hold_set`), so a screen and the gate cannot disagree. A batch decision never
covers a held row. The reasons (`HoldReason`, `crates/api-types/src/review_view.rs`) in the order
the gate checks them, with the words the export-blocked panel prints:

| Reason | Panel words | What holds it |
|---|---|---|
| `junk_content` | junk text | the row's text is junk (a placeholder, a refusal, an untranslated fragment) |
| `evidence_unverified` | evidence unverified | the quoted code was not found near the cited line |
| `restored_without_decision` | put back after the engine threw it out, no decision | the reviewer restored a thrown-out row; a restore is not a ruling |
| `split_out_without_decision` | split out of a ruled-out problem, no decision | the problem was split out of one the reviewer ruled out and has no decision of its own |
| `merged_without_decision` | merged with no decision record | the row exports as merged and no merge decision with a reason stands behind it |
| `engine_check_no_without_correction` | Engine Check said No, no correction yet | an Engine Check No stands with no correction (below) |

### The export-blocked panel's held work tree (#613)

Under its one line, the export-blocked panel lists what the gate holds as ONE tree, in the order the PO
ruled on #613: Area, Fix, Rule group, place, rows, with the count of held rows at each level
(`ui-core/src/held_tree.rs`, drawn by `cockpit/export_gate.rs::HeldWorkTree`).

- **Rows.** Exactly the panel's own (`tree::export::gate_rows`: `held` and `merged_without_decision`, one
  per site key, a row two checks refuse naming both reasons, each with its door). Area and Rule group
  come from the review tree (`GET .../review/tree`, read only while the gate refuses); a rule group is
  labelled with its rule.
- **Fix.** `ExportGateView.fixes` gives each held row's Fix (`fix:<id>`) BY SITE KEY, from
  `FixIndex::fix_id_of`, the one source the package reads, so a rule group split by repository (#612)
  names each row's own Fix. The index is built only when a row is held (the shell reads the gate on
  every refresh, and for an older stored tree the index merges over every row). A Fix shows once, under
  the Area of its first place among ALL its places (`ExportGateView.fix_homes`: the Fix's places sorted
  by repository, file and line, held or not), so it stays put as rows are ruled; its count is never
  partial, and `also_areas` names the other Areas it reaches. The Fixes of an Area come most held
  first.
- **Names.** A row is named by its counted rule (#616, #696): `ExportGateView.fitted_rules` (read from kept
  and thrown-out rows through `rule_fit::fitted_rule`) gives the library rule, and the row reads
  "<library rule> (filed by the finder as <own name>)".
- **Other holds.** A group decision missing records (`node_decisions_missing_members`, one entry per
  decision, its id unique) and a split rule (`split_rules`) are listed under "Other holds"; their
  buttons say what they open ("Open in Review", "Open the rule"), and a split rule whose `rule:<id>` the
  review tree does not have has none. Nodes that are not of a level carry no level name ("Rows in no
  Fix", "Rows in no rule group", "Other holds"; `HeldNode::level_label`). A run that did not complete
  (`ExportGateView.incomplete_run`, from `ScanReport::incomplete_reasons`, #582) is a panel line with
  each reason in its own words.
- **Doors.** A row's **Go to row** is the row (`Door::Site`), or its Engine Check card when an uncorrected
  Engine Check No is its only hold. **Open Fix** is `Door::Node` on the Fix's first rule group in the
  review tree: the tree lane has no Fix nodes.
- **Scale.** The build is linear in the rows (map lookups; 30,000 rows well under the test's 1.5 s
  bound). The panel builds the tree only while its fold is open, memoized on the gate and the tree, and
  each node draws its children only when its own button opens them. The fold's state is the panel's own,
  set by its button. Every button carries a stable `id` (`held_button_id`). A failed read of the review
  tree drops the tree the panel had and says the held work could not be read.

### The Engine Check sample

`crates/server/src/engine_check.rs`, lane in `crates/server/src/review_view/lane.rs`, words in
`crates/ui-core/src/engine_check.rs`. The Engine Check is the architect's own quality control of the
engine: a fixed sample of rows per run, one card each, one question, "did the engine get this
right?", Yes or No. It is internal and never appears in any client output.

* **Size.** The "Sample size per run" setting, 0 to 1,000, default 50 (`DEFAULT_SAMPLE_SIZE_PER_RUN`).
  0 turns the first sample off. "Enter saves, Esc reverts."
* **The kept stratum.** Rows the group reviewer did not put in the queue (an escalated row is read by
  the reviewer by construction), allocated across categories in proportion to their unread rows,
  with at least 3 for every category that has that many (`SAMPLE_CATEGORY_FLOOR`; a floor holds even
  when it puts the total over the size).
* **The thrown-out stratum.** The rows the engine threw out are sampled apart: `max(5, 10 percent of
  the size)` of them, or all when fewer exist. Its rate is never pooled with the kept rows.
* **The draw is deterministic.** Rows are taken in the order of a SHA-256 hash of the run id and the
  site key, so a rerun of the screen and the gallery agree, and a decision never changes the sample.
* **A Yes** records the verdict and nothing else. **A No** on a kept row names what was wrong from a
  closed list of eight: Not a real issue, Wrong severity, Duplicate of another row, Should have been
  escalated, Should not have been escalated, Wrong grouping, Wording or fix wrong, Group summary does
  not describe this finding (digits 1 to 8 pick one). A No on a thrown-out row has one answer,
  "Thrown out, but a real problem", and puts the row back. A No with no reason named is refused
  ("A No says what was wrong, from the closed list.").
* **A No holds the row from the client export** until it is corrected: the verdict names a correction
  that exists, or the reviewer decides or edits the site strictly later than the verdict
  (`uncorrected_keys`). A record made in the same second, or one whose time cannot be read, does not
  count, so a doubt never lets a wrong finding through. A No carried from an earlier run still
  stands. The release gate check is "reviewer correction on flagged findings", and an Engine Check
  file that cannot be read also refuses, because with the verdicts unknown no No can be ruled out.
* **Honest labels.** An Engine Check rate is the error rate "among reported findings", and the other
  rates say "Real problems among thrown-out findings" and "Real problems among rows ruled out while
  flagged". The check cannot see problems the engine missed entirely, so no string claims it can.

### The second look at rows ruled out while flagged

A second, separate sample guards the reviewer's own rulings. It is not part of the first sample and
never reads or changes it (`draw_ruled_out_flagged`, `review_view/lane.rs` `second_look`).

* **The pool** is every row that carries the Possible false positive flag and whose standing decision
  is False positive, in the order the rulings were made.
* **The share** is 20 percent of the pool (at least 3), or all of them when fewer
  (`RULED_OUT_SHARE_PERCENT`, `RULED_OUT_MINIMUM`). It is built one ruling at a time: after each
  ruling the draw is topped up to what the rows so far call for, with the row whose draw order comes
  first among those not yet drawn. A later ruling never takes a drawn row out (a card the reviewer
  already answered cannot vanish) and may add one. With a pool of 15 or fewer the cards are the first
  three rulings.
* **Drawn rows stay drawn** (`second_look` in the Engine Check store), whatever the decisions, the
  flag or the sample size do afterward, and so does any row with a standing No. Only rows still ruled
  out count toward the share, so a row since kept as a problem never uses it up.
* **It stays on when the sample size is 0**: it guards the reviewer's own rulings, not engine
  sampling. A row the first sample already holds carries only that card.
* **The card** asks the same question. A Yes is "the ruling was right". A No is "Ruled out, but a
  real problem" and is the only No this card takes (and no other card takes it).
* **Only un-ruling the row answers that No.** The hold stays while the row's standing decision, or the
  row it was merged into, is still a False positive. Another rule-out, an edit, a group rule-out or a
  named correction does not free it. The merge chain is followed up to 8 steps; a chain that cycles or
  is too long to follow reads as "still ruled out" (the hold fails safe; fixes of 2026-11-17 and 2026-11-18).

### One cause per problem, every place its own row

* A **Fix** is the cause: a set of rule groups the group reviewer made. The client counts causes
  (distinct Fix ids), and the release gate's "one fix per row" check holds the files to it.
* **Every place stays its own row** (design amendment A11). A problem written at several places has
  one row for each place, in the same rule group, so the places share one fix. The engine never writes
  `also_locations` from a producer.
* **A tool shares one cause per tool rule** (`crates/server/src/tool_row_groups.rs`): all rows of one
  repo, tool and tool rule (`eslint`, `ruff`, `clippy`, `semgrep`) take one rule group. When the rule
  family matches an agent row in the same repository, the tool rows join that agent row's cause
  instead (the agent row's rating is untouched and the tool is named in `also_seen_by`). A style
  linter's own labels are rated low, its security checks keep the tool's severity. The camerata
  architecture rows are per-site detectors and stay as placed. The causes are decided after the group
  reviewer (`settle_tool_causes`), which re-sorts a rule's rows. They fold only into a single agent
  cause.
* Settling again keeps a row's own rule group when no agent row is in it.

### The business and technical "why"

Two audiences read two reasons, and the reviewer can edit both before export.

| Text | Written by | Read by |
|---|---|---|
| a rule group's `why_business` | the group reviewer, for the client: what can go wrong for the product, its data, its users or the people who work on it, and when it starts to matter. One consequence that fits, "what can happen, never what will happen", no figures, times or costs the code does not show. | the Fix plan, the PDF (business only) |
| a rule group's `why_technical` | the group reviewer: what breaks and under what conditions | the Fix plan. The PDF never reads it. |
| the rule group `summary` | the group reviewer, for the architect | the review screen only. No client file carries it. |
| a row's own business text (`finder-business` for an agent row) and technical reason (`finder-why`) | the finder, per problem | the All problems sheet (business), the detail |

A client text is edited by the reviewer with an edit on the node (`why_business`, `why_technical`,
with a reason, recorded in the overlay) or on the row (the row's business text), through
`EditField` in `crates/api-types/src/edits.rs`. A node's text edit is cleaned for the client like the
row edit. Every client text passes the style rules (no em dash, en dash or multiplication sign) and
the secret detector before it reaches a file. A why the model left out raises a reviewer flag on the
node.

---

### The detail's undo bar and Reapply (#779)

`crates/ui/src/cockpit/site_detail.rs`. **Reapply** on a stale decision posts a new decision with the
stale record's state and reason (`reapply_decision_request` in `crates/ui-core/src/edits.rs`). The
stale record reaches the row whole from the server (`stale_decision`, built by `decision_by_id` in
`crates/server/src/review_view/rows.rs`), and the button is drawn only when the row carries it, so
the reason the request carries is always the record's own. The undo bar after an edit, a merge or a
Reapply is the first thing in the pane, above the head: the head's chips come and go with an edit or
a decision (the "edited" chip leaves when an edit is undone, and the head can wrap onto one line
less), and anything below it moves with them, but the bar must stay where a second click lands.
When its five second window closes it is drawn spent (`undo_banner`: its words stay, its button is
disabled and hidden) instead of being removed, and it is dropped only when the cursor moves to
another site (`keeps_undo_on_site_change`, called from `DetailCtl::reset`). Removing it moved
everything under it up by its height: a press aimed at a stale decision's Reapply could land on
**Confirmed** and record the row as Confirmed with no reason. The click-through
`the_undo_window_closing_does_not_move_the_pane_under_the_pointer` pins the decision buttons'
position across the close.

The words of the bar (not its countdown, which is `aria-hidden`) are a `role="status"` region;
spent by the window closing, the words stay and a visually hidden "Undo no longer available"
follows. Pressing the undo (`undo_now`) calls `DetailUndo::spend`, which only marks the entry used
(button disabled at once, so a double click is safe) and leaves the bar spent instead of removing
it. The words become "Undone." (`mark_undone`, with no hidden text, since the words already say it)
only in the `Ok` arm of the write, and only if the bar is still that entry (`armed_at_ms`); on
failure the words stay and the notice carries the error, so the bar never claims a success that did
not happen.

The same rule covers the undo docks above the columns: `tree-undo-dock` in the Tree
(`crates/ui/src/cockpit/tree.rs`) and in the Escalations lane (`queue.rs`; both draw `TreeUndoBar`
from `dock_banner`). The dock sits above the detail column, and the detail's Confirmed and Tech debt
buttons arm it through `decide_site`, so a dock that vanished with its window moved the whole pane
up about 50 px. The dock now stays, drawn spent (`.pane-undo.spent`, button disabled and hidden),
until the next decision replaces it or the lane is left. It is not dropped on a cursor move: that
would move the pane under the pointer again. `TreeUndo::spend` and `TreeUndo::mark_undone` work as
for the detail, and the undo clock ticks only while a window is open. Click-throughs:
`the_tree_undo_dock_closing_does_not_move_the_detail_under_the_pointer` and
`the_escalations_undo_dock_closing_does_not_move_the_lane` for a closing window,
`pressing_undo_edit_leaves_a_spent_bar_so_a_double_click_cannot_land_elsewhere` for the detail's
Undo edit and `pressing_the_docks_undo_leaves_an_undone_bar_and_the_lane_does_not_move` for the
dock's own Undo.

The review lanes' three undo bars (the detail's, the Tree dock and the Escalations dock) read their
time through one seam, `crates/ui/src/cockpit/undo_clock.rs` (`now_ms`). In the product it is the
real time since the pane started: the window is the real five seconds. The manual clock is compiled
in only with the `liveview-review` feature, the click-through build; there, when
`CAMERATA_UNDO_CLOCK_FILE` names a file, the clock reads its milliseconds from that file instead,
and a missing, unreadable or garbled file falls back to the real clock. Without the feature the
variable is never read, so it has no effect on the shipped binary. The click-through harness gives
every stack such a file holding 0, so no window closes by itself; a test closes the open windows
with an explicit step, `Stack::close_undo_windows` (the clock jumps 10 s), and waits on the state
change a click causes, never on time. A test that races a five second clock is a test that depends
on the machine. The scan findings table's undo keeps its own clock.

## 6i. `camerata inspect` and the other commands: every flag, every default

> Added 2026-11-18. Source: `crates/cli/src/main.rs` (the clap definitions and their help text) and
> `crates/cli/src/inspect_cmd.rs`. Where the help text and the code differ, the code is stated here
> and the difference is named.

### `camerata inspect`

Headless brownfield inspection: the full cockpit scan pipeline over the repos, then the same product
export ZIP the UI's export button makes. No BFF, no UI. A client engagement is the default.

| Flag | Default | What it does |
|---|---|---|
| `--repo <PATH>` | required unless `--resume`, `--rerun-deterministic` or `--recheck-saved` | The repo's local working tree. Repeat it to inspect several repos as ONE project (one scan, one report, one cache, one ledger). |
| `--repo-name <OWNER/REPO>` | a lone repo is named for its folder | The repo's name, one per `--repo` in the same order. It tags every finding and keys the cache. Required when more than one `--repo` is given (a folder name is not a repository name, and two repos can share one). Each name must be a valid `OWNER/REPO` and unique. |
| `--export <PATH>` | required unless `--resume`, `--rerun-deterministic` or `--recheck-saved` | Where to write the ZIP. Its parent directory must already exist. With one of those three flags, defaults to where the saved run was to write it. |
| `--client <NAME>` | required unless `--resume`, `--rerun-deterministic` or `--recheck-saved` | Who the inspection is for. Printed in the export's confidentiality line on every PDF page and workbook sheet ("Confidential, prepared for <client> on <date>"). Checked before anything is read or spent. |
| `--backend api\|cli` | `api` | `api` is the Anthropic Messages API with the key saved in the app (the Keychain), or `ANTHROPIC_API_KEY` as the fallback. `cli` is the operator's own Claude Code subscription, for internal runs only: it needs `--internal`. An `api` run with no key fails and names the fix. It never falls back to the CLI. |
| `--batch` | off as a flag, but on the API backend a batchable stage already batches unless `batch_default` is switched off | Force the Message Batches path (about half price on scan tokens, results only when the whole batch completes). Requires `--backend api` and a key. Exclusive with `--realtime`. The finder, the clone judge and the deep tier never batch (section 6k). |
| `--realtime` | off | Force real time (parallel) calls at the full price. |
| `--model <ID>` | Sonnet 5.5 | The scan model (audit pass). The help says "the project-less model floor", which is `DEFAULT_MODEL`. |
| `--calibration-model <ID>` | Opus 5.5 | Stage 1. The help says "the project-less model floor"; the code default is `STAGE1_DEFAULT_MODEL`. |
| `--fix-model <ID>` | unset | The fix stage. Unset: Haiku 5.5 while `fix_on_haiku` is on, else the calibration model, else the scan model. |
| `--clone-judge-model <ID>` | Haiku 5.5 | The duplicate-code checker. |
| `--group-review-model <ID>` | Opus 5.5 (`STAGE2_DEFAULT_MODEL`) | The group reviewer (stage 2). |
| `--dup-check-model <ID>` | Sonnet 5.5 | The possible-duplicate check. |
| `--rule-fit-model <ID>` | Sonnet 5.5 (`RULE_FIT_DEFAULT_MODEL`) | The rule fit judge (section 6p). |
| `--escalation-rate <PER-KLOC>` | 1.0 | Escalations the group reviewer may put in the architect's queue per 1,000 counted lines. Must be zero or a positive finite number. |
| `--escalation-floor <N>` | 20 | The fewest escalations a run may carry. |
| `--full` | off | Ignore the on-disk incremental cache and re-scan every file. |
| `--verbose` | off | Also print the ledger's per rule detail (rule id, ran, files evaluated, findings). |
| `--max-cost-usd <USD>` | no limit | The spend limit (section 6j). Must be positive and finite. |
| `--efficiency <NAME=on\|off>` | all on | Switch a token efficiency measure for this run. Repeatable. Wins over `CAMERATA_EFFICIENCY`. Measures (`crates/server/src/efficiency.rs`): `warm_schedule`, `label_after_prefix`, `batch_long_cache`, `result_cache`, `truncation_retry`, `fix_prefilter`, `fix_on_haiku`, `terse_output`, `batch_default`, `applies_to_routing`, `candidates_prefilter`, `batch_warm`. An unknown name is refused before anything runs. |
| `--internal` | off (so a client engagement) | Not a client engagement: the maintainer's own development. Without it, `--backend cli` and OpenRouter models are refused before any file is read; the repository's own code is never executed; an incomplete run exports nothing. With it, an incomplete run is exported and marked INTERNAL INCOMPLETE. |
| `--run-client-tooling` | off | Opt in to steps that execute the client's own code on a client engagement (today the `cargo clippy` preview, which builds the crate and so runs its build scripts and procedural macros). Recorded in the ledger and stated in the report. |
| `--consensus` | off | Run the AI audit three times and keep only the findings at least two runs report (`CONSENSUS_PASSES` 3, `CONSENSUS_QUORUM` 2). About three times the AI cost. Not with `--finder agent`. |
| `--finder engine\|agent` | `agent` (`default_value = "agent"`) | Which finder reviews the code (section 6e). The agent finder cannot be combined with `--consensus` and needs `--full` when an earlier inspection of the same code exists; pass `--finder engine` for either. |
| `--finder-model <ID>` | Opus 5.5 (`FINDER_DEFAULT_MODEL`) | The agent finder's model. |
| `--finder-force-pieces <K>` | unset | Internal runs only: cut every unit into at least K pieces. Needs `--internal` and `--finder agent`. |
| `--compare-with <STATE-FOLDER>` | unset | After the run, compare its problems with those an earlier agent finder run left in that state folder and write the difference beside the ledger. Never in the export. |
| `--exclude <GLOB>` | none (repeatable) | A file the client and the operator agreed is not part of the inspection: a glob matched against `<repo name>/<path within the repo>`. An excluded file is not read, counted or billed and is listed as excluded by agreement. Same patterns as `camerata count --exclude`. |
| `--resume <RUN-ID\|latest>` | unset | Run only what remains of a saved run (section 14). `latest` is the newest run with work left that was started from the command line (with `--repo`, the newest of those repos). `--export` and `--max-cost-usd` may be given again, and a limit given is saved as the run's limit for later resumes. Everything else is the saved run's. |
| `--rerun-deterministic <RUN-ID\|latest>` | unset | Rerun the deterministic stages of a saved run on this build with no model call (section 6k). Conflicts with `--resume`. No key is read. `--export` may be given again. |
| `--recheck-saved <RUN-ID\|latest>` | unset | Finish a saved, incomplete run on this build from its saved report, or recheck a complete run for the deterministic checks only, as a new sealed report version (section 6k). Conflicts with `--resume`, `--rerun-deterministic` and `--plan-only`. No key is read unless `--reask-failed-judge` or `--judge-rule-fits` makes a call. For a complete run, `--export` must name a file that does not exist yet. |
| `--reask-failed-judge[=COUNT]` | off; bare flag means 5 (`REASK_DEFAULT_COUNT`) | Only with `--recheck-saved`, and the value needs an equals sign (`--reask-failed-judge=3`). Ask a failed clone check part again, at most COUNT calls. |
| `--dry-run` | off | Only with `--recheck-saved`. Print what the recheck would do and stop: no call, no credential, nothing written. |
| `--plan-only` | off | Print what a real run would take on and stop (section 6k). No model call, no network call, no credential, nothing saved. Conflicts with `--resume`, `--rerun-deterministic` and `--recheck-saved`. |
| `--bff-url <URL>` (global) | `CAMERATA_BFF_URL`, else `http://127.0.0.1:8787` | Used only by the HTTP adapter subcommands. Ignored by `inspect`. |

**No model comes from the environment.** The environment variables the CLI does read are not model
sources: `CAMERATA_STATE_DIR` (where the state folder is), `CAMERATA_DATA_DIR` (where the app's
stores are), `CAMERATA_EFFICIENCY` (the efficiency switches, a comma list of `name=on|off`),
`CAMERATA_FEATURE_MODEL_PROMPT_REDACTION` (the operator only redaction switch, section 6c),
`ANTHROPIC_API_KEY` (the key fallback), `CAMERATA_CLAUDE_PROGRAM` (which `claude` binary the CLI
backend runs) and `CAMERATA_CLI_TIMEOUT_SECS` (the hard cap on one `claude` call, default 300). The list is longer:

* `CAMERATA_LLM_VENDOR` (`anthropic` by default; `openai` or `google`/`gemini` pick another provider's transport), `crates/llm/src/llm.rs`;
* `CAMERATA_LLM_IDLE_SECS` (how long a streaming reply may be silent before it fails, default 120), `llm/cli_run.rs` and `llm/http.rs`;
* `CAMERATA_LLM_MAX_SECS` (a total time backstop for the deep tier's non streaming calls only, default 600), `ai_audit/scan_passes.rs`;
* `CAMERATA_SCAN_EXCLUDE_DIRS` (a comma list of extra directory names the file walk skips), `onboard/files.rs`;

What a run reads is what it bills, from one list. A project's Excluded by agreement list (`Project::scan_exclusions`, `onboard/scope.rs`: globs matched against `<repo name>/<path within the repo>`, set on the Inspection settings screen or with `camerata inspect --exclude` and `camerata count --exclude`) is applied in the shared walk (`WalkSink::classify` in `onboard/files.rs`, the one place a walked file is classified) and by every other reader of the checkout: the runtime audit walk, the dependency manifest walk, the osv-scanner results (filtered by path), the preview linter results (filtered by path), the symbol search (hits filtered), the code viewer, the finding context (single and batch) and the evidence check's source read. A file it names is listed under Coverage as "excluded by agreement" (`SkipReason::ExcludedByAgreement`) and is not billed. A file over the 1 MB file size limit (`MAX_FILE_BYTES`) or with a line over the room's read page that the list does not name is a warning, never a refusal, on every start path (`scope::start_checks` returns it with the other warnings: the CLI prints it to stderr, the desktop jobs and the scan route put it in the report notes, and the desktop lists it before Start from `RepoSizeWire::over_limit` with an "Exclude by agreement" action and Start left on); a pattern that matches no file still refuses the run before any model call (`scope::over_limit_refusal`) and the desktop lists it with a "Remove pattern" action and Start held. The list is part of a run's resume identity (`ModelsRecord::scan_exclusions`): a resume with a different list is refused. A pattern that matches only files never read anyway (a `node_modules`, vendored or build folder: `never_read_folder`) is a warning, never a refusal, on the desktop and the CLI (`start_checks`, preflight `warned_patterns`, `count`); Remove pattern is still offered. The package still lists it (`SkipReason::ExcludedNeverRead`, "excluded by agreement; nothing here is read by default") in Coverage, the PDF and the workbook. A pattern that matches nothing at all, or names a repo that was not read, still blocks. The secret-shaped floor rules (`audit::SECRET_SHAPED_RULES`) still search files that are not read for the inspection: a file over the 1 MB file size limit up to `MAX_SECRET_SCAN_BYTES` (20 MB) is opened one at a time by the floor (`ExtractedRepo::secret_searchable` holds its path, never its content; `files::read_for_secret_search`), and a file with a line over the room's read page keeps its decoded text in `ExtractedRepo::long_line_contents` for the same pass (`audit::audit_long_line_secrets`, which then runs the same redaction and context steps as `audit_files`). Neither is read for the inspection, sent to a model, billed, counted or put in the room. The floor's opening of those files has one total byte budget per run, all repos together (`MAX_SECRET_SEARCH_TOTAL_BYTES`, 200 MB; `files::plan_secret_search` takes the candidates in path order and skips a file that does not fit in what is left; `scope::walk_checks` applies the same rule to the pre-start warning), and the skipped files are counted in `SkippedTotals::secret_over_budget`. A file over 20 MB, one past the search budget, past the file limit or not decodable as text gets the file-name checks only (`audit_unread_paths`), and Coverage says "not searched for secrets" for it (`SkippedTotals::secret_*`, `coverage_gaps::secret_search_sentence`). A file excluded by agreement is never opened. A symbolic link gets the same exclusion first (GitHub #357): `WalkSink::symlink`, which every walk and the `git ls-files` union name a link through, marks the pattern of a link the list names (under an excluded folder or of an excluded file type) matched and puts the link in `ExtractedRepo::excluded_by_agreement` with no size under the file type rule a file gets (only a type that is read or a type not inspected yet, so a `.png` link there is listed nowhere, as a `.png` file there is), so a pattern that matches only a link does not block the start; a link the list does not name stays in `ExtractedRepo::symlinks` ("a symbolic link; what it points to is not read through it"). A link of a type the inspection never reads is still listed as a link, so a link to a folder is never silent. A path whose name is not UTF-8 text (possible on Linux, never on macOS) is named as not read, never read, in exactly one place (GitHub #360): every walk turns a walked path into its name through `WalkName::of` (`onboard/walk_name.rs`), which shows each invalid byte as an uppercase hex escape (`caf\xE9.py`) exactly as the `git ls-files` union does (`display_non_utf8_path`), and the union skips a name the walk already named. Such a file is listed under Coverage as "a file name that is not UTF-8 text; the file is not read" (`SkipReason::NameNotText`, `ExtractedRepo::names_not_text`), gets the exclusion, noise and type checks on its shown name, and is not counted; a link with such a name is listed once, as a link. Before #360 the walk read it under a lossy name (each invalid byte as U+FFFD) while the union also named it, so it was both read and named. Whether such a file should instead be read under its shown name is an open question.

**Secret search over files the inspection prunes (#619, `onboard/secret_only.rs`).** Files `is_noise_path` prunes (build output, dependencies, lockfiles, minified bundles, source maps, codegen) are still opened by the secret-shaped floor rules (`audit::SECRET_SHAPED_RULES`: `SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-PRIVATE-KEY-1`, `SEC-NO-VENDOR-TOKEN-1`, `SEC-NO-SECRET-FILE-1`), with no model call. `WalkSink::classify` names each one after the exclusion check (an agreed exclusion wins, so none is named) and before the noise return: `secret_only::class_of` gives its class (`SecretOnlyClass`: `Lockfile` by `NOISE_FILES`, `Vendored` by `VENDORED_DIRS` such as `node_modules`, `vendor`, `Pods`, `.venv`, else `Generated` by name or folder) or `None` for version control's data (`.git`, `.svn`, `.hg`), the engine's own output, a folder named in `CAMERATA_SCAN_EXCLUDE_DIRS` and a binary extension (`BINARY_EXTS`). The list is `ExtractedRepo::secret_only` (path, class, size; never content) and is not part of `files`, the counted lines, the billed count or `excluded_noise_paths`. Limits: a file over `MAX_SECRET_SCAN_BYTES` (20 MB) is counted and never opened (not searched, and its name is not checked either: it never reaches `audit_unread_paths`); one run opens at most `MAX_SECRET_ONLY_TOTAL_BYTES` (256 MB, a budget of its own so a vendored tree cannot use up the over-limit files' 200 MB) in path order, every read is charged, whether or not the file decodes (a file that does not fit is not searched); a repository names at most `MAX_SECRET_ONLY_FILES` (100,000), the rest are counted in `ExtractedRepo::secret_only_unnamed` (tests set a small limit with `files::with_secret_only_limit`). Untracked files that are not ignored are walked and searched as well as tracked ones; ignored and never committed ones are not walked. Binary extensions, `.git`/`.svn`/`.hg`, the engine's own output and folders in `CAMERATA_SCAN_EXCLUDE_DIRS` are in no count. A search task that panics keeps the run's byte budget, is not recorded as having run, and records a failed pass (`secret_only::settle_join`, `FAILED_PASS_NAME`). `enrich_secret_context` builds the `.gitignore` matcher once per call and `attach_secret_history_capture` asks git once per distinct path. **Measured (not a gate):** on a synthetic vendored tree built in a temp dir (20,000 package folders of about 10 KB each, 195 MB, ignored harness `secret_only_perf_on_a_large_synthetic_vendored_tree`), a debug build on a loaded laptop took 1.8 s to walk and name the files and 37.9 s to search them, which is the worst case the 256 MB budget allows; a release build is faster. `secret_only::search` opens one file at a time (blocking IO, one `spawn_blocking` per repo) and returns the rows (the same `secret_findings_in` and `enrich_secret_context` steps as the over-limit files) and the counts per class. The counts are `SkippedTotals::secret_only` (`SecretOnlyTotals`: `files` met and `searched` per class), outside `SkippedTotals::total` because these files are in the excluded-noise figure, not in the files-not-read list; `coverage_gaps::skipped_summary_sentence` states them with `secret_only::coverage_sentence`, which names the limits and, when a file the architectural check may be given as reference text was met (`SecretOnlyTotals::reference_files`, counted in the walk from `is_generated_only_noise`; not for `dist/`, minified bundles or source maps), that generated code in a `generated/` folder or with a `.gen` or `.generated` suffix may still reach the architectural check as reference text (`ReferenceFiles`, unchanged). The method text (`inspected_types_sentence(pruned_searched)`) claims the search only when `skipped_totals.secret_only.ran` is true and says "were not searched for secrets in this run" otherwise, and "the secret search met none of them in this run" when it ran and met none (`inspected_types_sentence(Option<bool>)`). A link or a path that is no longer a regular file is never opened and is not charged to the budget. The list-limit test hook (`with_secret_only_limit`) is `cfg(test)` and resets itself when the test panics. The non-git walk (`read_local_repo_files_noise_denylist`) still does not descend into noise folders (it cannot tell committed from installed), so there only lockfiles and files named as generated are searched; the git walk sees exactly the tracked files (`git ls-files` union) plus untracked, non-ignored ones. The label of a file that declares itself generated is `GENERATED_FILES_LABEL` ("generated: searched for secrets and by the linters, not billed"): the linters run over the folder as they do over any file, so "secrets only" was wrong.

Hand-written files of a type the inspection does not read yet are the one list `NOT_INSPECTED_TYPES` in `onboard/files.rs`: `WalkSink::classify` names them (never opening them) only after the exclusion list, the noise filter and every admission list have declined them, so a type moves out of the list by moving into an admission list. They are not read, billed or searched for secrets, and every surface states them from `ExtractedRepo::not_inspected`: `camerata count` (a `not_read` group, one text line with a per type tally and the paths capped at 10), the start warning and preflight (`not_inspected_paths`), the app's over limit notice and Coverage (`SkipReason::NotInspectedType`, "not billed" in the summary). A listed name that the runtime audit (`runtime_audit::reads_declared_runtime`) or the dependency audit (`dep_audit::reads_package_manifest`) still opens for declared versions is split off by `files::is_versions_only_type`, derived from those readers so it cannot drift, and carries the second reason (`SkipReason::NotInspectedVersionsOnly`, preflight `not_inspected_versions_only_paths`). A listed dependency file that AI detection parses (`Pipfile`, `Gemfile`, `Directory.Packages.props` and the .NET project files) is also opened by stack detection for AI detection alone (`ExtractedRepo::ai_detection_only`, see the AI detection section); it is still not inspected, billed or counted. It keeps its listing. A listed type excluded by agreement is named as excluded by agreement, and a tracked file missing from disk is not listed. `ExtractedRepo::unclassified_types` counts the files nothing claims by type and is serialized only in `camerata count --json` (`unclassified_types`), for the operator. Smart contract code (`SMART_CONTRACT_TYPES`: `.sol`, `.vy`, `.move`, `.cairo`) is in `NOT_INSPECTED_TYPES` and is split off by `files::is_smart_contract_type` into its own reason (`SkipReason::SmartContract`, "Smart contract code (outside this inspection)", preflight `smart_contract_paths`). Every other file nothing claims is no longer only tallied: the walk lists its path in `ExtractedRepo::unrecognized` (never opened), and it reaches every surface as `SkipReason::UnrecognizedType` ("File type not recognized"), with one line per type, "File type not recognized (.zzz, 2 files)" (`files::unrecognized_type_line`), from `ScanInputFacts::unrecognized_types` in Coverage and the Not checked sheet, from `scope::not_read_rows` in the start warning, and from `RepoSizeWire::unrecognized_types` in the pre-start check, where each group is a row that expands to its paths (`source_ui::NotReadRowView`, ids `not-read-row-N`, 100 paths shown then "and N more"). The pre-start rows are information only and never hold Start. The operator tally `unclassified_types` is unchanged. The method text (`files::inspected_types_sentence`) says a file of such a type is listed under Coverage as not read.

* `CAMERATA_DISABLE_DEP_AUDIT` (turns the dependency audit off; a test seam, never for production), `dep_audit.rs`;
* `CAMERATA_NO_KEYCHAIN` (do not read the OS keychain; a test seam that adds no credential source), `crates/llm/src/credentials.rs`;
* `CAMERATA_EXPORT_TRIAGE_LOG` (when set, `camerata inspect` writes the operator's triage log beside the export zip as `<zip stem>-triage-log-INTERNAL.csv`; the triage log is never inside a package, and the release gate refuses a package that carries `csv/triage-log.csv`), `CAMERATA_REPORT_BRAND` and `CAMERATA_REPORT_PREPARED_BY` (standing defaults for the export's brand and prepared by lines when the export dialog posts none), `report_export.rs`.

**Refusals before anything is read or spent** (`validate_args`): `--client` blank; `--repo` not a
directory or given twice; `--repo-name` count or format wrong; `--export` parent missing;
`--batch` with `--realtime`; `--batch` without `--backend api` or without a key; `--reask-failed-judge` or `--dry-run` without `--recheck-saved`; `--recheck-saved`, `--rerun-deterministic` or `--resume` together; a bad
`--efficiency` entry or spend limit; the finder combinations of section 6e; the client lock
(section 6f).

**Exit codes of `inspect`** (`inspect_cmd.rs`): 0 complete (or `--resume` of a run that is already
complete, which says so and does nothing); 1 failure or a refused resume; 3 the release gate refused
the export (nothing is written); 4 the spend limit stopped the run; 6 incomplete, `--resume` finishes
it (a part failed after its retries and second try, or an outage stopped the run; the stop reason is
in `run.json`); 130 the operator stopped it with Ctrl+C (or pressed it twice); 143 the operator
stopped it with SIGTERM. Codes 5 and 7 are retired (owner's binding answer, 2026-11-30).

**Ctrl+C and SIGTERM** (`inspect_cmd/operator_stop.rs`). The listener runs on a thread of its own
from the start of the command. The first signal calls `RunControl::stop`, the same stop as the app's
Stop: dispatch is refused, every network wait ends, and every live provider batch is asked to cancel
at once, each within `CANCEL_TIMEOUT` (7 seconds); a batch that is not canceled is listed with its id
in the failure report and in the run's notes. While the stop cancels, the pipeline is still
polled (every new send is refused), and a little longer while a batch submit is on its way, at most
`STOP_DRAIN` (7 seconds) from the signal: a batch the provider accepts as the run stops is canceled
by the submit itself and listed in the report, canceled or not, and a submit still on its way at
the end is named too. Then the pipeline is dropped where it stood (the journal already holds every
reply), and the command exits 130 or 143. Any stop wakes a call asleep in a network-wait step at
once, the agent finder's included. A part refused after the run's own stop names its reason (the
provider not reached, a rate limit that would not clear, billing). The process is gone within
`STOP_EXIT_WINDOW` (10 seconds) of the first signal. The listener's thread ends it itself on a second
signal (130 for Ctrl+C, 143 for SIGTERM), or when the stop is still at work at the start of the
window's last `FORCED_EXIT_SHARE` (2 seconds) with the first signal's code. That forced exit
(`operator_stop/listener.rs`, #697) does not leave batches behind: `run_stoppable` hands its
`RunControl` to the listener (`StopSource`, held weakly), and before exiting the listener calls
`RunControl::cancel_reachable` from its own thread and runtime, so it works while the pipeline's
thread is blocked and `RunControl::stop` never ran or never heard back. It refuses further dispatch
and cancels every live batch and every batch whose cancel `stop` asked and never heard back on (the
control moves batches from its live list to a canceling list in one step), each within the time
left before the window's last `NOTE_SHARE` (half a second) and never longer than `CANCEL_TIMEOUT`.
One more signal cuts those cancels short. Its report is the whole stop: the control keeps every
cancel outcome that ever answered (the stop's own and the late submits'), so a refusal `stop` heard
before the forced exit is listed too, and each batch whose cancel did not answer is listed by id. It
then writes the stop note into the failure report (`StopReport::forced_exit`: the signal and why
the exit was forced) and prints the same stop summary as a normal stop. Exactly one path records the
stop (`RunReach`): the run's own path once its stop ended (`settle`), or the forced exit once it took
the stop over first (`claim`). A run whose stop the forced exit claimed records nothing and returns
the forced exit's record (`forced_done`) instead, even if its pipeline comes back meanwhile, so the
run's path never ends the process while the forced exit is still canceling. `write_operator_stop`
and `failure_report::write` write through a temporary file of their own per write (the process id
and a counter) and a rename, so a process that ends mid-write never leaves a torn `failures.json`,
and the forced exit's note and a pipeline that comes back and writes its own end-of-run report at
the same moment never share a temporary file; the note is also given up at the window's end, so a
hung disk cannot hold the process. The forced exit does not touch the run folder, which the blocked
pipeline may hold. When the run's own path already settled, the forced exit leaves it alone and
waits out the full window, as before. A run that finishes after the forced exit took over is still
reported as stopped, with the code the listener exits with (the second signal's, when one forced the
exit). Should the listener's thread panic after a signal, it still exits the process with that code,
so a run waiting on the forced exit is never left waiting. The listener prints from a blocking
thread and waits for the line no later than the window's end, so a pipeline thread blocked while it
holds the stderr lock loses the line, never the exit. A cancel given no time at all (a second signal
in the window's last instant) is listed as "no time was left before the exit to wait for the
cancel". The forced exit reaches the run only when the listener itself is handed to `run_stoppable`:
a caller that wraps it in another future (`async { listener.await }`, a `select!`) passes only the
signal, and its forced exit then cancels nothing. One narrow loss remains: if a pipeline that came
back writes its own end-of-run report after the forced note and before the exit, and nothing in that
run is unresolved, `merge_history` drops the earlier stop (a complete run clears it) and the note is
gone; the window is microseconds and the stop summary on stderr normally lists every batch. The window
itself is never widened. A run that finishes inside the drain window exports nothing: the pipeline
reads `RunControl::is_stopped` before the export phase and saves the run as incomplete ("the
operator stopped the run, so nothing was exported"), internal and client runs alike. The control
keeps the id of the run it last held (`RunControl::last_run_id`), and the recheck sets the run's
ledger file on it, so a stop that lands after a recheck let go of its folder still names the run and
writes its failure report.

**What it prints.** `camerata inspect: wrote <path> (<bytes> bytes), backend: <api|cli>, findings:
<n>`; `release gate: passed (<n> checks)`; `integrity ledger: <path>`; the token and cost report; the
efficiency measures that were on; the spend limit block; each `run note:`; the ledger summary in four
sections (PIPELINE STAGES with a `!!` on any stage that does not reconcile, DETECTION FAMILIES, NOT
RUN, FAILED PASSES, then BATCH RUNNER NOTES when there are any; `--verbose` adds PER-RULE DETAIL);
`failure report: <path>`; `operator note (never exported): <path>`; `run: <id> (camerata inspect
--resume <id> runs only what remains)`; and the per stage telemetry table.

### The other subcommands

| Command | What it does | Exit codes |
|---|---|---|
| `camerata repeatability --repo <PATH> --max-cost-usd <USD>` | Measure run to run drift: the full AI pass twice with every answer cache bypassed, then the difference by tier, rule and severity and the findings one run reported and the other did not. Prints the pre-flight first and **refuses without `--max-cost-usd`** (each run gets half; refused when one run's estimate is above its half). Writes nothing. Flags: `--backend`, `--model`, `--calibration-model`, `--efficiency` (`result_cache` is always off), `--format text\|json`, `--internal`. | 0 both runs complete, 4 either incomplete |
| `camerata integrity-gate --ledger <PATH> [--profile graded\|smoke]` | Evaluate a ledger `inspect` wrote: did everything that should run, run. `graded` (default) requires every engine that must run for any repo to have run and treats a scoped-out semantic tier as a blocker. `smoke` checks structure only and cannot catch a dark tier. | 0 pass, 1 degraded, 2 the gate could not run (never a pass) |
| `camerata release-gate <ZIP>` | The export release gate over a ZIP on disk: the same checks `inspect --export` runs, never printing a secret value. Build with `--features pdf-text` to check the PDF's text too. | 0 clean, 3 blocked, 2 could not run |
| `camerata count <REPO> [--json]` | Count a repo exactly as the inspection reads it: files and counted lines (the one definition, section 6j) per language, plus what the noise filter excluded. No model, no network. This is the number a quote is priced on. | |
| `camerata cost-regression --baseline <LEDGER> --current <LEDGER> [--threshold-pct N]` | Compare two inspections of the same code: cost per 1,000 counted lines. Default threshold `DEFAULT_COST_REGRESSION_PCT`. | 0 within, 1 regressed, 2 cannot compare |
| `camerata seed-review <FIXTURE> --data-dir <DIR> [--variant base\|moved\|clean\|pack] [--force]` | Write a demo review project into a data directory through the server's own stores. `pack` is the Agent Pack's client project (#773): the clean inspection of the sample `acme/agent-pack-sample`, whose clone holds the files a coding tool reads, on a client engagement. No model, no network. Refuses a non empty data directory unless `--force`. Never deletes. | 0 seeded, 1 refused |
| `camerata schedule history <PROJECT>` | Print one project's schedule history (#493, section 6w): one row per slot, newest first, with the slot, trigger, claimed at (UTC), outcome, reason and released on (the local date). Reads `<data dir>/camerata/schedule-history/<PROJECT>.jsonl` and changes nothing. A project with no history prints "No slot has come due yet." A line cut off part way (wherever it sits) or an unreadable line is skipped and named on stderr. No model, no network. Operator only. | 0 printed, 1 the file could not be read |
| `camerata corpus check\|confirm <DOMAIN> <YYYY-MM-DD>\|lock\|check-sources` | The rule corpus bookkeeping: staleness watermark, the lock of rule versions and content hashes (refuses a rule changed without a `version` bump), the cited source check. | |
| `camerata stories`, `run`, `uows`, `assign`, `start-run`, `events`, `recent-events`, `feedback` | Thin HTTP adapters over the running BFF's `/api/*` routes. | |
| `camerata acceptance`, `gate-probe`, `eval` | In process checks of the gate and the deterministic floor. No model, no network. | |
| `camerata live-demo`, `build-demo`, `po-demo`, `worktracker-demo`, `maintenance-demo`, `deploy-demo`, `worktracker-live`, `projects-live` | The demo and live harness commands. | |

The `integrity-gate` flag help in `main.rs` still says the ledger is `<repo>/.camerata-scan-ledger.json`.
That is the pre 2026-10-18 location. The ledger is in the state folder (below); `inspect` prints its
path as `integrity ledger:`.

### Project settings and scan options in the app that shape an inspection

In the app the same pipeline is driven by the open project's settings and by the scan request the
scan screen sends (`AuditReq`, `crates/server/src/routes/scan.rs`). Where a setting has a command line
twin it is named.

| Setting | Where | Default | Command line twin |
|---|---|---|---|
| Backend `api` or `cli` | project (`POST /api/projects/:id/backend`) | a brand new project starts on `api` (`ProjectBackend::for_new_project`). A legacy project file with no backend reads as `cli`. | `--backend` |
| Client engagement | project (`POST /api/projects/:id/client-engagement`) | on for every new, imported or legacy project until the operator turns it off | `--internal` turns it off |
| Run client tooling opt in | project, same route (`client_tooling_opt_in`) | off | `--run-client-tooling` |
| The stage models and the Finder | project, Settings lane (section 6f) | section 6f | the model flags and `--finder` |
| Escalation rate, floor, "May exceed the budget" reasons | project, Settings lane (`ReviewSettings`) | 1.0, 20, the seven reasons of section 6g | `--escalation-rate`, `--escalation-floor` (the reasons have no flag) |
| Engine Check sample size | project, Settings lane | 50 (0 turns the first sample off) | none |
| Spend limit | scan screen, "Spend limit (USD)" (`max_cost_usd`) | blank: none | `--max-cost-usd` |
| Scan model and calibration model | scan screen picks, over the project's | the project's, else the built-in defaults | `--model`, `--calibration-model` |
| Mode `auto`, `parallel`, `sequential` or `batch` | scan request (`mode`) | auto: batch on the API backend, real time on the CLI backend | `--batch`, `--realtime` |
| Thorough calibration (`thorough`) | scan request | off. The calibration pass runs several times and takes a conservative consensus. Costs more. | none |
| Incremental (`incremental`) | scan request | on. With the engine finder, only files that changed since the last scan of the project are re-audited and cached findings are carried forward. With the agent finder it has no effect: an agent run is always full (`uses_prior_manifest`). The UI's "Full scan (ignore incremental cache)" checkbox sends `false`. The first scan of a project is always full. | `--full` |
| Deep tier (`deep`) | scan request | off. Three extra whole repo lenses (SOC 2 gap analysis, a deep security audit, a threat model). Advisory, the most expensive tier. Not exposed on the command line. | none |
| Run AI review, Run deterministic scans (`run_ai_review`, `run_deterministic`) | scan request, the scan type selector | both on. With the AI review off the run makes no model call. Both off is forced back to both on (never a no op scan). | none |
| Allow partial (`allow_partial`) | scan request | off. Without it a project with a repo that has no local clone is refused and names the missing repos. With it the report lists them as not inspected and the release gate refuses to package it. | none |

### The state folder layout

The per user state folder (`crates/api-types/src/state_dir.rs`, re-exported from
`crates/server/src/scan_cache/state_dir.rs`): `~/Library/Application Support/camerata/` on macOS,
`$XDG_DATA_HOME/camerata` or `~/.local/share/camerata` elsewhere, the temp folder if there is no
`HOME`. On a default install it is the same folder as the app's stores. `CAMERATA_STATE_DIR`
replaces the platform data directory (`camerata/` is still appended). Nothing here is written into
the scanned repository.

Earlier versions kept this folder in the platform cache folder (`~/Library/Caches/camerata/` on
macOS, `$XDG_CACHE_HOME/camerata` or `~/.cache/camerata` elsewhere), which macOS may empty under
disk pressure. On the first start of each process, everything there except `tmp/` and the
`.state-*` files is moved to the new folder, merged by run id (PO ruling on #342, 2026-12-01): each
top level entry and each run (`runs/<run-id>/`) moves whole, renamed, or copied into
`.state-migration-staging/` in the new folder, verified byte for byte, placed and synced to disk.
Only then is the old copy removed: it is first renamed in the old folder to
`.state-removing-run.<run-id>` (or `.state-removing-top.<name>`), then removed, so a kill part way
through a removal never leaves part of a run under its own name. Nothing is ever overwritten:

- an entry not in the new folder moves;
- an entry already in the new folder that is identical (the same file list and the same bytes in
  every file; an interrupted move placed it) has its old copy removed after the check. Anything
  short of identical, a partial copy included, is never treated as placed;
- an entry in the new folder with other contents is left untouched in both folders. A run id in
  both is listed on the scan screen with both locations (`state_dir::runs_in_both`, in
  `GET /api/inspections` as `state_folder.runs_in_both`).

Nothing moves while a run in either folder is live (the run store's lock probe on
`runs/<run-id>/lock.json`) or another Camerata process still uses the old folder. Then the old folder
stays in use when the new one has no runs, otherwise the new one; one log line on stderr says why,
and the move is tried again on the next start. A kill at any point leaves every run whole in one
folder or the other; the next start clears the staging folder, finishes every removal whose entry is
in the new folder and finishes the move. Each entry is appended to `.state-migration.log` in the new
folder as it lands (time and name, no content; a `returned` line when a failed step puts it back),
and the scan screen shows how many runs moved in the last 7 days (`state_folder.runs_moved`), each
run once. The move creates two lock
files: `.state-migration.lock` in the new folder (two processes starting together take turns) and
`.state-dir-in-use.lock` in the old folder (held shared by a process that keeps it). Nothing is
moved while `CAMERATA_STATE_DIR` is set. Source deletion searches the folder in use, the other
default folder and the staging folder (`StorageRoots::state_dirs`), and the old copies waiting for
removal (`.state-removing-*`) in each.

A test never resolves the real folders: a cargo test binary, or a binary started under nextest (it
inherits `NEXTEST_RUN_ID`), gets `<temp>/camerata-test-state/camerata` whenever either default
folder is outside the temp folder. Cargo sets `CARGO_TARGET_TMPDIR` only while it compiles an
integration test, so under plain `cargo test` a spawned binary inherits no harness variable. There
the guard is `crates/cli/tests/spawned_binary_gets_a_temp_state_dir.rs`: it checks each spawn of a
built binary in a workspace test (`Command::new` of a built binary, the shared offline helper
`camerata_test_env::offline_command` or `assert_cmd`'s `cargo_bin`) and requires
`CAMERATA_STATE_DIR` on that same command. A spawn of another program carries the comment
`// not a Camerata binary`. A spawn that leaves the folder unset on purpose carries the comment
`// deliberately unsets the state folder` and an `env_remove` of the variable on the same command.

The per call system prompt files (`tmp/system-prompts/`) are disposable and stay in the cache
folder. The key `<key>` is `<name>-<fnv32 of the
canonical path>` for one repo and `project-<count>-<hash of the sorted paths>` for several.

| Path | What it is |
|---|---|
| `<key>.cache.json` | the incremental scan baseline (`ScanManifest`), written by `camerata inspect` only after a complete scan with the engine finder. This file is the command line's only. The app's baseline is a separate store, `<data dir>/camerata/scan-cache.json`, one file keyed by project id, written after every scan that has an active project, agent finder included (see 6d step 15) |
| `<key>.ledger.json` | the pipeline integrity ledger: counts, no code. Read by `integrity-gate` and `cost-regression`. |
| `<key>.failures.json` and `<key>.failures.md` | the operator's failure report: every failed part with every attempt's status, provider error, request id and waits. A part a later attempt completed stays as history with a `resolved_at`. Also lists the Standard fixes and the detail fallbacks. Removed when nothing failed now or before. |
| `<key>.rewrite_advisory.json`, `.md`, `.history.jsonl` | the operator's rewrite advisory (fix or rewrite is the architect's call alone). Never in any zip. The history keeps up to 500 runs' raw numbers. |
| `<key>.finder-run.json`, `<key>.run-difference.md` | agent finder runs only (section 6e) |
| `project-<n>-<hash>.repos.json` | which folders a several repo project's cache and ledger cover, so source deletion can find them |
| `runs/<run-id>/run.json` | the saved run's record (section 14) |
| `runs/<run-id>/lock.json` | the lock, with process id and a heartbeat |
| `runs/<run-id>/calls/`, `batches/` | every stored model answer, and every submitted Message Batch |
| `runs/<run-id>/prior_manifest.json` | the incremental baseline the run started from |
| `runs/<run-id>/rules/sha256-<hex>.json` | the rule snapshot: the parsed rules the run loaded, named by its pinned rule digest (section 14) |
| `runs/<run-id>/checkpoints/` | stage checkpoints: `finder_<repo>`, `alternatives_<repo>`, `fix_<repo>`, `duplicate-check` and the others |
| `runs/<run-id>/cost_checkpoint.json` | the latest cost checkpoint |
| `runs/<run-id>/preflight_plan.json` | the agent finder's pre-flight plan (pieces, cost of one piece, joints calls), kept when the run starts so a resume can count and price the pieces it leaves (#576). Figures only |
| `runs/<run-id>/duplicate_checks.json` | the duplicate check's answers |
| `runs/<run-id>/rule-candidates.json` | the rule candidate list (section 6p): written beside `report.json` every time the report is saved. Operator-only, never in an export |
| `runs/<run-id>/finder-rooms/`, `finder-traces/` | agent finder, CLI transport |
| `scan-mirrors/` | the scan's private copies of each repository (`scan_mirror.rs`): every external tool runs on a mirror, never on the checkout. Removed after the scan; a test process gets a temp folder instead. Each run folder names the repository it copies in `source-path`, and deleting a checkout's source deletes its mirrors in every state folder (issue 717). The purge never follows a link (a linked `scan-mirrors` or staging folder, or any path resolving outside the state folder, is recorded as failed), skips a mirror whose scan is alive (`Skipped`) and records mirrors that name no repository and every `.state-removing-*` as one `UntraceableCopy` item holding a count; their paths go to the log only. Resume does not read an existing mirror, so none needs protecting from a purge |
| `.state-migration.lock`, `.state-migration.log`, `.state-migration-staging/` | the move from the cache folder: its lock, its record of moved entries and its staging folder (empty except during a copy) |
| `.state-removing-*` (old folder only) | an old copy the move verified in the new folder and is removing; the next start finishes it |

Run folders are mode 0700 because they hold model answers derived from client code, and deleting a
checkout deletes every file here that covers it. The newest 5 runs per project are kept
(`DEFAULT_KEEP_RUNS`). The app's own stores are under `<data dir>/camerata/` (section 7): the
decisions, edits and Engine Check verdicts are `decisions/<project>.json`, `edits/<project>.json` and
`engine-check/<project>.json`.

---

## 6j. Running a scan: the estimate, the spend limit, the cost panel and the backends

> Added 2026-11-18.

### The counted line and the cost basis (GitHub #336)

The one written definition of a counted line, used the same way by the count, the estimate, the
quote, the report and the site:

> A counted line is a non-blank line in a file the inspection reads. Files it does not read (generated, vendored, minified, lockfiles, binaries and the listed not-read types) are not counted, even where a deterministic search still covers them (secrets, lockfile advisories). Comments and test files count, because they are read. `camerata count` is the one implementation; the full inspection estimate (`camerata count --estimate`), the Agent finder's estimate, the quote, the report and the site use its number, and the Engine finder's estimate is sized in characters instead.

The code home is `crates/server/src/onboard/count.rs`: `COUNTED_LINE_DEFINITION` (the sentence above,
which `crates/server/tests/counted_line_agreement_e2e.rs` holds TECHNICAL, USER_GUIDE, CLIENT_PACKAGE
and the README to) and `counted_lines`, the one function that counts. Which files are read is
`files::read_local_repo_files` (`WalkSink::classify`, the one place a walked file is classified, with
the project's exclusion list from `onboard/scope.rs`), and every reason a file is not read is listed by
`count::not_read_groups`. The report's `ScanReport::code_lines` (`propose::count_source_lines`, whose
`non_blank_lines` calls `counted_lines`), the escalation budget per 1,000 counted lines and the plan a
real run prints (`run_plan::plan`, the ADMISSION lines of `camerata inspect --plan-only` and the app's
plan, which counted blank lines too before #336) all count through it. The same e2e test pins that
`camerata count`, the plan and the report of a run with no model calls state the same counted lines on
one fixture. The engine finder's estimate is sized in characters, not lines.

**No exception.** The agent finder's estimate (`preflight::agent_finder_pieces`, so the pieces, the
rows, the dollars and the repository size the app prices) and its per-piece spend ceiling
(`run/piece.rs` `lines_of`, also the plan's PIECES block) count through `counted_lines`, and the token
fits (`AGENT_FINDER_POOLED_FIT`, `AGENT_FINDER_MODEL_FITS`) are fitted on counted lines (section 6e). The two cannot drift: a
unit test compares the plan's lines with the estimate's on a file with blank lines, and the e2e test
pins the same number as the count, the plan and the report.

**The cost basis.** Every cost estimate the app shows is at API prices, with the batch discount and the
prompt caching the engine really applies, never the CLI backend's own prices.
`ui_core::scan::priced_mode` is the mode the engine really runs (`estimate_mode`, then batch on the CLI
backend, which cannot use Message Batches, as parallel), and `cockpit_run_estimate` prices it with the
API backend's arithmetic whatever the project's backend. The label says its basis
(`scan::inspection_run::engine_basis_line`): "At API prices with prompt caching. The batch discount is
applied: the scan is half price." when the priced mode is batch, else "At API prices with prompt
caching. The run is real time, so the scan is full price."; the agent finder's figure carries
`AGENT_ESTIMATE_BASIS` ("At API prices. The finder stage is not batched: each piece is a live
conversation."). Not changed by #336: the spend limit's reserve (`usage_meter`) and the command line
pre-flight (`crates/cli/src/inspect_cmd/preflight.rs`) still price a CLI backend run with the CLI's
own arithmetic (its plan only output is already labelled "projected, API prices").

### The pre-flight estimate

Printed before the first model call (the command line prints it, the cockpit shows it on the scan
screen). Code: `crates/server/src/preflight/wording.rs` (`build`; the command line's
`inspect_cmd/preflight.rs` re-exports it, so the command line and the app's pre-flight route word the
same estimate the same way), the arithmetic in
`crates/ui-core/src/scan.rs` (`estimate_run_cost_by_repo`) and the facts in
`crates/server/src/preflight.rs`. It is "an estimate, not a quote". It prints:

* the estimated cost, the token count and the number of model calls;
* an "at most" figure when the ceiling is above the expected figure: the worst case if the scan
  reports sites at the highest rate seen and the detail step needs every repeat round on every
  finding. The usual run pays for its first round only;
* the basis: characters of code, files, the number of rules the model checks, the scan, calibration
  and group review models, the mode and the backend;
* one line for each repo of a several repo run, and a repo that could not be read is named and left
  out of the figure (the run is refused, naming it, rather than priced smaller);
* on the API backend, the exact input size of one scan pass as counted by the API (free, not billed);
  on the CLI backend, "not available";
* the consensus and incremental notes, and the spend limit line.

**It can overestimate.** It prices a full scan, so a run with an earlier cache costs less ("a
previous scan's cache exists; unchanged files reuse its findings, so this run can cost less"). With
`terse_output` the detail step is an upper bound, and "rule routing by declared scope is not
modeled, so a scan that skips rules costs less". The engine finder's figure prices the scan,
calibration, group review, fix and (when a clone rule is selected) clone judge models. It does not
price the duplicate check or the rule fit judge (section 6p: its calls are known only once the finder has named its findings; a recheck's `--dry-run` prints them). A model with no list price leaves its stage out of the figure, and the
figure says so (the group review model is named when that happens).

**The agent finder's estimate** is the token fit of section 6e (tokens per 1,000 counted lines and per
piece, priced for the finder model, plus a figure per joints call, with a low and a high multiple). It is the finder stage alone: the group review, the fix stage,
the rule fit judge and the duplicate check are extra. The cockpit shows it as a line under the estimate for each repo.
Help text differences (the code is stated throughout this file): the `--calibration-model` help says "project-less model floor" (`main.rs`) while the default is Opus 5.5; the `integrity-gate --ledger` help names the old repo path of the ledger (section 6i); the outage rule of three failures in a row that must span 120 seconds is in a code comment (`run_health.rs`), not in the CLI help.

Known gap: `camerata inspect --finder agent` still prints the engine finder's estimate text
(`preflight::build`). The agent finder's own text, `preflight::build_agent_finder`, exists and is
tested but nothing in the pipeline calls it. The pieces are priced for the cost checkpoint's plan
(`controls.checkpoint.plan`) in either case.

### The spend limit

`--max-cost-usd` on the command line, and the "Spend limit (USD)" field on the scan screen (blank means none). Code:
`crates/server/src/cost_cap.rs`. It is a guard against a runaway bill, not a saving, so it fails
loudly: a run that stops early is incomplete, and says so everywhere.

* Without it there is no limit. The pre-flight still prints the expected cost.
* **A client inspection started from the app needs one** (#564). On `POST /api/onboard/audit/start`
  (in the job, through `AuditJobOptions::spend_checks`, set only by that route) and on the
  synchronous `POST /api/onboard/audit`, a client engagement (`Project::client_engagement`, or no
  project) whose limit is blank, zero or not a positive number does not start: "This client
  inspection did not start: it needs a spend limit. Enter a spend limit above zero in US dollars (the
  pre-flight suggests one), then start again. Nothing was read and no model was called." A limit a
  real run would refuse under its projection does not start either, with the plan's own reason (the
  agent finder's checkpoint projection, the clone judge's stage boundary, the batch gate); a run with
  the AI review off calls no model and is not refused for its projection. Both checks run after the
  client lock and the build check, so those reasons keep their precedence, and before any repository
  is located. An internal inspection may leave the limit blank.
* **Checked before every model call or batch of every stage** starts: each scan pass, the alternatives
  call, each detail regeneration batch, each calibration batch, each group review call, each fix
  batch, each deep tier call, each clone judge batch, each agent finder piece and the joints call.
  A call that has started always finishes. So a run can end about one pass over the limit (a pass
  can include one retry).
* A pass is admitted only while `spent + in flight x reserve < limit`, where the reserve is the
  larger of the most any one call has cost so far and the most any request built so far could cost
  (its whole prompt at the full input rate plus its `max_tokens` at the output rate). The first pass of
  a run is always admitted, so a limit smaller than one pass still lets that one pass finish.
* A stage is blocked once spend reaches the limit and once the limit has stopped anything, so nothing
  starts after the limit has bitten. What it holds back is recorded as not run with class
  `spend_limit` and listed under FAILED PASSES.
* A Message Batch cannot be cancelled cheaply, so the limit is checked before submission against a
  projection (the estimate). A batch that was submitted runs to completion.
* Every model the run will call must have a list price in the registry, or the run is refused
  before anything runs, naming each unpriced model: "The spend limit cannot be enforced: ... has no
  price in the model registry". If a call's cost becomes unknowable mid run, the run stops and says
  the limit "COULD NOT BE ENFORCED".
* **On a resume the limit counts the whole run:** fresh spend plus the stored replies' cost. The
  resume prints "spend limit: $X. The limit counts the whole run, stored replies included: $Y is
  already spent, so $Z remain for what is left to do", or that no further call will be sent when the
  stored replies already pass the limit. Set the limit to the stored spend plus what you will allow
  for the rest. The stored spend (`run_store/resume_cost.rs`, `stored_spend`) reads `calls/`,
  `batches/` and the agent finder's stage checkpoint (`checkpoints/finder_<repo>.jsonl`, the last
  line of each key, as the replay reads it), because a finished finder piece is kept there and not in
  `calls/`. Other stages' checkpoint lines are not added: their replies are already under `calls/` or
  `batches/` (#567). A stored reply that recorded no dollar figure is priced from its tokens at the
  model's list prices, as the usage meter prices a live one (#576).
* **A stored cost that cannot be priced refuses a resume under a limit (#576).** A stored reply with
  no dollar figure whose model has no list price cannot be counted, and counting it as nothing would
  let the resume spend past the limit. `RunStore::stored_usd_for_limit` then refuses the resume
  before any call, in both the command line and the app: "Run <id> cannot be resumed under its spend
  limit of $X: N stored replies recorded no cost, and <model> has no list price to price their tokens
  from, so the limit cannot count what the run already spent. Nothing was sent to a model. Start the
  inspection again to run it under a limit." The cockpit's preview (`preview_resume`) shows the same
  refusal under the limit the run saved. With no limit the figure only informs, and the resume's
  stored line says what it leaves out.

### The live cost panel and Approve and continue

The agent finder runs as many pieces, so a run can drift over its estimate while it is going. The
cost checkpoint (`crates/server/src/cost_checkpoint.rs`, type in
`crates/api-types/src/cost_checkpoint.rs`) projects the total as the run goes and pauses it **before**
it goes over the approved amount. There is no second stopping mechanism. The approved amount is the
spend limit, and a projection over it stops the run through the same spend limit stop, with its own
cause ("the run was paused because its projected cost went over the approved amount"). A run with no
spend limit has no checkpoint.

* **The projection** = spent so far (a resume counts its stored spend) + the pieces left times the
  average cost of the pieces finished in this run (the pre-flight figure per piece while none has
  finished) + the joints calls still to come + the pre-flight figure for the stages after the finder,
  scaled by the problems found so far against the problems the estimate assumed, less what those
  stages have spent. It is compared with the limit at whole cents, so a limit typed from an estimate
  shown to the cent never pauses with "(+$0.00)".
* After each finished piece the command line prints "Spent $X of $Y approved; projected $Z for the
  finder stage". Each checkpoint is written to `cost_checkpoint.json` in the run folder and published
  to the scan job's state, which the scan screen polls.
* **Arming** is `RunStore::arm_checkpoint`, the one function the command line and the app's scan job
  both call: it points the checkpoint at the run's folder and, when the controls carry no pre-flight
  plan (a resume has none), starts the projection from the checkpoint the earlier attempt left there
  (`CheckpointPlan::from_stored`). So the app's resume route can tell a checkpoint pause from the
  folder (`checkpoint_stopped`), and a resume at a raised limit still under the projection pauses
  before its first fresh piece on both paths (#567).
* **The pre-flight plan of a new run** (pieces, cost per piece, joints calls) has one producer,
  `preflight::checkpoint_plan_for_run`, and both paths set it before the run is saved (#635). The
  command line builds it from the facts its pre-flight priced. The app's scan job, on a fresh start
  (a start from the scan screen, a restart of a saved run and a client source rescan, all through
  `start_audit_job`), gathers the same facts and builds it through
  `preflight::new_run_checkpoint_plan` before `RunStore::create`, whenever the AI review will run on
  the agent finder. A plan that cannot be built (a repository folder that cannot be read) fails the
  job with a plain sentence that names the repository: nothing is saved and no model is called. The
  engine finder has no plan on either path. The plan's builder in `preflight::wording` is
  crate-private, so nothing else builds the plan inline. The synchronous `POST /api/onboard/audit`
  handler does not set it; that route has no caller and is filed for deletion (#829).
* **The cost panel** (`crates/ui/src/cockpit/scan/cost_panel.rs`): a "Cost" heading with "Spent $X of
  $Y approved", a bar, "Projected $Z for the finder stage" (or "with the group review" or "with the
  <name> stage"), and "N pieces done, M left". It shows while a run goes and after it ends, and says
  nothing without a checkpoint.
* **The limit a resume runs under is saved with the run (#746).** `RunStore::save_spend_limit`
  writes the resume's effective limit to `max_cost_usd` in the record's `args` (the command line's
  arguments and the app's scan request both keep it under that key). The app's job and the command
  line call it once every refusal of the resume has passed (the kept models, the client lock, the
  version check, the unpriced-model check), so a refused resume saves nothing. A later resume that
  names no limit, after an outage stop for one, reads the limit it last ran under, and the resume
  confirmation's `saved_limit_usd` shows it. A resume that names none, or the limit already saved,
  writes nothing. A value below the run's spend is not refused: the resume pauses at once with no
  new work, and the saved limit is that value.
* **A pause** shows: "Paused before going over the approved amount. Approved $A, spent $S, N pieces
  left. New estimate $E (+$D). Approve to continue: resume with a spend limit of at least $L." The
  advised limit is the new estimate plus a reserve (what the hard limit holds back for pieces in
  flight), rounded up to the cent, so a resume at exactly that figure is not refused its last pieces.
* **Approve and continue.** Two buttons: "Approve and continue" (disabled until the job has ended and
  the run is saved: "The run can be approved once its job has ended and it is saved.") and "Stop here".
  "Approve and continue" asks to confirm and sends nothing: "Resume this run with a spend limit of $L?
  Work already paid for is not paid for again." with "Confirm and resume" and "Back". Only the
  confirming click resumes the run, at the advised limit. "Stop here" leaves it paused: "The run stays
  paused. It can be resumed later." with a "Back" that returns to the two buttons. The resume
  confirmation's spend limit field sends no override when it is blank or the same to the cent, and
  refuses a number that is not positive ("the spend limit must be a positive number of dollars").
  On the command line the same is `--resume <ID> --max-cost-usd <the advised figure>`.

### Run to completion

No client deliverable has a failed portion. The rules, all of them in code:

* A part that fails is retried inside the transport, then once more at the end of its stage when the
  failure was transport trouble (section 6d). A reply the model gave and that was unusable is never
  sent again unchanged.
* A failed or not run part, a fatal AI error or a repo not inspected makes the run incomplete. A client
  export of it is refused before anything is built. The message names every reason and nothing is
  written. The export of an `--internal` run is marked INTERNAL INCOMPLETE and is **not for a client**.
  The release gate refuses to let such a package out as a client package.
* The failure report (operator only) lists every failed part with every attempt.
* `--resume` retries only what failed (section 14). It refuses, in plain words, if a repo's commit or
  files, the models, the rules or this version of Camerata differ from the saved run. A run already
  complete says so and does nothing.
* A scope limit that is disclosed on purpose (a tool not run by policy, a file over the size cap) is a
  coverage note, not a failed part.

### The two backends

| | API backend (`--backend api`, the default) | CLI backend (`--backend cli`) |
|---|---|---|
| What it is | The Anthropic Messages API, billed per token, with the key saved in the app or `ANTHROPIC_API_KEY` | The operator's own Claude Code subscription, one `claude -p` process for each call |
| Client engagement | allowed (the only backend a client engagement may use) | refused. Internal runs only, with `--internal`. |
| Message Batches | yes: on by default (half price on every scan token), failed items resubmitted once | no: the scan runs in real time, with the notice "The CLI backend cannot use Message Batches, so this scan runs in real time (parallel). Use the API backend for the batch discount." |
| Exact token count | one free API count of a scan pass for the pre-flight | not available |
| Prompt cache | shared across calls | each call is a separate process with its own fresh cache, so there is no cross call caching discount |
| Agent finder pieces in flight | 3 | 1 |
| Group review requests in flight | 8 | 2 |
| Claude Code version | not applicable | every model the run will call is checked against the installed version before any call (Fable 5.2 needs 2.1.290 or newer) |
| Session data | none kept | the call keeps no session file (`--no-session-persistence` for the finder); the finder's rooms and traces are in the run folder |

---

## 6k. Plan only, rerun and recheck of a saved run

> Added 2026-11-28. Source: `crates/cli/src/main.rs` (the flags and their help),
> `crates/cli/src/inspect_cmd.rs` (`run_inspect_pipeline_as`, `run_rerun_deterministic`),
> `crates/cli/src/inspect_cmd/plan_only.rs`, `crates/cli/src/inspect_cmd/recheck.rs`,
> `crates/server/src/run_store.rs` (`open_for_rerun`, `check_resume_as`),
> `crates/server/src/run_store/store_only.rs`, `engine_pin.rs`, `recheck.rs` and
> `crates/server/src/onboard/clone_advisory/redo.rs`. Issue #594 (a rerun that re-parses a stored
> rejected judge reply, and an optional capped re-ask) is open and will change the clone check
> parts of this section.

Three commands work on something other than a fresh run. They are the answer to three different
questions, and none of them is a resume (section 14): a resume finishes a run on the build that
started it and refuses any other build.

| Command | Question it answers | Model calls | Key read | Writes |
|---|---|---|---|---|
| `--plan-only` | What would a real run take on, and would it start? | none | no | nothing |
| `--rerun-deterministic <RUN>` | The deterministic stages were wrong on the build that made a saved run and are fixed on this one. Run them again. | none (a missing reply refuses the rerun) | no | the export, the ledger, the run's record |
| `--recheck-saved <RUN>` | A saved run is incomplete for a reason this build fixed. Finish it from its saved report. A complete run gains what this build's deterministic checks add, as a new sealed report version (#646). | none, unless `--reask-failed-judge` (incomplete runs only) or `--judge-rule-fits` | only when a call is made | the export, the run's record; for a complete run also the kept earlier report |

All three are `camerata inspect` flags (section 6i). A run started from the app (origin
`RunOrigin::Cockpit`) is refused by the rerun and the recheck with a sentence that names the cockpit;
both read the arguments the run was started with from `run.json`, and `--export` may be given again.
`latest` picks the newest run of the asking place. The three are exclusive: clap rejects
`--plan-only` with `--resume`, `--rerun-deterministic` or `--recheck-saved`, and `--recheck-saved` with
`--resume` or `--rerun-deterministic`.

### `--plan-only`

`plan_only::run_plan_only` runs the front half of a real run and stops before the first model call
and before anything is saved. The command line only resolves its flags into
`camerata_server::run_plan::PlanInputs` and prints two header lines; the computation is
`camerata_server::run_plan::plan`, which the app's `POST /api/onboard/plan` also calls (below), so the
command line and the app cannot plan differently (#564). It reads the working tree and the bundled rule library and nothing else:
no network, no credential store, no state folder written (no run, no ledger, no rooms), so no copy of
client code is made. It prints figures and repository-relative paths, never file text.

In order, it: validates the arguments (`validate_args`) and refuses a client run on a build with
uncommitted changes or no commit (`refuse_unfit_build_for_client`); builds the scope and refuses a
pattern that matches nothing; walks the repos exactly as a run does (`scan_repos`,
`curated_rule_selection`, `split_scannable_rules`); resolves the backend and mode; makes the refusals a
real run makes before its estimate, from the same functions (`refuse_unsupported_finder_settings`,
`refuse_unloadable_rules`, `RunControls::refuse_if_cap_unenforceable`, the Claude Code version check
for the `cli` backend); then prints three blocks.

1. **ADMISSION.** Per repo, the files, lines and bytes a real run would read, and the files left out
   by reason, counts only; a total; every start warning. The not-read groups come from
   `onboard::count::count_repo`, the walk `camerata count` uses, so they carry the reasons the
   report's Coverage gives (a type opened for declared versions only and a tracked name that is not
   UTF-8 text among them) and are printed in Coverage's order (excluded by agreement first).
2. **PIECES.** For the agent finder, one line per piece from `agent_finder::run::piece_figures`: the
   unit, files, lines, bytes, context files and bytes, checklist bytes, the size of the first request
   in tokens, the output reserve, the lower bound of the tokens once every file is read against the
   context guard (section 6e, "Limits of one piece"), and the turn limit. Built without a model.
3. **PRE-FLIGHT.** The text a real run prints (`preflight::build_agent_finder`, or `build` for the
   engine finder), every figure labelled "projected, API prices", and the spend limit check: the
   checkpoint plan (pieces, cost per piece, joints calls) is built by
   `preflight::checkpoint_plan_for_run`, the one function the real run also calls on the command line
   and in the app, and is handed
   to a meter under the same controls, and the meter's
   `projection_stops_piece` decides, exactly as it does before a real run's first piece. A batch run
   goes through `batch_refusal_reason`.

The figures end with the full-scan estimate `camerata count --estimate` prints for the same repos
(point figure, range, suggested spend limit, `camerata_server::preflight::full_scan`), on the same
counted lines.

**`POST /api/onboard/plan`** (behind the source gate) returns the same plan for the inspection on the
scan screen, fed from the active project the way the app's inspection job resolves it (the project's
models, finder, exclusion list and baseline; the request's rules, mode and limit), as
`{ ok, client_engagement, plan, start_refusal }` or `{ ok: false, error }`. It makes no model call and
reads no credential: the backend is resolved as if a key were saved. The scan screen's **Inspect code
against selected rules** opens its result as the **Pre-flight** panel (`cockpit/scan/preflight_panel.rs`);
**Start inspection** there sends the inspection and is off while the plan loads and when
`start_refusal` is set. Changing a run choice closes the panel, so the inspection sent is the one
shown.

Exit code: 0 when a real run would start; 1 with the reason when it would refuse (a spend limit under
the projection, a build with uncommitted changes on a client run, any validation or scope refusal, an
agent finder run with a current baseline and no `--full`, refused with the real run's own message).

`crates/cli/tests/inspect_plan_only_drift.rs` holds the plan to the real run: over two repositories
(one cut into several pieces, one with a file for each not-read reason a fixture can make) the plan's
admitted files, its not-read counts per reason and its pieces, in order, must equal the real run's
pieces and Coverage (#358).
The API key is not looked up, so a missing key is not reported (a real run refuses without one).

### `--rerun-deterministic`

**What it is for.** A saved run holds every model reply. If a deterministic stage (the tool previews and
their merges, the convention accounting, the ledger and integrity checks, the collapse, the export) was
wrong on the build that made the run, a resume cannot fix it, because the resume refuses another build.
The rerun plays the whole pipeline again on this build with a model layer that can only answer from the
run's store.

**How it runs.** `run_inspect_pipeline_as(args, ..., rerun = true)`, the same function a real run and a
resume use, with these differences, all keyed on the flag:

- The spend limit is cleared (`controls.max_cost_usd = None`) and the stored spend is counted as zero:
  nothing is spent.
- The backend resolves as the run's own did without asking for a key (`resolve_backend(args.backend,
  has_api_key || rerun)`). No credential is read.
- The model seam is `StoreOnlyLlm` (`run_store/store_only.rs`) in place of a client, wrapped by the same
  journal a resume uses. A reply the journal holds is returned. Anything else is a miss: it is recorded
  once in `StoreOnlyMisses` and the call fails. `StoreOnlyLlm` also answers the batch interface, so a
  stage that batched on the first run takes the same path.
- The agent finder never goes through that seam (it builds its own agent), so it has a twin,
  `StoreOnlyAgent`, which `find_repo_for_run_with` puts in place of any agent, a scripted one included.
  The finder's stage checkpoint `finder_<repo>` is the one checkpoint a rerun reads, because the
  finder's pieces are stored there and not in the journal (`checkpoint::with_rerun_scope`,
  `stage_checkpoint`). Every other stage reads no checkpoint and writes none: it plays the run again
  from the journal in the order the stages asked for replies.
- After the last model stage, `refuse_rerun_with_misses` reads the list. If any reply was missing, the
  whole rerun is refused with one message that lists every one, nothing was sent, no export is written
  and the message says to resume the run on the build that started it first.

**What it refuses before it starts** (`open_for_rerun`, `check_resume_as(.., rerun = true)`), in order:
a client run on a build with no commit or with uncommitted changes (`client_start_refusal`); a run that
is already complete (exit 0, nothing done); `check_pin_for_rerun`, which is the engine pin check
without the commit rule (section 14): no pin, a saved build with no commit, this build without one,
a different prompt schema number (the stored replies would answer other questions), or a different rule
library digest (the finder and the group reviewer read it, so their prompts would differ); a repo whose
commit or tree differs from the run's; a different Excluded by agreement list; different models or
mode; different rules; a different `AiScanKey`; a run being worked on right now. Until a run carries
its own rule snapshot (#560) the live rule library digest must equal the pinned one.

**What it records.** `RerunRecord` (`run_store/engine_pin.rs`): the build that made the model work
(`model_build`), the build that ran the deterministic stages (`deterministic_build`) and the time. It is
added to `RunRecord.reruns` when the rerun reaches its end (`commit_rerun`), to the ledger
(`record_rerun`) and to the report. The run's pin is never rewritten. The client sees one sentence
(`RerunRecord::report_sentence`): the findings, fix text and reviews come from build X and the final
consistency checks were run again on build Y with no new model calls. It is appended to the method note
under "How this was done and its limits" in the PDF (`deterministic_note`) and to the row of the same
name on the workbook's Start here sheet. The sentence uses commit prefixes only.

### `--recheck-saved`

**What it is for.** A saved run ended incomplete (a failed part, or an integrity failure) and this build
fixed the cause. The recheck finishes the run from its saved report without running the pipeline again.
It reads `report.json` and the ledger file the run saved, redoes what the new build changed, runs the
final checks, seals, and then exports through the same release gate a normal run uses. If the gate
refuses, the command stops with the refusal (exit 3) and writes no export; the rechecked report and ledger are then saved on the run, so the work is not lost, and the run is finished as a normal run is whose gate blocks. Any other refusal changes nothing. When the gate passes, the export is written to a temporary file beside the target and renamed, and only then do the rechecked report and ledger replace the saved ones. It does not run a tool
preview, the dependency audit, the finder, the fix stage or the group review.

**What it redoes** (`run_store::recheck::recheck_saved_run`):

1. **The clone check parts that failed on an unreadable judge reply.** A failed part is one clone
   rule on one repo (`FAILED_PASS_NAME`, class `Content`). For each, `redo::plan_rule` finds the repo's
   clone candidates again with the deterministic detector and rebuilds each batch request with
   `batch_request`, the function the scan built it with, so the request digest names the reply the run
   stored. `redo::read_stored` reads that stored reply (and its stored repair reply) with the current
   reader: zero calls. `redo::settle` joins the verdicts the way the scan does. The fresh rows then go
   through the scan's own deterministic steps (`post_judge_steps`): the stack exceptions, the collapse
   (section 6l), the grouping (the rule group ids continue after the saved tree's), the first inspection
   record, the corpus severity bounds and the evidence check. The part's ledger entry is settled
   (`settle_clone_rule`), a stage `clone-advisory-recheck` is recorded, and its failed pass is removed.
   The `not_assessed` rows the part had are replaced.
2. **The secret search over build output, vendored code and lockfiles (#619).** When the saved
   ledger's `skipped_totals.secret_only.ran` is false (a build without the search), `plan_secret_search`
   checks the repo trees against the run's recorded commits (`check_repo_trees`), reads each repo with
   the run's own exclusion list, and runs `secret_only::search` (section 6l's secret-shaped rules, zero
   calls, one budget of `MAX_SECRET_ONLY_TOTAL_BYTES` across repos). It is skipped, with a plain line
   and no claim in the report, when the run's floor did not run on every repo or a tree moved. A row at
   the rule, path and line of a saved row (findings or set-aside rows) is not added. The plan is made in
   `prepare`, so `--dry-run` prints, per class, the most rows the real run would add (counted before `post_judge_steps`; the real run counts the rows that step returned, by class, for `SecretSearchRedone::new_rows` and its lines, follow-up #647 covers a dry run that applies the steps). The saved run's floor must have run the secret-shaped rules (`SECRET_SHAPED_RULES`, the rules the recheck adds rows for) on every repo; another floor rule that a future build adds does not make an earlier saved run ineligible. A search failure is a failed pass (`secret_only::failed_pass`) that `coverage_gaps` lists although it records no file count; the recheck keeps it as saved. The new rows go
   through `post_judge_steps`, the rule ledger's emitted counts follow (`ScanLedger::add_rule_rows`), a
   stage `secret-search-recheck` records the rows added (`push_added("secret_only_findings", n)`) so the
   stage row accounting has nothing unaccounted, `record_secret_only_recheck` joins the per-class file
   counts to `skipped_totals.secret_only`, and `RecheckDetail::secret_search` carries the classes, files
   and rows into "How this was done" (`SecretSearchRedone::sentence`). A complete run is searched
   too (#646, below).
3. **Rule fit (#616, section 6p).** The engine's own match and the decisions the run already records
   are applied with zero calls; with `--judge-rule-fits` the rule fit judge is asked about the ids that
   have no recorded decision. A fitted row moves under its library rule when the tree is rebuilt at the
   seal, and the Fixes are worked out again from the rows, as for #612.
4. **The final checks.** `settle_tool_causes`, then `run_integrity_checks`, then the seal. Only the
   convention accounting is run again (section 6b): its stored failure is replaced with this build's
   result of the same check, so a defect the new build fixed no longer fails the run and one it still
   has still does. The ledger stage equations are not run again: they read stage entries the first
   build saved, so their stored result stands, and a stage the first build never checked is not a check
   the recheck adds.

**Original reader.** The first build applied judge replies by its own reader. For a saved build whose
commit starts with `a7e1e1d5` (`LEGACY_PARSER_BUILDS`) the original reader is a copy of that build's
parser (`legacy_parse_verdicts`) and its store statuses are not trusted (#589: its finish set every
judge reply to rejected). Every other build is read as `OriginalReader::Current`. The reader decides
which stored verdicts were already in the saved rows, so a batch whose verdicts are already in the saved
report is settled (`tie_to_saved_rows`) and never made again. Only replies made before the saved report
was sealed count as the original's (`sealed_at`, `final_attempt`; #594).

**`--reask-failed-judge[=COUNT]`.** Without it the recheck makes no model call at all. A batch whose
stored reply cannot be read refuses the recheck, naming it. With it, each such batch is asked once, on
the clone judge model recorded in the run's pin (never a default and never the project's current
setting), at most COUNT parts (5 when no count is given; the count needs an equals sign). The batches
are listed with their count before any call. A spend limit the calls could pass refuses first
(`check_spend` prices each request at its ceiling), a request that cannot be priced refuses, and so does
a batch whose stored reply the journal would hand back as its own (asking would return it again). The
calls go through the run's journal, are recorded in the run, the ledger and the report. The model is a
`LazyLlm`: the credential store is not touched until the first call, so a recheck that settles
everything from stored replies reads no key (#604). The first call prints a line saying a key is needed
and why.

**What it refuses** (`prepare`, the one function the real run and the dry run share), in order: a run
started from the app; a client run on a build with no commit or with
uncommitted changes; `check_pin_for_rerun`; a missing or unreadable saved report or ledger, or a report
that does not match its ledger (the embedded ledger must equal the file but for the fields the first
build added after saving it, `SEALED_LATER`; a report that lost the ledger, the set-aside rows or the
convention records the ledger says the run had); for a complete run, finder-named ids with no rule fit
decision without `--judge-rule-fits`, or with it and no model to ask; for a run that is not complete, a
report with nothing unfinished; for a client run,
unfinished reasons the recheck cannot change (it refuses at once and lists them, because the export
would be refused anyway); a run that recorded no clone judge model; a repo whose tree is not the one the
run read; a failed part that names no known clone rule or a repo not given; a clone search that finds no
candidates now; a batch the scan never sent or batched differently (no stored call under its rebuilt
request); saved rows that cannot be tied to the rebuilt batches; a fresh row at the rule, path and line
of a saved row (a place shown twice); and, when no re-ask is allowed, a part its stored reply does not
settle (for a complete run, any part its stored reply does not settle, whatever the flag). On a refusal before the gate the run's `run.json` is put back as it was found (`restore_run_json_on_drop`).

**`--dry-run`.** `plan_saved_run` runs `prepare` and stops where the real recheck would make a call or
write a file. It opens no run, reads no credential and writes nothing. It prints the refusal the real run
would make, or per failed clone check part: the clone rows, the distinct candidates, the rows of the same
rule from other tools ignored, the batches rebuilt, how many already hold saved verdicts and how many
failed (with their candidate counts), the places fresh rows would take and how many sit at a saved row's
path and line, and whether the recheck would read again, ask again, or refuse. Counts and repo names
only.

**What the client sees.** The same `RerunRecord` as a rerun, with a `RecheckDetail`
(`RecheckDetail::sentence`): both builds, that the final checks and the export were run again, and for
each redone part the number of candidate pairs and whether the saved answer was read again or the model
was asked once more. When a part was redone, the sentence adds that any duplicated code it confirmed
carries the rule's standard fix and is not part of Patterns across services. The first line of the
sentence is the rerun's, so both appear in the same two places.

**A complete run (#646).** A run whose status is complete (its export was written, so a client package
may have been released) is rechecked for the deterministic checks only, so it picks up what a newer
build's checks add, such as the #619 secret search, dependency scope (#692) and dependency upgrades
(#610), with no model call. `prepare` treats it as complete when `RunRecord::settled_complete` says so,
which includes a run left running by a killed recheck of it (below). The rules:

- **Zero calls, refused up front.** A plain recheck of a complete run asks no model. It is refused in
  `prepare`, before anything runs, when a stage would need a call: finder-named ids with no rule fit
  decision (a complete run with ids not judged is not complete), or a clone check part its stored reply
  does not settle (even with `--reask-failed-judge`). With `--judge-rule-fits` the #616 path is kept:
  the estimate (`judge::plan_line`, ids and calls) is said through `announce` before any call, the
  calls are counted on `RecheckDetail::rule_fit_calls`, and `RunStore::keep_note` notes them on the
  run the moment they are made. That note stays on every way out: a later refusal puts the rest of
  `run.json` back as it was found, with the note added to it.
- **A new sealed version.** A seal is the SHA-256 of the `report.json` bytes (`run_store::report_seal`).
  `prepare` reads the saved report's seal and the date that version was sealed
  (`report_export::version_dates`: a recheck's `ReportVersion::dated`, else the inspection date), and
  the recheck records them on its `RerunRecord::version` (`ReportVersion`: the new version's `number`,
  2 for the first, `replaces_seal`, `replaces_dated` and `dated`, the moment this version is sealed)
  with both builds, in the run record (`reruns`), the ledger and the report. Before `report.json` is
  replaced, `run_store::keep_report_version` keeps the released report beside it as
  `report-<seal>.json` (`Rechecked::keep_released`; refused if the bytes changed since the recheck
  read them; a copy already kept is never overwritten). Older runs load: every new field has a serde
  default.
- **A released package is remembered past a held recheck.** `RunStore::open` records the seal of a
  complete run's report on the run (`RunRecord::released_seal`) in the write that opens it, and
  `commit_recheck` records it again for the report whose export it wrote. Unlike the status it
  outlives a recheck that ends held, so `RunRecord::has_released_package` (complete, or a released
  seal recorded) decides the version and the export rules, never `settled_complete` alone. While the
  saved report is the released one, a changed report is a new version replacing it. Once a recheck
  that ended held or refused replaced it, the saved report is a version not yet released: every later
  recheck carries its `number`, `replaces_seal` and `replaces_dated` forward (the report the client
  holds has not changed), keeps nothing new and stops early only for a complete run. A saved report
  that is neither the released one nor a version made from it is refused.
- **No change, no version.** `recheck_saved_run` compares the report before and after with the rerun
  record left out (`without_rerun`); when they are equal `Rechecked::unchanged` is set, and the command
  writes nothing and exits as already complete ("no new report version was written").
- **The released package stays frozen (#417).** On every recheck of a run that released a package,
  held since included, `--export` must name a file that does not exist yet, and never the saved
  package path; that is checked before anything is read. The new export is written through the release
  gate and linked into place (`hard_link`, which fails on a taken name), never renamed over a file, and
  `commit_recheck` names its path in the run's note. A gate refusal that is only missing decisions
  saves the new version and holds the run, as for any recheck: the record is written held
  (`RunStore::hold_complete_before_replacing`, mirroring `demote_held_to_export_refused`) in its own
  write before `report.json` is replaced, so a kill or a failed final write after the replacement
  leaves the run held with a version not yet released, never complete. Any other gate refusal changes
  nothing, so the run stays complete with its released version.
- **A released run is never resumed or rerun.** `check_resume_as` refuses any run whose
  `released_seal` is set, whatever state it is in, and names `--recheck-saved` with a new `--export`
  name. This covers `--resume`, `--rerun-deterministic` and the app's "Run what remains", so no export
  of an old report can write over the released package.
- **An app export records the release.** The package route calls `run_store::record_release_from_app`
  after the gate passes (client projects), which sets `released_seal` to the saved report's seal, as
  `commit_recheck` does for the command's own export. A later recheck of a held version then makes
  the next number. It records on the run named by the exported report (`report.run_id`), not the
  newest inspection entry. The PDF-only route records no release: the released package is the zip.
- **The sign-off date.** The sign-off block prints `cover.version_dated`, the same field as the cover's
  "dated" line and the manifest's `report_version_dated`, on every version. The reviewer's sign-off is
  not recorded separately with a date of its own, so there is no other date to print.
- **An orphan export after a kill.** A kill after the `hard_link` and before `report.json` is saved
  leaves a complete package at the `--export` path that passed the release gate, while the run does not
  record it: the run still reads complete with the released report, no `report-<seal>.json` was
  needed yet (or one is kept with the same bytes as `report.json`), and the note naming the export is
  missing. The next recheck refuses that file name because it exists; give a new one, and that recheck
  seals the version again with a new date. Treat the orphan as never released: the run record names
  every package it released.
- **Decisions carry over by site key.** The new rows are the only rows that need a decision, so the held
  count names only them. In the app, a re-import of the run whose inspection was already exported adds
  a new inspection beside the packaged one (section on run import).
- **What each reader sees (#720, #721).** Every report states its version and two dates, from one
  source (`report_export::version_dates`): the cover's rows "Report version: N, dated <date this
  version was sealed>" (`CoverJson::report_version`, `version_dated`) and "Inspection date: <scan
  date>" (`generated_at`); version 1 is dated its inspection date. The manifest carries them as
  `inspection.report_version`, `inspection.report_version_dated` and `inspection.inspection_date`
  (`ManifestProvenance::version`, filled from the cover), and an internal README states "Report
  version: N, dated <date>" and "Inspection date: <date>" (`readme_version_line`). The release gate
  holds the cover's data to the manifest, and the manifest's `generated_at` to its inspection date
  (`version_date_problems`, the provenance check); an internal README is held to the manifest by
  `verify_readme_provenance`. A new version's cover adds "Replaces the report dated <date>."
  (`replaces_cover_note`), the date the replaced version was sealed, so it never matches the new
  version's own date. "How this was done" keeps the #588 sentence naming both builds this report was
  made with. What stays internal is the replaced version's seal: `inspection.replaces_report_seal` and
  ", replacing the version sealed <seal>" on the README version line
  (`ManifestProvenance::replaces_report_seal`, set in `build_product_package` only when
  `options.internal`).
- **A kill midway leaves the run complete.** `RunStore::open` records `ReopenedFrom::Complete` when it
  opens a complete run, so a run left running with no live process reads as complete
  (`RunRecord::state`, `settled_complete`): a resume is refused as complete, the import takes it, and
  a recheck is accepted again.

---

## 6l. From rows to Fixes: collapse, grouping, Fix merge, place merge and the site key

> Added 2026-11-28. Source: `crates/server/src/review_tree/` (`collapse.rs`, `grouping.rs`,
> `fixes.rs`, `places.rs`, `mapping.rs`, `build.rs`), `crates/api-types/src/site_key.rs`,
> `crates/server/src/onboard.rs` (`attach_tree`, `assign_site_keys`) and
> `crates/server/src/onboard/patterns_matrix.rs`. The terms follow the key to the grouping words,
> published as [GROUPING_KEY.md](GROUPING_KEY.md) (#614: one word for each concept). #612 (a Fix
> sits in one repo) and #611 (a decision on a Fix) have landed; sections 6n and 6c describe them.

### The words

| Word the client reads | Code word | What it is | Holds |
|---|---|---|---|
| source row | finding, site, row (`Finding`) | one rule broken at one place in one file; nothing ever deletes one | |
| Collapsed source | `FlaggedBy` in `Finding::flagged_by` | a row folded into another because both were one finding from two sources | |
| Place | place, `place:<id>` (`PlaceNode`) | one repo, file and line, or one whole file (line 0) | rows; one heads the place (the carrier), the rest are carried and shown as Also matches |
| Problem | the carrier row of a place | what the client reads at a place | |
| Rule group | sub-group, `sub:<rule>/<n>` (`TreeNode` of level `Subgroup`) | the rows of one rule that share one cause | rows; sits under exactly one rule |
| Fix | `fix:<id>` (`FixNode`) | one change that clears a whole set of problems | one or more rule groups, possibly of different rules |
| Rule | rule node, `rule:<id>` | one thing the inspection looked for | its rule groups |
| Area | category, `cat:<id>` | the part of the system a rule belongs to | rules |
| Pattern | a cell of `PatternsAcrossServices` | how one repo follows one rule | |

Two cuts of the same rows. By cause: row, rule group, rule, area, with the Fix joining rule groups. By
location: row, place. A row is in exactly one rule group, one Fix and one place. A decision a reviewer
makes on a Place, a rule group, a Fix, a rule or an area is written as one record for the node and one
copy on each row it covers (section 6c, check 12); it is always stored on a row, under its site key.

### The order, and what each step may change

| Step | Function | Ledger stage | Adds or removes rows? | Writes |
|---|---|---|---|---|
| 1 per repo | `collapse_identical` | `collapse-identical` | folds rows into survivors (counted) | `flagged_by` on the survivor |
| 2 per repo | `group_semantic` | `group` | never | `group_path`, `group_role`, `possible_duplicate_of`, the rule group nodes |
| 3 per scan | the severity bounds, the fix text, the evidence check (section 6d) | | no | |
| 4 per scan | the group reviewer (section 6g), over rule nodes | `group-review` | never; re-sorts rows into rule groups | `group_path[2]`, labels, causes |
| 5 on every tree build | `build_tree`, which ends in `merge_fixes` and then `merge_places` (`attach_tree` calls it and records the two ledger blocks) | `fix-merge`, `place-merge` | never | Fix nodes, Place nodes |
| 6 at the seal | `assign_site_keys` | | no | `site_key` |

`build_tree` is called wherever the rows change shape: `attach_tree` (end of the per-repo work, the
settling of tool causes in section 6h, the seal through `assign_site_keys`, a decision overlay) and the
group reviewer's own rebuild after its replies are applied. Each call ends by working the Fixes and then
the places out again from the rows and the tree as they stand, never from a decision, so a Fix id and a
place id are the same before, during and after the review.

### Step 1: collapse (`review_tree/collapse.rs`)

`collapse_identical` folds rows that are the same finding seen twice, for example a tool and the
model at one line. Two rows collapse only when all of these hold:

1. They are in the same repo and file.
2. They are in the same rule family (`mapping::family_of`): the same native rule id; or an external
   tool id that the tool map assigns to that native rule; or the floor row and the model's row for one
   native rule. An `AI-` id is never in a native family, so only an identical `AI-` id shares one.
3. They are at the same place (`same_place`): the same resolved line; or lines within
   `SEMANTIC_MERGE_WINDOW` (5) of each other where the snippets share a captured object or one snippet
   contains the other. Two rows that quote no code are never the same place.
4. Their kinds may merge (`kinds_merge_compatible`): a row held for review is never folded into an
   asserted one and an informational row is never folded into a defect. Two secret rows must be the
   same credential (`same_credential`), because a collapse lets one decision dispose of both.
5. Both are eligible: a real line (not 0), `located` (the quoted code is in the file,
   `mark_located`) and not informational.

Rows are bucketed by repo, file and family first; inside a bucket a row is compared with at most
`MAX_FOLLOWERS` (64) later rows inside the line window, so a hostile pile of rows stays linear. A miss
of that cap can only leave two rows apart, never fuse two that should not be. Matching rows are joined
by a union-find whose root is always the lowest index, so the result does not depend on the order of
the comparisons.

The survivor of a component is the row with the highest `survivor_rank`: kind actionability, asserted
rank, a real secret over a placeholder, class, tier (deterministic floor, then the model, then an
outside tool), severity, confidence, then the earliest row. The survivor takes the highest severity of
the component (recorded as a severity adjustment), a fix from a folded source when it has none, and the
evidence-unverified and stage 1 marks of its sources (a collapse never launders a held row). Every
folded source stays on the survivor in `flagged_by` with its own rule, tool, path, line and site key,
so a decision on the survivor covers the source by key. The source row leaves the row list: the stage's
accounting is `rows_in == rows_out + collapsed`, a merge entry for each folded row in the ledger.

### Step 2: the grouping pass (`review_tree/grouping.rs`)

`group_semantic` places every row in the tree and links rows that may be one problem. It returns
every row it was given, in order; it never removes or hides a row and never changes a severity. It
does this per repo (rows of different repos are never compared), with these tests
(`same_cause_signal`, `CauseSignal`), strongest first:

| Signal | Cause text written on the rule group |
|---|---|
| `SameProblem`: rows of one finder problem (same piece and problem number, section 6e) of one rule | one thing found at several places |
| `SharedObject`: the same captured object | the same captured object |
| `SameRule`: the same rule twice in one file, nearby or at one severity | the same rule repeated in one file |
| `SameConstruct`: the same function or block, a security row and a related class | the same function or block |
| `AdjacentSameCategory`: adjacent lines of one file in one category | adjacent lines of one file in the same category |
| `DescriptionOverlap`: near-identical words in one file | the same defect described in the same words |

Pairs are found inside one file; a file with at most `FULL_PAIR_CAP` (96) rows is compared pair by
pair, a larger one inside a line window of `WINDOW_FOLLOWERS` (24) rows and along the chain of each
rule. Rows of one finder problem are joined across files. Rows of different files that name one
captured value are compared through an inverted index (`VALUE_PAIR_CAP` 32 pair by pair, more along
the chain).

The rows connected by those pairs form components. Inside one rule node, a component of two or more
rows becomes a rule group (`sub:<rule>/<n>`, ordinals handed out by `SubgroupAllocator`, so ids are
unique across the repos of a scan); its cause is the strongest signal that held it together, its
first row is the row with the best `primary_rank` and a member whose captured object conflicts with
the first row's is marked an outlier by the engine. A row with no partner goes to the rule's residual
rule group `sub:<rule>/0`. Each row gets `group_path = [category, rule, rule group]` and
`group_role` (`Primary` for the first row, else `Member`; "Primary" in the client package is only a
Row role on All source rows). A rule group never crosses a rule family, which is why one
committed secret can sit in several rule groups of several rules.

Pairs that look alike but are not one problem are linked, not grouped: `possible_duplicate_of` goes on
the lower ranked row of the pair (at most one link per row, to the highest ranked row it may
duplicate). The link is written for rows of different rule families on one line (`same_line`; a line
with `SAME_LINE_PAIR_CAP` (64) rows or more is linked to its best row only) and for pairs the
same-cause test accepted that are not one family. That link and the rule groups are the **hints** the
group reviewer is offered (section 6g).

### Step 5a: Fix merge (`review_tree/fixes.rs`)

A Fix is a set of rule groups whose places are one change. It is a ledger entry, not a decision record,
and nothing in it removes, hides or changes a row.

- **The place set.** A rule group's places are the (repo, path, line) of its rows that say something is
  wrong: a defect, a departure or a row with no kind. An observation (a convention, a rule that could
  not be completed) adds none.
- **The merge rule.** Two rule groups merge when their place sets are equal, or when one is contained
  in the other. Rule groups with exactly the same place set are one class from the start. A class folds
  into the smallest class that contains it, and a chain folds into its largest set. Partial overlap
  never merges, so a 50 place rule group that shares one place with another cannot swallow it, and
  nothing chains through a shared place. A class with two containing sets that do not contain each
  other stays its own Fix (the merge fails toward duplicates); the exception is the whole-file
  container below.
- **Whole files.** A place on line 0 of a file contains every line place of that file, but only when
  the rule group of the whole file is at least as severe as the worst row of the rule group of lines
  (`Candidate::covers`). A critical committed `.env.production` absorbs line 6 of it; a low license
  header never absorbs a critical secret. When two containers do not contain each other and exactly
  one of them holds a place of the class through its whole file, the class folds into that one
  (R-4a).
- **Never merged.** A dependency rule group (one that holds a `DEP-AUDIT-1` row) and a rule group with
  no problem places never merge; each is its own Fix. A dependency rule group is one upgrade (section 6m).
- **The Fix id.** `fix_id_of`: the first six bytes (twelve hex digits) of the SHA-256 of the sorted
  member rule group ids joined by newlines. The same members give the same id on every run. The first
  member is the anchor. A Fix lists its places, its rules and the Fixes it only partly overlaps
  (`shares`).
- **The ledger.** `FixMergeBlock` (`fix-merge`): `sub_groups_in + split_extra == fixes_out + folded.len()` (`split_extra` counts
  the per-repository Fixes beyond the first from one former Fix, section 6n), every folded rule group
  named with the Fix it went into; the rule groups of a split Fix are folded once, over the union of
  its parts.

A consequence for the group reviewer: when it re-sorts rows into new rule groups the tree is rebuilt
and the Fixes are merged again over the new rule groups, so a Fix id changes when its members change. A
rule group is the unit the architect reviews; a Fix is made of rule groups.

### Step 5b: place merge (`review_tree/places.rs`)

Rows of different rule families never share a rule group, so one committed secret that six rules flag at
one line is six rows under six rule nodes. `merge_places` makes the place the key of the review row.

- A place is the exact (repo, path, line) of a problem row (a defect, a departure or a row with no
  kind). Line 0 is a place of its own. A convention, a not-assessed row, a row the engine threw out and
  a suppressed row neither carry nor are carried. Nothing merges across lines.
- The row at the place with the highest `primary_rank` is its carrier. The others are carried and
  listed on it as Also matches. Only places with two or more rows are stored (`PlaceNode`: id, repo,
  path, line, carrier, members with the carrier first, rules, the Fixes of its members).
- The place id is the first six bytes (twelve hex digits) of the SHA-256 of `repo`, `path` and `line`
  joined by newlines: the same for the same place whichever row carries it.
- The ledger block `PlaceMergeBlock` (`place-merge`): rows in equal the places out plus the rows
  carried. No row is removed, hidden or re-rated, and no `merged_into` decision is written: the
  reviewer's place decision is `place:<id>`.

### One grouping, one class, open and to do (#285)

Each of these is computed in one place on the producer side; the release gate keeps its own copy
on purpose, because a check that calls the code it checks proves nothing.

- **The grouping.** `review_tree/places.rs::group_by_place` is the one function that groups rows
  into places, by `place_key` (repo, path and line; for a whole-file row its rule as well and, for a
  dependency advisory, its package), in the order places first appear, each with its rows in the
  order they arrive. `places_of` (the counts, the PDF's grid, All problems and the place classes of
  every Fix), `merge_places_where` (the stored places and the export's carriers: the groups of two
  or more rows, in key order), `PlaceMergeBlock::of` (the places out of the ledger block) and the
  "three things" box (the class of each place of the matrix) all go through it. The gate's recount
  (`release_gate/counts_check.rs`) keys and tallies the package's JSON rows itself.
- **The class.** `FixClass` is the one class of a place and of a Fix: `Order(First | Next | Later)`,
  `NeedsDecision`, `InformationOnly`, `AcceptedRisk`. A place takes it from its rows by the fail
  closed precedence of `class_of_place` (a held row first, then the earliest order, then
  information only, then accepted risk; an unknown bucket or no row needs a decision). A Fix takes
  it from its places by `class_of_fix` (the earliest order among its places for action, else needs
  a decision, information only, accepted risk, in that order). A place's class is the class of a
  Fix of that one place. The PDF data's pattern carries the class typed as `fix_order` and writes it
  as the Fix plan's word (empty for accepted risk); no producer compares a class word, and
  `order_rule_tests.rs` scans the source for one.
- **Open and to do.** A row is open while no closing ruling (False positive or Ignored) stands on
  it; open decides which row heads a place (`PlaceNode::head`). A row is to do while its change is
  still to make: a problem that no reviewer's acceptance, baseline record or waiver covers
  (`xlsx_export/sheets.rs::row_is_to_do`, which the Fix facts also read); to do decides what the Fix
  plan, the tickets and the Fix counts list. The places of a Fix that are still to do are its
  `to_do` sites and `to_do_places` (the PDF data's `to_do_places`). The Fix plan's decision word
  Open (a rule with a place nobody has decided) is a client word and is unchanged.
- **Drift.** `report_export/count_surfaces_drift_tests.rs` exports the sample inspection, the
  full-size rehearsal's saved report and the two model stages saved runs, takes every number, every
  text holding a digit and every Fix order or class word from the PDF data, `json/inspection.json`
  and the workbook, and holds them to `tests/fixtures/count_surfaces/before.json`, written on the
  commit before #285.

### Rulings at a place (#333)

A closing ruling (False positive or Ignored) closes only the rule it names. The record says what it is
about in `Decision::ruling_scope` (`RulingScope::ThisRule` or `WholePlace`, `api-types/src/decisions.rs`).
The store writes `this_rule` when a closing request names none and no scope for any other state
(`decisions.rs::stored_scope`). A record with no scope is a legacy record and is read as before.

**The head of a place, one meaning everywhere** (round 3). The row that heads a place is the stored
carrier while it is open, else the first member, in the place's own order (best first), with no
closing ruling: the ONE promoted row (`review_tree/places.rs::PlaceNode::head`). A ruling is judged
against the head as it stands when the ruling is made, and the package records that same row:

- the decision route asks `PlaceNode::head` over the live records when it checks a place ruling;
- the review view asks it over the decisions as they stand (`review_view.rs::head_of`), so the app
  shows and offers what the route will accept;
- the package's `carrier` on a closing place record is `PlaceNode::head_when(history, at)`: the head
  under the records written before the ruling, each as it stood then (a record revoked later was
  still live; revocation times are kept to the second, so a record revoked in the same second as the
  ruling is read as still live then, which an undo right after a ruling needs);
- the gate reads that `carrier`.

So High A ruled out by name, then the whole place ruled on from the promoted Medium B, is accepted by
the route and released by the gate, with `carrier` naming B on the second record (A on the first).
`decisions/place_head_tests.rs` goes from the route through the real export to the real gate.

- **Server** (`decisions/routes.rs`): `whole_place` on anything but a place node is refused (`409
  whole_place_needs_a_place`). A closing place decision leaves out, besides the held rows, every
  member whose live record already closes it (a rule ruled out by name keeps its ruling). Over what
  the decision WRITES (not left out, not kept as decided alone), `place_ruling_refusal` refuses a
  ruling that is not `whole_place` and writes more than one rule (`409 whole_place_required`), and a
  `whole_place` ruling when the place's head or any written row is rated High or Critical (`409
  whole_place_high_severity`, owner ruling 2026-11-30; the message names each such rule with its
  severity as in `SEC-1 (High)` and says to decide each rule on its own). The one predicate is
  `camerata_api_types::decisions::whole_place_blocked`, and `whole_place_blockers` reads the severity
  from the reviewed report (edits applied), the severity the app shows and the gate reads.
- **Apply to kept**: a closing place ruling is never applied to a row decided on its own (it would
  close that rule under another rule's ruling, or a High rule under a whole-place ruling).
  `kept_own_applicable` offers none, and `POST .../apply-to-kept` on one is refused (`409
  closing_place_ruling`) before anything is written.
- **Review view** (`review_view.rs::head_of`, `carried_now`): once promoted, the head carries only the
  open members and a closed one is carried by nothing. While the stored carrier heads the place it
  carries every other member, a rule ruled out alone included ("+N also match" counts it). The queue
  row, the carrier's `carries` and the carried rows' `carried_by` all read it, so the queue, the
  tree's sites and the site detail agree. `review_view/promoted_tests.rs` pins the queue's answer in
  `tests/fixtures/promoted_place_queue.json` (rewrite with `UPDATE_PROMOTED_QUEUE=1`), the file the
  app's queue test (`cockpit/queue/ruling_tests.rs`) drives.
- **Exports** (`report_export/row_facts.rs`, `xlsx_export/sheets.rs::place_rows`): a row under a
  closing ruling (False positive or Ignored) neither carries nor is carried, so the next open row
  heads the place in `carried_by` and stands for it on All problems, the row the app promotes.
  `report_export/unfold.rs` (read by the overlay): a `this_rule` host promotes ONE row for the rules
  it cited at its own place: the next rule by `primary_rank`, with the host's headline, detail,
  snippet and severity, the remaining rules as Also matches, held (`needs_review`). Ruling the
  promoted row out by name promotes the next (the unfold loops over the rows it added). A
  `whole_place` host promotes nothing at its place, unless the host is rated High or Critical: then
  the record is read as `this_rule`. Places at other lines (`also_locations`) and folded sources at
  other lines unfold in every mode; in the two scoped modes they take the host's headline when they
  recorded none. A legacy record unfolds one row per rule as before.
- **Package** (`report_export/decisions_file.rs`): each closing record prints `ruling_scope`, and a
  closing place record prints `carrier`, the site id of the row that headed the place when the ruling
  was made (above). The workbook's Reviewer decisions sheet does not print them yet.
- **Gate** (`release_gate/held/ruling_scope.rs`, run with the merge check): a live `this_rule` place
  record that covers more than one row, and a `whole_place` place record that covers a High or
  Critical row or names such a `carrier`, are problems. Severities are read from
  `json/inspection.json` and `json/false-positives.json`.
- **App** (`ui-core/src/tree/place.rs`): `place_ruling` makes the plan and the question of a closing
  decision on a place (`RulingChoice`, shared by the queue and the tree prompts and drawn by
  `cockpit/queue.rs::RulingQuestionView`). A ruling about one rule leaves every carried rule out; a
  whole-place ruling leaves out the High and Critical ones whatever the ticks, and is not offered when
  the head is High or Critical (`may_rule_whole_place`, over `whole_place_blocked`). "Only this rule
  here" on a head a place decision leaves out (one that is held, needs a decision of its own or was
  decided on the row itself) is written on that row by name (`BatchPlan::by_name`: a site decision, the ruling its
  hold needs), not as a place record that would write nothing.

### Site key (`crates/api-types/src/site_key.rs`)

A row's id is its site key, built by `site_key(repo, path, rule_id, snippet, ordinal)`:
`repo NUL path NUL fingerprint(rule id, whitespace-collapsed snippet) NUL ordinal`. It has no line
number on purpose: an edit above the site moves the line and would orphan a decision. It survives a
new inspection after the code moves, and reformatting the snippet does not change it. The ordinal is 0
unless the same (repo, path, fingerprint) occurs more than once in one run (a repeated line, or
dependency advisories on one `package@version`); the rows are then numbered by line, then advisory id,
then arrival order, so the same rows get the same ordinals whatever order they are given in
(`assign_ordinals`). `ScanReport::assign_site_keys` sets the keys wherever a report becomes final (at
the seal). The workbook prints this id in its Row id column (#614; it was named Place id, but it names
a row, not a place). Two rules broken on one line therefore have two different keys and one place.

### Patterns across services

It groups nothing. `patterns_matrix::build` reads the ledger's per rule, per repo cell states
(`ScanLedger::cell_state`, refined with the rows by `cell_with`) and keeps a row only when the rule is
Violated in at least one repo and Clean in at least one other (so a project of one repo has none). The
dependency audit rule is left out. A cell that is not applicable or not reviewed stays what it is and is
never read as clean; a cell is clean only when its service has no open problem for the rule or its
family, and the one move toward clean is a reviewer ruling out every problem of the cell. It is an
observation: no severity, in no count, never "consolidate" advice. The group reviewer does not write
it, and the matrix is rebuilt from the ledger and the rows at the seal and wherever a report is stored
(`refresh_patterns_across_services`). An optional model pass may name themes, kept only while every rule
and service they cite is in the matrix.

### Worked example

Two repos, `shop-api` and `shop-web`. In `shop-api` the finder reports finder problem 1 (a query
built by joining text; main place `orders.js:40`, further places `orders.js:88` and `refunds.js:12`)
and finder problem 2 (input not checked; `orders.js:40`), and a lint tool flags `orders.js:40` under the
same rule as finder problem 1.

- **Rows.** A, B and C for the first rule at the three places, D for the second rule at `orders.js:40`.
  The lint row matched A in step 1, so it is a Collapsed source on A: four rows remain, five source
  rows are listed.
- **Places.** `orders.js:40` holds A and D; A is more severe and carries it, D shows as Also matches.
  Two more places have one row each. The client reads three Problems.
- **Rule groups.** A, B and C are one rule group of the first rule (one finder problem reported at several
  places); D is alone, in its rule's residual rule group.
- **Fix.** D's place set `{orders.js:40}` sits inside the first rule group's `{orders.js:40, 88,
  refunds.js:12}`, and that rule group is at least as severe, so they are one Fix with 3 places and 2
  rules: one line in the Fix plan, one ticket.
- **Decisions.** A decision on the Fix covers A even if it is critical and D even if it is marked
  unsure: the reviewer is shown both with the Fix (#611; section 6c, check 12). It leaves out a row
  another check holds (unverified evidence, for one), a critical or unsure outlier of its rule group and
  a row the reviewer decided alone, which keeps its own decision. A decision on the rule, the area or
  the place never counts for A or D.
- **Second repo.** The group reviewer reads the rule across both repos and may put `shop-web` rows in
  the same rule group. The Fix is then split into one Fix for each repo (#612, section 6n), each naming
  the other in Same change in. Patterns across services has a line for the rule only when it is
  Violated in one repo and Clean in another, so with both repos violating it has none.

---

## 6m. Dependency advisories: one Fix per upgrade

The dependency check writes one row for each advisory, package and lockfile. After the group review, `dep_upgrade_groups::settle_dependency_upgrades` regroups those rows so a Fix is one upgrade action (#610). It runs after `settle_tool_causes` in a scan and in the recheck, asks no model and makes no network call.

Each row gets an action, and one repo plus one action is one rule group and so one Fix (a dependency rule group never merges with another):

| Action | When | Fix text |
|---|---|---|
| direct | the package is a direct dependency of the lockfile's project | "Upgrade P to >= the highest fixed version among its advisories" |
| via | the package is transitive; the first direct dependency by name whose tree reaches it | "Upgrade D to a release that ships fixed dependencies", with the minimum fixed version of each transitive package |
| override | transitive and no direct dependency reaches it | "Add an override for P to >= V" |
| package | the lockfile tree could not be read | "Upgrade P to >= V" |
| no fix | the advisory has no fixed version | "No fixed version of P yet", one group for each package |

The registry is never asked, so a via Fix states the minimum fixed version of the transitive package and not the parent version that carries it. Severity is the highest of its advisories (the Fix merge reads the rows). Every advisory row stays in its Fix; the ledger counts do not change.

**Saved runs.** The package, version, fixed version and advisory are on every row, so the package and no fix classes and every highest fixed version regroup from stored rows alone. Direct or transitive status needs the lockfile tree, which a saved report does not hold. The stage reads it from the inspected folder (the recheck already requires the folders to match the run) and then stores the action on the row (`dep_upgrade` capture). A later regroup of a saved report needs no folder, and a fresh run and a regrouped run give the same groups. Tree formats read: `package-lock.json` and `npm-shrinkwrap.json` (lockfile version 2 and 3) and classic `yarn.lock`, each with the `package.json` beside it. Other lockfiles group by package.

**Ids.** Rule group ids are `sub:DEP-AUDIT-1/<n>`, numbered over the sorted (repo, action) keys, and a Fix id is the hash of its rule group ids, so the Fix ids of dependency advisories change when a saved run is regrouped. A node decision recorded on an old id is stale. Regroup before reviewing. A decision on a dependency Fix covers its critical and unsure rows under the per-Fix decision (#611), so the reviewer rules once for each upgrade. The node text is written by this stage and replaces any earlier text for the same id.

**Places.** An advisory row's place is its package in its lockfile (`review_tree::place_subject`, the name from the snippet `name@version`), so a lockfile with many packages is many places and a package at two versions is one. The review tree and the workbook Fix use it. The export rows and the gate's `place_key_of` read an optional `place_subject` field with the same key, but advisories are exported as dependency rows and the export counts them as `rows.dependency`, never as problem places, so those fields are empty today and the gate has no advisory place to recount. An export written before the field existed has no value to read and keeps the old key.

**Rows that join no upgrade.** A suppressed advisory (its `status` is `carried-baseline` or `waived-inline`, the word the problem rows carry as Status) is grouped with its upgrade like any other advisory, since it is still an advisory of that package. Nothing in a run stamps that status on a dependency row today (the dependency check writes `active`), so it only appears in an old sealed report. A Fix whose advisories are all suppressed is not a Fix to do: the Fix plan, the counts and the gate's recount leave it out, as they leave out a suppressed problem row. The Dependencies dataset carries `status` for such a row and leaves it out while the row is active. A row with a package and no version (`pkg@`) joins its package's group, classed like `pkg@version`. A row with no package name (an empty snippet or no `@`) joins no upgrade. It takes the rule's `unplaced` rule group (`sub:DEP-AUDIT-1/unplaced`), whose id cannot be a numbered group's, so a path kept from an earlier grouping never collides with a new group's number. That group's text says the rows name no package, and it counts as one Fix to do. A row the engine threw out keeps its thrown-out place.

**Workspaces.** In an npm lockfile (version 2 and 3) each workspace member is an entry outside `node_modules` with its own dependency fields, and those dependencies are direct like the root's. For a classic `yarn.lock` the root `package.json` `workspaces` field (an array, or an object with `packages`) is read: a folder path, or `folder/*` for the folders directly under a folder, each member's `package.json` read with the same stay-inside-the-repository limit as the lockfile. Any other pattern (`**`, braces, negation) is not resolved and the tree is then not complete: a package no direct dependency reaches is not claimed to be unreached, and the Fix says "Upgrade P to >= V" (the package action) instead of the override sentence.

**A suppressed advisory in a mixed Fix.** A carried or waived advisory is shown in its Fix and does not drive the Fix's severity, its order, the Places cell or the rule line's place count. The workbook, the review tree (whose places leave out suppressed rows) and the gate's recount read this one rule. By design it still counts, as an accepted problem row does, among the Fix's live places (`inspection.json` `fixes[].places` and the PDF's place count), the ignored count and the Reviewed by levels, because those describe every row the Fix holds. The "Go to" link of a dependency Fix on the Fix plan says how many distinct advisories are still to fix (an advisory in two lockfiles counts once) and lands on the first Dependencies row still to fix, never a carried or waived one. A Fix of only suppressed advisories has nothing still to fix, so it is not in the plan.

The release gate's check that every critical row has a reviewer decision reads each row's severity and not its status, so a carried or waived critical advisory needs a decision like any other critical row, as a carried critical problem row does. A decision on its Fix covers it (#611).

**Where the stage reads.** A lockfile or its `package.json` is read only when its real path (symbolic links resolved) is inside the inspected repository, so a linked folder or a linked file cannot lead outside it. A lockfile that is itself a link is not read, and a linked manifest is ignored.

**Decisions after a regroup.** Row decisions are keyed by site key, which the regroup does not change, so a decided row stays decided. A decision recorded on a rule group or Fix id that the regroup no longer makes is dropped. When a number is reused by a new group, the rows of the new group that have no decision of their own show "new since decision" and stay Unresolved.

**Counts.** A dependency Fix lists each advisory, but counts its places by package in a lockfile: the Fix plan Places cell and the rule line's place count are that count, and a rule line names no "at" places when it is at every place of the Fix.

**Not done here.** Lockfiles other than `package-lock.json`, `npm-shrinkwrap.json` and classic `yarn.lock` (pnpm and the other ecosystems) group by package. The registry is not asked, so a via Fix never names the parent version that carries the fix.

## 6m-1. Dependency scope and development-only severity (#692)

`dep_scope::settle_dependency_scopes` runs immediately before `settle_dependency_upgrades` at each of its three call sites (the two scan paths in `lib.rs` and the recheck), so the Fixes are grouped, ordered and counted from the lowered severity. It asks no model and makes no network call, reads only the inspected folder (a link or a path outside it is never followed) and is repeatable.

**Scope** is stored on each `DEP-AUDIT-1` row as the `dep_scope` capture (`production`, `development`, `unknown`). The rule is that development is proved or the row is unknown. Per lockfile: `package-lock.json` and `npm-shrinkwrap.json` by the entry's `dev` flag (v2 and v3 `packages`, v1 `dependencies`); `devOptional` is production (a dev dependency that is also an optional dependency of a production package still installs without dev). A coordinate the lockfile does not list is production when the `package.json`'s `dependencies` names it and unknown otherwise; the manifest never proves development. Classic `yarn.lock` uses the tree the #610 reader builds, split by the manifests' sections: production when any direct `dependencies` entry reaches it, development only when every reaching entry is development (unknown beats development in `Scope::merge`), and the whole file is unknown when `reach.complete` is false (a workspace member listed and not read). `Cargo.lock`: each local lock package (no `source`) must have its own `Cargo.toml` read (the root and its plain or `dir/*` members), each of its lock dependencies must be named in that manifest's `[dependencies]`, `[build-dependencies]` (production) or `[dev-dependencies]` (development), with `package = "x"` renames and `workspace = true` entries resolved through `[workspace.dependencies]`; otherwise the whole lockfile is unknown. Graph walk from the production roots then the development roots, production winning. `pubspec.lock`: `direct main` is production, `direct dev` is unknown (it reflects only the root pubspec and the lockfile has no tree), a transitive package is production only when the lockfile has no `direct dev` entry. A package installed in several places is production when any place ships it. Any other lockfile, or one that cannot be read, is unknown. A stored `dep_scope` is used only when no lockfile or manifest can be read at all (the index is `None`); when something was read, the fresh answer wins, unknown included, and a row an earlier read lowered returns to its original severity.

**Install scripts.** A development-only row is lowered only where the lockfile can confirm the package runs no install script: npm lockfile v2 or v3 (`hasInstallScript`; capture `dep_install_checked`). npm v1, Yarn classic, Cargo (`build.rs`) and pub (`pubspec.lock` records only name, version, source and kind, so a build hook such as `hook/build.dart` is invisible) cannot confirm it, so the row keeps its severity and its detail ends with `dep_scope::NOT_LOWERED_SENTENCE` ("Not lowered: this repo's lockfile doesn't record install scripts."). Only a development-only row that would have been lowered but for this gets the line; it is rewritten, never doubled, on each pass, and is not said of a low row (it could never be lowered). A lockfile that was read but proves nothing (Yarn with an unread member, Cargo with an unresolved dependency) is an empty index, so a stored development scope does not outlive it. The period the pass adds to join its sentences is tracked (`dep_detail_period_added`) and removed with them.

**Severity.** A development-only, install-checked row is lowered one level (critical to high, high to medium, medium to low, low stays low). The original severity is the `dep_severity_original` capture and the base of every later pass; the lowering is recorded through `severity_bounds::record_adjustment`, and the same sentence ("Severity lowered from high to medium: development-only package.") ends the row's detail, which is what the Dependencies sheet, the PDF's dependency section and the JSON print for a dependency row (that lane has no severity-note column). The row's `severity` is the lowered one, so the review tree, the High and Critical triage rules (#333), the Task counts (#690) and the release gate's counts check read it unchanged and balance. Never lowered: an `advisory` capture starting `MAL-`, a package with `dep_install_script`, a row with the `vuln_known_exploited` capture, and a row whose detail carries `dep_audit::SEVERITY_UNKNOWN_NOTE` (a placeholder severity). The detail also ends with "Dependency scope: production." or "Dependency scope: development." when known. A reviewer's severity edit on such a row (`overlay::apply_field`) drops the "Severity lowered" sentence through `dep_scope::drop_lowered_sentence`. When any severity changes the review tree is rebuilt.

**Saved runs.** No new field: the captures default to empty, so an older run loads, rechecks and imports. `--recheck-saved` reads the clone's manifests and lockfiles (the recheck already requires the clone to match) and settles every dependency row with zero model calls. A clone with no lockfile gives a transitive package unknown scope, and a direct dev dependency too (the manifest alone never proves development). Not read yet: `pnpm-lock.yaml`, `bun.lock`, Poetry, Pipenv and Composer lockfiles (unknown scope).

## 6n. One Fix, one repository (#612)

A Fix lists places in one repo. `review_tree::merge_fixes` merges rule groups as before, then `split_by_repo` splits every merged Fix whose rows span more than one repo into one Fix for each repo, before the shares are worked out. It runs inside `merge_fixes`, so a scan, the recheck of a saved run (`--recheck-saved`, zero model calls, after `settle_dependency_upgrades` has regrouped the dependency rows; that regroup already makes one group for each repo and upgrade, so a dependency Fix is in one repo before the split and the split leaves it as it is), a split of rows by the reviewer and an export of a saved run that was never rechecked all give the same Fixes.

**Ids and order.** A Fix in one repo keeps its id (the hash of its members), so nothing recorded on it moves. A per-repo Fix has the id of the hash of its own members (the rule groups with rows in that repo, which can be fewer than the former Fix had) plus `repo:<repo>`. A row with no repo is a repo of its own, matched exactly. The Fixes sort by their members, then their repo, so the same rows give the same ids, order and text on every run. Each per-repo Fix carries `repo`, `split_from` (the former Fix id), `siblings` (the other Fixes from the same former Fix, sorted) and `site_keys` (the keys of its own rows; a member rule group with rows in several repos is a member of each of its Fixes, so the keys say which rows are whose). `site_keys` is a reviewer handle: `inspection.json` leaves it out. `FixMergeBlock` adds `split_extra` (the Fixes beyond the first from each former Fix) so that rule groups in plus extra equals Fixes out plus folded.

**Who reads which Fix.** `FixIndex::fix_id_of(row)` picks the Fix by the row's repo, and `tree.fix_of_row(rule group, repo)` does the same for the places and the review rows. The workbook builds one set of facts for each (rule group, Fix) over that repo's rows, so the Fix plan, the tickets (one per Fix, with a `Repository:` line and the siblings), the tree export (a `fix` node counts only its own rows; a rule group in several Fixes has the first in `fix_id` and all of them in `fix_ids`), the review rows (`fix_siblings`) and the gate's recount count the same Fixes.

**Decisions.** A decision is a node record on `fix:<id>` plus one record per row. The per-row records are keyed by site key, so the split never touches them: none is lost or written twice, and a row decided alone keeps its own decision (#611). A node record made on the former Fix still reads on each per-repo Fix: `tree.decision_ids_of(fix)` lists the Fix's own id and `fix:<split_from>`, the review tree's node decision counts only the rows of that repo, `is_decidable` and `batch_members` accept the former id (it covers every Fix split from it, so a row new since the decision is still marked), and a new decision is recorded on the per-repo id (the route refuses a new write on the former id, `fix_was_split`). The "reviewed with others like it" level (`reviewed_as_pattern:<node>` on the wire) names the per-repo Fix the row is in now. A split Fix with no `site_keys` covers no row. The re-import of a CLI run (#562) matches by site key and is unchanged.

**A saved run that was never rechecked** holds a stored tree whose Fix may list several repos. The review overlay (`apply_overlay`, which the app and every export read) works the Fixes out again when a stored Fix spans repos, so the app and the export show the same per-repo Fixes. **When the repo set shrinks** (a split Fix has rows in one repo again) it reverts to the former id: per-row records survive (they are keyed by site key), but a node record written on a per-repo id is orphaned, and the row keeps its decision without the Fix-level record. This is not mapped in code. **A never-rechecked run with dependency Fixes:** the overlay splits by repo a dependency Fix that a recheck would first regroup by upgrade (#610), so a node decision made on such a Fix id is orphaned after the recheck; the per-row records survive. **Apply to them too** on a decision made before the split names the per-repo Fix (`{"fix": <id>}` in the body) and changes only that repo's kept rows; with no per-repo Fix the route answers `fix_was_split` (422), and the app shows "This Fix was split per repository. Reload to decide each repository's Fix."

**Patterns across services** still shows the same rule in several repos: it reads rows, not Fixes.

## 6o. The report counts Fixes (#626)

The headline of the client package counts Fixes, not rows. `ReportCounts.fixes.by_severity` is the Fixes on the Fix plan (`fixes.to_do`) by the severity the plan prints for each, so the headline total, the Start here `Fixes` row and the Fix plan rows are one number (an identity: `by_severity` adds up to `to_do`). A package upgrade that covers 2,500 advisories is one critical Fix.

**One severity rule.** `subgroups::fix_severity_rank` is the one function: the worst severity of the places still to fix (a problem row not accepted, an advisory not suppressed), or, when none is, the worst of every place the Fix holds. `fold_fix` reads the Fix plan, the tickets and the PDF lines through it, and `counting_view` takes the headline's severities from the same facts, so a Fix with a waived critical advisory beside an open high one is High everywhere. The release gate restates the rule in `counts_check.rs` from `fix_id`, `severity`, `disposition_kind` and the advisory `status` in `all-findings.json` and `dependencies.json`; it does not call the function.

**The Fixes that are not counted.** The plan lists every Fix with a place still to change, a Fix that waits for a decision included (`sheets::row_is_to_do` no longer leaves it out): it is marked Needs a decision in the Fix order column, has its ticket, and the headline counts it at its severity, so a held high or medium Fix with no published standard is never left out of the cover (the gate forces a decision only for critical, unsure, junk, unverified-evidence and restored rows). A Fix whose problems are all accepted (a reviewer's acceptance, a baseline record, a waiver, or an advisory the baseline carries) has nothing left to do and is not a plan row. `fixes.accepted` counts those, and they are stated apart: the narrative says `Not counted above: 1 Fix whose problems are all accepted as risk or covered by a waiver or a baseline record.` (or `No Fix is left to do: ...` when no Fix is to do), Start here has a `Fixes with nothing left to do` row with the same words, and the strip adds `1 Fix with nothing left to do`. An information-only Fix is a plan row (Fix order: Information only, now in the glossary and in docs/CLIENT_PACKAGE.md), so it is counted; a Fix that waits for a decision is a plan row that says Needs a decision in the Fix order column, and its ticket opens with `Needs a decision before work starts: <why it is waiting>`. The gate recounts all of it. A row in no Fix (a report with no review tree) is in no Fix count, as it is on no plan row. The problems still count places: `open_beside_ruled_out` places are problems with no row and no Fix, so the problem total and the Fix counts can differ.

**What prints it.** Since #690 the cover stats, the strip and the executive summary state Tasks by severity (section 6q), with the number of Fixes they cover. The Fixes by severity print on the `Fixes` row of Start here, under the Tasks row, and in the app: `ReviewShellView.fixes` (`FixHeadline`, from `report_counts(...).fixes`) is drawn in the review strip. The scan panel before a review has no Fixes yet and labels its numbers `findings`. The area scorecard (PDF and Start here) and the severity by effort matrix keep counting problems (places); their footnote and note say so.

**What a Fix covers.** `vocabulary::fix_covers` writes it from the same open set the Places cell counts: `One package upgrade, covers 2,500 advisories in 9 places` for a dependency Fix (suppressed advisories left out), `One change, covers 3 places` for any other. It is the Covers column of the Fix plan and the place text of a PDF Fix line; a ticket says `Covers: 3 places in one change.` Rows stay listed under their Fix on All problems and Dependencies, and the bookkeeping identities hold.

**Saved runs.** The counts and every sentence are built from the saved report with no model call, so `--recheck-saved` (which regroups the dependency rows first) gives the same headline a fresh run gives.

**Not done here.** The area scorecard and the severity by effort matrix still count places. The review shell reads the Fix counts through a small cache (`review_view::fix_counts_key`) keyed on the run, the corpus, every row's place, severity, status and hold, and every decision; a decision, edit, restore or new run changes the key. A test holds the shell with the counts at the tree view's budget on 30,000 sites.

## 6p. Rule fit: finder-named ids, library rules and rule candidates (#616)

> Added 2026-11-30. Source: `crates/server/src/rule_fit.rs` and `rule_fit/judge.rs`;
> `review_tree/mapping.rs` (`family_of`, `place_row`), `review_tree/build.rs` and
> `review_tree/fixes.rs` read the result. Owner rulings of 2026-11-30 on issue #616.

**The problem.** The finder files a problem it cannot cite to a checklist rule under a name it makes
up, an `AI-` rule id (section 6f). Every such id was its own rule family, so the same kind of
problem under two made-up names never grouped, and one real run showed about 300 Fixes that came from
these ids alone.

**The ruling.** A finder-named id moves under a library rule only on a **genuine fit**: the findings
are what that rule describes. Nothing else changes.

* A fit maps. The rows group under the library rule, and the reason for the fit is recorded on each row.
* No fit stays separate. The id keeps its own grouping exactly as before. There are no catch-all
  categories, and two finder-named ids are never merged because they look alike: a row moves only onto
  a library rule.
* Every id with no fit is a **rule candidate**: a possible new rule for the library, listed for the
  operator and never in a client package. (A rule candidate is not a *proposed rule*: proposed rules
  are the per-repo ruleset picked at onboarding.)

**What a fit changes, and what it never changes.** A fit is two captures on the row, `rule_fit` (the
library rule id) and `rule_fit_reason`. `review_tree::place_row` then puts the row under
`rule:<library id>` and `family_of` returns the library rule, so the collapse, the grouping, the Fix
merge and the place merge treat it as a row of that rule; a Fix lists the library rule for it
(`FixNode::rules`), never the made-up id. The package names and counts it the same way (#696, PO
ruling 2026-12-01): the export row carries `fitted_rule_id` (absent on every other row), and
`FindingRow::counted_rule_id` is the one reading for every surface that names or counts a row's rule:
the Rules columns, a Fix's rules on the Fix plan and on its ticket, the Fix's decision count ("N of M
rules"), the PDF's rule list of an escalated place, the rules with problems figure
(`report_counts`) and the release gate's recount of it (`counts_check`, which reads `fitted_rule_id`
from `json/all-findings.json`). The made-up id shows only as detail in the row's Rule ids cell
("<library id> (filed by the finder as <made-up id>)"). The row's own `rule_id` is **never changed**, so its site
key and every decision recorded on it are as they were, and the made-up id stays on the row as the
audit trail. Row-level text is unchanged too: the row still reads as a model finding,
with no citation borrowed from the library rule. The run's rule snapshot and rule digest (section 14)
are not touched. A row fitted after it was placed (every fit is: the stage runs on the finished rows)
leaves the model-named node (`rule:ai/...`) it was placed under and is placed in the library rule's
residual rule group (`build_tree`, `moved_by_fit`); a place the group reviewer or a reviewer gave it
since is kept; in an inspection the group reviewer runs next and reads it with that rule's group.

**Which library rules may be fitted** (`allowed_rules`):

1. a rule the scan could assess (`Rule::is_inspectable`);
2. that no row of the id was cited to and then moved off (`finder-rules` capture).

**Checklist rules are offered to the judge too** (PO ruling on #695). Otherwise the rules checked
list could say a rule is clean while a finding that really belongs to it sits under a made-up name.
When a fit lands on a rule the repository was checked for, the rule's found count on the rule ledger
takes the finding (`rule_fit::finish`, `ScanLedger::add_rule_rows`, once: applying the same decision
again adds nothing), so the rule is no longer `verified_clean`; the workbook's Rules checked sheet
counts fitted findings for the rule (`build_coverage_rows`) and reads "Found N place(s)", never
"Clean"; and the "What's healthy" list already leaves out any rule a row is filed under
(`rule_ids_with_any_finding` reads the row's rule node). A fit on a rule the repository was not
checked for adds no ledger entry: the inspection makes no claim about that rule there. The engine's
own match (step 1) never lands on a checklist rule: the finder had that rule in front of it and used
its own name, and a name alone does not overrule that (section 6f); only the judge, who reads the
findings, may.

**Step 1, the engine's own match** (`engine_fit`, zero model calls). It is deliberately narrow:

1. Take the words of both ids: split at `-`, drop numbers (the version suffix) and the `AI` mark, and
   leave out the polarity words (`NO`, `NOT`, `NEVER`, `AVOID`, `DONT`, `MISSING`, `REQUIRE`,
   `REQUIRED`, `MUST`, `ALWAYS`, `USE`): a library id states the rule (`NO-RAW-SQL`) and a made-up id
   names the problem (`RAW-SQL`). A made-up id that carries any forbid word (`NO`, `NOT`, `NEVER`, `AVOID`,
   `DONT`) or require word (`REQUIRE`, `REQUIRED`, `MUST`, `ALWAYS`, `USE`) is never matched by name,
   even to a library id with the same words, because `NO-RETRY-LOOP` on a made-up id can mean "there is
   no retry loop" (`polarity_agrees`). Otherwise the polarity must agree: none on either side; none on
   the made-up id against a rule that only forbids (`RAW-SQL` under `NO-RAW-SQL`); or `MISSING` alone
   against a rule that only requires (`MISSING-TIMEOUT` under `REQUIRE-TIMEOUT`) or against `MISSING`
   alone. Anything else is left to the judge.
2. The made-up id's words must equal, **in order**, all the words of the library id, or all but its
   first word. The first word may be left out only for a rule that is not a stack's own: `SEC-` and
   `ARCH-` may be left out, `RUST-` and `SUPABASE-` may not (`stack_domains`: a domain whose rules are
   named for the domain itself).
3. At least 2 words must match (`MIN_MATCH_WORDS`). One word names a topic, not a rule.
4. The rule must be one the id may be fitted to (the list above), must not be a rule a repository
   holding the rows was checked for (on its checklist, or run there whatever was selected, as a
   floor rule is: read from the rule ledger, `ScanLedger::rule_in_repo`), and its category
   (`categorize_rule_id`) must not disagree with the rows' calibration category. A rule or a set of
   rows with no category is not held to this.
5. Exactly one library rule may match. Two is no match.

So `AI-RAW-SQL-CONCAT` fits `SEC-NO-RAW-SQL-CONCAT-1`, and `AI-SQL-CONCAT`, `AI-CONCAT-SQL-RAW` and
`AI-ERROR-HANDLING` (against `RUST-ERROR-HANDLING-1`) do not. The reason recorded reads
"invented id AI-RAW-SQL-CONCAT matches library rule SEC-NO-RAW-SQL-CONCAT-1: id words {raw, sql,
concat}, same category (injection)". Anything looser is left to the judge.

**Step 2, the rule fit judge** (`rule_fit::judge`, stage `rule-fit`). For each id the engine did not
settle, a model is shown the id, its category, up to 3 of its findings (headline 200 characters,
explanation 400) and a **shortlist** of at most 8 library rules (`shortlist`: the allowed rules that
share at least one word with the id or those headlines, most shared words first, then the rules of
the rows' own category; each with its id, title and summary. The category only orders the list: it
is worked out from a rule's id alone, too coarse to keep a rule from a judge who reads the rule). An id whose shortlist is empty is recorded as no fit by the engine and no call
is made for it. The judge answers, for each id, one of the listed rule ids or `null`, with one
sentence. Its prompt says a rule that is only related, about the same technology, or the closest of
a bad list is not a fit, and that `null` is always safe.

* **Batch size:** 10 ids a call (`IDS_PER_CALL`), so 1,000 undecided ids are 100 calls. Ten ids keep a
  call near eleven thousand input tokens and its reply under a thousand, the size at which every
  numbered item comes back answered. (The duplicate check asks 20 at a time, of items a third the size.)
* **Model and effort:** the Rule fit model row of the Inspection settings or `--rule-fit-model`,
  default Sonnet 5.5; effort `medium`, fixed for the stage. Never the environment. Both are recorded
  with each decision and on the ledger block.
* **The model is pinned** at the start of the run, like the clone judge's (`EnginePin::rule_fit_model`,
  in `run.json`). A resume and a recheck ask on the pinned model whatever the project or the command
  line names now (`hold_rule_fit_model`, with a run note when the pick had to be put back). A run
  pinned before rule fit existed has none: the first recheck that asks the judge pins the model it
  asks on (`RunStore::pin_rule_fit_model`), so every later recheck uses the same.
* **Plumbing:** the shared runner (`stage_batch::run_stage`), so it has the run's spend limit, the
  outage stop, one re-ask of a rejected reply, the stage checkpoint (`rule-fit`), stage telemetry and
  the Message Batch path on a batch run on the API backend, like the duplicate check. Its text is
  framed as untrusted data (section 15).
* **It never guesses.** A reply that names a rule the item was not shown, skips an item or cannot be
  read is turned down. A call that still has no usable reply, or was stopped by the spend limit, a
  cost checkpoint, an outage or a cancel, leaves its ids **not judged**: they stay as found and are
  listed as rule candidates marked not judged.
* **A not judged id holds the run** (PO ruling 1 on #695). While any finder-named id of the report
  is recorded not judged (`rule_fit::not_judged_ids`), `ScanReport::incomplete_reasons` carries one
  hold (`rule_fit::hold_reason_for`): "N problem name(s) the finder made up were not compared with
  the rule library, so the findings under them may belong to a library rule; " and then the remedy
  of the kind of run (#712). A run started from the command line gets "run `camerata inspect
  --recheck-saved <RUN> --judge-rule-fits` to compare them" (`hold_reason`). That command refuses an
  app run (`RunOrigin::Cockpit`), so an app run gets "resume this inspection from the app (Run what
  remains), which asks the judge again for them and shows its estimate before it runs": the resume
  runs the same stage again, which asks only about the ids left not judged, and the app's plan
  (`preview_resume`, `ResumeEstimate`) shows the estimate before it starts. The app's scan job sets
  `RuleFitBlock::app_run` after the stage (`rule_fit::mark_app_run`), and `incomplete_reasons`
  reads it, so the text follows the run through its record, exports and the release gate. A test
  pins each text to its kind of run, and one resumes an app run to a cleared hold. So the run's
  status and its record name it, an internal export is marked incomplete with it, and a client
  export and the release gate refuse it. The hold reaches an internal package's cover, so it is worded without the operator's
  rule fit terms. Why the id was not judged makes no difference: a failed call, a recheck without
  the flag, a rerun with no stored reply, or a run saved before rule fit existed (`camerata run
  import` records such ids not judged as the run comes in, `rule_fit::mark_undecided`).
* **A failed call is also a failed part**: one `rule fit` entry on the report's failed parts
  (`judge::FAILED_PASS_NAME`), with the failure's class and attempts, so the failure report names it.
  A recheck with `--judge-rule-fits` redoes exactly that part: it asks about the ids left not judged
  and no others, and the entry and the hold go when every one has an answer.
* **A client recheck without the flag** is refused before anything is asked or written while any
  id is undecided (recorded not judged, or with no decision at all), and the refusal names the flag.
  An internal recheck without it goes ahead and records the ids not judged, so the run reads as held.
* **A rerun** (`--rerun-deterministic`) never asks a model: it reads the judge replies the saved run
  holds and leaves any id without one not judged, so a run saved before this stage reruns as before.

**What is recorded** (`RuleFitBlock`, the `rule_fit` field of the scan ledger, absent from a ledger
that has none). One decision for each finder-named id: `fit` with the rule, `no_fit`, or
`not_judged`; the reason; who decided (`engine` or `model`); and for the judge its model and effort.
Also the judge calls the run made in all. A decision of fit or no fit stands: no later run looks at
that id again, so a recheck of a run with every id decided makes zero calls. A not judged id is
asked again. The rows' captures are rewritten from the block every time (`apply`), so a row never
carries a fit the run does not record.

**Where it runs.**

* **An inspection** (`camerata inspect`, and both scan paths of the app): on the final rows, right
  before the group reviewer, whenever the AI review ran.
* **A recheck of a saved run** (`--recheck-saved`, section 6k): before the final checks. Without a
  flag it applies the engine's match and the recorded decisions and makes **no call**; ids with no
  decision are recorded not judged, which holds the run (above), and the output says how many calls
  the judge would take.
  `--judge-rule-fits` asks the judge about exactly the ids with no recorded decision, through the
  run's journal with the run's own delimiter seed, so a reply an earlier attempt stored is read back
  and not paid for twice. `--dry-run` prints the same count and sends nothing. A run saved before
  rule fit existed has no block; with no rule library in reach it rechecks unchanged.

**The rule candidate list** (`RuleCandidateList`). For each id with no fit: the id, how many
findings carry it, their repositories, one line from the findings' own text (the first one's
headline), `no fit` or `not judged`, and the recorded reason. Below it, each fitted id with its
library rule, who decided and why. It is in two places, both the operator's:

* `runs/<run-id>/rule-candidates.json`, written beside `report.json` every time the report is saved
  (`run_store::write_report`), readable by its owner only;
* `camerata run rule-candidates --run <RUN>` (`--json` for the same file's shape), which reads the
  run's saved report and changes nothing.

It is **never** in a client package or an internal one: no exporter reads the block or the reason
capture (the fit itself shows only as the library rule the row counts under, above), and `release_gate/rule_fit_tests.rs` plants a fit, a no fit and a not judged id and checks
every surface of a released package (the PDF's data, every workbook part and cell, every JSON and
CSV member, the member names) for the file name, the words "rule candidate", the status words and
the recorded reasons. The same test file checks that the counts check (section 6o) balances on that
package.

**Operator commands for a saved run:**

```
camerata run snapshot-rules --run <RUN> --from <rule library folder>
camerata inspect --recheck-saved <RUN> --repo <PATH> --judge-rule-fits --dry-run
camerata inspect --recheck-saved <RUN> --repo <PATH> --export <ZIP> --judge-rule-fits
camerata run rule-candidates --run <RUN>
camerata run import --run <RUN>
```

**Limits, said plainly.** The engine's match will fit few ids on its own; most fits come from the
judge. An id whose rows span repositories is decided once, for all of them. `--recheck-saved` cannot
take a new `--rule-fit-model` (the pinned model is used), and the pre-flight estimate has no rule fit
line (#695). The workbook's Fix plan
lists a Fix's rules from each row's own `rule_id`, so a Fix that holds fitted findings shows the
finder's name beside the library rule in its Rules column (the grouping and the Fix count are the
library rule's; `FixNode::rules` lists the library rule). A run that completed and
exported cannot be rechecked (section 6k); a failed judge call keeps a run from completing, so that
only concerns ids that were never asked about. There is no screen for the list in the app yet (#694).

## 6q. Tasks: the top level of the client package (#690)

**What a Task is.** A Task is one thing a developer needs to do. It covers one or more Fixes, sometimes in several repositories, and it counts once, at its highest severity. It is a layer of the client package only: the engine still groups rows into Fixes (one Fix, one change, one repository, section 6n), and no Fix is merged, split, hidden or counted differently. Every Fix of the Fix plan belongs to exactly one Task. `xlsx_export/tasks.rs` draws the Tasks (`tasks_of`) from the Fixes of the plan in plan order, and the tickets, the Tasks sheet, the Fix plan's Task column, `json/inspection.json` and the PDF all read that one function.

**The four words.** Place, Problem, Fix and Task, smallest to largest. A place is one file and line. A problem is what was found at a place. A Fix is one cause and one change in one repository. A Task is one thing a developer needs to do.

**The rules.** Applied to each Fix of the plan, in this order. The first that applies draws the Task, so every Fix lands in exactly one.

1. **Dependency upgrades: one Task for each repository**, named "Upgrade dependencies in <repo>". Every upgrade Fix of the repository (section 6m) is under it, and so every package and advisory. The Task has the worst severity among them.
2. **Tool-fixable lint: one Task for each repository and tool**, named "Apply the eslint configuration with auto-fix in <repo>". A tool-fixable rule found in two repositories is two Tasks.
3. **The same rule in several Fixes: one Task.** Two or more of the Fixes rules 1 and 2 left whose main rule (`FixFacts::rule_id`, the rule of the Fix's first rule group) is the same rule are one Task, named for the rule, whether the Fixes are in one repository or in several, with no limit on how many. Each repository's Fix is listed under it and the Task names every repository it touches. This is how a change found in several repositories reads as one thing to do while it stays one Fix, and one pull request, for each repository. A Fix with no rule id is never gathered. The Task's What to do is rule-level wording (`vocabulary::same_rule_task_what_to_do`: the rule, how many Fixes, which repos, and where each Fix's own text is), never one Fix's instruction, because those Fixes have different causes.
4. **Anything else: one Task for each Fix.** The Task has the Fix's name and the Fix's id.

**What "tool-fixable" means.** A Fix is tool-fixable when both hold, read from what the Fix already carries:

- every row of it still to fix was found by one linter, eslint, ruff or clippy, and by nothing else (`FixFacts::found_by`, read from each row's source before the rows at one place are folded, so a place a model also flagged does not qualify);
- every rule the Fix breaks is on that linter's list of rules its own automatic fix rewrites (the `LINTERS` table in `tasks.rs`: ESLint rules whose `meta.fixable` is set, Ruff rules whose fix is marked safe, Clippy lints whose suggestion is machine applicable).

The list is a fixed table because a stored row does not say whether the tool offered a fix for it. A rule that is not listed, and every security check of a linter, is not tool-fixable, so its Fix falls to rule 3 or rule 4. The order is the owner's ruling of 2026-11-30 (tool-fixable lint before the same rule). Each rule is one small function in `tasks.rs` (`rule_1_dependency_upgrades`, `rule_2_tool_fixable_lint`, `rule_3_same_rule`) and the `RULES` array lists them in the order they are tried. Rule 3 counts a rule's Fixes only among the Fixes rules 1 and 2 left, so it never makes a Task of one Fix.

**Ids.** A Task of rule 4 has the Fix id of its Fix. Any other Task has twelve hex digits of the SHA-256 of its rule and its key (the repository; the rule id; the repository and the tool), so the id is the same on every export of the same run and does not move when a Fix under it is decided.

**No model call, and saved runs.** The rules read the Fixes of the reviewed report and nothing else, so a saved run re-exports with its Tasks without being inspected again. A report stored before the review tree existed has no Fix, so it has no Task and an empty tickets file, as before. `counts.tasks` reads as zeros from a counts object written before this change (`#[serde(default)]`), but a package exported before it no longer passes `camerata release-gate`: the gate needs the `tasks` list and the new ticket columns.

**Counts.** `ReportCounts.tasks` holds `total`, `by_severity` (each Task once, at the highest severity among its Fixes), `of_several_fixes` and `fixes_in_those`. Two identities tie the levels: `fixes.to_do = tasks.total - tasks.of_several_fixes + tasks.fixes_in_those` (every Fix to do is in exactly one Task, so the Fix count is unchanged) and `tasks.by_severity` adds up to `tasks.total`.

**Where a Task prints.** The top level speaks in Tasks:

- **The PDF.** The cover stats and the strip (`7 Tasks: 1 critical · 2 high · ...`) and the executive summary (`counts_prose::fix_headline_sentence`: "The work is 7 Tasks (...), covering 13 Fixes.") state Tasks by severity. The Tasks section (`AuditReportJson.tasks`, in place of "The other fixes") prints the sentence that ties the Tasks to the Fixes, one line for each critical or high Task grouped by area (at most `PDF_MAX_TASK_LINES`, 150; over the cap `tasks_section_of` keeps the most severe first, in plan order, so a critical Task is never cut before a high one, and `more_line` counts the rest) and a roll-up of the medium and low Tasks by repository and area. A Task whose Fixes are in several repositories is counted once, under "Several repos".
- **Start here.** The headline block is "Tasks by severity", with the Tasks row first and the Fixes row (section 6o) under it.
- **`csv/tickets.csv`.** One ticket for each Task. The columns are Title, Description, Priority, Labels, Estimate, Task id, Fix ids, Places and Place list. A ticket of several Fixes says what to do once, names every repository, then lists each Fix with its severity, places, Fix order and its own instruction, and every rule it closes. Each Fix that waits for a decision has its own lead line and reason at the top of the ticket (`needs_a_decision_fix_line`), and each Fix lists why it matters once for each distinct text. Its Estimate is the true total (`vocabulary::task_estimate`: each Fix's per-place band times its places, summed, stated for those places and Fixes, with the Fixes that have none counted apart), never the largest alone. A Task holding a Fix that needs a decision has the class Needs a decision (`tasks::merge_class`), never First.

The detail stays whole in the workbook: the **Tasks** sheet has one row for each Task with its Fix list and a link to its first Fix, the **Fix plan** has a Task column and a Task id for each Fix, All problems lists every problem under its Fix, and Dependencies lists every advisory. `json/inspection.json` carries a `tasks` list (`id`, `title`, `kind`, `fix_ids`, `severity`, `places`, `repos`, and `rule_id` or `tool` where the rule has one). The `kind` is `dependency_upgrades`, `same_rule`, `tool_fixable_lint` or `one_fix`.

**The gate.** `release_gate/counts_check.rs` recounts `counts.tasks` from the `tasks` list, with each Task's severity taken from the gate's own tally of its Fixes' rows and never from the list. `release_gate/tasks_check.rs` then holds the surfaces to one another without calling `tasks_of`: the tickets are the `tasks` list, every Fix to do is on exactly one ticket and no ticket names a Fix with nothing left to do, the Tasks sheet has the tickets' rows, each Fix plan row names the ticket that lists it, each Task is as severe as its worst Fix on the Tasks sheet, in the ticket's Priority and on its PDF line, each Task is what its kind says (a Task of dependency upgrades holds every upgrade Fix of one repository and nothing else, a Task of one rule holds several Fixes that each have a row of that rule, where a row fitted to a library rule has that rule (`fitted_rule_id`, section 6p) and not the id the finder made up, a Task of tool-fixable lint holds only rows one tool found in one repository, a Task of one Fix has that Fix's id) and the PDF's Tasks section lists the critical and high Tasks (the cap cuts by severity first, and the gate checks `more_line` and the "other" in the roll-up's sentence) and counts every medium and low one. A workbook whose Tasks sheet has no Severity column is refused, never passed. Every surface draws its Tasks from `subgroups::plan_facts` (the counts and the PDF no longer read the list that keeps accepted Fixes, whose main rule can differ).

**Schema versions.** The manifest states `inspection/1.1` for `json/inspection.json` (the `tasks` list and `counts.tasks` were added) and `tickets/2.0` for `csv/tickets.csv` (one row for each Task, and Task id and Fix ids where it had Fix id). `manifest_file_facts` in `lib.rs` holds them. Every other file stays at 1.0.

**The word is written once.** `camerata_api_types::pkg_task_word!` and `pkg_tasks_word!` (in `package_paths.rs`) hold "Task" and "Tasks". The server's vocabulary builds every header, sheet name, sentence and Glossary entry from them, the export panel names the PDF section from the same macro, and the PDF template takes every such word from its data. A test (`the_word_is_written_once_and_every_surface_is_built_from_it`) fails if a sheet writer, the ticket writer or the template spells it. A rename is those two macros and a search of the docs.

**Key terms.** The short glossary for a reader who may not be a developer is the same vocabulary with some entries marked as key (`GlossaryEntry::key`, a rank and a plain wording; `vocabulary::key_terms()`). It prints as one page of the PDF right after the executive summary (`words.key_terms`), as the first block of the Glossary sheet under a "Key terms" row, and first in the generated block of `docs/CLIENT_PACKAGE.md`. A test holds it to at most 15 terms and 40 words each.

**Key terms diagram (#743).** `vocabulary::key_terms_diagram()` is one tree of boxes (`DiagramBox`: a key term, a few words, the boxes inside): one Task holding two Fixes, the same change in two repos, each Fix holding its problems and each problem its place. Rules are not boxes; `KEY_TERMS_DIAGRAM_RULES_LINE` says a problem can break more than one rule and `KEY_TERMS_DIAGRAM_SHAPE_LINE` says why the two Fixes are two. Both surfaces draw that one tree. The PDF data carries it as `key_terms_diagram` (`KeyTermsDiagramJson`: the heading, the terms it draws, the boxes, the two lines, `counts` and `counts_line`) and the template draws nested boxes beside the key terms it names, spelling no word itself. The Glossary sheet draws it in cells above the Key terms block (`sheets::key_terms_diagram_rows`): the heading row with `counts_line`, then one row for each box in reading order, set in by `KEY_TERMS_DIAGRAM_STEP` (spaces, not a cell indent, so a program that drops cell formatting still shows the nesting) for each box that holds it, then the two lines; every row names the heading in its last column, as each key term names Key terms. The workbook is drawn in cells, not as an image rendered from the Typst source, because the release gate reads the workbook's cells: a count in a picture is a count the gate cannot hold. `counts` is `counts.tasks.total`, `counts.fixes.to_do` and `counts.problems.total`, and `counts_line` is `counts_prose::key_terms_diagram_line` ("This report: 14 Tasks covering 31 Fixes. It has 412 problems in all, not counting dependency advisories."; "in all", because an accepted problem, an information-only problem and a place beside a ruled out row are in no Task; "not counting dependency advisories", because `problems.total` counts the places of the problem rows that are not ruled out, plus the open places a ruled out row carries, and a dependency advisory is a row of the dependency rule, counted in `rows.dependency` and apart from the problems). The counts check (`release_gate/counts_check.rs`, check 3) holds the PDF data's three counts to its recount, the PDF data's sentence and the Glossary heading row's sentence to the one rebuilt from the recount, and, apart from that formatter, reads the integers out of each printed sentence in order and requires them to equal the recount's own Tasks, Fixes to do and problems, and refuses a Glossary sheet with no diagram row.

## 6r. The AI surface map (#457)

**What it is.** The AI surface map lists the AI built into a client's own product code: every model call site, the facts the code shows about it and the vector stores the code builds. It is the data model of the `ai-app` domain (epic #369) and every later AI story reads it: the extractors fill it, the AI checks are deterministic rules over it, the package sections print it and the coverage statement counts it. Fix and Govern build on it too. No model is involved in building it (owner clarification on #369, 2026-12-02). It lives in `crates/checks/src/ai_app/inventory/` and is not wired into the inspection yet: the wire-up story builds it from the inspection's files and hands it to the checks and the package.

**Schema.** One `AiInventory` per repository: `schema_version`, `identity_version`, `call_sites` and `vector_stores`. A `CallSite` has an `id`, a `location` (its repository-relative `file`, its 1-based `line` and `column` and its enclosing `scope`), `language`, `library`, `provider`, `operation`, `model`, `prompts`, `tools`, `vector_stores` (the ids of the stores it retrieves from), `inputs`, `outputs`, `runs_as`, `context` (the runtime, and the entrypoints: a `Traced` list, so a call in a shared helper lists every endpoint that reaches it, and complete and empty means no endpoint does) and `limits` (output cap, timeout and step limit). Each section has its own file under `inventory/`, named for the story that fills it: `model_id.rs` (#458), `prompts.rs` (#459), `tools.rs` (#460), `inputs.rs` (#461), `outputs.rs` (#724), `context.rs` and `limits.rs` (read by #371, #382 and #726). The map never holds prompt text, a value of a traced variable, an endpoint or a key: only names, kinds and places. The exceptions are literals copied from the client's code: the `ModelId` values (the literal, the constant's name and value, the environment variable and its default), `VectorStore.name` (the index or collection name) and the string argument in a callback's scope name (cut at 64 characters). The extractors that fill them, #458 for the model id and #460 for the store name, must bound them: a length cap, and a literal that looks like a secret (a key or token shape) is recorded as not determined with a reason, never copied. A repository with no AI library has no map at all, not an empty one.

**Not determined is a value.** Every fact is a `Fact<T>`: `{"status": "determined", "value": ...}` or `{"status": "not determined", "reason": "..."}`. Every list the code may only partly show is a `Traced<T>`: `items` plus a `completeness` that is `complete` (an empty list means none) or `not determined` with a reason (the list holds only what was seen). The model id has its own four cases, written under the same `status` key as every fact so the coverage statement reads it with no special case: `literal`, `constant` (name and value), `environment default` (variable and default) and `not determined` (reason). A `Reason` can never be empty: the constructor and the JSON reader both refuse a blank one. Every fact and list starts as not determined with the reason "not extracted by this inspection", so a field whose extractor has not run never reads as "none". A fact missing from an older map, at any depth, reads the same way: every section is `#[serde(default)]`, as are `CallContext` and `CallLimits` as a whole and every fact inside a prompt, a tool, an endpoint or a store. A not-determined fact goes to the coverage statement (#725), never into a finding. Enum values serialize as the plain words a reader sees (`"template file"`, `"name suggests personal data"`), and `ModelId::display_text` is the one rendering of a model id for the PDF and the workbook.

**Stable entry identity.** An entry id is the kind prefix and 16 hex digits of a SHA-256 over length-prefixed fields: a fixed tag, the identity version, the entry kind (call or store), the repository-relative path, the scope (`module`, or the chain of enclosing function names from outermost to innermost) and the entry's ordinal inside that scope in source order. For example `call-dd960bce44f113ed`. A function scope is never empty and never holds a blank name, however it is made: `Scope::function` and the JSON reader both turn an empty chain into `module` and a blank name into `<anonymous>`, and the chain type (`FunctionPath`) has no other constructor, so top-level code can never hash to two ids. Why these inputs:

- No line number, so a call that moves down five lines keeps its id. The ordinal keeps two calls in one function apart.
- The function name is in it, so a renamed function gives its calls new ids, and so does moving a call to another function or file. Keeping ids across a rename needs fuzzy matching that can silently merge two real call sites (the agent default on #457, accepted by the owner on 2026-11-27).
- No absolute path, no machine, no time and no hash map order. `RepoPath` normalizes the path and refuses an absolute path or a `..` segment, and `RepoPath::relative_to` strips the checkout folder, so the same repository under two folders gives the same ids.
- No repository name, because a repository label can be a local folder. An id is unique within one repository's map; across repositories the key is the pair.

Functions with no name. Express-style files register many anonymous handlers side by side, and if they shared one anonymous scope a handler added above would shift the id of every call below it. So an anonymous function passed as an argument to a call is named by that call (`Scope::callback_segment`): the callee as written with its white space dropped, plus the call's first string literal argument in double quotes, cut at 64 characters (`app.get("/chat")`), or `()` when it has none (`app.use()`). A function that is neither named nor passed to a call is `<anonymous>`. Two siblings with the same name share the scope and fall back to the ordinal.

What still changes an id on purpose: reordering two calls in one function swaps their ids. A new call above an existing one in the same function shifts the existing one's ordinal. Changing a handler's route or method gives its calls new ids, like a rename. Any change to the inputs bumps `IDENTITY_VERSION`, which every map records, so a later delta compares ids only between maps of the same version (`AiInventory::ids_comparable_with`). `the_identity_rule_is_pinned` holds the rule to a value computed outside Rust.

**Versions.** Every map records `schema_version` (its JSON shape) and `identity_version` (the id rule). Adding a fact with a default needs no bump; renaming or removing a field, changing a field's type, adding a field with no default or adding an enum value bumps `SCHEMA_VERSION`. Reading a map (`AiInventory::from_json`, or any serde reader, through `#[serde(try_from)]`) refuses one written with a newer schema or identity version than the build knows, and one holding a "pending" id (an entry the build never assigned). An older map loads. Both versions are still 1: the shape and the id rule settled before anything read a map.

**Determinism.** `AiInventory::build` sorts entries by file, then line, then column (then by content, for two entries at one position), assigns the ordinals and ids and then sorts and de-duplicates every list inside each entry. Building the same input twice, or in any order, gives byte-identical JSON (`to_json`).

**Registration slots.** `ai_app/registry.rs` holds two traits and two slot lists. An `AiExtractor` has `locate` (adds call sites and stores to `Found` before ids exist) and `enrich` (fills sections of the built map; it cannot add or remove entries, and `build_map` returns `MapBuildError::EntriesChanged` if an extractor replaced or reordered entries, so no id or location changes after the build). An `AiMapCheck` has `rule_ids` and `check(map, repo)`, which returns an `AiCheckReport`: `violations` (the usual `ArchViolation`, with the lines cited) and `coverage_notes` (the rule, the entry and the reason the map does not settle the question). `build_map` runs every extractor's `locate`, builds the map, then runs every `enrich`; `run_checks` runs the checks and sorts their results. Each extractor and check lives in its own file under `ai_app/extractors/` or `ai_app/checks/` with one function, `register`, returning `None` until its story fills it. The files and their slot lines (`EXTRACTOR_SLOTS`, `CHECK_SLOTS`) already exist for the thin slice: extractors #458, #459, #460, #461 and #724 (the call-site extractor first), and checks #371, #374, #375, #381, #382, #726, #727 and #729 (item 1). A story edits only its own file. A test fails when a file has no slot or a slot has no file.

**The keyed sample app.** `crates/checks/tests/fixtures/acme-ai-sample/` is the made-up app every AI extractor and rule plants its cases in. Its key is one TOML file per planted case under `planted/` (id, issue, rule id for a rule case, file, a marker comment on the planted line and what the inspection must produce), so stories never edit the same file. `ai_app/sample_tests.rs` checks every key file reads and every marker appears exactly once in its file. The first case is #723's `edge-function-provider-fetch` (`supabase/functions/greeting/index.ts`, a Supabase edge function that calls a model API over plain HTTP); `the_sample_apps_edge_function_arms_ai_app_by_its_provider_call` in the server holds stack detection to it.

## 6s. Fix states (#404)

**What it is.** `camerata_app_core::fix_state` is the one place a Fix's state comes from: `fix_state(findings, evidence)` returns the Fix's state, one state per finding, whether the repository had no test suite and the commit of any voided approval. `family_state(&[FixState])` gives a Family's state from its Fixes. Both are pure: they produce no evidence (tests #405, re-check and new problems #406, the owner's decision #407, delivery #408 to #411) and store nothing. Callers gather the evidence and call them every time. The state is computed, never stored, never set by hand or by an agent and never accepted from a request: `FixState` derives `Serialize` but not `Deserialize`, and a `compile_fail` doctest holds that.

**The states.** Not requested (scope excluded, #672), To do, Building, Stopped (with the run's reason), Still open, Could not verify (naming every reason: AI review incomplete, rules changed, repository not re-checked, tests could not run, no suite and not acknowledged; also the owner's mark, with the owner's reason), Claimed fixed (naming what holds it back), Awaiting approval, Approved not verified (owner ruling A3), Verified fixed, Delivered and Merged. Delivered and Merged carry `verified`, whether the delivered commit was verified fixed. `FixState::counts_as_fixed` is true only for Verified fixed and for Delivered or Merged after it: Approved not verified, and anything delivered without verification, never counts as fixed.

**How a state is decided.** The first step that applies decides.

1. Scope excluded: Not requested.
2. The run: not started is To do, running is Building, stopped is Stopped. Only a run that ended in a commit goes on; that commit is the current commit.
3. Every piece of evidence (re-check, test run, review, search for new problems, owner decision, delivery) counts only when it names the current commit. Evidence for another commit is out of date and counts as missing (#407). An empty commit id never matches.
4. A finding the re-check still reports, at its own path or at a new one, makes the Fix Still open. A rename is not a fix.
5. A known failure (a test newly failing against the baseline, a review that sent the change back, a new problem in a changed file) makes it Claimed fixed, naming the failure and anything else missing. The change goes back to the builder; that is not a question of whether it could be verified.
6. An approval without verification for the current commit: Approved not verified. Later evidence does not turn it into Verified fixed; the owner approves again.
7. The owner's **Mark could not verify** on the current commit: Could not verify, naming the evidence reasons that apply and then the owner's reason.
8. Evidence that came back but cannot settle the question: Could not verify, naming every reason.
9. Evidence not there yet for the current commit: Claimed fixed, naming what is missing.
10. Everything present and good: Awaiting approval with no approval, Verified fixed with an approval of the current commit.
11. A delivery of the current commit overrides steps 4 to 10: Delivered, or Merged once the client merged it. A delivery is a fact the function reports, not one it allows: the guarded push (#408) refuses a commit without a current approval, and a Fix delivered without one reads Delivered, not verified. The override holds even when findings are still open or a failure is known: a delivery of the current commit then reads Delivered, not verified, and ranks above Still open in the Family order. It never counts as fixed, but the state alone does not say a finding is still open, so the delivery record (#410) must read the per-finding breakdown, not only the state.

"Everything good" means every finding resolved by a re-check of the current commit, with the AI review finished and the rule selection unchanged; the client's tests ran on the current commit with no new failure against the baseline, or the repository has no suite and the owner acknowledged that; the adversarial review passed the current commit; the search for new problems ran on the current commit and found none. An unfinished AI review or a changed rule selection names its reason even when every finding reads resolved, because the search for new problems in the changed files ran under the same conditions. A Fix with no findings never passes the re-check, so an empty list never reads as "all resolved".

**The void approval rule (#407).** An approval names a commit. An approval of either kind for a commit other than the current one is void: on otherwise good evidence the Fix falls back to Claimed fixed with the hold `approval_void`. `FixStateReport::voided_approval` carries the voided commit whatever the state, so the approval pane can say "The approval was for commit <short>. A later commit voided it." even when the Fix is Could not verify. An owner's mark for an earlier commit no longer applies either.

**The no-suite rule (Part B ruling).** A repository with no test suite may reach Verified fixed on the re-check and the review alone when the owner acknowledged it. `FixStateReport::no_test_suite` is then true (it is set from the test evidence whatever the state), so the pull request text and the record can say the change was not tested. With no acknowledgement the Fix is Could not verify.

**Per finding.** Each finding gets its own state from the re-check of the current commit: resolved, still open, moved (with the new path), not re-checked, AI review incomplete, rules changed or no re-check yet. A Fix that closed two of three findings says which two closed; it is Still open when the third is still reported and Could not verify when the third was not re-checked. When a re-check record lists a fingerprint twice, the known-bad entry wins (moved, then still open, then not re-checked, then resolved). A fingerprint the record does not mention is not re-checked: absence proves nothing. A finding listed resolved reads resolved even when the AI review did not finish (it is gone); the unfinished review is named on the Fix, which is then Could not verify. The re-check record does not say whether a finding was kept out by an uncovered repository or by the unfinished AI review, so when the AI review did not finish every not-re-checked finding is named AI review incomplete.

**Family state and why this order.** The least advanced Fix decides, by this order from least to most advanced: Stopped, To do, Building, Still open, Claimed fixed with a known failure, Could not verify, Claimed fixed (only missing evidence), Awaiting approval, Approved not verified, Delivered (not verified), Merged (not verified), Verified fixed, Delivered (verified), Merged (verified), Not requested.

- Stopped decides first: the run needs the owner before anything else moves.
- Still open and a known failure are known to be wrong and go back to the builder, so they sit below Could not verify (the owner has to rerun or decide). All three sit below a Claimed fixed that only waits for evidence, which may still become verified on its own. A known failure is never hidden behind a Fix that is only missing evidence.
- Every state that does not count as fixed ranks below every state that does, so a Family counts as fixed only when every requested Fix in it does. That is why Delivered and Merged without verification rank below Verified fixed.
- Not requested ranks last, so it never decides a Family that holds requested work. A Family of only excluded Fixes is Not requested.
- Among Fixes of the same rank the first one decides. An empty Family has no state (`None`).
- A Family is built, approved and delivered as one commit, so its Fixes share their run, approval and delivery. Mixed delivery states inside one Family come only from inconsistent input; the order then reports the verification gap first.

The owner is asked to confirm this order on the pull request.

**Tests.** `fix_state_tests.rs` holds one row per rule (every acceptance criterion of #404 is at least one row), the per-finding breakdown, the voided approval and the output shape. `fix_state_sweep_tests.rs` walks every combination of the evidence enums for a Fix of two findings (over 7,000,000 inputs): nothing counts as fixed without a passing re-check of every finding and the rest of the evidence for the current commit, an owner decision without verification never counts as fixed and full evidence with a current approval is always Verified fixed. It also checks `family_state` over every pair of states, and that a Family counts as fixed only when every requested Fix does.

## 6t. Fix families: the planner (#668)

**What it is.** A Family is one unit of fix work: one branch from the client's base and one pull request that merges on its own, whichever Family merges first (the no-cascade requirement on #409). Each Fix stays its own row; the Family is what runs, gets approved and is delivered. `crates/app-core/src/fix_family.rs` holds the pure planner, `plan_families`: it groups the included Fixes into Families with no I/O, no clock and no model call. The lead coordinator owns the plan (owner direction on #668, 2026-11-30); the planner is its mechanical check and its first prediction. It is not wired in yet: the Confirm scope story (#672) calls it.

**Input.** One `FixInput` per included Fix: its id, its package order, its repository, the files its findings live in (the mechanical prediction) and, for a dependency upgrade, its package manager. Plus `SharedFiles`: per repository, the files many Fixes may each add an entry to (a changelog, an index, a registry). The caller names them; there is no default list yet. **Refused input.** The same Fix id given twice is refused (`PlanError::DuplicateFix`), and so are an upgrade with a blank package manager (`PlanError::BlankPackageManager`) and a Fix with a predicted file that leaves the repository (`PlanError::PathOutsideRepository`: a path that still starts with `..` after clean-up, such as `../other/src/a.ts`). Each error names the smallest such Fix id, so it does not depend on the input order. A shared file that leaves its repository is refused too (`PlanError::SharedFileOutsideRepository`, the first by repository then path). A path outside the repository could name a file of another repository of the same engagement, so it never enters a write scope.

**The rules.**

- Fixes that touch the same file of the same repository are one Family, transitively: A and B share one file, B and C another, so A, B and C are one Family.
- A Fix that shares no file with another is a Family of its own.
- Families never cross repositories. The same path in two repositories is two files.
- Dependency upgrades of one package manager in one repository share its lockfile, so they are one Family even when their predicted files do not overlap. Different package managers, or different repositories, do not join on that ground. The lockfile is in the write scope only when it is in the predicted files, so the caller lists an upgrade's manifest and lockfile among them.
- A shared file is not a join reason. It gets exactly one owning Family, which carries every entry for it; the other Families that touch it do not write it.

**The shared-file owner.** Of the Families that touch a shared file, the owner is the one whose first Fix comes latest in the package order (ties broken by repository, then Fix id). Because the owner and the merge order use the same key (a Family's first Fix), the owner merges after every Family that touches its file, other owners included, so it can carry every entry; the pair check and the coordinator may rely on this. An owner is always a Family of real Fixes: the planner never makes a Family that holds only shared files. A Fix whose predicted files are all shared, in a Family that owns none of them, has an empty write scope and the plan shows it as is. Both choices are open product points on the pull request.

**Output.** A `FamilyPlan`: the Families in merge order and, for every shared file a Fix touches, its owner and the Fixes whose entries it carries. Each `Family` has an id in merge order (`F-1`, `F-2`), its repository, its Fix ids in package order, its write scope (`writes`: its own files plus the shared files it `owns`), its reasons (`why_joined`: one per file two or more of its Fixes edit, then one per package manager two or more of them upgrade; `JoinReason::text` reads "both edit src/cart.ts" or "both upgrade npm dependencies (one lockfile)") and its `merge_order`. The merge order is every Family that owns no shared file, then every owning Family; within each part, by the package order of the Family's first Fix.

**Determinism.** The input is sorted (package order, repository, Fix id) before anything is grouped, and every list in the output is sorted, so the same Fixes in any order give the same plan. Paths are compared after a light clean-up (`normalize_path`: a backslash becomes a slash, empty and `.` segments are dropped, `..` removes the segment before it and a path that still starts with `..` is refused), because a missed overlap is the failure that leads to a merge cascade. Case is kept, as on a case-sensitive checkout. Shared files and package manager names read from JSON go through the same clean-up. `fix_family_tests.rs` shuffles the input and sweeps 500 generated inputs for the invariants: every Fix in exactly one Family, no Family across repositories, Fixes in package order, the merge order, each write scope exactly its own files plus what it owns, no two write scopes overlapping, every reason true and the only thing joining a Family and one owner per touched shared file, the latest touching Family.

**What comes later.** The coordinator (#670) improves the prediction, joins Families whose real diffs overlap and splits a Family into a "lands after" pair. The pair check (#669) proves every pair of pull requests merges in either order. The write jail (acceptance criterion 3 of #668, on the governed run engine #658 and the admission check #664) refuses a write outside the Family's write scope and sends the Fix back to the coordinator to re-plan. Branch names, storage and the Family rows in the Fixes view (#399) are later stories too.

## 6u. Model call sites and model ids (#458)

**What it is.** The deterministic extractor that answers "which models does this product call" from the code alone: every call to a model SDK in JavaScript, TypeScript and Python, with its library, provider, operation and model id. It builds the call sites of the AI surface map (6r) and leaves every other section "not extracted" for the stories that fill it. It lives in `crates/checks/src/model_calls/`, a module of its own so the `ai_app/` folder that other AI stories edit stays untouched. `model_call_inventory(repo, domain)` is the entry point, and with `AiAppDomain`, `ModelCallInventory`, `UnreadFile` and `MAX_MODEL_ID_CHARS` the whole public surface; the SDK table is crate-private. `ModelCallExtractor` implements the registry's `AiExtractor` and is crate-private (no registry-shaped API ships before the wire-up), and the wire-up must not use it yet: `Found` has no channel for unread files, so a file too deeply nested to read would disappear with no trace. Until `Found` carries unread files (#725), the wire-up (#835) goes through `model_call_inventory`. Not wired into the inspection yet.

**The gate and absence.** It runs only when the `ai-app` domain is armed: the caller passes `AiAppDomain::Armed` or `NotArmed`, the decision stack detection made (#370), rather than the extractor deciding again. Not armed returns `None`: a repository with no AI library has no inventory, not an empty section. Armed with no call site gives an empty map.

**What counts as a call.** It reads syntax trees (the tree-sitter grammars the highlighter and the extractor layer use), so a comment or a string that names an SDK is never a call, and it skips test code (`extract::paths::is_test_path`), vendored and built code (`node_modules/`, `dist/`, `build/`, `.next/`, `vendor/`, `site-packages/`, virtual environments, `*.min.js`, `*.d.ts`). Imports are resolved first (ES imports, `require`, dynamic `import()`, `npm:`, `jsr:` and CDN specifiers with versions dropped; Python `import` and `from ... import`). A call is then one of: a method on a client the file constructs (`new OpenAI()`, `anthropic.Anthropic()`, a class field, `self.client`, `with Mistral() as m`), on an inline construction or on a module that is itself a client (Python `openai.chat.completions.create`); a constructor or function of the SDK that names a model itself (`new ChatOpenAI(...)`, `generateText(...)`, `GenerativeModel(...)`, `init_chat_model(...)`); or a table method of two segments or more whose client is made in another file, when the call names a model. That last kind names the library by the call's shape (every library that has it, sorted: `@mistralai/mistralai or openai`; a JavaScript `messages.create` names every `@anthropic-ai/` package that carries it, the main SDK and the cloud packages, since the cloud clients carry the same resources) and says the provider is not determined. A client stored in a local variable is that client only inside its function, so two functions that each make a `client` of a different SDK do not hide each other's calls. An assignment with no declaration (`client = new Anthropic()` after `let client = new OpenAI()`) belongs to the nearest function that declares the name, else to the whole file; a Python name a function declares `global` is the module's variable, visible in the whole file. When one variable holds clients of more than one SDK at the same scope (`if a: client = OpenAI() else: client = Anthropic()`, or `let client` set in two branches), every one of them is kept: the call is listed when any of them has the method, the entry names each library that has it and the provider is not determined ("the variable holds clients of more than one SDK"). In Python, `with_raw_response` and `with_streaming_response` between a resource and its method (`client.chat.completions.with_raw_response.create(...)`) are read through, since they return the same call's raw or streamed response. When the variable holds an SDK client in one branch and an imported class that is not one in another, the provider is not determined ("the variable may hold an SDK client or another object"). A receiver constructed from an imported class that is not an SDK client (a messaging client's `messages.create`) is never read as a model call. A class imported from a module a table row lists, or in JavaScript from the npm scope of a listed package (`@anthropic-ai/`), is not known to be a non-client: the next cloud class an SDK adds stays open to the shape rule, with the provider not determined.

**The table.** `model_calls/table.rs` is the one list of SDK shapes: OpenAI, Anthropic (with its clients for Amazon Bedrock, Google Vertex AI and the other cloud classes the Python package exports, and the JavaScript `@anthropic-ai/bedrock-sdk` (with its `AnthropicBedrockMantle`), `vertex-sdk`, `aws-sdk`, `foundry-sdk` and `google-cloud-sdk` packages), Mistral, Google Gen AI and the older Generative AI SDK, the Vercel AI SDK with its provider packages, LlamaIndex and the LangChain model wrappers with `init_chat_model` and LangChain's provider keys, each in each language it ships. Each row names its client classes, the methods that call a model, the constructors and functions that name one, where the model id sits and how it was checked: the public reference read and the date (2026-12-06; the rows the round 1 review named were read again on 2026-12-07, each from its own package page), with any further page read for a name the main page does not show (`also`), or, for the few rows whose page could not be read (the deprecated Google JavaScript SDK, LlamaIndex.TS, some LangChain and LlamaIndex partner packages), the reason. Not in it: image, audio and moderation endpoints (the map's operations are generation, embedding and agent runs; #836 adds them), Anthropic's `messages.batches.create` (the model sits in each request's `params`), OpenAI's older `beta.chat.completions.runTools` (the current helpers page names only `chat.completions.runTools`, which is in it) and plain HTTP calls with no SDK (#723). The older Google SDKs make a model object first, so `getGenerativeModel` is the call site with the operation not determined.

**The provider.** The SDK's own, lowercase. For the Vercel AI SDK it comes from the provider function in the model value (`anthropic("...")`, `openai.embedding("...")`, a `createOpenAI` provider); a gateway string (`"anthropic/..."`) leaves it not determined. For a Vercel provider package outside the table (`@ai-sdk/azure`, a `createAmazonBedrock` provider) the provider and the model id are not determined, and the reason names the package. For `init_chat_model` it is the `model_provider` keyword (read as LangChain reads it: `-` as `_`, lowercase) or else the `key:` prefix of the model id, each only when it is a key of LangChain's provider list, a table row with its check date: `openai`, `anthropic`, `google_genai` and `mistralai` map to the table's `openai`, `anthropic`, `google` and `mistral`. Any other listed key (`groq`, `azure_openai`, `bedrock`) leaves the provider not determined with the key named, and a prefix outside the list (`ft:...`, `llama3:8b`) is not a provider at all. A hosted client (`AzureOpenAI`, `AnthropicBedrock`, `AnthropicVertex` and the other Anthropic cloud classes) or a client with its own base URL (`baseURL`, `base_url`) leaves it not determined with the reason.

**The model id.** Exactly one of the four `ModelId` cases: a string literal (a template string without substitutions counts); a module-level constant in the same file, or a property of a module-level constant object, dict or class, with its name (`SUMMARY_MODEL`, `CONFIG.models.chat`, `SETTINGS["chat_model"]`; when one constant refers to another, the one that holds the value), up to 8 constants deep (a key written twice in a constant object or dict gives the last one, as the language does, and a spread or `**` after it makes the value not determined, since it can replace it); the default of an environment lookup with the variable's name (`process.env.X ?? "..."`, `process.env["X"] || "..."`, `import.meta.env`, `Bun.env`, `Deno.env.get("X") ?? "..."`, `os.getenv("X", "...")`, `os.environ.get("X") or "..."`), also through a constant; or not determined, with a plain reason: a parameter (naming the function), an import (naming the module, not followed), an environment variable with no default, a variable set inside the function, a module variable that is not a constant or a Python name written twice, a constant object or dict the file writes into at the model's key, a template string with substitutions, a value computed at runtime, a request built outside the call (an options identifier that is not a module constant, including a parameter that shadows one, a spread with no model key or a spread after it, which can replace it) or no model named at all, where the library's default applies. A Python name counts every write at module scope, a `from x import *` (which can rebind any name), inside `if`, `try`, `with`, `for` and `while` blocks too, through `global` in a function, as a tuple, `for` or `with` target and as an import of the same name. A write into a constant's keys counts anywhere in the file unless a parameter or local shadows the name there: `CONFIG.model = ...`, `CONFIG["models"] = ...`, `delete`, `Object.assign` and `Reflect.set` in JavaScript, `SETTINGS["k"] = ...`, `Config.MODEL = ...`, `del`, `update`, `setdefault`, `pop`, `setattr` and `delattr` in Python, each also when it writes a key that holds the model id or one inside it. A class attribute also written inside a block of the class body or through `cls.MODEL = ...` in a method is not settled. A literal longer than 128 characters or shaped like a key or token is never copied.

**Fail closed.** A file nested deeper than the walkers accept (400 levels) is not silently dropped: `ModelCallInventory::unread` names it with the reason, for the coverage statement (#725). Files are read in parallel; a reader that stops unexpectedly names every file in its group as unread. The registry's `AiExtractor` has no channel for unread files, which is why the wire-up goes through `model_call_inventory` (above).

**Out of scope.** Following imports into other files (the default on #458's open question: "not determined" is shown, because following imports is where deterministic extraction turns into guessing), plain HTTP calls to a provider with no SDK (#723 owns them; the sample test names its key `edge-function-provider-fetch` as a known gap, so it cannot pass silently), the script blocks of `.vue`, `.svelte` and `.astro` files, Jupyter notebook cells, other languages and the runtime a call runs in (`context.runtime`, which the browser rule's runtime decision fills once #371 lands).

**Planted cases.** In the sample app: `js-service/` (a literal, a constant, an environment default through the Vercel AI SDK, a parameter and an import) and `py-service/` (a literal, a constant, an environment default, an import and two SDKs in one file), each with its key file under `planted/` (issue 458), plus twins with no key file (`js-service/src/mentions-only.js`, the settings files and `py-service/tests/test_reply.py`). `acme-no-ai-sample/` is a made-up app with no AI library and look-alike calls, for the absent case. `model_calls/tests/` runs everything through the entry point: a positive case and a negative twin per SDK and language, the six acceptance criteria, the two-SDK case, the edges, the round 1 review findings (`review_clients.rs`, `review_values.rs`), the round 2 review findings (`review_round3.rs`), the mutation kills (`mutation_kills.rs`, `mutation_kills_round2.rs`, which also reads every table row by a call) and the planted cases (armed by the same `camerata-ai-detect` stack detection runs).

## 6u2. Fix work counts (#412)

**What it is.** `crates/server/src/fix_work_counts.rs`: `fix_work_counts(&FixWorkInput)` computes every number about the Fix work in one pure call, so the engagement strip, the Findings view, the pull request text and the fix record (#399, #410, #413) read the same numbers and cannot disagree. It reads no file, stores nothing and makes no model call. `FixWorkCounts` is the one counts object of the Fix work; the name `FixCounts` stays with the package's own Fix counts in `report_export/counts.rs`.

**The unit.** A finding is a place with a problem in the sealed package: one of `problems.total` of the package's counts object, never a row. `FindingKey` holds the site key of the row that heads the place; an error names the finding by the Row id the package prints for that row (`FindingKey::printed_id`), and each `per_finding` entry carries that Row id (`row_id`) and never the raw site key, which is not serialised. A place beside a ruled-out row (`problems.beside_ruled_out`) has no row of its own and so no Row id: the function refuses a package with one, as the release gate already does.

**Inputs.** The sealed package's own `ReportCounts` (the before counts are a copy of it, never a recount); every sealed finding with its severity and sealed class (`FixClass`); the engagement's Fixes, each with the findings it holds and its state from `fix_state` (#404, section 6s; an excluded Fix is Not requested, so scope enters through the state); the owner's Fix-time decisions per finding (#403): accepted by the client, ruled out or "Fix it" on a finding that needs a decision, with the client person when the owner recorded one. The sealed findings must match the sealed counts (the total, the four classes and the four severity tiers), or the function refuses: the list and the counts would describe two different packages. The adapter that builds the list (#399) builds it from the package's places with `review_tree::places_of`, one entry per place, never by hand from rows: a place with one held row and one row to act on at the same line is one finding that needs a decision.

**Where each finding is counted.** Exactly once, in the first that applies: held by a Fix, under the Fix's state (a finding that needs a decision only once "Fix it" is recorded for it); accepted or ruled out at Fix time; otherwise by its sealed class.

| Sealed class | In a Fix | Accepted or ruled out at Fix time | Neither |
|---|---|---|---|
| For action | the Fix's state | accepted or ruled out | error: missing |
| Accepted | the Fix's state | accepted or ruled out (counted at Fix time, once) | accepted, decided in the sealed inspection |
| Information only | the Fix's state | accepted or ruled out | not attempted: information only |
| Needs a decision | the Fix's state with "Fix it" recorded, otherwise awaiting a decision | accepted or ruled out | not attempted: awaiting a decision |

A place that needs a decision is one where any row is held; its other rows can sit in a Fix of the plan. Without the owner's "Fix it" choice the place stays awaiting a decision even when that Fix reaches Verified, so no place counts as fixed with a row nobody decided.

**A place held by more than one Fix.** The package's Fix plan can list one place under two Fixes (`FixShare`). The caller passes each Fix's real membership; the function counts the place once, under the least advanced Fix that holds it, in the #404 order (`family_state`: Not requested never decides while a requested Fix holds the place, and among Fixes of the same rank the first listed decides). The place counts as fixed only when every Fix that holds it counts as fixed, so a place shared by a Verified Fix and a To do Fix is To do, and one shared by a Verified Fix and a Not requested Fix is under Verified but not fixed (`fixed: false` on its entry, not in `findings_fixed`). `per_fix` gives each Fix both numbers: `findings`, the places counted under it, and `held`, every place it lists, so a Fix that shares a place shows it in `held` only.

**States.** Nine counts, over Fixes (`fixes`) and over the findings counted under them (`findings`):

| Fix state (#404) | Counted as |
|---|---|
| Not requested | Not requested, on its own |
| To do, Stopped | To do (a stopped Family is back to "Ready to run", #401) |
| Building; Claimed fixed with evidence missing | Building |
| Claimed fixed with a known failure (tests newly failing, review sent back, new problems) | Still open |
| Still open | Still open |
| Could not verify | Could not verify |
| Approved not verified | Could not verify, never Verified (A3); also in `approved_not_verified` |
| Awaiting approval | Awaiting approval |
| Verified fixed | Verified |
| Delivered, verified or not | Delivered; not verified also in `delivered_not_verified` |
| Merged, verified or not | Merged; not verified also in `merged_not_verified` |

Delivered and Merged keep a separate not-verified count (`delivered_not_verified`, `merged_not_verified`), and every screen that prints Delivered or Merged prints it as "<n> delivered, not verified yet" (or "<n> merged, not verified yet") (#399, #413; ruled by the PO on #412). The words come from one place, `StateCounts::not_verified_lines` on the constants `DELIVERED_NOT_VERIFIED` and `MERGED_NOT_VERIFIED`, so both screens print the same sentence. `findings_fixed` counts the findings every Fix of which counts as fixed (`FixState::counts_as_fixed`). Accepted carries when it was decided (`in_sealed_inspection`, `at_fix_time`); ruled out is a plain count, since a ruled-out row is never a problem of the sealed package and so every ruled-out finding was decided at Fix time; per finding, both carry the client person who decided when the owner recorded one; not attempted carries why (information only, awaiting a decision). `per_finding` lists every sealed finding in the package's order with its Row id and where it is counted; `per_fix` lists every Fix with its state, whether it counts as fixed, the findings counted under it, the findings it holds and the severity tiers of those counted. The strip's seven numbers come from `fixes.strip()`: To do, Building, Awaiting approval, Verified, Delivered, Merged, Not requested. The strip (#399) counts Fixes and also shows Could not verify and Still open whenever they are not zero, so it adds up to the number of Fixes.

**The identity.** The nine finding states plus accepted, ruled out and not attempted equal the sealed `problems.total`, and the nine Fix states equal the number of Fixes. `FixWorkCounts::check` (`adds_up` is `check().is_ok()`) checks every part against `per_finding` and `per_fix`: every total and sub-count (accepted, ruled out, not attempted, findings fixed); each of the nine states over findings and over Fixes, one by one, so a count cannot move between two states; each `per_fix` row (its state, whether it counts as fixed, which only Verified, Delivered or Merged can and Verified always does, its finding count, its severities and that it holds at least the findings counted under it); each finding counted under a Fix (the Fix has a row, the finding has the Fix's state and is marked fixed only under a Fix that counts as fixed); the findings' severity tiers against the sealed tiers; Delivered and Merged not verified exactly and Approved not verified no larger than Could not verify. They hold by construction once the input is accepted, and the function checks them again before it returns, in every build: a broken part is a `CountsError` (`DoesNotAddUp` or `StateDoesNotAddUp` with the counted and the expected number, `MoreThanItsWhole`, `FixRowWrong` naming the Fix, `FindingWrong` naming the finding), never an `Ok` with numbers that do not add up. Every refusal returns nothing counted and its text starts with "Counts do not add up. Export is blocked." and names the finding:

- missing: a finding for action in no Fix and with no decision;
- counted twice, naming both places: a finding twice in one Fix; in a Fix and accepted or ruled out at Fix time; decided twice (including "Fix it" and another decision);
- chosen to fix but in no Fix: a "Fix it" choice on a finding no Fix holds;
- chosen to fix without a decision to make: a "Fix it" choice on a finding the sealed inspection does not list as needing a decision (only such a finding has the choice, so a stray one points to a #403 bug);
- not in the sealed inspection: a finding a Fix or a decision names that the sealed package does not have;
- a sealed finding or a Fix listed twice;
- a sealed list that disagrees with the sealed counts (naming the count);
- a sealed package with places beside a ruled-out row.

**The caller's rule.** Each Fix is passed with the findings it holds now, shared places included. A finding the owner accepted or ruled out at Fix time (#403) leaves every Fix's list, and one the owner chose to fix joins one, with its "Fix it" choice passed as a decision. A Fix-time acceptance or ruling out of a finding a Fix still holds is refused as counted twice, never resolved silently in favour of either.

**Tests.** `fix_work_counts_tests.rs`: the made-up `acme-shop` engagement gives the strip "To do 4, Building 2, Awaiting approval 1, Verified 6, Delivered 3, Merged 2, Not requested 1" from one call and every other count; every Fix state maps to its count, with a known failure as Still open; a shared place counts under its least advanced Fix and is fixed only when every holder is; a finding that needs a decision counts under its Fix only with "Fix it"; the identity over every mix of three Fixes in every state, with a shared place, a held undecided place and each of the three decisions (10,125 runs); a tampered counts object fails `check` for every part, including a count moved between two states, each `per_fix` field, a finding's severity and a fixed mark moved to a To do finding, and `finish` returns the error; a sealed accepted finding also accepted at Fix time counts once, at Fix time; the not-verified lines use the ruled words; each refusal and its text; the Row id in the JSON and no raw key; the before counts equal `report_counts` of a made-up sealed report exactly, through the existing counts path.

## 6v. Scheduled inspections: the schedule record (#491)

**What it is.** One schedule per inspection project: when the project is re-inspected and whether that is paused. The record and its validation are pure (`crates/app-core/src/inspection_schedule.rs`); the store is `ScheduleStore` (`crates/server/src/schedules.rs`). Nothing is wired into the app yet: the Schedule panel (#500) and `camerata schedule set | show | pause | resume` sit on it later, once the spend limit setting (#673) and the key check (#505) exist to supply the live facts.

**Fields.** Exactly five: `kind` (`monthly`, `after_each_release` or `both`), `day` (1 to 28), `time` (local time, `"HH:MM"`), `release_tag_pattern` (only for the release kinds, `null` for monthly) and `paused`. The file wraps the record with a `version` (1). Both levels use `#[serde(deny_unknown_fields)]`, so the keys are a closed set: a file with any other key does not load.

**What it never holds.** No model, no rule, no spend figure and no secret. Models and rules come from the project settings at run time. The spend limit is the "Scheduled inspection spend limit" row of Settings, Limits (#673), which has no default. The API key stays in the keychain; the schedule only ever sees the key check's result (pass or one of three reasons), never the key.

**Refusals and their facts.** `validate_save` judges the operator's input against a `SaveFacts` value the caller gathers: whether the project has a released inspection (the #420 definition), whether the spend limit is set and the key check result. The checks run in this order and the first failure is returned; a refused save writes nothing:

| Check | Fact or field | Sentence |
|---|---|---|
| Released inspection | `has_released_inspection` | "A schedule needs a released inspection first. Release this project's inspection, then set the schedule." |
| Run kind | `kind` is a release kind | "Not saved: the release trigger is not available yet." (until #498) |
| Day | `day` outside 1 to 28 | "Not saved: pick a day from 1 to 28." |
| Spend limit | `spend_limit_set` | "Not saved: set the scheduled inspection spend limit first." |
| Key check | prompt needed | "Not saved: Camerata cannot read its API key without a keychain prompt." |
| Key check | no key stored | "Not saved: no API key is stored." |
| Key check | reader not installed | "Not saved: the key reader is not installed at its stable path." (provisional wording, open on the #491 PR) |

Resuming a paused schedule runs the same key check (`validate_resume`, through `check_key`) and nothing else. Pausing needs no check: it stops spend, it never starts it. Saving over a paused schedule keeps it paused, so an edit never restarts spend by itself.

**Next due time.** `next_due(record, now)` builds the routine scheduler's string `monthly day D HH:MM` and reuses `camerata_app_core::schedule::next_fire`: the next slot strictly after `now`, in local time. A paused schedule, a release-only schedule and a record that is not well formed have none. Deciding what is due, slot claims and catch-up are #492.

**Store and the malformed-file rule.** `<data_dir>/camerata/schedules/<project_id>.json`, the file name from `inspections::file_stem`. Writes go to a temp file in the same folder (its name carries the process id and a counter, since the app and the command line may both write) and are then renamed over the file. Within one process a lock serializes read-modify-write changes. Nothing is cached: every read goes to the file. A missing file is no schedule. A file that cannot be read, does not parse, carries an unknown key, has another version or holds a record that breaks a schedule rule (a day outside 1 to 28, a pattern on a monthly record, no pattern on a release record) is unreadable: it is logged as a warning (path and reason, never its text), the operator sees "The saved schedule could not be read. It is treated as no schedule. Set it again." and it is treated as no schedule, never as due. It is left in place until the schedule is set again, which replaces it. Pause and resume of an unreadable schedule change nothing.

## 6w. Schedule history (#493)

**What it is.** Every scheduled slot ends with exactly one recorded outcome, kept for the operator only, so a silent month looks different from a quiet one. The model is pure, in `crates/app-core/src/schedule_history.rs`; the file and the mapping from a run's result are in `crates/server/src/schedule_history.rs`; `camerata schedule history <project>` prints it (section 6i). The Schedule history view of the inspections table comes later (#419, #500).

**Slot and trigger.** A slot is one occurrence of a schedule: a calendar month written `YYYY-MM` for a monthly schedule, or a release tag for a release schedule (#498). On disk the kind is named (`{"month":"2026-11"}` or `{"release":"v1.4.0"}`), so a tag that looks like a month is never read as one. A slot is named by its date, never its instant. The trigger is Monthly, Release or Catch-up. There is no "run now": the attended Re-inspect button is the owner's "now". #492 reuses both types.

**The file.** `<data_dir>/camerata/schedule-history/<project_id>.jsonl`, one line per event:

```json
{"slot":{"month":"2026-11"},"trigger":"catch_up","at":"2026-11-03T09:05:00Z","event":"claimed","reason":"Claimed by the hourly check as the one catch-up."}
{"slot":{"month":"2026-11"},"trigger":"catch_up","at":"2026-11-03T10:40:00Z","run_id":"run-acme-shop-1103","event":"failed","reason":"Stopped by a provider outage. Not complete: 1 part did not run."}
```

`event` is `claimed` or an outcome. `run_id` is left out until a run exists. Times are UTC to the second and always passed in. Lines are only ever added: the file is opened to append, a line is written in one write and synced before the append returns. When the append created the file, the folder that holds it is synced too, and when it created the folder, so is the folder above it, so the first claim of a project survives a crash as well. When the file ends part way through a line (a write cut off by a crash), the next line starts on a line of its own, so it is not glued to the cut one. Reading keeps every line that reads; a line cut off part way is reported as torn wherever it sits (#492 round 2 ruling) and any other unreadable line as unreadable; blank lines are skipped. A cut line is a write that never finished: the last line with no line end that does not read, or a line whose JSON runs out before it closes, also when the rest of it is the zero bytes a crash can leave. A cut write never returned, so no run started from it. A caller that decides from the history (the due decision, #492) must refuse on an unreadable line, because it may have been a claim. A project with no file has an empty history; any other read failure is an error, never an empty history.

**Outcomes.** Running, Waiting for review, Signed off, Released, Nothing changed, Not run, Paused, Failed, Stopped at the spend limit, Stalled, Interrupted, Missed, Skipped and Dismissed (the words of the flow on #271). Every outcome but Running ends the run ("final for the run"). Four close the slot and nothing may follow them: Released, Nothing changed, Skipped and Dismissed. Not run and Missed do not close it: the flow on #271 offers **Run again** and **Skip this slot** on a Not run row (#496, #502) and **Dismiss** on a Missed item, whose reason goes to the history (#502). Four are complete (the run did all its work): Waiting for review, Signed off, Released and Nothing changed.

**Transitions.** A slot's outcome is its latest line. `transition` holds the table, and a test writes it out in full:

| From | May be followed by |
|---|---|
| no line | Claimed, Missed |
| Claimed | Running, Nothing changed, Not run, Failed, Interrupted |
| Running | Waiting for review, Nothing changed, Paused, Failed, Stopped at the spend limit, Stalled, Interrupted |
| Waiting for review | Signed off, Dismissed |
| Signed off | Signed off (again, after a row changed, #501), Released |
| Not run, Paused, Failed, Stopped at the spend limit, Stalled, Interrupted | Running (the resume or a new run), Skipped |
| Missed | Dismissed |
| Released, Nothing changed, Skipped, Dismissed | nothing |

A slot is claimed once. A walk over every path from a claim or a Missed record proves each reaches exactly one closing outcome. A line that breaks the table (a hand edit or a bug) is shown to the operator (`first_refusal`); the slot's outcome is still its latest line.

**The interrupted rule.** `check_claim`: a slot whose latest line is the claim or Running, and whose run is not live, was cut off. The check appends one Interrupted line at the time passed in and offers the run for resume. A claim with no run id has no run, so it is never live, and its line says no run was started. Nothing is started: the decision has no variant that starts a run, and once the Interrupted line is written the next check finds the slot settled. Liveness is the run store's: only a live process (`Liveness::Live`) counts; no lock and a stale lock are not live. The caller holds the check lock (#499), so no other check sits between a claim and its run's start.

**The run mapping.** `outcome_of_run(record, liveness, report)` gives the outcome and its reason sentence. It decides nothing about completeness itself: it reads `RunRecord::state` and the client export's complete-run check (`report_export::require_complete_run`), whose refusal carries the ledger's spend limit and outage flags.

| The run | Outcome |
|---|---|
| running, a live process | Running |
| running, no live process (not a recheck left running) | Interrupted |
| partial, the spend limit stopped it | Stopped at the spend limit |
| partial, a provider outage stopped it | Failed ("Stopped by a provider outage.") |
| partial, anything else | Failed ("Did not run to completion.") |
| every part done, held for the owner's decisions | Waiting for review |
| complete | Waiting for review |

Partial means the run store's state is incomplete or the check refuses the report; either one wins over the other's "complete". A spend limit stop during an outage is the spend limit stop, because no automatic resume may follow it (#504). An incomplete run with no report at hand is Failed with the run's own reasons, even when the spend limit stopped it: the run store does not record which stop it was. So the outcome alone never decides the #504 automatic resume: the resume decision reads the run's ledger, and a spend limit stop is never resumed automatically. A partial run can never map to a complete outcome: a test crosses every run status, liveness, held and reopened state with every kind of report and checks it; the mapping is mutation tested (docs/MUTATION_TESTING.md).

**Operator only.** The history is never part of a client file. The package is built from the inspection report alone, and `crates/server/src/release_gate/schedule_history_zip_tests.rs` pins it two ways. First, with `CAMERATA_DATA_DIR` pointed at a temp folder and a made-up history written through `ScheduleHistoryStore::in_data_dir` (where production would look), a released client zip holds no history file and no history line; a control plays the regression (a package that reads the history from the data folder) and the scan must find it. Second, no file of `release_gate` or `report_export` names `schedule_history`, `ScheduleHistoryStore` or `schedule-history`, the pin file excepted, with a planted file that proves the scan finds a name (`DATA_HANDLING.md`).

**Smoke test.** Set `CAMERATA_DATA_DIR` to an empty temporary folder, copy the made-up fixture `crates/cli/tests/schedule_history/acme-shop.jsonl` (three slots) into `<dir>/camerata/schedule-history/`, run `camerata schedule history acme-shop`, expect three rows newest first: 2026-11 Catch-up Failed, 2026-10 Monthly Missed, 2026-09 Monthly Released on 2026-09-05, each with its reason. "Claimed at" is UTC and says so; "Released on" is the local date (the fixture's release, 15:10 UTC, is 5 September in every zone from UTC-12 to UTC+8).

**Later.** The run-due command that writes the lines (#499), the Schedule history view (#419, #500) and the failure report (#504).

## 6x. When a schedule is due (#492)

**What it is.** One pure function decides whether a project's schedule is due, and a slot can start at most one paid run, ever: a trigger that fires twice is a doubled bill, and one that never fires is a missed month. The decision is `due(now, schedule, history, facts)` in `crates/app-core/src/schedule_due.rs`; the claim is `ScheduleHistoryStore::claim` in `crates/server/src/schedule_history.rs`. Nothing calls them yet: the run-due command and **Check now** (#499) do, and "Next:" in the Schedule panel (#500), the Trigger and Outcome columns of Schedule history (section 6w) and the not-due reasons of `camerata schedule show` read what they return.

**Slots are dates.** A monthly slot is the calendar month (`MonthSlot`, section 6w), never an instant. Its slot time is the record's day and local time in that month (`slot_time`); days are 1 to 28, so it exists in every month. `now` is the local wall-clock time, passed in; nothing here reads the clock or converts a zone. A daylight saving change or a clock correction can move `now` but cannot make a second slot: a month that has any line in the history is never due again, and neither is any month before the newest month in the history. When 01:30 happens twice in a night the second check finds the claim; when 02:30 never happens the first check after it finds the slot due, once.

**Inputs.** The schedule record (#491), the history (the lines that read, and the first unreadable line before the last one, from `ReadHistory::for_due`) and three facts the caller gathers: `counting_from` (when the schedule was saved or last resumed, local time), `reinspection_unreleased` (any re-inspection of the project running or a draft waiting for review, scheduled or started by hand) and the run store's liveness of a run id.

**The checks, in order.**

| Check | Result |
|---|---|
| The history has an unreadable line (not a torn one) | Refused: "Not decided: line N of the schedule history <file> cannot be read. It may have been a claim, so nothing is claimed for this project until that line is fixed." |
| The record is not well formed | Refused, with the schedule store's unreadable sentence |
| Paused | Not due: "Not due: the schedule is paused." Nothing is recorded as missed |
| No monthly part (after each release only) | Not due: "Not due: this schedule runs after each release, and the release trigger is not available yet." |
| No pending slot, and the newest recorded month's run stopped without finishing (not a bare claim) | Not due, that run offered for resume: "Not due: the scheduled run for <month> did not finish. It is offered for resume." |
| No pending slot, and the newest passed slot is in the history | Not due: "Not due: the <month> slot is already claimed.", with the next slot time |
| No pending slot otherwise | Not due: "Not due yet.", with the next slot time |
| Any re-inspection unreleased (the fact), or a scheduled slot whose latest line is Waiting for review or Signed off (or the claim or Running with a live run) | Not due: "Waiting: an earlier re-inspection is not released yet." |
| A scheduled slot whose run stopped without finishing: the claim or Running with no live run, or Interrupted, Failed, Stopped at the spend limit, Stalled or Paused | Not due, the newest such slot and its run offered for resume: "Not due: the scheduled run for <slot> did not finish. It is offered for resume." |
| One pending slot | Due, trigger Monthly |
| Several pending slots | Due, trigger Catch-up, for the newest; the older ones are returned as missed |

A pending slot is a month whose slot time is at or before `now`, after `counting_from` and after the newest month in the history. Waiting and unfinished only hold a slot that has come: before the slot time the reason is the earlier claim or the time. When the claimed month's own run stopped (Failed on 5 December, say), a check on 20 December reports that run for resume rather than "already claimed" (round 1 ruling); nothing is due either way. A bare claim with no run id stays "already claimed": another process may be starting its run right now, and the decision cannot tell. #499's resume re-checks under the lock before it offers one. Not run and Missed leave nothing to resume, so they do not hold the next slot; Released, Nothing changed, Skipped and Dismissed close theirs. A new schedule never runs or misses a slot from before it was saved, and a resumed one never records its paused months as missed, because only slot times after `counting_from` count.

**Catch-up and missed.** After several missed months (the Mac was off), one catch-up is due for the newest and the older ones are returned to be recorded as Missed, never run (#271 Part F). The one catch-up reads every change since the last released inspection, so nothing is skipped. `Due::lines` builds them with their reason sentences, in the order to write them: the Missed lines first, the claim last. The caller passes all of them to one claim below, then starts the run. The order matters even in one write: a crash can cut the write, and what reaches the disk is its start. Cut after the Missed lines, the claim is torn, so it is no claim and the next check finds the slot due again, as Monthly. With the claim first, a cut could leave the claim and lose the missed months for good, because no month before the newest is due again.

**The lock and the claim.** Every write to a history file, the plain append included, takes an exclusive lock on the file first (std `File::lock`, an advisory `flock` on macOS and Linux) and holds it until the write is synced. `claim` takes every line of one decision and claims them all or none (round 1 must-fix). Under that lock it reads the history again and writes the lines, in one write, only when none of their slots has a line and none of their months is older than the newest month in the history. Otherwise it writes nothing and returns the first taken slot's latest line ("already claimed") or the newest month ("superseded"). Two checks that both found a slot due, in one process or two, cannot both claim it, and two decisions that share a slot cannot both start a run: when A decides December due and pauses, B decides the January catch-up with December missed and A then claims December, B's Missed line for December finds A's claim, so B writes nothing and January is not claimed. A stale decision cannot claim a second month, and Missed lines written after their catch-up are refused rather than written late. The lines must be one decision in write order (at least one line, each slot once, the months oldest first and the claim last) and each must be the claim or Missed, the only lines that may open a slot; anything else is refused before the file is touched. The plain append refuses the claim and Missed, so a slot is opened only through the claim. An unreadable line refuses the claim too and nothing is written. A torn line is no claim wherever it sits (the crash came before any run started); the claim is written on a line of its own after it. The lines are synced before `claim` returns, so a run starts only after its claim is on disk.

**Rulings on the round 1 open questions.** First, a line cut off mid-write is torn wherever it sits and never started a run, so a line written after it no longer turns it into an unreadable line that blocks the schedule (section 6w, the reader). Second, the claimed month's stopped run shows as unfinished rather than "already claimed" (above). Third, a month held by Waiting or Unfinished until the next one came is still recorded as Missed with the catch-up, though checks did run; its sentence ("this slot passed without a run") stays true either way. Fourth, a schedule saved after this month's slot time waits for next month: only slot times after `counting_from` count, and saving needs a released inspection, so a run right after the save would repeat it.

**Tests.** The due decision's tests are split by topic, all with fixed clocks. `crates/app-core/src/schedule_due_tests.rs` holds the shared made-up data and the acceptance tables: due exactly once; any line keeps a slot from being due again; the write order; three missed months give one catch-up and two Missed; paused gives nothing. `schedule_due_clock_tests.rs`: the clock set back an hour, both daylight saving changes and a clock corrected back a month give no second run. `schedule_due_held_tests.rs`: the unreleased draft, the outcome table for an earlier slot, the claimed month's stopped run shown as unfinished and a bare claim left as claimed. `schedule_due_refusal_tests.rs`: the refusals, the kinds, the sentences and the slot time. `schedule_due_sweep_tests.rs`: a sweep over 200 generated lists of check times (set back, long gaps, runs ending four ways) asserting each slot gets exactly one first line and no month after the schedule began counting is left without a line. `crates/server/src/schedule_history_claim_tests.rs`: the claim once, a new store on the same folder, missed months in one claim, a superseded month, the first-line rule, the review's interleaving both ways round, any taken or superseded line refusing the whole decision, the write order rule, the plain append refusing the lines that open a slot, the unreadable line and a torn line wherever it sits. `crates/server/src/schedule_history_claim_race_tests.rs`: two and eight handles racing the claim through a barrier, two decisions for two months racing it, two processes (the test binary started twice through `camerata_test_env::offline_command`) racing it through a lock gate. Two more show that a claim and an append cannot finish while another handle holds the lock. No test reads the clock or sleeps; taking the lock out fails six of them. Both are mutation tested (docs/MUTATION_TESTING.md).

**Later.** The release trigger's tag lookup (#498), starting the run and the run-due command (#499), "Next:" in the panel (#500) and the health view (#505). Where #499 reads `counting_from` from is its choice; the schedule file's last change (save, pause or resume) is one candidate.

## 6y. The scheduler entry text (#794)

**What it is.** Ruling D1 runs scheduled inspections on the owner's Mac only, through one launchd entry plus catch-up on wake. `crates/app-core/src/launchd_entry.rs` holds the one pure function that builds that entry, `build_launchd_entry`. The install dialog, `camerata schedule print-launchd` (#499) and the drift check all show and compare the text it returns, so what the owner reads before clicking **Install** is byte for byte what gets written. The function reads no file, writes no file, spawns no process and never calls `launchctl`. Writing, registering, reading back, removing and drift detection are later parts of #794.

**Inputs and output.** It takes the absolute path of the `camerata` program, the check interval in minutes (`DEFAULT_CHECK_INTERVAL_MINUTES` is 60; the setting is #499's), Camerata's log folder and the owner's home folder. It returns the text and the file's full path, `<home>/Library/LaunchAgents/<LABEL>.plist`. The label is the public constant `LABEL`, `dev.camerata.schedule-run-due`, in the form the repository's own `scripts/launchd/` entry uses. The label is waiting on the owner's confirmation before the install part ships, because changing it later strands every installed entry under the old name.

**The keys, and why each.** The entry holds exactly the six keys in `ALLOWED_KEYS`:

- `Label`: names the entry, so launchd, the drift check and **Remove** find it.
- `ProgramArguments`: the absolute program path, then `schedule run-due`. No shell runs it, so nothing in it is expanded.
- `StartInterval`: the check interval in seconds (minutes times 60). launchd runs the check this often while the owner is logged in; a check that finds nothing due starts nothing.
- `RunAtLoad`: true, so a check runs whenever launchd loads the entry: at each login, and also right after **Install** registers it. A slot missed while the Mac was off is caught up then. The install dialog (a later part of #794) should say that installing starts one check at once.
- `StandardOutPath` and `StandardErrorPath`: one file, `schedule-run-due.log`, in Camerata's log folder, so a failed check leaves a reason the owner can read. Both point at the same file, as the repository's existing entry does.

**What it never holds.** No `EnvironmentVariables` and no `$` expansion: models and rules come from the project settings when the command runs, never from the entry. No `UserName`, `GroupName` or root key: a LaunchAgents entry runs as the logged-in owner, not as an administrator. No API key, no keychain service name and no client data. The template constant `TEMPLATE` holds no path of any machine; every path comes from the inputs. The home folder only places the file and is never written into the text.

**Input checks.** Each refusal is one plain sentence (`EntryError`): a program, log folder or home folder path that is not absolute, holds a `.` or `..` part or is only `/` (a home folder of `/` or `/Users/auditor/../..` would place the entry in the machine-wide `/Library/LaunchAgents`, and a program path with `..` reads like the app but runs elsewhere; the text is checked as well as the parsed parts, since parsing drops an interior `.`); an interval of 0; an interval longer than `MAX_CHECK_INTERVAL_MINUTES` (`u32::MAX / 60`, since launchd counts `StartInterval` in seconds as an unsigned 32-bit number); a path that is not UTF-8; a path holding a control character, an invisible formatting character (a direction override, a zero-width or soft character, the byte order mark), a line or paragraph separator or a Unicode noncharacter. XML 1.0 cannot hold most control characters or U+FFFE and U+FFFF even escaped and discourages the other noncharacters, and the others would make the path the owner reads in the dialog differ from the path launchd runs. A path that names a folder rather than a program is not caught here; the install part reads the disk and can.

**Escaping.** Every path is escaped for XML (`&`, `<`, `>`, `"` and `'`), so a folder named `R&D` is written as text, never as markup. The template is filled in one pass: a value is written once and never scanned again, so a path that happens to contain a placeholder name such as `__LOG_PATH__` is written as it is.

**Who installs it.** The command line never installs the entry (ruling D1 and #499: `camerata schedule print-launchd` only prints it). The only installer is the owner's click on **Install** in the app's Schedule health view, which a later part of #794 adds.

**Tests.** `crates/app-core/src/launchd_entry_tests.rs`: the golden text (`crates/app-core/tests/fixtures/launchd_entry_golden.plist`), the closed key set, no environment value, nothing key-shaped, no personal path in the template, the interval, the path checks, escaping, the one-pass fill and the entry path. None touches the file system or launchd.

## 6z. AI pattern rules and the browser rule (#371)

**What it is.** The `ai-app` rules the code settles on its own, today, without the AI surface map: a named switch in an SDK's options, a call shape, a keyword argument. They live in `crates/checks/src/ai_app/patterns/`, beside the map, and each is an ordinary `ArchChecker`. `patterns::checkers()` lists them, one line per rule, and `all_checkers()` takes that list whole, so a new pattern rule (#372, #373, #379, #383 next) adds its file and one line there and never edits `arch_checker.rs`. Like every checker, a pattern checker's findings count only where the repo selected its rule, and `ai-app` rules are listed for every repo and recommended where stack detection found an AI library (#370).

**The shared pieces.** `patterns::code::CodeView` reads a file through the syntax highlighter (`extract::highlight`): comments and string literals are masked out of `code` (same offsets, same lines), and the string literals are listed separately, so a rule matches code tokens only and a comment or a string that only mentions a switch never matches. A file the highlighter cannot read within its limits (time, line length and nesting depth) gives no view. `patterns::runtime` decides where a JavaScript or TypeScript file runs and answers with the map's own `Fact<Runtime>`: the `"use client"` and `"use server"` directives first; then server paths (Supabase and Netlify function folders are edge functions; `pages/api/`, `app/api/`, `route.*` under `app/`, any `server/` folder, a top-level `api/` folder and `*.server.*` files are server code); then browser paths (`pages/` outside `pages/api/`, and `src/components/` in a repo with no app router; in a repo with an app router, any `app/**/page.*` or `app/**/layout.*`, a `src/components/` file without `"use client"` is a server component unless a client component imports it, so its path decides nothing there); then imports, followed until nothing changes: a file left open that is imported only by browser files is browser code, and one imported only by server code is server code (imports from test files do not count). Anything else is not determined, with the reason. App router detection is repo-wide today: in a monorepo, one package's app router makes a sibling package's `src/components/` not determined (the safe direction, a `NotAssessed` row instead of a finding); scoping it per package is on #786. The call-site extractor (#458) fills `CallContext::runtime` from the same decision, and the model host test is `camerata_ai_detect::provider_host_in`, the one reviewed host table stack detection arms on, not a second list.

**`AI-APP-NO-BROWSER-PROVIDER-CALLS-1` (#371).** `BrowserProviderChecker` reports two cases, both at high severity. (1) `dangerouslyAllowBrowser` set to the literal `true` (colon or equals sign, name bare or quoted) in any file that is not server code: the OpenAI and Anthropic SDKs refuse browser use without it, so the switch is the code saying it will ship the key. (2) A `fetch` or axios call in browser code whose destination holds a string literal naming a model provider host and whose arguments hold an auth header (`Authorization`, `x-api-key`, `api-key` or `x-goog-api-key`). The destination is the first argument (unless it is an options object) or a `url` or `baseURL` option, so a provider URL in the body of a call to the app's own endpoint is not a host. An identifier among the arguments is followed one step to its same-file `const`, `let` or `var` initializer, and the finding is at the host literal's line, once per line. A call inside a `pages/` file's `getServerSideProps`, `getStaticProps` or `getStaticPaths` is server code and is skipped: for a `const`, `let` or `var` definition the whole initializer is server code (`CodeView::initializer_of`, which skips a type annotation, so a typed binding, a `satisfies` and a session wrapper call are covered), and for a `function` it is the body after the parameters and any return type (a `{` inside `<..>` or after `:`, `<`, `|`, `&` or `,` is a type literal). The same call in a file whose runtime is not determined is never a Defect, but it is not silent either: it is one `NotAssessed` row at the host line, carrying the reason the runtime is not determined, so the coverage statement shows the rule could not decide there instead of the rule reading as clean. A file worth reading (it names the switch or a provider host) that the highlighter cannot read within its limits is one `NotAssessed` row at line 1, unless it is server code. The checker never reports the key itself: a key from a public-prefixed variable is `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`'s, and when the switch's client takes it as its `apiKey` (bare, quoted or shorthand, directly or through a same-file binding) the switch's finding says that rule covers it instead of repeating it; a public variable in another option, such as a proxy `baseURL`, is not the key. Test code and vendored or built code are not read. The rule's sources (both SDK READMEs, OWASP LLM02:2025 and LLM10:2025, CWE-522) were confirmed against their published pages on 2026-12-06.

**On the map later.** The map slot `ai_app/checks/browser_provider.rs` (#371 in `CHECK_SLOTS`) stays empty: the map has no call sites until #458, and its `runtime` fact has no extractor yet, so a check over the map would report nothing today. When the wire-up story feeds the map, the browser rule can move onto it with the same runtime decision; until then the pattern checker answers the rule.

**Planted cases.** The sample app's `web/` folder is a made-up Next.js client: a client component with the switch (`ChatBox.tsx`), the switch with a `NEXT_PUBLIC_` key (`DemoChat.tsx`, one finding that points to the other rule), a client fetch to a model host with an `x-api-key` header (`QuickAsk.tsx`) and the twins: the switch only in a comment and a string, the same constructor in an app router route handler and in a `pages/api` route, a model host fetch with no auth header and a client call to the app's own `/api/chat`. `patterns/planted_tests.rs` runs every pattern checker over the sample app and holds each rule case in the key to it. It fails when a pattern rule has no planted finding or no twin and on any finding the key does not plant.

## 7. Persistence

Camerata is local-first. All state lives on the user's machine.

### Credential resolution (one rule)

`camerata_llm::credentials::resolve_credential(store, name)` is the single rule for the three
credentials the app saves (Anthropic key, OpenRouter key, GitHub token); `anthropic_api_key`,
`openrouter_api_key` and `github_token` are thin wrappers. The value saved in the credential
store (the OS keychain, written by the Settings UI) wins; the credential's env var
(`ANTHROPIC_API_KEY`, `OPENROUTER_API_KEY`, `CAMERATA_GITHUB_TOKEN`) is only a fallback (CI,
existing `.env` setups). Blank values count as absent. The env-var names are private to
`credentials.rs`, so only the resolver can name them (compiler-enforced). Resolution happens at
the moment a client is built, and nothing copies a credential into process env (the old startup
`set_var` hydration is gone), so a credential saved or replaced in the UI takes effect on the
next call with no restart.

Because a saved value beats the env var, there is a way to remove one:
`CredentialStore::delete` / `DELETE /api/credentials/:name` / the Remove button on a saved
credential row. `API_KEY_FIX_HINT`, the one shared "missing key" hint, states the precedence.

`KeyringCredentialStore` reads through a PROCESS-WIDE cache (`CachedCredentialStore`): the
Keychain is read once per credential on first use, `set` and `delete` write through and update
the cache, so later reads (including on handler threads) never touch the Keychain and macOS
prompts at most once per launch. A change made outside the app (Keychain Access) is seen on the
next launch.

#### Stable key reader (#574)

macOS ties a Keychain "Always Allow" to the exact hash of the binary that asks, and every
rebuilt `camerata` has a new hash, so the approval was lost on each build. The Anthropic key is
therefore read by a tiny separate program, `camerata-key-reader` (`crates/key-reader`, no
workspace dependencies, only `security-framework`). Its hash changes only when its own code
changes, so the approval is given once and survives engine rebuilds.

* The reader takes no arguments and reads one item, service `camerata`, account
  `anthropic_api_key`, through the Security framework (not `/usr/bin/security`). It writes the key
  to stdout; the engine (`crates/llm/src/key_reader.rs`) reads that pipe. The key is never in an
  env var, argument, file or log line (tests assert each).
* The engine looks for the reader at the stable install path
  `$HOME/.camerata/bin/camerata-key-reader` FIRST, then next to the running binary as a fallback
  (a copy beside each build's binary can have its own hash and so its own prompt; the stable
  path is one file for every build and worktree). It runs a reader only by absolute path, only
  when the file is owned by the current user and has no group or world write bit; otherwise it
  logs one line and treats it as missing. If none is usable it uses the direct keychain read it
  always had. Off macOS the reader is never used (Linux keeps its Secret Service read).
* Exit codes: 0 with the key on stdout; 2 "no such entry", which the engine treats as no key
  configured (nothing else is tried); 1 for anything else (locked, denied, cancelled). If the
  reader fails, prints nothing, prints 8192 bytes or more, or runs past `READER_TIMEOUT` (5
  seconds, then it is killed), the read fails closed: the direct read is NOT tried and the
  existing "no API key is configured" message results (an `ANTHROPIC_API_KEY` env fallback still
  applies). A failure is remembered for the life of the process, so later reads do not re-spawn
  the reader, wait again or raise the dialog again.
* `CAMERATA_NO_KEYCHAIN=1` disables all keychain access, the reader included (it is never run).
* Only the Anthropic key goes through the reader; the other credentials use the direct read.
* Install: `scripts/install-key-reader.sh` builds the reader and copies it to
  `$HOME/.camerata/bin/` (and any extra folders you name), skipping a copy whose SHA-256 is
  unchanged.
* The reader's hash stays put only while its build inputs do. It also changes on a Rust
  toolchain bump, a `security-framework` or lockfile bump, or a profile or `RUSTFLAGS` change,
  not only on an edit to `crates/key-reader`. The install script skips the copy when the built
  bytes equal the installed ones, but it cannot make a different build hash the same: after any
  of those changes the owner approves once more. Build the reader the same way each time
  (release, no extra flags).

Owner check by hand (one-time approval survives a rebuild; not run by the tests):

1. `scripts/install-key-reader.sh` (builds and installs the reader to `~/.camerata/bin`).
2. Approve it once by running the installed reader directly, NOT through the engine (the engine
   gives up after 5 seconds, and the dialog asks for your login password):
   `~/.camerata/bin/camerata-key-reader >/dev/null`, enter the password, choose Always Allow.
   Running it again must print nothing and return at once.
3. Rebuild the engine (`cargo build --release -p camerata`) and run a command that reads the key,
   for example the app or `camerata inspect` on a throwaway project. There must be no dialog.
   Running `scripts/install-key-reader.sh` again must print `unchanged:`.
4. Only a change to the reader's build (see above) asks again. A reader that is locked out or
   denied makes the run stop with "no API key is configured" instead of hanging.

The distribution build (#73) replaces this with a Developer ID signature, whose Team ID keeps
approvals stable for the shipped app.

The GitHub provider carries its token, so `ProviderCell` (the swappable provider slot in
`AppState`) is re-selected whenever the `github_token` credential is saved or deleted, and the
tracker poller reads the cell on every tick; a token saved after launch is used immediately.

Every model step builds its `Llm` through `AppState::llm_for_project(project)`: with a project
the PROJECT's `backend` decides (the same rule as the audit), with none `settings.chat_backend`
decides. `step_llm()` (the active project) serves decomposition, clarification, story/design
authoring, diagrams, mockups, escalation chat and translation, and the L3 / integration
advisories (`step_llm_port()` hands the latter a `RefusedLlm` when refused); `chat_llm()` is the
project-less chat. Api builds an Api `Llm` with the key resolved now; Api with no key is refused
(HTTP 409 on the step endpoints), never a silent downgrade to the CLI. `AppState::llm()` is only
the keyless CLI floor for hermetic tests and label probes.

Every `claude` subprocess (`camerata-llm`, `camerata-agent`, `camerata-intake` x2) calls
`camerata_api_types::claude_cli::scrub_anthropic_key_env`, so the subscription CLI can never
silently bill the API because a `.env` key was inherited. A source-scan test fails if a
production spawn of `claude` does not call it.

Call sites: the gate (`anthropic_api_key_present`), the audit and rescan `Llm`
(`onboard::build_llm` -> `Llm::for_backend[_and_ledger]`, which take the key explicitly and read
no key env var themselves), the chat and fleet agent drivers (`api_agent_driver`), the live
model-list refresh (`ModelRegistry::try_refresh_anthropic_from_store`), the connections report,
and `camerata inspect` (`inspect_cmd::run_inspect` with the real `KeyringCredentialStore`;
`run_inspect_with_store` injects a store for tests). `Llm::from_env()` remains only as a keyless
`Backend::Cli` convenience (the CLI transport uses no key). A source-scan test
(`crates/server/tests/anthropic_key_resolution.rs`) fails if non-test code reads
`ANTHROPIC_API_KEY` from env directly or builds an `Llm` without the resolver.

`KeyringCredentialStore` needs a real `keyring` backend: keyring 3 has none by default and then
silently uses a non-persistent in-memory mock (nothing is ever stored). The workspace declares
`keyring` once and `crates/llm/Cargo.toml` enables `apple-native` (macOS), `windows-native`
(Windows) and Secret Service with `crypto-rust` + `vendored` (Linux) in per-target tables;
`credentials::tests` fail if that regresses (a lockfile check, a per-platform compile-time check
and, on macOS, a set/get/delete round trip on a throwaway keychain service).

### JSON stores

JSON files in `dirs::data_dir()/camerata/`:

| File | Store type | Contents |
|---|---|---|
| `projects.json` | `ProjectStore` (`crates/server/src/project.rs`) | All projects: id, name, repos list, `ProjectRuleset` (selections/cross-repo/process/custom), onboarded repo set, `TierMap` (fleet bands + fallback chains), `DesignerBand` (enabled + model), `StepModels` (per-step helper models), `ModelProfile` (Balanced/MaxEfficiency/MaxQuality/Custom), `L3ReviewConfig` (enabled + model), stall thresholds, loop guard, the soft-context layers (product brief, operating principles, curated memory; see 5b), and the work `HierarchySchema` (work-item `WorkType`s + `TypeRelation` nesting rules, the design-page work-type graph; `GET`/`POST /api/projects/:id/hierarchy`). All of these travel with the project export. Of the Limits settings (#673) only the loop guard travels, as `max_iterations`; the other Run limits and the effort settings start at their defaults on import. `POST /api/projects/import` checks the loop guard against `LimitKey::LoopGuard` (1 to 20) before anything is created or overwritten and refuses a value outside it, naming the field, the value and the range (`import_loop_guard_refusal`); it is never clamped. The Projects page shows that sentence in its error toast. A `max_iterations` that is not a whole number, or is past `i64::MAX`, is refused earlier by the JSON parser (422, no sentence), which is accepted because an export always writes a whole number. |
| `settings.json` | `SettingsStore` (`crates/server/src/settings.rs`) | `workspace_root` (the dir under which repos are cloned) + `repo_paths` (machine-local per-repo path overrides; never travels in export) + `bombe_enabled` (global animation on/off). Credentials (OpenRouter key, GitHub token) are stored in the system keychain, not in this file. |
| `onboarding-draft-<project>.json` (one file per project, each with its own `.bak` and set-aside copies; the old shared `onboarding-draft.json` is split on first start and kept as `onboarding-draft.json.shared-backup`) | `DraftStore` (`crates/server/src/draft.rs`) | In-flight brownfield onboarding state, a `{ project_id: draft }` map in each project's file (one draft PER PROJECT, opaque JSON the UI owns) — opening a project with a draft prompts continue/start-over. Survives a restart; lost only if the scan hasn't produced output yet. |
| `uow.json` | `UowStore` (`crates/server/src/uow.rs`, methods under `crates/server/src/uow/`) | `HashMap<story_id, UnitOfWork>`. Each UoW holds `branch`, `DevStatus`, the precise `UowStage` lifecycle, `history`, `gate_provenance`, `sign_off`, `evidence`, and a `decisions` read-cache (durable home is the `ArtifactStore`). See §10. |
| `routines.json` | `RoutineStore` (`crates/server/src/routine.rs`) | Scheduled routines: name, schedule, intent, operational prompt, scope, model, enabled/provisioned, `RoutineStatus` (Idle/Running/BlockedNeedsReview/Done/Failed), last_run/last_fired, project_id, and a bounded `runs` history (cap 20). The auto-fire scheduler (`auto_fire.rs`) ticks over these; see 4c. |
| `escalations.json` | `EscalationStore` (`crates/server/src/escalation.rs`) | Routine escalations: a blocked run's reason/options/suggestions, the human↔lead-engineer conversation, status (open/resolved), and the translated resume directive. |
| `inspections/<project_id>.json` | `InspectionStore` (`crates/server/src/inspections.rs`) | One file per project: every completed inspection as an `InspectionEntry` (id, `InspectionKind` Full or DeltaRetest, the audited refs with commit, branch, origin and default branch, the sealed report with its finding excerpts, the Claude Code sessions its model calls created, the `PackageRecord` of the client package generated from it, and `rule_digest`, the rules it ran with). The durable twin of the in-memory last scan: `AppState::get_last_scan` falls back to the latest entry after a restart, so exports and the review screen never need the source. Written atomically (temp file and rename). |
| `inspections/rule-snapshots/sha256-<hex>.json` | `InspectionStore::keep_rule_snapshot` (`crates/server/src/inspections/rule_snapshots.rs`) | The rule snapshot of each inspection's run, copied when the inspection is recorded, one file per distinct rule library. Every export and review screen reads its rules from here (section 14). |
| `schedules/<project_id>.json` | `ScheduleStore` (`crates/server/src/schedules.rs`) | One file per project: the project's inspection schedule (`version` and the record: run kind, day, local time, release tag pattern, paused flag). No model, rule, spend figure or secret, and the keys are a closed set. A malformed file is treated as no schedule. Written atomically (temp file and rename). Not wired into the app state yet. See 6v. |
| `schedule-history/<project_id>.jsonl` | `ScheduleHistoryStore` (`crates/server/src/schedule_history.rs`) | One append-only JSON lines file per project (the name through `inspections::file_stem`): one line per event of a scheduled slot (the slot, the trigger, the time, the run id once a run exists, the claim or the outcome and one reason sentence). Lines are only added, each in one write under an exclusive file lock and synced (with the folder when the file is new). A slot's first line (the claim or Missed) is written only through the claim, which writes every line of one decision or none of them, only when none of their slots has a line, checked under that lock (section 6x); the plain append refuses those two. No in-memory mirror. Operator only, never in a client file (section 6w). Not opened by `AppState` yet: #499 wires it in. |
| `source-records.json` | `SourceRecordStore` (`crates/server/src/client_source/records.rs`) | Machine-local proof of source deletion (`DeletionRecord`: what was removed from where and when, byte and file counts, outcome per location, the method sentence, residuals) and re-fetch records. Per-project strictly increasing `seq` decides whether a repo is deleted or fetched back; timestamps are never compared. Never exported with a project. |
| `scan-cache.json` | `ScanCacheStore` (`crates/server/src/scan_cache.rs`) | Per-project incremental-scan manifest (file fingerprints and the last AI findings). Holds finding excerpts, so source deletion purges the repo's slice (`remove_repo`). |

Each store type follows the same pattern: `Arc<Mutex<T>>` in-memory mirror,
optional `Arc<PathBuf>` for disk persistence, load-or-default on startup,
best-effort write-through on mutation. `Clone` is a shallow handle (shared `Arc`)
so stores live in `AppState`.

### Client source lifecycle: delete and re-fetch (`crates/server/src/client_source/`)

Design: `docs/design/2026-10-24_delete-and-refetch-client-source.md`. Decision record:
`docs/decisions/2026-10-24_delete-and-refetch-client-source.md`. After an inspection is delivered the
client's code should not stay on the operator's machine, and nothing the product delivers may need
it. Findings, the review screen, exports and package regeneration read only the persisted
inspection; the source is needed only to scan, apply, develop and view code.

**Source status** (`status.rs`, derived, never stored) is one of `present` (a clone whose `origin`
matches the repo; carries head, branch, dirty, the inspected commit, commits newer than it and
whether the inspected commit is still in the clone), `deleted` (the newest record of the pair
deletion and re-fetch is a deletion and no clone is on disk), `unresolved` (the old not-cloned or
not-linked state) or `mismatch` (a folder that is a different repo). A clone on disk wins over any
record: an operator who cloned the repo back by hand has source.

**Endpoints** (all errors are `{ ok:false, code, message }`; the `Refusal` type):

| Route | Purpose |
|---|---|
| `GET /api/projects/:id/source` | Per-repo source status in project order, plus the latest inspection stamp. |
| `POST /api/projects/:id/repos/:repo/source/delete-preview` | Runs the guard (no typed name needed) and returns the plan: items worded with the record's own formatter, totals, and the uncommitted/unpushed warnings. Removes nothing. |
| `POST /api/projects/:id/repos/:repo/source/delete` | Body `{ confirm, include_uncommitted }`. Guard, purge, record. A second call on a deleted repo returns `already_deleted` and writes no second record. A partly failed purge returns `code: "partial"` with the record. |
| `GET /api/projects/:id/source/records`, `.../records/:record_id/text` | Records as JSON, and the plain-text proof ("Save record as .txt"). |
| `GET /api/projects/:id/repos/:repo/source/remote` | The remote's default branch and head for the re-fetch dialog (gitoxide; what `git ls-remote --symref` gave). |
| `POST /api/projects/:id/repos/:repo/source/refetch` | Body `{ target: { kind: "latest" } or { kind: "commit", sha } }`. Full-history clone through gitoxide (never a depth limit), `origin` rewritten to the tokenless URL, the reflog and every failure message token-redacted. |
| `POST /api/projects/:id/repos/:repo/rescan-changes` | The delta retest: `git diff` since the inspected commit builds a synthetic prior manifest so only changed files reach the model; AI findings for unchanged files carry forward. Returns an ordinary audit job id. |

`POST /api/onboard/scan`, `/audit`, `/audit/start`, `/apply`, `/apply/preflight`, `/arm`,
`/open-pr`, `POST /api/projects/:id/rescan-alternatives` and `POST /api/projects/:id/emit-local` pass
through a scope gate (`source_gate`) that returns 409 `source_deleted` with the date before any of
them resolves a folder. The gate checks every repo the request names, and a request that names none
(emit-local) is scoped to all of the project's repos; a named repo is checked against the deletion
records of EVERY project that lists it (the folder is per machine, not per project). Readiness treats a deleted repo like a resolved one (`RepoLink::Deleted` in
`camerata_app_core::readiness`): there is nothing to link, so the project is not paused.

**The guard** (`guard.rs`) refuses in a fixed order, the first failure reported: unknown project or
repo, no path, not a directory, a symlinked path, a protected path (home, workspace root, an ancestor
of either, Camerata's own stores or program, another checkout), not a git repo, no or unreadable or
non-GitHub `origin`, an `origin` that is a different repo, a typed name that is not the repo's name
byte for byte, uncommitted work and unpushed commits without the second tick, a scan or other source
operation running or an unfinished governed run on the repo (per-(project, repo) claims in `ops.rs`; the synchronous scan handlers and the
alternatives rescan register as running scans), and a registered worktree that is itself a symlink or
a protected location. A target whose `.git` is a FILE is a linked worktree and is refused
(`linked_worktree`, naming the clone it belongs to), so deleting never leaves the main clone behind
while the repo reads as deleted. `git::linked_worktrees` prunes stale registrations first, drops
entries git flags `prunable`, excludes the asked folder by canonical path (git lists the MAIN
worktree first, which is not the asked folder when that is itself a linked worktree), and refuses
under R13 when a listed folder's `.git` file does not point into this clone's `worktrees/` area, so
a folder reused for something else is never removed or counted.

**The purge** (`purge.rs`) runs in this order and records every item as removed, already absent or
failed: registered git worktrees, the checkout (and its empty `<owner>` parent under the workspace
root), the repo's slice of `scan-cache.json`, the CLI's cache and ledger for that checkout (the key
function is shared with the CLI in `scan_cache/state_dir.rs`), the Claude Code session files for the
exact session ids the inspection recorded (every model call is tagged `--session-id`), and the
in-memory copies (transcripts, finished jobs). Both scan entry points (`start_audit_job` and
`onboard_audit`) take the run's `SessionSink` snapshot again after stage 2, just before the run and
the inspection are saved, so the sessions of the rule fit judge, the group reviewer and the
possible-duplicate check are recorded too (#831; `client_source/stage2_sessions_tests.rs` drives
both paths over a stand-in `claude` that writes session files, then deletes). Kept on purpose: the
review draft and the inspection, both of which hold finding excerpts that are part of the delivered
product. Everything checked and found to hold no client code is listed in
`storage::DATA_DIR_ENTRIES`; a test proves it covers every store `AppState` opens.

**Stays deleted.** No route may bring a deleted repo's folder back as a side effect. Beyond the scope
gate: `resolution::clone_root_for` refuses (as a per-repo `source_deleted` result) to let `apply_local`
clone a repo that has a standing deletion record, in both emit-local and Apply; `checkout_project`
skips deleted repos; `generate-ci-workflow` writes only into an existing git checkout; and a gated
write into a worktree that vanished mid-run is denied rather than recreating its parents. Audited and
found safe because they require an existing git checkout before writing: `create_branch`,
`ensure_uow_worktree` (so every `resolve_uow_worktree` caller), `ship_repo`, the `git_*` handlers.
Still possible by the operator's own act: greenfield scaffolds a NEW directory at a path the operator
chooses (it can be a deleted checkout's old path, which then blocks re-fetch, but it brings back no
client code). A governed run in flight when its checkout is deleted is prevented, not just contained: the
guard refuses (`governed_run_in_progress`) while any unfinished run in `AppState::runs` (governed
development, investigation, update-branch, PR-resolve, routine-driven ones included; a run paused
on a question or review still counts) is attributed to the repo by its story id, a linked work
item, or the repos in its UoW's intake scope. The gated-write jail's denial of a vanished worktree
stays as defense in depth.

**Residual sentences.** Every record carries what deletion cannot cover: backups and the kept
excerpts always; recorded sessions removed; on the Cli backend, a sentence for inspections whose
session ids were never recorded (`InspectionEntry::sessions_unrecorded`: no ids and not cleared;
`forget_model_sessions` sets `model_sessions_cleared` so a project whose ids were removed with an
earlier repo is not mistaken for one that never recorded them) and one for chat-assistant and
governed-dev sessions that Camerata does not track; always a sentence about CLI caches under an old
path if the checkout was moved; a sentence naming other projects that list the repo and hold a
scan-cache slice for it (only when they exist); and the uncommitted-work sentence when ticked.

**Inspection store growth.** Every entry is kept (it is the inspection history), and each write
rewrites the project's whole file, so a write costs the sum of that project's report sizes.
Writes happen a handful of times per inspection (append at the end of a scan, an alternatives
amend, a recorded session, the package record, and session forgetting at deletion), never per
request, so this is acceptable for the dozens of inspections a project realistically accumulates.
If histories reach hundreds, the next step is one file per entry (atomic rename keeps working).
The report written is a sweep-redacted clone, never the caller's copy.

**Test safety.** Deletion never looks a location up: it works from a `StorageRoots` carried by the
`AppState`, empty by default, with real roots installed only by `AppState::from_env()`. Tests install
`StorageRoots::sandboxed(tempdir)`. `ensure_not_real_location_in_test` is the backstop (it mirrors the
tool-provisioning `RealToolingProtected`): when the running executable is a cargo test binary, a path
under the real home, data, cache or `~/.claude` directory is refused whatever the roots say. Network
git steps go through `GitRemotes`, which tests point at local bare repositories. Seams:
`CAMERATA_DATA_DIR` replaces the platform data directory for the app's stores and `CAMERATA_STATE_DIR`
the platform data directory for the state folder (`camerata/` is appended to both); `AppState::from_data_dir` is the restart seam.

**Reading code for a finding** (`read.rs`, `onboard/finding_context.rs`): from the inspected commit
through git objects (`git cat-file blob <sha>:<path>`, size-capped and redacted), never the working
tree, so a finding shows the code the inspection saw. Statuses added to the contract:
`source_deleted` (with the date) and `commit_unavailable` (the one labelled working-tree fallback).
Responses are `Cache-Control: no-store`.

**Reading a whole file for the code viewer** (`GET /api/onboard/source-file?repo&path[&sha][&around]`,
`onboard/source_file.rs`): the same resolver (`source_for_read`), path jail (400 `path_traversal`),
redactor and status vocabulary (`FindingContextOutcome`) as finding-context, and the same semantics:
`ok` from the commit (`source: "git"`), `ok` with `source: "working_tree"` when the inspection
recorded no commit, `commit_unavailable` (object missing: the working tree rides along when the
file is there), `source_deleted` (date in `deleted_at`, nothing read), `file_missing`
(including a symlink or submodule at the commit), `too_large`, `not_utf8`. The UI keys its amber
banner on `source == "working_tree"`. `source_for_read` also refuses a repo name that is not a
plain `owner/name` a project owns (both endpoints). Up to 1 MB the file is returned whole; up to
4 MB as an 800-line `window {from, to, total_lines}` (only the window plus 200 lines is
highlighted); above that `too_large`. Body: `language`, `block` (enclosing block of `around`),
`classes` (the ten token classes) and `lines`, each a list of `[class index or null, text]`
segments highlighted by `camerata_checks::extract::highlight` (tree-sitter for rs/ts/tsx/js/py, a
keyword tokenizer for SQL); `highlight` is `ok`, `plain` or `skipped`. The CPU work runs on the
blocking pool under timeouts; if the block and highlight stage is slow the lines come back plain
(`skipped`, no `block`). Read-only; `no-store`.

**Symbol references for the code viewer** (`GET /api/onboard/symbol-refs?repo&symbol[&sha][&project]`,
`onboard/symbol_refs.rs`): one read-only `git grep -z -n -w -I -F --no-color --no-recurse-submodules
-e <symbol> <sha> --` in the repo dir (no shell; the symbol follows `-e`, so a leading `-` is a
pattern character, and `-F` makes a `.` a dot). It goes through the same `source_for_read` as
source-file (exact `owner/name` a project owns, 40-hex sha, a deleted source answers
`source_deleted` before any process is started) and the same status words and source labels. It
runs through the one shared `workspace::git_command` builder (below) and the read gate. The
symbol rule (`camerata_api_types::symbol::is_valid_symbol`, shared with the UI) is 1 to 128 bytes of
letters, digits and `_ $ - . :` with at least one letter, digit or `_`; anything else is a 400
`invalid_symbol` before anything is read. Response: `{status, source?, commit?, head_differs?,
reason?, symbol, hits: [{path, line, text}], more}`. `ok` is a search at the inspected commit
(`source: "git"`) or, when the inspection recorded no commit, of the working tree
(`source: "working_tree"`); `commit_unavailable` (object missing) means the working tree WAS
searched in its place and says so; `source_deleted`; `file_missing` (no project owns the repo or
no folder); `unavailable` (`FindingContextOutcome::SearchFailed`: git would not start, not a
repository, an error exit; or `Busy`: no read slot freed in 3 s; no `source`, `hits: []`);
`too_large` (`SearchTooSlow`: over 15 s; no `source`, `hits: []`). The UI treats `unavailable`
and `too_large` as a failure heading ("Could not search for ..."), never as an empty list. Noise
paths (`is_noise_path` with the operator's `CAMERATA_SCAN_EXCLUDE_DIRS`, as the scan applies
them: vendored, build and generated directories, lockfiles, minified bundles) are dropped, every
hit line is redacted (`redact_block`, then cut at 240 characters; a line that is key body, plain or
behind list decoration, is shown as `[redacted]` because the per-line redactor cannot see the
`-----BEGIN` line above it: `camerata_secrets::is_key_body_line`, built on the block detector's own
body-line shape), and at most 200 hits are returned with `more: true` when there were others. The
output is read up to 8 MB (`SearchLimits::max_output`) and the process is killed beyond that; only
whole records before the last line feed are parsed, so a half line is never redacted and shown.
`-c grep.column=false --no-column` keep an operator's `grep.column` from breaking the `-z` parse.
The endpoint is an existence oracle (`path:line` even for a `[redacted]` hit); that is accepted for
a search surface. Read-only; `no-store`.

**Batch context for many findings** (`POST /api/onboard/finding-context/batch`,
`onboard/finding_context_batch.rs`): body `{project?, items: [{repo, path, line, sha?, expect?,
key?}]}`, at most 200 items (more is a 400 `too_many_items`; a `sha` that is not 40 hex is a 400
`invalid_sha` for the whole request, as elsewhere). The answer is `{items: [...]}`, one entry per
tuple in request order, each echoing `index`, `key`, `repo`, `path`, `line` and `sha` (as sent, `""`
when none) so a client can match it to a finding. An `ok` entry carries `source` (`git` or
`working_tree`), `commit`, `head_differs`, `start_line`, `end_line`, `violation_line`, `lines`
(the stored line and 3 either side, clipped to the file, redacted), `language`, `kind: "window"` and
`matches_snippet` (the one comparison, `camerata_api_types::snippet::line_matches_snippet`, fed
the optional `expect` through `finding_context::snippet_matches`; the detail pane applies the same
function, and the window radius `CONTEXT_RADIUS` lives in the same module). The line compared is
the line AS DISPLAYED, redacted with its file (batch) or block (finding-context): comparing the raw
line would make `expect` a substring oracle on a line the display hides, and a blank displayed
line matches no non-empty snippet, so a blanked line cannot be probed through "contained by". Every other entry is the shared `FindingContextOutcome` vocabulary (`commit_unavailable`,
`source_deleted`, `file_missing`, `not_utf8`, `too_large` at the 1 MB cap, `excluded_by_agreement` (a file Excluded by agreement names), `line_gone`,
`path_traversal`, `unavailable` for `Busy`).

Nothing is re-implemented. Where code may be read from is `source_for_read` (called once per
distinct `(repo, sha)`); the path jail and the read are `source_file::read_bytes` (which is
`resolve_contained_path`, `is_plain_relative_path` and the git object read, and which
`read_rendered` AND finding-context's `lookup_at` call too, at their own caps; `Origin` is the one
"where from" type, `FileSource` is gone); decoding is `source_file::decode` (size cap and UTF-8,
used by `redacted_lines` and by finding-context's `describe`); redaction is
`source_file::redacted_lines` (which is `redact_block`, and which `prepare` now calls too). The WHOLE file is redacted as one text before any slice is cut, so a key
block that begins above a window is caught inside it. Differences from finding-context, on
purpose: there is no working-tree fallback (a missing commit answers `commit_unavailable` with no
lines, because code from another commit under a stored snippet is a false positive); the window
is not the enclosing block; and `path_traversal` is a per-item status in a 200 (one bad tuple must
not blank the other 199), with no file read for it. A deleted source answers `source_deleted` per
item and reads nothing. Responses are `no-store`; the endpoint is a POST only because the tuples
do not fit a query string, and writes nothing.

*Order of work.* Every `sha` in the request is validated first (`read::check_sha`, the same check
`source_for_read` makes), so a malformed one is a 400 before any process is built (a test counts
the commands `git_command` built). Then each distinct `(repo, sha)` is resolved and its commit
checked to exist ONCE (`VerifiedCommit::verify`, one process), and the verified commit is handed
to every read as `Origin::Verified`; a single-file read is the same two steps
(`Origin::Git` = verify, then `read_git_blob_at`).

*The read gate.* Items are grouped by `(repo, sha, path)` so a file is read, decoded and redacted
once however many tuples cite it, and files are read `READ_CONCURRENCY` (2) at a time. The gate
slot is taken per file read, inside `read_git_blob_at`, and released when that blob is read, so a
batch never holds a slot between files: holding one for the whole batch would starve the symbol
search and the viewer, and reading all files at once would queue most of a 200-item batch past the
gate's 3 second wait and answer them `unavailable`. A read takes one slot, runs and releases (no
hold-and-wait), so two batches cannot deadlock; the worst a loaded gate does is answer one item
`unavailable`. Decode and redaction run on the blocking pool under the viewer's prepare limit.
A test seam (`finding_context::trace`, thread-local) records the most slots one thread held at once,
the slots taken in all and the commit checks, so the tests assert a 200-tuple, 40-file batch holds
at most `READ_CONCURRENCY` slots, takes exactly 40 and checks the commit once.

**Starting git for code reads** (`workspace::git_command`, `GitEnv`, `GitReadGate`): the one
builder for every `git` this crate starts (`workspace::git`, `read_git_blob_at`, `ls-tree`, the symbol
search). It removes `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`,
`GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_COMMON_DIR`, `GIT_NAMESPACE` and `GIT_CEILING_DIRECTORIES`
from the environment and sets `GIT_OPTIONAL_LOCKS=0`; reads of client code (`GitEnv::Isolated`)
also remove every `GIT_CONFIG*`, while network steps (`GitEnv::Network`) keep the indexed
`GIT_CONFIG_COUNT` / `_KEY_n` / `_VALUE_n` pairs that an operator or an integration test sets.
The in-crate tests that must reach a local bare repository instead of GitHub do NOT set them on
the process (every git any parallel test starts inherits the process environment, which once made
an unrelated test fail with "missing config key GIT_CONFIG_KEY_0"): `workspace::test_seams`
(`#[cfg(test)]`, thread-local) puts `url.<local>.insteadOf` on the network commands built by that
test's own thread, so the race cannot exist.
`GIT_READS` bounds object reads and symbol searches to 4 at once with a 3 second wait for a slot,
then the shared `Busy` outcome (`unavailable`). It is a process-wide static rather than a field
of `AppState` so `read_git_blob_at`, which has no state, shares it. `tests/git_env_isolation.rs`
sets `GIT_DIR` and `GIT_CONFIG_*` in a process of its own and checks the builder ignores them.

**The code viewer UI** (`crates/ui/src/cockpit/viewer.rs` and `viewer/`; every judgment in
`camerata_ui_core::viewer`). `CodeViewer` is props-only and SSR-tested; `CodeViewerHost` owns the
signals and I/O and is mounted by `FindingsTable` while the viewer is open, keyed by the focused
finding's key. There is one cursor: the host is handed the finding the Queue's `RowCursor` is on, and
every navigation (`]` `[` `}` `{`, `J` `K`, arrows, a gutter dot, go-to-line history) writes a
finding key back to that cursor, expanding the two chorale groups that hide the row if needed. A
disposition key calls the same `apply_disposition` callback the pane's keys and buttons call; the
viewer adds its own reason prompt (the pane's would steal focus) and the advance rule
(`advance_after_disposition`). Keys: `viewer_command(focus, key, mods)` is a whitelist like
`pane_command` and asks `pane_command` for the disposition keys and arrows, so those cannot drift;
`SHARED_KEYS` and a test pin the only keys the two maps share; `KEY_ROWS` feeds the `?` list and a
test checks it equals what the map answers. The pane's `O` is `PaneCommand::OpenCode`. The client
cache (`ViewerCache`) is an LRU of 8 files keyed by `(repo, sha, path)`, holds only git reads, and is
provided as context by the results view; the next file in the current group is prefetched. Lines are
virtualised (`virtual_range`: the viewport plus 150 lines each side at a fixed `--code-line-h`, with
padding standing in for the rest, so the DOM holds a few hundred `.cv-line` nodes for any file); a
file delivered as a window pages by refetching with a new `around` (`page_request`). The inspected
commit comes from the report's `audited_refs` (`merge_audited_shas`: a finding carries no origin,
so where the scan and the audit recorded different commits for a repo the scan's wins and the
viewer shows an amber note); a repo without one is read at the commit the server recorded for the
project. The finding's enclosing block is held apart from the file (`block_for`): the server's
`block` is for the line it was asked about, so a cached or paged answer carries another line's
and is ignored; a cached file's block comes from the small `finding-context` call. An answer the
LRU will not keep (working tree, no recorded commit, a refusal) is held by `SessionCopy` for as
long as the viewer stays open. The viewer is hosted at the results root (`ViewerRoot`, fed by the
`ViewerLink` the Queue registers) and the undo ticker re-renders only `ViewerUndoBar`. The pane's
`apply_disposition` answers `true` only when it wrote a disposition, and the viewer branches on
that (`finish_disposition`).

The reading aids (work order A.5 and A.6; pure logic in `camerata_ui_core::viewer_find`): the
popover (`popover_view`, at most eight lines; `previously` carries the decision-memory chip, see below),
in-file search (`search_lines`, `cycle_match`, `mark_matches`; case-insensitive, char columns, wrap
announced), symbol references (`symbol_prefill`, `SymbolRefsView`) and the permalink (`permalink`,
GitHub URL only when the scan's `audited_refs[].origin_url` is on github.com; copied through the
desktop clipboard bridge's own channel). The focus is `viewer_focus(OpenSurfaces)`: only `Code`
and `RefsList` arm commands, and `RuleHub` (the hub is open above the viewer, shared through the
`ViewerHubOpen` context) arms none and relays only `Esc`. When the hub closes the keyboard goes back to where it was opened from: the viewer's host refocuses itself, and `use_hub_focus_return` (beside the hub at the results root) focuses the detail pane when the viewer is not open (`hub_close_focus`), both through `focus_element`, the one focus call. A symbol-reference hit is a place, not a
finding: the host keeps a `viewing` path beside the finding, fetches and draws that file with its
own gutter, and never writes the Queue's cursor (`location_plan`); decision keys are refused while a
file other than the finding's is on screen (`allowed_in_reference_view`). The back stack
(`HistoryEntry {key, path, line}`) holds both go-to-line and reference hops. The host is tested by
dispatching real `keydown` and `input` events to the mounted `VirtualDom` (`host_tests`).

**Pane context** (work order B.3; pure logic in `camerata_ui_core::pane_context`, the hook in
`crates/ui/src/cockpit/pane_context.rs`). The pane's Evidence block renders the stored snippet at
once (`FindingDetailPane`'s `context` prop is `None`, which is byte-identical to the pane before
the prop existed). `use_pane_context` watches the focused finding (`ContextTarget`, a memo, so it
only notifies when the finding changes). `SettleGate` is the debounce: pure and clock-free, it is
told every move and asked again 150 ms later, and hands a key out once and only when it has been
the focused one for the whole time, so three moves inside 200 ms issue one request (the last
key); a test mounts the hook and counts the POSTs the fake server received. The request is a batch
of one with the `key` set to the finding key. `accept` is the answer's gate and shows nothing
unless the entry is `ok`, read from `git` (never the working tree), echoes the finding's key,
repo, path and line, has `matches_snippet` true (absent means false) and is a sound window (at
most 7 lines, holding the line); every other status, a hostile body or a failed request leaves
`None`, and an answer is drawn only while its finding is still the focused one (the resource is
also cancelled when a newer finding settles). *Cache:* `ViewerCache` gains a context lane beside
its file lane: `ContextKey` is `(repo, sha, path, line)` (a window belongs to one line, a file does
not), capacity 64, never evicts a file and is never evicted by one, and nothing is kept without a
commit. `ViewerCache::context` also cuts the same window from a whole `git` file the viewer holds
(`context_from_file`, lines only, never the file's `block`, which belongs to another line, and
only while the line still matches the stored snippet), so an open viewer answers the pane with no
request. A window kept for one finding is shared by every finding on its line, so EVERY hit (the
context lane or a held file) is checked against the requesting finding's own snippet
(`PaneContext::matches_snippet`). The pane redraws when the SET of files the viewer holds changes
(a memo over the cache's file keys) and not on its own writes. A table also remembers its own
answers by finding key (16), because the cache keeps nothing without a recorded commit: going A, B,
A shows A at once, and a late answer for B never replaces A's. The settle clock is `tokio::time`,
so the debounce test runs on a paused clock and cannot flake. The server's `start_line` is
untrusted: soundness uses no unchecked addition (`usize::MAX` is tested).

**Stacked group view** (work order B.2; pure logic in `camerata_ui_core::stack`, the Dioxus side in
`crates/ui/src/cockpit/stack.rs`, split into `stack/cards.rs`, `view.rs` and `host.rs`).
The door is `PaneCommand::OpenStack` (`B`, scoped exactly like
`O`; the viewer's map maps it to nothing) plus a "Stack" button in the pane and a "Review all N
stacked" button per group in `DeviationBulkBar`, both calling the Queue's one `open_stack`
callback with the group's header line (`rule_group_label`, the value the table groups by), where
`rows_of_group` selects the rows of that group among the table's rows in the current order preset
(`is_stackable`: deviation or defect; a column filter does not narrow it, the same as the bulk
bar). The rows are a SNAPSHOT taken at open, held by `StackState` with the page, the card cursor
and the curator's explicit checkbox choices; a card's status and checked state are derived from the
disposition map every render (`is_checked`: the explicit choice, else checked while undecided), so
a decision made in the stack, in the viewer or by an undo needs nothing else kept in step. An
explicit choice is stored WITH the state the row was in when it was made and counts only while the
row is still in that state, so checking an Unresolved card and then confirming it in the viewer
leaves it decided and unchecked, and an undo that returns it to Unresolved revives the choice.
There is no bookkeeping call to forget choices.

*Hosting.* Like the viewer it is mounted at the results root (`StackRoot`, beside `ViewerRoot`,
with z-index 1085 against the viewer's 1090 and the rule modal's 1100, set by selector
specificity and not by source order) and registered through `StackSlot`/`StackLink` by
`FindingsTable`; opening is writing `link.open`. `StackView` is props-only and SSR-tested;
`StackHost` owns the signals and I/O. *Code:* one `fetch_batch` per page (`pane_context.rs`,
which `fetch_context` now calls for a batch of one), up to `STACK_PAGE` (200, the endpoint's cap)
items; `load_windows` first asks the viewer cache's context lane (`ViewerCache::context`, which
also cuts a window from a whole file the viewer holds), sends only the missing targets in that one
request, and judges each answer with the pane's own `accept` (ok, from `git`, echoing the finding,
`matches_snippet`, a sound window). Accepted windows go back into the context lane. A card
without a window renders the stored snippet (the degradation floor) and a note counts those
(`context_note`); the lines are drawn by the same `context_rows` the pane uses. `load_windows`
returns `Windows { found, answered }`: `answered` is false only when a request was needed and the
server gave no usable answer, in which case the page is NOT marked asked (it is asked again on
return, as is a page left before its answer arrived) and the note is the distinct "the server did
not answer" sentence (`CodeLoad::Failed`), never "could not be read at the inspected commit". A
page already answered is not asked again. No endpoint was added: the batch endpoint already takes
the tuples.

*Decisions.* There is no new disposition path. The Queue's `apply_disposition` is a thin wrapper
over `apply_rows(rows, state, reason)`, which is `TriageModel::dispose_with_undo` plus the removal
of the rows from the table and ONE undo entry for the whole set (`undo_restore` is a list
re-inserted in ascending position order). `apply_rows` is the only write+remove+undo path in the
Queue's decision doors: the pane's keys and buttons, the viewer, the stack, every toolbar button
(`toolbar_decide`: Confirm, Save as tech debt and each "Move to ..."), the toolbar reason prompt
(`commit_toolbar_reason`) and the rule-level bar's "Confirm all N" all call it, so every one
gets the required-reason refusal (`reason_required_message`, which names the count), the
five-second undo (`Confirmed 29 findings.`) and the table removal. `TriageModel::bulk_confirm` and
`bulk_false_positive` were removed: they took a `DeviationGroup` (a defect group has no headline),
returned no `UndoEntry`, and had no callers left; their equivalence and required-reason tests now
run against `dispose_with_undo`. A toolbar target that needs a reason (Ignored, False positive) raises the prompt instead of
writing; "Move to Ignored" from the Tech debt table used to write Ignored with no reason and now
asks for one. The only toolbar write outside `apply_rows` is the tech-debt bucket flag
(`toolbar_bucket`), which is not a decision (the row stays Tech debt, in that table). The reason
prompt is the Queue's own `QueueReasonPrompt`, whose
`ToolbarReasonPrompt` carries the rows by value (snapshotted when the prompt opens). Keys act on
the checked cards of the page on screen.

*The pane's prompt is bound to its row.* The pane's reason prompt commits to whichever row the
cursor is on, so a table row click while it is open (which moves the cursor) would send the
sentence typed for row A to row B. `on_row_click` therefore refuses while the pane's prompt is
open, with a toast, and does not take the focus out of the reason field: the same refuse-not-cancel
rule as the stack's mouse doors. (Fixing it exposed a latent borrow in the pane's
`on_prompt_commit`: a `peek()` guard in an `if let` scrutinee lived across the write that closes
the prompt, which panics under Dioxus' debug borrow checks; the value is now read into a local
first.)

*One gate for keys and mouse.* While the reason prompt is open the stack's focus is
`StackFocus::ReasonPrompt` (`stack_focus(prompt_open)`, the one derivation). The key handler reads
it through `stack_command`; every mouse door (`toggle_cursor`, `open_cursor`, `turn_page`,
`decide`, `begin_prompt`, the checkbox and card clicks) returns early unless
`stack_keys_armed(stack_focus(..))`, and `StackView` renders the decision, page and Code buttons
`disabled` from the same value (a browser's `disabled` is only a hint, so the handlers refuse
too). Close and Undo stay live. The prompt's rows are a snapshot, so a click that turned the page
and then Enter would otherwise decide rows that were never on screen. Mounted tests pin the
disabled markup and that clicks on Next page, the four decision buttons and the cards change
nothing under the prompt. The pane and the viewer were checked for the same hole and do not have
it: each decides a single row and the viewer has no decision buttons (a mouse navigation there
re-keys the host and drops its prompt).

*Keys.* `stack_command(focus, key, mods)` is a whitelist like `pane_command` and `viewer_command`:
nothing is answered under `StackFocus::ReasonPrompt`, any Ctrl/Alt/Meta press is refused, and the
disposition keys and arrows are asked of `pane_command` (`O` and `B` map to nothing here). `J K`
and the arrows move (clamped, no wrap), `Space` toggles, `Enter` opens the viewer, `C T F I`
decide, `>` `<` turn the page, `Esc` closes. `STACK_KEY_ROWS` feeds the key strip and a test
checks it equals what the map answers. The shared-key assertion is extended to three surfaces: the
stack shares with the pane exactly `SHARED_KEYS`, and with the viewer those plus `J K`, `Space`
and `Esc`; the surfaces are never armed together (the viewer is a layer above the stack).

*Focus.* `Enter` calls `on_open_viewer`: `reach_finding` (opens the groups that hide the row),
the Queue's cursor is aimed at the finding and the viewer opens. A row that has been decided has
left the table (`Reach::Gone`), so the viewer cannot land on it: a toast says to undo the decision.
The viewer's close (`viewer_close`) hands the keyboard to the stack with `focus_element(STACK_ID)`
when a stack is open, else to the pane; the stack's own card cursor is untouched by the viewer, so
`Esc` returns to the same card. Closing the stack (`stack_close`) aims the Queue's cursor at the
card last focused when that row is still in the table, and calls `focus_element` on
`origin_focus_id`: the pane, or the bar button that opened it (`bar_door_id(i)`), falling back to
the pane when that group has left the bar. `follow_selected(".sk-card-sel")` scrolls the focused
card into view with the same two-frame script as the references list (`scroll_selected_js`).

*Tests.* `camerata_ui_core::stack` (rows, checkboxes, cursor, paging, the key map, the
shared-key and key-list assertions, equality with the bulk paths); `cockpit::stack::tests` mounts
the real `FindingsTable`, `StackRoot` and `ViewerRoot` against a fake server and dispatches real
`keydown`, `input`, `click` and `focusin` events to the element ids the VirtualDom reports (30-row
group: one batch request, 30 cards, all checked; Space/C with the count in the undo; F with a blank
reason refused then Enter; Enter into the viewer and Esc back to the same card; paging past 200;
a refused batch showing snippets only; `B` and focus return to the pane and to the bar button;
rows leaving the table and one undo restoring them).

**Decision memory and the progress strip** (work order B.5 and B.7; pure logic in
`camerata_ui_core::decision_memory` and `::progress`, wiring in `scan.rs`, `viewer.rs`, `stack.rs`).

*One fingerprint.* The shape of a finding is `(rule_id, fingerprint(rule_id, snippet))`, and
`fingerprint` (with its `fnv1a`) now lives in `camerata_api_types::fingerprint`, the leaf crate both
sides already depend on. `camerata_server::suppression` re-exports it (`pub use` for `fingerprint`,
`pub(crate) use` for `fnv1a`, which the scan cache and the clone-advisory cache still call by the
old path), so there is one implementation: the baseline that COMMITS these values to
`.camerata/baseline.json` and the UI that recognises a repeated shape cannot disagree. Two things
pin it: `api-types` asserts literal fingerprints (and the published FNV-1a vectors), and
`suppression::tests::suppression_results_are_unchanged_by_moving_the_fingerprint` classifies against a
baseline written with those literals.

*`prior_decisions(rows, dispositions, focused) -> Option<PriorDecision>`.* A thin wrapper over
`DecisionIndex::build(rows, dispositions).prior(focused)`. The index buckets every DECIDED row by
`(rule_id, fingerprint)` once (the fingerprint is computed for decided rows only), so a question is a
lookup minus the focused row; a caller with several questions (`shared_prefill`) builds one index.
The pane builds one per render. Derived from the draft's
disposition map every time it is asked; nothing is stored, so an undo (which restores the map) removes
the memory with no bookkeeping, and the memory is scoped to this draft (cross-inspection memory would
need the durable record the Q2 ruling did not create). A row counts when it is in `rows`, is not the
focused row, has the same rule id, is decided, and has the same fingerprint. A blank snippet is not a
shape and gives `None`. The repo is deliberately NOT part of the shape: the same rule on the same
line across one client's repositories is usually one answer, and memory only pre-fills text the
reviewer must still confirm with Enter (`memory_is_shared_across_repos` pins it). Only reason-carrying decisions (`TriageState::requires_reason`: Ignored, False
positive) can be the primary, so Confirmed and Tech debt alone never produce a chip.

*Disagreement rule (decided here).* Reason-carrying decisions are grouped by `(state, reason)` with
the reason compared whitespace-collapsed and case-folded (so "Test fixture" and "test  fixture" are
one decision; the first wording seen in `rows` is what is shown and pre-filled); the primary is the
largest group, ties broken by state (Ignored before False positive) and then by the folded reason
text, so the answer never depends on map or slice order. `others` counts every other
decided row on the shape: other groups, and Confirmed or Tech debt rows. The chip is
`Previously on this shape: Ignored, 'reason' (3 rows)` plus `, and N other rows decided
differently` when `others > 0`; the reason is whitespace-collapsed and cut at 120 characters for the
chip (`cut_chars`, the viewer's), while the pre-fill carries all of it.

*Pre-fill, never apply.* `PriorDecision::reason_for(state)` is the most common reason the draft gave
for THAT state on the shape, else nothing (no cross-state fallback: an Ignored reason is a false
statement under False positive, so `F` after an Ignored-only shape starts empty while the chip still
shows the prior); `prefill_reason` is its `Option`-flattening form. The pane (`PaneCommand::PromptFor` and the pane's Ignore/False positive
buttons) and the viewer (`ViewerCommand::PromptFor`) call it only as the initial text of the existing
reason field (`prompt_reason`); the key still opens the prompt and Enter still goes through
`apply_disposition` and `apply_rows`, so the required-reason refusal and the undo are unchanged and
no disposition is written from memory. `C` and `T` open nothing and take no reason. The stack's
`begin_prompt` calls `shared_prefill(checked_rows, all_rows, dispositions, state)`, which is the
common reason only when every checked card is offered the same one and empty otherwise, into the
existing `QueueReasonPrompt` (no new prompt). `StackLink` gained `all_findings` for it. The toolbar's
selection prompts (Ignore, False positive and "Move to Ignored") and the rule-level bar's "False
positive all N" call the same `shared_prefill`. An undo while the pane's prompt is open cancels it
first (`cancel_pane_prompt`, shared with Esc), because the undo moves the cursor to the restored
row and the prompt would otherwise write its reason there; the viewer host cancels its own prompt
the same way (`cancel_prompt`, shared with Esc). The chip is a text node in the pane (`.pane-previously`, prop `previously`) and in the
popover's disposition line (`cv-pop-prev`); the reason is the reviewer's own text from the draft and
leaves the app through nothing here.

*Progress strip.* `ProgressStrip` (props-only, `scan.rs`) is drawn at the top of `FindingsTable`,
above the toolbar, from the `counts` prop, which the results view fills with the `triage_counts` it
already takes (`TriageModel::counts` over the Queue rows) for the sub-tabs and the Process gate, so
the table does not clone the disposition map to recount; `None` draws no strip. The words
are `progress::progress_text` (`Undecided` is `TriageCounts::outstanding`, `of N` is `total`, the rest
`of(state)`; `STRIP_ORDER` plus `Unresolved` is pinned to `TriageState::all()` by a test). Nothing is
recounted. `counts` is over every Queue row whatever `triage_view` is, so the strip is the same above
all five tables; it re-renders when the results view's tally changes, so a decision and an undo both move it. The
ETA is the `eta: Option<String>` prop, filled by the review timer (next section) once 20 decisions
carry measured time and drawn as `about 3h 10m left at your pace`; `None` draws nothing. *Accessibility:* the
strip is plain text in `role="group"` with an `aria-label`; it is deliberately not `aria-live`,
because a run of single-key decisions would queue a re-reading of the whole line after every press.

*Tests.* Pure: `decision_memory` (shape matching, whitespace, other rule, Confirmed and Tech debt,
disagreement, tie order, undo, blank snippet, `shared_prefill`) and `progress` (the strip text, the
order covering every state, counts equal to `TriageCounts` for each table after decisions and an
undo). Mounted in `cockpit::stack::tests` against the real `FindingsTable` with real events: the
chip on the twin after deciding the first, the twin still Unresolved, `I` pre-fills, an edit before
Enter is what is stored, a different fingerprint has no chip, Esc stores nothing, Confirmed and
Tech debt give no chip, undo removes it, markup in a reason is escaped, the viewer's prompt and the
stack's pre-fill rule, and the strip against `TriageCounts` for all five tables plus a decision and
an undo.

**The review timer, the reviewed record, the stats view and the time-left estimate** (code viewer
step 7a; work orders `WORK_ORDER_REVIEW_TIME.md` item 2 and `WORK_ORDER_REVIEW_SPEED.md` B.7, as
ruled on by Zach on 2026-10-23, item 2 of the protected-area answers in the private decision log,
which overrides the work order where they differ). **INTERNAL ONLY**: none of this is in any client
export. Pure logic in `camerata_ui_core::review_timer` and `::review_stats`, the name deny-list in
`camerata_api_types::review_timing`, the window side in `cockpit/review.rs`, hooks in `scan.rs`.

*The clock is passed in.* Nothing in `review_timer` reads a clock. Every event takes a `Moment`
(`mono_ms`, a monotonic count the idle rule and the accounting use, so a system clock change can
neither add nor remove time; `wall_ms`, which only stamps `opened_at_ms` and `reviewed_at_ms`), so
the tests drive a fake clock. `ReviewHandle::now` (`review.rs`) is the one place a clock is read.

*States and rules.* `TimerState` is `Running` or `Paused(Manual | Idle | Unfocused)`, derived from
three flags (`manual`, `focused`, `idle`) with the precedence Manual, then Unfocused, then Idle, so
a manual pause is never overridden. It starts by itself when a group is opened
(`ReviewTimer::open_group`: the Queue cursor entering a new rule's group, or a group's stacked view
opening) or a finding is acted on (`ReviewTimer::decided`), and until then it is `Paused(Idle)`
with nothing to resume (a stray key or click is not a review). After `IDLE_LIMIT_MS` (3 minutes)
with no key or click it pauses, and the idle stretch is NOT counted. That is by construction and
not by a correction: time is credited only as the gap between one activity and the next, and only
when the gap is under the limit, so the three minutes before the pause are never in the total and
the once-a-second tick (`needs_tick`, `tick`) only flips the state, crediting nothing. The tests
pin the boundary (a gap of limit minus 1 ms is counted whole, a gap of the limit is not) and the
case where no tick ran between the last key and the next. Unfocused counts what ran up to the
loss and nothing after, and on return counts from the return. A manual Pause credits up to the
press; activity, a decision, opening a group and a focus round trip never resume it, only
`ReviewTimer::resume` (the strip's button, via `toggle`) does. Decision: **activity resumes an
idle pause by itself** (Zach: "automatic as much as it can, with overriding buttons"), provided a
group has been opened; regaining focus resumes an unfocused pause unless the timer was idle before
it lost focus. The button offers Resume when `resume_offered` (manually paused, or idle with a
group open) and Pause otherwise (including before the first group, where it arms a manual pause so
the first group does not start the timer).

*What is recorded* (`ReviewLog`, saved with the draft). Per Queue group, one rule in one repo (`group_key(repo, rule_id)`,
independent of the Queue's order preset so a group's time does not move when the Queue is re-cut):
`opened_at_ms` (first opened), `active_ms`, `group_reviewed` (no Queue row of the group is
Unresolved, refreshed from the dispositions by `ReviewLog::sync_groups` in the draft's save effect,
the one place the log is written out, so it cannot be stale in the draft). Per decided row, keyed
by `finding_key`: `reviewed_by`, `reviewed_at_ms` and `review_decision_ms`. **`reviewed_by` is the
fixed string `operator` (`LOCAL_OPERATOR`)**: the app has no sign-in and no operator identity
anywhere, and inventing a name would put a made-up value in the data. `review_decision_ms` is the
active time since the previous decision, split evenly across the rows of a batch decision (a
50-row Confirm that took 40 s is 0.8 s a row), so the per-row figure is the reviewer's pace
whichever door he used. A row decided again ADDS the new time to its `review_decision_ms` (the row
cost the sum). Time credited goes to the group that was current BEFORE the event (the reading that
preceded a move, or a decision, belongs to the group read); only after crediting does `decided` move
the current group to the decided rows' group when they all share one (a bulk-bar confirm of a group
the cursor was not in), and a decision spanning groups moves nothing. One helper makes a group's
entry (`ReviewLog::ensure_group(key, wall_ms)`), used by `open_group`, `decided` and the credit, so
a group is never created with an `opened_at_ms` of 0 (a restore swaps the log under an open group).
An undo, or a move back to Unresolved, removes the row's record (the time stays spent in the group). The timer OBSERVES decisions: it has
no access to the dispositions, `apply_rows` writes them and then calls `ReviewHandle::decided`
(every door, the pane, the viewer, the stack and the toolbar, is already `apply_rows`; the undo calls
`undone` for the rows it put back to Unresolved, using `UndoEntry::row_keys`).

*Persistence.* `OnboardingDraft.review_log` is a `SavedReviewLog`: the `ReviewLog` plus, when part
of what was saved could not be read, the ORIGINAL saved value, kept verbatim as `review_unreadable`
and written back on every later save. The log is read entry by entry (`lenient::read_map`): every
readable group and row is kept and only an unreadable entry is skipped, so one bad entry costs
that entry and not the log; a log of an unknown shape is an empty log for the session. In either
case the whole original is preserved beside the new log (the first copy wins and a later failure
does not replace it), so a build that cannot read the record never overwrites it with an empty one.
The read that finds a problem logs to stderr and raises a warning toast. An old draft has no log
and reads as empty. (`lenient::deserialize_or_default` remains the fallback for view settings, and
`lenient::deserialize` for a `WireEnum` is now written on top of it: one fallback rule.)
The log goes to the draft through `ReviewHandle`'s `saved` signal, written on decisions, group
changes, pauses and resumes, and every 3 minutes of work (`FLUSH_EVERY_TICKS`), not on every key (the
draft is the whole scan, and a key arrives about once a second); the timer itself is behind a
`RefCell` so a key does not re-render its readers. Restore replaces the log and keeps the session
state (running or paused).

*Ordered draft saves.* The server replaces the whole draft blob on every save, so two saves in
flight could land out of order and an older draft could undo a decision. The draft's auto-save now
goes through ONE place, `save_onboarding_draft_ordered`, over `camerata_ui_core::save_queue::SaveQueue`:
a single in-flight slot and a latest-pending draft. A draft submitted while a save is out replaces
any older one waiting and is sent when the save completes, so at most one request is out and an
older draft is never sent after a newer one. Tested against a server whose first response is slow.

*The window.* `REVIEW_BRIDGE_JS` (the clipboard bridge's pattern: an eval that `dioxus.send`s and
reinstalls if its channel dies) listens in the capture phase for `keydown`, `pointerdown` and `wheel`
(passive: scrolling through code while reading is activity, and the 3-minute idle rule still
applies), sent at most once a second per kind by `performance.now()` (the monotonic clock), and for
the window's `focus`, `blur` and the document's `visibilitychange`,
reporting `document.hasFocus() && visibilityState === "visible"`. It never prevents, stops or
consumes an event, so it cannot take a key from the pane, and it ignores a press inside an element
marked `data-review-no-activity`, which the Pause / Resume button is, so its own press does not
first resume an idle timer and then have its action undo that. *Only review surfaces count:* each
message says whether the target is inside an element marked `data-review-surface` (the Queue
table with its strip and pane, the code viewer, the stacked view), per kind so a click elsewhere
cannot use up the second of a key inside; `parse_clock_message` drops activity outside one, so a
key on the Conventions panel neither credits time nor resumes an idle timer. (Not surfaces: the
stats view, the rule hub, the finding-detail modal, the other panels. Time between two activities
inside a surface is still credited whole when under the limit, so a short visit elsewhere between
them is counted.) `ClockEvent` (`Activity`,
`Focus(bool)`) is the pure interface and `ReviewTimer::apply` the pure reaction, tested with no
window; that wry actually delivers the focus and blur events on a real window switch is a manual
check.

*The strip.* `ProgressStrip` gained `eta`, `timer` (`TimerStripView`: the state text and the
button's word), `on_toggle_timer` and `on_open_stats`; `LiveProgressStrip` (`review.rs`) is the
component that reads the timer's signals, so the table does not. The button is a native `<button>`
(in the Tab order, no key of its own, so the pane keeps every key), and after it is used the pane
gets DOM focus back. The control (`TimerControl`: the state text and the button) is ONE component:
the strip draws it, and so do the code viewer and the stacked view, which cover the strip
(`OverlayTimerControl` finds the one timer through a context the results view provides). Pressing it
in an overlay toggles the same timer and returns the keyboard to that overlay with `focus_element`
(not while the overlay's reason prompt is open: the prompt owns the keyboard). Enter and Space stop
at the button, because the overlays claim them (Enter opens a card, Space checks one); every other
key bubbles, so Esc and the arrows still work with the button focused.

*The estimate* (`eta(undecided, recent_active_ms) -> Option<Duration>`): `None` until
`ETA_MIN_DECISIONS` (20) decisions exist; else the median (mean of the middle two for an even
count) of the last `ETA_WINDOW` (50) samples times the undecided rows. A sample is one per
DECISION EVENT (`ReviewLog::review_samples`, the last 50 kept): the per-row figure of that event, so
a 30-row stack confirm is one decision of the 50 and not thirty. A decision with no measured active
time (made while the timer was paused) adds no sample, since it says nothing about pace. The text is `eta_text`: `about 3h 10m left at your pace`, to the
nearest minute, or `less than a minute left at your pace`. Nothing is drawn when no row is left.
It reads past decisions only, so it shows whether or not the timer is running. Caveat: a batch
contributes one sample at the amortised per-row figure, so a run of many bulk decisions still pulls
the median down; that is the reviewer's pace if he keeps bulk-deciding and optimistic if the rest
are single judgment rows.

*The stats view* (`review_stats::ReviewStats::compute(log, queue_findings, dispositions)`, the
`ReviewStatsModal`, opened by the strip's "Review time" button). Per repo and per group type
(`defect`, `deviation`, `unspecified`, from the group's findings) it sums the groups' `active_ms`;
per severity it sums the per-row `review_decision_ms` by the row's severity, because a group can
hold several severities and only a row knows its own. Time on a group not yet ended in a decision
is in the first two tables and not the third, and `unattributed_ms` says how much, so they
reconcile. "Save stats JSON" writes `{ "review_stats": { ... } }` to a place the operator picks
(`save_csv`); that file and the draft are the only internal places the data lives. Group type
is the kind only (no deterministic-vs-advisory split: that distinction is in the `ui` crate's
`is_enforced_floor`, not in core).

*Internal only: how it is enforced.* Four layers. (1) `camerata_api_types::review_timing` lists
every field name the internal shapes serialize (`INTERNAL_ONLY_KEYS`) and the phrases the stats
view shows (`INTERNAL_ONLY_PHRASES`); the names are distinctive (`review_*`, `reviewed_*`,
`*_active_ms`) so a scan has no false positives. `camerata-ui-core` tests that every key the log
and the stats JSON write is on that list and every listed key is written, so a field added to the
internal shapes and not listed fails there. (2) The server's `release_gate::internal_only_tests`
build a real package (workbook, `json/inspection.json`, `manifest.json`, README, every CSV and JSON
dataset, the PDF member, the PDF's data and the shipped Typst template) and assert none of those
names or phrases appears anywhere in it, including every part of the workbook, and
`the_scan_reaches_every_surface` plants a listed name on each surface to prove the scan finds it
there. (3) The chat context (`GET /api/projects/active/context`) returns the in-progress draft as
`draft_json`; it is built by `without_internal_review_data`, which removes the log, because that
payload exists to be put in front of a model (tested). (4) By construction: the export request (`export_product_zip`) carries `dispositions` and
`options` only (a test asserts the body's keys), and `FindingView` and the Queue CSV carry no such
field (tested). The PDF is checked through its data (the template's only input) and, when Typst is
installed, through its rendered text (`tests/release_gate_pdf_text.rs`: a clean package's extracted
text names none of it; `release_gate/pdf_text_bypass_tests.rs`, inside the release module because only
it can compile a hand-built `data.json`: a name put into a rendered string is found, so the check can
fail).

**Order presets** (work order B.4; `camerata_ui_core::order_preset`, `recut_table` and
`group_columns` in `scan.rs`, `table::apply_grouping`). `OrderPreset` is `Curated` (default),
`ByFile`, `ByRule` or `CriticalFirst`; `order_findings` / `order_rows` are the orders and
`OrderPreset::grouping` is the grouping, which `group_columns` maps onto chorale columns (rule is
always the hidden `RULE_GROUP_COLUMN`). Every order leads with enforcement status, then: curated
and critical-first are `queue_sort_key` (critical-first is the curated key ungrouped, since that
key is severity-led); by file is path, rule id, line; by rule is rule id, severity, path, line.
chorale builds a group at its first row, so row order is group order. The preset is a
`Signal<OrderPreset>` lifted into the results view, saved in `OnboardingDraft.order_preset`
beside `triage_view` (`serde(default)`: an older draft reads as `Curated`; the server stores the
draft opaque). At mount the rows are built in the preset's order and `CamerataTable` is given its
grouping (and `load_all`, so a flat list is one view the cursor can walk end to end). Changing the
preset on a live table runs `recut_table`: `set_rows` with the same `RowId`s reordered (selection
put back, since `set_rows` clears it), `clear_sort` (a column sort would hide the new order),
`apply_grouping` (the sequence `CamerataTable` runs on mount: group, load all, collapse), then
`reach_finding` on the cursor's key, which opens only the groups that hold it. The cursor holds a
finding key and is resolved against the visible rows, so the pane's existing rule keeps it on the
same finding. That key is `triage::focused_key(cursor, visible)`, the RESOLVED focus, used by
every reader of "the focused finding" (the pane row, the rule, the context request and the
re-cut): the stored key goes stale when a disposition removes its row, and a re-cut aimed at it
would leave every group shut and the pane blank (a mounted test decides a row, re-cuts and checks
the neighbour is shown). After the re-cut the table is scrolled so the cursor's row sits in the
upper third (`cursor_scroll_top`, the viewer's `scroll_top_for_line` over the table's own row
height and viewport, applied to the container with `scroll_table_js` since `set_rows` zeroes the
scroll); the select returns keyboard focus to the pane through `focus_detail_pane`. The saved
`order_preset` and `triage_view` are read through `camerata_ui_core::lenient::deserialize`: a
value a newer build wrote that this one does not know is the default instead of a draft that fails
to load (the dispositions would look lost). `order_indicator_text` names the preset's order (and,
under a column sort, what lies underneath); no order text contains an em-dash (tested).

*The flat cut at scale.* Critical first mounts every row in one view (page size 5000), but chorale
renders only the rows in the scroll window: measured on 3,000 findings, mounting takes about 70 ms
in a debug build and the HTML holds 16 row elements (94 KB), not 3,000. No virtualisation work is
needed.

Every parser that recurses over a client file (syn, the tree-sitter walkers, the clone tokenizer,
the enclosing-block resolver) sits behind one bracket-depth guard, `camerata_checks::extract::nesting`:
nesting deeper than 64 (Rust) or 400 (TS, JS, Python) is treated as unparseable instead of
overflowing the stack, which would abort the process. The highlighter additionally skips a source
nested over 1,000 deep or with a line over 20 KB, and cancels tree-sitter at its 250 ms budget.

**UI** (`crates/ui/src/source_ui.rs`, `workspace.rs`, pure logic in `camerata_ui_core::source`): the
Workspace repo card has four states, a Danger zone with the typed confirmation, the re-fetch dialog and
"Rescan changes"; every control that needs the source shows the same explanation (`scan_block_text`)
while a repo is deleted.

**Tests.** `client_source/*_tests.rs` (guard, delete, status, read, refetch, rescan, readiness),
`client_source/e2e_tests.rs` (`purge_completeness_no_client_file_remains_in_any_known_location`,
`project_fully_usable_after_source_deletion_e2e` (always runs),
`exports_regenerate_from_the_stored_report_after_source_deletion_e2e` and
`export_product_works_after_restart_and_records_package` (need `typst`; each prints SKIPPED when it is
missing), `exports_never_touch_resolve_repo_dir_or_read_the_repo`), `client_source/resurrection_tests.rs`, the SSR tests in `crates/ui`.
`exports_never_touch_resolve_repo_dir_or_read_the_repo` stays a source scan (#281): the crate root
itself calls `workspace::resolve_repo_dir`, so every module of `camerata-server`, the exporters
included, can name it, and Rust privacy cannot hide an item from one sibling module. It can become a
compiler rule only once the exporters live in their own crate; the item moved to #279 (its
visibility step).

### SQLite (`camerata-persistence`)

`crates/persistence` uses `sqlx` with the `sqlite` feature. It provides
structured storage for provenance/audit artifacts (`artifacts.rs`), the run log,
and task/story state. The in-memory and JSON stores handle live session state
(fast, no schema migration needed); SQLite handles longer-lived audit provenance.

### Observability and the governance audit trail (2026-07-08)

`crates/persistence/src/governance_event.rs` adds a `governance_events` SQLite table and a
`GovernanceLog` store: `record()` writes one row (`run_id`, `story_id`, `ts`, `kind`, `severity`,
`actor`, `rule_id`, `reason`, `detail`); `by_run(run_id)` reads a run's events in order; `recent(limit)`
reads the most recent events across all runs. This is a READ-BACK log, distinct from the
write-only `enforcement_catch` provenance ledger above it.

**Where it opens, and the first launch (#858).** `AppState::from_env` opens the log, the feedback
store (`feedback.db`) and the orchestrator decision log (`orchestrator_decisions.db`) in the data
folder (`<data dir>/camerata`) through `AppState::open_data_folder`, which first makes that folder,
readable by its user only, when it does not exist yet. On a brand new data folder (a first launch,
or `CAMERATA_DATA_DIR` pointing at an empty folder) all three open, so governance events are
recorded from the first session. When the folder cannot be made, that is logged as an error and each
store that then fails to open still warns that it could not open and that its events will not be
recorded this session: they are never lost without a word. `data_folder_first_launch_tests.rs` pins
both.

The governed-dev lifecycle is instrumented end to end, every row correlated by run id
(`crates/server/src/api_agent_driver/tools.rs`, `dev_implement_run.rs`, `stall_sweep.rs`, `lib.rs`):
`gate_deny` (carrying the human-readable denial reason, never a hash), `gate_allow`, `agent_step`
(one row per tool call), `run_started`, `run_finished`, `layer2_bounce`, `check_failed`,
`escalation_raised` (carrying the agent's own justification), `escalation_answered`, `sign_off`, and
`stall_cancel`.

A `tracing`/`tracing-subscriber` stack is initialized (stderr-only via `with_writer(std::io::stderr)`,
so it never collides with `crates/gateway`'s stdio MCP transport) in both `crates/server/src/main.rs`
and `crates/gateway/src/main.rs`, each honoring a `CAMERATA_LOG` env filter (falling back to the
standard `RUST_LOG`, then `"info"`).

**Read path:** `GET /api/runs/:id/events` and `GET /api/governance/events` (`crates/server/src/lib.rs`);
`Client::run_events`/`Client::recent_events` (`crates/client/src/lib.rs`); the `events`/`recent-events`
CLI subcommands (`crates/cli`); the `run_events`/`recent_events` MCP tools (`crates/mcp/src/lib.rs`);
and a `GovernanceEventsPanel` Dioxus component (`crates/ui/src/cockpit/live_run.rs`) rendering the
per-run event table in the cockpit.

### AppState composition

`camerata_server::AppState` (`crates/server/src/lib.rs`) assembles all stores
into the Axum state. `AppState::from_env()` is the real runtime path: it resolves
`dirs::data_dir()` and passes store paths there; it also selects the worktracker
provider from the environment (`CAMERATA_GITHUB_TOKEN` present → GitHub; else
native in-memory). `AppState::seeded()` is the test/demo path.

### Feature flags (`crates/server/src/feature_flags.rs`)

`FeatureFlags` is an **opt-out** model: every field defaults to `true` and is OFF
only when explicitly set to `false`. Sources, highest-priority first: env override
(`CAMERATA_FEATURE_<UPPER_NAME>=false`), then `.camerata/features.toml` (or the
`feature_flags` section of `settings.json`), then the `true` default.

The one shipped flag is `soc2` (`CAMERATA_FEATURE_SOC2`) — the SOC-2 gap-analysis
lens in the deep audit tier (`run_deep_tier`). Although the field's CODE default is
`true`, **Camerata ships with SOC-2 OFF**: the repo's `.camerata/features.toml`
contains `soc2 = false`. The SOC-2 lens code is retained; only its runtime
execution is gated. Exposed read-only over `GET /api/feature-flags`. Nothing in
Camerata treats SOC-2 as on-by-default in the shipped build.

---

## 8. Apply / PR / git layer

### `arm.rs` — governance file emit

`crates/server/src/arm.rs` renders the project's adopted rules into the files an
agent reads: `AGENTS.md` (prose rules) and `CONVENTIONS.md`
(structured/mechanical rules), plus a `.camerata/rules.json` gate config listing
the armed rule ids.

`render_rule(r: &ArmRule)` emits a block in the camerata-ai format:
`### {id} — {title}`, then the directive, then (mechanical only) a
`_Conformance:_ <test>` line. Architect-only fields (options, decision rationale)
are never emitted — the agent sees one unambiguous instruction, not the curation
surface.

Scope partitioning: only `scope = "repo-local"` rules are emitted into repo
files. Cross-repo and process rules live in the project store and are read by the
integration/VCS-action gates directly.

### SSOT emit reconciliation — what apply writes to the repo

The `arm_files_for_repo` function is the single entry point for everything the Apply step commits
to the `camerata/onboard-governance` branch. The complete set of emitted files is:

| File | What it is |
|---|---|
| `AGENTS.md` | Prose rules — the agent's in-context directives. |
| `CONVENTIONS.md` | Structured, mechanical, and architectural rules — citable conventions + CI conformance notes. |
| `.camerata/rules.json` | Gate config: the list of armed rule ids. A separate concern from the executable check manifest. |
| `.camerata/baseline.json` | Accepted pre-existing debt snapshot (written once at first apply). |
| **`.camerata/checks.toml`** | **The real `CheckManifest` / `ManifestCheck` TOML** that `manifest::load_manifest` (`crates/checks/src/manifest.rs`) round-trips. Each applied CI-tier rule (mechanical or architectural) becomes one `[[check]]` entry. Mechanical rules populate the `command` field from the rule's conformance hint; architectural rules emit a commented TODO placeholder for the team to fill in. |
| **`.github/workflows/camerata-gates.yml`** | **The real CI workflow**, generated by `workflow_gen::generate_gates_workflow(&manifest, stack)` — the same function the `/api/projects/active/generate-ci-workflow` endpoint uses. Not a stub; this is the actual Layer-4 CI gate. |

**What was removed.** An earlier version of `arm_files_for_repo` emitted `.camerata/ci-checks.json`
(a JSON array of CI-tier rule metadata consumed by nothing in the runtime) and
`.github/workflows/camerata-governance.yml` (a placeholder scaffold that printed rule names with
the message "wire each rule's enforcement manually"). Neither was consumed by Layer 2 or Layer 4;
they are replaced by the files above and are no longer emitted.

**The closed loop.** Before this change, the apply step and the runtime consumed different files in
different formats, so the governance apply loop was never closed end-to-end. Now:

```
arm_files_for_repo()   produces   .camerata/checks.toml
                                          |
                     +-----------+--------+
                     |                    |
            Layer 2 (in-loop)      Layer 4 (CI)
       manifest::load_manifest()  generate_gates_workflow()
          ManifestCheckRunner       camerata-gates.yml
```

Both consumers read from the same `ManifestCheck` structs that `arm_files_for_repo` serialized via
`toml::to_string`. Round-trip fidelity is structural: `ManifestCheck` and `CheckManifest` both
`#[derive(Serialize)]` (added to `crates/checks/src/manifest.rs`), so a serialization error is a
compile-time or immediate runtime error rather than a silently malformed TOML that `load_manifest`
would reject. Any rule an architect applies in the UI is immediately reflected in the manifest the
Layer-2 dev-loop gate reads and in the generated Layer-4 CI workflow file. The *registration* (a
`[[check]]` entry exists from the moment of apply) is what is automatic, **not the CI enforcement
itself**.

**Apply SCAFFOLDS the CI layer; it does not auto-enforce it.** The distinction matters for accuracy:
`arm_files_for_repo` *generates* the workflow file (`camerata-gates.yml`) and the `checks.toml`
manifest, and onboarding *files wiring stories* (the two GitHub issues above), but Layer-4 CI is
**not enforced on apply**. Mechanical rules get a runnable `command` from the conformance hint;
**architectural rules emit a commented TODO placeholder** with no executable check until the team
defines one. Adoption is a deliberate team step: review and commit the workflow, provision the
linters, and write the bespoke architectural checkers. The workflow FILE is generated (true); CI
enforcement is opt-in and manually wired (the correction). Layer 2 picks up a filled-in check
automatically because it runs the same manifest, but a TODO-placeholder architectural check enforces
nothing at either layer until a real command is supplied.

See `docs/decisions/2026-06-23_ssot_emit_reconciliation.md` for the full rationale and
alternatives considered.

### `workspace.rs` — local checkout and git controls

`crates/server/src/workspace.rs` manages the local working copies under the
workspace root. Each repo clones to `<workspace_root>/<owner>/<repo>`. Git is
driven by shelling out to the system `git` binary (gets the user's credentials
and SSH config for free).

Token safety: `authed_url` (for transient clone/fetch/push) embeds the
`x-access-token` in the URL but is never written to `.git/config`. `clean_url`
(the token-free HTTPS remote) is what persists on disk.

Key functions:
- `repo_dir(root, repo)` — `root.join(repo)` (so `<root>/owner/repo`).
- `checkout_status(root, repo)` — reads branch + dirty state without hitting the
  network.
- `apply_local_and_push` — creates a local branch and pushes it; no PR is opened.
- `open_branch_pr` — creates a GitHub PR for the pushed branch.

Git controls exposed via the API routes (issue #37): `git/branches`, `git/log`,
`git/checkout`, `git/commit`, `git/push`, `git/pull`, `git/cherry-pick`.

### Git handling without a system git (#587)

The rulings on #587: the owner's of 2026-11-27 (Camerata needs nothing installed beside it) and
the PO's of 2026-12-01 (the inspection's own git reads, then the delta rescan's diff, move to
gitoxide rather than require git). Camerata neither downloads git nor requires it. Git work moves
into the process through gitoxide (the `gix` crate, declared once in the workspace `Cargo.toml`
with no default features). Where gitoxide does not cover an operation, the V1 fallback is to
require the system git, and a pre-flight check refuses in one plain line before any model call.

**The current folder.** gitoxide reads the process's current folder on every open, discovery, init
and clone (gix 0.91 has no open that avoids it), where the system git never did. A server started
in a folder that is later removed would otherwise fail to read any repository ("not a git
repository (Could not obtain the current working directory)"). Every gitoxide entry point therefore
goes through `camerata_checks::repo_path`: when the current folder is gone (`NotFound`), the process
moves to the system temporary folder (or `/`) and logs one warning naming it, so a relative read
made afterwards resolves there; any other failure to read the folder is returned. A relative
repository path is made absolute once against the current folder, and is an error when that folder
is gone. Absolute paths are unaffected, and nothing changes while the folder exists.
`client_source/current_folder_tests.rs` and `janitor_gone_folder_tests.rs` prove it in child
processes whose current folder has been removed.

**Through gitoxide (no git program):**

| Operation | Where | gitoxide |
|---|---|---|
| Full-history clone of a repo for a re-fetch: every branch, no depth, origin rewritten to the tokenless URL, the reflog scrubbed of the token | `client_source/remote.rs` `clone_full_from` | `clone::PrepareFetch` with `Shallow::NoChange`; the recorded fetch refspec must be `FULL_CLONE_REFSPEC` (`+refs/heads/*:refs/remotes/origin/*`) or the clone is refused; `gix::config::File` rewrites `remote.origin.url` |
| The remote probe: default branch and head (what `git ls-remote --symref <url> HEAD` gave) | `client_source/remote.rs` `probe_remote_from` | a `HEAD` ref map from a throwaway bare repository; `remote_head_from_refs` reads the symbolic `HEAD` |
| Fetch one commit by id, no tags | `client_source/remote.rs` `fetch_commit_from` | an object id refspec, `Tags::None` |
| Is this folder ignored (what `git check-ignore --quiet` gave) | `checks/src/janitor.rs` `check_gitignore_status` | `Repository::excludes`; a tracked path, or a folder holding a tracked file, is NOT ignored (git answers the same) |
| Which worktrees are registered (what `git worktree list --porcelain` gave) | `checks/src/janitor.rs` `registered_worktree_paths` | `Repository::worktrees`; an unreadable registration makes the whole list unreadable, so the janitor fails closed |
| The re-fetch's checkout probes: the head, the branch, whether a commit exists (`<sha>^{commit}`), how many commits are newer (`rev-list --count a..b`) | `client_source/git.rs` `head_sha`, `head_branch`, `commit_exists`, `commits_between` | `gix::discover` (walking up as git does), refused as git refuses another user's repository (`open_trusted`: dubious ownership); a revision walk with the older commit hidden |
| A checkout's `origin` (what `git config --get remote.origin.url` gave), for the source status, the deletion guard and adding a folder in the app | `workspace.rs` `detect_origin`, `client_source/git.rs` `origin_url_blocking` | the repository's config snapshot over the user's and the system's; a folder in no repository has no origin, as with git |
| Checking out the inspected commit, detached, in the clone a re-fetch just made (what `git checkout --detach` did) | `client_source/refetch.rs` `checkout_detached_blocking` | `index_from_tree` and `worktree::state::checkout`, then `HEAD` moved to the commit. Refused when a tracked file is changed, and, before anything is removed, when one of the commit's files would land on something untracked (gitoxide writes over an existing file whenever the folder is not empty). Only tracked files are removed, and a folder only once it is empty |
| The inspection's commit stamp: commit, branch (`HEAD` when detached, as `rev-parse --abbrev-ref`), dirty flag (as `status --porcelain`: a change, or a file neither tracked nor ignored), origin, default branch | `onboard.rs` `capture_audited_ref` | `head_id`, `head`, `status(...).into_iter`, `refs/remotes/origin/HEAD`; no command the repository's configuration names runs (no `core.fsmonitor`) |
| The history count of a secret's file (what `git rev-list --all --count -- <path>` gave) | `onboard.rs` `commits_touching_paths` | one walk per repository for every secret path, from `HEAD` and every ref, with git's default history simplification: a commit counts when the path differs from each parent; a merge that keeps one parent's version follows only that parent. Each commit is read once, with a 64 MiB object cache. A commit the repository lists as shallow is a root, as for git, and the finding then says the history it counted is partial (a shallow copy) |
| The tracked file list (what `git ls-files -z` gave), for the reader's union of committed files a `.gitignore` hides | `onboard/files.rs` `git_tracked_files` | the index (`index_or_empty`), narrowed to the folder asked for when it is inside the repository; an entry in conflict is named once |
| The dependency files osv-scanner and the code tools are given (what `git ls-files -z` gave in `scan_mirror.rs`) | `scan_mirror.rs` `dependency_files` | the same index read, so a committed lockfile under `vendor/` is given and an untracked or ignored one is not |
| The delta rescan's changed files (what `git diff --name-status -z -M <inspected> HEAD` and `git status --porcelain -z --untracked-files=all` gave) | `client_source/rescan.rs` `changed_paths` | `diff_tree_to_tree` between the two commits' trees and `status` with every untracked file. Renames are not paired: a rename is its deletion and its addition, the same two paths `-M` names. A submodule that changed between the commits, any submodule in the index and an untracked folder or nested repository are refused: each is one folder path to git, while the reader reads every file under it, so a list naming the folder would count those files as unchanged. Any submodule in the index is refused, not only a changed one, because a status follows the repository's own settings (`ignore = dirty`, `untracked` or `all` in `.gitmodules`, `diff.ignoreSubmodules`) and reads a nested submodule with its own, so it can hide an edit inside one. A repository with a submodule is therefore always rescanned in full |

HTTPS goes through gitoxide's reqwest transport: reqwest 0.13 (the major gitoxide pins, beside
the workspace's 0.12) with `rustls-no-provider`, and `remote.rs` installs rustls' ring provider
once (`ensure_tls_provider`), the provider the 0.12 client already compiles. No aws-lc and no
system TLS library come in. Certificates are checked against the operating system's trust store
(`rustls-platform-verifier`), and proxies follow the usual `HTTPS_PROXY` variables. A step never
prompts and never runs a credential helper: every credential request is answered with none
(`no_credentials`), so the token travels in the URL or not at all. gitoxide refuses to send URL
credentials over plain HTTP, which is why the token can only ever reach an HTTPS remote. A blocking
gitoxide step runs on `spawn_blocking` with a stop flag set when the calling future is dropped
(`StopOnDrop` in `remote.rs`, `client_source::git::blocking_until_dropped` for the reads of an
inspected repository: the counterpart of `kill_on_drop`). Every failure message is the full gitoxide
error chain, redacted by `redact_token` and then classified by `classify_git_failure`, which reads
gitoxide's wording (`Received HTTP status 401/403/404`, `No credentials were returned`) beside
git's own.

Before this change, a machine with no git on `PATH` made the janitor read "worktree list failed" as
"no worktrees", so every live worktree under `.camerata-worktrees` was an orphan candidate. The
gitoxide read returns `None` when it cannot read the list, and both callers fail closed on it.

**No silent empty answers.** A folder in no repository has no commit stamp, no tracked list and no
history line, as before. A repository that is there (a `.git` at the folder or above it,
`client_source::git::in_a_repository`) but that gitoxide cannot read is never taken for that: each
read that failed is a coverage note on that repository under the pass name `git read`
(`onboard::GIT_READ_PASS`), naming the read and the reason. A dirty flag that cannot be read marks
the tree as having uncommitted changes, never as clean. A dependency file list that cannot be read
stops the dependency audit and the code tools for that repository with the reason, never a
silent walk in its place. A delta rescan whose changed-file list cannot be made, or meets a case it
does not handle (a rename it was told not to pair, a path that is not UTF-8, a
submodule, an untracked folder or nested repository), rescans that
repository in full and says so in the run's notes (the PO's ruling): never a partial delta.

**A machine with no git has no git identity.** The detached checkout's `HEAD` reflog line needs a
committer, so when the configuration names none Camerata names itself (`Camerata
<camerata@localhost>`). The empty PATH tests run their child with an empty home and no git
configuration for the same reason.

**Still on the system git** (`client_source/git_requirement.rs` `STILL_NEEDS_SYSTEM_GIT`, tested):
a remote that is a folder on this computer (`file://`). gitoxide reads such a remote by starting
`git-upload-pack`. Production remotes are GitHub over HTTPS; only tests and `GitRemotes` overrides
use a folder. `remote.rs` checks for git before such a step and refuses with the pre-flight line.

**The pre-flight check** is `git_requirement::check(needed, git_found)`, a pure function: `Ok` when
nothing is needed or git is installed, else one line ("This needs git, which is not installed on
this computer. Camerata uses git only for ... Install git and start it again. Nothing was sent to
a model."). `git_on_path` looks for the program on a PATH value without starting it.
Every run start calls it beside the machine check, through `ToolEnv::git_refusal(sources)`: the
command line's real run (`provision_run_tools`), `camerata inspect --plan-only` and the app's
synchronous scan and audit job (`crates/server/src/lib.rs`). The needed list is
`operations_for_inspection(sources)`, which is empty: an inspection reads its folders through
gitoxide and fetches nothing through `remote.rs` (the PO's ruling of 2026-12-01: the inspection's
own reads move to gitoxide rather than require git). A test-only seam
(`ToolEnv::with_system_git_for_test`) gives a run a need and an empty PATH, so the refusal at each
start is tested.

**Tests with an empty PATH.** `janitor_no_git_tests.rs`, `remote_no_git_tests.rs`,
`refetch_no_git_tests.rs` (the whole re-fetch for both targets and the deletion guard staying
refused), `onboard/git_reads_tests.rs` (the inspection's reads) and `git_requirement.rs` each
re-run their key test in a child process whose `PATH` is empty and require that the child cannot
start `git`. The remote tests serve a gitoxide-made repository over
git's smart HTTP protocol (version 1) from a small server inside the test on 127.0.0.1, with a
pack written by the test itself, so neither side has git and nothing touches the network.

**Agreement with the system git.** Every gitoxide read of an inspected repository is compared with
the system git's answer on fixtures built inside the tests, with no network. `onboard/git_reads_tests.rs`
covers the stamp in every dirty state (clean, a file touched but not changed, only an ignored file
new, an untracked file, a changed file, a staged change, a detached `HEAD`, nothing committed yet),
the origin and default branch, the tracked file list from the root and from a folder inside it
(names that are not UTF-8 included, on Linux only: macOS refuses to create such a name, so the
Mac runs every other case) and the history count of each path (a merged branch, a merge
that drops a side branch's change, a mode change, a rename, a file removed and added again, a file
under an LFS filter holding a pointer, a count asked from a folder inside the repository). Further
fixtures cover a shallow copy (the count stops at the boundary and says partial), a submodule
initialized and not and a linked worktree as the inspected folder. `client_source/rescan_diff_tests.rs`
compares the delta rescan's changed files on added, deleted, renamed, mode-only and binary
changes, a subfolder, paths with spaces, a staged file, a staged rename, an unstaged edit,
untracked files and an ignored one. It also checks that the rescan refuses, and so the folder is
read in full, for a submodule (an edit inside it under each `ignore` setting and
`diff.ignoreSubmodules`, a submodule replaced by a file, a staged removal and a staged pointer
move) and for an untracked nested repository. Git configuration is isolated on both sides
(`test_git::isolated_git_config`: an empty home, no system configuration, no `GIT_CONFIG_*`
variables), so a machine's global excludes file or LFS filter cannot change an answer. These tests
need a system git to compare against: where none is installed they print `SKIPPED` and return
(never marked ignored).

**Speed.** `perf_history_and_stamp_beside_the_system_git` in `onboard/git_reads_tests.rs` is an
on-demand harness (`CAMERATA_PERF_REPO`, `CAMERATA_PERF_PATHS`, `--ignored`) that times the history
count and the stamp beside the system git on a repository on disk. On rust-lang/cargo (24,803
commits, a release build, one run on a 4-core Linux container, 2026-12-02): the history count of
four paths took 328 ms in one walk against 598 ms for git's four `rev-list` calls, and the stamp
with its dirty flag 25 ms against 19 ms for git. A debug build is several times slower (2.5 s and
0.6 s): dependencies are not optimized there.

**Other shell-outs, still on the system git:** `workspace.rs` (clone, fetch, checkout, commit,
push, pull and the git controls of governed development), `update_branch_run.rs`,
`dev_implement_run.rs`, `routes/runs.rs`, `onboard/greenfield.rs`, `client_source/purge.rs` and,
in `client_source/git.rs`, the deletion guard's and the status card's reads of uncommitted work,
stashes, unpushed commits and linked worktrees (`dirty_file_count`, `stash_count`, `unpushed`,
`common_dir`, `linked_worktrees`). They are development controls or deletion. Without git the
status card shows a re-fetched clone as clean (it is) and deleting a source is refused at the
worktree check, with nothing removed (tested).

Three readers of an inspected repository still use the system git and degrade without it (#587
follow-ups #733, #734 and #735): the finding code view at the inspected commit (`onboard/finding_context.rs`, `git
ls-tree` and `git cat-file`: the view falls back to the stored snippet with its reason), the
symbol references beside a finding (`onboard/symbol_refs.rs`, `git grep`: not available) and the
resume's tree check (`run_store::tree_state`, `git rev-parse`, `git status` and `git diff`: the
tree reads as no commit and not clean, so a resumed run is refused rather than run on a tree it
cannot vouch for). None of them changes a finding or a report.

---

## 9. Project portability

A project can be exported as a single JSON blob (`GET /api/projects/:id/export`)
and imported on another machine (`POST /api/projects/import`, which upserts).

What travels: the project id, name, repos list, `ProjectRuleset` (all rule
selections + custom rules), and the `onboarded` set.

What does NOT travel: `settings.json` (`workspace_root` and `repo_paths` are
machine-local). After import on a new machine, the architect must set the
workspace root and optionally override per-repo paths if repos live outside the
standard `<workspace_root>/<owner>/<repo>` convention.

Repo health (`GET /api/projects/:id/repo-health`) checks which repos are cloned
and reachable on the current machine, so path issues are surfaced immediately.

**Override-aware resolution and the link endpoint.** `workspace::resolve_repo_dir(override, root, repo)` is the one resolution primitive: the per-repo path override wins, else `<workspace_root>/<owner>/<repo>`, else `None`. Both the Workspace status path (`checkout_status_resolved`) and the readiness/health path (`repo_resolution`) build on it, and both count a folder as the repo's clone only when it is a git checkout whose `origin` matches `owner/repo`, compared with `eq_ignore_ascii_case` on the parsed `owner/repo` (the same invariant `validate_link_target` enforces; a mismatch there was the stuck-paused bug). `checkout_status_resolved` never hard-fails on a missing workspace root: a repo can resolve via its override alone. `POST /api/projects/:id/repos/:repo/link` (handler `link_repo`) is the "link an existing clone" path: it calls `validate_link_target` (folder is a git clone AND its `origin` matches the repo) and records the folder as a per-repo override via `settings.set_repo_path` ONLY on success, returning the freshly derived readiness; on any failure it returns 400 with the reason and records nothing. It never clones.

**The repo path rule (#788).** `crates/server/src/repo_path_rule.rs` decides which local folder may be saved for a repository, following the PO ruling of 2026-12-05. (1) A folder inside a repository is refused: `enclosing_root_blocking` runs `gix::discover` from the picked folder and compares the repository's working folder (its git dir for a bare repository) with the pick, both canonicalized; when they differ the pick is inside a repository. `POST /api/git/detect-repo` and `POST /api/repo-path` answer `{ ok: false, code: "inside_repository", repo, root, message }`, where `repo` is the name the root itself would get and `message` is the PO's notice. A repository nested in another (its own `.git`) is its own root and is accepted. When a repository is there but cannot be read, the pick is refused with `code: "repo_path_unchecked"` and the reason (fail closed). (2) `settings.repo_paths` holds one folder per repository for every project on the machine, so a save never silently changes the folder another project reads. `projects_affected` takes the folder the repository resolves to now: the saved folder, or, with nothing saved, the workspace default `<workspace_root>/<owner>/<repo>` when `repo_resolution` finds it a checkout of the repository (with nothing resolving, a first save asks nothing; clearing when nothing is saved changes nothing). When the new path names a different folder (or clears a saved one) and a project other than the request's `project` lists the repository (in `repos` or `onboarded`), `check_save` answers `{ ok: false, code: "confirm_change", repo, projects, message }` and nothing is saved. The request's `confirm: true` (the app's **Change for all**) saves it. Rule 2 holds on every route that saves a folder: `POST /api/repo-path` (onboarding browse, **Resolve…**), `POST /api/onboard/greenfield` (below) and `POST /api/projects/:id/repos/:repo/link` (the readiness gate's **Select existing clone...**, the Workspace's **Link to this folder...**). The link route runs `validate_link_target` first, then `check_link` (the same `check_save` with the route's project left out of the list); its refusals carry `error` too, with 409 for `confirm_change` and 400 for the others, and its body takes an optional `confirm`. In the app, `RepoPicker` (onboarding, sent the open project) and `RepoHealthPanel` (**Resolve…**, sent its project) show either answer under the picker through `PathNoticeView`, and the readiness gate's `ResolveModal` and the Workspace's `RepoCard` show the link's `LinkOutcome::Confirm` through it too: **Use <name> instead** re-runs the pick on the root through the normal rules (the already-onboarded guard included), **Change for all** re-sends with `confirm`, **Cancel** sends nothing. A `repo_path_unchecked` answer on the onboarding browse is shown as a refusal under the picker (`RepoDetect::Refused`). While a pick's round trip runs its buttons are disabled and a second click is dropped, so a double click sends one save. In **Resolve…** the button is offered only when the enclosing repository is the one being resolved, so another repository's root is never saved as this one's folder. A `project` the request names must be the open project (`state.projects.active()`): any other id is refused with `code: "project_not_active"` before anything is read, since it would hide that project from the confirm. `RepoPicker` drops its notice when the open project changes, so a confirm shown for one project is never sent for another. A saved folder that is broken (unreadable) counts as a folder, so it asks; an unreadable workspace default checkout counts as nothing resolving (`default_checkout` returns `None`), so a first save then asks nothing. The greenfield scaffold (`onboard_greenfield`) takes a free-text name, so before it writes anything `greenfield_name_in_use` refuses (`ok: false`, a plain sentence, fail closed) a name that already has a saved folder or that a project other than the open one lists in `repos` or `onboarded` (compared without case); a fresh name scaffolds as before and sets its folder. The link route needs the folder's own `.git` (`validate_link_target`), so it never saves a subfolder. The edges are pinned by route tests (`repo_path_rule/tests/edges.rs`): a `.git` file whose `gitdir:` target is missing answers `repo_path_unchecked` and saves nothing; a symlink to a subfolder is refused naming the real root and a symlink to the root is accepted (discovery is physical and both sides are canonicalized); a folder whose `.git` is a file (a submodule or a linked worktree) is its own root. Round 3 pins: a greenfield name in use is refused with nothing written (`a_greenfield_name_with_a_saved_folder_is_refused_before_anything_is_written`, `a_greenfield_name_another_project_lists_is_refused_and_a_fresh_name_is_not`) and a save naming a project that is not the open one is refused (`a_save_naming_a_project_that_is_not_the_open_one_is_refused`). Settings keys for saved folders are case sensitive while the project match is not: a save under another casing makes a second key and asks nothing (no folder another project reads changes).

---

## 10. Issue Management → WorkItem → Unit of Work

The Governed Development surface is built in three layers, all provider-agnostic
at the core with a thin per-provider adapter on top.

### WorkItem — the normalized requirement (`crates/server/src/workitems.rs`)

A `WorkItem` is the normalized requirement/story shape the UI consumes, mapped
from ANY provider. It is the surface-level name for what the worktracker's
canonical story type IS; the underlying code type is still
`camerata_worktracker::CanonicalStory` and the full rename across the codebase is
deferred (cosmetic) — see the `from_canonical_story` note in `workitems.rs`. The
DTO:

```rust
pub struct WorkItem {
    pub id: String,        // stable, provider-namespaced: "github:OWNER/REPO#123"
    pub provider: String,  // "github" (the shipped adapter)
    pub repo: String,      // "OWNER/REPO"
    pub number: u64,
    pub title: String,
    pub body: String,
    pub state: String,     // "open" | "closed"
    pub url: String,
    pub labels: Vec<String>,
}
```

`workitems.rs` is the pure (no-I/O) mapping + identity layer:
`WorkItem::from_github_issue`, `WorkItem::from_canonical_story`, and the
`work_item_id_to_story_id` / `story_id_for` bridge that strips the `github:`
provider prefix so a work-item id `github:OWNER/REPO#N` maps to the UoW/story key
`OWNER/REPO#N`. Dedup-by-external-ref is thus a pure string identity on that key.

### The endpoints (registered in `crates/server/src/lib.rs`)

The old inline `/api/stories/adopt-issue` flow — where the UI typed an owner/repo
and an issue number — is **superseded** as the Governed Development surface. (The
`/api/stories/adopt-issue` route still exists in `lib.rs` as a token-free,
idempotent spine upsert primitive, but it is no longer the UI's adoption path.)
The new flow is: pull all open issues across the active project's repos, then
project a chosen work item onto a UoW. The handlers (in `lib.rs`, using the
`workitems` DTO/bridge) are:

- `POST /api/workitems/pull` — pull ALL open issues across ALL the active
  project's repos via the GitHub adapter (`github_issues::list_open_issues`),
  normalized to `WorkItem[]`. **Manual** (user-triggered), **no cache** — every
  pull is a full refresh. Degrades gracefully: no token / no active project / no
  repos returns an empty list with a hint message (never an error); a per-repo
  failure is skipped and the union of repos that resolved is returned.
- `POST /api/workitems/refresh` `{ work_item_id }` — re-pull ONE item from its
  source. Needs the token.
- `POST /api/workitems/comment` `{ work_item_id, body }` — comment back onto the
  source issue. Needs the token. (Echo suppression for write-back loops lives in
  the worktracker sync layer; see §12.)
- `POST /api/workitems/comments` `{ work_item_id }` → `{ comments: [{ author, body,
  created_at }] }` — fetch the issue's comment thread for the work-item modal. Backed by
  `github_issues::get_issue_comments`. Token-less / malformed-id / fetch-error → empty list
  (graceful at the endpoint layer, never an error).
- `POST /api/workitems/assignees` `{ work_item_id }` → `{ users: ["login", ...] }` — the repo's
  assignable users, driving the comment box's `@`-mention autocomplete. Backed by
  `github_issues::get_assignees`. Token-less / error → empty list (the dropdown simply never
  shows). The candidate set is GitHub's repo **assignees** (the practical mention set, not full
  org membership); per-provider mention search is FUTURE.
- `GET /api/uows` — list all Units of Work, each resolved with the `WorkItem` it
  references (from the story spine) and its lifecycle `stage`.
- `POST /api/uow/from-workitem` `{ work_item_id }` — create a UoW referencing the
  work item, **deduped by external ref**: if a UoW already exists for that work
  item it is returned with `created=false` (never a duplicate). The work item is
  also ensured on the canonical story spine (idempotent upsert) so `/api/uows`
  resolves it and the governed-dev endpoints have a story to run against.

GitHub Issues is the shipped adapter. Jira, Azure DevOps, and GitHub Projects v2
adapters exist in the worktracker port (§12) but are NOT yet wired as UX
adapters here — they are FUTURE.

### Unit of Work — the dev lifecycle (`crates/server/src/uow.rs`)

`UnitOfWork` is the dev-side projection of a story, keyed by `story_id` (the
external-ref-derived key above). It has grown well beyond a simple status; the
shipped struct carries:

```rust
pub struct UnitOfWork {
    pub story_id: String,
    pub branch: Option<String>,                 // git branch this work lives on
    pub dev_status: DevStatus,                   // New | InProgress | Done (coarse badge)
    pub stage: UowStage,                         // precise lifecycle (see below)
    pub decisions: Vec<DecisionRecord>,          // read cache; durable home is the ArtifactStore
    pub history: Vec<HistoryEntry>,              // every governed run, note, gate/stage action
    pub gate_provenance: Option<GateProvenance>, // frozen gate accounting from the last run
    pub sign_off: Option<SignOff>,               // architect's explicit QA sign-off (issue #21)
    pub evidence: Option<UowEvidenceRecord>,     // SOC-2 evidence from the last run (issue #53)
    pub updated: String,                         // RFC 3339 last-mutation timestamp
}
```

- `DevStatus` (New / InProgress / Done) is the coarse badge, orthogonal to the
  story's own tracker status: a story can be `Planned` (product) while its UoW is
  `InProgress` (dev started). The cockpit renders both.
- `stage: UowStage` is the precise governed-development lifecycle (Pillar 2):
  `Intake → Investigating → DecisionsApproved → Development → AwaitingQa →
  SignedOff`. It is mutated ONLY through the transition methods on `UowStore`
  (`begin_investigation`, `approve_decisions`, `start_development`,
  `finish_development`, and `sign_off`), each running the pure state machine in
  `crates/server/src/lifecycle.rs`. The decision gate (`approve_decisions` /
  `start_development`) blocks the move into development until every decision
  record is approved.
- `decisions` is a READ CACHE: the durable, version-tracked home for decision
  records and investigation notes is the central `ArtifactStore` (SQLite,
  `crates/persistence`), keyed by story id, when one is attached via
  `with_artifacts`. The inline field stays in sync as the back-compat carrier so
  an older `uow.json` still loads and is migrated into the store on first
  store-backed write.
- `sign_off` is recorded only by the deliberate architect action — Camerata never
  signs work off on its own. A critical SOC-2 evidence finding
  (`is_sign_off_blocked`) blocks the `AwaitingQa → SignedOff` transition until an
  explicit waive-with-reason.

`HistoryEntry` has `ts` (RFC 3339), `kind` (e.g. `"run"`, `"note"`,
`"gate_deny"`, `"gate_allow"`, `"stage"`, `"sign_off"`, `"provenance"`,
`"evidence"`), and `text`.

`UowStore` persists to `<data_dir>/camerata/uow.json` via an
`Arc<Mutex<HashMap<String, UnitOfWork>>>` with best-effort write-through; an
optional `ArtifactStore` handle backs decision/investigation history, and an
optional `PostStoryHook` (PROC-STORY-DOCS-1) can emit per-story docs at sign-off.
UoW API routes include `GET /api/uow`, `GET /api/uow/:story_id`,
`POST .../status`, `POST .../branch`, `POST .../history`, plus the lifecycle
transition and sign-off endpoints.

**Read vs. write store access (ROUTES-8).** READ handlers use a NON-creating getter:
`UowStore::get(id) -> Option<UnitOfWork>` (or `get_or_default(id)`, a transient `story_id`-stamped
UoW that is not persisted). A GET for an unknown/typo'd id returns a UoW-shaped body with nothing
written; it never materializes a phantom draft that would then leak into the list view. WRITE
handlers (author, attach, diagram-set, status/branch, publish, run start) use `get_or_create`,
which legitimately upserts and persists. `decisions_for` (a read) reads without inserting. See
`docs/decisions/2026-07-05_routes-correctness.md`.

### Config vs. data storage separation

Project **config** (transferable) and project **data** (local) are kept in separate stores:

| Category | Store / file | Transfers in export? |
|---|---|---|
| Project config | `projects.json` — repos, ruleset, onboarded state, `tier_map` | YES — the export is config-only |
| Units of Work | `uow.json` | NO — local to each developer |
| Story spine | `stories.json` (`InMemoryStoryStore`) | NO |
| Onboarding draft | `onboarding-draft-<project>.json` (one per project) | NO |
| Local repo paths | `settings.json` (`repo_paths`) | NO |

UoWs carry in-progress dev-lifecycle state (stage, branch, gate provenance, decision records, run
history, sign-off). Transferring them would cause two developers who import the same project to
inherit each other's half-finished work. Export stays config-only by design.

See `docs/decisions/2026-06-21_project_config_vs_data_separation.md`.

### HTTP error model (`AppError`, ROUTES-7)

Handlers that can fail return `Result<_, AppError>`. `AppError { status, err }` renders as
`(status, Json({ "error": err.to_string() }))`. The status is chosen at the failure site:

| Constructor | Status | Use |
|---|---|---|
| `AppError(e)` / `?` conversion | 500 Internal | a genuine internal fault (default) |
| `AppError::not_found(e)` | 404 | a missing resource (run/project/story/routine/escalation/...) |
| `AppError::bad_request(e)` | 400 | invalid request input (malformed repo, empty body, bad id) |
| `AppError::with_status(s, e)` | any | e.g. 409 Conflict for an already-resolved escalation |

The BODY shape (`{ "error": "..." }`) is stable across all statuses, so UI code that parses `{error}`
is unaffected by the status classification. Before ROUTES-7 every failure mapped to 500 regardless
of cause; the field always existed but the constructors that set 4xx were rarely used. See
`docs/decisions/2026-07-05_routes-correctness.md`.

### Investigation run (`POST /api/uow/:story_id/begin-investigation`)

The investigation run transitions the UoW from **Intake → Investigating** and then runs a single
gated investigation agent.

**Request:** `{ "model": "<id>" }` (optional body; `null`/blank/absent defaults to the active
project's `tier_map.strongest`).

**Response:** `{ "run_id": "<id>", "story_id": "<id>" }` so the UI can poll `GET /api/runs/:id`.

**Behavior:**
1. `state.uow.begin_investigation(story_id)` runs the lifecycle state machine. If the UoW is not at
   Intake, the handler returns `409` with the transition error and starts no run.
2. The model is resolved: caller → project `tier_map.strongest` → shipped strongest default.
3. A run entry (`mode = "investigation"`) is created in the `RunStore` and
   `investigation_run::execute_investigation_run(...)` is spawned.

The investigation runner (`crates/server/src/investigation_run.rs`) drives a **single** gated
`claude -p` agent built from the same fleet machinery as the dev run
(`camerata_fleet::governed_role("Investigator")`). It is NOT the multi-stage development fleet. The
agent's allowed tools are `gated_write` only; `Task`, `Write`, `Bash`, etc. are on the disallowed
list. The agent reads the issue/story, surfaces decisions and tradeoffs, and records its output
verbatim as an `InvestigationArtifact` note on the UoW. Decision-record extraction from that note
remains an architect action through the existing `POST /api/uow/:story_id/decisions` endpoint.

Without `CAMERATA_LIVE_BUILD=1` the runner records a clearly-labelled placeholder note; no real
`claude` process is spawned, keeping CI token-free.

### Tiered development run (`POST /api/stories/:id/run` with `tier_map`)

**Request (extended, back-compatible):**
```jsonc
{
  "model": "<string|null>",          // single-model path (existing back-compat)
  "tier_map": {                       // NEW: three-tier orchestrator path
    "strongest": "<model-id>",
    "balanced":  "<model-id>",
    "fast":      "<model-id>"
  }
}
```
Absent body, absent `tier_map`, or `tier_map: null` takes the existing single-`model` path. When
`tier_map` is present it takes precedence over `model`. The no-code-first gate runs before either
path is chosen; a `tier_map` does not bypass it.

**Tiered fleet wiring** (`crates/server/src/live_fleet.rs` →
`camerata_fleet::build_from_plan_with_tier_map`):

`execute_live_run_tiered` builds a two-stage plan: a **Lead implementer** task classified
`TaskKind::Backend` (→ `CapabilityBand::Strongest`) and a **Tester** task classified
`TaskKind::Test` (→ `CapabilityBand::Fast`). `build_from_plan_with_tier_map` resolves each task's
model from the `TierMap` via `tier::model_for_task`, then:

1. Identifies the **lead stage** — the first task that maps to `Strongest`
   (`orchestrator::lead_stage_index`).
2. Prepares an **orchestrator session** for the lead stage only
   (`orchestrator::prepare_orchestrator_session`): the lead's MCP config carries
   `CAMERATA_DELEGATE_ENABLED=1` and, as the `--delegate-models` argument, the tier→model JSON taken
   from the project's tier map, so the gateway boots in orchestrator mode and the `delegate` tool is
   live. The models travel as an argument, never as an environment variable.
3. All other stages (including delegate children) receive a standard non-orchestrator MCP config.
   Their `--allowedTools` excludes `delegate`.

### Governed `delegate` MCP tool (`mcp__camerata__delegate`)

**What it is.** The lead (orchestrator) agent has access to one additional tool:
`mcp__camerata__delegate`. It is registered on the gateway ONLY when the gateway boots in
orchestrator mode (i.e. for the lead stage's gateway process). Non-lead gateways refuse `delegate`
calls at the handler level.

**Input:** `{ "subtask": "<instruction>", "tier": "fast" | "balanced" | "vision" }`.

**The Designer (vision) tier.** Beyond the logic ladder (`fast` / `balanced` / `strongest`),
`delegate` accepts an OPTIONAL `"vision"` tier (alias `"designer"`) that hands visual / UI work to
the Designer band. This tier is **gated**: it is reachable ONLY when the active project's
`vision_enabled` toggle is ON **and** a vision-capable model is configured for the band. The fleet
emits the `"vision"` key into the gateway's per-tier model map (`DelegateModels`) only when both
conditions hold (`delegate_models_json` in `crates/fleet/src/orchestrator.rs`); otherwise the key is
omitted, `DelegateModels::resolve("vision")` returns `None`, and `delegate {tier:"vision"}` is
**refused cleanly, exactly like an unknown tier** (no new authority, no panic). The toggle controls
availability, not just configuration: a populated vision model with the toggle OFF still emits no key
and the band stays unreachable. The lead/orchestrator detects visual work and routes it here with the
HTML/Tailwind IR handoff described under [Designer (vision) band](#designer-vision-band-designerband)
below. A Designer child is spawned under the SAME gate contract as every other delegate child
(`gated_write`-only, worktree-jailed, depth-1, non-orchestrator).

**What the handler does** (`crates/gateway/src/delegate.rs::run_delegated`):
1. Checks the explicit **depth guard** (`depth < max_depth`; default `max_depth = 1`). Refuses with
   `DelegateError::DepthExceeded` if tripped, without spawning.
2. Resolves `tier → model` from the orchestrator config's tier-model map (case-insensitive).
   Refuses for unknown tiers without spawning.
3. Writes a per-child session (rules file + child MCP config). The child MCP config does NOT carry
   `CAMERATA_DELEGATE_ENABLED`, so the child's gateway is not in orchestrator mode.
4. Builds a `ClaudeCliDriver` with `orchestrator = false` (so `delegate` is absent from its
   `--allowedTools`) pinned to the tier's model and the shared worktree.
5. Spawns one `claude -p` child, captures its output, and returns it to the orchestrator.

**Depth guarantee — two independent layers:**
- **Structural (primary).** A delegate child is spawned with `orchestrator = false` and its gateway
  lacks `CAMERATA_DELEGATE_ENABLED`. The child structurally cannot delegate; depth is inherently 1.
- **Explicit counter (belt-and-suspenders).** `OrchestratorConfig` tracks `depth` / `max_depth`.
  `run_delegated` refuses at `depth >= max_depth` and threads `depth + 1` into the child's env.

**Escalation is parent-driven.** A child either completes its subtask or returns a message starting
with `INCOMPLETE:`. The orchestrator reads the tool result and decides to re-handle the work or
re-delegate to a higher tier. No child-to-parent callback exists.

**Gate preservation.** Every delegate child carries:
- `--allowedTools` = `gated_write` only (same as the orchestrator, minus `delegate`).
- `--disallowedTools` includes `Task`, `Bash`, `Write`, `Edit`, `MultiEdit`, `NotebookEdit`
  (unchanged from every other agent in the fleet).
- Same worktree jail (`CAMERATA_WORKTREE_ROOT`) and same rule subset as the orchestrator.
The raw `Task` tool stays disallowed for every agent, including the orchestrator. The `delegate` tool
is a governed spawn, not a bypass.

See `docs/decisions/2026-06-21_uow_be_increment1.md` and
`docs/decisions/2026-06-21_uow_delegate_tool_increment2.md`.

### AI story-authoring (blank UoW → drafted issue → board → auto-link)

The inverse of `from-workitem`: start with a UoW and *author* the issue with AI, instead of
adopting an existing one. This is **LLM text generation** (it drafts/refines an issue), NOT a
code-writing agent — there is **no `gated_write` and no code writes** in this path, so the
development gate is not involved (same class as the chat assistant). The governance gate stays on
the governed dev run AFTER the UoW is linked. Three endpoints (`crates/server/src/lib.rs`,
reusing `onboard::create_issue` + `Llm` + `github_issues`):

- `POST /api/uow/blank` → `{ uow_id }`. Creates a blank DRAFT UoW: a `draft-<token>` id,
  `work_item = None`, an empty `authoring` state. It lists in `/api/uows` with `work_item: null`
  and `authoring: true`.
- `POST /api/uow/:story_id/author` `{ message }` → the updated `UnitOfWork`. The first message is
  the requirements prompt; subsequent ones are chat turns. The handler appends the user message,
  calls `Llm::complete` with a story-authoring system prompt that returns minified JSON
  `{ "title", "body", "reply" }` (parsed by `parse_author_response`, tolerating JSON / fenced /
  prose), updates `draft_title`/`draft_body`, appends the AI reply, persists. The prompt instructs
  the model to ASK ONE clarifying question when requirements are ambiguous. **Token-less / LLM-off
  degrades gracefully**: the user turn is still saved, the draft is left unchanged, and the AI turn
  carries an "AI drafting is unavailable" note.
- `POST /api/uow/:story_id/publish` `{ repo: "owner/repo" }` → `{ uow_id, work_item }`. Reuses
  `onboard::create_issue(...)` to open the GitHub issue, parses the new number from the returned
  `html_url`, builds the canonical story via `github_issues::issue_to_story`, upserts it onto the
  spine (like `uow_from_workitem`), then **links** the draft UoW to it. Requires a token; returns
  a clear non-2xx when the token is absent, the repo is malformed, or the draft has no title.

`UnitOfWork` gained two `#[serde(default)]` (back-compat) fields: `authoring:
Option<AuthoringState>` (`Some` for a draft being authored — `{ requirements_prompt, chat:
Vec<AuthorChatMessage{role,text}>, draft_title, draft_body }`) and `work_item: Option<String>`
(the linked work-item story id for a published draft; `None` for a normal UoW, whose KEY *is* the
work-item story id, and for an unpublished draft). New store methods: `create_blank`,
`append_authoring_turn`, `link_work_item`.

**Draft-id-no-rekey choice.** The draft keeps its `draft-<token>` id as its store key for its
whole lifecycle. On publish it is NOT re-keyed to `owner/repo#num`; the new `work_item` field
carries the real work-item story id instead. This avoids a re-key migration (and any in-flight
run/lifecycle state keyed by the draft id stays valid). `/api/uows` resolves a draft's work item
by its `work_item` link, falling back to the key for a normal UoW.

UI (`cockpit.rs`): `NewAuthoredUowButton` in the Governed Development left nav creates the draft
and opens `StoryAuthoringPanel` (a clarification chat → `POST /author`, a live draft preview, a
target-repo picker, a "Push to board & link" button → `POST /publish`); on success `UowDevControls`
takes over. See `docs/decisions/2026-06-22_uow_ai_story_authoring.md` and
`docs/decisions/2026-06-22_uow_ai_story_authoring_build.md`.

### AI-assisted Update-branch (gated conflict resolution)

The GitHub PR "Update branch" affordance, AI-assisted: pick a source branch and merge it INTO the
UoW's branch, with a gated agent resolving any conflicts — without weakening the governance gate.
Two endpoints + one per-UoW UI control (`crates/server/src/update_branch_run.rs`, routes in
`lib.rs`):

- `POST /api/uow/:story_id/branches` → `{ "local": [...], "origin": [...] }`. Lists the branches
  this UoW can merge FROM. The repo is derived from the story id (`owner/repo#num` →
  `owner/repo`) and resolved to its local clone via `resolve_repo_dir`. `local` = `git branch`;
  `origin` = `git branch -r` with the `origin/` prefix stripped and `origin/HEAD` dropped.
  Token-less / no-clone / unresolvable → empty lists (graceful).
- `POST /api/uow/:story_id/update-branch` `{ source_branch, source, model? }` → `{ run_id }`.
  `source` is `"local"` or `"origin"`. Returns a 4xx (no run) when `source` is malformed,
  `source_branch` is empty, the UoW has no branch yet, the repo can't be derived, or it isn't
  resolved to a local clone. Otherwise it creates a run (pollable via `GET /api/runs/:id`) and
  spawns the merge work.

**Merge → conflict → gated-agent flow** (`execute_update_branch_run`): check out the UoW branch
(`switch_branch`); for an origin source `git fetch` it first (the token is injected ONLY into that
fetch's transient authenticated URL, per the `workspace.rs` token rule); `git merge --no-edit
<ref>` (`merge_source`). A clean merge auto-commits and reports success; a conflict spawns ONE
gated agent to resolve the markers and `git add` — the agent does NOT commit or push; the SERVER
completes the merge commit. The gated agent is built from the SAME
`camerata_fleet::governed_role` + `camerata_agent::prepare_session` machinery the investigation
runner uses, so it carries the identical `--allowedTools` = `gated_write` only and the identical
denylist (`Task`, `Write`, `Bash`, ...); its only mutation path is layer-1, it cannot spawn
sub-agents, and the repo dir jails its writes. None of `crates/agent`, `crates/gateway`, or
`crates/fleet` internals were modified.

**Fail-closed.** A non-conflict merge failure (unknown ref, dirty tree) is a hard error, not a
false conflict (`merge_source` distinguishes the two). Live mode off (`CAMERATA_LIVE_BUILD != 1`)
+ conflicts → abort the merge and report an honest "conflicts need the AI resolver" failure (a
clean merge still succeeds — pure local git). If the agent fails, leaves any path conflicted, or
the merge commit won't complete → `git merge --abort` (tree restored) and the run reports failure.
A verification step re-runs `git diff --diff-filter=U` AFTER the agent finishes, so a model that
claims success without resolving is caught. The control lives in `UowDevControls` (`cockpit.rs`).
See `docs/decisions/2026-06-22_uow_ai_update_branch.md`.

### Per-UoW git worktrees and the PR lifecycle

**Concurrency problem.** The dev run and update-branch operate on the UoW's local
clone via `resolve_repo_dir`, which returns one shared clone dir per repo. Two UoWs
on the SAME repo both trying to check out their branch there causes git to refuse
("branch already checked out") or clobber. Different repos are already safe.

**Solution: per-UoW git worktrees.** Each UoW operates in its own git worktree
off the repo's shared `.git`, keyed by the UoW's branch:

```
<workspace_root>/<owner>/<repo>/
  .git/
  .camerata-worktrees/
    camerata__story-7/        ← UoW A worktree
    camerata__story-8/        ← UoW B worktree
  .camerata-shared-target/    ← single shared Cargo target dir (see §3 disk safety)
```

`resolve_uow_worktree(override, workspace_root, repo, branch)` in `workspace.rs`
is create-on-first-use, reuse-if-present, and canonicalized (so a freshly-added
worktree's path identity-matches `git worktree list` across the macOS
`/var`→`/private/var` symlink). Cleanup: `remove_uow_worktree` on sign-off
(best-effort); `prune_worktrees` across all known clones on server startup.

Only the clone-touching UoW paths use worktrees. The plan-scaffolding greenfield
dev run (`execute_live_run*`) scaffolds into a throwaway
`temp_dir/camerata-live-<pid>-<run_id>` directory and needs no git worktree.
Read-only paths (`uow_list_branches`, scan, `git_*` workspace endpoints, the
governance-branch `onboard_apply`) operate on the shared clone as before — refs
are shared across worktrees off the same `.git`.

**PR lifecycle per UoW.** `UnitOfWork` carries `pr_number: Option<u64>` and
`pr_url: Option<String>` (both `#[serde(default)]`, persisted to `uow.json` via
`UowStore::set_pr`). The PR runs in the UoW's own worktree. Endpoints:

- `POST /api/uow/:id/pr/open { base_branch }` — resolve worktree → push →
  `open_pr_with_base` → store number+url.
- `GET /api/uow/:id/pr` — resolve PR state + comments + CI check status; graceful
  empty payload on error, never an error response.
- `POST /api/uow/:id/pr/comment { body }`.
- `POST /api/uow/:id/pr/resolve` — a GATED run (governed agent resolves open
  review comments + failing check names; server commits, then pushes only as
  `governed_push::governed_run_push` allows, see "Governed runs and the push"
  below; same gate machinery as the dev run).

PR discovery is idempotent via `resolve_pr_for_uow`: stored `pr_number` always
wins; else head-branch search (`GET pulls?head={owner}:{branch}&state=all`)
backfills AND stores the number, so PRs opened directly in GitHub are found. The
logic is encapsulated in `pr_resolution_plan` (unit-testable, no network). GitHub
PR read/write lives in `crates/server/src/pr.rs`.

See `docs/decisions/2026-06-22_per_uow_worktrees_and_pr_lifecycle.md`.

### Brownfield in-place dev run vs. greenfield scaffold

`start_governed_run` (`lib.rs`) dispatches on `is_brownfield(worktree: Option<&Path>)`:

- **Brownfield** (worktree `Some`): `execute_dev_implement_run` in
  `crates/server/src/dev_implement_run.rs` — implements the story by editing the
  existing repo in the UoW's git worktree. One governed agent; layer-2 bounce;
  server commits, then pushes only as `governed_push::governed_run_push` allows
  (see "Governed runs and the push" below).
- **Greenfield** (worktree `None`): `execute_live_run` / `execute_live_run_tiered`
  — scaffolds a new app from a plan in a throwaway temp dir. Unchanged.

`implement_prompt` builds the agent's task from the story title + description +
every APPROVED `DecisionRecord` (Pending and Rejected are excluded). The agent is
explicitly forbidden from committing or pushing; the server does both.

Gate for the brownfield run: `camerata_fleet::governed_role("BrownfieldImplementer")` +
`camerata_agent::prepare_session(..., Some(worktree_path))` — identical machinery
as `pr_resolve_run` and `update_branch_run`. `gated_write` is the only write path;
`Task`/`Write`/`Bash`/`Edit`/`MultiEdit`/`NotebookEdit` are disallowed.

See `docs/decisions/2026-06-22_brownfield_dev_run.md`.

### Governed runs and the push

Two governed runs end with a server commit in the UoW's worktree: the brownfield dev run
(`dev_implement_run.rs`) and the PR-resolve run (`pr_resolve_run.rs`). Whether either then pushes
the branch on its own is one decision, `governed_run_push` in `crates/server/src/governed_push.rs`
(#415), which both runs reach through `push_unless_held` from their push steps
(`publish_implementation`, `publish_resolution`), so the two cannot drift:

- **Client engagement** (`Project::client_engagement`, the flag `dev_loop_client_lock_refusal`
  reads): never pushes, whatever tokens are set. The run stops at the local commit, its trail and
  the UoW history say the push waits for the operator, and it still ends AwaitingQa.
- **Engagement kind unknown** (no active project, or the project was removed while the run
  worked): fails closed, treated as a client engagement.
- **Non-client project:** pushes with the GitHub token when one is set, exactly as before; with no
  token the commit stays local.

Each run reads its project again just before the push, through `governed_push::run_project`, so
turning Client engagement on during a run still holds that run's push. The decision keys on the
project active when the run started (its `project_id`), not on the repository being pushed, the
same as the client-engagement lock. The push itself is `workspace::push_branch`, whose doc comment
lists every caller; a test (`the_push_branch_doc_comment_states_what_the_code_does`) pins that list
and the claim above. Two more pushes do not go through `push_branch`, and both are operator
actions: `workspace::ship` (the Git settings ship step: push, then open a PR) and the onboarding
governance branch force push in `workspace::apply_local` (`apply_local_and_push`, only
`camerata/onboard-governance`). The approval record and the client restriction on the operator's
push and pull request actions, including the guarded push to a client repository (only the exact
commit the operator approved), are built in #408. Until then the operator's own routes refuse on a
client engagement (#785), see "Client delivery guard" below.

### Client delivery guard (#785)

Every route that can send code (or a comment, or an issue write) to a repository refuses on a client
engagement, before any call to the code host, until #408's approval step replaces the refusal.
There are two checks in `crates/server/src/client_delivery.rs`, and #408 replaces the body of both
with its approval check (`client_push_allowed`) while every caller stays as it is:

- `refuse_client_repo(projects, repo)` decides by the REPOSITORY and sits inside the primitives, the
  real stop. It fails closed: a write passes only when the repository, normalized, is a plain
  `owner/repo`, an internal project lists it and no client engagement lists it. A name that is not
  `owner/repo` after normalizing, a repository no project lists, a client engagement entry that does
  not parse (it might name any repository) and a store whose lock is poisoned all refuse.
- `refuse_client_delivery(projects, project_id)` decides by the project and sits in the route gate,
  which shows the notice early. It reads the same engagement check the governed runs read,
  `governed_push::engagement_hold`: a client engagement is held, and so is a project that cannot be
  read (no active project, an unknown id, a store whose lock is poisoned).

A repository is compared normalized by `normalize_repo`: trimmed and lower-cased, then a URL scheme
(`https://`, `http://`, `ssh://`, `git+ssh://`, `git://`), user info (`git@`, `user:token@`), the host
(`github.com`, `www.github.com`, as a prefix or after `:`), a trailing `/` and `.git` are removed. What
is left must pass `validate_repo_name`. A repository that is renamed or transferred on the code host
is a different name here: #408 must re-read the repository's identity at approval time, not trust
this list.

The lowest point the routes share is the middleware `client_delivery::delivery_gate`, layered in
the router on each route of `client_delivery::GUARDED_ROUTES` (inside the source gate, so a deleted
source is still reported first). It reads the project from a `/api/projects/:id/...` path, else the
active project, and answers `409` with `{ ok: false, refused: "client_delivery", message, error }`
before the handler runs, so no handler can reach the network first.

Guarded routes (all `POST`):

| Route | Handler | What it would send |
| --- | --- | --- |
| `/api/projects/:id/ship` | `ship_repo` (`routes/settings_git.rs`) | push, then open a PR |
| `/api/projects/:id/git/push` | `git_push` (`routes/settings_git.rs`) | push a branch |
| `/api/uow/:story_id/pr/open` | `uow_pr_open` (`routes/investigation_pr.rs`) | push the unit branch, open a PR |
| `/api/uow/:story_id/intake/ship` | `uow_intake_ship` (`routes/uow_state.rs`) | per-repo push and PR |
| `/api/onboard/apply` | `onboard_apply` (`routes/onboarding.rs`) | force push of the governance branch |
| `/api/onboard/open-pr` | `onboard_open_pr` (`routes/onboarding.rs`) | open the governance PR |
| `/api/onboard/arm` | `onboard_arm` (`routes/onboarding.rs`) | write governance files through the contents API |
| `/api/onboard/ignore` | `onboard_ignore` (`routes/onboarding.rs`) | write the baseline file through the contents API |
| `/api/onboard/ticket` | `onboard_ticket` (`routes/onboarding.rs`) | a Tech debt issue |
| `/api/onboard/ci-rules` | `onboard_ci_rules` (`routes/onboarding.rs`) | a CI story issue |
| `/api/projects/:id/emit` | `emit_project` (`routes/onboarding.rs`) | write governance files through the contents API |
| `/api/projects/:id/emit-local` | `emit_project_local` (`routes/onboarding.rs`) | push or PR only when the request asks for it: the handler calls the guard by name, before the token is read; like its other errors it answers `200` with the refusal body (`ok: false`, `refused`, `message`), where the gated routes answer `409` |
| `/api/uow/:story_id/pr/comment` | `uow_pr_comment` (`routes/investigation_pr.rs`) | a comment on the unit's pull request |
| `/api/runs/:id/sign-off` | `sign_off_run` (`routes/runs.rs`) | the evidence comment on a pull request; guarded in the handler: the sign-off is still recorded, the comment is skipped and the unit's history carries the notice |
| `/api/workitems/comment` | `workitems_comment` (`routes/uow_routes.rs`) | an issue comment |
| `/api/workitems/assign` | `workitems_assign` (`routes/uow_routes.rs`) | an issue assignee |
| `/api/workitems/set-parent` | `workitems_set_parent` (`routes/uow_routes.rs`) | a sub-issue link |
| `/api/uow/:story_id/publish` | `uow_publish` (`routes/uow_routes.rs`) | creates issues, links a parent |
| `/api/designs/:id/publish` | `design_publish` (`routes/design_routes.rs`) | creates issues, labels, links |

The primitives that refuse a repository themselves: `workspace::push_branch`, `ship`,
`open_pr_with_base` (and `open_branch_pr` through it), `apply_local` (its guard sits inside
`if do_push`, before any local work, because a local-only apply sends nothing), `arm::arm_repo`,
`arm::post_pr_comment`, `pr::post_pr_comment`, `onboard::create_issue` and
`create_tech_debt_ticket` and in `github_issues`: `comment_on_issue`, `add_assignee_to_issue`,
`create_issue_returning_id`, `link_sub_issue`, `add_labels_to_issue`. Each takes the `ProjectStore`,
calls `refuse_client_repo` first, and raises the typed `Refusal`, which `AppError` and the handlers
answer as the same `409` body. A route missed by the gate is therefore still stopped at the
primitive.

The work tracker's writes go through `ProviderHandle::post_clarifying_questions` and `push_status`
(`provider.rs`), which refuse before they call the provider when the handle is live and the item's
container repository is refused (an item with no container is refused too). The clarification
write-back in `routes/runs.rs` uses the first; a refusal there is logged with the notice and the
question stays in the local record. `camerata worktracker-live` loads the project store and stops
with the notice before it builds a provider when the repository is refused.

`create_app` makes a brand new repository the operator owns. It refuses early (before any request, scaffold or project) on a client engagement and when the project store cannot be read. It then creates the app's own project (`create_own_project`), internal, listing the new repository, before the repository is created or pushed, so the push passes the repository check. It never adds the repository to the project that was active, and the new project becomes the active one. If creating or pushing fails the project is removed again and the operator is put back in the project that was active, so none lists a repository that may not be there and no project change goes unnoticed. The repository was created by that same call, so it cannot be a client's.

An issue id that goes into a tracker URL is digits only: the GitHub provider's URL builders (`GithubProvider::issue_url`, `labels_url`, `comments_url`) and `ProviderHandle` refuse any other id (a `/`, a `..`, a `?`) before a request is built, and `camerata worktracker-live` reads `CAMERATA_GITHUB_ISSUE` as a number before its guard.

Not guarded, on purpose: the governed runs (held by `governed_push`, #415). The command line has no
push, ship or pull request command (`camerata_client` and the `http_cmd` verbs have no such call), so
the only command line path that writes to a repository is `worktracker-live`, guarded as above;
`crates/cli/tests/no_delivery_command.rs` keeps the list of delivery paths in step.

Tests (`crates/server/src/client_delivery/tests.rs`): a recording code host
(`workspace::outbound`: every delivery primitive reports itself, and a repository whose owner
starts with `recorded-` stops there with no network) shows zero calls for every guarded route on a
client engagement and a recorded call for an internal project; a poisoned project store (the
lookup errors) refuses every route; a client repository named under an internal project id is
refused with zero calls for `git/push`, `ship`, the onboarding routes (including `ticket` and
`ci-rules`), a unit with no repository list, the issue writes and the sign-off comment; every
primitive is called directly and refuses a client repository and an unlisted one and reaches the host
for an internal one, with the exact list of calls asserted; every spelling of a client repository
(URL forms, credentials, case, `.git`) and every name that is not `owner/repo` is refused through
`ship` and the sign-off comment; the tracker writes and `create_app` have their own tests. Source
scans keep `GUARDED_ROUTES`, the router, the primitives' first line and the list of files that call
a delivery primitive in step (a scan is a tripwire, not a proof; the primitives' own check is the
stop). The Ship and Open PR controls show the notice under the control
(`crates/ui/src/delivery_notice.rs`) and send nothing further; Apply, Emit, Open governance PR,
triage Ignore and Tech debt and the two comment controls show the notice sentence in a message
(`delivery_notice::Delivery` tells a refusal from a failure so a refusal never reads as a missing
token permission).

### Structured clarifications (auto-saved + resumable)

The `ClarificationStore` (in `crates/server/src/clarify.rs`) is now disk-backed
(`clarifications.json`, flush-on-mutate) so pause points survive restarts.

**Structured question model.** `Clarification` carries `options:
Vec<ClarifyOption{label, description}>`, `multi_select: bool`, `allow_free_text:
bool` (default `true`). The answer captures selected labels + optional free-text.
A pure free-text question = empty options + `allow_free_text`. Back-compat:
existing free-text serializations deserialize unchanged.

**`ask_clarification` MCP tool.** Alongside `gated_write`, the gateway exposes a
read-class `ask_clarification` tool (in `crates/gateway/src/main.rs`). The agent
calls it with a structured question `{question, options, multi_select,
allow_free_text}`. The gateway records it to a per-session `clarify-requests.jsonl`
sink (outside the worktree jail) and returns a "STOP and end your turn" instruction.
It writes NO repo file, spawns nothing — **no new write path**.

**Pause + resume (investigation phase).** After the investigation agent returns,
the server reads the sink (`read_first_clarify_request`). If a question was raised:
posts it into the `ClarificationStore` (auto-saved), persists a
`ClarifyResumeContext` (`clarify_resume.rs`, disk-backed), records a
`clarification/pause` run event, and parks the run at
`RunStatus::AwaitingClarification`. Answering the 3a clarification consumes the
resume context (once — no double-resume) and re-spawns the same gated agent with
the original task + asked question + answer appended
(`investigation_resume_prompt`). Gate is unchanged — asking a question is a
read-class action, not a write.

**Deferred: dev-phase mid-write resume.** Wiring pause/resume into the live fleet
(`execute_live_run*`) requires capturing per-stage session ids and the
coordinator's position. That is separate fleet-orchestration plumbing, not yet
done.

See `docs/decisions/2026-06-22_structured_clarifications_in_uow_lifecycle.md`.

### Per-project model configuration (`TierMap`, `StepModels`, `DesignerBand`)

All model configuration for a project lives in the **Settings** page (one consolidated
nav item), split into fleet bands, helper steps, the optional Designer band, and the
L3 reviewer. The data is stored on the `Project` struct and is never shared across
projects.

#### Suggested profiles

`ModelProfile` (`crates/server/src/project.rs`) is an enum with four variants:
`Balanced`, `MaxEfficiency`, `MaxQuality`, `Custom`. Applying a profile
(`POST /api/projects/:id/model-profile { "profile": "balanced" }`) writes a
predetermined `TierMap` + `StepModels` set in one call. Any subsequent single-entry
override switches the project to `Custom` (the profile field tracks this). There is
no "unset" profile state; `Custom` means "manually configured."

#### Fleet model bands (`TierMap`)

`TierMap` stores three bands: `strongest`, `balanced`, `fast`. Each band is a
`BandConfig { primary: String, fallback: Vec<String> }`. `tier::model_for_task`
resolves the primary model for a given `TaskKind`; on provider error the coordinator
tries each fallback in order via `tier::resolve_with_fallback`.

`CapabilityBand` (the routing key) has three logic-ladder variants:
`Strongest`, `Balanced`, `Fast`. The orchestrator is always `Strongest`; child
agents spawned via `delegate` default to `Balanced` or `Fast` per subtask
classification. Escalation (a child returning `INCOMPLETE:`) routes the re-handle
back to the orchestrator (Strongest); there is no separate escalation band.

#### Designer (vision) band (`DesignerBand`)

`DesignerBand { enabled: bool, model: String }` is an optional, project-wide
configuration stored on `Project` (`#[serde(default)]`, back-compat with older
project JSON where the field is absent).

When `enabled = true`:

- The model registry filters the Designer selector to only models with
  `vision = true` in their capability flags.
- The fleet routing step checks task domain BEFORE the logic ladder: a task
  classified as visual work is routed to `DesignerBand::model` regardless of
  `TaskKind` difficulty.
- The designer agent receives the existing in-code layout and styling as context
  (gathered from the project's repo clones by the orchestrator), then produces an
  **HTML/Tailwind mockup** as an intermediate representation (IR).
- A separate logic-tier agent (Strongest or Balanced depending on complexity)
  translates that IR into Dioxus `rsx!` markup. The vision model never writes Rust.

`DesignerBand` is orthogonal to the `TierMap` logic ladder. Both are stored on the
same `Project`; a `tier_map` change never overwrites `designer_band`, and vice versa.
The in-hierarchy designer agent is distinct from any planned end-user designer module.

**Gating (where availability is decided).** The Designer is reachable by the orchestrator
ONLY as the gated `"vision"` delegate tier, and only when `DesignerBand::enabled` is `true`
**and** a non-empty vision model is configured. The fleet writes the `"vision"` key into the
gateway's `DelegateModels` map exactly when both hold; otherwise the key is omitted and
`resolve("vision")` returns `None`, so a `delegate {tier:"vision"}` is refused like an unknown
tier (see [Governed `delegate` MCP tool](#governed-delegate-mcp-tool-mcp__camerata__delegate)).
The `enabled` toggle controls availability, not merely configuration: a configured model with the
toggle off keeps the band unreachable. When it does run, a Designer child is gated identically to
every other delegate child: `gated_write`-only, jailed to the shared worktree, depth-1, and
non-orchestrator (it can never re-delegate).

#### Per-project per-step model config (`StepModels`)

Every non-fleet AI step (audit, calibration, fix, research chat, story authoring,
decomposition, escalation, clarification) has a dedicated model slot in
`StepModels`, stored on the `Project` (`#[serde(default)]`, back-compat). Default
at project creation: `DEFAULT_MODEL` (`claude-sonnet-5-5`) for every slot, with two
exceptions: calibration is seeded with `STAGE1_DEFAULT_MODEL` (`claude-opus-5-5`), and the
fix slot is EMPTY ("not set"), because the fix stage's default depends on the `fix_on_haiku`
efficiency measure and a seeded id would read as an explicit choice that overrides it.

`StepKind` enum variants: `Audit`, `Calibration`, `Fix`, `ResearchChat`, `StoryAuthoring`,
`Decomposition`, `Escalation`, `Clarification`.

The stage models of an inspection that are NOT step models live in the project's
`ReviewSettings` (`group_review_model`, `dup_check_model`, `finder_model`, `clone_judge_model`,
`finder`), set through the same `step-models` route with the keys `group_review`,
`duplicate_check`, `finder_model`, `clone_judge` and `finder`. Section 6f lists every row, its
default and the client lock.

#### Where a model comes from

A model is never read from the environment or a `.env` file. The sources, in order:

1. The open project's model configuration in the cockpit (`StepModels`, `ReviewSettings`, the tier
   map, the L3 review model). A project file written before a setting existed loads with the
   built-in defaults (`#[serde(default)]`).
2. On the command line, only the explicit flags: `--model`, `--calibration-model`, `--fix-model`,
   `--clone-judge-model`, `--group-review-model`, `--dup-check-model`, `--rule-fit-model` and `--finder-model`. A flag
   wins over the project's setting for that run (`RunControls::fill_models_from_project` fills only
   what the run was not given).
3. The built-in default: `DEFAULT_MODEL` (`claude-sonnet-5-5`, Sonnet 5.5) for the scan and the
   duplicate check; Opus 5.5 (`claude-opus-5-5`) for calibration (stage 1), for the group reviewer (stage 2,
   `STAGE2_DEFAULT_MODEL`) and for the agent finder (`FINDER_DEFAULT_MODEL`); Haiku 5.5
   (`claude-haiku-5-5`) for the fix stage (while `fix_on_haiku` is on) and the clone judge; and Opus
   5.5 for the tier map's strongest band (`fleet::tier::default_strongest_model`). Older ids stay
   selectable and priced.

`ai_audit::resolve_audit_model`, `resolve_calibration_model`, `resolve_fix_model`, `stage_model`,
`group_review::resolve_group_review_model`, `possible_duplicate::check::resolve_dup_check_model`,
`agent_finder::finder_model_for` and `clone_advisory::resolve_clone_judge_model` apply that order and
are shared by the cockpit and the command line. The transport (`Llm::complete` and `complete_streaming`) has no default of its own: a
request that names no model is refused with an error that names the caller as the bug, so the model
the pre-flight prices, the ledger records and the spend limit checks is the model that runs.
The delegate tool's tier
models reach the gateway as the `--delegate-models` argument written into the lead's MCP config
from the project's tier map. Tests set each variable that used to pick a model and prove it is
ignored (`crates/server/tests/model_source_e2e.rs`, `crates/cli/tests/inspect_model_source.rs`,
and unit tests beside each resolver).

**No runtime env fallback once a project exists.** The project's per-step value is
authoritative; call sites resolve it via `step_model(state, step)` or
`step_model_or(state, step, requested)` (the UI-picked steps — audit, calibration,
chat — honour an explicit per-run override, then fall back to the project value).
`Llm`'s internal env-default is never reached for a non-fleet step when a project
is active.

**Per-project isolation.** `set_step_model` mutates exactly the named project (the
`update` closure borrows that one project's `&mut`). A change to project A cannot
touch project B; the isolation test asserts this.

**API.** `POST /api/projects/:id/step-models { "step": "audit", "model": "<id>" }`.
Patch semantics; one step per call. The fleet tier map (`TierMap`) is a separate
axis (fleet-driven governed runs) and is not touched.

See `docs/decisions/2026-06-22_per_project_step_models.md`.

---

## 10a. 3-phase governed-dev cockpit and UoW state endpoints

### The 3-phase cockpit shell

The governed-development cockpit is structured as **three free-navigable phases** — Intake,
Investigation & Refinement, and Development — replacing the old 6-stage strict-sequence lifecycle
strip. Navigation between phases is free (no forced advance); status is **informational**, not
blocking (the stages still exist in `UowStage` for the server's gate logic, but the UI no longer
locks the user to the current stage).

The phases are backed by `PhaseTab` (`crates/ui/src/cockpit/uow/types.rs`):

```rust
enum PhaseTab { Intake, Investigation, Development }
```

`stage_to_phase(stage: UowStage) -> PhaseTab` maps the server's `UowStage` to the three UI tabs
for migration and initialisation. Each tab has a **Finish / Reopen** control that persists the
finished flag to the server (`POST /api/uow/:id/meta`) and is visible as an informational tick.

### Per-story repo/branch scoping (Intake)

Intake is where the architect sets the **scope** of the story: which repos are in play and which
branch each targets. This is the `R6` per-repo scoping mechanism:

- `POST /api/uow/:story_id/intake/context { "context": "..." }` — set a free-text context
  note for the investigation agent. Returns the updated `UnitOfWork`.
- `POST /api/uow/:story_id/intake/repos { "repos": [...] }` — replace the per-story repo/branch
  scope with a `Vec<RepoScope>`. Out-of-scope repos are simply absent from the list.

The scope is surfaced in the Intake phase panel so the architect can confirm (or add/remove) repos
before advancing to Investigation.

### Prose contract settling (Investigation & Refinement)

The Investigation phase hosts the investigation agent chat transcript and the **prose interface
contract** (R3.g). Cross-repo or cross-boundary work requires a contract to be written and settled
here before development starts.

- `POST /api/uow/:story_id/investigation/chat { "role": "user"|"agent", "text": "..." }` —
  append one turn to the investigation/refinement agent chat transcript.
- `POST /api/uow/:story_id/contract { "contract": "...", "crosses_boundary": bool }` — set the
  prose interface contract and mark whether the work crosses a contract boundary. When
  `crosses_boundary = true` the server enforces the **contract precondition** (see below).

### Contract precondition (no development for cross-boundary work without a contract)

`start_governed_run` in `crates/server/src/lib.rs` enforces R3.g before spawning any dev agent:

```rust
if uow.investigation.crosses_boundary && uow.investigation.contract.trim().is_empty() {
    // 400: block development until the contract is filled in
}
```

A story marked `crosses_boundary = true` with an empty contract returns a 400 before any agent
spawns. The architect must write the interface contract in the Investigation phase first. An
empty-whitespace-only contract is also rejected (the trimmed check catches this). This guard is
independent of the `UowStage` gate — it applies even if the stage machine is at `DecisionsApproved`.

### Per-repo Ship panel (Development)

The Development phase exposes a **per-repo Ship panel** derived from the in-scope repos set during
Intake. Each repo in scope gets its own ship row (push → open PR). A **"Ship all repos →"** chain
button runs the sequence across every in-scope repo. The per-repo rows and the chain button both
live in the Development phase component in `crates/ui/src/cockpit/uow/development_phase.rs`.

### Done / archive

The Development phase has a **"Mark Done (archive)"** button that transitions the UoW to an
archived/done state via `POST /api/uow/:story_id/meta { "done": true }`. Done UoWs are read-only
in the cockpit; the UoW is never deleted (deletion is a separate explicit act). Reopening
Development from the archived state is always available.

### `/api/uow/:id/{intake,investigation,development,contract,meta}` — phase state endpoints

Summary of all UoW phase-state endpoints (all return the updated `UnitOfWork`):

| Endpoint | Body | Purpose |
|---|---|---|
| `POST /api/uow/:id/intake/context` | `{ context }` | Set the Intake free-text context for the investigation agent |
| `POST /api/uow/:id/intake/repos` | `{ repos: Vec<RepoScope> }` | Replace the in-scope repo/branch set (R6) |
| `POST /api/uow/:id/investigation/chat` | `{ role, text }` | Append a turn to the investigation/refinement chat transcript |
| `POST /api/uow/:id/contract` | `{ contract, crosses_boundary }` | Set the prose interface contract + boundary flag (R3.g) |
| `POST /api/uow/:id/development/chat` | `{ role, text }` | Append a turn to the development agent chat transcript |
| `POST /api/uow/:id/meta` | `{ viewed_phase?, intake_finished?, investigation_finished?, development_finished?, done? }` | Patch the 3-phase cockpit meta (Finish/Reopen flags + done/archive). Each field is optional; absent fields are left unchanged |

All are Axum handlers in `crates/server/src/lib.rs`; the state mutations are on `UowStore`
(`crates/server/src/uow/lifecycle.rs`). The `PhaseTab::from_wire` converter accepts `"intake"`,
`"investigation"`, `"development"` as wire strings; an unknown value is a no-op, never a 400.

---

## 10b. `fan_out` MCP tool — concurrent per-repo workers

### What it is

`fan_out` (`crates/gateway/src/fan_out.rs`) is a second orchestrator-only MCP tool, alongside
`delegate`. Where `delegate` spawns one child at a time, `fan_out` spawns **all workers
concurrently** via `tokio::task::JoinSet` and returns when ALL workers complete, then assembles
their outputs keyed by repo. It is the entry point for **multi-repo Units of Work**.

`fan_out` is exposed on the gateway only when `CAMERATA_DELEGATE_ENABLED=1` is set (the same
condition that enables `delegate`). Non-orchestrator gateways refuse both tools at the handler level.

### Input: `FanOutEntry` list

```rust
pub struct FanOutEntry {
    pub repo: String,    // the repo this worker writes to (the write jail)
    pub domain: String,  // label for observability ("backend", "frontend", "migration")
    pub subtask: String, // the specific work instruction for this worker
}
```

### Write isolation

Each worker's worktree jail is narrowed to its own repo subdirectory (`worker_jail`):
`config.worktree_root.join(&entry.repo)` for relative repo values, or the absolute path
directly. Worker A in `backend/` cannot touch `frontend/` — different jail. Camerata is the
**sole committer**: workers produce output but do not commit; the orchestrator reads
`assemble_by_repo` and drives commits.

### Validation (fail-fast, before any spawn)

Three pre-spawn checks prevent partial execution:

1. **Depth guard** — `config.may_delegate()` (depth < max_depth). Fan-out children sit at depth 1
   and cannot fan out or delegate further (structural: each child's gateway lacks
   `CAMERATA_DELEGATE_ENABLED`; explicit: the depth counter is incremented per child).
2. **Non-empty entries** — an empty `entries` list is a caller bug, not a valid fan-out.
3. **No duplicate repos** — two entries sharing the same `repo` violates write isolation.
   `DuplicateRepo(repo)` is returned on the first collision, before any spawn.

### Assembly (`assemble_by_repo`)

`assemble_by_repo(results: &[WorkerResult]) -> BTreeMap<String, &WorkerResult>` collects all
worker results keyed by repo. Because `DuplicateRepo` is rejected at validation time, the map is
always conflict-free. This is the input to the **integration gate** (§10c).

### Workers use the "balanced" tier

Fan-out workers default to the `"balanced"` tier. The rationale: the orchestrator on `"strongest"`
dispatched them; each worker is scoped to one repo partition and does not need the full strongest model.

### `fan_out` vs `delegate`

| | `delegate` | `fan_out` |
|---|---|---|
| Workers | One at a time | All concurrently |
| Scope | One subtask | One subtask per repo partition |
| Jail | Orchestrator's full worktree | Per-entry subdirectory |
| Use case | Simple sub-task hand-off | Cross-repo multi-partition work |

---

## 10c. Integration gate (`integration_gate.rs`)

### What it is

After fan_out assembly, the **integration gate** (`crates/gateway/src/integration_gate.rs`) verifies
that the assembled per-repo outputs are consistent with the prose cross-repo contract from the UoW
investigation (R3.e). It is the cross-boundary enforcement point that neither per-repo Layer-2
checks nor per-repo Layer-1 gate can cover — they see only one side of a contract boundary.

### Check flow

`check_integration_gate(input: &IntegrationGateInput)` is the entry point:

1. `contract = None` → `NoContractRequired` (single-repo or no cross-boundary work).
2. `contract = Some("")` (empty/whitespace-only) → `BounceToOrchestrator` — a contract that exists
   but is empty must be filled in before development (R3.g).
3. `contract = Some(prose)` → **TODO(#105-followup)**: a live agent check is planned. For now the
   function returns `Pending { contract_prose }` so callers can decide policy (CI: pass-through;
   production: block). The live path is implemented in
   `review_agent::check_integration_gate_live` (see §10d) and is wired to this seam by the caller.

**Status note:** the synchronous `check_integration_gate` is the CI/no-model path. The live agent
check (`check_integration_gate_live`) is implemented and tested in `crates/server/src/review_agent.rs`
but the wiring from the fan_out orchestration path into the dev run is marked `TODO(#105-followup)`.
The gate types, the reviewer logic, and the tests are fully built; the caller integration is in progress.

### `IntegrationGateResult`

```rust
pub enum IntegrationGateResult {
    NoContractRequired,
    Passed,
    BounceToOrchestrator { reason: String },
    Pending { contract_prose: String },  // TODO(#105-followup): remove once live check is wired
}
```

---

## 10d. L3 agentic code reviewer

### What it is

The **L3 reviewer** (`crates/server/src/review_agent.rs`, `run_l3_review`) is an **opt-in,
per-project, model-selectable** AI code reviewer that runs **only after a clean L1+L2 pass** — it
is the code-reviewer stage, so the change must already be code-complete and have passed the
security gate (L1) and the mechanical checks (L2) before L3 runs. It is NOT parallel to Layer-2.
It is the third enforcement stage in the canonical model (L1 Security · L2 Mechanical · **L3 AI
code review** · L4 Origin/CI).

### Isolation: blind to other agents

The reviewer sees ONLY:

1. The story (requirements, contract, integrations, acceptance criteria).
2. The project's selected rules as prose (the SSOT — from `rules_prose` in `L3ReviewBundle`).
3. The diff (`git diff HEAD` from the worktree after the dev agent finishes).

It is **explicitly blind** to the investigation notes, orchestrator transcripts, and developer
reasoning. This isolation is enforced at the prompt level (`build_l3_prompt`) and is the core
property that prevents rubber-stamping — the reviewer is spec-grounded and implementer-blind.

### Inputs and config

`L3ReviewBundle` is assembled in `start_governed_run` (`crates/server/src/dev_implement_run.rs`) when
the active project has `l3_review.enabled = true`:

```rust
pub struct L3ReviewBundle {
    pub story_text: String,    // title + description + contract
    pub rules_prose: String,   // the project's rules for this repo as prose
    pub model: String,         // from project.l3_model() — the configured or fallback model
    pub llm: Arc<dyn LlmPort>, // the LlmPort seam (crates/llm), formerly named Completer
}
```

`L3ReviewConfig` (`crates/server/src/project.rs`) is stored on the `Project` struct:

```rust
pub struct L3ReviewConfig {
    pub enabled: bool,   // default: false (opt-in per project)
    pub model: String,   // empty = fall back to project.tier_map.balanced
}
```

`project.l3_model()` returns `l3_review.model` when non-empty; falls back to `tier_map.balanced`.

**API for setting L3 config:** `ProjectStore::set_l3_review` exists in `project.rs`. A dedicated
HTTP route for the settings UI is **not yet wired** — the config is stored and read correctly, but
the project-settings gear popup in the UI does not yet expose an L3 review toggle (in progress).
The server already checks `proj.l3_review.enabled` and resolves `proj.l3_model()` in the dev run
path; adding a route and UI control is a follow-up.

### How it hooks relative to Layer-2

In `execute_dev_implement_run` (`crates/server/src/dev_implement_run.rs`):

1. The dev agent runs (Layer-1 gated — same as always).
2. Layer-2 post-task checks run (`CheckRunner`). **If L2 has violations, the iteration bounces
   immediately and L3 does NOT run** — the code must be accepted by L1+L2 first.
3. **Only on a clean L2 pass**, and if the L3 bundle is present, `run_l3_if_enabled` runs: calls
   `worktree_diff`, feeds story + rules + diff to `run_l3_review`, and emits a `layer-3` gate event
   (info/pass/bounce). (Code path: the `Ok(violations) if violations.is_empty()` arm in the bounce
   loop.)
4. If L3 bounces, the bounce reasons are fed back to the agent on the next iteration (shared
   bounce-and-revise budget with L2). A `layer-3 bounce` event is recorded in the run log.

**The bounce loop feeds failures back into the re-prompt (LIFECYCLE-5).** The implement prompt is
split into a stable `base_task` (built once — the cache-friendly prefix) and a per-pass `task`. On
each bounce, `append_bounce_feedback(&base_task, iteration, &feedback)` rebuilds `task` with the
failed iteration's feedback appended at the **tail**, so the re-run agent gets NEW information instead
of re-reading the identical prompt. Tail placement keeps the KV-cache prefix warm (only the error
delta is new). `feedback` is **stack-agnostic** — whatever the check emitted: the violated rule ids
from Layer-2 (Rust clippy/test, tsc, pytest, go vet, manifest checks), the Layer-3 reviewer's
findings, or the integration-gate contract-mismatch reason — applied at all five bounce points. It
mirrors the `directive_grounding` tail-append from `resume_governed_run`. (Honest limit: the
`CheckRunner` trait returns `Vec<RuleId>`, so Layer-2 feedback carries rule ids, not raw compiler
stdout; L3 and the gate carry full reason text. Richer Layer-2 feedback awaits a trait change routed
separately.)

L3 therefore runs **once the change is code-complete and has passed L1+L2** (the reviewer never
sees code that hasn't cleared the mechanical checks). It can run on more than one iteration only
because an L3 bounce sends the agent back, after which L1+L2 must pass clean again before L3 re-runs
— it is never parallel to L2. An empty diff skips the L3 call (logged as "Layer-3 skipped: no diff
to review").

### `ReviewVerdict`

```rust
pub enum ReviewVerdict {
    Pass,
    Bounce { reasons: Vec<String> },
}
```

`parse_l3_verdict` parses the LLM's text response: a `PASS` prefix → `Pass`; any `BOUNCE` prefix
followed by bullet-list lines → `Bounce { reasons }`. Malformed / unrecognised output → `Bounce`
with empty reasons (safe default — never silently approves).

---

## 10e. `emit-local` — regenerate governance files on local disk

### The problem this solves (issue #106)

Before `emit-local` was added, `arm_files_for_repo` (the apply step) only pushed governance files
to GitHub (`camerata/onboard-governance` branch). After onboarding, if a user edited rules in the
Rules view, there was no way to re-emit `AGENTS.md` + `CONVENTIONS.md` locally — the next push
would write the old files. The **Regenerate CI workflow** button also only wrote to GitHub.

`POST /api/projects/:id/emit-local` (`emit_project_local` in `crates/server/src/lib.rs`)
regenerates `AGENTS.md` and `CONVENTIONS.md` (and the check manifest `.camerata/checks.toml` and
CI workflow `.github/workflows/camerata-gates.yml`) **directly into the repo's local clone**.
By default it writes locally with no commit; an `EmitLocalReq` body carries three cascading flags
(`branch` → `push` → `open_pr`) that escalate to a governance-branch commit, a push, and a PR.
`normalize_emit_cascade(branch, push, open_pr)` enforces the cascade server-side (a PR implies a
push implies a branch) so a malformed request can never push or PR without the prerequisite step;
`crate::workspace::apply_local` performs the local write. A push or PR requires a GitHub token.

### What it does

1. Loads the active project's ruleset and resolves the arm rules.
2. Filters to `scope = "repo-local"` rules only (cross-repo and process rules are project-level).
3. Calls `arm_files_for_repo` for each in-scope repo — the same function the Apply step calls.
4. Writes the generated files into each repo's local clone directory (`resolve_repo_dir`).
5. Returns `{ "ok": true/false, "message": "..." }`.

No baseline is written on re-emit (it is a ruleset refresh, not an initial onboarding). Re-emit
requires at least one repo to have a resolved local path — it returns `ok: false` with a
descriptive message when no local workspace is configured.

### UI surface

The single **"Emit rules locally"** button in the **Rules view** (`crates/ui/src/cockpit/rules/rules_view.rs`)
calls `POST /api/projects/:id/emit-local`, sending the three cascading toggles (Save emits on a new
branch → Push to GitHub → Open a PR). The old separate "Emit ruleset to repos (re-emit)" PR button
is removed. The label switches to "Emitting..." while in flight.

The Rules view also exposes **"Reconcile with repos"** (`GET /api/projects/:id/reconcile`,
`reconcile_project`), which reads each repo's emitted gate config (local working copy first, then
the GitHub governance branch) via `crate::reconcile::reconcile_repos_local`, then `adopt_from_applied`
mirrors the discovered base selections and merges custom rules back into project state.

---

### Process model

`camerata-ui` is the Dioxus desktop binary (`crates/ui/src/main.rs`). It calls
`dioxus::launch(App)`. The `App` component uses `use_hook` to spawn a background
OS thread that runs a separate `tokio::Runtime` and calls
`camerata_server::serve("127.0.0.1:8787")`. This makes the UI binary
self-contained: it brings its own BFF. If the port is already in use (standalone
`camerata-server`), the bind fails harmlessly and the cockpit uses the external
server.

### Views and navigation

The cockpit's top-level state machine is `CockpitScreen` (Projects / InProject).
`CockpitShell` renders `ProjectGate` until a project is opened, then `CockpitApp`.

Inside a project, `CockpitView` (an enum in `crates/ui/src/cockpit/app.rs`) selects
the active tab. The nav order is: **Onboard repos · Governed Development · Rules ·
Routines · Repository Workspace · Settings · Docs.**

| Variant | Nav label | What it shows |
|---|---|---|
| `Onboard` | "Onboard repos" | Brownfield onboarding wizard: scan → audit → propose rules → arm → apply. |
| `Stories` | "Governed Development" (the default landing tab) | The Issue Management + WorkItem table + UoW cards + dev-controls surface. Renders `GovernedDevPage`. No settings gear or popup on this page. |
| `Rules` | "Rules" | Active project ruleset management after onboarding. Rule tables grouped by domain (corpus folder), collapsed by default; clicking a row opens a rule-detail modal. Rules-only: model config is in Settings. |
| `Routines` | "Routines" | Scheduled-routine dashboard. |
| `Workspace` | "Repository Workspace" | Local workspace: clone repos, checkout status, ship (push + PR). |
| `Settings` | "Settings" | Consolidated configuration: cross-project credentials (OpenRouter key + GitHub token, keychain-backed, masked) and Bombe animation controls; per-project model configuration (profile, fleet bands + fallback chains, Designer vision band, helper steps, L3 review). |
| `Docs` | "Docs" | In-app documentation viewer: `USER_GUIDE.md` and `TECHNICAL.md` rendered as markdown. |

`CockpitNav` (`fn CockpitNav(view: Signal<CockpitView>)`) renders the tab bar;
clicking sets `view.set(...)`.

### The Governed Development page

`GovernedDevPage` (`crates/ui/src/cockpit/uow.rs`) is the work-item / UoW surface
reached via the "Governed Development" tab. Its left nav (`GovDevSel`) is an
"Issue Management" entry plus a card per UoW:

- `IssueManagementPanel` — the GitHub-specific piece (connection summary + the
  manual "pull" action: the adapter seam), then a provider-agnostic
  `WorkItemTable` + `WorkItemDetail` that operate purely on the `WorkItem` DTO.
- Selecting a UoW renders `UowDevControls` — the step-bound governed-dev surface
  keyed by the UoW's story id. The old standalone "Run this work (governed)" button is gone;
  runs are now bound to the UoW lifecycle stage. `UowDevControls` contains:
  - `UowStepRunControls` — the lifecycle strip (`UowLifecycleStrip`: Intake → Investigating →
    Decisions Approved → Development → Awaiting QA → Signed Off), with the run control for the
    active phase rendered inline. At Intake: model select + **▶ Begin investigation** (single-model).
    At Decisions Approved: Strongest/Balanced/Fast tier selects + **▶ Run development (governed)**
    (three-tier, orchestrator-led) + the default-OFF **"Bootstrap run — skip layer-2 checks"**
    toggle (§3 bootstrap bypass). At Investigating: **Approve decisions** transition only. The
    per-run tier selects are run OVERRIDES that default from the project tier-map (the default is
    edited in the gear popup below).
  - An **Open work item** button (next to "Open issue ↗") that opens the `WorkItemDetail` modal
    for this UoW — with a **Comments** section (fetched per work-item id, each comment rendered
    through `md_to_html`) and the modal's redundant create/open-UoW affordance hidden
    (`show_uow_action = false`).
  - The **Add comment to issue** box with GitHub-style inline `@`-mention autocomplete (the active
    tail `@partial` triggers a dropdown of the repo's assignable users; replaces the removed
    manual "mention @handle" row and the older "Ask the team" clarify panel). Pure helpers
    (`active_mention_partial`, `apply_mention_selection`, `filter_mention_candidates`) drive it.
  - An **Update branch (AI-assisted)** control (§10): a local/origin branch picker + model select +
    button that drives `AgentActivity` on the returned run.
  - **Pull latest work item**, gate self-check, agent activity, `UowPanel` (post-run read-out),
    live run + provenance + sign-off.
  This is the surface that replaced the retired adopt-issue flow (§10).

Project-level configuration (loop guard, model tier map, designer band, helper-step models, stall
thresholds, and L3 review) lives in the dedicated **Settings** nav item, not on the Governed
Development page. The Governed Development page shows no settings gear or popup. Per-run model
overrides (the Strongest / Balanced / Fast selectors on the UoW card) still appear inline, but
they are run-scoped overrides that default from the project tier-map in Settings. See
`docs/decisions/2026-06-21_uow_workitem_ux.md`.

The **deterministic-scan progress** component (`DeterministicProgress`) and the **scan-type
selector** checkboxes live on the Onboard tab's audit UI (§6), not here.

`NewAuthoredUowButton` in the left nav creates a blank draft UoW and opens `StoryAuthoringPanel`
(the AI story-authoring surface, §10) in place of `UowDevControls` until the draft is published.

### N-level generic issue grouping in `WorkItemTable`

`WorkItemTable` (in `cockpit.rs`) renders GitHub issues grouped by their hierarchy.
The grouping is generic: for each issue, an `ancestor_path` is computed from the
GitHub issue tree (parent issue → grandparent → ...). Each ancestor depth level gets
its own **Chorale grouping column** in the table. GitHub enforces an 8-level
ceiling on sub-issue nesting, so at most 8 grouping columns appear.

**Group headers are the parent issue's own title** — NOT a synthetic label like
"Epic" or "Theme". This is a deliberate choice: the label would be Camerata's
guess at the issue's organizational meaning; the actual title is what the team put
there and is always more accurate.

See `docs/decisions/2026-06-22_issues_table_grouping_and_chat_context.md`.

### Token usage meter

A compact, persistent `UsageMeter` component is pinned to the right of the cockpit
nav row. It polls `GET /api/usage` every ~4 s and displays cumulative
`<tokens> tok · $<cost> · <calls> calls`. Click to expand a by-model breakdown.
When `rate_limited`, it shows a distinct amber pulsing "Rate-limited — retrying"
badge instead of the normal readout.

`GET /api/usage` returns:
`{ input_tokens, output_tokens, cache_read, cache_creation, total_cost_usd, calls,
by_model:[{model,tokens,cost,calls}], rate_limited, last_rate_limit }`.

The ledger (`usage_ledger::UsageLedger` in `crates/server/src/`) is a process/session-global
`Arc` in `AppState`. `Llm::complete` and `Llm::complete_streaming` record every
successful response and run the rate-limit detector on every failure — one
chokepoint, so the ledger sees all call paths. It accumulates across ALL model
calls (audit, calibration, chat, story authoring, decomposition, escalation,
clarification).

**Provider-agnostic cost fallback:**
1. `cost_usd` present (Anthropic CLI) → add verbatim.
2. Tokens present + model in `MODELS` (Gemini shape) → derive from list pricing.
3. Unknown model → accumulate tokens at $0 (never a panic).

`note_failure` sets `rate_limited=true`; any successful `record(...)` clears it.
This is **observability only** — no gate change, no model-selection change.

See `docs/decisions/2026-06-22_token_usage_meter.md`.

### Chat — project-grounded context

The `ChatBubble` component retains context across the session (conversation
history is held in component state). When a project is active and issues are
pulled, the chat assistant is grounded on both: the active project's rule
selections and any issues currently loaded in the Governed Development tab are
included in the chat system prompt. The assistant can answer questions about which
rules apply to the open project and what the pulled issues say without the
architect re-pasting context.

### Chorale tables

The brownfield audit findings table and the proposed-rules table use
`chorale-core` and `chorale-dioxus` (the headless table library from
`github.com/zernst3/rust-chorale`). Columns are defined with `ColumnDef`,
rendered with `Table` / `CellRenderer` / `RowCellRenderer`. The cockpit overrides
chorale's CSS variables to match the app's warm terracotta palette.

### Chat: the focused finding (#454)

`GET /api/projects/:id/chat/finding?key=<site key>` (`crates/server/src/chat_finding.rs`) answers the
focused context of one row of the project's latest inspection, read from the same sealed and overlaid
report the review screen reads: the rule's full text from the rules the latest inspection ran with
(`load_review_corpus_strict`; directive, why, enforcement kind,
options with the default, sources), the evidence and suggested fix, why it is held (the gate's holds),
the review context's own row block (group reviewer columns, stage 2 verdict, possible duplicate,
merge), the rows merged into it, earlier decisions on rows of the same rule (at most 20) and a wide
code window. The window (`wide_window`) is the enclosing function (`camerata_checks::extract::enclosing`)
or 80 lines either side, whichever is larger, capped at 400 lines kept around the cited line. The read
(`read_refusal`) is allowed only for a repository of the project and a plain relative path (no root,
drive prefix, `..`, `.` or NUL; a `:` elsewhere in the path is allowed); `edits::routes::source_of`
then reads the clone (refusing a path that resolves outside it, a symlink out of it included, and an
excluded file) and the text passes `onboard::redact::files_for_model_with(.., true)`, redaction forced
on. The whole focused text then passes `onboard::redact::redact_visible` before the route answers,
again whatever the redaction flag says: the row's text, evidence, fix, merged rows and earlier
decision reasons come from the overlay applied after the seal, and a reviewer-added finding's snippet
and a decision's reason are stored as typed. The route tests (`chat_finding/tests.rs`, `mod route`)
switch the flag off for their own thread only (`onboard::redact::RedactionOffOnThisThread`, test
only), never through the process environment. The UI's `FindingContext.focused` carries the text into LAYER 4 of the chat
prompt, with `FOCUSED_FINDING_GUIDE`: the six explanation modes, honest uncertainty (say when it
cannot tell and what would settle it) and no ruling (evidence both ways).

**The Ask action.** `crates/ui/src/cockpit/ask.rs` holds `AskButton` (a `btn-edit-sm` "Ask" button)
and `AskTarget` (the row's site key, rule, severity, repo, path and line). Every review row draws it:
the tree's `SiteRowView`, the escalation queue's `QueueRowView` (both from `AskTarget::of_site`), the
Flat view's `FindingsTable` through the `ASK_COLUMN` row renderer (all five triage tables) and the
stacked view's cards (`StackCardView::ask`, from `AskTarget::of_finding`). A click stops propagation
(no cursor move, no tick) and `ask_about` writes the app's `Signal<Option<FindingContext>>` (provided
in `main.rs`) with the row's key, the open project from the review shell's `ReviewProject` context and
a new `serial`; the views stay props only (two context reads, one signal write, no I/O). The
`ChatBubble` injects a new ask when `injection_key` (rule, path, line, key, serial) changes: it opens,
clears the transcript, bumps the conversation's `generation` (so a reply still in flight for the
earlier row is dropped, never shown in the new conversation or sent as its history) and reads `GET /api/projects/:id/chat/finding?key=` (`fetch_focused_finding`) in
a resource. `focus_read` turns the answer into `FocusRead` (`NotAsked`, `Reading`, `Ready`, `Failed`),
matched to the ask by key and serial so a late answer for an earlier row is never used; `with_focus`
puts the text in `FindingContext.focused`; `focus_block` disables Send while reading or after a
failure, and `focus_failure` is the line the transcript shows. **New chat** and leaving the project
drop the focus without re-applying the same ask. Tests: `cockpit::ask::tests` mounts the real tree,
queue, Flat view (each triage table) and stack beside the real `ChatBubble` against a stub server and
clicks Ask; `a_failed_focused_read_says_so_and_sends_nothing`;
`a_late_reply_for_one_row_never_lands_in_the_next_rows_chat`; and
`chat::focus_tests::a_focused_read_for_another_row_or_another_ask_is_still_reading`.

**The chat's backend and model while a project is open.** `AppState::chat_llm_for(Some(project))` is
`llm_for_project(Some(project))`, the rule the project's inspection follows: the project's own
`backend` decides and a client engagement on `cli` is refused with the lock's message. The Chat
backend setting decides only for the project-less chat (`chat_llm_for(None)`). The UI's
`ChatContext::send_block` reads the project's `backend` from `GET /api/projects/active/context`
(which now also answers `backend` and `chat_model`). The chat model is a per-project role:
`ReviewSettings::chat_model` (empty means not set, not written while empty), set through the
step-models route (`step: "chat"`, `ReviewModelStep::Chat`) by the **Chat model** row of the
inspection settings (`Stage::Chat`) or by a pick in the chat box while the project is open
(`persist_chat_choice` with the project id). `resolve_chat_model_for_project` resolves: the request's
model, the project's role, the app-level `chat_model`, `DEFAULT_MODEL`.

**The per-question input limit.** `Settings::chat_input_token_cap` (app settings, `None` means
`DEFAULT_CHAT_INPUT_TOKEN_CAP` = 400,000; `POST /api/settings/chat-input-cap`, read back in
`GET /api/settings` as `chat_input_token_cap` and `chat_input_token_cap_default`). The `chat`
handler estimates the input (`estimated_input_tokens`: system prompt plus the rendered prompt with its
history, four bytes a token) after the client lock and before the completer is built; over the limit
`chat_input_cap_refusal` answers 413 with how far over it is and what to do, and no model is called.
The default sits above the two baked-in guides (about 300,000 tokens by the same estimate).

**The rules catalog names the enforcement kind (#95).** LAYER 2 (`fetch_rules_catalog`) renders each
rule as `- ID [domain · scope · enforcement]: title`, with `kind not stated` when the corpus gives
none, and the layer header reads "every rule: domain · scope · enforcement kind, alternatives".
`/api/corpus-rules` already answered `enforcement`.

### Chat + terminal popups

The `ChatBubble` component (`crates/ui/src/chat.rs`) is a floating overlay added
in `crates/ui/src/main.rs` alongside `CockpitShell`. It is always rendered (not
inside the cockpit nav) so it persists across tab switches.

The terminal popup (`crates/ui/src/terminal.rs`) connects to
`GET /api/terminal/ws?cwd=<path>` (issue #38 PTY+ws endpoint). Each WebSocket
connection spawns a PTY-backed shell via `portable_pty`. The client uses
`xterm.js` inside the Dioxus desktop webview; the PTY reader runs on a
`spawn_blocking` thread and forwards bytes through an `mpsc` channel to the
WebSocket sink.

### Style

All CSS is one `pub const GLOBAL_CSS: &str` in `crates/ui/src/style.rs`, injected
as `style { dangerous_inner_html: GLOBAL_CSS }` in `App`. The markdown CSS class
is `.chat-turn-text.md` and styles rendered HTML from `pulldown-cmark` (tables,
code, headings, lists).

### Theme: "Bletchley industrial amber"

`crates/ui/src/style.rs` line 4 declares the theme name and palette. The palette is dark
near-black ground with warm amber accents:

- `--accent: #ca8a04` (amber gold) — the primary interactive colour.
- `--accent-ink: #b07803` — darker amber for text and hover states.
- `--accent-wash: rgba(202,138,4, 0.12)` — faint amber fill for badges and hover backgrounds.

The chorale table CSS variables are mapped onto the Bletchley amber scheme so the audit findings
table, proposed-rules table, and the work-item table share the same warm palette.

### `BombeBg` — background Bombe machine animation

`crates/ui/src/bombe_bg.rs` contains the `BombeBg` component — a full-viewport CSS-animated
homage to the Bletchley Park Bombe codebreaking machine. It renders as a fixed-position
background layer (`pointer-events: none`) so it never interferes with interactions.

**The Bombe is an AI-activity indicator.** It is RESERVED for genuine AI / heavy work: it is the
visual "the machine is doing real thinking" signal, and its gravitas only holds if it is not spent
on trivial loads. A `LoadingGuard` is therefore created ONLY around AI / long-running operations,
never around a quick list fetch. The guard call sites are the only things that animate it:

- **Chat turns** (`crates/ui/src/chat.rs`): the guard lives for the whole streamed reply.
- **Authoring / investigation / live-run** (`crates/ui/src/cockpit/uow/`,
  `crates/ui/src/cockpit/live_run.rs`).
- **Scans / audits** (`crates/ui/src/cockpit/scan.rs`).

Trivial fetches (project lists, settings, corpus) deliberately do NOT hold a guard, so the Bombe
stays still during everyday navigation.

**Appearance:**
- **Idle (powered down):** dim and desaturated. The machine carries a `filter: brightness(0.72)
  saturate(0.5)` and lower opacity, and the rotors are paused. Text is always readable.
- **Run active (powered up):** the `.bombe-running` state brightens and re-saturates the machine
  (`filter: brightness(1.06) saturate(1.1)`) and raises its opacity. `opacity` + `filter`
  transitions make it LIGHT UP and GO DIM smoothly (it powers on and fades off instead of
  snapping in with the spin).
- **Knob persistence:** the rotor spin animation is ALWAYS applied but PAUSED when idle via
  `animation-play-state: paused` (running flips it to `running`). CSS preserves an animation's
  progress across pause/resume, so each rotor FREEZES at its current angle when work stops and
  RESUMES from exactly there next time, rather than snapping back to its start angle.

The animation is driven by a **global ref-counted loading state** (`crates/ui/src/loading.rs`):

- `provide_loading_context()`: call once at the root to install the `Signal<usize>` (plus the
  `BombeEnabled` / `BombePreview` control signals) into the Dioxus context. Called in `App` before
  `BombeBg` mounts.
- `LoadingGuard::new()`: a RAII guard that increments the count on creation and decrements on
  drop. Created only around AI / heavy work (the call sites above).
- `bombe_running(enabled, count, preview) -> bool`: the single pure (unit-tested) formula shared
  by the guard model and `BombeBg`, namely `enabled && (count > 0 || preview)`.

`BombeBg` computes `bombe_running(...)` and toggles the `.bombe-running` CSS class on the machine
element. The net effect: the background powers up only while real AI / heavy work is in flight.

**Settings controls (in Settings → Cross-project):**

- **Global ON/OFF**: `BombeEnabled`, persisted to `localStorage` under `camerata.bombe.enabled`
  (default `true`). When off, the Bombe never animates regardless of work or preview.
- **Play/Pause preview**: `BombePreview`, a transient in-memory flag (does not persist) that lets
  Settings fire the animation without touching real loading state, so the user can preview the
  Bombe in motion without waiting for a real run.

**Letting the Bombe show through.** The chat panel and the in-app terminal are slightly translucent
(frosted): each uses an `rgba` background plus a `backdrop-filter: blur(...)` so the machine glows
behind them while text stays legible. The terminal additionally sets xterm `allowTransparency` with
a matching `rgba` theme background (`crates/ui/src/terminal.rs`) so its canvas does not paint over
the Bombe.

---

## 12. Worktracker port (WorkItemProvider + the story spine)

`crates/worktracker/src/lib.rs` defines the ports the rest of the stack depends
on. This is the layer the §10 WorkItem/UoW surface is built on top of.

### Canonical shapes

`CanonicalStory` is the normalized story shape the spine renders — the code-level
type the surface calls a "WorkItem" (the rename is deferred; see §10). Its actual
fields:

```rust
pub struct CanonicalStory {
    pub id: String,                         // Camerata's own canonical spine id
    pub external_ref: Option<ExternalRef>,  // the SOURCE (where it is tracked)
    pub title: String,
    pub description: String,                // long-form markdown, NOT Option
    pub status: FeatureStatus,
    pub created_by: String,
    pub targets: Vec<RepoTarget>,           // BUILD targets (repos the code lands in)
}
```

Note `external_ref` (the source/tracker) is independent of `targets` (the build
repos). `FeatureStatus` is Camerata's canonical lifecycle vocabulary (Intake,
Investigating, AwaitingClarification, Planned, Executing, Gating, AwaitingQa,
SignedOff, Done, Blocked, Rejected). Every provider adapter maps to/from this;
provider-specific status names never leak into the spine.

### Two distinct traits

These are separate ports — do not conflate them:

- `StoryStore` — the async spine store `camerata-server` holds as
  `Arc<dyn StoryStore>` (list/get/upsert canonical stories). The ONLY
  implementation is `InMemoryStoryStore` (used for demos, tests, and as the live
  spine cache; `AppState::from_env` selects it).
- `WorkItemProvider` — the per-item sync port (pull one item, write one item
  back, post a comment). Implemented by `NativeProvider` (in-process,
  greenfield/solo) and the external adapters: `GithubProvider` (GitHub Issues),
  `GithubProjectsSource` (GitHub Projects v2), `JiraProvider` (Jira Cloud),
  `AdoProvider<T>` (Azure DevOps Boards). GitHub Issues is the only adapter wired
  into the shipped Governed Development UX (§10); the others are FUTURE.

### Sync policy

`crates/worktracker/src/sync.rs` contains the loop-avoidance engine:
- `apply_inbound` — Guard 1: per-field source-of-truth enforcement (some fields
  are owned by the tracker; some by Camerata). Only tracker-owned fields are
  applied on inbound sync.
- `ExpectedEchoTable` — Guard 2: echo suppression. When Camerata writes a status
  back to the tracker, it records the expected value; the next inbound event with
  that value is suppressed to prevent the sync loop.

### ClarifyBridge

`crates/worktracker/src/clarify_bridge.rs` posts the lead engineer's clarifying
questions to the PO's board and polls for the PO's answer. Provider-agnostic;
adapters implement it per tracker.

---

## 13. Test tiers

The workspace has three tiers of automated tests, all run by `cargo test` and all hermetic
(no real LLM, no network, no `claude`/process spawn):

- **Unit tests (in-crate `#[cfg(test)]`)**: pure-logic and per-function coverage living
  next to the code (for example `bombe_running` in `crates/ui/src/loading.rs`, the gate's
  `check_*` functions, the emit-cascade `normalize_emit_cascade`).
- **Integration tests (`crates/*/tests/`)**: exercise a seam end-to-end across a crate's
  public surface (for example `onboarding_flow_e2e.rs` and `uow_lifecycle_e2e.rs` cover the
  onboarding pieces and the per-transition UoW state machine in isolation; `vcs_action_gate_e2e.rs`
  covers the VCS-action gate's config→rules→decision pipeline).
- **Full-flow E2E integration tests**: hermetic whole-pipeline walks that thread ONE scenario
  through the seams the other suites prove in isolation, in order, together. These are NOT browser
  tests; they drive the in-process native `AppState`, never a real model:
  - `crates/server/tests/governed_dev_run_e2e.rs`, a full governed-dev run. It asserts the gate
    invariants the whole way through: `delegate`/`fan_out` are orchestrator-only and depth-1;
    children are `gated_write`-only and worktree-jailed; Camerata is the sole committer; the
    security floor is always-on. It also covers reconcile + adopt and fan-out partitioning, with a
    no-spawn `ChildDriverFactory` test double so delegation exercises the real gating without
    spending a token.
  - `crates/server/tests/onboarding_full_e2e.rs`, the full onboarding walk:
    scan → propose → apply → mark onboarded → development gate → suppressions registry, asserting
    the arm-file set matches the emit-partitioning contract and that a prose-only apply omits the
    CI-tier files.
  - Two zero-token rehearsals of a whole inspection, on one generated fixture (several repos,
    files the scan leaves out, scripted problems) with every model call scripted. The kit they
    share is `crates/cli/tests/rehearsal/mod.rs`: the fixture, the scripted model, the fake
    Message Batches API, the scripted finder wire and the fault plan (a 429 burst on a batch
    submit, 429s and 529s with a `retry-after` on the finder, a batch that stays in progress for
    many polls, a credit error, a spend limit stop and the resumes that finish the run).
    `crates/cli/tests/scan_rehearsal_e2e.rs` plays it through `camerata inspect`.
    `crates/cli/tests/app_rehearsal_e2e.rs` plays it through the app's HTTP routes on the real
    router in process (create the project, pre-flight, plan, start, preview and resume the saved
    run, review, export gate, export), with the model handed to the app's job through the
    `test-support` seam `network_wait::with_app_run_model`. Both assert the same invariants:
    every admitted file reaches a piece, Coverage names every file left out, no problem is lost
    across the stops and resumes, the spend is exactly the sum of what the scripts reported and
    the export opens and agrees with the run. Each has a small size in the normal suite and a
    full size (about 200K lines) behind `--ignored` that prints wall time and peak memory and
    never asserts them.

    The fake scan tools run the deterministic tool path with real rows: the fake ruff reports a
    fixed, seeded rate of findings (`FakeTools::with_ruff_findings`: of a repository's `.py`
    files in byte order, the second and every fourth after it), so every run reports the same
    rows. Both rehearsals assert that exactly those rows reach the export. The command line
    rehearsal also checks where its spend limit stop lands, by the stage the run records and
    not by a message (the cost checkpoint's `stopped_before`). At the small size the resume
    under the limit pauses in the finder; at the full size it pauses before the group review,
    with the group review as the one stage not started. At the full size the check also reads
    the price that stop recorded for the group review: it must equal the pre-flight's own
    estimate for every row of the report, the tool's included, and exceed the estimate for the
    rows without the tool's. The app rehearsal runs the command line rehearsal first, so its
    command line half makes the same checks at its size; the app's own stops are different (its
    limit pauses the first attempt, a credit error stops the second), so the app run itself has
    no such check.

    **Parity.** The app rehearsal first runs the command line rehearsal at the same size, then
    compares the two client packages entry by entry: JSON field by field, the workbook's inner
    sheets as text and README.txt line by line. Only the fields in the test's `NORMALIZED` list
    may differ, each with its reason (temp paths, run ids, timestamps, the PDF's bytes and the
    manifest's hashes of entries that carry those); any other difference fails the test and is
    written to `app-rehearsal-<size>-parity.txt` in the temp folder. Parity holds the two entry
    functions to one output until #279 merges them. The app cannot force pieces or start under
    the plan's projection, so its rehearsal plays the command line's small size without forced
    pieces and charges each scripted reply a multiple of its base price so the spend limit
    still stops the run (no money figure is in the export).

- **Browser click-throughs** (`crates/ui/tests/clickthrough.rs`, run by `scripts/clickthrough.sh`
  on the Mac gate, not in CI): the real app in a headless Google Chrome against a server seeded by
  `camerata seed-review`, clicked like a person, through the liveview build (`camerata-ui liveview`,
  feature `liveview-review`, never in a release build). The default mount serves only the review
  lanes of one project, against `camerata-server` as a process. The whole-app mount
  (`camerata-ui liveview --app`, #757) serves the desktop window's own `AppShell` (Projects home,
  every nav tab, Inspection setup and live run, results, review shell, Settings) against the real
  router in the test's process, with `with_app_run_model` and `with_agent_factory_override` in
  scope around every request, so an inspection started by a click runs on the zero-token
  rehearsal's recorded judgments (the shared kit above) and makes no model call. Its provider
  clients find the harness's own refusing proxy and no provider key, so a call that went around the
  seams fails `assert_no_model_calls` instead of being refused unseen. A story adds its
  own seed and screen from its own test file; `docs/UI_TESTING.md` (Tier 4) says how. The Agent Pack's
  lane (#773) has its own test binary (`crates/ui/tests/clickthrough_pack.rs`) on the same harness
  and the same whole-app mount (no second mount: the pack's route is its nav tab). Its seed,
  `Seed::Pack`, is `camerata seed-review --variant pack` (`crates/server/src/seed/pack.rs`): the
  made-up client project Acme on a client engagement, its one repository `acme/agent-pack-sample`
  as a real git clone holding the files a coding tool reads beside the inspected code and one
  sealed, released inspection of it, the same bytes every time apart from the moments the server
  stamps its own writes. Its hook (`stack.pack_sample()`) commits a client's edit to the clone and
  re-runs the token-free check at the new commit: a deterministic-only re-inspection through the
  server's own start route, which is where the pack's check runs (#554). A client inspection
  refuses to start on a build with uncommitted changes, so the hook needs a committed build. A watchdog
  kills every process a test started if the test process dies before its cleanup runs (#775).

Two cross-cutting GATES sit alongside those three tiers rather than inside them. Both are described
in full in section 6b and are only summarised here so this section is not misleading by omission:

- **The self-measurement gate** (`./scripts/self-measurement.sh`): the golden-fixture artifact-parity
  harness, the integrity gate's own suites, and the eslint regression suite. Roughly 52 tests, about
  two seconds, no network and no model calls. Its contents also run under plain
  `cargo test --workspace`; the script exists so the signal is NAMED and FIRST rather than buried,
  and it runs in CI as its own job, in parallel with the test gate.
- **The requirement-traceability gate** (`crates/server/tests/requirement_traceability.rs`): fails
  the build when a product requirement has zero tests referencing it, with four auditable coverage
  categories (`Required` / `InFlight` / `Exempt` / `Collision`).

**The discipline these gates do NOT replace, and cannot.** A test must fail BEFORE the fix and pass
after. A test that passes against unfixed code proves nothing, and neither gate can detect that: a
requirement can be fully traced by tests that are all vacuous. The documented cautionary case is the
severity ceiling in section 6a, where four green tests guarded a mechanism that was completely inert
because no corpus rule authored a ceiling for them to clamp.

---

## 14. Saved runs and resume (`run_store`)

**Why.** A client deliverable never contains a failed or unfinished part, so a failure must cost
only that part. Every inspection (the `camerata inspect` pipeline and the cockpit's scan job) is
saved in `<state dir>/runs/<run-id>/` (mode 0700, because it holds model answers derived from
client code). Every file is written to a temporary name and renamed, so a process killed at any
instant leaves the old file or the new one, whole.

**Layout.** `run.json` holds the record: per repo the commit and a digest of the tree state at the
start and at the end of the last attempt; the models and mode; the rules fingerprint and the
`AiScanKey`; the engine pin (`pin`, below); the engine version string (`engine_version`, the crate version plus the prompt schema version, kept for the operator and no longer a resume rule); the reruns and rechecks the run has had (`reruns`, section 6k); the seed the
prompt delimiter tokens are drawn from; the arguments the run started with; and the plan of parts
with their status (`pending`, `running`, `done`, `failed`). The plan is written, every part pending,
before any work starts: per repo the tools, scan, calibration, alternatives (only when the corpus
resolves rule alternatives), detail and fix parts, then, once for the whole run, the group review,
the merge and the export (`PartKind`, `plan_for` in `run_store.rs`). The agent finder's pieces are
failures of the scan part (their pass names start `agent finder`). The run record also holds the
group review model and the finder the run started with (`ModelsRecord.group_review` and `.finder`).
Besides those files the run folder holds `checkpoints/` (stage checkpoints), `cost_checkpoint.json`,
`duplicate_checks.json` and, for the agent finder, `finder-rooms/` and `finder-traces/` (section
6i lists them all). `calls/<digest>.json` holds every model answer for one request, by
occurrence. `batches/<digest>-<n>.json` holds a submitted Message Batch (its id the moment the
submit returned, its results once fetched). `lock.json` is the lock (below) and holds the process id and a heartbeat time.
`prior_manifest.json` is the incremental baseline the run started from.
`rules/sha256-<hex>.json` is the rule snapshot (below).

**The inspection date (#780).** A package carries one inspection date, fixed when the run starts
and saved with the run (PO ruling, 2026-12-05). `RunStore::create` reads the run clock once
(`run_clock::now`) and saves the instant in `run.json` as `inspection_started_at` (RFC 3339, UTC,
whole seconds), before any part runs. Nothing changes it after that: a resume (`camerata inspect
--resume`, the app's "Run what remains"), a rerun and a recheck all keep it, so a run started before
midnight UTC and resumed after it prints the day it started. Each caller that finishes a scan
(`camerata inspect`, the cockpit's scan job, the synchronous audit route) copies it onto the report's
provenance with `run_store::stamp_inspection_date`, beside the build it was scanned with; a scan that
saves no run (the synchronous route, an internal `camerata inspect` with no run folder) cannot be
resumed and is dated by its own start. Every surface reads it through one function,
`report_export::scan_instant`: the PDF cover's "Inspection started" row and page footers
("Confidential, prepared for <client> on <date>"), the PDF's creation time, the workbook's sheet
footers, its Index row "Inspection started" and its document properties and the manifest's
`generated_at` and `inspection_date`. None of them reads the clock at export time.

The report version date (#720) is separate: it is when the version was sealed, and the cover prints
it as "Report version N, sealed <date>". Version 1 is sealed when its inspection finishes, so it is
dated by the report's `finished_at` (a finish that does not read falls back to the inspection date,
never to the clock); a later version by the recheck that sealed it (round 2 ruling on #780). A run
started before midnight and finished after it therefore states both days, each under a label that
says which date it is. The file timestamps inside the zip are the time of the export, by design: they
record when each file was written, and no reader takes the inspection date from them.

A run saved before this field (no `inspection_started_at` in `run.json`) gets one the first time it
is opened again (`RunStore::open`, which a resume, `--rerun-deterministic` and a recheck all go
through), in the same write that marks it running: the date its saved `report.json` states (the
date every package sealed before #780 printed: its finish time, else its start time), else the
record's own `created_at`. If neither reads, the run is refused in plain words and `run.json` is left
as it was; it is never dated by the day it was opened. So an old run rerun on a later build after
midnight keeps its original date (`inspect_rerun_e2e`,
`an_old_run_rerun_after_midnight_keeps_its_original_inspection_date`). A report saved before this
field that is only exported again, never reopened, reads as before: its finish time, else its start
time, so a package sealed then is exported again with the same date. The package assembly fails
closed (`release_gate::require_inspection_date`): a saved start that does not read, or a report with
no time at all, refuses the export with a sentence naming the problem (`InspectionDateUnreadable`;
the app's export routes answer 422 with `gate: "inspection_date"`), and never falls back to the
other stamps or to today.

Tests fix the clock with `CAMERATA_TEST_CLOCK` (an RFC 3339 instant), which the server crate's own
unit tests honour and the `camerata` binary honours only with `CAMERATA_OFFLINE=1`, as every test
that starts it sets; a value that does not read refuses the run before anything is saved. The test
clock stays in the shipped binary (round 2 ruling on #780), but a client inspection refuses while it
is set at all, readable or not: `run_clock::client_refusal`, checked inside
`engine_pin::client_start_refusal` (so every place that refuses a client run on a build it cannot
name refuses this too: a start from the command line or the app, a rerun and a recheck) and at both
resumes. Internal runs are not refused. The two `inspect_kill_resume_e2e` tests are internal, start
every run at 23:59:30 UTC and resume it at 00:00:30 UTC, so they cross midnight on every run.

**The rules a run ran with (#560).** Only the inspection is pinned to an engine build; triage and
export can run on any newer build, but the rules a client package carries must be exactly the
rules the inspection ran with. So `RunStore::create`, which the command line and the cockpit both
call, writes the parsed rule set the run loaded to `rules/sha256-<hex>.json`, named by the rule
digest the engine pin records (`camerata_rules::corpus_version`), and refuses to start a run whose
rules cannot be kept or do not match its pin (`run_store::rule_snapshot`). When the cockpit records
the inspection, the snapshot is copied beside the inspection store
(`inspections/rule-snapshots/`, content addressed, and named on the entry as `rule_digest`), because
deleting a client's source removes the run folder while the inspection stays.

Every export (the PDF, the package with its workbook, CSV and JSON, the triage log) and every review
screen (the review rows, the rewrite advisory, the finding modal's fix) reads its rule text, fix
text, citations, severities and sources from that snapshot (`crate::export_rules` in the app,
`rule_snapshot::read_run_dir` at the end of `camerata inspect`), never from the live library; the
guard test `export_rules_guard.rs` fails on any export or review path that names the live loader.
A read verifies the snapshot every time: it must parse, name its kind and format, read back with
no field dropped (a field this build does not know refuses; one this build added since, at its
default, is fine) and recompute to the run's pinned digest. The export fails closed: a missing
snapshot, a digest mismatch or a parse error refuses it with `{ ok: false, gate: "rule_snapshot",
reason, message }`, and a missing one names the backfill command (`camerata run snapshot-rules
--run <id> --from <rule library folder>`). There is no fallback to "AI-advisory, model-inferred"
citations any more.

*A corpus that did not load in full (#628).* An inspection loads its corpus leniently
(`load_corpus_for_scan`): a rule file that does not parse is left out and recorded on the report
(`record_corpus_load_failures`: the ledger, the integrity gate, one coverage note per file), and a
missing corpus folder is recorded the same way, as one failure naming the folder under the
`RULE-CORPUS` sentinel. So is a folder that exists but holds no `.toml` file (a corpus path set to
the wrong folder) and a folder whose walk fails (the path names a file, even one whose name ends
in `.toml`). The snapshot is the corpus that loaded, so it verifies, yet it lacks the
rules that did not load. `rules_for_run` therefore asks the inspection's report first
(`InspectionStore::refuse_unloaded_rules_for_run`, which reads `unloaded_rule_files`) and refuses
with the reason `rules_not_loaded`, naming each file by its path: the export routes refuse with
the 422 above (the PDF, the package and the triage log alike), the export-gate panel shows it as
`corpus_problem` and the decision routes refuse with the 503 `corpus_unavailable`, recording
nothing. The panel and the decision routes carry the refusal's own words (the decision routes add
"Nothing was recorded."), never the "could not be read" wrapper or the "Restore the rules ... or
decide the rows one at a time" tail the other snapshot problems get: the rules are intact but
short, so there is nothing to restore, and deciding rows one at a time cannot make the inspection
exportable (`CorpusProblem` in `routes/review_routes.rs`). The release gate's assembly makes the same
check (section 6c), so `camerata inspect` and a recheck refuse too; `camerata inspect` asks the
report before it reads the snapshot, so a run with no corpus folder names the folder rather than
saying it loaded no rule library. The inspection itself still runs on the rules that loaded: an
engine run is not stopped at its start (the agent finder is, `refuse_unloadable_rules`), so its
ledger and integrity gate say what did not run, and its export waits for a new inspection on a
fixed corpus. Whether an engine run should stop at its start too is #816. A review screen without a verified snapshot shows no rule data. An internal
`camerata inspect` whose run folder could not be created goes on and keeps its sealed report beside
its ledger (#561); it keeps its snapshot there too (`<state>/rules/sha256-<hex>.json`, written from
the rules it loaded, `snapshot_beside_ledger`) and its export reads that back with the same verified
read. A client run never starts without a run folder.

*Backfill.* A run made before snapshots were kept is given one with `camerata run snapshot-rules
--run <id> --from <rule library folder>` (`rule_snapshot::backfill`, in its own module
`rule_snapshot/backfill.rs` because it loads an operator-named folder and is not an export path;
shared, so the app can call it too). It loads the folder the way an inspection loads its library and refuses, writing nothing,
unless every rule file loads and the folder's digest equals the run's pinned rule digest; a run
with no pin, no rule library or an id that is a path is refused, and a run that already keeps a
snapshot that verifies is left as it is. An app inspection made from the run picks the snapshot up
at its next export and keeps a copy of it. Renderer,
wording and format fixes in a newer build apply to an older run; the rule content stays the
inspection's.

**Granularity.** Parts are tracked at the stage level in the plan, and individual model calls are
recorded as the stage reaches them, because how many calls a stage makes depends on the stage
before it. A call is stored as good when the model finished (the reply was not cut off) and the
text holds a JSON object that parses. A malformed or cut off reply is never stored as good. A
reply that parses but that a later step rejected (the pass is then a failed part of class
`content`) is set aside at the end of the attempt: all good replies of that repo and stage, or for
a scan pass only the calls over the files it names. A call that failed is stored as failed.

**Resume.** The pipeline is deterministic given the same model answers. A resume runs it again
with the model seam (`run_store::journal`) answering from the store: a good reply is returned
without a model call (and at no cost to this attempt), anything else goes to the model, through
the same retries, outage stop and spend limit. Merging, ranking, ordering and the report are
therefore always recomputed from stored plus new results, and a run resumed after a failure
gives the export an uninterrupted run gives (a test compares them, for a failed scan pass, a
failed sub pass, a malformed answer and two repos). Coverage notes and failed passes are never
carried over from an earlier attempt: the attempt that writes the report makes every one again,
the scan tools' notes (`merge_scan_preview`) included. So a pass that did not run is disclosed
again, once, whatever stage the earlier attempt stopped in: before the scan tools (the fix stage)
or after them (the group review), and however many times the run was resumed (#637,
`inspect_resume_e2e/coverage_notes.rs`). A tool that did not run on an earlier attempt and runs
on the resume replaces the gap with its results, because the report states what the attempt that
wrote it ran. The tests that compare a resumed export with an uninterrupted one therefore hold
the tool set fixed: `inspect_resume_e2e` turns semgrep off in every run
(`scan_tools::DISABLE_SEMGREP_ENV_VAR`), because the shared per-user tooling folder can be
provisioned by another process while a test runs. That is how the two exports came to differ in
CI: a spawned binary of a build before #587 installed semgrep there mid-suite.

Prompt delimiter tokens are drawn from the run's own random seed and the framed text
(`prompt_frame::with_seed`), so a prompt is the same text on a resume and a stored answer matches
it; the seed never leaves the run folder.

**Interrupted runs.** The lock on a run is the operating system's lock on `lock.json`
(`File::try_lock`), held for as long as the process keeps the file open: the kernel releases it
the instant the process ends, however it ends (SIGKILL, a crash, a power loss), and keeps it
through a laptop's sleep. A run whose status is running but whose lock file is missing or no
longer held is Interrupted, at once, not after a timeout. A resume takes such a lock over; a held
lock refuses a second worker, in another process or in the same one, and two takers cannot both
win because the lock is one system call. The file's content (process id, heartbeat every 5
seconds) is for the operator, and the fallback when the lock cannot be probed: then a process
that is gone (`kill -0`) or a heartbeat older than 45 seconds means Interrupted.

*Lock order (#644).* Every place that changes a saved run (`RunStore::open`, `open_for_resume`,
`open_for_rerun`, the recheck, `record_release_from_app` and the cleanup) takes the lock first
and only then reads `run.json`, and its checks are made on that record: a record read before the
lock could be one another worker was about to replace, and the first save would put it back over
that worker's write. The recheck, whose checks run before it opens the run, is refused when the
record it opens is not the one it checked. Letting a lock go empties `lock.json` while the lock
is still held and then releases it; letting go never removes the file. An empty file that nobody
holds reads as nothing working on the run, and a file with content that nobody holds is a holder
that died (stale, taken over as before). Removing the file in either order would let a second taker lock a new file at
the same path while the first still held the old one. The file goes only with the deletes of a
whole run: the cleanup, under the lock; a project delete or a checkout purge, which delete the run
folders they cover without taking the lock (#815). The cleanup deletes a run under its lock,
`run.json` first, so nothing can open the run between the decision and the delete. It rules a run
out on the listed record without its lock and locks only a run the listing allows, deciding again on
the record read under the lock; a resume of that run in the instant the lock is held is refused as
busy and goes ahead when asked again. A run whose folder is deleted between the look for its record
and the lock is no saved run, the same answer as a run that was never there. Batches: an
already submitted batch is polled and fetched, never submitted again. A batch whose results
expired, or that the provider no longer has, before they were fetched is recorded as gone on its
batch file (`BatchFile::gone`; also a batch whose last poll ended with nothing succeeded or errored
and whose fetch then fails). A gone batch is never polled, fetched or handed back again (the journal
answers for it with `BatchGone`), and the rows it owed are sent once more, as a batch chained to it,
the way a credit-stopped row is resent. A resend batch has one owner: a submit never adopts a batch
another file already links to, and for an older run that holds one linked from two files the walk
back picks the file submitted first (#356).

**One resume.** `run_store::open_for_resume` checks and opens a run; `camerata inspect --resume`
and the server's `POST /api/inspections/:id/resume` (the cockpit's **Run what remains**, after
`GET /api/inspections/:id/plan` shows the plan and estimate) both use it. The command line and the
cockpit's scan job are two pipelines that call the same steps; the resume logic, the journal, the
checks and the estimate are shared, not copied.

**Resume rules** (`run_store::check_resume`, the one function behind both the command line and the
cockpit; each refusal is a plain sentence naming what differs). In the order the code checks them:

1. The run is already complete: "run <id> is already complete: every part is done and the export was
   written, so there is nothing to resume". Not an error: exit 0, nothing done.
2. **The engine pin** (`engine_pin::check_pin`, the rule "the build that starts an inspection must
   finish it"). `run.json` holds a `pin` (`EnginePin`), computed once at the start from the running
   binary (`RunStore::create`, `EnginePin::for_run`): the build (`BuildId`: crate version, the full
   git commit, a dirty flag for uncommitted changes, `AUDIT_PROMPT_SCHEMA_VERSION` and the clone
   advisory's prompt schema number), the rule library version (`camerata_rules::corpus_version`, a
   digest of the loaded rules) and the clone judge's resolved model id. Nothing is read from the
   folder the binary runs in. A resume is refused, with a plain sentence that names the saved build,
   when: the run has no pin (it was saved before builds were recorded); this copy cannot name its own
   commit; the saved build recorded no commit; the commit differs ("The build that starts an inspection
   must finish it. Open build X to run what remains, or start the inspection again on this build"); the
   saved build was clean and this one is dirty (a saved dirty build may continue on a dirty build of the
   same commit, and the run keeps the note "Continued on a build with uncommitted changes"); either
   prompt schema number differs ("The questions Camerata asks the model changed"); or the rule library
   digest differs. The older rule that the engine version string must be equal is no longer checked; the commit and the two prompt schema numbers replace it. The clone
   judge model is not compared; a resume keeps the one the run started on and prints a note when it put
   the pick back (`EnginePin::hold_clone_judge_model`). **Starting** a run for a client is also
   guarded (`client_start_refusal`): a client engagement on a build with no commit, or with
   uncommitted changes, is refused before any file is read; an internal run is not. A rerun
   (`--rerun-deterministic`) and a recheck (`--recheck-saved`) relax only the commit rule: they check
   the two prompt schema numbers and the rule library digest (`check_pin_for_rerun`), because they
   never ask a model, and they record both builds (section 6k). The run's pin itself is never
   rewritten, so a normal resume on another build stays refused.
3. A repository of the saved run is not part of this one.
4. **A repository's commit differs:** "repository R is at commit C now; run <id> was made at commit D.
   Check out that commit to resume it, or start a new run".
5. **The files changed.** The tree's digest (status and diff) must equal the one at the start of the
   run or the one at the end of its last attempt (the inspection's own build step can leave files
   behind): "repository R has changes that were not there when run <id> was made (an edited or new
   file); put the tree back as it was, or start a new run".
5a. **Excluded by agreement differs.** The list is a part of the run: its stored replies cover the files that list left out.
6. **The models or mode differ.** The scan, calibration and fix models, the backend and the mode must
   equal the saved ones (resolved ids, so a changed built-in default is noticed). The group review
   model is not compared: a resume keeps the one the run started on and refuses only an explicit
   different one (section 6f). The finder is kept the same way (`hold_finder`).
7. **The rules changed** (the directives fingerprint): "the rules changed since run <id> was made, so
   its stored replies answer different questions; start a new run".
8. The way the scan asks the model changed (prompt layout, measures or models; `AiScanKey`).
9. The run is being worked on right now (a live lock): "wait for it to finish".

A resume is also refused for a run started in the other place: a cockpit run is resumed in the
cockpit (**Run what remains**), a command line run with `--resume`. `--resume latest` picks the newest
run with work left that the asking place started (with `--repo`, of that project). When the resume
starts it prints what remains, how many model calls are stored and will not be sent again, how many
will be sent again, the estimate for the remaining work and what the stored calls cost (a spend limit
counts it). A group review or an agent finder stored reply is replayed through the same code a fresh
one goes through.

**The resume estimate (#576, `run_store/resume_cost.rs`).** A run of the agent finder adds a line of
its own, "finder: N piece(s) stored and not run again; M to run": the finder's pieces live in its
stage checkpoint, not in `calls/`, so they are never counted as stored calls. M is the pieces the
run's pre-flight plan counted (`preflight_plan.json`, kept by `RunStore::arm_checkpoint` when a new
run starts) less the stored ones; a run that kept no plan says the number is not known. The figure is
reached in this order:

1. No model work remains (every model part done, no call owed): "up to $0.00".
2. The engine finder's run recorded its pre-flight estimate of the whole run: that estimate less
   everything already spent (the finder's pieces included), "projected at API prices from the run's
   own pre-flight estimate". A part that failed counts as left to do, as one that never started does.
   This is the figure `--plan-only` prints for those stages.
3. Otherwise part by part: calls owed again at the average of the stored ones, and the agent finder's
   pieces still to run at the cost of the stored pieces, or, with none stored, at the pre-flight's
   cost of one piece (plus its joints calls). The agent finder's pre-flight prices the finder stage
   only, so its figure is never used for the later stages.

Work nothing prices (no call stored to average, no pre-flight figure left) is named after "not
priced:", and the figure reads "at least $X", or "not known" when nothing at all is priced. A part
that has not run is never shown as costing $0.00.

**Saved inspections in the cockpit.** `GET /api/inspections` lists the open project's saved runs
(`run_store::list_inspections_in`): id, start time, repos, status (`complete`, `incomplete`,
`interrupted` or `live`), the number of parts that remain, the expected cost of finishing it, the
origin and whether the cockpit can resume it. A cockpit run records the id of the project it was
started in (`RunRecord.project_id`) and belongs to that project only, however many repos two
projects share; `POST /api/inspections/:id/resume` and `GET /api/inspections/:id/plan` refuse (409,
naming both projects) when the open project is not that one. A command line run belongs to the project that holds every repo it
inspected, by name or by folder. A cockpit run saved before the project id was recorded is placed
by its repos only when exactly one project holds all of them; otherwise it is listed under no
project, and `RunSummary.note` says why. `live` means a process holds the
run's lock: it is never offered. The routes live under `/api/inspections` so they are not confused
with the agent runs under `/api/runs`; the first cockpit build called `/api/runs/:id/plan` and
`/api/runs/:id/resume`, and those two paths remain as aliases of the same handlers for one
release (the cockpit itself now calls the new ones). The scan screen offers the newest unfinished
one on app start and when a project is opened (`cockpit/saved_inspections.rs`), through the same
plan preview, resume request and `LoadingGuard` (`run_what_remains`) as the incomplete-scan banner.

**The diagnostic bundle from the app (#567).** `POST /api/inspections/:id/diagnostic-bundle` (also
under `/api/runs/:id/`, `routes/diagnostic_bundle_route.rs`) makes the bundle `camerata diagnose
bundle` makes, from the run record plus the inspection's own saved report (its ledger, and the
failure report rebuilt by `failure_report::build`), into the app's diagnostics folder. The build, the
leak check, the write and the refusal words are `diagnostic_bundle::make`, which the command line
calls too. The route is refused outside the project that started the inspection, as the resume is.
The incomplete banner's **Make a diagnostic bundle** button shows where it was saved and its preview,
or the server's reason.
**The build that starts an inspection finishes it (issue #341).** Every unfinished row also says
`Started on build <12 characters>` (`InspectionSummary.started_on_build`, from the run's pin), and
`built_from` names the folder that build was compiled in (`BuildId::built_from`, the workspace root
at compile time; operator state only, never exported, dropped by the diagnostic bundle). A row
started on another commit is `other_build`: `resumable_here` is false, the row shows the refusal
(`engine_pin::other_build_refusal`, the same sentence `check_resume` gives, naming the folder when
known) in place of "Run what remains", and `POST /api/inspections/:id/resume` refuses it with 409
before any job exists. "Start again on this build" calls `POST /api/inspections/:id/restart`, which
starts the saved request again from scratch as a NEW run that records `RunRecord.restarted_from`,
with the incremental cache off, so no stored reply of the other build is reused.

**The builds in the package (issue #341).** The scan saves the build it ran on as
`ScanProvenance.scanned_with` (`ScanBuild`: version, commit, dirty, rule library), from the run's pin,
so a later export by another build states it as saved. `CoverJson.scanned_with` and
`json/inspection.json`'s `provenance.scanned_with` carry it beside `engine_commit` and
`corpus_version`, which keep meaning the exporting build. `manifest.json`'s `inspection` block has
`scanned_with` and `package_built_with` objects and keeps `engine_version` for old readers; its
`corpus_version` is the scan's saved library when recorded. An internal README states one line,
`Scanned with and package built with: Camerata 0.4.0, build 1a2b3c4d5e6f`, when the builds match,
else `Scanned with: ...` then `Package built with: ...` (`Scanned with: not recorded` for an
inspection saved before this), with `(built with uncommitted changes)` after a dirty build; the
release gate renders the same lines from the manifest (`render_build_lines`) and holds them equal.
The client PDF's last page carries one sentence (owner ruling Q2): "Inspected with Camerata
<version> (reference <12 characters>). The full technical record is in the manifest file included
with this report.", from the scanning build, and nothing else that identifies a build.

**Where a run is resumed.** A run records its origin (`RunOrigin`): the arguments saved with a cockpit
run are the scan request (`AuditReq`), those of a command line run are the flags (`InspectArgs`),
and each is read back only where it was written. The cockpit restores the request from `run.json`
and starts the same job with `resume_run` set. `camerata inspect --resume <id>` of a cockpit run
refuses in plain words that name the cockpit (and `--resume latest` picks the newest unfinished run
started from the command line). The other choice, resuming a cockpit run from the command line,
would need the project's settings (repo folders, backend, rules) that only the app holds.

**The prompt-token seed is per run.** `prompt_frame::with_seed` runs a future with the run's seed
in a task local, so two audit jobs in one server each draw tokens from their own seed however
they interleave, and one ending cannot clear the other's. Work handed to another task
(`spawn_blocking`) does not inherit it and must be given a token already drawn (the candidate
locator is). The journal checks for the seed before it journals a call or submits a batch: a call
with none in scope would carry a random token, its stored reply could never match on a resume and
it would be paid for again. In the test builds that is an error; in production the call goes ahead
(the money is spent either way), `[camerata-server] WARNING` is printed once and the run record
keeps the note (`RunRecord.notes`). The note is not left in `run.json` alone: `run_store::note_report`
puts the run's notes on the finished report's `message` (the cockpit shows it under the scan
result), and `camerata inspect` prints each as `run note: ...` in its summary (and on stderr with the
failure lines when the export is refused as incomplete). The test build's refusal applies to the
server crate's own unit tests (`cfg!(test)`); the end-to-end tests under `tests/` link the
production build and see the warning and the note instead.

**Exit codes of `camerata inspect`.** 0 complete (or resumed a complete run); 1 failure or refused
resume; 3 release gate refused; 4 spend limit; 6 incomplete, resume it (a failed part or an outage
stop, the reason in `run.json`); 130 stopped with Ctrl+C; 143 stopped with SIGTERM.

**Standard fixes (D8).** A finding the fix model ANSWERED and the checks (identifier grounding,
contradiction, methodology leak) turned down in every round, the single-finding retry included, is
not a failed part. The rule's own authored remediation, instantiated against the finding's own
identifiers, ships in `fix_specific`, and the finding is marked in two `captures` keys
(`report_export::FIX_SOURCE_CAPTURE` = `standard`, `FIX_REJECTION_CAPTURE` = the reasons, secrets
scrubbed and capped). The run is complete: exit 0. Fix work that never ran stays a failed part, so
the run stays incomplete and resumable: a call that failed in transport, or one the spend limit or
an outage stop refused. A rejected finding whose rule has no authored remediation has nothing to
ship as a Standard fix and also stays a failed part (the row is held for review). "Rejected every
round" means the LAST attempt was an answer that the checks turned down: a finding answered once and
then lost to transport or the spend limit in a later round is a failed part. A finding that stays a
failed part gets no fix written into `fix_specific`: the scan cache carries a finding forward and the
next inspection's fix stage skips one that has a fix, so a pre-filled one would be labelled tailored
and never be asked of the model; the export shows the rule's own fix for it as a Standard fix. The
no-code pre-filter's authored fix is marked a Standard fix too (with no rejection reason). A row with
no mark at all (an old saved run, an old scan cache, a carried-forward row) whose `fix_specific`
equals the rule's authored text, as the export prints it, is labelled a Standard fix by that
equality. A primary that inherits a merged member's fix inherits the marker with it. Every export labels each fix with
`report_export::fix_type_label`: "Tailored fix" (a `fix_specific` that is not marked), "Standard fix"
(the marked one, or a row with only the rule's own `fix`), or empty (no fix text). The label is the
`fix_type` field of every `json/inspection.json` row and every row of `json/all-findings.json` and its CSV,
of `json/deviations.json` (always "Standard fix", the rule's own guidance) and of each curated site
in the PDF's data; the workbook has a "Fix type" column on the findings sheets and the Deviations
sheet, and the PDF prints the label in front of the fix. The release gate's dataset check demands
it: a row with a fix and no `fix_type`, a label other than the two, or a label that does not match the
fix the row carries is refused. The reasons the checks gave never reach a client file (a test pins
it, and pins that the label wording holds no word like failed, fallback, rejected or incomplete).
The operator's failure report lists every Standard fix of the run in a `standard_fixes` section of
`failures.json` and under "Standard fixes" in `failures.md`, each with its reasons, as a quality
signal: a reason that names a plain, real name means a checker is too strict (D7 was one). It is not
a failure and is not printed as one. A finding whose detail fell back to the scan's own statement
(R1-1 c) is listed the same way in a `detail_fallbacks` section and under "Scan statements shipped
as the detail".

**Failure report.** `failures.json` and `failures.md` next to the ledger keep each failed part's
attempts as history: a part that a later attempt completed stays with a `resolved_at` time. An
attempt of a part whose replies came back and were turned down lists why in `rejections`, one line
per finding (its place, and the name the fix invented or the name the detail dropped); the
cockpit's failure panel shows the same lines under the attempt.

**Why a stored reply was set aside.** Each call entry in the run store (`calls/<key>.json`) has an
optional `reason`, set at the point of rejection and only on the reply that was rejected: a reply
cut off at the output limit or holding no JSON (status `unusable`), a fix reply with a fix that
named something not in the evidence or that contradicted the detail, a detail reply with an entry
that dropped a name or added a condition. A reply EVERY entry of which was turned down is set aside
(status `rejected`), so a resume asks again. A reply only part of which was turned down stays
`done` and carries the reason: the entries it got right are replayed on a resume instead of being
paid for again, and the ones turned down were re-asked by the stage's own rounds with a changed
request, stored under their own keys. A reply every entry of which was accepted stays `done` with
no reason. The stages reach the store through `LlmPort::note_rejected_reply(request_key, reason,
whole)`, a no-op on every completer but the journal.
The stage-wide set-aside at the end of an attempt (`quarantine_rejected`) now applies to the other
content-failed stages only, with the failed part named as the reason.

**End-of-run second try.** A part that failed gets one more try at the end of its stage only when the
failure was transport trouble (a dropped connection, a timeout, a 429, a 5xx), the one case where the
same request can succeed. A reply the model gave and that was unusable (cut off, malformed, refused, or
turned down by a check) is a content failure: a retry of it must change the request, which the stages'
own rounds do (a doubled output cap, a smaller batch, a feedback line naming the problem, a note on
the scan's malformed-reply retry saying the previous reply held no JSON), and the same request is
never sent a further time. `FailureClass::is_retried_at_end` is the one rule; the detail and fix
stages re-send only the findings whose last attempt failed in transport.

**Incremental baseline.** The incremental manifest is written to the cache only by a complete scan.

**Estimates.** Two figures. `regeneration_expected` (ui-core) is the usual run: every finding
back in the first round, priced at 450 output tokens a finding; it is the estimate the operator
reads and the one a spend limit is checked against before anything starts (a batch submit is
refused only when the expected cost would pass the limit). `regeneration_estimate` is the ceiling
by the detail stage's own limits: the three rounds on every finding (`n/10 + n/5 + n` calls) and
the second try (`n` more), each call priced at its own `max_tokens` (never less than 4,096); the
pre-flight prints it as "at most" and notes when it alone is above the limit. The limit itself is
enforced per call either way.

**Cleanup.** The newest five runs per project are kept. A run that is not complete is deleted only
when a newer complete run exists for the same commits; a run a live process works on never is.

## Appendix: key invariants

1. **The coordinator makes zero model calls.** All model interaction goes through
   the injected `AgentDriver`, keeping the brain deterministic and unit-testable
   with a fake driver.
2. **One enforced gate.** `evaluate_call` is the single source of truth for
   layer-1 governance. The MCP stdio transport and the in-process
   `GovernedGateway` both call it; they cannot diverge.
3. **Fail-closed everywhere.** Unknown session → deny. Unknown rule id →
   no-op (permissive about unimplemented rules, not about calls). Unbound path →
   deny.
4. **Additive enforcement.** Adding a gate arm is one `check_*` fn + one
   `RuleEntry` in `RULE_REGISTRY`. It propagates to the live demo, the fleet,
   and `enforced_gate_rules()` automatically.
5. **Token never hits `.git/config`.** The `authed_url` is used only for the
   transient network call; `clean_url` is the persisted remote.
6. **The UI never calls backend crates in-process.** All cockpit data flows
   through the embedded BFF over localhost HTTP. This is the seam that makes the
   same server cloud-hostable.
7. **The gate never weakens.** There is no runtime path that reduces the
   floor's seven `SEC-*`/`ARCH-*` rules. The bootstrap bypass (`skip_layer2`)
   skips only the post-task layer-2 lint/test bounce; layer-1 is NEVER bypassed.
8. **Test-scope exceptions resolve definitively at the gate.** `TestScopePolicy`
   resolves at write time: `Waive` → allow; `Downgrade` → deny. At the scan layer,
   `Downgrade` findings are kept but down-ranked to `low`/`in_test=true`; `Waive`
   findings are dropped. No ambiguity carries through.
9. **`layer2_commands ⊆ all_ci_commands` parity is structural.** Both the
   Layer-2 runner and the Layer-4 CI workflow generator in `workflow_gen.rs` call
   the same shared functions. The subset invariant cannot drift by convention; it
   is enforced by construction and confirmed by a unit test.
10. **The SSOT manifest is gate-protected.** `SEC-NO-CAMERATA-CONFIG-1` in
    `RULE_REGISTRY` blocks any agent `gated_write` to a `.camerata` path. Only
    operator commits (human) can change what gates run.
11. **Version-pinning drift is a hard violation, not a warning.** A tool version
    mismatch at Layer 2 (`check_tool_version` / `version_matches`) stops the check
    and reports a violation. A warning would let the loop go green on the wrong
    version; a violation surfaces the drift immediately.
12. **The disk preflight guard is the hard backstop.** `ensure_disk_headroom`
    runs before every worktree creation and every `CheckRunner::check`. The hygiene
    sweeps (teardown on sign-off, startup sweep) are best-effort; the preflight
    guard is the non-optional safety net.
13. **No human-visible gate enforcement log yet.** The gate denies and bounces
    silently from the operator's perspective. A human-visible catch-ledger is
    Phase 2 (issue #69). Do not rely on audit trails for denied writes in the
    current build.
14. **No wall-clock run timeouts — liveness is keyed off progress.** There is no
    fixed total-elapsed-time timeout that kills a run. The inactivity window
    (per-line silence from the subprocess) is the stall discriminator; a total
    hard-ceiling exists only as a runaway-process backstop. A legitimately long
    step that keeps emitting output is never falsely killed. Every external call
    (network download, subprocess, filesystem-over-network) carries an explicit
    deadline; an unbounded wait is treated as a correctness defect, not a
    performance tradeoff. See §4a.

### The held export state (`RunRecord::export_held`)

A run whose every part is done and whose only unfinished step is the client release gate (exit 3, a refusal that waits for reviewer decisions) is held. There is no new status: `RunStatus` stays `incomplete` on disk, because a new enum variant would make `run.json` unreadable to an older build. `RunRecord` carries `#[serde(default, skip_serializing_if = "Not::not")] export_held: bool`, and `RunRecord::export_held()` is true for an `incomplete` run when the flag is set, and for nothing else: a run saved before the flag existed is not held (see "Pre-flag runs fail closed" below), and a run with a failed, pending or running part is never held, because the flag is stored only when nothing failed. `RunRecord::state` reports it as `RunState::ExportHeld` (the cockpit listing maps it to `incomplete`).

- **Where it is set.** `finish_run(store, report, export_written, refusal)` takes an `ExportRefusal`: `None`, `HeldForDecisions` or `Other(reason)`. The CLI maps the export error with `export_refusal_of`: `HeldForDecisions` only when the refusal is `ReleaseBlocked` AND every blocking check is a missing reviewer decision (`CheckId::is_missing_decision`, `GateReport::only_missing_decisions`: evidence, merged, restored, split-out, engine-check correction, critical or unsure and split-rule decisions; a problem naming an unreadable Engine Check file, `ENGINE_CHECK_FILE_LOCATION`, never counts); any other gate check (a secret in a path) or error (a zip that cannot be written, the sealed report that could not be saved) is `Other` with a reason naming the checks, never their text. `finish_checked` writes the status, the incomplete reasons and the held flag in ONE `run.json` write and returns a write error (the CLI prints it, and the run then reads as before, never as held). The flag is stored only when the report has no incomplete reason and no export was written, and every later finish rewrites it.
- **Pre-flag runs fail closed.** `RunRecord::export_held()` is the flag (on an incomplete run) and nothing else. A run saved before the flag whose export part failed alone, with no reason (`RunRecord::export_part_failed_alone()`), is NOT held: its gate refusal was never stored, so a secret in a path cannot be told from a missing decision. The import tells it to run `--recheck-saved`, which accepts that shape and records the gate's answer.
- **Interrupted rechecks fail closed.** `RunStore::open` writes the run `running`, clears its reasons and bumps the attempt in one write, and in the SAME write records `RunRecord::reopened_from` (`Held`, or `ExportRefused` for a pre-flag run whose export part failed alone). While the run is `running` with no live process, `export_held()`, `export_part_failed_alone()` and `state()` read it by that settled state: a held run stays held (a resume is refused, a recheck accepted, the import takes it, the listing says held, not interrupted). Every finish clears the field. A run that was neither stays interrupted. `commit_recheck` and `try_add_note` return their write errors, and the CLI says (`record_not_saved_message`, one text per kind of run: held, export refused, other) that the attempt had already marked the run running and raised its attempt number, that the report in the run folder may be newer than the record, what the run reads as and which command to run next. A held run whose recheck gate refuses for another reason is demoted to `ExportRefused` in its own write (`demote_held_to_export_refused`) before the report is replaced. `finish` writes the whole record, so a failed `commit_recheck` followed by a good finish says nothing, and both failing say it once.
- **A refused recheck of a pre-flag run.** `check_pin_for_rerun` refuses when the prompt schema or the rule library changed since the run's build. For a run in the pre-flag shape the recheck and the import both say so and name the way on (a matching build and library, or a new inspection) instead of pointing at the refused recheck.
- **Resume and rerun refuse it.** `check_resume_as` answers "every part is done; decide the held rows in the app, then export there".
- **Recheck accepts it.** `recheck::prepare` stops with `AlreadyComplete` only when the report has nothing unfinished, the record carries no reason and the run is neither held nor in the pre-flag shape (`export_part_failed_alone`); a held run, a pre-flag run or one with a recorded reason, runs the final checks, the seal, the gate and the export again on the newer build with no model call. If the gate still refuses for decisions the run is saved held again with one more entry in `reruns`.
- **Cleanup.** `prune_runs_in` counts only `RunStatus::Complete` as a complete run, so a held run never stands in for one; a client engagement's run is never pruned anyway.
- **Import (`run_import`).** The import accepts `Complete` or held, refuses a run a live process works on (`RunBusy`), and still requires the report's `incomplete_reasons()` to be empty (`HeldReportUnfinished`). The project must hold exactly the run's repositories, and its client engagement setting must equal the run's (`args.client_engagement`, default on), because the app export sets `internal = !project.client_engagement`.
- **The rule selection is compared like with like (#858).** The record keeps one fingerprint of the run's rule selection, `RunRecord::rules_fingerprint`, which is the scan key's `directives_fingerprint` (`scan_cache::directives_fingerprint`: FNV-1a over the sorted `id` and directive pairs) of the STARTED selection: every rule `camerata inspect` curated (`inspect_cmd.rs`, `AiScanKey::new` over `curated_rule_selection`). The report keeps another kind, `provenance.rules_fingerprint` (`scan_cache::rules_fingerprint_with_content`: FNV-1a over the sorted `id@repos#content_hash`, made for the scan cache), and `provenance.audited_rule_ids`, both over the SCANNED selection: `audit_repos` first drops every rule marked `inspectable = false` (`inspectable_rules_for_scan`, the process rules a scan cannot assess). The import never reads the report's fingerprint. `onboard::selection::started_selection_matches` rebuilds the started selection from the report: the audited ids exactly, plus the never-scanned rules `curated_rule_selection` picks for `report.stacks` (each through `domains_for_stack` and `propose_rules_from_library`, as the scan did), each under its default directive. If the stacks do not reproduce them, every combination of the stack-dependent never-scanned rules (at most 8; the bundled library has 2) is tried beside the universal and agentic ones, which every stack selects; over that limit the import refuses and says so (it never passes). Only never-scanned rules are ever added, so a scanned rule more or less, a run started with a directive that is not the default, a scanned id the rules do not hold or one they mark never scanned is refused (`EnginePinMismatch`). The rules are the run's own snapshot (`rule_snapshot::read_run_dir`, verified against the pinned digest), not the live library, so a library that has changed since does not refuse the import, and the app reviews and exports with the same snapshot. A missing or damaged snapshot is refused (`RulesNotKept`, which names `camerata run snapshot-rules` for a run saved before snapshots). A record saved before the fix holds exactly what this needs, so it imports with no rerun and no new field. A cockpit run started with an option the reviewer chose instead of the default is refused by this check (it fails closed); the cockpit already stores its own inspection in the app when the scan ends.
- **Re-import of a rechecked run.** A report whose ledger names a later rerun than the stored entry's replaces that entry in place (`InspectionStore::replace_report`, same entry id), after the same project, exact-repos and engagement checks. Reviewer work lives in the decision and edit stores keyed by site key, so it carries over by key, but site key ordinals are always unique, so `reviewer_losses` compares the (repo, path, fingerprint) group of each key (size and, for repeats, the lines and advisory ids the ordinal follows) between the stored and the new report. It covers decisions (and merge targets), site edits (a split, a Subgroup edit keyed by the site, survives while its site does: its rule group is built by the overlay from the reviewer's label and never exists as a sealed node), text edits of a tree node (Summary, WhyBusiness, WhyTechnical, keyed by node id: refused when the stored tree had the node and the rechecked tree does not) and standards rulings (the rule and option must exist), for sites the stored inspection holds only. A site gone or a group changed refuses with counts per kind (`DecisionsWouldBeLost`, no client text), leaving the store byte-identical. An entry amended by an alternatives rescan (`InspectionEntry.amended`, `AmendedInApp`) is not replaced. An entry with a package stays frozen as released (#417, #646): the rechecked report is added as a new entry beside it in the same project, after the same loss check, so the decisions carry over by site key and only the new rows need one. `InspectionStore::find_run` returns the newest entry of the run, and `set_package` never overwrites a recorded package (the earlier one moves to `InspectionEntry::earlier_packages`). The app's recorded model sessions are kept (union), except that sessions forgotten with a deleted checkout (`model_sessions_cleared`) are not added back. The liveness probe runs before the record is read and again after the report.
- **Not carried.** The run's pin and reruns have no field in `InspectionEntry` (the ledger keeps the last rerun), and an app export does not update `run.json`.
