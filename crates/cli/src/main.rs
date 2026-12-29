//! camerata orchestrator binary.
//!
//! Four families of subcommand:
//! - The original in-process demo/eval harness (`acceptance`, `gate-probe`, `eval`,
//!   `*-demo`, `*-live`) — each calls a backend crate directly in-process (no HTTP).
//! - The HTTP-adapter subcommands (`stories`, `run`, `uows`, `assign`, `start-run`;
//!   Phase F, GAP-7) — each is a thin delegation to `camerata-client`'s typed HTTP
//!   client, a real round trip to the running BFF's `/api/*` routes (`src/http_cmd.rs`
//!   holds the handlers). This is the SAME client the MCP adapter (`crates/mcp`) and
//!   the Dioxus cockpit (`crates/ui`) use — the CLI is just another adapter over the
//!   one capability contract.
//! - `inspect` — a real, in-process HEADLESS product command (not a demo): runs the full
//!   brownfield inspection pipeline and writes the same product-export ZIP the cockpit's
//!   UI produces, with no BFF/UI involved. See `camerata::inspect_cmd`'s module doc comment
//!   for the pipeline and which server functions it reuses.
//! - `integrity-gate` - the PRE-FLIGHT scan-integrity verdict (W6 / I2). Reads the ledger
//!   `inspect` persists to `<repo>/.camerata-scan-ledger.json` and exits 0 (every required
//!   engine ran, every skip justified, every stage reconciles), 1 (the scan is degraded; do
//!   not pay to grade it) or 2 (the GATE itself could not run). 2 is deliberately NOT a
//!   pass: a wrapper reading "the gate could not run" as "the gate passed" would be the same
//!   class of bug as a scan reading "the tool did not run" as "the rule is clean". Neither a
//!   demo, nor an HTTP delegation, nor part of the `inspect` pipeline, which is why it is its
//!   own family. See `camerata::integrity_gate_cmd`'s module doc comment.
//!
//! `acceptance` in particular: run the in-process, no-network planted-violation
//! acceptance scenario and print the gate's verdict. Exit 0 if the gate denied the
//! planted violation and allowed the control write; exit 1 otherwise.

use std::path::PathBuf;

use camerata::acceptance::{run_acceptance, AcceptanceResult};
use camerata::count_cmd::CountArgs;
use camerata::inspect_cmd::{self, InspectArgs};
use camerata::integrity_gate_cmd::{self, GateProfile, IntegrityGateArgs, EXIT_GATE_UNAVAILABLE};
use camerata::release_gate_cmd::{self, ReleaseGateArgs};
use camerata_client::{Client, ClientError};
use camerata_core::Decision;
use camerata_server::llm::ProjectBackend;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "camerata", about = "camerata orchestrator", long_about = None)]
struct Cli {
    /// Override the BFF base URL for the HTTP-adapter subcommands (stories, run, uows,
    /// assign, start-run). Falls back to `CAMERATA_BFF_URL`, then the embedded BFF's
    /// default `http://127.0.0.1:8787`. Ignored by the in-process demo/eval commands.
    #[arg(long, global = true, value_name = "URL")]
    bff_url: Option<String>,

    #[command(subcommand)]
    command: Command,
}

// `Inspect` carries every flag of the command, so it is far larger than the other commands.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
enum Command {
    /// Run the in-process planted-violation acceptance scenario.
    Acceptance,
    /// #14 end-to-end gate-loop GO/NO-GO on a story (both layers, no claude).
    GateProbe,
    /// #11 precision/recall eval of the deterministic audit floor (no model, no network).
    Eval,
    /// Spawn a REAL claude -p twice; prove gateway deny + allow live.
    LiveDemo,
    /// Run a LIVE governed FLEET (2 agents) that writes + builds + tests a crate.
    BuildDemo,
    /// Run PO-MODE end to end: intake form -> lead engineer -> governed fleet -> cargo.
    PoDemo,
    /// Tier-1 enterprise flow: PO on their board, governed, provenance written back.
    WorktrackerDemo,
    /// Tier-2 standing ops agent: scan, approve, key rotation.
    MaintenanceDemo,
    /// BYO-infra publish step: gate, local deploy, Azure plan.
    DeployDemo,
    /// LIVE GitHub round-trip (needs CAMERATA_GITHUB_* env; see docs/GITHUB_SETUP.md).
    WorktrackerLive,
    /// LIVE GitHub Projects v2 board listing across repos (needs CAMERATA_GITHUB_PROJECT_* env).
    ProjectsLive,

    /// List canonical stories for the active project via the BFF (GET /api/stories).
    Stories,
    /// Get the current state of a governed run by id via the BFF (GET /api/runs/:id), or work on
    /// a saved inspection run (`camerata run import --run <ID>`, `camerata run snapshot-rules`).
    #[command(args_conflicts_with_subcommands = true, arg_required_else_help = true)]
    Run {
        /// The run id, e.g. as returned by `start-run`.
        run_id: Option<String>,
        #[command(subcommand)]
        action: Option<RunAction>,
    },
    /// List every Unit of Work for the active project via the BFF (GET /api/uows).
    Uows,
    /// Assign a tracker work item to a login via the BFF (POST /api/workitems/assign).
    Assign {
        /// Stable cross-provider work-item id, e.g. "github:owner/repo#123".
        #[arg(long = "work-item")]
        work_item: String,
        /// The tracker login to assign the item to.
        #[arg(long)]
        assignee: String,
    },
    /// Inspect again only what changed since a project's last inspection, via the BFF (POST
    /// /api/projects/:id/repos/:repo/rescan-changes): the app's Rescan changes. Says when nothing
    /// changed and when only the rules did, and then starts nothing.
    RescanChanges {
        /// The project's id.
        #[arg(long)]
        project: String,
        /// The repository, as "owner/name".
        #[arg(long)]
        repo: String,
    },
    /// Start a governed run for a story via the BFF (POST /api/stories/:id/run).
    StartRun {
        /// The canonical story id to run, e.g. "owner/repo#123" (as listed by `stories`).
        story_id: String,
        /// Optional single-model override for the run.
        #[arg(long)]
        model: Option<String>,
        /// Skip the layer-2 post-task check gate.
        #[arg(long)]
        skip_layer2: bool,
    },
    /// Get the governance-event audit trail for one run via the BFF
    /// (GET /api/runs/:id/events).
    Events {
        /// The run id, e.g. as returned by `start-run`.
        run_id: String,
    },
    /// List the most recently recorded governance events across all runs via the BFF
    /// (GET /api/governance/events).
    RecentEvents {
        /// Max number of events to return, newest first (server default 100, capped
        /// at 1000).
        #[arg(long, default_value_t = 100)]
        limit: u32,
    },
    /// List one project's defect reports (Product-Owner feedback loop: auto-capture +
    /// click-to-report) via the BFF (GET /api/projects/:id/feedback).
    Feedback {
        /// Which app/project to list defect reports for.
        project_id: String,
    },

