# ARCHITECTURE.md

> **For the 10-minute high-level map, read [`OVERVIEW.md`](OVERVIEW.md) first.** This doc is the
> detailed layering/runtime view; OVERVIEW is the human entry point.

The Camerata Orchestrator stack, top to bottom and sideways. This reflects the
**verified all-Rust core** (see `RUST_CORE_VERIFICATION.md`). It supersedes the
TypeScript-core / Rust-BFF shape in the earlier `TECH_DESIGN.md` and `UI_DESIGN.md`
diagrams; the design *reasoning* in those docs still holds, only the language
boundary moved.

> **Update (post-#116/#117):** the two headless-core extractions refined the "Orchestrator Core"
> below into three *framework-agnostic core crates* plus thin adapters. The layered chart in the next
> section is the current, canonical view; the ASCII vertical stack further down remains accurate as
> the *runtime / agent-execution* view.

> **Update (2026-07-08, adapter ladder + headless core batch):** a pure contract leaf
> (`camerata-api-types`) now sits under every core and adapter; the LLM provider seam moved out of
> `camerata-server` into its own crate, `camerata-llm`, and was renamed `Completer` -> `LlmPort`; a
> typed HTTP client (`camerata-client`) and a first MCP adapter (`camerata-mcp`) were added above the
> BFF; `camerata-cli` became a real HTTP adapter over that client; and `camerata-ui` stopped embedding
> the BFF in-process, instead spawning `camerata-server` as a subprocess. A governance audit trail
> (`governance_events` in `camerata-persistence`, plus `tracing`) makes gate decisions and lifecycle
> events readable after the fact. See
> [`docs/decisions/2026-07-08_adapter-ladder-and-headless-core.md`](decisions/2026-07-08_adapter-ladder-and-headless-core.md).

> **Update (2026-09-22, audit-integrated alternative recommendation):** many corpus rules carry
> multiple `[[option]]` alternatives, and a project's `chosen_option` selects one. The main audit's
> AI pass (`ai_audit.rs`, `audit_repo`) now folds in recommendation instead of running it as a
> separate scan: for each multi-option **semantic** rule with no operator-forced choice, one
> dedicated recommendation call (`recommend_alternatives`) is fed every alternative for that rule
> (marked with which is currently selected) and returns a `recommended_option_id` plus
> `recommendation_reasoning`, validated against the rule's real option ids (a hallucinated id falls
> back to the selected/default option and is flagged). That decided option's directive then
> **rewrites** the rule's entry in `effective_selected` before the existing chunk/violation pipeline
> runs, completely unchanged, so every finding for a given rule is judged against exactly one option,
> never against every option at once. Each `Finding` is tagged `evaluated_option_id` with the option
> it was judged under, and `report_export::resolve_fix` now resolves remediation by
> `finding.evaluated_option_id`, falling back to the project's `chosen_option` and then the corpus
> `default_option` (`Rule::resolved_option`), so an accepted recommendation's Fix text matches the
> option actually evaluated. Deterministic-floor and single-option rules are untouched.
>
> Two endpoints extend the same AI path: `POST /api/projects/:id/rescan-alternatives` (body
> `{ overrides: [{ rule_id, chosen_option_id }] }`, re-runs the audit for only the named rules with
> the operator's option forced, merges the results into the project's stored last scan) and
> `POST /api/projects/:id/accept-alternatives` (body `{}` or `{ rule_ids: [...] }`, persists the
> current selection into `RuleSelection.chosen_option`, no model call). Both route through the same
> `resolve_backend_for_project` compliance gate and `from_env_with_ledger` usage ledger as the main
> audit. The old "must choose an alternative before arming" block was **UI-only**
> (`crates/ui/src/cockpit/rules/`), never a server-side check: `onboard::audit_repos` has always
> accepted a selected rule with no default and no chosen option, so removing it was a UI change
> (the highlight and hint stay, the disabling behavior does not). See
> [`docs/design/2026-09-22_audit-integrated-alternatives.md`](design/2026-09-22_audit-integrated-alternatives.md).
>
> **AMENDED 2026-10-09 (finding A5.4).** "That decided option's directive then **rewrites** the
> rule's entry in `effective_selected`" was true and was a defect, because it was unconditional.
> When the option the repo followed WAS the rule's own named degenerate form, the violation pass
> judged the repo against its own already-adopted defect, conformance came out perfect, and the rule
> reported zero findings: consistently incorrect read as compliant. `apply_alternative_decision` is
> now the single chokepoint both alternatives branches (operator-forced and model-recommended) route
> through. If the decided option carries `violates = false` it rewrites the directive exactly as
> described above. If it carries `violates = true` the directive is left **untouched** and a
> `Finding` is emitted instead, carrying the rule's own citation and remediation, spliced in after
> calibration and recorded as its own addition-side ledger stage. Rules classified `kind = "defect"`
> are excluded from the alternatives pass entirely, since "no acceptable alternative anywhere" means
> there is nothing to decide among.

