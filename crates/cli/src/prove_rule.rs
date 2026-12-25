//! `camerata prove-rule`: inspect the small cases of one rule with that rule selected and say
//! whether the AI finds the planted fault, rates it rightly and reports nothing else. A test tool of the operator, never a product feature,
//! never started by CI: a real run costs money.
//!
//! - [`case`] reads a rule's cases, one or more: `fault/`, `right/` and the key beside them.
//! - [`choose`] refuses the rules that cannot be proven and writes the text of a control run.
//! - [`inspect`] runs one side of a case through the stages of `camerata inspect`.
//! - [`judge`] compares what was reported with the key, through [`crate::arch_proof::judge`].
//! - [`record`] keeps each result in the state folder and says what they add up to.
//! - [`report`] writes the result as text.
//!
//! Each repetition is two inspections, `fault` and `right`, that share nothing. `right` is left out
//! when `fault` alone already decides that the repetition is no pass. The repositories
//! are built into new folders whose names say nothing about the case, so neither `fault` nor
//! `right` nor the rule's folder reaches the model. On the API backend nothing is saved as a run.
//! On the Claude Code backend each inspection keeps the list of its sessions in a saved run of the
//! origin [`RunOrigin::RuleProof`], which no command takes for an inspection.
//!
//! Exit codes: `0` every repetition of every rule passed (with `--control`: the fault was not
//! found under it), `1` one failed, rated its fault wrongly, had it held for review or shares its row
//! with another rule, `2` refused, or a repetition could not be judged or kept. `--status`: `0` every
//! rule it lists is proven, `1` one is not, `2` the kept results could not be read.

pub mod case;
pub mod choose;
pub mod inspect;
pub mod judge;
pub mod record;
pub mod report;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use camerata_rules::RuleSet;
use camerata_server::ai_audit::agent_finder::FinderChoice;
use camerata_server::cost_cap::RunControls;
use camerata_server::credentials::CredentialStore;
use camerata_server::llm::{resolve_backend, BackendResolution, LlmPort, ProjectBackend};
use camerata_server::onboard::scope::ScanScope;
use camerata_server::onboard::SelectedRule;
use camerata_server::run_store::engine_pin::BuildId;
use camerata_server::run_store::{RunOrigin, RunStore};
use serde::Serialize;

use crate::arch_proof::build::{build_apps, Scratch};
use crate::arch_proof::counted;
use crate::arch_proof::key::Accepted;
use crate::inspect_cmd::{curated_rule_selection, preflight};
use crate::repeatability_cmd::pass_run;

use case::{Case, FAULT, RIGHT};
use judge::Verdict;
use record::{CaseResult, Entry, SeverityProof, Standing, Usage};

/// Exit code: everything asked for passed.
pub const EXIT_PASSED: i32 = 0;
/// Exit code: a repetition failed, or `--status` lists a rule that is not proven.
pub const EXIT_FAILED: i32 = 1;
/// Exit code: refused, or a repetition could not be judged.
pub const EXIT_CANNOT_JUDGE: i32 = 2;

/// The arguments of `camerata prove-rule`.
#[derive(Debug, Clone)]
pub struct ProveArgs {
    pub rules: Vec<String>,
    /// The cases. `None` is [`case::cases_root`].
    pub cases: Option<PathBuf>,
    pub runs: usize,
    pub control: bool,
    pub backend: ProjectBackend,
    pub finder_model: Option<String>,
    /// The limit for every inspection of every rule together. Required.
    pub max_cost_usd: Option<f64>,
    /// On unless the operator passed `--internal`, as for `camerata inspect`.
    pub client_engagement: bool,
}

/// The test seams. Production passes no model and prints the estimate.
pub struct Seams<'a> {
    pub llm: Option<&'a dyn LlmPort>,
    /// Receives the estimate before the first call.
    pub estimate_sink: &'a (dyn Fn(&str) + Sync),
    /// Told what starts, one line for each inspection.
    pub progress: &'a (dyn Fn(&str) + Sync),
    pub tools: Option<&'a camerata_server::pinned_tools::ToolEnv>,
}