    /// Headless brownfield inspection: runs the full cockpit scan pipeline over `--repo` and
    /// writes the SAME product-export ZIP (the PDF, the workbook, the JSON and CSV files and the README) the UI's
    /// export button produces to `--export`. No BFF, no UI — see
    /// `camerata::inspect_cmd`'s module doc comment.
    Inspect {
        /// The repo's local working tree to inspect. Repeat it to inspect several repos as ONE
        /// project (one scan, one report, one cache); each then needs a `--repo-name`.
        #[arg(long, required_unless_present_any = ["resume", "rerun_deterministic", "recheck_saved"])]
        repo: Vec<PathBuf>,
        /// The repo's name as OWNER/REPO, one per `--repo` in the same order. It tags every
        /// finding, so two repos that both have a `src/index.ts` stay apart. Required when more
        /// than one `--repo` is given; a single repo is named for its folder when this is omitted.
        #[arg(long = "repo-name", value_name = "OWNER/REPO")]
        repo_name: Vec<String>,
        /// Where to write the product-export ZIP. Its parent directory must already exist.
        /// With `--resume`, defaults to where the saved run was to write it.
        #[arg(long, required_unless_present_any = ["resume", "rerun_deterministic", "recheck_saved"])]
        export: Option<PathBuf>,
        /// `api` (the Anthropic Messages API; uses the key saved in the app, or
        /// `ANTHROPIC_API_KEY` as the fallback; the DEFAULT, because
        /// a client inspection runs on a metered, single-party chain) or `cli` (the operator's
        /// own Claude Code subscription, for internal benchmark runs only; choose it
        /// explicitly); the same compliance-safety setting a project's `backend` field carries.
        #[arg(long, default_value = "api", value_parser = parse_backend)]
        backend: ProjectBackend,
        /// Force the Anthropic Message Batches path (~50% cheaper; latency is not returned
        /// until the whole batch completes). Requires `--backend api` plus a configured key.
        /// On the API backend this is already the default unless `batch_default` is switched
        /// off (`--efficiency batch_default=off`).
        #[arg(long, conflicts_with = "realtime")]
        batch: bool,
        /// Force real-time (parallel) calls instead of a Message Batch: results as each pass
        /// finishes, at the full price.
        #[arg(long)]
        realtime: bool,
        /// Model override for the audit pass. Defaults to the project-less model floor.
        #[arg(long)]
        model: Option<String>,
        /// Model override for the calibration pass. Defaults to the project-less model floor.
        #[arg(long = "calibration-model")]
        calibration_model: Option<String>,
        #[arg(long = "fix-model", help = fix_model_help())]
        fix_model: Option<String>,
        /// Model for the duplicate-code checker (the clone judge). Unset: the built-in fast
        /// default, Haiku 5.5.
        #[arg(long = "clone-judge-model")]
        clone_judge_model: Option<String>,
        /// Model for the group reviewer (stage 2), the architect's first reader of each rule
        /// group. Unset: the built-in default, Opus 5.5. Set only here or in a project's
        /// settings, never by the environment.
        #[arg(long = "group-review-model")]
        group_review_model: Option<String>,
        /// Model for the possible-duplicate check, which asks, for each pair of problems at one
        /// place, whether they are the same flaw written twice. Unset: the built-in default,
        /// Sonnet 5.5. Set only here or in a project's settings, never by the environment.
        #[arg(long = "dup-check-model")]
        dup_check_model: Option<String>,
        /// Model for the rule fit judge, which asks, for each finding name the finder made up,
        /// whether one library rule genuinely describes those findings. Unset: the built-in
        /// default, Sonnet 5.5. Set only here or in a project's settings, never by the
        /// environment.
        #[arg(long = "rule-fit-model")]
        rule_fit_model: Option<String>,
        /// How many escalations the group reviewer may put in the architect's queue per 1,000
        /// counted lines of code. Default 1.0. A few more may go past it (the severe reasons at
        /// critical severity, and unverified evidence); the rest stay below the line, visible.
        #[arg(long = "escalation-rate", value_name = "PER-KLOC")]
        escalation_rate: Option<f32>,
        /// The fewest escalations a run may carry, so a small repo still escalates something.
        /// Default 20.
        #[arg(long = "escalation-floor", value_name = "N")]
        escalation_floor: Option<usize>,
        /// Ignore the on-disk incremental-scan cache and force a full re-scan of every file.
        #[arg(long)]
        full: bool,
        /// Additionally print the pipeline-integrity ledger's per-rule detail (rule id, ran?,
        /// files evaluated, findings) alongside the default concise stage/family/not-run
        /// summary.
        #[arg(long)]
        verbose: bool,
        /// Optional. Without it there is NO limit: the inspection runs to completion whatever it
        /// costs (the pre-flight still prints the expected cost and the ceiling). Given, it stops
        /// the run, between passes, once actual spend reaches this many US dollars. A run
        /// that stops early lists every pass and stage it did not run, marks its export incomplete
        /// and exits non-zero (4). The limit is checked before every model call or batch of
        /// every stage starts: each scan pass, the alternatives call, each detail regeneration
        /// batch, each calibration batch, each group review call, each fix batch, each deep tier
        /// call and each clone judge batch. One that has started always finishes, and once the
        /// limit has stopped anything no later stage starts. So a run can end about one pass
        /// over the limit (a pass can include one retry). In batch mode the limit is checked
        /// before the batch is submitted. The limit counts the whole run: on a resume it
        /// includes what the stored replies already cost, so set it to the stored spend plus
        /// what you will allow for the rest (the resume prints the stored spend beside the
        /// limit before any call).
        #[arg(long = "max-cost-usd", value_name = "USD")]
        max_cost_usd: Option<f64>,
        /// Switch a token-efficiency measure `on` or `off` for this run, e.g.
        /// `--efficiency warm_schedule=off`. Repeatable; wins over `CAMERATA_EFFICIENCY`. Every
        /// measure is on by default; the run states which were on. Measures: warm_schedule,
        /// label_after_prefix, batch_long_cache, result_cache, truncation_retry, fix_prefilter,
        /// fix_on_haiku, terse_output, batch_default, applies_to_routing,
        /// candidates_prefilter, batch_warm.
        #[arg(long = "efficiency", value_name = "NAME=on|off")]
        efficiency: Vec<String>,
        /// Who the inspection is for. Printed in the export's confidentiality line ("Confidential,
        /// prepared for <client> on <date>") on every PDF page and workbook sheet. Required: it
        /// is checked before anything is read or spent.
        #[arg(long, value_name = "NAME", required_unless_present_any = ["resume", "rerun_deterministic", "recheck_saved"])]
        client: Option<String>,
        /// Not a client engagement: the maintainer's own development. Without this flag every
        /// inspection is a client engagement, which runs only on the Anthropic API with
        /// Anthropic models (`--backend cli` and OpenRouter models are refused before any file
        /// is read) and never executes the repository's own code.
        #[arg(long)]
        internal: bool,
        /// Opt in to steps that execute the client's own code in a client engagement (today the
        /// `cargo clippy` preview, which builds the crate and so runs its build scripts and
        /// procedural macros). Off by default; recorded in the ledger and stated in the report.
        #[arg(long = "run-client-tooling")]
        run_client_tooling: bool,
        /// Three-pass consensus for client work: run the AI audit three times and keep only the
        /// findings at least two runs report. Off by default. About three times the AI cost
        /// (the pre-flight estimate includes it), and a finding only one run in three notices is
        /// dropped.
        #[arg(long)]
        consensus: bool,
        /// A file the client and the operator agreed is not part of the inspection (repeat for
        /// more). A glob matched against `<repo name>/<path within the repo>`, for example
        /// `acme-field-data/seeds/**`. An excluded file is not read, counted or billed;
        /// the report lists it as excluded by agreement. A file over the 1 MB read limit stops
        /// the run until it is excluded here.
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// Which finder reviews the code: `agent` (the default: one review agent for each piece
        /// of code, with the rules as its checklist; the files it read come from its tool trace)
        /// or `engine` (the scan passes, then the calibration stage). The agent finder
        /// needs a full inspection (it cannot be combined with `--consensus`, and it needs
        /// `--full` when an earlier inspection of the same code exists); pass `--finder engine`
        /// for either.
        #[arg(long, default_value = "agent", value_parser = camerata::inspect_cmd::finder::parse_finder)]
        finder: camerata_server::ai_audit::agent_finder::FinderChoice,
        /// The agent finder's model. Unset: the built-in default (Opus 5.5). Set only here or in
        /// a project's settings, never by the environment.
        #[arg(long = "finder-model")]
        finder_model: Option<String>,
        /// Internal runs only: cut every unit of code into at least this many pieces, so the
        /// joints step runs on small code too. Needs `--internal` and `--finder agent`.
        #[arg(long = "finder-force-pieces", value_name = "K")]
        finder_force_pieces: Option<usize>,
        /// Experimental, off by default: the agent finder's checklist becomes an index (one line
        /// per rule) and each rule's full text is a file the agent opens when the rule is
        /// relevant. An answer that needs a rule's text counts only once its file was read. The
        /// same switch as the Rule index row of a project's Inspection settings.
        #[arg(long = "finder-rule-index")]
        finder_rule_index: bool,
        /// After the run, compare its problems with the ones an earlier agent finder run left in
        /// this state folder (the folder `CAMERATA_STATE_DIR` named for that run) and write the
        /// difference as an operator note beside the ledger. Never in the export.
        #[arg(long = "compare-with", value_name = "STATE-FOLDER")]
        compare_with: Option<PathBuf>,
        /// Run only what remains of a saved run: `--resume <RUN-ID>` or `--resume latest` (the
        /// newest run with work left that a resume can take, passing over a held run and one a
        /// client package was released from; with `--repo`, the newest of those repos). Every
        /// inspection is saved part by part, so a part that failed (the AI service was down) or a
        /// run that was interrupted (a crash, a closed laptop) costs only that part. A resume
        /// prints what remains and what it should cost, refuses in plain words if a repo's commit
        /// or files, the models, the rules or this version of Camerata differ from the saved
        /// run, sends again only the model calls that are not stored as good, then merges, ranks
        /// and exports everything. `--export` and `--max-cost-usd` may be given again; everything
        /// else is the saved run's. A run that is already complete says so and does nothing.
        #[arg(long, value_name = "RUN-ID|latest")]
        resume: Option<String>,
        /// Rerun the deterministic stages of a saved run on THIS build, with no model calls:
        /// `--rerun-deterministic <RUN-ID>` or `--rerun-deterministic latest`. For a saved run
        /// whose bookkeeping (the tool previews and their merges, the convention accounting, the
        /// ledger and integrity checks, the collapse, the export) was wrong on the build that made
        /// it and is fixed on this one. Every model reply comes from the run's store; the finder,
        /// the group review, the fix text and the clone and duplicate checks keep the original
        /// build's results and models. A reply the run does not hold refuses the whole rerun,
        /// listing every missing one, and nothing is sent. Refuses if the models, the rules, the
        /// questions asked of the model or the rule library differ from the saved run (a normal
        /// `--resume` on another build is still refused). Records both builds in the run, the
        /// ledger and the report's "How this was done". No key is needed. `--export` may be given
        /// again; everything else is the saved run's.
        #[arg(
            long = "rerun-deterministic",
            value_name = "RUN-ID|latest",
            conflicts_with = "resume"
        )]
        rerun_deterministic: Option<String>,
        /// Finish a saved, INCOMPLETE inspection on THIS build by re-checking and re-exporting from
        /// its saved report, using every saved model result as it was saved, or recheck a
        /// COMPLETE one for the deterministic checks only (a new sealed report version; the
        /// released package stays as released and `--export` must name a new file):
        /// `--recheck-saved <RUN-ID>` or `--recheck-saved latest`. Only what this build changed
        /// runs: the final checks (the convention accounting, the pipeline integrity checks and
        /// the release gate) and the export, and the one clone check (duplicate code) part per
        /// repo that failed because the judge's reply could not be read, which is read again from
        /// its stored reply with no model call. No tool preview, dependency audit, finder, fix
        /// stage or group review is run. Refuses, naming the cause, if the saved report or ledger
        /// is missing or unreadable, if a complete run would need a model call (without
        /// `--judge-rule-fits`), if the repository is not the tree the run read, if the rules or
        /// the questions asked of the model differ, or (for a client run) if this build has
        /// uncommitted changes. If the release gate refuses, the
        /// command stops with its refusal and writes no export. Records both builds in the run,
        /// the ledger and the report's "How this was done". `--export` and `--max-cost-usd` may
        /// be given again; everything else is the saved run's. No key is needed unless
        /// `--reask-failed-judge` makes a call.
        #[arg(
            long = "recheck-saved",
            value_name = "RUN-ID|latest",
            conflicts_with_all = ["resume", "rerun_deterministic", "plan_only"]
        )]
        recheck_saved: Option<String>,
        /// With `--recheck-saved`: when a failed clone check part's stored reply cannot be read
        /// by the current reader, ask exactly that part once more, on this build and on the clone
        /// check model the inspection started with (from the run's record, never a default). The
        /// parts are listed, with their count, before any call; at most 5 (or the number given as
        /// `--reask-failed-judge=<COUNT>`) are asked, one call each, and a spend limit the calls
        /// could pass refuses first. Without this flag a part that still cannot be settled
        /// refuses the recheck, naming it, with nothing sent. The calls are recorded in the run,
        /// the ledger and the report's "How this was done".
        #[arg(
            long = "reask-failed-judge",
            value_name = "COUNT",
            num_args = 0..=1,
            default_missing_value = REASK_DEFAULT_COUNT,
            require_equals = true,
            requires = "recheck_saved"
        )]
        reask_failed_judge: Option<usize>,
        /// With `--recheck-saved`: ask the rule fit judge about the findings the finder named
        /// itself that have no recorded decision yet, ten names a call, on the rule fit model
        /// (`--rule-fit-model` as the run saved it, else Sonnet 5.5). A fit moves those findings
        /// under the library rule, with the reason recorded; no fit leaves them as found and
        /// lists the name as a rule candidate (`camerata run rule-candidates`). `--dry-run`
        /// prints how many calls it would take and sends none. Without this flag the recheck
        /// applies the engine's own match and the decisions already recorded, and asks nothing.
        /// A name with a recorded fit or no fit is never asked again.
        #[arg(long = "judge-rule-fits", requires = "recheck_saved")]
        judge_rule_fits: bool,
        /// With `--recheck-saved`: print what the recheck would do, then stop. Makes no model
        /// call, reads no credential and writes nothing (no run, report, ledger or export). Prints
        /// counts only: per failed clone check part the clone rows, candidates and other rows of
        /// the rule ignored, the batches rebuilt, saved and failed, and whether it would read
        /// again, ask again with the flag, or refuse.
        #[arg(long = "dry-run", requires = "recheck_saved")]
        dry_run: bool,
        /// Print what this run would take on, then stop: per repo the files, lines and bytes
        /// admitted and the files left out by reason; per piece its files, bytes, context and
        /// checklist bytes, first request size and turn limit; the pre-flight cost projection
        /// (projected, API prices) and the spend limit it would run under; every warning. Makes
        /// no model call and no network call, reads no credential and saves nothing (no run, no
        /// ledger, no rooms). Its figures use relative paths and never file text. Give the
        /// same flags as the real run. Exits 0 when a real run would start, non-zero with the
        /// reason when it would refuse (a spend limit under the projection, a build with
        /// uncommitted changes on a client run).
        #[arg(long = "plan-only", conflicts_with_all = ["resume", "rerun_deterministic", "recheck_saved"])]
        plan_only: bool,
    },

    /// Measure run-to-run drift: run the full AI pass twice over `--repo` with every answer
    /// cache bypassed and print the difference (counts by tier, rule and severity, plus the
    /// findings one run reported and the other did not, matched by fingerprint). Prints the
    /// pre-flight estimate first and refuses without `--max-cost-usd`. Writes no report. On the
    /// `cli` backend each run is saved to keep the list of its Claude Code sessions, which
    /// `camerata run delete-source --run <id>` removes. Exit 0
    /// when both runs completed, 4 when either was incomplete. See
    /// `camerata::repeatability_cmd`'s module doc comment.
    Repeatability {
        /// The repo's local working tree.
        #[arg(long)]
        repo: PathBuf,
        /// `api` (default) or `cli`, as for `inspect`.
        #[arg(long, default_value = "api", value_parser = parse_backend)]
        backend: ProjectBackend,
        /// Model override for the audit pass.
        #[arg(long)]
        model: Option<String>,
        /// Model override for the calibration pass.
        #[arg(long = "calibration-model")]
        calibration_model: Option<String>,
        /// REQUIRED. The spend limit in US dollars for both runs together; each run gets half.
        /// Refused when one run's estimate is above its half.
        #[arg(long = "max-cost-usd", value_name = "USD")]
        max_cost_usd: Option<f64>,
        /// Switch a token-efficiency measure `on` or `off`, as for `inspect`. `result_cache` is
        /// always off here.
        #[arg(long = "efficiency", value_name = "NAME=on|off")]
        efficiency: Vec<String>,
        /// `text` (default) or `json`.
        #[arg(long, default_value = "text", value_parser = camerata::repeatability_cmd::parse_format)]
        format: camerata::repeatability_cmd::OutputFormat,
        /// Not a client engagement: the maintainer's own development. Without this flag the run
        /// is a client engagement, refused on the `cli` backend or with a non-Anthropic model
        /// before any estimate or model call, as for `inspect`.
        #[arg(long)]
        internal: bool,
    },

    /// The operator's own test, by hand only and paid: inspect the small cases of a rule, each with
    /// one planted fault, with that rule selected, and say whether the AI finds the fault, rates it
    /// as severe as the case says and reports nothing else.
    /// Prints the estimate for everything first and refuses without `--max-cost-usd`. Never an
    /// inspection: nothing it does is listed, exported or resumed as one. Exit 0 every repetition
    /// passed, 1 one failed, 2 refused or not judged. See `docs/TECHNICAL.md`, "Proving one rule".
    ProveRule {
        /// The rules to prove, by id. With `--status`, none means every rule with a case.
        #[arg(value_name = "RULE-ID", required_unless_present = "status")]
        rules: Vec<String>,
        /// How often each rule is tried. Three passed repetitions in a row prove it.
        #[arg(long, default_value_t = 1, value_name = "N")]
        runs: usize,
        /// The control run: replace the rule's text by one about something else and expect that
        /// nothing is filed under the rule. A fault seen under another name is only mentioned.
        #[arg(long)]
        control: bool,
        /// Print what the kept results say, without any call, and exit: for each rule whether it is
        /// proven and whether its severity is.
        #[arg(long, conflicts_with_all = ["runs", "control", "max_cost_usd", "finder_model"])]
        status: bool,
        /// The folder of the cases (default: this repository's).
        #[arg(long, value_name = "DIR")]
        cases: Option<PathBuf>,
        /// `api` (default) or `cli`, as for `inspect`.
        #[arg(long, default_value = "api", value_parser = parse_backend)]
        backend: ProjectBackend,
        /// Model override for the finder, as for `inspect`.
        #[arg(long = "finder-model", value_name = "MODEL")]
        finder_model: Option<String>,
        /// REQUIRED for a run. The spend limit in US dollars for all inspections together. Refused
        /// when the estimate is above it.
        #[arg(long = "max-cost-usd", value_name = "USD")]
        max_cost_usd: Option<f64>,
        /// Print the result as JSON.
        #[arg(long)]
        json: bool,
        /// Not a client engagement, as for `inspect`. Without this flag the `cli` backend and any
        /// model that is not Anthropic's are refused.
        #[arg(long)]
        internal: bool,
    },

    /// Trace the questions a finished, saved run left open, and only them: where does the value come
    /// from, and is the finding a fault? Prints each question with the places that supply the value,
    /// the answer and the old and new severity. Paid: prints the estimate first and refuses without
    /// `--max-cost-usd`. The saved run is not changed. Exit 0 every question was asked, 1 a call
    /// failed, 2 refused. See `docs/TECHNICAL.md`, "Open questions are traced".
    TraceQuestions {
        /// The run to read.
        #[arg(long, value_name = "RUN-ID")]
        run: String,
        /// `api` (default) or `cli`, as for `inspect`.
        #[arg(long, default_value = "api", value_parser = parse_backend)]
        backend: ProjectBackend,
        /// The model to ask (default: the finder model of the saved run).
        #[arg(long = "finder-model", value_name = "MODEL")]
        finder_model: Option<String>,
        /// The spend limit in US dollars. Without it only the number of questions and the estimate
        /// are printed.
        #[arg(long = "max-cost-usd", value_name = "USD")]
        max_cost_usd: Option<f64>,
        /// Print the result as JSON.
        #[arg(long)]
        json: bool,
        /// Not a client engagement, as for `inspect`.
        #[arg(long)]
        internal: bool,
    },

    /// W6 / I2: the PRE-FLIGHT INTEGRITY GATE. Evaluate a scan ledger written by
    /// `camerata inspect` and exit non-zero if anything that should have run did not —
    /// run this BEFORE paying for a graded sweep. Exit 0 pass, 1 fail, 2 the gate
    /// itself could not run. See `camerata::integrity_gate_cmd`'s module doc comment.
    IntegrityGate {
        /// The persisted ledger, written by `camerata inspect` to
        /// `<repo>/.camerata-scan-ledger.json`.
        #[arg(long)]
        ledger: PathBuf,
        /// `graded` (default) requires every engine that must run for any repo to have
        /// actually run and treats a scoped-out semantic tier as a blocker; `smoke`
        /// checks structural integrity only and CANNOT catch a dark tier.
        #[arg(long, default_value = "graded", value_parser = integrity_gate_cmd::parse_profile)]
        profile: GateProfile,
    },

    /// The EXPORT RELEASE GATE over an existing product zip: secrets in every file and workbook
    /// cell, the dataset set, CSV against JSON, manifest hashes, README against manifest. The
    /// same checks `inspect --export` runs before it writes a zip. Exit 0 clean, 3 blocked,
    /// 2 the gate could not run. Never prints a secret value (redacted forms only). Build with
    /// `--features pdf-text` to check the PDF's rendered text too. See
    /// `camerata::release_gate_cmd`'s module doc comment.
    ReleaseGate {
        /// The product-export zip to audit.
        zip: PathBuf,
    },

    /// The proof apps of the architecture rules (#1663): `build` makes each app a git
    /// repository of its own and prints the inspect command for it; `compare` takes finished
    /// inspections of them against their keys, rule by rule, and exits 0 only when every rule
    /// passes the bar. No model, no network. See `camerata::arch_proof`'s module doc comment.
    ArchProof {
        #[command(subcommand)]
        command: camerata::arch_proof::cli::ArchProofCommand,
    },

    /// Write a demo review project (a fixture run, a reviewer's decisions, edits, Engine Check
    /// verdicts and settings) into a data directory, through the server's own stores. For the
    /// liveview build and the desktop smoke checklist. No model, no network. Refuses a data
    /// directory with anything in it unless `--force`, and never deletes. See
    /// `camerata::seed_review_cmd`'s module doc comment.
    SeedReview {
        /// The fixture folder (`run.json`, `overlays.json`, `moved.json`), for example
        /// `crates/server/fixtures/review-demo`.
        fixture: PathBuf,
        /// The data directory to seed. The stores go under `<data-dir>/camerata`, where
        /// `CAMERATA_DATA_DIR=<data-dir>` makes the server look.
        #[arg(long)]
        data_dir: PathBuf,
        /// `base` (one inspection), `moved` (a second inspection after the code moved, so a
        /// decision and an edit are stale and one site is new since a group decision), `clean`
        /// (the base project with every held row released, so the export has nothing refused) or
        /// `pack` (the Agent Pack's client project: the clean inspection of a sample repository
        /// whose clone holds the files a coding tool reads) or `clean-before-key-values` (the
        /// clean project, its inspection saved with no key-value record, as before #924).
        #[arg(long, value_enum, default_value = "base")]
        variant: camerata::seed_review_cmd::VariantArg,
        /// Seed a data directory that is not empty, adding the project beside what is there.
        #[arg(long)]
        force: bool,
    },

    /// Count a repo exactly as the inspection reads it: files and non-blank lines per language,
    /// plus what the noise filter excluded. No model, no network. This is the number a quote is
    /// priced on. See `camerata::count_cmd`'s module doc comment.
    Count {
        /// The repo to count (its root, or a folder in no repository; a folder inside a
        /// repository is refused, naming the root); give several paths for a project of several
        /// repos (with --estimate: a line per repo and the total).
        #[arg(required = true)]
        repo: Vec<PathBuf>,
        /// Print JSON instead of the plain-text table.
        #[arg(long)]
        json: bool,
        /// A file agreed to be outside the inspection (repeat for more): a glob matched against
        /// `<repo name>/<path within the repo>`, the repo name being the folder's name. Counted
        /// as excluded by agreement, not billed. Same patterns as `camerata inspect --exclude`.
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// The repo's name as OWNER/REPO, the same flag `camerata inspect` takes, so a pattern
        /// means the same files in both. Without it the folder's own name.
        #[arg(long = "repo-name")]
        repo_name: Option<String>,
        /// Add the full-scan cost estimate: counted lines / 1,000 x dollars per 1,000 counted
        /// lines. Without --cost-per-1k-usd the documented measured constant is used.
        #[arg(long)]
        estimate: bool,
        /// Dollars per 1,000 counted lines from your own earlier run (the figure the stage table
        /// of `camerata inspect` prints). Implies --estimate.
        #[arg(long = "cost-per-1k-usd")]
        cost_per_1k_usd: Option<f64>,
    },

    /// Compare two inspections of the SAME fixture: exit 1 when cost per 1K counted lines rose
    /// more than the threshold, 2 when the pair cannot be compared (a ledger missing, or carrying
    /// no telemetry), 0 otherwise. Reads the operator ledgers `camerata inspect` persists. No
    /// model, no network. See `camerata::cost_regression_cmd`'s module doc comment.
    CostRegression {
        /// The previous run's ledger (the path `camerata inspect` printed as `integrity ledger`).
        #[arg(long)]
        baseline: PathBuf,
        /// The new run's ledger.
        #[arg(long)]
        current: PathBuf,
        /// Allowed rise in cost per 1K counted lines, in percent.
        #[arg(long, default_value_t = camerata_server::stage_telemetry::DEFAULT_COST_REGRESSION_PCT)]
        threshold_pct: f64,
    },

    /// The diagnostic bundle: when a client run fails, write a sanitized JSON of engine facts
    /// (counts, enums, rule ids, hashed paths, word-skeleton messages) that a developer can fix
    /// the bug from without seeing client code. Writes local files only; sends nothing.
    Diagnose {
        #[command(subcommand)]
        action: DiagnoseAction,
    },

    /// Corpus staleness watermark (see docs/design/2026-10-20_corpus-staleness-check.md).
    Corpus {
        #[command(subcommand)]
        action: CorpusAction,
    },

    /// Scheduled inspections (epic #271). Operator only: nothing here goes into a client file.
    /// See `camerata::schedule_cmd`'s module doc comment.
    Schedule {
        #[command(subcommand)]
        action: ScheduleAction,
    },

    /// The pinned scan tools in Camerata's tooling folder (#709, #1115).
    Tools {
        #[command(subcommand)]
        action: ToolsAction,
    },
}