> **Update (2026-09-22, per-project backend):** the `CAMERATA_LLM_BACKEND` env var, its
> boot-time hydration in `lib.rs`, and the per-project `cli_active: bool` flag are gone. There
> are now exactly two backend settings: `Project.backend: ProjectBackend { Cli, Api }`
> (default `Cli`) is the source of truth for EVERY project-scoped model call — the brownfield
> scan, the alternative-recommendation pass, the disagreement rescan, and the governed dev
> loop — and `settings.chat_backend` (default `Cli`) is the ONE global setting, used only by the
> project-less chat assistant. `resolve_backend_for_project` (`crates/server/src/lib.rs`)
> resolves trivially: `Cli` -> `Cli`; `Api` with an Anthropic key present (keychain or env) ->
> `Api`; `Api` with no key -> `Blocked`, which surfaces as the "AI review did not run" banner
> while the deterministic floor still runs. No cross-setting override, no silent CLI fallback,
> no env read on any project-scoped path. A project persisted with the old `cli_active` field
> loads as `backend = Cli` on read (migration, not a live conversion). UI: a per-project
> **Backend** control (`crate::cockpit::rules::BackendEditor`) replaces the old "Allow Claude
> CLI" checkbox; the Settings page's global toggle is relabeled **"Chat backend"** and scoped
> to the chat assistant only. See
> [`docs/design/2026-09-22_per-project-backend.md`](design/2026-09-22_per-project-backend.md).

> **Update (2026-10-09 to 2026-10-13, the inspection data model).** Six architecturally
> significant additions, all with code and tests behind them. Mechanics are in
> [`docs/TECHNICAL.md`](TECHNICAL.md) sections 6a and 6b; this block records the shape change.
>
> 1. **A five-kind finding taxonomy replaced a binary one.** `FindingKind` in
>    `camerata-api-types` (`crates/api-types/src/audit.rs`) is the new contract leaf for the
>    inspection data model: `Defect` / `Deviation` / `ConventionObserved` / `NoConvention` /
>    `NotAssessed`, internally tagged on `"kind"` and flattened into every exported row. Three of the
>    five assert that nothing is wrong, so "a row is a violation or it is not" is no longer the model.
>    The field is `Option<FindingKind>`, and an absent kind renders as the explicit wire tag
>    `"unspecified"`, never as `defect`. Notably, this put a NEW type in `api-types` rather than in
>    `camerata-server`, which is the right side of the layering: the taxonomy is shared by the scan
>    pipeline and all three export artifacts, so it belongs on the contract leaf.
> 2. **`SealedReport` makes the exporters' input immutable at the type level.**
>    `onboard::ScanReport::seal()` returns a `Deref`-only newtype; all three exporters take
>    `&SealedReport`. The evidence gate moved out of the export pipeline and into the scan pipeline,
>    upstream of the seal. Post-seal row injection is now a compile error rather than a convention.
> 3. **Rules gained a second classification axis and three authored severity bounds.** `RuleKind`
>    (`defect` / `decision` / `default_with_exceptions`, joined on 2026-10-13 by a fourth,
>    `decision_with_floor`, for a rule with several equal-weight options PLUS named faults)
>    sits alongside the long-standing
>    `EnforcementKind`, and `RuleOption::violates` marks an option as the rule's own degenerate form.
>    `Rule::min_severity` / `max_severity` / `deviation_ceiling` move severity bounds out of prose
>    the pipeline could not read and into structured corpus data applied at the export choke-point.
>    Corpus-load gates fail the BUILD on a missing `kind` or an invalid or incoherent bound. **In
>    flux as of 2026-10-11:** rules are being actively reclassified by `kind`, and a corpus-wide
>    audit of the `violates` flags is in progress. The mechanisms are settled; those data values are
>    not, so do not quote a count of them from any document. See
>    the rule-kind classification notes (private working notes).
> 3a. **A rule can now be EMITTED without being SCANNED.** `Rule::inspectable` (W16,
>    2026-10-12) is a required boolean on every corpus rule. `false` means the rule still
>    ships into the client's `AGENTS.md`/`CONVENTIONS.md` as a directive, but is removed from
>    the scan BEFORE arming, so it can never be recorded verified clean against a codebase that
>    could not have been checked for it. 26 rules are emit-only - the process and agent-conduct
>    rules whose subject is how a team works, not what the artifact looks like. The exclusion
>    point is one line: `audit_repos` shadows its own `selected` binding with
>    `inspectable_rules_for_scan(...)`, so the coverage ledger, `audited_rule_ids`, the semantic
>    prompt and the architectural engine all inherit it.
> 4. **Self-measurement became a first-class surface.** `camerata_server::integrity_gate` plus the
>    `camerata integrity-gate` CLI command turn the pipeline-integrity ledger into a verdict with an
>    exit code, and `camerata inspect` now persists that ledger to `<repo>/.camerata-scan-ledger.json`
>    so it can be re-examined, diffed, or checked in CI without re-running the scan.
>    `./scripts/self-measurement.sh` is the named, seconds-long local gate, wired into CI ahead of the
>    full test run, and `crates/server/tests/requirement_traceability.rs` fails the build when a
>    product requirement has no test referencing it.
> 5. **The Excel deliverable is partitioned by finding kind** (Index / All Findings / Deviations /
>    Conventions / per-area / Dependencies / False Positives / Coverage) rather than being one flat
>    sheet. The PDF stays the summary and `json/inspection.json` stays the whole data set.