/// One rule in the result.
#[derive(Debug, Clone, Serialize)]
pub struct RuleOutcome {
    pub rule: String,
    /// The repetitions of this command, case by case.
    pub runs: Vec<Entry>,
    /// Tokens and cost of all of them.
    pub usage: Usage,
    /// What every kept result adds up to, this command's included, over all cases of the rule.
    pub standing: Standing,
    /// Whether they show that a serious case is rated so.
    pub severity: SeverityProof,
    /// The same for each case.
    pub cases: Vec<CaseResult>,
}

/// The result of the command.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub control: bool,
    pub estimate_usd: f64,
    pub limit_usd: f64,
    pub rules: Vec<RuleOutcome>,
    pub usage: Usage,
    /// Why the command stopped before every repetition ran.
    pub stopped: Option<String>,
    /// Paid results that could not be written to the results file, with the reason. They are only
    /// in this outcome.
    pub not_kept: Vec<String>,
    pub exit_code: i32,
}

/// The refusal without a spend limit.
pub const NO_LIMIT_REFUSAL: &str = "refusing to run: `camerata prove-rule` pays for every \
    inspection and needs an explicit --max-cost-usd (the limit for all inspections of all rules \
    together). The estimate above is a guide to the amount.";

/// The rule library, whole or not at all.
async fn library() -> Result<RuleSet, String> {
    let (_, _, _, library, failures) = camerata_server::split_scannable_rules(Vec::new()).await;
    camerata_server::refuse_short_rule_library(&failures).map_err(|r| r.message)?;
    library.ok_or_else(|| "the rule library could not be loaded".to_string())
}

