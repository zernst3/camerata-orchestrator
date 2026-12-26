# Decision records (ADRs)

Each file here captures one design decision in prose: the context, the decision,
and the rationale. This index also maps every major feature to where its design is
written down, so the trail is navigable, not just buried in commit messages.

## Decision records (newest first)

- **2026-12-26_bombe-in-3d.md**: the Bombe background is a 3D scene (`crates/ui/bombe-scene`, Rust and WebAssembly) that replaces the CSS drawing. Its built files are checked in and embedded, so the app still builds offline without a new tool; a test fails when they no longer match their source. Idle is one still picture without a frame loop, OFF is no machine at all, and a web view without 3D drawing keeps the plain background with one line in the log.

- **2026-10-28_consistency_rules_scope.md**: where the consistency rules stop, so a finding can always be defended from the code alone. A symbol imported from both its defining file and an index barrel is a violation (barrels are not exempt). Dead code is judged on whole files, not individual exports, and runs in the inspection and CI rather than at the write-time gate. A shared constant means one of four narrow shapes (rates need two significant digits), grouped within a package, and two named homes with no bare copy is not a finding. The three repeated-code rules (single-source logic, one concept one name, shared UI primitive) ship in the first release with narrowings that favour silence: no "clean" row, high severity only when the copies disagree on a decision token, a composed-variant guard and no overlap between the naming and shared-primitive rules. Cited as the source of those six rules.

