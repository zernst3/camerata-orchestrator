//! `camerata inspect --recheck-saved <RUN>`: finish a saved, incomplete inspection on this build by
//! re-checking and re-exporting from its saved report, using every saved model result as it was
//! saved. The work is `camerata_server::run_store::recheck`; this file derives its inputs the way
//! the inspection did, calls it, and exports through the same release gate a normal run does. If
//! the gate refuses the command stops with its refusal and writes no export.
//!
//! A complete run (#646) is rechecked into a new sealed report version: its released package is
//! never written over (`--export` must name a file that does not exist), the earlier report is kept
//! under its seal before the new one replaces it, and a recheck that changes nothing writes nothing.

use std::path::PathBuf;
use std::sync::Arc;

use camerata_server::run_store as rs;
use camerata_server::run_store::recheck::{
    recheck_saved_run, ModelCalls, ReaskFlag, RecheckError, RecheckInputs, Rechecked,
};
use camerata_server::run_store::ExportRefusal;

use super::{
    api_key_present, finish_run, release_product_export, render_ledger_summary, save_ledger,
    InspectArgs, InspectError, InspectOutcome, Seams,
};

/// Production entry point: the key and the credential store are the real ones. `reask` is the
/// count given to `--reask-failed-judge` (`None` when the flag is not given).
pub async fn run_recheck_saved(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
    reask: Option<usize>,
    judge_rule_fits: bool,
) -> Result<InspectOutcome, InspectError> {
    run_recheck_saved_with_store(
        &camerata_server::credentials::KeyringCredentialStore,
        run,
        repos,
        export,
        max_cost_usd,
        reask,
        judge_rule_fits,
    )
    .await
}

/// [`run_recheck_saved`] with the credential store handed in. Ctrl+C and SIGTERM stop a recheck's
/// re-ask as they stop a run (#583).
pub async fn run_recheck_saved_with_store(
    store: &dyn camerata_server::credentials::CredentialStore,
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
    reask: Option<usize>,
    judge_rule_fits: bool,
) -> Result<InspectOutcome, InspectError> {
    super::operator_stop::run_stoppable(super::operator_stop::spawn_stop_listener(), |control| {
        camerata_server::operator_stop::with_run_control(
            control,
            Box::pin(recheck_saved_inspect(
                run,
                repos,
                export,
                max_cost_usd,
                reask,
                judge_rule_fits,
                store,
                Seams {
                    resume: None,
                    llm: None,
                    preflight_sink: &|text| print!("{text}"),
                    tools: None,
                },
            )),
        )
    })
    .await
}

/// The model of a recheck run with `--reask-failed-judge`, built on its first call. Until then the
/// credential store is never asked: a recheck that settles everything from the run's stored
/// replies makes no call and needs no key (#604). The first call prints one line saying a key is
/// needed and why, reads the key, applies the client-engagement key rule and builds the real model.
struct LazyLlm<'a> {
    /// The calls the recheck said it makes, before its first one: the reason the line names (#863).
    calls: &'a std::sync::OnceLock<ModelCalls>,
    creds: &'a dyn camerata_server::credentials::CredentialStore,
    backend: camerata_server::llm::ProjectBackend,
    client_engagement: bool,
    usage: Arc<camerata_server::usage_ledger::UsageLedger>,
    notice: &'a (dyn Fn(&str) + Sync),
    /// Where each Claude Code session this model starts is listed, before its call is made
    /// (#889): the saved run's own list, so "Delete source" finds the files a recheck's calls
    /// leave.
    sessions: camerata_server::llm::SessionSink,
    built: std::sync::OnceLock<Result<camerata_server::llm::Llm, String>>,
}