/// The ids as the library writes them, each once.
fn wanted(rules: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in rules {
        let id = id.trim().to_ascii_uppercase();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// One side of a case, built and ready to be inspected.
struct Side {
    name: &'static str,
    sources: Vec<(String, PathBuf)>,
    selected: Vec<SelectedRule>,
    estimate_usd: f64,
    _folder: Scratch,
}

/// A case with everything its inspections need.
struct Subject {
    case: Case,
    rule_hash: String,
    /// The library its inspections read: in a control run the rule's text is replaced in it.
    library: RuleSet,
    sides: Vec<Side>,
}

/// Production entry: the key saved in the app (with the environment as the fallback) and the real
/// model.
pub async fn prove(args: ProveArgs) -> Result<Outcome, String> {
    let creds = camerata_server::credentials::KeyringCredentialStore;
    let has_api_key = crate::inspect_cmd::api_key_present(&creds);
    crate::inspect_cmd::require_api_key_for_client_inspection(args.backend, has_api_key)
        .map_err(|e| e.to_string())?;
    crate::inspect_cmd::refuse_unfit_build_for_client(args.client_engagement, &BuildId::current())
        .map_err(|e| e.to_string())?;
    prove_with(
        args,
        has_api_key,
        &creds,
        Seams {
            llm: None,
            estimate_sink: &|text| eprint!("{text}"),
            progress: &|line| eprintln!("camerata prove-rule: {line}"),
            tools: None,
        },
    )
    .await
}

/// Everything that can be refused without reading a key: the machine and each rule with its cases.
/// All refusals at once, so a list of rules is corrected in one go.
async fn chosen(args: &ProveArgs) -> Result<(RuleSet, Vec<Case>), String> {
    let library = library().await?;
    let root = args.cases.clone().unwrap_or_else(case::cases_root);
    let mut cases = Vec::new();
    let mut refused = Vec::new();
    for id in wanted(&args.rules) {
        if let Some(why) = choose::refusal(&library, &id) {
            refused.push(why);
        } else if !root.join(&id).is_dir() {
            refused.push(format!(
                "{id} has no case yet: there is no folder {id} under {}.",
                root.display()
            ));
        } else {
            match case::load(&root, &id) {
                Ok(of_rule) => cases.extend(of_rule),
                Err(e) => refused.push(format!("The case of {id} cannot be used: {e}")),
            }
        }
    }
    if refused.is_empty() {
        Ok((library, cases))
    } else {
        Err(refused.join("\n"))
    }
}

/// Build one side and narrow what an inspection would select for it to the rule.
async fn prepare(case: &Case, name: &'static str) -> Result<Side, String> {
    let folder = Scratch::named("acme-code").map_err(|e| e.to_string())?;
    let sources = build_apps(&case.folder.join(name), &folder.0)
        .await
        .map_err(|e| e.to_string())?;
    let scan = camerata_server::onboard::scan_repos(&sources, Vec::new(), &ScanScope::none()).await;
    let selected = choose::narrowed(&curated_rule_selection(&scan.proposed_rules), &case.rule)
        .ok_or_else(|| {
            format!(
                "an inspection of the case of {} would not select the rule: {name} holds none of \
                 the languages or frameworks it is for",
                case.label()
            )
        })?;
    Ok(Side {
        name,
        sources,
        selected,
        estimate_usd: 0.0,
        _folder: folder,
    })
}

/// What one inspection of `side` is estimated to cost, by the formula of `camerata inspect`.
async fn estimate(
    side: &Side,
    library: &RuleSet,
    controls: &RunControls,
    backend: ProjectBackend,
) -> Result<f64, String> {
    let facts = camerata_server::preflight::gather_scan_facts(
        &side.sources,
        &side.selected,
        Some(library),
        &controls.scope,
    )
    .await;
    if let Some(bad) = facts.iter().find(|f| f.read_error.is_some()) {
        return Err(format!(
            "could not read {}: {}",
            bad.repo,
            bad.read_error.as_deref().unwrap_or("unknown error")
        ));
    }
    let model = camerata_server::ai_audit::resolve_audit_model(None);
    let ids: Vec<&str> = side.selected.iter().map(|r| r.id.as_str()).collect();
    let clone_judge =
        camerata_server::cost_cap::models_the_run_will_use(None, None, false, &ids, controls)
            .iter()
            .any(|(roles, _)| roles.contains("the clone judge"));
    let inputs = preflight::PreflightInputs {
        backend,
        batch: false,
        fix_model: Some(camerata_server::ai_audit::resolve_audit_model(
            controls.fix_model_for(None, None),
        )),
        clone_judge_model: clone_judge.then(|| controls.clone_judge_model_for()),
        calibration_model: camerata_server::ai_audit::resolve_calibration_model(None, &model),
        // The group review and the duplicate check are priced although a proof leaves them out:
        // the figure is then never below what an inspection costs.
        group_review_model: controls.group_review_model_for(),
        rule_fit_model: controls.rule_fit_model_for(),
        duplicate_check_model: controls.dup_check_model_for(),
        model,
        repos: &facts,
        incremental: false,
        cap_usd: None,
        exact: None,
        terse_output: controls.efficiency.terse_output,
        consensus: false,
        efforts: camerata_api_types::limits::StageEfforts::default(),
        compares_app_and_server: controls.compares_app_and_server(),
    };
    let finder = camerata_server::ai_audit::agent_finder::finder_model_for(controls);
    preflight::build_agent_finder(&inputs, None, &finder)
        .estimate_usd
        .ok_or_else(|| {
            "refusing to run: the cost of an inspection cannot be estimated with these models"
                .to_string()
        })
}

/// The controls of `camerata inspect` without a flag, except that no earlier answer is reused.
fn controls_for(args: &ProveArgs) -> Result<RunControls, String> {
    let mut efficiency = camerata_server::efficiency::EfficiencyConfig::from_env()?;
    efficiency.result_cache = false;
    Ok(RunControls {
        efficiency,
        finder: FinderChoice::Agent,
        finder_model: args.finder_model.clone().filter(|m| !m.trim().is_empty()),
        ..RunControls::default()
    })
}

/// The models that decide a result, one `stage: model` each.
fn models_of(controls: &RunControls) -> Vec<String> {
    vec![
        format!(
            "finder: {}",
            camerata_server::ai_audit::agent_finder::finder_model_for(controls)
        ),
        format!("rule fit: {}", controls.rule_fit_model_for()),
    ]
}

fn build_name() -> String {
    let build = BuildId::current();
    match build.short_commit() {
        Some(commit) if build.dirty => format!("{commit} with uncommitted changes"),
        Some(commit) => commit,
        None => build.version,
    }
}

/// The estimate as the operator reads it before the first call.
fn plan_text(subjects: &[Subject], args: &ProveArgs, models: &[String], total: f64) -> String {
    let inspections: usize = subjects.iter().map(|s| s.sides.len()).sum::<usize>() * args.runs;
    let mut out = String::new();
    let what = if args.control {
        "control run, the text of each rule is replaced"
    } else {
        "proof"
    };
    let rules: BTreeSet<&str> = subjects.iter().map(|s| s.case.rule.as_str()).collect();
    writeln!(
        out,
        "{what}: {}, {}, {} each, {} in all",
        counted(rules.len(), "rule", "rules"),
        counted(subjects.len(), "case", "cases"),
        counted(args.runs, "repetition", "repetitions"),
        counted(inspections, "inspection", "inspections"),
    )
    .ok();
    for s in subjects {
        let one: f64 = s.sides.iter().map(|side| side.estimate_usd).sum();
        writeln!(
            out,
            "  {}: about ${:.2}",
            s.case.label(),
            one * args.runs as f64
        )
        .ok();
    }
    writeln!(out, "  {}", models.join(", ")).ok();
    writeln!(
        out,
        "Estimated cost of everything together: about ${total:.2} (an estimate, not a quote)."
    )
    .ok();
    out
}

/// The saved runs of one repetition, `fault` first. Empty on the API backend.
type Stores = std::collections::VecDeque<Arc<RunStore>>;

/// One saved run for each inspection on the Claude Code backend, all made before the first call,
/// so a state folder that cannot hold them refuses the command.
fn session_runs(
    subjects: &[Subject],
    args: &ProveArgs,
    controls: &RunControls,
) -> Result<Stores, String> {
    let mut runs: Vec<Arc<RunStore>> = Vec::new();
    for repetition in 1..=args.runs {
        for subject in subjects {
            for side in &subject.sides {
                let made = pass_run::measuring_run(
                    &pass_run::PassRunInputs {
                        repo: &side.sources[0].1,
                        sources: &side.sources,
                        selected: &side.selected,
                        model: None,
                        calibration_model: None,
                        controls,
                        corpus: Some(&subject.library),
                        estimate_usd: Some(side.estimate_usd),
                        client_engagement: args.client_engagement,
                    },
                    "rule-proofs",
                    RunOrigin::RuleProof,
                    serde_json::json!({
                        "command": "prove-rule",
                        "rule": subject.case.rule,
                        "case": subject.case.name,
                        "side": side.name,
                        "repetition": repetition,
                        "control": args.control,
                    }),
                );
                match made {
                    Ok(run) => runs.push(run),
                    Err(e) => {
                        not_started(&runs);
                        return Err(pass_run::creation_refusal(&e));
                    }
                }
            }
        }
    }
    Ok(runs.into())
}

/// The reason a rule proof's saved run gives for having no report.
const PROOF_RUN_REASON: &str =
    "an inspection of `camerata prove-rule`: it writes no report and is \
    never resumed; it is kept for the list of its Claude Code sessions, which `camerata run \
    delete-source --run <id>` removes";

fn not_started<'a>(runs: impl IntoIterator<Item = &'a Arc<RunStore>>) {
    for run in runs {
        pass_run::finish_measuring_run(run, false, "this inspection was never started", &[]);
    }
}

/// The command with its seams explicit. Every refusal comes before the first call.
pub async fn prove_with(
    args: ProveArgs,
    has_api_key: bool,
    creds: &dyn CredentialStore,
    seams: Seams<'_>,
) -> Result<Outcome, String> {
    if let Some(line) = camerata_server::pinned_tools::platform::run_machine_refusal(seams.tools) {
        return Err(line.to_string());
    }
    let limit = args
        .max_cost_usd
        .map(RunControls::validate_cap)
        .transpose()?;
    if args.runs == 0 {
        return Err("--runs must be at least 1".to_string());
    }
    let mut controls = controls_for(&args)?;
    let used = camerata_server::client_lock::models_a_scan_may_use(None, None, false, &controls);
    if let Some(why) =
        camerata_server::client_lock::refusal(args.client_engagement, args.backend, &used)
    {
        return Err(format!(
            "{why} Run it with `--backend api` and Anthropic models, or pass `--internal` if this \
             is your own development and not client work."
        ));
    }
    let (library, cases) = chosen(&args).await?;
    let backend = resolve_backend(args.backend, has_api_key);
    if let BackendResolution::Blocked { message } = &backend {
        return Err(format!(
            "the AI review cannot run with this backend ({message}), so nothing can be proven"
        ));
    }

    // ── The cases as repositories, each with the selection of an inspection, narrowed ────
    let mut subjects = Vec::new();
    for case in cases {
        let rule_hash = library
            .get_by_id(&case.rule)
            .map(camerata_rules::Rule::content_hash)
            .unwrap_or_default();
        let library = if args.control {
            choose::with_unrelated_text(&library, &case.rule)
        } else {
            library.clone()
        };
        // A control run asks only whether the fault is reported without the rule's text.
        let names: &[&'static str] = if args.control {
            &[FAULT]
        } else {
            &[FAULT, RIGHT]
        };
        let mut sides = Vec::new();
        for name in names {
            let mut side = prepare(&case, name).await?;
            if args.control {
                side.selected = choose::with_unrelated_directive(&side.selected);
            }
            side.estimate_usd = estimate(&side, &library, &controls, args.backend).await?;
            sides.push(side);
        }
        subjects.push(Subject {
            case,
            rule_hash,
            library,
            sides,
        });
    }

    // ── The estimate, printed first, then the spend guards ───────────────────────────────
    let models = models_of(&controls);
    let one_round: f64 = subjects
        .iter()
        .flat_map(|s| &s.sides)
        .map(|s| s.estimate_usd)
        .sum();
    let total = one_round * args.runs as f64;
    (seams.estimate_sink)(&plan_text(&subjects, &args, &models, total));
    let limit = limit.ok_or_else(|| NO_LIMIT_REFUSAL.to_string())?;
    if total > limit {
        return Err(format!(
            "refusing to run: everything together is estimated at about ${total:.2}, more than \
             --max-cost-usd (${limit:.2}). An inspection the limit stops part way proves nothing."
        ));
    }
    controls.max_cost_usd = Some(limit);
    let ids: Vec<&str> = subjects.iter().map(|s| s.case.rule.as_str()).collect();
    let called =
        camerata_server::cost_cap::models_the_run_will_use(None, None, false, &ids, &controls);
    if let Some(why) = controls.refuse_if_cap_unenforceable(&called) {
        return Err(why);
    }
    let on_cli = matches!(backend, BackendResolution::Cli);
    if let Some(why) = crate::inspect_cmd::cli_version_refusal(
        on_cli,
        seams.llm.is_some(),
        &called,
        camerata_server::claude_version::check_run_models,
    ) {
        return Err(why);
    }
    // The last thing before the first call: the older results read and more can be kept.
    let mut kept: Vec<Vec<Entry>> = subjects
        .iter()
        .map(|s| record::ready(&s.case.rule))
        .collect::<Result<_, _>>()?;
    let older: Vec<usize> = kept.iter().map(Vec::len).collect();
    let mut stores = if on_cli && seams.llm.is_none() {
        session_runs(&subjects, &args, &controls)?
    } else {
        Stores::new()
    };

    // ── The inspections ──────────────────────────────────────────────────────────────────
    let setup = inspect::Setup {
        backend,
        creds,
        llm: seams.llm,
        client_engagement: args.client_engagement,
    };
    let mut spent = Usage::none();
    // The sum the limit is held against: an inspection of unknown cost counts as its estimate.
    let mut counted_usd = 0.0;
    let mut stopped = None;
    let mut not_kept = Vec::new();
    'all: for repetition in 1..=args.runs {
        for (subject, kept) in subjects.iter().zip(&mut kept) {
            let round: f64 = subject.sides.iter().map(|s| s.estimate_usd).sum();
            if counted_usd + round > limit {
                stopped = Some(format!(
                    "stopped before repetition {repetition} of {}: ${counted_usd:.2} of the limit \
                     of ${limit:.2} is spent, and this repetition is estimated at about ${round:.2}",
                    subject.case.label()
                ));
                break 'all;
            }
            let mut usage = Usage::none();
            let mut reports = Vec::new();
            let mut read = Vec::new();
            let mut broken = None;
            for side in &subject.sides {
                let store = stores.pop_front();
                // `right` is paid for only while it can still change the result.
                let decided = broken.is_some()
                    || reports
                        .first()
                        .is_some_and(|fault| !judge::right_is_needed(&subject.case, fault));
                if decided {
                    not_started(&store);
                    continue;
                }
                (seams.progress)(&format!(
                    "{}, repetition {repetition} of {}: inspecting `{}`",
                    subject.case.label(),
                    args.runs,
                    side.name
                ));
                let left = (limit - counted_usd).max(0.01);
                let report = Box::pin(inspect::inspect(
                    &setup,
                    inspect::Subject {
                        sources: &side.sources,
                        selected: &side.selected,
                        library: &subject.library,
                        controls: RunControls {
                            max_cost_usd: Some(left),
                            estimate_hint_usd: Some(side.estimate_usd),
                            ..controls.clone()
                        },
                        store: store.as_ref(),
                    },
                ))
                .await;
                if let Some(store) = &store {
                    let notes = match &report {
                        Ok(report) => judge::unfinished(side.name, report),
                        Err(e) => vec![e.clone()],
                    };
                    pass_run::finish_measuring_run(
                        store,
                        notes.is_empty(),
                        PROOF_RUN_REASON,
                        &notes,
                    );
                }
                let report = match report {
                    Ok(report) => report,
                    Err(e) if spent.inspections + usage.inspections == 0 => {
                        not_started(&stores);
                        return Err(e);
                    }
                    // Something was paid: its result is judged and printed, and nothing more runs.
                    Err(e) => {
                        broken = Some(format!("`{}` could not be inspected: {e}", side.name));
                        continue;
                    }
                };
                let one = inspect::side_of(side.name, &side.selected, &report);
                counted_usd += if one.usage.cost_complete {
                    one.usage.cost_usd
                } else {
                    one.usage.cost_usd.max(side.estimate_usd)
                };
                usage.add(&one.usage);
                read.push(one);
                reports.push(report);
            }
            let Some(fault) = reports.first() else {
                stopped = broken;
                break 'all;
            };
            let mut judgement = judge::judge(&subject.case, fault, reports.get(1), args.control);
            judgement.not_judged.extend(broken.clone());
            spent.add(&usage);
            let entry = Entry {
                at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                rule: subject.case.rule.clone(),
                case: subject.case.name.clone(),
                rule_hash: subject.rule_hash.clone(),
                case_hash: subject.case.hash.clone(),
                control: args.control,
                models: models.clone(),
                backend: match &setup.backend {
                    BackendResolution::Cli => "cli",
                    _ => "api",
                }
                .to_string(),
                efficiency: Some(controls.efficiency),
                build: build_name(),
                sides: read,
                usage,
                judgement,
            };
            // Kept at once: a later repetition that ends the command cannot lose a paid result.
            // One that cannot be kept is still printed, and no more is paid for.
            if let Err(why) = record::append(&entry) {
                not_kept.push(why);
            }
            kept.push(entry);
            if let Some(why) = broken {
                stopped = Some(why);
                break 'all;
            }
            if !not_kept.is_empty() {
                stopped = Some(format!(
                    "stopped after repetition {repetition} of {}, because its result could not be \
                     kept",
                    subject.case.label()
                ));
                break 'all;
            }
        }
    }
    not_started(&stores);

    let mut rules: Vec<RuleOutcome> = Vec::new();
    for ((subject, mut kept), older) in subjects.iter().zip(kept).zip(older) {
        let case = &subject.case;
        // From memory, so that a file that cannot be read now loses nothing that was paid for.
        let result = record::of_case(
            &kept,
            &subject.rule_hash,
            &case.hash,
            &case.name,
            case.accepted(),
        );
        let runs = kept.split_off(older);
        if rules.last().is_none_or(|r| r.rule != case.rule) {
            rules.push(RuleOutcome {
                rule: case.rule.clone(),
                runs: Vec::new(),
                usage: Usage::none(),
                standing: Standing::NoResult,
                severity: SeverityProof::NoCase,
                cases: Vec::new(),
            });
        }
        if let Some(rule) = rules.last_mut() {
            runs.iter().for_each(|e| rule.usage.add(&e.usage));
            rule.runs.extend(runs);
            rule.cases.push(result);
            (rule.standing, rule.severity) = record::of_rule(&rule.cases);
        }
    }
    let verdicts: Vec<Verdict> = rules
        .iter()
        .flat_map(|r| &r.runs)
        .map(|e| e.judgement.verdict)
        .collect();
    let exit_code = exit_code_of(&verdicts, stopped.is_some());
    Ok(Outcome {
        control: args.control,
        estimate_usd: total,
        limit_usd: limit,
        rules,
        usage: spent,
        stopped,
        not_kept,
        exit_code,
    })
}

