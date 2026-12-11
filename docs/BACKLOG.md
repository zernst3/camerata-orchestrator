# Backlog (cross-cutting, forward-looking)

Deferred work and known gaps not yet scheduled. Newest intent at the top. UI-only
follow-ups live in `UI_BACKLOG.md`; this file is for engine + cross-cutting items.

## Dependency rows: dispositions saved before 2026-10-28 reappear as unresolved (2026-10-28, KNOWN)

A dependency finding's identity now includes its advisory id (`finding_key` in
`crates/server/src/report_export.rs` and `crates/ui-core/src/triage/labels.rs`), so two advisories on one
package version no longer share a disposition. A disposition saved against a dependency row before
this change used the old key and no longer matches: those rows come back as unresolved and need
triaging again. Other rows are unaffected. No migration is written, because the failure is safe (a
row is shown, never hidden). Mention it in the release note for the version that carries the change.

## Decisions: the investigation's merge can overwrite a ruling made in the same instant (2026-10-28, OPEN)

When an investigation pass ends, `record_proposed_decisions` (`crates/server/src/investigation_run.rs`)
reads the story's decisions, merges the agent's proposals in and writes the whole list back, with no
lock across the three steps. A decision the architect approves or rejects in the console between the
read and the write is overwritten by the older list. The window is short (the end of a pass) and the
server's gate still blocks on any Pending decision, so the worst case is a ruling that has to be made
again. Fix: a compare-and-swap on the list (write only if it is unchanged since the read, else merge
again), in `UowStore` beside `set_decisions`.
## Data handling: no automatic retention limit on client code, caches or findings (2026-10-28, OPEN)

`DATA_HANDLING.md` states that nothing deletes client code, caches or findings after a period of
time, so a cloned checkout, the scan cache and the saved inspections stay until the operator runs
**Delete source code from this machine** (or removes the folders by hand for `camerata inspect`).
A contract that promises deletion after 30 days has nothing in the code behind it. Fix: an
operator-set retention period that runs the same deletion (`client_source::delete`) for a
repository whose last scan is older than the period, with its own record in the deletion log.
Until it exists, no document or proposal may promise a retention period.

## Coverage: a reply still cut off after its one retry parses as zero findings (2026-10-28, OPEN)

A scan reply cut off at the output limit gets one retry at a higher cap (`retry_unusable_scan_reply`
in `crates/server/src/ai_audit.rs`). If that retry is also cut off, the reply is parsed as it came:
a cut-off reply that still holds a complete JSON object yields its findings, and one that does not
parses to nothing, with no failed pass recorded. Only a complete reply that is not JSON is a failed
pass (the malformed-reply retry). The same holds for the deep security tier, which does not retry.
Fix: treat a reply that is still truncated and holds no readable JSON as a failed pass naming its
files, like the malformed case. Not done here because a truncated reply with partial valid JSON
needs a decision on whether the findings it did return are kept.

## Coverage: non-UTF-8 and metadata-failed files are skipped silently (2026-10-28, OPEN)

The Coverage section lists files skipped for size and files past the file cap. Two other ways a
file is not read are not listed: a file whose bytes are not valid UTF-8, and a file whose
metadata cannot be read (`onboard/files.rs`). Both are dropped without a path, so a scan that
could not read a file reports no gap. Fix: add two reasons to `scan_ledger::SkipReason`
(`NotUtf8`, `Unreadable`) and push them through the same bounded list as the other two.

## Ownership: no producer for `Generated` / `Vendored` (2026-10-28, NOT BUILT, reason recorded)

`Ownership::Generated` and `Ownership::Vendored` exist (`camerata_api_types::audit::Ownership`, with
their client actions in `crates/server/src/ownership.rs`), but nothing assigns them
(`PlatformManaged` is dormant by design). Checked against the existing file-filter knowledge; a
producer is not small and certain, so none was added:

1. The scan never audits those files. `onboard/files.rs` prunes vendor directories (`vendor`,
   `node_modules`, and the rest of its denylist) and generated code (`GENERATED_NOISE_SUFFIXES`,
   `GENERATED_NOISE_DIRS`), admitting generated code only as reference text, and
   `scan_tools::is_in_repo_scope` drops external-tool rows on generated files and `dist/`. A
   producer keyed on those same markers would match only rows the pipeline already removes: dead
   code with no real scan to test it against.