impl LazyLlm<'_> {
    fn model(&self) -> anyhow::Result<&camerata_server::llm::Llm> {
        let built = self.built.get_or_init(|| {
            (self.notice)(&key_notice(self.calls.get()));
            let has_api_key = api_key_present(self.creds);
            if self.client_engagement {
                super::require_api_key_for_client_inspection(self.backend, has_api_key)
                    .map_err(|e| e.to_string())?;
            }
            let backend = match camerata_server::llm::resolve_backend(self.backend, has_api_key) {
                camerata_server::llm::BackendResolution::Api => camerata_server::llm::Backend::Api,
                _ => camerata_server::llm::Backend::Cli,
            };
            Ok(
                camerata_server::onboard::build_llm(self.creds, backend, Some(self.usage.clone()))
                    .with_session_sink(self.sessions.clone()),
            )
        });
        built.as_ref().map_err(|e| anyhow::anyhow!("{e}"))
    }
}

/// The line printed as the API key is read: the calls it is read for (#863), from what the
/// recheck said it makes. A recheck that said nothing is not given a reason it did not state.
fn key_notice(calls: Option<&ModelCalls>) -> String {
    let calls = calls.copied().unwrap_or_default();
    let reask = |n: usize| {
        format!(
            "{n} clone check part(s) need a new model call (the stored reply cannot be read, \
             --reask-failed-judge)"
        )
    };
    let fit = |n: usize| {
        format!("the rule fit judge is asked about {n} finder-named id(s) (--judge-rule-fits)")
    };
    let reason = match (calls.clone_parts, calls.rule_fit_ids) {
        (0, 0) => "the model calls this recheck makes".to_string(),
        (c, 0) => format!("a clone check re-ask: {}", reask(c)),
        (0, f) => format!("the rule fit calls: {}", fit(f)),
        (c, f) => format!(
            "a clone check re-ask and the rule fit calls: {} and {}",
            reask(c),
            fit(f)
        ),
    };
    format!("The API key is read from the credential store now, for {reason}.\n")
}

#[async_trait::async_trait]
impl camerata_server::llm::LlmPort for LazyLlm<'_> {
    async fn complete(
        &self,
        req: camerata_server::llm::LlmRequest,
    ) -> anyhow::Result<camerata_server::llm::LlmResponse> {
        camerata_server::llm::LlmPort::complete(self.model()?, req).await
    }
    async fn complete_streaming(
        &self,
        req: camerata_server::llm::LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<camerata_server::llm::LlmResponse> {
        camerata_server::llm::LlmPort::complete_streaming(self.model()?, req, on_delta).await
    }
    /// The recheck never batches, so nothing downcasts this to the concrete model.
    fn as_any(&self) -> &dyn std::any::Any {
        &()
    }
}

fn failed(e: RecheckError) -> InspectError {
    match e {
        RecheckError::AlreadyComplete(m) => InspectError::AlreadyComplete(m),
        RecheckError::Refused(m) => InspectError::Failed(m),
    }
}

/// What a recheck derives from the saved run and the checkout, the way the inspection did.
struct Derived {
    run_id: String,
    args: InspectArgs,
    controls: camerata_server::cost_cap::RunControls,
    sources: Vec<(String, PathBuf)>,
    selected: Vec<camerata_server::onboard::SelectedRule>,
    corpus: Option<camerata_rules::RuleSet>,
    pin: camerata_server::run_store::engine_pin::EnginePin,
    ledger_file: PathBuf,
    /// The run is complete (#646): its client package was released, at `released`.
    complete: bool,
    /// A client package was released from the run (#646): it is complete, or a recheck of it once
    /// complete has since ended held or refused ([`rs::RunRecord::has_released_package`]). Every
    /// recheck of such a run writes its export only to a file that does not exist yet.
    has_released_package: bool,
    /// The export path the run was started with: where its package was written.
    released: PathBuf,
}