- **2026-10-24_delete-and-refetch-client-source.md** — the client-trust blocker: after an inspection is delivered the client's code does not stay on the operator's machine. The inspection (persisted per project, with the delivered package's hash and manifest) is the durable artifact and the source is a cache, so findings, review, exports and package regeneration work with no code on disk. One red button per repo, confirmed by typing the repo's name, behind a thirteen-check ordered guard (including an exact `github.com` remote-match and a second tick for uncommitted or unpushed work), removes the worktrees, checkout, scan caches, CLI cache and ledger, and exactly the recorded Claude Code session files (every model call is tagged `--session-id`), then writes the deletion record. Finding excerpts are kept on purpose. A deleted repo does not pause the project; source-needing controls say why they are off and the server answers 409 `source_deleted`. Re-fetch clones full history (latest or the inspected commit); "Rescan changes" retests only the delta through a synthetic prior. Tests inject every storage location and a backstop refuses a test binary under the real home, data, cache or `~/.claude`. Fixes ruff's cache in the checkout, semgrep metrics, and a `git pull` on a GET.

- **2026-07-04_deep-discovery-scan-and-reonboarding.md** — a third, opt-in ONBOARDING tier: an open-ended bug + gap DISCOVERY scan (distinct from the mechanical scan and the rule-conformance audit), reasoning over whole subsystems + the repo's stated intent to find latent correctness bugs and functionality gaps. Uses bounded, read-only, subsystem-partitioned reasoning agents (NO recursive spawning), suggests the strongest model, opt-in with a cost estimate, routes findings into the existing triage-to-issues pipeline. Plus RE-ONBOARDING (a point-in-time re-scan of an existing project). Camerata's own "L3 discovers, L2 enforces" thesis turned outward. Motivated by the 2026-07-04 Fable audit (private working notes). Naming + 3 scope decisions open.
- **2026-07-02_design-canvas-lifecycle.md** — Design Canvas designs become first-class, lifecycled Units of Work: an explicit `is_design_root: bool` marker (not the shared `draft-<token>` prefix) plus a `design_status` (draft/published/archived) distinct from the dev-run lifecycle; per-project list (`GET /api/projects/:id/designs`), status (`POST /api/designs/:id/status`), and whole-tree delete (`DELETE /api/designs/:id`) endpoints with auto-save and status-badge UI. The planner drafts against the project's configured `HierarchySchema`, and an empty schema resolves to the default ladder via one owner (`resolve_effective`/`effective_hierarchy_schema`) shared by author, materialize, hierarchy GET, and import seeding. Fixes: preserve the AI-drafted child `body` end to end, ground mockup generation on node + parent context with an empty prompt, and repair four client/server contract mismatches. Framed as one adapter over the headless core (adapter ladder staged; GitHub-only publish; artifacts partly staged).
- **2026-07-02_workspace-link-and-sync-panel.md** — Workspace-page additions on the readiness gate: "Link to this folder…" points a repo at an existing local clone via a folder picker, validating the clone's `origin` matches the project identity before recording a machine-local per-repo override (never exported, never clones). Status + readiness now resolve through the override first, counting a folder as cloned only when it is a git checkout whose origin matches `owner/repo`, compared case-insensitively (closing the stuck-paused casing bug); clones outside `<owner>/<repo>` are recognized. Adds a per-repo `<select>` that scopes the page to one repo, branch/commit search (`branch_matches`/`commit_matches`), and matched Pull/Push/Ship button geometry.
- **2026-07-02_rule-repo-scoping.md** — a rule's corpus-authored `scope` dictates its bucket (`bucket_of`): `cross-repo`/`process` are PROJECT-LEVEL (apply project-wide, never emitted into repo files, gates read them from the project store); anything else is REPO-LOCAL (emitted into each chosen repo, scoped by the selection's `repos`). Picking an option ADOPTS a project-level rule but never a repo-local one. Both persist paths unified through one pure `apply_chosen_option` transform (fixing the Applied-table reflection bug), with integration tests. Repo-local rules get a checkbox-per-repo picker IN the rule detail modal (`apply_repo_scope`); project-level rules show "Applies project-wide". The single-repo sentinel (`\u{0}__single_repo__`) is contained at the UI save boundary and the server so it never reaches persisted `repos` or `git clone`. Refines the 2026-06-24 rule selection persistence ADR.
- **2026-07-02_claude-backend-setting.md** — SUPERSEDED (2026-09-22, see `docs/design/2026-09-22_per-project-backend.md`). The CLI/API Claude backend toggle is now a persisted in-app setting (`llm_backend`). A hydration bridge writes it into `CAMERATA_LLM_BACKEND` at startup and on save (precedence: stored setting > env > default `cli`). `anthropic_api_key` joins `ALL_CREDENTIALS` as a keychain-backed credential, hydrated into `ANTHROPIC_API_KEY`. The UI "Claude backend" toggle reveals the Anthropic key row only when API is selected. This toggle is specifically about Claude's two access paths (subscription CLI vs Anthropic API); provider-agnostic model selection is the separate 2026-06-27 runtime. Refines the 2026-06-27 provider-agnostic agent runtime ADR. The keychain-backed-key mechanics still stand; the single global toggle + env precedence do not — backend is per-project now, with one separate global setting for chat only.
- **2026-07-02_bombe-loading-invariant.md** — Invariant: every async spawn that calls an AI endpoint or starts a long-running operation (run, scan, audit, chat turn, prompt authoring, deep-report export) MUST hold a `crate::loading::LoadingGuard` for its duration. The guard is RAII: it increments a global ref-counted `Signal<usize>` on construction and decrements on `Drop`; the Bombe animation runs while the count is positive. A 14-site sweep brought the invariant into full compliance; the 14th missing site (routine-escalation Ask chat) is a direct example of the failure mode the L3 completeness dimension (2026-07-02 ADR) now catches automatically.
- **2026-06-19_investigation_and_decision_phases.md** — investigation phase produces a
  stored, reviewable `InvestigationArtifact` before any code; user decisions are
  captured as structured `DecisionRecord`s with approval state and full revision
  provenance; the `decisions_approved_for_development` gate blocks development until
  all decisions are `Approved`. Phase state machine: `Intake → Investigating →
  DecisionsApproved → Development`. New types in `crates/worktracker/src/investigation.rs`
  (additive). Persistence extension (new `ArtifactKind` variants) and server wiring are
  ROUTE-A/B/C (cross-crate API changes, routed to human).