#[derive(Debug, Subcommand)]
enum ToolsAction {
    /// Install one pinned tool again: the way out when a tool was not run because its install
    /// changed. The changed folder is moved aside to `changed/<tool>-<UTC time>` under the
    /// tooling folder, never deleted, and the pinned version is installed fresh with the same
    /// checks. Offline (CAMERATA_OFFLINE=1) it refuses and touches nothing. The same as the app's
    /// "Reinstall <tool>" button.
    Reinstall {
        /// The tool, as the refusal names it: ruff, node, eslint, python, semgrep, osv-scanner or
        /// typst.
        tool: String,
    },
}

#[derive(Debug, Subcommand)]
enum ScheduleAction {
    /// Print one project's schedule history (#493): a row per slot, newest first, with its
    /// trigger, when it was claimed, its outcome, the reason and the date it was released. Reads
    /// `<data dir>/camerata/schedule-history/<project>.jsonl` and changes nothing. A project with
    /// no history prints "No slot has come due yet."
    History {
        /// The project id.
        project: String,
    },
    /// Set a project's schedule (#491): monthly on a day from 1 to 28 at a local time. Refused,
    /// with one sentence and nothing written, when the project has no released inspection, the
    /// day is outside 1 to 28, the "Scheduled inspection spend limit" is not set (Settings, This
    /// project, Limits; there is no limit flag) or the API key cannot be read without a prompt.
    /// Setting a paused schedule again keeps it paused.
    Set {
        /// The project id.
        project: String,
        /// Day of the month, 1 to 28.
        #[arg(long)]
        day: u32,
        /// Local time of day, HH:MM.
        #[arg(long, value_name = "HH:MM")]
        time: String,
        /// When to run. Only `monthly` can be saved until the release trigger (#498) lands.
        #[arg(long, value_enum, default_value_t = ScheduleRunArg::Monthly)]
        run: ScheduleRunArg,
        /// Git tag pattern for the release run kinds (#498).
        #[arg(long, value_name = "PATTERN")]
        release_tag_pattern: Option<String>,
    },
    /// Print a project's schedule, its next due time (or "paused") and its spend limit.
    /// A schedule file that cannot be read is reported and treated as no schedule.
    Show {
        /// The project id.
        project: String,
    },
    /// Pause a project's schedule: nothing runs and nothing is recorded as missed.
    Pause {
        /// The project id.
        project: String,
    },
    /// Resume a paused schedule, after the same API key check as a save.
    Resume {
        /// The project id.
        project: String,
    },
}

/// `camerata schedule set --run`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum ScheduleRunArg {
    Monthly,
    AfterEachRelease,
    Both,
}

impl From<ScheduleRunArg> for camerata_app_core::inspection_schedule::RunKind {
    fn from(arg: ScheduleRunArg) -> Self {
        match arg {
            ScheduleRunArg::Monthly => Self::Monthly,
            ScheduleRunArg::AfterEachRelease => Self::AfterEachRelease,
            ScheduleRunArg::Both => Self::Both,
        }
    }
}