/// Read the saved run and derive its inputs. Reads only: no model, no credential.
async fn derive(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
) -> Result<Derived, InspectError> {
    let project_key = match repos {
        [] => None,
        [one] => Some(camerata_server::scan_cache::state_dir::repo_state_key(one)),
        many => Some(camerata_server::scan_cache::state_dir::project_state_key(
            many,
        )),
    };
    let run_id = rs::resolve_run(run, project_key.as_deref(), rs::RunOrigin::Cli)
        .map_err(|e| InspectError::Failed(e.to_string()))?;
    let record = rs::read_record(&run_id).map_err(|e| InspectError::Failed(e.to_string()))?;
    if record.origin == rs::RunOrigin::Cockpit {
        return Err(InspectError::Failed(format!(
            "run {run_id} was started from the cockpit; `camerata inspect --recheck-saved` \
             rechecks runs started from the command line"
        )));
    }
    super::repo_folders::refuse_repeatability_pass(&run_id, record.origin, "--recheck-saved")?;
    // #592: restored like a resume and a rerun, so a run saved with a relative repo folder is
    // refused rather than read against this process's current folder.
    let mut args = super::repo_folders::saved_args(&run_id, &record.args)?;
    let released = args.export.clone();
    if let Some(export) = export {
        args.export = export;
    }
    if max_cost_usd.is_some() {
        args.max_cost_usd = max_cost_usd;
    }
    let mut controls = args.run_controls()?;
    let sources = args.resolve_sources()?;
    let names: Vec<String> = sources.iter().map(|(n, _)| n.clone()).collect();
    controls.scope = controls
        .scope
        .clone()
        .check_names(&names)
        .map_err(|why| InspectError::Failed(format!("--exclude: {why}")))?;

    // The rules the run selected, derived the way the inspection derived them (the tree is
    // unchanged, which the recheck verifies before it relies on this).
    // #1787: the run's own languages, whatever is switched on or off since.
    let parking = record
        .pin
        .as_ref()
        .map(rs::engine_pin::EnginePin::language_parking)
        .unwrap_or_default();
    let scan = camerata_server::onboard::scan_repos_parked(
        &sources,
        Vec::new(),
        &controls.scope,
        parking.clone(),
    )
    .await;
    let live_selected = super::curated_rule_selection(&scan.proposed_rules);
    let (_ai_only, _excluded, _preview_rules, live_corpus, load_failures) =
        camerata_server::split_scannable_rules_parked(live_selected.clone(), parking.clone()).await;
    // #816: a recheck starts no run on a rule library that did not load in full either.
    camerata_server::refuse_short_rule_library(&load_failures)
        .map_err(|refusal| InspectError::Failed(refusal.message))?;
    // #633: the recheck checks and exports with the run's own rules as sealed (its rule
    // snapshot), never the live library, and selects from them the way the inspection selected:
    // a rule the live library added, dropped or moved to another domain never changes which rules
    // the run had on its checklist. A run saved before snapshots were kept has none and is
    // checked against the live library, which the pin check holds to the run's own digest. A
    // snapshot that is there and does not verify refuses: the live library never stands in for it.
    let (selected, corpus) = match rs::rule_snapshot::read_run(&run_id) {
        Ok(snapshot) => {
            let rules = snapshot.rules.parked_by(parking);
            let repo_domains: Vec<(String, Vec<String>)> = scan
                .stacks
                .iter()
                .map(|s| {
                    (
                        s.repo.clone(),
                        camerata_server::onboard::propose::domains_for_stack(s),
                    )
                })
                .collect();
            let selected = super::curated_rule_selection(
                &camerata_server::onboard::propose_rules_from_library(&rules, &repo_domains),
            );
            (selected, Some(rules))
        }
        Err(refusal)
            if matches!(
                refusal.kind,
                rs::rule_snapshot::RefusalKind::Missing
                    | rs::rule_snapshot::RefusalKind::NoPin
                    | rs::rule_snapshot::RefusalKind::NoRules
            ) =>
        {
            (live_selected, live_corpus)
        }
        Err(refusal) => {
            // The refusal names its own fix when it has one (a build that reads the field).
            let next = match refusal.kind {
                rs::rule_snapshot::RefusalKind::Dropped { .. } => "",
                _ => " Run a new inspection to finish this work.",
            };
            return Err(InspectError::Failed(format!(
                "{refusal} A recheck uses only the rules the run ran with, never the live rule \
                 library, so nothing was changed.{next}"
            )));
        }
    };
    let pin = rs::engine_pin::EnginePin::for_run(corpus.as_ref(), &controls);
    let (_manifest, ledger_file) = args.state_paths();
    Ok(Derived {
        run_id,
        args,
        controls,
        sources,
        selected,
        corpus,
        pin,
        ledger_file,
        complete: record.settled_complete(),
        has_released_package: record.has_released_package(),
        released,
    })
}