---

## The layer separation (post-#116/#117)

**Thesis:** Camerata is a **framework-agnostic governance + orchestration core** wrapped by **thin
adapters**. The core is the single source of truth for *how everything works*; every interface
(visual, CLI, and — planned — chat and voice) is just an adapter over it. **State lives on the
adapter, not in the core.**

- **#116** — the UI headless core (`camerata-ui-core`): pure UI logic/state, no rendering framework.
- **#117** — the backend headless core (`camerata-app-core`): pure app-orchestration domain types +
  state transitions, no transport framework.

Both are enforced by `RUST-HEADLESS-CORE-1` + `RUST-PURE-STATE-TRANSITIONS-1` (see `../CONVENTIONS.md`).

```mermaid
flowchart TB
    subgraph SURFACES["① Surfaces: how humans, agents, and external MCP hosts drive Camerata"]
        direction LR
        UI["Cockpit UI<br/>(Dioxus desktop)"]
        CLIBIN["CLI<br/>(camerata)"]
        MCPHOST["External MCP host<br/>(e.g. Claude Code, any MCP client)"]
        CHAT["Chat adapter<br/><i>(planned)</i>"]
        VOICE["Voice adapter<br/><i>(planned)</i>"]
    end

    subgraph LADDER["② The adapter ladder: one capability surface, many typed bindings"]
        direction LR
        MCP["<b>camerata-mcp</b><br/>rmcp stdio server:<br/>verbs exposed as MCP tools"]
        CLIENT["<b>camerata-client</b><br/>typed async HTTP client over /api/*<br/>(shared plumbing under mcp + cli)"]
    end

    subgraph CONTRACT["③ Capability surface: the governed verbs (one contract)"]
        direction LR
        HTTP["HTTP / WS<br/><b>today</b>"]
    end

    subgraph ADAPTERS["④ Adapters: own STATE + transport/render (thin shells)"]
        direction LR
        SERVER["<b>camerata-server</b><br/>Axum HTTP/WS BFF · owns the stores · drives core transitions"]
        STATE[("State / stores<br/>Project · Uow · Run · Escalation<br/>Routine · Checkpoint · …<br/>in-memory + camerata-persistence")]
    end

    subgraph CORES["⑤ Framework-agnostic CORES: no transport, no renderer · SOURCE OF TRUTH"]
        direction LR
        APPCORE["<b>camerata-app-core</b> (#117)<br/>domain types + PURE state transitions:<br/>uow lifecycle · escalation · run<br/>routine · schedule · checkpoint · project"]
        UICORE["<b>camerata-ui-core</b> (#116)<br/>UI logic + state:<br/>triage model · rules view-models ·<br/>GovDevState (poll/change-detect TEA model)"]
        CORE["<b>camerata-core</b><br/>orchestrator brain<br/>(roles, task DAG, coordination —<br/>zero model calls)"]
        LLM["<b>camerata-llm</b><br/>the <b>LlmPort</b> seam: providers,<br/>credentials, model registry,<br/>rate limiter, usage ledger"]
        SUPPORT["supporting pure crates:<br/>rules · checks · fleet · intake<br/>worktracker · persistence · liveness<br/>deploy · maintenance · linter-registry"]
    end

    LEAF["⑥ <b>camerata-api-types</b>: pure-serde wire-contract LEAF, ZERO camerata deps<br/>DTOs shared by every layer above: uow · project · lifecycle · llm-response ·<br/>credentials · model-registry · workitems · stories · run · governance"]

    subgraph EXEC["⑦ Governed execution: the 'doing', on a leash the core holds"]
        direction LR
        GATEWAY["<b>camerata-gateway</b><br/>layer-1 MCP gate (allow / deny tool calls)"]
        AGENT["<b>camerata-agent</b><br/>runs claude -p · parses stream-json"]
    end

    subgraph AUDIT["⑧ Governance audit trail: every decision, correlated by run id"]
        direction LR
        GOVLOG[("governance_events<br/>(camerata-persistence, SQLite)")]
        READPATH["read path: GET /api/runs/:id/events ·<br/>/api/governance/events · client + CLI + MCP verbs ·<br/>UI GovernanceEventsPanel"]
    end

    UI -.->|spawns as subprocess,<br/>health-polled, killed on exit| SERVER
    UI --> HTTP
    UI --> UICORE
    CLIBIN --> CLIENT
    MCPHOST --> MCP
    MCP --> CLIENT
    CHAT -.-> MCP
    VOICE -.-> CHAT
    CLIENT --> HTTP
    HTTP --> SERVER

    SERVER --> STATE
    SERVER --> APPCORE
    SERVER --> LLM
    SERVER --> CORE
    SERVER --> SUPPORT
    SERVER --> AGENT
    SERVER --> GOVLOG
    SERVER --> TRACE
    AGENT --> GATEWAY
    GATEWAY --> CORE
    GATEWAY --> TRACE

    APPCORE --> LEAF
    UICORE --> LEAF
    LLM --> LEAF
    CLIENT --> LEAF

    GOVLOG --> READPATH

    TRACE["tracing (stderr)<br/>server + gateway mains"]

    classDef planned stroke-dasharray:5 5,fill:#f5f5f5,color:#555;
    class CHAT,VOICE planned;
    classDef core fill:#e8f0fe,stroke:#4285f4;
    class APPCORE,UICORE,CORE,LLM,SUPPORT core;
    classDef leaf fill:#fff3cd,stroke:#e6a700;
    class LEAF leaf;
    classDef audit fill:#e6f4ea,stroke:#34a853;
    class GOVLOG,READPATH,TRACE audit;
```