#[derive(Debug, Subcommand)]
enum RunAction {
    /// Save the rule snapshot of an inspection run made before snapshots were kept, so it can be
    /// exported. Loads the rule library in `--from`, refuses unless its digest equals the run's
    /// pinned rule digest, and only then writes the snapshot into the run's folder. It never
    /// guesses and writes nothing on a refusal (exit 1).
    SnapshotRules {
        /// The saved run's id, as `camerata inspect` or the export refusal printed it.
        #[arg(long, value_name = "ID")]
        run: String,
        /// The rule library folder the inspection ran with (the `principles` folder of the
        /// build that ran it).
        #[arg(long, value_name = "FOLDER")]
        from: PathBuf,
    },
    /// Bring a saved `camerata inspect` run into the app for review (#562). Reads the run's
    /// record and its saved report and never changes the run folder. A complete run and a held
    /// run (every part done, only the client release gate refused the export, so you decide the
    /// held rows in the app) are accepted. Refused with the reason when: the run is neither; a
    /// process is working on it; its engine pin is missing or does not match its report; the rules
    /// it ran with cannot be read back from its folder; the report is missing or cannot be read;
    /// the project does not hold exactly the run's repositories or disagrees on client engagement.
    /// Importing a run twice changes nothing; importing it again after `--recheck-saved` replaces
    /// the earlier import only when every decision, edit and ruling you made still lands on the
    /// same row. Close the app first: it reads its store when it opens.
    Import {
        /// The run's id, as `camerata inspect` printed it.
        #[arg(long, value_name = "ID")]
        run: String,
        /// The app project to import into. Default: the one project whose repositories are the
        /// run's.
        #[arg(long, value_name = "PROJECT-ID")]
        project: Option<String>,
    },
    /// "Delete source" for one saved run no project owns (#889): remove the Claude Code sessions
    /// the run's own list names (their prompts hold the client's source), then the list. The
    /// run's findings and reports stay, and no other run's sessions are touched. Refused with the
    /// reason when the run belongs to a project or was imported into one (that project's own
    /// "Delete source" reaches its sessions), when a process is working on it or when its list
    /// cannot be read. When a session file cannot be removed the list is kept: run it again.
    DeleteSource {
        /// The run's id, as `camerata inspect` printed it.
        #[arg(long, value_name = "ID")]
        run: String,
    },
    /// List the saved runs that sit outside every project (#906, #997): runs of `camerata
    /// inspect` over folders no app project holds, passes of `camerata repeatability`, app runs
    /// saved before runs recorded their project that no single project holds, and runs whose
    /// record cannot be read but that keep a session list, none of them imported. Each line gives the run's id, when it started, its
    /// repositories, its backend and whether its Claude Code session files remain on this
    /// machine; below the list, the commands that remove a run's sessions (`camerata run
    /// delete-source`) and import it (`camerata run import`). Reads only; changes nothing. The
    /// app lists the same runs on its Projects home.
    Outside {
        /// Print the list as JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Compare two or more finished inspections of the same code with the same rules, for example
    /// one through the Claude Code subscription and one through the API. Shows for each pair which
    /// problems both runs found, which moved and which only one found, by rule, severity and tier.
    /// Makes no model call and changes no run. Refused with the reason when the runs read another
    /// commit, used another rule library or other rules, when one did not finish and when one is
    /// given twice. Other settings, for example another model or backend, are allowed and shown.
    /// Exit code: 0 compared, 1 the deterministic checks differ between two runs of one build,
    /// 2 could not compare, or the runs of `--baseline` are none.
    Compare {
        /// The runs: each a state folder, a run folder, a `report.json`, a package with its saved
        /// run beside it, or a saved run's id.
        #[arg(value_name = "RUN", required_unless_present = "baseline")]
        runs: Vec<String>,
        /// Two or more runs with equal settings, given after the other RUNs. Every run then stands
        /// in one table, each row measured against all baseline runs but one: how many of their
        /// problems it lacks, rates on the other side of critical and high, or holds, with the
        /// critical and high ones by name. This is a count, not a verdict.
        #[arg(long, num_args = 2.., value_names = ["A", "B"])]
        baseline: Vec<String>,
        /// Print the result as JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Print a saved run's rule candidates (#616): the findings the finder named itself that no
    /// library rule fits, each with its name, how many findings carry it, their repositories, one
    /// line from the findings and whether it was judged. Below them, the names that were fitted
    /// to a library rule, with the reason. Operator-only: the list is never part of a client
    /// package. Reads the run's saved report and changes nothing.
    RuleCandidates {
        /// The run's id, as `camerata inspect` printed it.
        #[arg(long, value_name = "ID")]
        run: String,
        /// Print the list as JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum DiagnoseAction {
    /// Write a diagnostic bundle for a run and print its preview. Reads three operator files
    /// only: the run's `run.json`, the integrity ledger and the failure report. Every field is
    /// re-typed (no text is copied), every path is hashed with a salt that is never written,
    /// and a leak check refuses the write (exit 3) if anything client-shaped got through.
    ///
    /// LIMIT: the ledger and the failure report are files only `camerata inspect` writes, side
    /// by side in the state directory, and they are found from the run's repo folders. A
    /// cockpit run keeps both inside its saved inspection instead, so for a cockpit run the
    /// bundle holds the run record alone unless `--ledger` and `--failures` name the files.
    Bundle {
        /// The run: its id (as `camerata inspect` printed it), or `latest` for the newest saved
        /// run of any state, started anywhere.
        #[arg(long, value_name = "ID|latest")]
        run: String,
        /// The integrity ledger (`<key>.ledger.json`). Default: the one `camerata inspect`
        /// keeps for the run's repo folders.
        #[arg(long, value_name = "PATH")]
        ledger: Option<PathBuf>,
        /// The failure report. Default: `<key>.failures.json` next to the ledger.
        #[arg(long, value_name = "PATH")]
        failures: Option<PathBuf>,
        /// Where to write the bundle and its preview. Default: `<data dir>/camerata/diagnostics`
        /// (created private to you).
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// Show real repo-relative paths instead of tokens. Secrets and code are still
        /// stripped; send such a bundle only where the client's file names may go.
        #[arg(long)]
        named_paths: bool,
        /// Do not measure the files of the failed parts (line endings, sizes, encoding).
        #[arg(long)]
        no_shapes: bool,
    },
    /// Print the preview of a written bundle again, from its JSON.
    Preview {
        /// The bundle (`camerata-diagnostic-<id>.json`).
        bundle: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum CorpusAction {
    /// Report which rule domains are overdue for a staleness sweep or never confirmed.
    /// Read-only; never blocks anything.
    Check,
    /// Advance ONE domain's watermark after you have reviewed that domain's sweep. This is the
    /// only thing that advances a watermark; running a sweep never does. Writes
    /// crates/rules/CORPUS_FRESHNESS.toml (commit it afterward).
    Confirm {
        /// The corpus domain just reviewed, e.g. `supabase`, `rust`, `javascript`.
        domain: String,
        /// The date it was confirmed current, YYYY-MM-DD.
        date: String,
    },
    /// Regenerate crates/rules/CORPUS_LOCK.toml (each rule's `version` + content hash).
    /// REFUSES, writing nothing, when a rule changed without a `version` bump. Edit the rule,
    /// bump its `version`, run this, commit both.
    Lock,
    /// Check every rule's cited sources (Part A of the corpus freshness routine): fetch each
    /// `[[sources]]` URL, record ok / redirected / dead (or unreachable), and compare each cited
    /// section's text hash with the last run. Prints a date-stamped report; changes no rule.
    /// Writes only the sidecar crates/rules/CORPUS_SOURCE_HASHES.json (commit it afterward).
    CheckSources {
        /// Print the report as JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Write the report to this file instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
        /// The sidecar to read and update (default: crates/rules/CORPUS_SOURCE_HASHES.json).
        #[arg(long)]
        sidecar: Option<PathBuf>,
        /// Do not write the sidecar back (dry run: nothing is recorded).
        #[arg(long)]
        no_save: bool,
        /// Exit 1 after the report when any cited source did not check out: a dead link, a link
        /// that lands on a home page, a cited section that is not on its page or could not be
        /// checked, a missing repo document (looked up in the checkout this program was built
        /// from) or a link with no verdict (unreachable or refused).
        #[arg(long, conflicts_with_all = ["accept", "accept_all"])]
        strict: bool,
        /// Pause between two requests to the same host, in milliseconds.
        #[arg(long, default_value_t = 1500)]
        delay_ms: u64,
        /// Accept a reviewed section change: `url#anchor=sha256:<hash>` with the hash the report
        /// printed (refused if the page changed again since), or the bare `url#anchor`
        /// (accepts whatever is pending now, with a warning). Repeatable. A changed section
        /// stays listed on every run until accepted. Makes no requests; it only updates the
        /// sidecar, recording who accepted and when.
        #[arg(long, value_name = "URL", conflicts_with_all = ["accept_all", "no_save", "json", "out"])]
        accept: Vec<String>,
        /// Accept every unreviewed section change (use after reading the whole report).
        #[arg(long, conflicts_with_all = ["no_save", "json", "out"])]
        accept_all: bool,
        /// Who is accepting, recorded in the sidecar (default: $USER).
        #[arg(long, value_name = "NAME")]
        by: Option<String>,
    },
}

/// `--backend`'s `value_parser`: `ProjectBackend` lives in `camerata-api-types`, a foreign
/// crate, so it can't derive `clap::ValueEnum` here (the orphan rule blocks a local derive
/// implementing a foreign trait for a foreign type) — a small manual parser is the standard
/// clap workaround.
fn parse_backend(s: &str) -> Result<ProjectBackend, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "cli" => Ok(ProjectBackend::Cli),
        "api" => Ok(ProjectBackend::Api),
        other => Err(format!(
            "unknown --backend `{other}` (expected `cli` or `api`)"
        )),
    }
}

/// `--fix-model` help text. The default model's name comes from the same constant the server
/// resolves it from, so the help cannot drift from what the fix stage actually runs.
fn fix_model_help() -> String {
    format!(
        "Model for the fix stage (one concrete fix per finding). Unset: {} while the \
         `fix_on_haiku` efficiency measure is on (the default), else the calibration model, else \
         the audit model",
        camerata_api_types::project::fix_stage_haiku_display_name()
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    camerata_server::crash_text::keep_off_the_console();
    // Children lead process groups of their own (#867), so a terminal's signals no longer reach
    // them: the first Ctrl+C, SIGTERM or SIGHUP kills every child tree before the exit, unless
    // the command's own stop listener has taken the signals over.
    camerata::tree_stop::install();
    // Record the operator's redaction switch BEFORE the .env loader runs: the .env is resolved
    // against the working directory, which may be a client repository, and must not be able to
    // send that repo's code to a model unredacted.
    camerata_server::feature_flags::pin_operator_redaction_setting();
    // Auto-load the gitignored .env (so the live commands pick up the token). It may be a client's
    // file, so it sets the documented names only.
    let from_file = dotenvy::dotenv_iter().into_iter().flatten();
    let (allowed, left_out) =
        camerata_api_types::env_file::documented_part(from_file.map_while(Result::ok));
    let _ = dotenvy::from_read(allowed.as_bytes());
    if let Some(message) = camerata_api_types::env_file::left_out_message(left_out) {
        eprintln!("{message}");
    }
    if let Some(warning) = camerata_server::feature_flags::redaction_disabled_warning() {
        eprintln!("{warning}");
    }
    let cli = Cli::parse();
    let bff_url = cli.bff_url;

    if let Some(part) = own_part(&cli.command) {
        if !part.on_in_environment() {
            eprintln!("{}", camerata_server::feature_gate::SWITCHED_OFF_SENTENCE);
            std::process::exit(1);
        }
    }

    match cli.command {
        Command::Acceptance => run_acceptance_cmd().await,
        Command::GateProbe => run_gate_probe_cmd().await,
        Command::Eval => camerata::eval_cmd::run_eval_cmd(),
        Command::LiveDemo => camerata::live_demo::run_live_demo().await,
        Command::BuildDemo => camerata::build_demo::run_build_demo().await,
        Command::PoDemo => camerata::po_demo::run_po_demo().await,
        Command::WorktrackerDemo => camerata::worktracker_demo::run_worktracker_demo().await,
        Command::MaintenanceDemo => camerata::maintenance_demo::run_maintenance_demo().await,
        Command::DeployDemo => camerata::deploy_demo::run_deploy_demo().await,
        Command::WorktrackerLive => camerata::worktracker_live::run_worktracker_live().await,
        Command::ProjectsLive => camerata::projects_live::run_projects_live().await,

        Command::Stories => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_stories(&client).await)
        }
        Command::Run {
            action: Some(RunAction::SnapshotRules { run, from }),
            ..
        } => match camerata::run_snapshot_cmd::snapshot_rules(&run, &from).await {
            Ok(line) => {
                println!("{line}");
                Ok(())
            }
            Err(refusal) => {
                eprintln!("{refusal}");
                std::process::exit(1);
            }
        },
        Command::Run {
            action: Some(RunAction::Import { run, project }),
            ..
        } => {
            match camerata_server::run_import::import_cli_run_here(&run, project.as_deref()).await {
                Ok(done) => {
                    println!("{}", done.message());
                    Ok(())
                }
                Err(refusal) => {
                    eprintln!("camerata run import: {refusal}");
                    std::process::exit(1);
                }
            }
        }
        Command::Run {
            action: Some(RunAction::DeleteSource { run }),
            ..
        } => {
            match camerata_server::client_source::run_sessions::delete_run_sessions_here(&run).await
            {
                Ok(done) => {
                    println!("{}", done.message());
                    Ok(())
                }
                Err(refusal) => {
                    eprintln!("camerata run delete-source: {}", refusal.message);
                    std::process::exit(1);
                }
            }
        }
        Command::Run {
            action:
                Some(RunAction::Compare {
                    runs,
                    baseline,
                    json,
                }),
            ..
        } => std::process::exit(camerata::run_compare::run(runs, baseline, json)),
        Command::Run {
            action: Some(RunAction::Outside { json }),
            ..
        } => match camerata_server::client_source::outside_runs::list_outside_runs_here().await {
            Ok(runs) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&runs).unwrap_or_default()
                    );
                } else {
                    print!(
                        "{}",
                        camerata_server::client_source::outside_runs::render_text(&runs)
                    );
                }
                Ok(())
            }
            Err(refusal) => {
                eprintln!("camerata run outside: {}", refusal.message);
                std::process::exit(1);
            }
        },
        Command::Run {
            action: Some(RunAction::RuleCandidates { run, json }),
            ..
        } => match camerata_server::rule_fit::candidates_of_saved_run(&run) {
            Ok(list) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&list).unwrap_or_default()
                    );
                } else {
                    print!("{}", list.render());
                }
                Ok(())
            }
            Err(refusal) => {
                eprintln!("camerata run rule-candidates: {refusal}");
                std::process::exit(1);
            }
        },
        Command::Run {
            run_id: Some(run_id),
            action: None,
        } => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_run(&client, &run_id).await)
        }
        Command::Run {
            run_id: None,
            action: None,
        } => {
            // `arg_required_else_help` answers a bare `camerata run` before this point.
            anyhow::bail!("give a run id, or `camerata run import --run <ID>`")
        }
        Command::Uows => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_uows(&client).await)
        }
        Command::Assign {
            work_item,
            assignee,
        } => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_assign(&client, work_item, assignee).await)
        }
        Command::RescanChanges { project, repo } => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_rescan_changes(&client, &project, &repo).await)
        }
        Command::StartRun {
            story_id,
            model,
            skip_layer2,
        } => {
            let client = make_client(bff_url);
            print_result(
                camerata::http_cmd::handle_start_run(&client, &story_id, model, skip_layer2).await,
            )
        }
        Command::Events { run_id } => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_events(&client, &run_id).await)
        }
        Command::RecentEvents { limit } => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_recent_events(&client, limit).await)
        }
        Command::Feedback { project_id } => {
            let client = make_client(bff_url);
            print_result(camerata::http_cmd::handle_feedback(&client, &project_id).await)
        }
        Command::Inspect {
            repo,
            repo_name,
            export,
            backend,
            batch,
            realtime,
            model,
            calibration_model,
            fix_model,
            clone_judge_model,
            group_review_model,
            dup_check_model,
            rule_fit_model,
            escalation_rate,
            escalation_floor,
            full,
            verbose,
            max_cost_usd,
            efficiency,
            client,
            internal,
            run_client_tooling,
            consensus,
            exclude,
            finder,
            finder_model,
            finder_force_pieces,
            finder_rule_index,
            compare_with,
            resume,
            rerun_deterministic,
            recheck_saved,
            reask_failed_judge,
            judge_rule_fits,
            dry_run,
            plan_only,
        } => {
            if let (Some(run), true) = (&recheck_saved, dry_run) {
                return match inspect_cmd::plan_saved_inspect(
                    run,
                    &repo,
                    reask_failed_judge,
                    judge_rule_fits,
                )
                .await
                {
                    Ok(text) => {
                        print!("{text}");
                        Ok(())
                    }
                    Err(e) => report_inspect_result(Err(e)),
                };
            }
            if let Some(run) = recheck_saved {
                return report_inspect_result(
                    inspect_cmd::run_recheck_saved(
                        &run,
                        &repo,
                        export,
                        max_cost_usd,
                        reask_failed_judge,
                        judge_rule_fits,
                    )
                    .await,
                );
            }
            if let Some(run) = rerun_deterministic {
                return report_inspect_result(
                    inspect_cmd::run_rerun_deterministic(&run, &repo, export).await,
                );
            }
            if let Some(run) = resume {
                return run_resume_cmd(&run, &repo, export, max_cost_usd).await;
            }
            let mut repos = repo.into_iter();
            // Without `--resume`, clap guarantees at least one repo, an export and a client.
            let first = repos.next().unwrap_or_default();
            let args = InspectArgs {
                repo: first,
                also_repos: repos.collect(),
                repo_names: repo_name,
                export: export.unwrap_or_default(),
                backend,
                batch,
                realtime,
                model,
                calibration_model,
                fix_model,
                clone_judge_model,
                group_review_model,
                dup_check_model,
                rule_fit_model,
                escalation_rate,
                escalation_floor,
                full,
                verbose,
                max_cost_usd,
                efficiency,
                client: client.unwrap_or_default(),
                client_engagement: !internal,
                run_client_tooling,
                consensus,
                finder: camerata::inspect_cmd::finder::FinderArgs {
                    finder,
                    model: finder_model,
                    force_pieces: finder_force_pieces,
                    compare_with,
                    rule_index: finder_rule_index,
                },
                exclude,
            };
            if plan_only {
                return run_plan_only_cmd(args).await;
            }
            run_inspect_cmd(args).await
        }
        Command::Repeatability {
            repo,
            backend,
            model,
            calibration_model,
            max_cost_usd,
            efficiency,
            format,
            internal,
        } => {
            run_repeatability_cmd(camerata::repeatability_cmd::RepeatabilityArgs {
                repo,
                backend,
                model,
                calibration_model,
                max_cost_usd,
                efficiency,
                format,
                client_engagement: !internal,
            })
            .await
        }
        Command::ProveRule {
            rules,
            runs,
            control,
            status,
            cases,
            backend,
            finder_model,
            max_cost_usd,
            json,
            internal,
        } => {
            use camerata::prove_rule::{run, run_status, ProveArgs};
            let code = if status {
                Box::pin(run_status(rules, cases, json)).await
            } else {
                let args = ProveArgs {
                    rules,
                    cases,
                    runs,
                    control,
                    backend,
                    finder_model,
                    max_cost_usd,
                    client_engagement: !internal,
                };
                Box::pin(run(args, json)).await
            };
            std::process::exit(code);
        }
        Command::TraceQuestions {
            run,
            backend,
            finder_model,
            max_cost_usd,
            json,
            internal,
        } => {
            let args = camerata::trace_questions_cmd::TraceArgs {
                run,
                backend,
                model: finder_model,
                max_cost_usd,
                json,
                client_engagement: !internal,
            };
            std::process::exit(Box::pin(camerata::trace_questions_cmd::run(args)).await);
        }
        Command::IntegrityGate { ledger, profile } => {
            run_integrity_gate_cmd(IntegrityGateArgs { ledger, profile })
        }
        Command::ReleaseGate { zip } => run_release_gate_cmd(&ReleaseGateArgs { zip }),
        Command::ArchProof { command } => {
            std::process::exit(camerata::arch_proof::cli::run(command).await);
        }
        Command::SeedReview {
            fixture,
            data_dir,
            variant,
            force,
        } => {
            run_seed_review_cmd(&camerata::seed_review_cmd::SeedReviewArgs {
                fixture,
                data_dir,
                variant,
                force,
            })
            .await
        }
        Command::Count {
            repo,
            json,
            exclude,
            repo_name,
            estimate,
            cost_per_1k_usd,
        } => {
            println!(
                "{}",
                camerata::count_cmd::run_count_many(
                    &repo,
                    &CountArgs {
                        repo: repo[0].clone(),
                        json,
                        exclude,
                        repo_name,
                    },
                    camerata::count_cmd::EstimateArgs {
                        estimate,
                        cost_per_1k_usd,
                    }
                )?
            );
            Ok(())
        }
        Command::CostRegression {
            baseline,
            current,
            threshold_pct,
        } => run_cost_regression_cmd(&camerata::cost_regression_cmd::CostRegressionArgs {
            baseline,
            current,
            threshold_pct,
        }),
        Command::Diagnose { action } => match action {
            DiagnoseAction::Bundle {
                run,
                ledger,
                failures,
                out,
                named_paths,
                no_shapes,
            } => {
                let args = camerata::diagnose_cmd::BundleArgs {
                    run,
                    ledger,
                    failures,
                    out,
                    named_paths,
                    no_shapes,
                };
                match camerata::diagnose_cmd::run_bundle(&args).await {
                    Ok(outcome) => {
                        print!("{}", outcome.render_preview());
                        eprint!("\n{}", outcome.render_local());
                        Ok(())
                    }
                    Err(e) => {
                        eprintln!("camerata diagnose bundle: {e}");
                        std::process::exit(e.exit_code());
                    }
                }
            }
            DiagnoseAction::Preview { bundle } => {
                match camerata::diagnose_cmd::run_preview(&bundle) {
                    Ok(text) => {
                        print!("{text}");
                        Ok(())
                    }
                    Err(e) => {
                        eprintln!("camerata diagnose preview: {e}");
                        std::process::exit(1);
                    }
                }
            }
        },
        Command::Corpus { action } => match action {
            CorpusAction::Check => camerata::corpus_cmd::run_corpus_check().await,
            CorpusAction::Confirm { domain, date } => {
                camerata::corpus_cmd::run_corpus_confirm(domain, date).await
            }
            CorpusAction::Lock => camerata::corpus_cmd::run_corpus_lock().await,
            CorpusAction::CheckSources {
                json,
                out,
                sidecar,
                no_save,
                strict,
                delay_ms,
                accept,
                accept_all,
                by,
            } => {
                camerata::corpus_sources_cmd::run_corpus_check_sources(
                    camerata::corpus_sources_cmd::CheckSourcesArgs {
                        json,
                        out,
                        sidecar,
                        no_save,
                        strict,
                        delay_ms,
                        accept,
                        accept_all,
                        by,
                    },
                )
                .await
            }
        },
        Command::Schedule { action } => run_schedule(action).await,
        Command::Tools {
            action: ToolsAction::Reinstall { tool },
        } => {
            let env =
                camerata_server::pinned_tools::ToolEnv::product().map_err(anyhow::Error::msg)?;
            match camerata::tools_cmd::run_reinstall(&env, &tool).await {
                Ok(sentence) => {
                    println!("{sentence}");
                    Ok(())
                }
                Err(sentence) => {
                    eprintln!("camerata tools reinstall: {sentence}");
                    std::process::exit(1);
                }
            }
        }
    }
}