- **2026-06-16_two_domain_audit_and_two_phase_flow.md** — after a cold answer-key run:
  TWO DOMAINS mapped to AUTHORITY — enforced (deterministic, gateable, auto-fix-eligible)
  vs advisory (AI investigative, review-only, never auto-blocks/auto-fixes). TWO-PHASE
  brownfield flow — detect+propose (Phase 1), pick rules, then audit AGAINST the selected
  rules (Phase 2, AI parameterized). Precision fixes proven on the testbed: whole-file +
  broadened deterministic regexes (the 3 Tier-1 plants now caught), line-numbered AI
  digest, adversarial-verify refute pass. Explicitly lists the staged parts (per-row
  selection→audit, advisory-AI-in-dev, live scan feedback, the discover→codify loop).
- **2026-06-16_enforcement_tiers_gate_vs_ci.md** — two enforcement tiers, mapped by what
  the check needs: the write-time deny-before-execute GATE is the SECURITY tier (decidable
  from one write's path/content, near-zero false positives — secrets, path/secret-file
  guards, SQL-concat, secret-URLs), and CI/integration is the CONSISTENCY/ARCHITECTURE
  tier (mechanical corpus rules whose conformance needs build context — lint, query-plan,
  migration audit, AST). None of the 16 mechanical corpus rules fit the gate (their own
  conformance says "in CI"). New gate rule SEC-NO-SECRET-FILES-1; arm emits
  `.camerata/ci-checks.json` + a governance workflow for mechanical rules.
- **2026-06-16_rule_corpus_is_the_moat.md** — "detect frameworks → suggest rules" is only
  as good as the rule library; generic/wrong rules = a noisy audit = negative value, so
  the per-language/framework corpus is the moat and is eval'd as a SEPARATE axis from the
  scan/fix engine (precision/recall per rule + stack, proposal relevance, directive
  quality). Deterministic corpus optimizes precision; the AI audit de-risks coverage but
  needs the same precision scrutiny (adversarial-refute pass). Harness staged.
- **2026-06-16_fix_through_gate_loop.md** — fixing audited items is a governed dev task
  (not a special path): generate → gate (Layer 1 deny-before-execute) → checks (Layer 2
  fmt/clippy/test, bounce-on-fail) → reviewable diff/PR → verify. `fix.rs::verify` compares
  before/after findings by violation identity and returns resolved/remaining/introduced;
  `clean()` (introduced nothing) is non-negotiable, `complete()` also resolved the target.
  Pipeline wired via start_governed_run; live exec opt-in; auto-verify-at-completion next.
- **2026-06-16_baseline_ratchet_and_suppressions.md** — the make-or-break brownfield
  decision: REPORT every existing violation but ENFORCE on the delta (new/changed code),
  like eslint/ruff/sonar baselines — otherwise onboarding freezes a legacy team and
  nobody adopts. Two homes: inline `// camerata:allow RULE -- reason [, TICKET]` for
  surgical per-line waivers (shows in the PR diff, git-blame who/when, travels through
  refactors) and a central `.camerata/baseline.json` for bulk/legacy/policy. Three
  invariants: reason required + gated (reason-less waiver is itself a violation), indexed
  centrally (one queryable registry), stale ones surfaced (dead directives flagged).
  Content-fingerprinted so touching debt un-baselines it (the ratchet). Waivers carry the
  debt ticket (ignore + create-story = one act). `suppression.rs` built + fully tested;
  wired into the scan; arm-writes-baseline + registry UI next.