/// One rule as `--status` lists it.
#[derive(Debug, Clone, Serialize)]
pub struct StatusLine {
    pub rule: String,
    /// Over all cases of the rule.
    pub standing: Standing,
    /// Whether the results show that a serious case is rated so.
    pub severity: SeverityProof,
    pub cases: Vec<CaseStatus>,
    /// The models a run without a model flag would use now. A proof says nothing about another one.
    pub models_now: Vec<String>,
    /// Tokens and cost of everything kept for the rule.
    pub usage: Usage,
}

/// One case of a rule as `--status` lists it.
#[derive(Debug, Clone, Serialize)]
pub struct CaseStatus {
    #[serde(flatten)]
    pub result: CaseResult,
    /// The newest judged repetition that is no control run.
    pub newest: Option<Entry>,
    /// The newest judged control run.
    pub control: Option<Entry>,
}

/// What the kept results say about `rules`, or about every rule with a case or a result. No call.
pub async fn status(rules: &[String], cases: Option<PathBuf>) -> Result<Vec<StatusLine>, String> {
    let library = library().await?;
    let root = cases.unwrap_or_else(case::cases_root);
    let ids = if rules.is_empty() {
        let mut all = case::rules_with_a_case(&root).map_err(|e| e.to_string())?;
        all.extend(record::rules());
        all.sort();
        all.dedup();
        all
    } else {
        let ids = wanted(rules);
        // A rule that is gone but has a case or a result is known, and its proof out of date.
        let unknown: Vec<String> = ids
            .iter()
            .filter(|id| library.get_by_id(id).is_none())
            .filter(|id| !record::rules().contains(id) && !root.join(id).is_dir())
            .map(|id| format!("{id} is not a rule of the library, and nothing is kept for it."))
            .collect();
        if !unknown.is_empty() {
            return Err(unknown.join("\n"));
        }
        ids
    };
    let models_now = models_of(&RunControls::default());
    let mut out = Vec::new();
    for id in ids {
        let entries = record::read(&id)?;
        // A rule or a case folder that is gone has no hash, so every result of it is out of date.
        let rule_hash = library
            .get_by_id(&id)
            .map(camerata_rules::Rule::content_hash)
            .unwrap_or_default();
        let cases: Vec<(String, String, Accepted)> = if root.join(&id).is_dir() {
            case::load(&root, &id)
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|c| (c.name.clone(), c.hash.clone(), c.accepted()))
                .collect()
        } else {
            let names: BTreeSet<&String> = entries.iter().map(|e| &e.case).collect();
            let gone = |name: &String| (name.clone(), String::new(), Accepted::default());
            names.into_iter().map(gone).collect()
        };
        let newest = |case: &str, control: bool| {
            entries
                .iter()
                .rev()
                .find(|e| {
                    e.case == case
                        && e.control == control
                        && e.judgement.verdict != Verdict::NotJudged
                })
                .cloned()
        };
        let results: Vec<CaseResult> = cases
            .iter()
            .map(|(name, hash, accepted)| {
                record::of_case(&entries, &rule_hash, hash, name, *accepted)
            })
            .collect();
        let (standing, severity) = record::of_rule(&results);
        let mut usage = Usage::none();
        entries.iter().for_each(|e| usage.add(&e.usage));
        out.push(StatusLine {
            standing,
            severity,
            cases: results
                .into_iter()
                .map(|result| CaseStatus {
                    newest: newest(&result.case, false),
                    control: newest(&result.case, true),
                    result,
                })
                .collect(),
            rule: id,
            models_now: models_now.clone(),
            usage,
        });
    }
    Ok(out)
}