2. The one row that survives is an external tool's finding under a vendor directory, which
   `is_in_repo_scope` keeps. Classifying it needs a path input to `ownership_of`, which today
   derives only from `rule_id` and `captures`; that signature change touches both exporters
   (`report_export`, `xlsx_export`).
3. A wrong `Vendored` or `Generated` call moves a client-owned finding out of the action tiers and
   the remediation budget: a silent under-report. A path heuristic alone (a directory named
   `vendor`, a `generated` segment) cannot tell first-party code that sits there from real
   vendored or generated output.

Revisit when a real scan reports a finding inside such a path: the producer should then read a
detector-set capture (as `platform_schema` does), not guess from the path.

## C5-6: the generic "the affected table" fix filler (2026-10-28, ACCEPTED 2026-11-25, product polish)

When a detector captured no concrete object name for a rule's `<table>`-style remediation token,
`generic_placeholder_filler` renders "the affected table". That is filled text, never a raw or
dangling placeholder, so it is not a correctness bug, but it reads as boilerplate next to an
otherwise specific Fix line. The owner accepted the generic wording as is (2026-11-25, #345
option 3), and #345 tracks the later polish (omit the sentence when the token has no capture, or
have every AUDIT_RULES floor checker populate its own `captures`).
`fix_fields_can_fall_back_to_the_generic_affected_noun_phrase`
(`crates/server/src/report_export/export_invariants_gate.rs`) is no longer ignored: it runs in
the normal suite and pins the accepted behavior, generic wording with no capture and the
captured value when there is one.

## `camerata-check` reads the corpus from disk for its severity bounds (2026-10-28, OPEN)

The CI gate now applies the corpus's severity bounds (`camerata_rules::severity_bounds`, the same
implementation the scan and the exports use), reading the corpus at run time from
`camerata_rules::corpus_path()`. A binary built from a checkout finds the bundled corpus. A binary
vendored into a CI image without `crates/rules/principles` (and without `CAMERATA_CORPUS_PATH`)
falls back to the bounds that need no authored rule, reports `corpus_bounds_applied: false`, and can
fail a build on a finding the corpus caps at `low` (ARCH-DEAD-CODE-1 stays at the checker's
`medium`). Fix when a release-binary pipeline exists: embed the bounds (rule id, `min_severity`,
`max_severity`, `deviation_ceiling`) at build time. Not built now: a build script that generates a
table from the corpus is a new build-time pattern and needs an owner's call. Documented for users in
`USER_GUIDE.md` section 14 and `crates/camerata-check/README.md`.
## `camerata count` after an inspection differs from the manifest (2026-10-28)

The manifest's counted lines and excluded-noise figures are read at scan time. Running
`camerata count` on the same client repo afterwards can give different numbers, because the
inspection itself leaves build output in the client repo (for example a `target/` folder from the
clippy tier), and that output is then counted or filtered. Not a wrong
number in the report: the report states what the scan saw. The gap matters when a client or a
reviewer re-checks the figures by hand. Options: run the inspection against a clean throwaway clone
so nothing is left in the client's checkout, or have `camerata count` exclude the known tool output
folders. Related to the client-code isolation item in the repo hardening order (Phase 2, item 8).

## Live model-list fetch from Anthropic /v1/models (hybrid) (2026-06-22)

The UI's model picker is fed by the hardcoded `MODELS` const in `llm.rs` (id + label + per-Mtok
pricing) via `GET /api/models`. Nice-to-have: when an `ANTHROPIC_API_KEY` is present, fetch the live
model list from Anthropic's `GET /v1/models` so new models appear automatically; fall back to the
const otherwise. **Two hard caveats** (why this is a nice-to-have, not a need): (1) `/v1/models` is
authenticated — useless on the CLI/subscription path with no key; (2) the Models API does NOT return
pricing, so `price_in`/`price_out` (needed for the cost estimate) must STAY a local `id → {price_in,
price_out}` map regardless — auto-pull refreshes the LIST only, never pricing. Models change only a
few times a year, so editing the const on a new release is low-cost. Build = live fetch (key-gated) +
local pricing map + const fallback. Deferred — Zach is on subscription (no key) this week.