- **2026-06-16_ai_native_and_agent_agnostic.md** — Camerata is AI-native: the audit,
  story investigation/decomposition, clarifications, and code-gen are all model work;
  the ONLY deterministic thing is the deny-before-execute enforcement gate (the backstop
  a hallucinating AI can't talk past). Brownfield is two tiers — deterministic mechanical
  (secrets/SQL/path-escape) + an AI architectural audit for the genuine, non-lint
  violations (missing auth, layering breaches, N+1, ...). One vendor-agnostic provider
  seam (`llm.rs`): vendor axis (`CAMERATA_LLM_VENDOR`, anthropic wired; openai/google
  reserved) × transport axis (`CAMERATA_LLM_BACKEND`, cli for local human / api for
  production). Adding a vendor is a new match arm + MODELS entries, not a rewrite. Model
  selectable per call. BUILT (Anthropic CLI + API; AI wired into scan, draft-prompt,
  decomposition, clarify-suggest, research chat); live code-gen default is next.
- **2026-06-16_local_checkout_subsystem.md** — repo CONTENTS live on disk in a local
  working copy (only project pointers persist server-side); the lifecycle is clone/pull
  → fleet edits on a working branch → developer runs/tests LOCALLY → explicit ship
  (push + open PR), nothing auto-merges. Checkouts live under a single VISIBLE workspace
  folder the architect picks (native `rfd` dialog), at `<root>/<owner>/<repo>`, so the
  dev can open and run them normally; the choice persists in `settings.json`. Git is
  shelled out (`tokio::process`), the token injected only into transient clone/fetch/push
  commands and scrubbed from the persisted `origin`. Governance metadata stays
  API-direct-to-PR; this path is exclusively for code work. Server `settings.rs` +
  `workspace.rs` + 5 endpoints; UI **Workspace** cockpit tab. BUILT (46 server tests incl.
  a local git round-trip).
- **2026-06-16_project_container_and_rules_management.md** — the PROJECT is the
  foundational data container (the Azure-resource-group of Camerata): repos + the
  full ruleset (per-repo base selections, cross-repo rules, process rules, custom
  rules) + settings, switchable. Answers "where do non-repo rules persist": the
  cross-repo (API contract) + process (commit-format) rules span repos / are
  account-level, so they CAN'T live in a repo `.camerata/` file — they live at the
  PROJECT level (the project store; the integration + VCS-action gates read them
  there), while repo-local rules are also emitted into each repo. The ruleset is one
  source of truth; an edit is an UPSERT that never clobbers custom rules and produces
  one emit upserting repo files + project config. Adopt camerata-ai's rule features
  (export/import JSON, custom rules, drift) in TWO surfaces: brownfield + a project
  Rules-management screen. Foundation built (Project container + store + ruleset
  export/import + project selector + Rules view); full editor/re-emit phased.
- **2026-06-15_routine_authoring_intent_not_prompt.md** — the routine form was
  treating the user's text as the literal agent prompt; backwards. The user writes
  INTENT (what they want); the lead-engineer AI authors the OPERATIONAL prompt
  (model tiering, directives, governance framing, scope) and the user reviews/edits
  before save. Same intake→clarify / propose→approve shape as the rest of the
  product. Routine gains `intent` + `prompt`; `POST /api/routines/draft-prompt`
  drafts it (deterministic scaffold now, `authored_by: scaffold|claude`; real AI
  authoring activates with Claude). The raw intent is never run as-is.
- **2026-06-15_credential_delegated_scope_and_build_targets.md** — Camerata never
  self-scopes: the connected token/account IS the scope (no `CAMERATA_GITHUB_REPO`
  process pin; mirror the GitHub-MCP model of repo-as-per-call, not repo-as-process).
  And a story has two INDEPENDENT axes: a SOURCE (where tracked — Issues / Projects v2 /
  ADO / Jira, which sit above the repo) and a set of BUILD TARGETS (the repos where code
  lands — zero/one/many). `PrLink` already encodes multi-repo at the output; the gap is
  one field, `CanonicalStory.targets`. Governance sits underneath both axes, unchanged.
  Phased: A repo-per-request (GitHub Issues, multi-repo) → B source/target split in the
  model → C GitHub Projects v2 source → D second board provider. Design only; Phase A
  changes the provider surface (ROUTE-1).
- **2026-06-15_process_rules_and_vcs_action_gate.md** — a FOURTH enforcement point.
  Layers 1/2 and the integration tier all enforce on CODE artifacts (content/diff/tree);
  none sees commit messages or PR titles. A real process rule (`AB#{ticketId}` required
  in the PR title + commit prefix, per Zach's ADO workflow) is metadata, not code, so no
  existing gate can enforce it. Add a `vcs-action` gate at Camerata's commit/PR
  chokepoint — complete by construction because the agent has no `git` (Bash denied), so
  Camerata is the sole committer. New `PROCESS-*` family; per-account custom; gated
  firmly (error, never warn). Formalizes the two-axis rule taxonomy: scope
  (corpus-global / repo-local / cross-repo / process) × enforcement-point (content /
  integration / vcs-action). Design only; not built.
- **2026-06-15_routine_dashboard.md** — a management surface (table) over scheduled,
  governed agent routines: name, schedule/fire time, prompt, permission scope,
  enabled, status + run history, with create/edit/enable/run-now. A routine is a
  scheduled governed run (same engine + gate + provenance), so the dashboard is a
  scheduler + a view, not a new orchestrator. Presupposes the run model (Phase 3).
  Design only; not built.
- **2026-06-15_story_decomposition_by_practice.md** — ingest a parent work item and
  propose the component child stories per the org's CONFIGURABLE practice (Feature ->
  UI/API stories, Story -> tasks, whatever the org runs), grounded in repo context +
  story templates, human-reviewed before it commits. Children link to the parent on
  the spine and each is independently governable; they sync back as child work items.
  An upstream enrichment step before execution; pairs with the clarify-bridge. Design
  only; needs a parent/child spine relation + a decomposition engine.
- **2026-06-15_cross_agent_integration_gate.md** — a THIRD enforcement tier. Layers 1
  and 2 are per-agent, so any invariant spanning agents can drift while each agent's
  gates pass green. The cross-agent integration gate runs once on the assembled tree,
  before the branch is pushed (a pre-PR gate). API contracts are just the obvious
  example; the category is any rule only checkable on >1 agent's output: contract
  conformance, wiring completeness (events/config/DI/migrations, no dangling ends),
  convention coherence (casing/naming/dates/money), and cross-cutting policy (e.g.
  every UI-gated action maps to a guarded endpoint, audit on every write path).
  Principle: prefer compiled contracts (a shared Rust type IS the gate; JS needs an
  explicit derived-contract check). Declared at handoff, enforced at integration. New
  `INTEGRATION-*` rule family. Design only; not built.
- **2026-06-15_brownfield_onboarding_flow.md** — onboarding an EXISTING repo, reframed
  as the instant-value weapon: an existing codebase is pre-loaded with the violations
  the gate catches, so the flow is scan -> propose a starter ruleset -> approve ->
  AUDIT (here are the 12 arch violations + 3 hardcoded secrets already in your code,
  value in 5 min) -> ARM (one governance PR: CONVENTIONS.md/AGENTS.md + an enforced CI
  workflow + the gate's rule-subset config). Audit first (the hook), arm second (the
  close). Never make the user hand-author rules before they see value. Same commitment
  as the greenfield genesis harness, pointed at brownfield. The secret/SQL audit is
  real-now; the architecture audit needs the AST rules. Design only; not built.
- **2026-06-15_cockpit_story_view_ux.md** — how the cockpit's story-view behaves over
  a real (messy) tracker: a governed working SET the Architect adopts into, never a
  mirror of the board (no whole-board polling); provider-neutral across ADO / Jira /
  GitHub on two axes (board + code host), GitHub-first PoC (it serves both axes);
  intake by explicit id then a scoped saved-query picker ("current sprint + assigned
  to me") then opt-in tag/column; spine grouped by Camerata `FeatureStatus` with the
  NEEDS YOU queue as the working surface; the clarify-bridge posts an agent question
  as a tracker comment (review-then-post). Key call: the **respondent is a
  Camerata-side per-story concept, seeded from tracker hints but not dependent on a
  "PO" field**, with a never-block fallback ladder, because real teams often have no
  PO and reassign constantly.
- **2026-06-14_worktracker_port_architecture.md** — the architect surface: one
  `WorkItemProvider` port (core imports no provider); our Story spine is canonical, the tracker is a
  mirror configurable per field (provenance/gate/PR/sign-off always ours); two
  independent loop-avoidance guards (per-field direction + echo suppression); map to
  stable status categories never user names; native-first build order then board /
  code-host axes. Native + Jira + ADO + GitHub adapters built; live execution pending.
- **2026-06-14_refinement_session_primitive.md** — the refinement session as ONE
  back-and-forth primitive reused across three contexts (pre-build, mid-build
  escalation, post-build bugs); user/bug stories as the source of truth; the
  lifecycle as refinement alternating with execution; the `RefinementReviewer` seam.
- **2026-06-14_design_corpus_vector_db.md** — the opt-in shared-design corpus carries
  bug-fix knowledge (not just shapes); a vector DB is the search backend behind the
  `DesignCorpus` seam; opt-out is real deletion keyed by a contribution id; the two
  complementary stores (versioned source of truth vs derived search index).
- **2026-06-14_maintenance_ops_agent_and_dependencies.md** — the lead engineer owns
  external-library choices (chorale default; JS allowed for target apps); a standing
  async maintenance/ops agent owns the whole post-publish ops function (upgrades,
  security patches, key rotation, certs, backups), changing a live app only through
  the governed loop with calm security-update recommendations.
- **2026-06-14_persistence_sqlite_event_sourced_versioning.md** — SQLite now,
  Postgres behind the trait seam later; an application-level event-sourced
  revision log (not DB-native temporal tables) gives persistence + real-time updates
  + full version history with actor/operation provenance.

## Where each feature's design is written down

| Feature | Where the rationale lives |
|---|---|
| Investigation phase artifacts + decision records + development gate | ADR `investigation_and_decision_phases`; types in `crates/worktracker/src/investigation.rs` |
| Refinement session model + lifecycle | ADR `refinement_session_primitive`; flow in `CONSUMER_UX.md` |
| Open-ended intake / onboarding document | `CONSUMER_UX.md` (Intake section) |
| Style kit (palettes, button/font, image upload) | `CONSUMER_UX.md` (Intake "What should it look like?"); built in `crates/intake/src/appearance.rs` |
| Lead engineer behavior (checklist, confidence, suggestions, honesty) | `CONSUMER_UX.md` (lead engineer's behavior) |
| Versioned persistence | ADR `persistence_sqlite_event_sourced_versioning` |
| Shared design corpus + opt-in/opt-out + bug-fix sharing + vector DB | ADR `design_corpus_vector_db`; `CONSUMER_UX.md` (the shared-design opt-in) |
| Maintenance / ops agent + dependency ownership | ADR `maintenance_ops_agent_and_dependencies`; `CONSUMER_UX.md` (Maintenance section) |
| Why deterministic governance, and the design rationale | `RATIONALE.md` |
| Two interaction surfaces on one engine, BYO-infra | `VISION.md` |
| Cockpit story-view UX + tracker working set + respondent model | ADR `cockpit_story_view_ux`; `WORKTRACKER_INTEGRATION.md` |
| Brownfield onboarding (install governance into an existing repo) | ADR `brownfield_onboarding_flow`; `VISION.md` (onboarding axis) |
| The commanded-violation demo + intent-blind enforcement | `DEMO_COMMANDED_VIOLATION.md`; `RATIONALE.md` |
| The governance gate + enforcement | `RATIONALE.md`; `ENFORCEMENT.md`; `RUST_CORE_VERIFICATION.md` |
| Cross-agent / integration gate (third tier, contract enforcement) | ADR `cross_agent_integration_gate`; `ENFORCEMENT.md` |
| Story decomposition (parent -> component stories by practice) | ADR `story_decomposition_by_practice` |
| Routine dashboard (manage scheduled governed routines) | ADR `routine_dashboard` |
| Project container (repos + ruleset + settings, switchable; non-repo rule persistence) | ADR `project_container_and_rules_management` |
| Local checkout / run-before-push (workspace folder, clone, branch, ship) | ADR `local_checkout_subsystem` |
| Credential-delegated scope + multi-repo + story source/target split | ADR `credential_delegated_scope_and_build_targets`; `WORKTRACKER_INTEGRATION.md` |
| Process rules + the VCS-action gate (`AB#{id}`); the rule taxonomy | ADR `process_rules_and_vcs_action_gate`; `ENFORCEMENT.md` |
| The stack top-to-bottom | `ARCHITECTURE.md` |

## Convention

When a non-trivial design decision is made, write it down HERE as a dated record at
the moment it is made, with the context and rationale, not just in a commit message.
Update this index. Keep the user-facing flow in `CONSUMER_UX.md` and the design
rationale in `RATIONALE.md`; this folder is for the "why we chose X over Y" records.