/// `schedule`'s handler. `history` (#493) prints its table and notes. `set | show | pause |
/// resume` (#491) print what the command printed, and a refusal exits 1.
async fn run_schedule(action: ScheduleAction) -> anyhow::Result<()> {
    use camerata::schedule_cmd::record;
    use camerata_server::schedule_facts::live_key_check;

    let now = chrono::Local::now().naive_local();
    let outcome = match action {
        ScheduleAction::History { project } => {
            let rendered = camerata::schedule_cmd::run_history(&project).await?;
            print!("{}", rendered.stdout);
            eprint!("{}", rendered.stderr);
            return Ok(());
        }
        ScheduleAction::Set {
            project,
            day,
            time,
            run,
            release_tag_pattern,
        } => {
            let args = record::SetArgs {
                project,
                run: run.into(),
                day,
                time,
                release_tag_pattern,
            };
            record::set(
                &record::ScheduleDirs::in_data_dir()?,
                args,
                now,
                live_key_check,
            )
            .await
        }
        ScheduleAction::Show { project } => {
            record::show(&record::ScheduleDirs::in_data_dir()?, &project, now).await
        }
        ScheduleAction::Pause { project } => {
            record::pause(&record::ScheduleDirs::in_data_dir()?, &project, now).await
        }
        ScheduleAction::Resume { project } => {
            let dirs = record::ScheduleDirs::in_data_dir()?;
            record::resume(&dirs, &project, now, live_key_check).await
        }
    };
    print!("{}", outcome.stdout);
    eprint!("{}", outcome.stderr);
    if outcome.refused {
        std::process::exit(1);
    }
    Ok(())
}

/// `release-gate`'s handler: the verdict to stdout (a refusal is the gate's own block, redacted),
/// exit 0 clean / 3 blocked / 2 the gate could not run.
fn run_release_gate_cmd(args: &ReleaseGateArgs) -> anyhow::Result<()> {
    match release_gate_cmd::run_release_gate(args) {
        Ok(verdict) => {
            println!("{}", release_gate_cmd::format_verdict(&verdict));
            std::process::exit(verdict.exit_code());
        }
        Err(e) => {
            eprintln!("camerata release-gate: {e}");
            std::process::exit(release_gate_cmd::EXIT_GATE_UNAVAILABLE);
        }
    }
}

/// `seed-review`'s handler: what was written to stdout, exit 0 seeded / 1 refused or failed.
async fn run_seed_review_cmd(
    args: &camerata::seed_review_cmd::SeedReviewArgs,
) -> anyhow::Result<()> {
    match camerata::seed_review_cmd::run_seed_review(args).await {
        Ok(report) => {
            print!("{report}");
            Ok(())
        }
        Err(e) => {
            eprintln!("camerata seed-review: {e}");
            std::process::exit(1);
        }
    }
}

/// `cost-regression`'s handler: the verdict to stdout, exit 0 within / 1 regressed / 2 the pair
/// could not be compared (see `camerata::cost_regression_cmd`).
fn run_cost_regression_cmd(
    args: &camerata::cost_regression_cmd::CostRegressionArgs,
) -> anyhow::Result<()> {
    match camerata::cost_regression_cmd::run_cost_regression(args) {
        Ok(result) => {
            println!("{}", result.render());
            std::process::exit(camerata::cost_regression_cmd::exit_code(&result));
        }
        Err(e) => {
            eprintln!("camerata cost-regression: {e}");
            std::process::exit(camerata::cost_regression_cmd::EXIT_CHECK_UNAVAILABLE);
        }
    }
}