Solid boxes exist today; dashed boxes are either the planned multi-adapter future or a
process-lifecycle edge (the UI spawning the server). Reading it bottom-up: the pure
`camerata-api-types` leaf (⑥) has zero dependencies of its own, so every stateless core (⑤) and the
typed client (②) can depend on it without pulling in a transport or a renderer; the governed-execution
layer (⑦) is what actually does work, on a leash the core holds; and the audit trail (⑧) makes every
gate decision and lifecycle event readable after the fact, correlated by run id.

### Four rules that hold the whole thing together

1. **The cores are the source of truth.** `camerata-core`, `camerata-app-core`, and
   `camerata-ui-core` own *how everything works*: the rules, the lifecycle state machine (`UowStage`),
   and the decisions (is this run cancellable, is this escalation blocked, is this tool call allowed).
   They are **stateless** — state goes in, the next state comes out.
2. **The cores never import a transport or a renderer.** `camerata-app-core` has no `axum`;
   `camerata-ui-core` has no `dioxus`. The compiler enforces this by crate boundary, which is why the
   logic is unit-testable with no HTTP server and no VirtualDom. This is `RUST-HEADLESS-CORE-1`.
3. **State lives on the adapter, not in the core.** The stores (`ProjectStore`, `UowStore`,
   `RunStore`, …) live in `camerata-server`. The adapter *owns* state and asks the stateless core how
   it should change, then persists the result. This is `RUST-PURE-STATE-TRANSITIONS-1`.
4. **The core governs execution; it is not the executor.** `camerata-agent` does the actual work
   (drives the LLM, executes tool calls); `camerata-gateway` is the layer-1 MCP gate that allows/denies
   each call against the core's rules. The core decides and governs; the agent acts, on a leash.

### Why this shape (and what it unlocks)

Adding an interface should mean **writing an adapter, not re-architecting**. Because the cores are
framework-agnostic and state lives on the adapter, a new surface is a thin shell that owns/holds state
and drives the **capability surface** (Camerata's governed verbs: create project, start run, answer
escalation, materialize a design):

- **Cockpit UI** — a visual adapter that renders `camerata-ui-core` state.
- **CLI** — a text adapter over the same capability surface.
- **Chat adapter** *(planned)* — an LLM agent whose tools *are* Camerata's capability surface.
- **Voice adapter** *(planned)* — the chat adapter + speech-to-text / text-to-speech.
- **Voice + cockpit together** *(planned)* — the voice agent and the UI driving **one shared state
  model**, which is exactly what the #116 UI state-lift makes possible.