/// `--recheck-saved <RUN> --dry-run`: what the recheck would do. Makes no call, reads no
/// credential and writes nothing; prints counts only.
pub async fn plan_saved_inspect(
    run: &str,
    repos: &[PathBuf],
    reask: Option<usize>,
    judge_rule_fits: bool,
) -> Result<String, InspectError> {
    let d = derive(run, repos, None, None).await?;
    let inputs = RecheckInputs {
        run_id: d.run_id.clone(),
        sources: &d.sources,
        selected: &d.selected,
        corpus: d.corpus.as_ref(),
        controls: &d.controls,
        pin: d.pin,
        client_engagement: d.args.client_engagement,
        ledger_file: &d.ledger_file,
        reask: match reask {
            Some(max_parts) => ReaskFlag::Allow { max_parts },
            None => ReaskFlag::Off,
        },
        judge_rule_fits,
        model_calls: None,
    };
    camerata_server::run_store::recheck::plan_saved_run(&inputs)
        .await
        .map_err(failed)
}

/// [`run_recheck_saved`] with its credential store and seams explicit. A model handed in through
/// `seams.llm` is the only model the recheck may ask, and only for a clone check part the flag
/// allows.
#[allow(clippy::too_many_arguments)]
pub async fn recheck_saved_inspect(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
    reask: Option<usize>,
    judge_rule_fits: bool,
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
) -> Result<InspectOutcome, InspectError> {
    // With `--reask-failed-judge` or `--judge-rule-fits` the recheck may ask a model, so it is a
    // paid run: on a machine Camerata does not run on (an Intel Mac) it is refused first, before
    // any model call.
    if reask.is_some() || judge_rule_fits {
        if let Some(line) = super::machine_refusal(seams.tools) {
            return Err(InspectError::Failed(line.to_string()));
        }
    }
    let d = derive(run, repos, export, max_cost_usd).await?;
    // The export is written last, to a folder that must be there: refused before anything is read
    // or changed.
    let export_dir = d
        .args
        .export
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    if !export_dir.is_dir() {
        return Err(InspectError::Failed(format!(
            "the folder for the export ({}) does not exist; make it first. Nothing was read or \
             changed.",
            export_dir.display()
        )));
    }
    // A released package stays exactly as released (#417, #646): a recheck of a run that released
    // one, complete or held since, writes a new export only to a file that does not exist yet.
    if d.has_released_package {
        let same = |a: &std::path::Path, b: &std::path::Path| {
            a == b
                || matches!(
                    (a.canonicalize(), b.canonicalize()),
                    (Ok(x), Ok(y)) if x == y
                )
        };
        if same(&d.args.export, &d.released) || d.args.export.exists() {
            return Err(InspectError::Failed(format!(
                "run {} released a package, and the released package stays as it was released. \
                 Give --export with a file name that does not exist yet for the new report \
                 version. Nothing was read or changed.",
                d.run_id
            )));
        }
    }
    let complete = d.complete;
    let has_released_package = d.has_released_package;
    let Derived {
        run_id,
        args,
        controls,
        sources,
        selected,
        corpus,
        pin,
        ledger_file,
        ..
    } = d;

    // A model is handed to the recheck only when the flag could use one, and even then it is built
    // (and the credential read) by its first call, which the recheck makes only once a failed
    // clone check part is confirmed to need one (#604).
    let usage = Arc::new(camerata_server::usage_ledger::UsageLedger::new());
    let model_calls = std::sync::OnceLock::new();
    // `--judge-rule-fits` (#616) may ask a model too: the rule fit judge.
    let may_ask = reask.is_some() || judge_rule_fits;
    let lazy = match (may_ask, seams.llm) {
        (true, None) => Some(LazyLlm {
            calls: &model_calls,
            creds,
            backend: args.backend,
            client_engagement: args.client_engagement,
            usage,
            notice: seams.preflight_sink,
            sessions: camerata_server::session_lists::sink_for_run_dir(
                &rs::runs_dir().join(&run_id),
            ),
            built: std::sync::OnceLock::new(),
        }),
        _ => None,
    };
    let llm: Option<&dyn camerata_server::llm::LlmPort> = match (may_ask, seams.llm, lazy.as_ref())
    {
        (false, _, _) => None,
        (true, Some(scripted), _) => Some(scripted),
        (true, None, Some(lazy)) => Some(lazy),
        (true, None, None) => None,
    };
    let inputs = RecheckInputs {
        run_id: run_id.clone(),
        sources: &sources,
        selected: &selected,
        corpus: corpus.as_ref(),
        controls: &controls,
        pin,
        client_engagement: args.client_engagement,
        ledger_file: &ledger_file,
        reask: match reask {
            Some(max_parts) => ReaskFlag::Allow { max_parts },
            None => ReaskFlag::Off,
        },
        judge_rule_fits,
        model_calls: Some(&model_calls),
    };
    let mut preflight = String::new();
    let rechecked = recheck_saved_run(&inputs, llm, &mut |text| {
        (seams.preflight_sink)(text);
        preflight.push_str(text);
    })
    .await
    .map_err(failed)?;
    let Rechecked {
        report,
        store,
        record: rerun,
        lines,
        unchanged,
        keep_released,
    } = rechecked;
    // A recheck of a complete run that changed nothing writes no new version (#646): the store
    // puts the run's record back when it is dropped, and nothing else was written.
    if unchanged {
        return Err(InspectError::AlreadyComplete(format!(
            "run {run_id} is complete and this build changed nothing in its report, so no new \
             report version was written and no export was made"
        )));
    }
    // Before the released report is replaced, it is kept beside it under its seal (#646). A
    // saved report that is a version not yet released replaces nothing a client holds.
    let keep_earlier_version = || -> Result<(), InspectError> {
        if let Some(seal) = &keep_released {
            rs::keep_report_version(store.dir(), seal).map_err(|e| {
                InspectError::Failed(format!(
                    "the earlier report version could not be kept ({e}); nothing was replaced \
                     and the run is left as it was found"
                ))
            })?;
        }
        Ok(())
    };
    let failure_report = camerata_server::failure_report::build(&report);
    let failure_lines = failure_report.stderr_lines();
    let ledger_summary = render_ledger_summary(&report.ledger, &report.failed_passes, args.verbose);
    let model_record = camerata_server::ModelRecord::anthropic(args.backend)
        .with_client_engagement(args.client_engagement)
        .with_models_from(&report.provenance);

    // The release gate: bytes come back only when every check passed. A refusal ends the command
    // here: nothing is exported and the saved report is left as the first build wrote it.
    let released = match release_product_export(
        &report,
        corpus.as_ref(),
        &controls.review,
        Some(model_record),
        &args.client,
        !args.client_engagement,
        &camerata_server::export_recheck::RepoClones::from_sources(sources.iter().cloned()),
        // #897: the folders the run recorded its repo folders leading to stay roots too.
        &super::repo_folders::operator_roots(
            &args,
            &super::repo_folders::recorded_folders(&store.record().repos),
        ),
    )
    .await
    {
        Ok(released) => released,
        Err(e) => {
            // The release gate alone refused (the engine's own checks all passed, or the recheck
            // would have ended before here): the finished work is saved and the run ends as a
            // normal inspection ends when its gate blocks, with the client export held. The
            // owner's review of what the gate names happens on the saved run.
            // A complete run keeps its released version unless the gate's only refusal is the
            // decisions the new rows need (#646): any other block changes nothing.
            if complete
                && matches!(e, InspectError::ReleaseBlocked(_))
                && super::export_refusal_of(&e) != ExportRefusal::HeldForDecisions
            {
                return Err(e);
            }
            if matches!(e, InspectError::ReleaseBlocked(_)) {
                keep_earlier_version()?;
                // A complete run whose new version is held for decisions reads as held BEFORE its
                // report is replaced (#646): a kill or a failed final write after the replacement
                // leaves a version not yet released, never a complete run with a report no client
                // received.
                if let Err(werr) = store.hold_complete_before_replacing() {
                    return Err(InspectError::Failed(format!(
                        "the release gate held the new version and the run's record could not be \
                         updated ({werr}); nothing was saved and the run is left as it was found"
                    )));
                }
                // A held run whose gate now refuses for another reason stops reading as held
                // BEFORE its report is replaced (fail closed against a kill or a failed final
                // write after the replacement).
                if super::export_refusal_of(&e) != ExportRefusal::HeldForDecisions {
                    if let Err(werr) = store.demote_held_to_export_refused() {
                        return Err(InspectError::Failed(format!(
                            "the release gate refused and the run's record could not be updated \
                             ({werr}); nothing was saved and the run is left as it was found"
                        )));
                    }
                }
                let report_path = store.dir().join(rs::REPORT_FILE);
                if let Err(werr) = rs::write_report(&report_path, &report) {
                    return Err(InspectError::Failed(format!(
                        "the release gate refused and the rechecked report could not be saved \
                         ({}: {werr}); the run is left as it was found",
                        report_path.display()
                    )));
                }
                save_ledger(&ledger_file, &report.ledger);
                if let Err(werr) =
                    camerata_server::failure_report::write(&ledger_file, &failure_report)
                {
                    eprintln!("camerata inspect: could not write the failure report: {werr}");
                }
                store.keep_changes();
                // The finish below writes the whole record, the rerun and its note included, so
                // it is the one write whose failure is said (once, by `finish_run`).
                let _committed = store.commit_recheck(rerun, None);
                finish_run(Some(&store), &report, false, super::export_refusal_of(&e));
                return Err(e);
            }
            // Any other refusal changes nothing: the store puts the run's record back when it
            // is dropped.
            let run_notes = store.record().notes;
            return Err(match e {
                InspectError::Incomplete(refusal) => {
                    InspectError::IncompleteRun(Box::new(super::IncompleteRun {
                        refusal,
                        ledger_summary,
                        ledger_path: ledger_file,
                        failure_lines,
                        run_id: Some(run_id),
                        run_notes,
                    }))
                }
                other => other,
            });
        }
    };

    // The gate passed. The export is written first, to a temporary file beside it and then
    // renamed, and checked; only then do the rechecked report and ledger replace the saved ones.
    // Any failure before that leaves the saved run as it was found.
    let tmp = args.export.with_file_name(format!(
        ".{}.recheck-tmp",
        args.export
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    keep_earlier_version()?;
    let write_export = || -> std::io::Result<()> {
        std::fs::write(&tmp, &released.bytes)?;
        if std::fs::metadata(&tmp)?.len() != released.bytes.len() as u64 {
            return Err(std::io::Error::other("the export was not written in full"));
        }
        if has_released_package {
            // Never over an existing file, even one made since the check above: a link fails
            // when the name is taken.
            std::fs::hard_link(&tmp, &args.export)?;
            std::fs::remove_file(&tmp)
        } else {
            std::fs::rename(&tmp, &args.export)
        }
    };
    if let Err(e) = write_export() {
        let _ = std::fs::remove_file(&tmp);
        return Err(InspectError::Failed(format!(
            "could not write {}: {e}; the saved run was not changed",
            args.export.display()
        )));
    }
    let report_path = store.dir().join(rs::REPORT_FILE);
    if let Err(e) = rs::write_report(&report_path, &report) {
        return Err(InspectError::Failed(format!(
            "the export was written but the rechecked report could not be saved ({}: {e}); the \
             run is left as it was found",
            report_path.display()
        )));
    }
    save_ledger(&ledger_file, &report.ledger);
    if let Err(e) = camerata_server::failure_report::write(&ledger_file, &failure_report) {
        eprintln!("camerata inspect: could not write the failure report: {e}");
    }
    store.keep_changes();
    // The finish writes the whole record, the rerun and its note included: its failure is the one
    // that is said (once, by `finish_run`).
    let _committed = store.commit_recheck(rerun, Some(&args.export));
    finish_run(Some(&store), &report, true, ExportRefusal::None);
    let run_notes = store.record().notes;
    let release_gate = format!(
        "release gate: passed ({} checks)",
        released.report.checks.len()
    );
    let mut summary = ledger_summary;
    for line in &lines {
        summary.push_str(&format!("\nrecheck: {line}"));
    }
    Ok(InspectOutcome {
        export_path: args.export,
        export_zip_bytes: released.bytes.len(),
        backend: args.backend,
        batch: args.batch,
        actual_usage: report.actual_usage.clone(),
        findings_count: report.findings.len(),
        ledger_summary: summary,
        ledger_path: ledger_file,
        release_gate,
        stage_telemetry: report.ledger.stage_telemetry().cloned(),
        preflight: (!preflight.is_empty()).then_some(preflight),
        efficiency: controls.efficiency,
        cost_cap: report.ledger.cost_cap().cloned(),
        outage: report.ledger.outage().cloned(),
        incomplete_reasons: report.incomplete_reasons(),
        failure_lines,
        run_id: Some(run_id),
        run_notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_server::credentials::{CredentialError, CredentialStore};
    use camerata_server::llm::{LlmPort, LlmRequest, ProjectBackend};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    struct Counting(AtomicUsize);

    impl CredentialStore for Counting {
        fn set(&self, _: &str, _: &str) -> Result<(), CredentialError> {
            Ok(())
        }
        fn get(&self, _: &str) -> Result<Option<String>, CredentialError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
        fn delete(&self, _: &str) -> Result<(), CredentialError> {
            Ok(())
        }
    }

    /// The key is read by the first call and not before: building the model asks nothing, the
    /// first call prints one line saying why a key is needed and then reads it, and a later call
    /// neither prints again nor fails differently.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn the_key_is_read_only_by_the_first_call_after_one_printed_line() {
        let _no_keychain = camerata_test_env::EnvGuard::set("CAMERATA_NO_KEYCHAIN", "1");
        let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        let store = Counting(AtomicUsize::new(0));
        let said: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let sink = |text: &str| said.lock().unwrap().push(text.to_string());
        let calls = std::sync::OnceLock::new();
        let lazy = LazyLlm {
            calls: &calls,
            creds: &store,
            backend: ProjectBackend::Api,
            client_engagement: true,
            usage: Arc::new(camerata_server::usage_ledger::UsageLedger::new()),
            notice: &sink,
            sessions: camerata_server::llm::SessionSink::new(),
            built: std::sync::OnceLock::new(),
        };
        assert_eq!(store.0.load(Ordering::SeqCst), 0, "built, nothing asked");
        assert!(said.lock().unwrap().is_empty());
        let first = lazy.complete(LlmRequest::new("x".to_string())).await;
        assert!(first.is_err(), "a client run with no key refuses the call");
        assert!(store.0.load(Ordering::SeqCst) >= 1, "the key was read");
        assert_eq!(said.lock().unwrap().len(), 1, "one line, once");
        assert!(said.lock().unwrap()[0].contains("API key"));
        let asked = store.0.load(Ordering::SeqCst);
        let _ = lazy.complete(LlmRequest::new("y".to_string())).await;
        assert_eq!(store.0.load(Ordering::SeqCst), asked, "not read again");
        assert_eq!(said.lock().unwrap().len(), 1, "not said again");
    }

    /// #889: a recheck's model call is on the saved run's list, on disk, BEFORE the call is made:
    /// the stand-in `claude` reads the list while it runs and finds its own session id on it.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn a_rechecks_model_calls_are_listed_on_the_runs_list_before_they_are_made() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("model-sessions.jsonl");
        let seen = dir.path().join("seen-before-the-call");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // Copies the list as it is when the call starts, then answers.
        let script = format!(
            "#!/bin/sh\n[ -n \"$CAMERATA_FAKE_WARM\" ] && exit 0\ncat > /dev/null\ncp '{}' '{}' 2>/dev/null\n\
             echo '{{\"type\":\"result\",\"is_error\":false,\"result\":\"{{}}\",\"total_cost_usd\":0,\"usage\":{{\"input_tokens\":1,\"output_tokens\":1}}}}'\n",
            list.display(),
            seen.display()
        );
        let claude = bin.join("claude");
        std::fs::write(&claude, script).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        // not a Camerata binary: the stand-in model CLI, run once so the OS checks it before the
        // call that is timed.
        let _ = std::process::Command::new("sh")
            .arg(&claude)
            .env("CAMERATA_FAKE_WARM", "1")
            .status();
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let _path = camerata_test_env::EnvGuard::set("PATH", path);
        let _no_keychain = camerata_test_env::EnvGuard::set("CAMERATA_NO_KEYCHAIN", "1");
        let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        let store = Counting(AtomicUsize::new(0));
        let sink = |_: &str| {};
        let calls = std::sync::OnceLock::new();
        let lazy = LazyLlm {
            calls: &calls,
            creds: &store,
            backend: ProjectBackend::Cli,
            client_engagement: false,
            usage: Arc::new(camerata_server::usage_ledger::UsageLedger::new()),
            notice: &sink,
            sessions: camerata_server::session_lists::sink_for_run_dir(dir.path()),
            built: std::sync::OnceLock::new(),
        };
        lazy.complete(LlmRequest::new("the prompt".to_string()).with_model("claude-sonnet-5-5"))
            .await
            .expect("the stand-in answers");
        let before = camerata_server::session_lists::read_list(&seen).unwrap();
        assert_eq!(
            before.len(),
            1,
            "the session was on the list when the call started"
        );
        let after = camerata_server::session_lists::read_list(&list).unwrap();
        assert_eq!(after, before, "and it is the only one");
    }

    /// #863: the line that reads the key names the calls it is read for, as the recheck said them:
    /// the rule fit calls, a clone check re-ask or both, and no reason the recheck did not state.
    #[test]
    fn the_key_line_names_the_calls_it_is_read_for() {
        let fit = key_notice(Some(&ModelCalls {
            clone_parts: 0,
            rule_fit_ids: 3,
        }));
        assert!(fit.contains("for the rule fit calls"), "{fit}");
        assert!(fit.contains("3 finder-named id(s)"), "{fit}");
        assert!(!fit.contains("clone check"), "{fit}");
        let reask = key_notice(Some(&ModelCalls {
            clone_parts: 2,
            rule_fit_ids: 0,
        }));
        assert!(reask.contains("for a clone check re-ask"), "{reask}");
        assert!(reask.contains("2 clone check part(s)"), "{reask}");
        assert!(!reask.contains("rule fit"), "{reask}");
        let both = key_notice(Some(&ModelCalls {
            clone_parts: 1,
            rule_fit_ids: 4,
        }));
        assert!(
            both.contains("for a clone check re-ask and the rule fit calls"),
            "{both}"
        );
        assert!(
            both.contains("1 clone check part(s)") && both.contains("4 finder-named id(s)"),
            "{both}"
        );
        let unsaid = key_notice(None);
        assert!(
            !unsaid.contains("clone check") && !unsaid.contains("rule fit"),
            "{unsaid}"
        );
        for line in [fit, reask, both, unsaid] {
            assert!(line.starts_with("The API key is read from the credential store now"));
        }
    }
}