## Gemini provider (paid API key only — consumer subscription path dead) (2026-06-22, BLOCKED)

Zach wanted to use his **Gemini Pro subscription** in Camerata the way he uses Claude. **Not
possible:** Google deprecated consumer access to `gemini-cli` on **2026-06-18** (free / AI Pro /
Ultra / individual Code Assist), pushing consumers to the closed-source **Antigravity CLI**.
Same-as-Claude use now requires a **paid `GEMINI_API_KEY`** (paid Gemini project or Vertex;
restriction-scoped keys as of 2026-06-19) — extra cost, not the subscription. Deferred per Zach
("only if I can use my Pro plan now at no extra cost"). Antigravity CLI not researched (closed-
source, no documented headless/JSON/MCP parity).

Groundwork preserved so a paid-key wire-up is fast: provider seam (`Vendor`/`MODELS` in llm.rs);
gate proven reproducible on gemini-cli (`tools.core: []` + MCP-only `includeTools` +
`security.disableYoloMode`/`disableAlwaysAllow`, exclude `run_shell_command`, pin version + leak
test); token meter is provider-agnostic so Gemini usage lights up automatically. Stage A:
`gemini --output-format json` → `{response, stats}` (no cost field → derive from tokens). Full
design + spike findings: `docs/decisions/2026-06-22_gemini_provider_cli.md`. **Revisit IF** Zach
gets a paid Gemini/Vertex key OR Antigravity proves integrable.

## Cost estimate: model the calibration pass + bias HIGH (2026-06-17, PARKED)

**Park until before a customer sees it** — immaterial at single-dollar scans, but the bias
direction is wrong (it reads LOW, and a surprise-bigger-bill is the trust-killer). Two logged
actuals, both UNDER-estimated:
- budget-mini (dense fixture): est ~$0.25 → actual $0.56 (~2.24× under)
- rust-chorale (real, sparser): est ~$1.79 → actual $3.13 (~1.75× under)

The gap narrowed on the larger/less-dense repo, so the agent's density theory holds — BUT a
~1.75× under-read remains even on a real repo, which means a STRUCTURAL under-count on top of
density. Diagnosed cause: the **calibration pass** isn't modeled as its own line — its input is
all findings + context and its output re-emits them, at the calibration model's rate. On a $600
Rivet scan a 1.75× under-read is a ~$450 surprise.

Fix when picked up: estimate the calibration pass explicitly (input ≈ findings + context,
output ≈ findings re-emitted, priced at the calibration model) and add a conservative bias so
the estimate lands ABOVE actual. Keep logging actuals (the actual-vs-estimated readout is the
training data); fit the findings-density prior + calibration line once there are ~5–10 points
across small/large × sparse/dense × model-combo. Cheap, later, not now.

## Re-onboard guard + "add repo to project" + project-config sharing (2026-06-17)

**Gated to the disposition-testing phase** (apply / ignore / accept-as-tech-debt is the next
thing Zach tests). Do NOT build ahead of that phase.