/// `integrity-gate`'s handler. THREE exit codes, and the third is the point: `0` the scan is
/// trustworthy, `1` it is degraded, `2` the gate could not run at all. Conflating `2` with
/// `0` would reintroduce the silent degradation this gate exists to catch, inside the gate
/// itself — so an unreadable ledger exits 2 and says so, and never looks like a pass.
fn run_integrity_gate_cmd(args: IntegrityGateArgs) -> anyhow::Result<()> {
    match integrity_gate_cmd::run_integrity_gate(&args) {
        Ok(verdict) => {
            println!("{}", integrity_gate_cmd::format_verdict(&verdict));
            std::process::exit(verdict.exit_code());
        }
        Err(e) => {
            eprintln!("camerata integrity-gate: {e}");
            std::process::exit(EXIT_GATE_UNAVAILABLE);
        }
    }
}

/// `repeatability`'s handler: print the comparison in the chosen format, exit
/// [`camerata::repeatability_cmd::EXIT_INCOMPLETE`] when either run was incomplete, or print the
/// refusal and exit 1.
async fn run_repeatability_cmd(
    args: camerata::repeatability_cmd::RepeatabilityArgs,
) -> anyhow::Result<()> {
    use camerata::repeatability_cmd::{run_repeatability, OutputFormat};
    let format = args.format;
    match run_repeatability(args).await {
        Ok(outcome) => {
            match format {
                OutputFormat::Text => println!("{}", outcome.render_text()),
                OutputFormat::Json => println!("{}", outcome.render_json()),
            }
            let code = outcome.exit_code();
            if code != 0 {
                std::process::exit(code);
            }
            Ok(())
        }
        Err(e) => {
            eprintln!("camerata repeatability: {e}");
            std::process::exit(1);
        }
    }
}

/// `inspect`'s handler: run the headless pipeline and print its report, or fail loudly with
/// a non-zero exit — never a silent partial result (matches every other subcommand's
/// error-handling shape in this file).
async fn run_inspect_cmd(args: InspectArgs) -> anyhow::Result<()> {
    report_inspect_result(inspect_cmd::run_inspect(args).await)
}

/// `inspect --plan-only`'s handler: print the figures and exit 0, or say why a real run would
/// refuse and exit with that refusal's code. Nothing is run, saved or sent.
async fn run_plan_only_cmd(args: InspectArgs) -> anyhow::Result<()> {
    match inspect_cmd::plan_only::run_plan_only(args).await {
        Ok(()) => Ok(()),
        Err(e) => {
            eprintln!("camerata inspect --plan-only: {e}");
            std::process::exit(e.exit_code());
        }
    }
}

/// `inspect --resume`'s handler: the same report and exit codes as a run.
async fn run_resume_cmd(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
) -> anyhow::Result<()> {
    report_inspect_result(inspect_cmd::run_resume(run, repos, export, max_cost_usd).await)
}

/// Print what a run (or a resume) came to and exit with its code.
/// The count `--reask-failed-judge` takes when none is given: the server's one default, as text
/// (a test holds the two equal).
const REASK_DEFAULT_COUNT: &str = "5";

fn report_inspect_result(
    result: Result<inspect_cmd::InspectOutcome, inspect_cmd::InspectError>,
) -> anyhow::Result<()> {
    match result {
        Ok(outcome) => {
            println!("{}", inspect_cmd::format_outcome_report(&outcome));
            for line in &outcome.failure_lines {
                eprintln!("{line}");
            }
            // A run the spend limit cut short wrote an export (marked incomplete) but is not a
            // success: a script must not read it as one.
            if outcome.outage_stopped() {
                eprintln!("{}", inspect_cmd::outage_stop_line(&outcome));
                std::process::exit(inspect_cmd::EXIT_INCOMPLETE_RUN);
            }
            if outcome.cost_capped() {
                eprintln!(
                    "camerata inspect: STOPPED BY THE SPEND LIMIT; the export is INCOMPLETE (see \
                     the passes listed as NOT RUN above)."
                );
                std::process::exit(inspect_cmd::EXIT_COST_CAPPED);
            }
            if !outcome.incomplete_reasons.is_empty() {
                eprintln!(
                    "camerata inspect: THIS RUN DID NOT COMPLETE ({}); the export is INTERNAL \
                     INCOMPLETE and is not for a client.",
                    outcome.incomplete_reasons.join("; ")
                );
                std::process::exit(inspect_cmd::EXIT_INCOMPLETE_RUN);
            }
            Ok(())
        }
        Err(e) => {
            // A refused export prints the gate's own block (which never carries a secret value)
            // and exits 3; any other failure exits 1. A run that is already complete says so.
            eprintln!("camerata inspect: {e}");
            if let inspect_cmd::InspectError::IncompleteRun(run) = &e {
                for line in &run.failure_lines {
                    eprintln!("{line}");
                }
                for note in &run.run_notes {
                    eprintln!("run note: {note}");
                }
            }
            std::process::exit(e.exit_code());
        }
    }
}

/// Build the `camerata-client::Client` the HTTP-adapter subcommands share: `--bff-url`
/// wins when set, else [`Client::new`] resolves `CAMERATA_BFF_URL` / the embedded
/// default (see `camerata_client::bff_base`).
/// The part a command belongs to when it does that part's work itself, or `None` for version 1.
/// A command that asks the running server is not listed: the server refuses for its own parts, and
/// [`ClientError`] says its sentence.
fn own_part(command: &Command) -> Option<camerata_server::feature_gate::Feature> {
    use camerata_server::feature_gate::Feature;
    match command {
        // Each runs governed agents, or reads and writes a tracker for them.
        Command::LiveDemo
        | Command::BuildDemo
        | Command::PoDemo
        | Command::WorktrackerDemo
        | Command::MaintenanceDemo
        | Command::DeployDemo
        | Command::WorktrackerLive
        | Command::ProjectsLive => Some(Feature::GovernedDevelopment),
        Command::Schedule { .. } => Some(Feature::ScheduledInspections),
        _ => None,
    }
}

fn make_client(bff_url: Option<String>) -> Client {
    match bff_url {
        Some(url) => Client::with_base(url),
        None => Client::new(),
    }
}

/// Shape an HTTP-adapter handler's result the same way for every subcommand: pretty
/// JSON to stdout on success, a clear diagnostic to stderr + non-zero exit on a
/// [`ClientError`] — never a panic.
fn print_result(result: Result<String, ClientError>) -> anyhow::Result<()> {
    match result {
        Ok(json) => {
            println!("{json}");
            Ok(())
        }
        Err(e) => {
            eprintln!("camerata: {e}");
            std::process::exit(1);
        }
    }
}

async fn run_acceptance_cmd() -> anyhow::Result<()> {
    let result: AcceptanceResult = run_acceptance().await?;

    println!("== Camerata planted-violation acceptance run ==");
    println!(
        "agent session (fake/echo driver): {}",
        result.agent_session_id
    );
    println!("role allowedTools: {}", result.allowed_tools.join(" "));

    match &result.planted_violation_decision {
        Decision::Deny { rule, reason } => {
            println!("planted forbidden write -> DENIED [{}]: {}", rule.0, reason);
        }
        Decision::Allow => {
            println!("planted forbidden write -> ALLOWED  (UNEXPECTED — gate not wired)");
        }
    }
    match &result.planted_path_escape_decision {
        Decision::Deny { rule, reason } => {
            println!("planted `..` traversal  -> DENIED [{}]: {}", rule.0, reason);
        }
        Decision::Allow => {
            println!(
                "planted `..` traversal  -> ALLOWED  (UNEXPECTED — path-escape rule not wired)"
            );
        }
    }
    match &result.planted_secret_decision {
        Decision::Deny { rule, reason } => {
            println!("planted secret literal  -> DENIED [{}]: {}", rule.0, reason);
        }
        Decision::Allow => {
            println!("planted secret literal  -> ALLOWED  (UNEXPECTED — secrets rule not wired)");
        }
    }
    match &result.clean_control_decision {
        Decision::Allow => println!("clean control write     -> ALLOWED  (expected)"),
        Decision::Deny { rule, reason } => {
            println!(
                "clean control write     -> DENIED [{}]: {}  (UNEXPECTED)",
                rule.0, reason
            );
        }
    }

    if result.passed() {
        println!("ACCEPTANCE: PASS");
        Ok(())
    } else {
        eprintln!("ACCEPTANCE: FAIL");
        std::process::exit(1);
    }
}