/// The exit code of a run with these verdicts. Every verdict is named, so a new one cannot pass
/// without a decision.
fn exit_code_of(verdicts: &[Verdict], stopped: bool) -> i32 {
    let failed = verdicts.iter().any(|v| match v {
        Verdict::Failed
        | Verdict::RatedTooLow
        | Verdict::RatedTooSevere
        | Verdict::SeverityUnclear
        | Verdict::FoundButHeld
        | Verdict::PulledToTheRule => true,
        Verdict::Passed | Verdict::NotFound | Verdict::SeenWithoutTheRule | Verdict::NotJudged => {
            false
        }
    });
    if failed {
        EXIT_FAILED
    } else if stopped || verdicts.contains(&Verdict::NotJudged) {
        EXIT_CANNOT_JUDGE
    } else {
        EXIT_PASSED
    }
}

/// The command line: run, print, return the exit code.
pub async fn run(args: ProveArgs, json: bool) -> i32 {
    match Box::pin(prove(args)).await {
        Ok(outcome) => {
            if json {
                print_json(&outcome);
            } else {
                print!("{}", report::text(&outcome));
            }
            outcome.exit_code
        }
        Err(why) => {
            eprintln!("{why}");
            EXIT_CANNOT_JUDGE
        }
    }
}

/// `--status`: print what is kept, return the exit code.
pub async fn run_status(rules: Vec<String>, cases: Option<PathBuf>, json: bool) -> i32 {
    match Box::pin(status(&rules, cases)).await {
        Ok(lines) => {
            if json {
                print_json(&lines);
            } else {
                print!("{}", report::status_text(&lines));
            }
            if lines.iter().all(|l| l.standing == Standing::Proven) {
                EXIT_PASSED
            } else {
                EXIT_FAILED
            }
        }
        Err(why) => {
            eprintln!("{why}");
            EXIT_CANNOT_JUDGE
        }
    }
}

fn print_json(value: &impl Serialize) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"))
    );
}

#[cfg(test)]
mod tests_judge;
#[cfg(test)]
mod tests_record;