**Re-onboard guard.** Once a repo is onboarded, that fact should be detectable so a second
onboarding warns "this repo is already onboarded" (non-blocking — they can proceed, they just
shouldn't duplicate work unknowingly). The onboarded fact must be read from the REPO at origin,
not from project state: onboarding is "armed" as committed artifacts (CONVENTIONS.md / AGENTS.md,
the CI gate workflow, the gate rule-subset config). The guard = check origin for those armed
artifacts (cheap: a contents API HEAD on the gate workflow / `.camerata/` config). This keeps the
flag authoritative across users + machines, because the enforced config already lives in origin.

**"Add repo to project" as the alternative.** If they don't want to re-onboard, offer adding the
already-onboarded repo to the current project's set (a workspace op, no re-scan) so they reuse the
existing armed config instead of regenerating it.

**Project-config sharing — recommendation: user-sharable export, NOT config-in-every-repo.**
Two deliberate tiers (this is the decision Zach was erring toward, and it's the right one):

1. **Enforced/armed config → lives in each repo, in origin** (CONVENTIONS/AGENTS, CI gate, gate
   rule-subset, baseline). Already gets there via Arm. Each repo owns exactly its own slice → no
   fan-out conflicts, survives in origin, anyone who clones gets it. This is the source of truth
   for *enforcement*.
2. **Project workspace config → user-sharable artifact** (the existing export/import JSON), never
   committed to repos. This is the cross-repo orchestration + pre-arm working state (repo set,
   in-flight rule selections/alternatives/dispositions, audit history). It's a "project file" like
   a `.code-workspace` / Postman collection.

Reject "project config lives in each repo it touches": a project spans N repos but has ONE config,
so replicating it to all N drifts + conflicts (Zach's instinct, correct); picking one "primary"
repo is arbitrary + breaks if that repo leaves; and access-control mismatches (a teammate with
repo A but not B can't reconstruct the project from A). The thing that genuinely belongs in repos
already gets there via Arm; project config is inherently a workspace concern.

Evolution path when multi-user becomes real: a **shared project store** (orchestrator SQLite →
hosted project service, or the Work-Tracker bridge in `WORKTRACKER_INTEGRATION.md`), NOT
config-in-repos. Optional refinement: the project keeps a *manifest* (repo list + a hash/pointer
to each repo's armed config) so it can DETECT drift between project intent and what each repo
actually enforces — without owning/duplicating the enforced config. Promote to a `docs/decisions/`
ADR once Zach confirms the two-tier split.

## Scan execution modes — parallel, then job/streaming (designed 2026-06-16)

Decision + plain-English design in `docs/decisions/2026-06-16_scan_execution_modes.md`.
The audit is sequential + synchronous; at scale (5 huge repos, max model) that's a ~5-hour
single blocking request. Two ceilings: sequential wall-clock (fix = parallel execution) and
synchronous all-or-nothing delivery (fix = a job model with incremental findings + resume).
Build order: **(1) parallel rule-batching + concurrent chunks** (5h → ~25min; the shared
engine), then **(2) the job/streaming delivery layer** when multi-huge-repo is the real case.
Auto-select the mode by scale with a manual override (model-picker philosophy). The job model
is OUR orchestration, backend-agnostic — the CLI does it fine (it's the transcript-store/poll
pattern generalized to findings + progress).

### CRITICAL by impact × confidence, not by category (refinement)

v1 ships "deterministic-floor findings → Critical" (commit cd9211c). That's the RIGHT
starting point and it's NOT a blunt category map: only the **deterministic** hits are
elevated — they're confirmed by regex/AST (high confidence) AND high-impact (live secret,
injection, secret-in-URL). The AI's security-flavoured findings stay high/medium/low with
their `[needs review]` tags, so a low-confidence "maybe auth gap" never screams Critical.

The refinement to guard the tier (so Critical stays rare + trusted, no alert fatigue):
- **Critical = high-impact AND high-confidence** — the top-right corner of (severity × confidence),
  not "the security column." A `[needs review]` semantic finding is never Critical.
- **Not security-exclusive** — a confirmed money-correctness bug (ARCH-EXACT-DECIMALS-1) or a
  data-loss path can be Critical too; severity is blast radius, not the rule's label.
- **Converge on `ORCH-TIERED-ESCALATION-1`'s line**: Critical ≈ hard-guard impact (auth, payments,
  infra, CI) + confirmed. That's the same "stop-the-line" set the gate would hard-pause on.
- A hardcoded *test/sandbox* key or a secret-in-URL on an internal-only endpoint is security-class
  but not stop-the-line — these shouldn't auto-elevate once the impact signal exists.

Also queued from the same fixture verdict (AI audit quality, not execution):
- **Applicability-scoping** — a rule should only fire when the pattern is actually present to
  violate (e.g. don't flag "no cursor pagination" on a repo method with no list endpoint). The
  model already self-labels these "borderline / no endpoint yet" — a prompt instruction to omit
  hypotheticals.
- **Bug-vs-ideal tiering in the AI layer** — deterministic security findings are now Critical
  (done), but the *architectural* findings are still flattened into "high". Tier "actual defect"
  vs "doesn't implement a preferred pattern" so the signal-to-noise holds on big repos.

## Chorale-separable items (flagged 2026-06-16)

Surfaced while reworking the proposed-rules table. These belong in the **rust-chorale**
repo, not here — tracked so they aren't lost.

- **Per-group "select all" (enhancement, not a bug).** When grouping is on, chorale's
  group headers have no select-all checkbox, so the cockpit builds its own per-domain
  "select all in:" chips above the table. A group-header select-all (toggle every row
  under a group) would let consumers drop that workaround. Candidate chorale feature.
- **Row-click → full-screen-modal reopen (SUSPECTED, NOT CONFIRMED).** Symptom: open a
  modal from `on_row_click`, close it, click any row → modal won't reopen. Root-caused
  to the cockpit side: the overlay was mounted as a *sibling of the `Table`* inside the
  same component, and the desktop webview left a ghost node swallowing the next click.
  Fixed cockpit-side by hosting the modal OUTSIDE the table subtree (a shared context
  signal; modal rendered by `ScanResults`). Chorale's `on_row_click` itself is correct —
  it fires `cb.call(row_id)` on every plain click with no open-state gate (verified in
  `components.rs` cell `onclick` + `should_fire_row_click`). **If the bug recurs even
  with the modal relocated**, it's a chorale event-delegation issue (the cell's two
  `signal.set` writes before `cb.call` re-render the table mid-click) worth filing
  against rust-chorale. Until then, nothing to file. NB: a cell-renderer button can't be
  the trigger — `CellRenderer` is `Send + Sync` so it cannot capture a Dioxus signal.

## Scan / AI feedback modal (deferred 2026-06-16 — user is mid-testing)

When a user presses **Scan**, the brownfield audit awaits a real `claude -p` call
synchronously (~20-60s on a large repo), so the UI just shows "scanning" with no
visibility into whether the AI is actually working. Confirmed it IS working (a live
`claude -p` process with the audit prompt was observed), but the user can't *see* that,
so they can't trust it.

**Build:** a feedback modal that shows the AI's prompt + output in real time during a
scan (and during any AI step). The plumbing is half-there: `transcript.rs` + the
**Agent-activity drawer** already render an agent's generated prompt + output, but
they're only wired to the *run* path (`execute_run`), not the *scan* path. The AI-audit
call (`ai_audit::audit_repo`) should register its prompt/output into the transcript store
(or a per-scan channel) and the UI polls it, the same way the drawer does. That is the
natural home for the "see the AI's output" modal.

## Findings from the budget-tracker-testrepo run (2026-06-16) — MOSTLY FIXED

The deterministic-silence + AI-precision items below were FIXED 2026-06-16 (see ADR
`two_domain_audit_and_two_phase_flow`): whole-file matching + broadened regexes (the 3
Tier-1 plants now caught), line-numbered AI digest, adversarial-verify pass, two-domain
authority split, two-phase flow. The STILL-STAGED items moved to "Staged after the
2026-06-16 overhaul" below. Original evidence kept for reference:

- **Deterministic Layer-1 was completely silent on all three Tier-1 plants.** Three
  confirmed root causes:
  1. **The audit runs line-by-line.** `onboard::audit_content` passes ONE line at a time
     to each rule arm, so a multi-line construct is invisible. The planted raw-SQL
     `format!` has `format!(` on one line and `SELECT … WHERE user_id = '{user_id}'` on
     the next — never seen together. Fix: audit whole-file content (the write-time gate
     already sees whole content, so the two paths currently DISAGREE).
  2. **Regex format gaps.** SQL-concat matches empty `{}` but the plant uses named
     `{user_id}`/`{year}`. Secrets matches known provider prefixes (`ghp_`/`sk-`/`AKIA`/
     `AIza`/PEM) but the plant is a bare 32-char key (no prefix). Secret-in-URL needs a
     literal `https?://` but the plant templates the base (`"{base}?…&token={token}"`).
     Fix: named-arg `{\w+}` for SQL; a "long literal assigned to a `*_KEY`/`*_TOKEN`/
     `*_SECRET`-named const" heuristic for arbitrary keys; templated-URL token params.
- **AI-audit line numbers are unreliable.** The digest (`ai_audit::build_digest`)
  concatenates files WITHOUT line numbers, so the model estimates line numbers by
  counting and drifts (3 of 4 findings cited wrong lines). Fix: inject real line numbers
  into the digest.
- **AI-audit precision needs an adversarial-verify pass.** On the testbed: 2 solid, 1
  real-but-over-severity (single-user authz), 1 over-flagged (a theoretical timing
  residual). Wire the `fix::verify`-style skeptic pass (try to REFUTE each finding) before
  showing AI findings, and calibrate severity for app context (single-user, etc.).

## The deterministic engine: reuse vs build (diagnostic answered 2026-06-16)

You asked how the gate evaluates hardcoded-secret / SQL-concat today, to decide
reuse-vs-build. Answer from reading `crates/gateway/src/lib.rs`: they are **regex
heuristics** (compiled `OnceLock<Regex>` per rule), e.g. known token prefixes
(`ghp_`/`sk-`/`AKIA`) plus a new `*_KEY`-const long-literal heuristic for secrets, and a
SQL-keyword-near-interpolation pattern for raw SQL. Deterministic, fast, file-checkable —
so the brownfield scan now REUSES that exact engine (`content_match_lines`), which is why
the Tier-1 plants are caught.

The honest limit (the "loose" concern): regex secret/SQL detection has real false-positive
and false-negative edges the per-write gate rarely exercised. The precision upgrade is to
wrap battle-tested scanners as CheckRunners — **gitleaks/trufflehog** for secrets (they nail
the env-read-vs-hardcoded and name-vs-value distinctions), **semgrep** for AST patterns
(SQL-concat, secret-in-URL). That's the build path if the regexes flood; the wiring is the
same `content_match_lines` seam, swapped for a subprocess. Staged.

## AI output streaming (deferred — you de-prioritized)

The Agent-activity drawer shows the audit's prompt immediately but the OUTPUT only appears
at the end, because `claude -p --output-format json` returns one blob (no incremental
tokens). To show the model's output as it generates, switch the CLI path to
`--output-format stream-json`, read stdout line-by-line, and append each text delta to the
transcript live. Real but a fair lift; you said "nothing to be done, we wait" — captured
here in case that changes.

## Staged after the 2026-06-16 audit overhaul

These are the parts the ADR `two_domain_audit_and_two_phase_flow` explicitly left staged:

- **Per-row selection drives the audit.** Phase 2 currently parameterizes the AI with ALL
  proposed rules' directives, not the per-row picked subset. Lift the rules-table /
  modal selection into the audit job's start (`/api/onboard/audit/start`; the synchronous
  `/api/onboard/audit` was removed in #829).
- **Advisory AI in the DEVELOPMENT path.** The two-domain split (deterministic enforces /
  AI advises, non-blocking) should also run during a governed dev run: after the fleet
  produces a diff, run `ai_audit` over it as advisory warnings, never blocking the build.
  Seam exists (`ai_audit`); wiring into the live-fleet completion is gated on live runs
  (opt-in `CAMERATA_LIVE_BUILD=1`).
- **Live scan feedback.** The scan awaits the AI synchronously (no progress surface). A
  live prompt/output feed needs the scan's AI calls registered into the transcript store
  (which already backs the Agent-activity drawer) + a background job the UI polls.
- **The discover→codify loop.** When an advisory AI finding is verified real + generalizable,
  offer to codify it into a deterministic rule (advisory → enforced). "Convention discovers;
  enforcement locks it in."

## Two-phase audit workflow — BUILT 2026-06-16

Detect (Phase 1, `/api/onboard/scan`) → pick rules → audit against selected (Phase 2,
`/api/onboard/audit` then, the job route `/api/onboard/audit/start` since #829, AI
parameterized). See the per-row-selection staged item above for
the one remaining gap.

## Local checkout used in place of cloning (deferred 2026-06-16)

The "Browse for a local repo folder" picker derives `owner/repo` from the folder's git
remote, but the workspace still CLONES into `<workspace>/<owner>/<repo>` rather than using
the developer's existing local checkout in place. Consider a "use this local checkout
directly" mode.