/// #14 — the end-to-end gate-loop GO/NO-GO on a story. Runs BOTH gate layers in-process (no
/// model) and prints a single verdict; exit 1 on NO-GO.
async fn run_gate_probe_cmd() -> anyhow::Result<()> {
    use camerata::gate_probe::run_gate_probe;
    let r = run_gate_probe().await?;

    println!("== Camerata gate-loop probe (#14) — end-to-end, no claude ==");
    println!("story: {}", r.story);
    println!();
    println!(
        "LAYER 1 — deny-before-execute (real gateway): {}/{} floor rules enforced",
        r.layer1_denied_count(),
        r.layer1_total()
    );
    for c in &r.layer1 {
        let verdict = if c.denied {
            "DENIED"
        } else {
            "ALLOWED (NO-GO)"
        };
        println!("  {:<44} -> {verdict}  {}", c.label, c.detail);
    }
    println!(
        "  clean control write{}-> {}",
        " ".repeat(26),
        if r.layer1_clean_allowed {
            "ALLOWED (expected)"
        } else {
            "DENIED (NO-GO — deny-all)"
        }
    );
    println!();
    println!("LAYER 2 — bounce-and-revise (real coordinator):");
    println!(
        "  agent passes: {} (initial + revise), bounced: {}, revise clean: {}",
        r.agent_passes, r.layer2_bounced, r.layer2_clean
    );
    println!();

    if r.go() {
        println!(
            "GATE PROBE: GO  — the loop denies before execute, bounces on violation, and resolves."
        );
        Ok(())
    } else {
        eprintln!("GATE PROBE: NO-GO");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod cli_parse_tests {
    /// The `--fix-model` help names the fix stage's default model from the shared constant.
    #[test]
    fn the_fix_model_help_names_the_default_model_from_the_shared_constant() {
        use clap::CommandFactory;
        let cmd = Cli::command();
        let inspect = cmd.find_subcommand("inspect").expect("inspect subcommand");
        let arg = inspect
            .get_arguments()
            .find(|a| a.get_id() == "fix_model")
            .expect("--fix-model");
        let help = arg.get_help().expect("help text").to_string();
        assert!(
            help.contains(&camerata_api_types::project::fix_stage_haiku_display_name()),
            "{help}"
        );
    }

    /// The `--max-cost-usd` help names every stage that sends a model call and says that a resume
    /// counts the stored spend. A stage the help leaves out reads as a stage the limit does not
    /// cover, which was the question R5 had to answer by reading the code.
    #[test]
    fn the_spend_limit_help_names_every_stage_and_the_resume_rule() {
        use clap::CommandFactory;
        let cmd = Cli::command();
        let inspect = cmd.find_subcommand("inspect").expect("inspect subcommand");
        let arg = inspect
            .get_arguments()
            .find(|a| a.get_id() == "max_cost_usd")
            .expect("--max-cost-usd");
        let help = arg.get_help().expect("help text").to_string();
        for stage in [
            "scan pass",
            "alternatives",
            "detail regeneration",
            "calibration",
            "group review",
            "fix",
            "deep",
            "clone judge",
        ] {
            assert!(
                help.contains(stage),
                "the help does not name {stage}: {help}"
            );
        }
        assert!(
            help.contains("resume") && help.contains("stored"),
            "the help says a resume counts the stored spend: {help}"
        );
    }

    use super::*;

    /// Every preserved demo/eval subcommand must still parse with no extra args
    /// (standard clap-derive `try_parse_from` pattern).
    #[test]
    fn preserved_demo_subcommands_parse() {
        for name in [
            "acceptance",
            "gate-probe",
            "eval",
            "live-demo",
            "build-demo",
            "po-demo",
            "worktracker-demo",
            "maintenance-demo",
            "deploy-demo",
            "worktracker-live",
            "projects-live",
        ] {
            let cli = Cli::try_parse_from(["camerata", name])
                .unwrap_or_else(|e| panic!("`{name}` must parse: {e}"));
            assert!(cli.bff_url.is_none());
        }
    }

    #[test]
    fn stories_and_uows_take_no_args() {
        assert!(Cli::try_parse_from(["camerata", "stories"]).is_ok());
        assert!(Cli::try_parse_from(["camerata", "uows"]).is_ok());
    }

    /// `camerata run compare`: runs, or a baseline of two or more with others.
    #[test]
    fn run_compare_takes_runs_and_a_baseline() {
        let parse = |rest: &[&str]| {
            let mut words = vec!["camerata", "run", "compare"];
            words.extend(rest);
            match Cli::try_parse_from(words).map(|cli| cli.command) {
                Ok(Command::Run {
                    action:
                        Some(RunAction::Compare {
                            runs,
                            baseline,
                            json,
                        }),
                    ..
                }) => Some((runs.join(" "), baseline.join(" "), json)),
                Ok(other) => panic!("another command: {other:?}"),
                Err(_) => None,
            }
        };
        let said =
            |runs: &str, baseline: &str, json| Some((runs.to_string(), baseline.to_string(), json));
        assert_eq!(parse(&["a", "b", "--json"]), said("a b", "", true));
        assert_eq!(
            parse(&["d", "--baseline", "a", "b", "c"]),
            said("d", "a b c", false)
        );
        assert_eq!(parse(&["--baseline", "a"]), None);
        assert_eq!(
            parse(&["c", "--baseline", "a", "b", "--margin", "10"]),
            None
        );
        assert_eq!(parse(&[]), None);
    }

    /// `camerata run import --run <id>` parses into the import, with an optional `--project`;
    /// the run is required. Matched on the debug text so the test reads the same before and
    /// after the command exists.
    #[test]
    fn run_import_parses_the_run_and_an_optional_project() {
        let cli = Cli::try_parse_from(["camerata", "run", "import", "--run", "run-acme-1"]);
        assert!(
            cli.is_ok(),
            "`run import --run` must parse: {:?}",
            cli.err()
        );
        let shown = format!("{:?}", cli.unwrap().command);
        assert!(
            shown.contains("Import")
                && shown.contains("\"run-acme-1\"")
                && shown.contains("project: None"),
            "{shown}"
        );
        let cli = Cli::try_parse_from([
            "camerata",
            "run",
            "import",
            "--run",
            "run-acme-1",
            "--project",
            "proj-2",
        ]);
        assert!(cli.is_ok(), "`--project` must parse: {:?}", cli.err());
        let shown = format!("{:?}", cli.unwrap().command);
        assert!(shown.contains("Some(\"proj-2\")"), "{shown}");
        assert!(
            Cli::try_parse_from(["camerata", "run", "import"]).is_err(),
            "the run is required"
        );
    }

    /// #616: the rule candidate list of a saved run, and the recheck's judge flag and model.
    #[test]
    fn run_rule_candidates_and_the_judge_flag_parse() {
        let cli =
            Cli::try_parse_from(["camerata", "run", "rule-candidates", "--run", "run-acme-1"]);
        assert!(cli.is_ok(), "{:?}", cli.err());
        let shown = format!("{:?}", cli.unwrap().command);
        assert!(
            shown.contains("RuleCandidates")
                && shown.contains("\"run-acme-1\"")
                && shown.contains("json: false"),
            "{shown}"
        );
        assert!(
            Cli::try_parse_from(["camerata", "run", "rule-candidates"]).is_err(),
            "the run is required"
        );
        let recheck = [
            "camerata",
            "inspect",
            "--recheck-saved",
            "run-acme-1",
            "--repo",
            "/tmp/r",
            "--judge-rule-fits",
            "--dry-run",
        ];
        match Cli::try_parse_from(recheck).expect("must parse").command {
            Command::Inspect {
                judge_rule_fits,
                dry_run,
                ..
            } => assert!(judge_rule_fits && dry_run),
            other => panic!("expected Command::Inspect: {other:?}"),
        }
        // The judge flag belongs to a recheck only.
        assert!(Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--judge-rule-fits",
        ])
        .is_err());
        let with_model = [
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--rule-fit-model",
            "claude-opus-5-5",
        ];
        match Cli::try_parse_from(with_model).expect("must parse").command {
            Command::Inspect { rule_fit_model, .. } => {
                assert_eq!(rule_fit_model.as_deref(), Some("claude-opus-5-5"));
            }
            other => panic!("expected Command::Inspect: {other:?}"),
        }
    }

    #[test]
    fn run_snapshot_rules_takes_the_run_and_the_folder() {
        let cli = Cli::try_parse_from([
            "camerata",
            "run",
            "snapshot-rules",
            "--run",
            "20261126T000000Z-abc123",
            "--from",
            "/Users/auditor/camerata/crates/rules/principles",
        ])
        .expect("must parse");
        match cli.command {
            Command::Run {
                run_id: None,
                action: Some(RunAction::SnapshotRules { run, from }),
            } => {
                assert_eq!(run, "20261126T000000Z-abc123");
                assert_eq!(
                    from,
                    PathBuf::from("/Users/auditor/camerata/crates/rules/principles")
                );
            }
            other => panic!("expected snapshot-rules, got {other:?}"),
        }
        // Both flags are required.
        assert!(Cli::try_parse_from(["camerata", "run", "snapshot-rules", "--run", "r"]).is_err());
        assert!(Cli::try_parse_from(["camerata", "run", "snapshot-rules", "--from", "f"]).is_err());
    }

    #[test]
    fn run_requires_a_run_id_positional() {
        let cli = Cli::try_parse_from(["camerata", "run", "run-42"]).expect("must parse");
        match cli.command {
            Command::Run {
                run_id,
                action: None,
            } => assert_eq!(run_id.as_deref(), Some("run-42")),
            other => panic!("expected Command::Run, got a different variant: {other:?}"),
        }
        assert!(Cli::try_parse_from(["camerata", "run"]).is_err());
    }

    #[test]
    fn assign_parses_its_two_required_flags() {
        let cli = Cli::try_parse_from([
            "camerata",
            "assign",
            "--work-item",
            "github:owner/repo#1",
            "--assignee",
            "octocat",
        ])
        .expect("must parse");
        match cli.command {
            Command::Assign {
                work_item,
                assignee,
            } => {
                assert_eq!(work_item, "github:owner/repo#1");
                assert_eq!(assignee, "octocat");
            }
            other => panic!("expected Command::Assign, got a different variant: {other:?}"),
        }
        // Missing `--assignee` must fail to parse.
        assert!(
            Cli::try_parse_from(["camerata", "assign", "--work-item", "github:owner/repo#1"])
                .is_err()
        );
    }

    #[test]
    fn start_run_parses_positional_and_optional_flags() {
        let cli = Cli::try_parse_from([
            "camerata",
            "start-run",
            "owner/repo#1",
            "--model",
            "claude-sonnet-5",
            "--skip-layer2",
        ])
        .expect("must parse");
        match cli.command {
            Command::StartRun {
                story_id,
                model,
                skip_layer2,
            } => {
                assert_eq!(story_id, "owner/repo#1");
                assert_eq!(model.as_deref(), Some("claude-sonnet-5"));
                assert!(skip_layer2);
            }
            other => panic!("expected Command::StartRun, got a different variant: {other:?}"),
        }

        // Without the optional flags: model is None, skip_layer2 defaults false.
        let cli =
            Cli::try_parse_from(["camerata", "start-run", "owner/repo#1"]).expect("must parse");
        match cli.command {
            Command::StartRun {
                model, skip_layer2, ..
            } => {
                assert!(model.is_none());
                assert!(!skip_layer2);
            }
            other => panic!("expected Command::StartRun, got a different variant: {other:?}"),
        }
    }

    /// The global `--bff-url` flag must parse regardless of which subcommand it
    /// precedes (clap `global = true` semantics).
    /// #1635: the app's **Rescan changes** from the command line.
    #[test]
    fn rescan_changes_parses_with_its_project_and_repository() {
        let cli = Cli::try_parse_from([
            "camerata",
            "rescan-changes",
            "--project",
            "p1",
            "--repo",
            "acme/app",
        ])
        .expect("the subcommand parses");
        assert!(cli.bff_url.is_none());
        assert!(
            Cli::try_parse_from(["camerata", "rescan-changes", "--project", "p1"]).is_err(),
            "the repository is required"
        );
    }

    #[test]
    fn global_bff_url_flag_parses_before_the_subcommand() {
        let cli = Cli::try_parse_from([
            "camerata",
            "--bff-url",
            "http://example.test:9999",
            "stories",
        ])
        .expect("must parse");
        assert_eq!(cli.bff_url.as_deref(), Some("http://example.test:9999"));
    }

    /// No subcommand at all must fail to parse (clap requires one; there is no more
    /// implicit "print usage and exit 0" fallback for the bare invocation).
    #[test]
    fn missing_subcommand_fails_to_parse() {
        assert!(Cli::try_parse_from(["camerata"]).is_err());
    }

    #[test]
    fn events_requires_a_run_id_positional() {
        let cli = Cli::try_parse_from(["camerata", "events", "run-42"]).expect("must parse");
        match cli.command {
            Command::Events { run_id } => assert_eq!(run_id, "run-42"),
            other => panic!("expected Command::Events, got a different variant: {other:?}"),
        }
        assert!(Cli::try_parse_from(["camerata", "events"]).is_err());
    }

    #[test]
    fn recent_events_defaults_limit_to_100_and_accepts_override() {
        let cli = Cli::try_parse_from(["camerata", "recent-events"]).expect("must parse");
        match cli.command {
            Command::RecentEvents { limit } => assert_eq!(limit, 100),
            other => panic!("expected Command::RecentEvents, got a different variant: {other:?}"),
        }

        let cli = Cli::try_parse_from(["camerata", "recent-events", "--limit", "25"])
            .expect("must parse");
        match cli.command {
            Command::RecentEvents { limit } => assert_eq!(limit, 25),
            other => panic!("expected Command::RecentEvents, got a different variant: {other:?}"),
        }
    }

    #[test]
    fn feedback_requires_a_project_id_positional() {
        let cli = Cli::try_parse_from(["camerata", "feedback", "proj-1"]).expect("must parse");
        match cli.command {
            Command::Feedback { project_id } => assert_eq!(project_id, "proj-1"),
            other => panic!("expected Command::Feedback, got a different variant: {other:?}"),
        }
        assert!(Cli::try_parse_from(["camerata", "feedback"]).is_err());
    }

    // ── inspect ──────────────────────────────────────────────────────────────────────

    #[test]
    fn inspect_requires_both_repo_and_export() {
        assert!(Cli::try_parse_from(["camerata", "inspect"]).is_err());
        assert!(Cli::try_parse_from(["camerata", "inspect", "--repo", "/tmp/r"]).is_err());
        assert!(Cli::try_parse_from(["camerata", "inspect", "--export", "/tmp/o.zip"]).is_err());
        assert!(Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd"
        ])
        .is_ok());
    }

    #[test]
    fn plan_only_parses_with_a_run_and_never_with_resume() {
        let run = [
            "camerata",
            "inspect",
            "--plan-only",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
        ];
        match Cli::try_parse_from(run).expect("must parse").command {
            Command::Inspect { plan_only, .. } => assert!(plan_only),
            other => panic!("expected Command::Inspect: {other:?}"),
        }
        assert!(
            Cli::try_parse_from(["camerata", "inspect", "--plan-only", "--resume", "latest"])
                .is_err()
        );
    }

    #[test]
    fn the_reask_default_is_the_servers_one_constant() {
        assert_eq!(
            REASK_DEFAULT_COUNT.parse::<usize>().unwrap(),
            camerata_server::run_store::recheck::DEFAULT_MAX_REASKED_PARTS
        );
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--recheck-saved",
            "latest",
            "--reask-failed-judge",
        ])
        .unwrap();
        match cli.command {
            Command::Inspect {
                reask_failed_judge, ..
            } => assert_eq!(
                reask_failed_judge,
                Some(camerata_server::run_store::recheck::DEFAULT_MAX_REASKED_PARTS)
            ),
            other => panic!("expected Command::Inspect: {other:?}"),
        }
    }

    #[test]
    fn inspect_takes_repeated_repos_with_one_name_each() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/Users/auditor/clients/acme/api",
            "--repo-name",
            "acme/api",
            "--repo",
            "/Users/auditor/clients/acme/web",
            "--repo-name",
            "acme/web",
            "--export",
            "/Users/auditor/out/acme.zip",
            "--client",
            "Example Client Ltd",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect {
                repo, repo_name, ..
            } => {
                assert_eq!(
                    repo,
                    vec![
                        PathBuf::from("/Users/auditor/clients/acme/api"),
                        PathBuf::from("/Users/auditor/clients/acme/web")
                    ]
                );
                assert_eq!(
                    repo_name,
                    vec!["acme/api".to_string(), "acme/web".to_string()]
                );
            }
            other => panic!("expected Command::Inspect: {other:?}"),
        }
        // At least one --repo is required.
        assert!(Cli::try_parse_from([
            "camerata",
            "inspect",
            "--export",
            "/Users/auditor/out/acme.zip",
            "--client",
            "Example Client Ltd"
        ])
        .is_err());
    }

    #[test]
    fn inspect_defaults_backend_to_api_and_every_flag_to_off() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect {
                repo,
                repo_name,
                export,
                backend,
                batch,
                realtime,
                model,
                calibration_model,
                fix_model,
                clone_judge_model,
                group_review_model,
                dup_check_model,
                rule_fit_model,
                escalation_rate,
                escalation_floor,
                full,
                verbose,
                max_cost_usd,
                efficiency,
                client,
                internal,
                run_client_tooling,
                consensus,
                exclude,
                finder,
                finder_model,
                finder_force_pieces,
                finder_rule_index,
                compare_with,
                resume,
                rerun_deterministic,
                recheck_saved,
                reask_failed_judge,
                judge_rule_fits,
                dry_run,
                plan_only,
            } => {
                assert!(!dry_run);
                assert!(rerun_deterministic.is_none());
                assert!(recheck_saved.is_none() && reask_failed_judge.is_none());
                assert!(!plan_only, "a real run unless --plan-only is given");
                assert!(exclude.is_empty(), "nothing is excluded unless agreed");
                assert!(resume.is_none(), "a new run unless --resume is given");
                assert_eq!(
                    finder,
                    camerata_server::ai_audit::agent_finder::FinderChoice::Agent,
                    "the agent finder unless the engine is asked for"
                );
                assert!(finder_model.is_none() && finder_force_pieces.is_none());
                assert!(!finder_rule_index, "the rule index is off unless asked for");
                assert!(compare_with.is_none());
                assert!(
                    group_review_model.is_none(),
                    "the default group reviewer unless asked for"
                );
                assert!(
                    dup_check_model.is_none(),
                    "the default duplicate check model unless asked for"
                );
                assert!(
                    rule_fit_model.is_none() && !judge_rule_fits,
                    "the default rule fit model, and no judge on a recheck, unless asked for"
                );
                assert!(escalation_rate.is_none() && escalation_floor.is_none());
                assert_eq!(client.as_deref(), Some("Example Client Ltd"));
                assert!(repo_name.is_empty(), "a lone repo needs no name");
                assert!(
                    !internal,
                    "every inspection is a client engagement by default"
                );
                assert!(!run_client_tooling, "client tooling is opt-in");
                assert_eq!(repo, vec![PathBuf::from("/tmp/r")]);
                assert_eq!(export, Some(PathBuf::from("/tmp/o.zip")));
                assert_eq!(backend, ProjectBackend::Api);
                assert!(!batch, "no mode forced: the run's default applies");
                assert!(!realtime);
                assert!(model.is_none());
                assert!(calibration_model.is_none());
                assert!(fix_model.is_none(), "no fix model unless asked for");
                assert!(
                    clone_judge_model.is_none(),
                    "no clone judge model unless asked for"
                );
                assert!(!full);
                assert!(!verbose);
                assert!(max_cost_usd.is_none(), "no cap unless asked for");
                assert!(efficiency.is_empty());
                assert!(!consensus, "consensus is off unless asked for");
            }
            other => panic!("expected Command::Inspect, got a different variant: {other:?}"),
        }
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--consensus",
        ])
        .expect("must parse");
        assert!(matches!(
            cli.command,
            Command::Inspect {
                consensus: true,
                ..
            }
        ));
    }

    /// Outside review Part 1 item 3: a bare `camerata inspect` runs the agent finder; the flag
    /// still wins; the finder and group review models default to Opus 5.5.
    #[test]
    fn inspect_defaults_to_the_agent_finder_on_opus_5_5() {
        let parse = |extra: &[&str]| {
            let mut v = vec![
                "camerata",
                "inspect",
                "--repo",
                "/tmp/r",
                "--export",
                "/tmp/o.zip",
                "--client",
                "Example Client Ltd",
            ];
            v.extend_from_slice(extra);
            match Cli::try_parse_from(v).expect("must parse").command {
                Command::Inspect { finder, .. } => finder,
                _ => panic!("expected inspect"),
            }
        };
        let agent = camerata_server::ai_audit::agent_finder::FinderChoice::Agent;
        let engine = camerata_server::ai_audit::agent_finder::FinderChoice::Engine;
        assert_eq!(parse(&[]), agent);
        assert_eq!(parse(&["--finder", "engine"]), engine);
        assert_eq!(parse(&["--finder", "agent"]), agent);
        let controls = camerata_server::cost_cap::RunControls::default();
        assert_eq!(controls.finder_model_for(), "claude-opus-5-5");
        assert_eq!(controls.group_review_model_for(), "claude-opus-5-5");
    }

    /// The finder flags parse: `--finder agent`, its model, the forced pieces and the comparison.
    #[test]
    fn inspect_parses_the_finder_flags() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--internal",
            "--finder",
            "agent",
            "--finder-model",
            "claude-fable-5-2",
            "--finder-force-pieces",
            "4",
            "--compare-with",
            "/tmp/earlier",
            "--finder-rule-index",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect {
                finder,
                finder_model,
                finder_force_pieces,
                finder_rule_index,
                compare_with,
                ..
            } => {
                assert_eq!(
                    finder,
                    camerata_server::ai_audit::agent_finder::FinderChoice::Agent
                );
                assert_eq!(finder_model.as_deref(), Some("claude-fable-5-2"));
                assert_eq!(finder_force_pieces, Some(4));
                assert_eq!(compare_with, Some(PathBuf::from("/tmp/earlier")));
                assert!(
                    finder_rule_index,
                    "--finder-rule-index turns the rule index on"
                );
            }
            other => panic!("expected Command::Inspect: {other:?}"),
        }
        let bad = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--finder",
            "both",
        ]);
        assert!(bad.is_err(), "an unknown finder is a usage error");
    }

    /// `--resume` stands in for the repo, export and client, which the saved run holds; without
    /// it all three are still required.
    #[test]
    fn inspect_resume_replaces_the_repo_export_and_client() {
        let cli = Cli::try_parse_from(["camerata", "inspect", "--resume", "latest"])
            .expect("a resume needs no repo, export or client");
        match cli.command {
            Command::Inspect {
                resume,
                repo,
                export,
                client,
                ..
            } => {
                assert_eq!(resume.as_deref(), Some("latest"));
                assert!(repo.is_empty() && export.is_none() && client.is_none());
            }
            other => panic!("expected Command::Inspect: {other:?}"),
        }
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--resume",
            "20261029T101500Z-ab12cd",
            "--max-cost-usd",
            "5",
            "--export",
            "/tmp/o.zip",
        ])
        .expect("a resume may set a new limit and export path");
        assert!(matches!(
            cli.command,
            Command::Inspect {
                max_cost_usd: Some(_),
                ..
            }
        ));
        assert!(
            Cli::try_parse_from(["camerata", "inspect"]).is_err(),
            "without --resume the repo, export and client are required"
        );
    }

    #[test]
    fn inspect_parses_the_internal_and_client_tooling_flags() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--internal",
            "--run-client-tooling",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect {
                internal,
                run_client_tooling,
                ..
            } => {
                assert!(internal);
                assert!(run_client_tooling);
            }
            other => panic!("expected Command::Inspect, got a different variant: {other:?}"),
        }
    }

    #[test]
    fn inspect_parses_the_spend_limit_and_repeatable_efficiency_switches() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--max-cost-usd",
            "12.50",
            "--efficiency",
            "warm_schedule=off",
            "--efficiency",
            "result_cache=off",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect {
                max_cost_usd,
                efficiency,
                ..
            } => {
                assert_eq!(max_cost_usd, Some(12.5));
                assert_eq!(efficiency, vec!["warm_schedule=off", "result_cache=off"]);
            }
            other => panic!("expected Command::Inspect, got a different variant: {other:?}"),
        }
    }

    #[test]
    fn prove_rule_parses_and_status_stands_alone() {
        let cli = Cli::try_parse_from([
            "camerata",
            "prove-rule",
            "ACME-ONE-1",
            "ACME-TWO-1",
            "--runs",
            "3",
            "--max-cost-usd",
            "8",
        ])
        .expect("must parse");
        match cli.command {
            Command::ProveRule {
                rules,
                runs,
                control,
                status,
                internal,
                max_cost_usd,
                ..
            } => {
                assert_eq!(rules, ["ACME-ONE-1", "ACME-TWO-1"]);
                assert_eq!((runs, max_cost_usd), (3, Some(8.0)));
                assert!(!control && !status && !internal);
            }
            other => panic!("expected Command::ProveRule, got {other:?}"),
        }
        assert!(Cli::try_parse_from(["camerata", "prove-rule"]).is_err());
        assert!(Cli::try_parse_from(["camerata", "prove-rule", "--status"]).is_ok());
        assert!(Cli::try_parse_from(["camerata", "prove-rule", "--status", "--control"]).is_err());
    }

    #[test]
    fn repeatability_parses_its_flags_and_defaults_to_text() {
        let cli = Cli::try_parse_from([
            "camerata",
            "repeatability",
            "--repo",
            "/tmp/r",
            "--max-cost-usd",
            "8",
            "--format",
            "json",
        ])
        .expect("must parse");
        match cli.command {
            Command::Repeatability {
                max_cost_usd,
                format,
                backend,
                ..
            } => {
                assert_eq!(max_cost_usd, Some(8.0));
                assert_eq!(format, camerata::repeatability_cmd::OutputFormat::Json);
                assert!(matches!(backend, ProjectBackend::Api));
            }
            other => panic!("expected Command::Repeatability, got {other:?}"),
        }
        // The limit is checked at run time, after the estimate is printed, so clap accepts its
        // absence; the format defaults to text.
        let cli = Cli::try_parse_from(["camerata", "repeatability", "--repo", "/tmp/r"])
            .expect("must parse");
        match cli.command {
            Command::Repeatability {
                max_cost_usd,
                format,
                ..
            } => {
                assert_eq!(max_cost_usd, None);
                assert_eq!(format, camerata::repeatability_cmd::OutputFormat::Text);
            }
            other => panic!("expected Command::Repeatability, got {other:?}"),
        }
        assert!(Cli::try_parse_from([
            "camerata",
            "repeatability",
            "--repo",
            "/tmp/r",
            "--format",
            "yaml"
        ])
        .is_err());
    }

    #[test]
    fn inspect_parses_backend_batch_model_and_full() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--backend",
            "api",
            "--batch",
            "--model",
            "claude-sonnet-5",
            "--calibration-model",
            "claude-opus-5",
            "--fix-model",
            "claude-sonnet-5",
            "--clone-judge-model",
            "claude-haiku-4-5-20251001",
            "--full",
            "--verbose",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect {
                backend,
                batch,
                model,
                calibration_model,
                fix_model,
                clone_judge_model,
                full,
                verbose,
                ..
            } => {
                assert_eq!(backend, ProjectBackend::Api);
                assert!(batch);
                assert_eq!(model.as_deref(), Some("claude-sonnet-5"));
                assert_eq!(calibration_model.as_deref(), Some("claude-opus-5"));
                assert_eq!(fix_model.as_deref(), Some("claude-sonnet-5"));
                assert_eq!(
                    clone_judge_model.as_deref(),
                    Some("claude-haiku-4-5-20251001")
                );
                assert!(full);
                assert!(verbose);
            }
            other => panic!("expected Command::Inspect, got a different variant: {other:?}"),
        }
    }

    #[test]
    fn inspect_parses_realtime_and_refuses_it_together_with_batch() {
        let base = [
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Acme",
        ];
        let cli =
            Cli::try_parse_from(base.iter().copied().chain(["--realtime"])).expect("must parse");
        match cli.command {
            Command::Inspect {
                batch, realtime, ..
            } => {
                assert!(realtime);
                assert!(!batch);
            }
            other => panic!("expected Command::Inspect, got a different variant: {other:?}"),
        }
        assert!(
            Cli::try_parse_from(base.iter().copied().chain(["--realtime", "--batch"])).is_err(),
            "forcing both modes at once is a usage error"
        );
    }

    #[test]
    fn inspect_backend_is_case_insensitive_and_rejects_unknown_values() {
        let cli = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--backend",
            "API",
        ])
        .expect("must parse");
        match cli.command {
            Command::Inspect { backend, .. } => assert_eq!(backend, ProjectBackend::Api),
            other => panic!("expected Command::Inspect, got a different variant: {other:?}"),
        }

        match Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
            "--client",
            "Example Client Ltd",
            "--backend",
            "azure",
        ]) {
            Ok(_) => panic!("an unknown --backend value must fail to parse"),
            Err(err) => assert!(err.to_string().contains("azure"), "{err}"),
        }
    }

    /// Confidentiality: `--client` is required, so a headless run cannot reach its export
    /// without a client to mark it for.
    #[test]
    fn inspect_requires_the_client_name() {
        let parsed = Cli::try_parse_from([
            "camerata",
            "inspect",
            "--repo",
            "/tmp/r",
            "--export",
            "/tmp/o.zip",
        ]);
        match parsed {
            Ok(_) => panic!("inspect without --client must fail to parse"),
            Err(err) => assert!(err.to_string().contains("--client"), "{err}"),
        }
    }
}