Today the capability surface is HTTP endpoints on the server adapter. Exposing that same surface as
**MCP tools** turns "add a chat/voice interface" into "point an LLM agent at the existing governed
verbs" — no bespoke integration. That is the natural next architectural unit after #116/#117.

### The adapter ladder, the `LlmPort` seam, and the governance trail (2026-07-08)

The 2026-07-08 batch built the first real rung of "add an interface, not a re-architecture," plus
the audit trail that makes the gate's decisions readable after the fact. Full detail in
[`docs/decisions/2026-07-08_adapter-ladder-and-headless-core.md`](decisions/2026-07-08_adapter-ladder-and-headless-core.md).

- **The pure contract leaf.** `camerata-api-types` sits under everything: a serde-only crate
  (`serde`, `serde_json`, `chrono`, `thiserror`; zero `camerata-*` dependencies) holding the DTOs
  every adapter and core speaks (uow, project, lifecycle, LLM-response, credentials,
  model-registry, workitems, stories, run, governance). Any crate can depend on it without pulling
  in a transport, a renderer, or the domain logic, which is what let the layers above it be built
  and tested independently, without a cycle.
- **The adapter ladder.** Above the BFF's HTTP/WS contract, `camerata-client` is a typed async
  client over `/api/*` (base URL from `CAMERATA_BFF_URL`, default `http://127.0.0.1:8787`).
  `camerata-mcp` is the first MCP adapter rung: an `rmcp` stdio server exposing the same verbs
  (`list_stories`, `get_run`, `list_uows`, `assign_work_item`, `start_run`, `run_events`,
  `recent_events`) as MCP tools, each a thin delegation to `camerata-client`. `camerata-cli`
  (package `camerata`) is now an HTTP adapter over that same client, in addition to its existing
  in-process demo subcommands. An outside MCP host, or a script driving the CLI, now exercises the
  exact same capability surface the Dioxus cockpit does, without linking a single
  behavior-carrying Camerata crate.
- **`camerata-ui` is no longer privileged.** The cockpit used to embed
  `camerata_server::serve()` in-process on its own thread. It now SPAWNS `camerata-server` as a
  subprocess: runtime binary resolution, a health-poll wait for readiness, reuse of an
  already-healthy server already on the port, and a watchdog that kills the child process on exit.
  `camerata-ui` no longer depends on the `camerata-server` crate at all; it talks to the BFF over
  the same HTTP/WS contract every other adapter uses. (It currently does this over raw `reqwest`
  calls rather than through `camerata-client` (folding the cockpit onto the typed client is a
  tracked follow-up, not yet done.)
- **The `LlmPort` seam.** The trait that used to live in `camerata-server` as `Completer` was
  relocated to its own crate, `camerata-llm`, and renamed `LlmPort`: the hexagonal port every LLM
  provider implements (the `Llm` Anthropic transport, `OpenRouterCompleter`, the `build_completer`
  factory and fallback chain), alongside the credential store, model registry, rate limiter, and
  usage ledger. `camerata-llm` depends only on `camerata-api-types`, so it sits beside
  `camerata-app-core` on the same contract leaf, with neither depending on the other.
- **The governance audit trail.** Denials and lifecycle moments used to be visible only in the
  moment (the agent's own transcript). `camerata-persistence` now writes a `governance_events`
  SQLite table (`GovernanceLog`) recording, correlated by run id: `gate_deny` (with the
  human-readable denial reason, never a hash), `gate_allow`, `agent_step`, `run_started`,
  `run_finished`, `layer2_bounce`, `check_failed`, `escalation_raised` (carrying the agent's own
  justification), `escalation_answered`, `sign_off`, and `stall_cancel`. A `tracing` /
  `tracing-subscriber` stack now runs in both the server and gateway mains (stderr-only, so it
  never collides with the gateway's stdio MCP transport). The read path is wired all the way up the
  ladder: `GET /api/runs/:id/events` and `GET /api/governance/events` on the server, a
  `camerata-client` verb, `events` / `recent-events` CLI subcommands, `run_events` /
  `recent_events` MCP tools, and a `GovernanceEventsPanel` in the cockpit.

### Crate map

| Layer | Crate | Role |
|---|---|---|
| Contract (leaf) | `camerata-api-types` | Pure serde wire-contract leaf: DTOs shared across every layer (uow/project/lifecycle/llm-response/credentials/model-registry/workitems/stories/run/governance). Zero `camerata-*` dependencies. |
| Core | `camerata-core` | Orchestrator brain: roles, task DAG, coordination (zero model calls) |
| Core | `camerata-app-core` | **(#117)** Backend domain types + pure state transitions |
| Core | `camerata-ui-core` | **(#116)** Framework-agnostic UI logic + state, including the `GovDevState` TEA model (governed-dev poll/change-detection) |
| Core | `camerata-llm` | The `LlmPort` seam (formerly `Completer` in `camerata-server`): provider stack (Llm/OpenRouter, credential store, model registry, rate limiter, usage ledger); depends only on `camerata-api-types` |
| Core (support) | `camerata-rules` | Rule corpus loader, rule-subset selection, and the corpus-load build gates. Two independent classification axes: `EnforcementKind` (prose / structured / mechanical / architectural) and `RuleKind` (defect / decision / default_with_exceptions, added 2026-10-09; decision_with_floor added 2026-10-13). Also owns `inspectable` (scan target or emit-only), the authored severity bounds and the `Verification` provenance ladder. Fields: `docs/RULES_REFERENCE.md` |
| Core (support) | `camerata-checks` | Layer-2 post-task gate logic (CheckRunner), plus the deterministic architectural-checker registry (`arch_checker`), the AST extractor layer (`extract`), and the architecture boundary map (`architecture_config`), which is INFERRED from the repo when `.camerata/architecture.toml` is absent |
| Core (support) | `camerata-orchestrator-core` | The confidence-dial engine: a pure effect-signature decision-CLASS classifier that never relies on a model's self-report. Named `-core` so it does not collide with the repo and binary name `camerata-orchestrator` |
| Core (support) | `camerata-preview` | Local-first `dx serve` live-preview adapter: status parser, process manager, edit-verify fallback |
| Core (support) | `camerata-scaffold` | Rust-fullstack PWA scaffolder: the vetted Dioxus-fullstack skeleton (templates, including the `AGENTS.md` / `CONVENTIONS.md` a scaffolded project starts with) plus the `ScaffoldStrategy` fit-check seam |
| Core (support) | `camerata-fleet` | Reusable governed-fleet build logic (CLI + UI) |
| Core (support) | `camerata-intake` | PO-mode intake schema + LeadEngineer |
| Core (support) | `camerata-worktracker` | WorkItemProvider port + canonical shapes |
| Core (support) | `camerata-persistence` | SQLite state + JSON provenance, plus the `governance_events` audit trail (`GovernanceLog`) |
| Core (support) | `camerata-ai-detect` | Deterministic AI detection for stack detection: the AI evidence in one file (no camerata deps) |
| Core (support) | `camerata-liveness` | LivenessTracker + heartbeat/idle probe |
| Core (support) | `camerata-deploy` | Tier-2 BYO-infra publish (DeployTarget seam) |
| Core (support) | `camerata-maintenance` | Tier-2 standing post-publish ops agent |
| Core (support) | `camerata-linter-registry` | Citation validator (canonical linter rule-id lists) |
| Execution | `camerata-gateway` | Layer-1 real-time MCP governance gate (allow/deny) |
| Execution | `camerata-agent` | Agent runtime: drives `claude -p`, parses stream-json |
| Adapter | `camerata-server` | Axum HTTP/WS BFF; **owns the stores**; drives core transitions |
| Adapter | `camerata-client` | Typed async HTTP client over the BFF's `/api/*` routes; shared plumbing under the MCP and CLI adapters |
| Adapter | `camerata-mcp` | First MCP adapter rung: `rmcp` stdio server exposing Camerata's verbs as MCP tools, delegating to `camerata-client` |
| Adapter | `camerata-ui` | Dioxus cockpit; SPAWNS `camerata-server` as a subprocess (no longer embeds it in-process, no crate dependency on it) |
| Adapter | `camerata-cli` (`camerata`) | HTTP adapter over `camerata-client` (clap-based), plus the in-process demo subcommands, plus `inspect` (the headless Codebase Inspection product command) and `integrity-gate` (the pre-flight scan-integrity verdict) |
| Adapter | `camerata-check` (bin) | Layer-3 CI-parity: a standalone binary distributing the `camerata-checks` architectural-checker registry so a CLIENT's own CI can run the same checks with no Camerata server or cockpit. Depends on `camerata-checks` + `camerata-rules` only, NEVER on `camerata-server` |

Plus one maintainer-only workspace member outside `crates/`: `tools/corpus-verifier`, the only write
path to `Verification::Verified`, never a dependency of the shipped app. 26 crates under `crates/`
and 27 workspace members in total.

> Not every crate above appears in the dependency diagram higher up this page. The diagram shows the
> dependency DAG between the crates on the main request path; `camerata-orchestrator-core`,
> `camerata-check`, `camerata-preview` and `camerata-scaffold` sit off it and are listed here rather
> than drawn there.

---

## Glossary (read this first)

| Term | What it is | Familiar analogy |
|---|---|---|
| **LLM** | Claude itself, the raw model | a contractor you pay per message |
| **Agent** | an LLM given a job, tools, and boundaries, running in a loop | an LLM wrapped in a loop that can call functions |
| **`claude -p` / the CLI** | Claude Code run headlessly; the orchestrator spawns it | `child_process.spawn`; this *is* the agent runtime |
| **Agent SDK** | Anthropic's in-process agent library (TS/Python only, no Rust) | the library we deliberately do NOT use; replaced by `ApiAgentDriver` |
| **`ApiAgentDriver`** | Camerata's own in-process agent driver; owns the MCP tool-use loop for any API-reachable provider | the in-house equivalent of the Agent SDK, written in Rust |
| **Orchestrator** | the "staff engineer" brain; deterministic Rust, **zero model calls** | a CI server / job scheduler, for agents |
| **MCP** (Model Context Protocol) | open standard for giving a model tools via a separate "tool server" | a plugin protocol; the model uses only the plugins you expose |
| **MCP tool-gateway** | *our* Rust MCP server that checks every tool call against the rules before running it | authorization middleware for agent actions |
| **Governance gate** | the checkpoint every agent action passes through (deny-before-execute) | auth middleware, but for what agents do |
| **`PreToolUse` hook** | Claude Code's older "block a tool before it runs" script | replaced by the MCP gateway (stronger) |
| **BFF** (Backend-for-Frontend) | thin server shaping core data for the UI | in the old TS design it bridged Rust-UI ↔ TS-core; all-Rust, the cross-language **boundary** disappears (the BFF survives as `camerata-server`, which the UI now spawns as a subprocess rather than embedding in-process) |
| **Axum** | Rust web framework | Express, for Rust |
| **Dioxus** | Rust UI framework (desktop/web) | React, for Rust |
| **worktree** | multiple working dirs from one git repo, each on its own branch | lets each agent work isolated without collisions |
| **rule corpus** (camerata-ai) | the library of 100+ coding conventions | the law book |
| **rule-subset** | the few rules relevant to *this* task, selected from the corpus | load the 6 rules that matter, not all 100 |
| **provenance** | the audit trail: who did what, under which rules, with what result | git-blame for agent actions |
| **task DAG** | the plan as a dependency graph (task B waits on A) | a build graph / dependency tree |
| **two-layer gate** | layer 1 = block bad tool calls live; layer 2 = structural check after the task | a pre-commit hook + a CI check |

---

## The vertical stack (top = you, bottom = the model)

```
+--------------------------------------------------------------+
|  YOU - Product Owner / Principal Architect                   |
|  Answer clarifying questions, approve plans, judge QA.       |
+------------------------------+-------------------------------+
                               | steer from one screen
+------------------------------v-------------------------------+
|  1. COCKPIT UI  -  Dioxus desktop app (Rust)                 |
|     intake | investigation panels | clarify loop | live plan |
|     | agent status | QA review with provenance               |
|     Dashboard grids dogfood rust-chorale.                    |
+------------------------------+-------------------------------+
                               | localhost HTTP + WebSocket
                               | (NO cross-language boundary: the BFF is now embedded all-Rust)
+------------------------------v-------------------------------+
|  2. ORCHESTRATOR CORE  -  Rust, makes ZERO model calls       |
|     - Intake driver        (your request -> work)            |
|     - Investigation        (product + tech tradeoff panels)  |
|     - Rule selection       (pick the rule-subset per task)   |
|     - Planner -> Task DAG  (dependency graph of work)        |
|     - Worktree manager     (isolated git workdir per agent)  |
|     - Coordinator / merge  (sequence agents, merge results)  |
|     - Persistence + provenance  (SQLite + audit logs)        |
+------------------------------+-------------------------------+
                               | spawns + supervises
+------------------------------v-------------------------------+
|  3. GOVERNANCE GATEWAY  -  Rust MCP server   [VERIFIED]      |
|     Every agent tool call routes through here. It looks up   |
|     session -> role -> rule-subset and ALLOWS or DENIES      |
|     before anything executes. Deny-before-execute.          |
+------------------------------+-------------------------------+
                               | agent's ONLY tools are the gated ones
+------------------------------v-------------------------------+
|  4. AGENT LAYER  -  `claude -p` subprocesses, one per role   |
|     (Backend agent, Frontend agent, ...) each scoped by:     |
|     system prompt | allowed tools | path boundaries | rules  |
+------------------------------+-------------------------------+
                               | tool calls + responses
+------------------------------v-------------------------------+
|  5. THE LLM  -  Claude (provider/tier/model-agnostic seam)   |
+--------------------------------------------------------------+
```

The verification's structural win: layers 2 and 3 were TypeScript with a Rust BFF
bolted on to reach the UI. They are now Rust, and the cross-language BFF *boundary*
vanishes: the BFF survives as `camerata-server` (Axum), now a same-language component
rather than a cross-stack bridge. (As of the 2026-07-08 batch, the UI reaches it by
spawning it as a subprocess, not by embedding it in-process.)

---

## The sideways pieces (supporting systems)

```
   camerata-ai            rust-chorale           Work Tracker
   (rule corpus)          (table library)        (async bridge)
        |                      |                      |
        | feeds                | renders the          | a REMOTE Product
        | rule-selection       | dashboard grids      | Owner's tasks/replies
        v                      v                      v
   ORCHESTRATOR  --------->  COCKPIT UI  <-------  ORCHESTRATOR
                                                   (no shared cloud; the tracker
                                                    is the asynchronous handoff)

   Persistence: SQLite (state) + JSON provenance logs (audit)
   sits directly under the orchestrator.
```

- **camerata-ai** = the law book the rule-selection reads from.
- **rust-chorale** = the grid component the dashboards are built on.
- **Work tracker** = how a *remote* product owner participates with no shared
  server: the orchestrator reads/writes tasks there asynchronously (see
  `WORKTRACKER_INTEGRATION.md`).
- **Persistence/provenance** = the memory and audit trail under everything.

---

## The infrastructure as it runs (processes on the machine)

```
  Dioxus desktop process  --spawns + health-polls-->  camerata-server process
  (camerata-ui)              (watchdog kills on exit)  (camerata-server)
                                              |  +- Axum HTTP/WS server (the UI then talks to
                                              |  |   this over localhost, same as any adapter)
                                              |  +- embeds the Rust MCP governance gateway
                                              |  +- owns the SQLite db + provenance logs +
                                              |  |   the governance_events audit trail
                                              |  +- spawns, per task:
                                              |       claude -p (Backend role)   -+
                                              |       claude -p (Frontend role)  -+- all tool calls
                                              |       ... in isolated worktrees  -+   route back through
                                              |                                       the gateway
                                              +------------------------------------>  (deny-before-execute)
```

**Two Rust binaries, not one (as of the 2026-07-08 adapter-ladder batch).** `camerata-ui` (the
cockpit) no longer embeds the server in-process; it spawns `camerata-server` as a subprocess (with
health-poll readiness, reuse-if-already-healthy, and a watchdog that kills the child on exit) and
then talks to it exactly like any other adapter would. `camerata-server` remains the process that
*is* the server, the brain, and the gate, fanning out short-lived `claude -p` agents into isolated
git worktrees, with every action they take passing back through its governance gate.

---

## The language boundary

| Piece | Language | Why |
|---|---|---|
| Cockpit UI | Rust (Dioxus) | native, dogfoods chorale |
| Orchestrator core | Rust | deterministic, zero model calls |
| Governance gateway | Rust (rmcp/MCP) | **verified**; MCP has a first-party Rust SDK |
| Persistence | Rust (sqlx/serde) | language-agnostic, Rust-native |
| Agent runtime | `claude -p` subprocess (`ClaudeCliDriver`) OR in-process `ApiAgentDriver` | two drivers behind one `AgentDriver` trait; both are Rust; the CLI subprocess is used for the subscription path, the in-process driver for any API provider |
| `ts-morph` sidecar | TypeScript | *optional*, P2+; only for TS-AST checks the linter can't express; a subprocess, not core |

Everything load-bearing is Rust. The single optional TS piece is a sidecar for
governing TypeScript *target* code, not part of the engine.

---

## Two-layer governance (how the gate actually works)

- **Layer 1 (real-time):** the Rust MCP gateway. Denies a tool call before it
  executes, per the role's rule-subset. Proven in `RUST_CORE_VERIFICATION.md`.
- **Layer 2 (post-task):** a structural check after the agent finishes (lint /
  AST / rule audit). On a violation, the specific failed rule is bounced back to
  the agent for revision. This is the "examples are not enforcement; the gate is"
  principle.

Layer 1 stops the action; layer 2 catches what slips through structurally and
forces a fix. Both are written against a provider-neutral seam so a non-Claude
model can be swapped in without rewriting the gate logic.
