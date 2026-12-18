//! `camerata inspect --plan-only`: what a real run would take on, printed as figures, with no
//! model call, no network, no credential read and nothing saved.
//!
//! The command line resolves its flags into the plan's inputs (the checks, the rule selection,
//! the backend and the baseline) and hands them to [`camerata_server::run_plan::plan`], the one
//! computation the app's pre-flight route calls too, so the two never diverge. It never opens the
//! state folder for writing: no run, no ledger, no rooms on disk, no copy of client code. What it
//! prints is counts, sizes and paths relative to the repository, never file text.

use std::fmt::Write as _;

use camerata_server::ai_audit::ScanMode;
use camerata_server::llm::resolve_backend;
use camerata_server::run_plan::{PlanInputs, BASIS};

use super::{curated_rule_selection, validate_args, InspectArgs, InspectError};

/// The figures, then `Ok` when a real run would start and an error naming why it would not.
/// The text goes to `sink` in one piece, before the result is returned, so a refusal still prints
/// what it was measured on. No model seam is taken: nothing here has a model to call.
pub async fn run_plan_only_with(
    args: InspectArgs,
    has_api_key: bool,
    sink: &(dyn Fn(&str) + Sync),
) -> Result<(), InspectError> {
    let tools = camerata_server::pinned_tools::ToolEnv::product().map_err(InspectError::Failed)?;
    run_plan_only_with_tools(args, has_api_key, sink, &tools).await
}

/// [`run_plan_only_with`] with the tooling folder explicit, so a test can show the tool list
/// over a temporary folder. The list only reads the folder: nothing is downloaded or installed.
pub async fn run_plan_only_with_tools(
    args: InspectArgs,
    has_api_key: bool,
    sink: &(dyn Fn(&str) + Sync),
    tools: &camerata_server::pinned_tools::ToolEnv,
) -> Result<(), InspectError> {
    let (text, verdict) = plan(args, has_api_key, tools).await?;
    sink(&text);
    verdict
}

/// Production entry point. The key is not looked up: `--plan-only` never reads the credential
/// store, so a missing key is not reported here (a real run refuses it).
pub async fn run_plan_only(args: InspectArgs) -> Result<(), InspectError> {
    super::refuse_unfit_build_for_client(
        args.client_engagement,
        &camerata_server::run_store::engine_pin::BuildId::current(),
    )?;
    run_plan_only_with(args, true, &|text| crate::out!("{text}")).await
}

async fn plan(
    args: InspectArgs,
    has_api_key: bool,
    tools: &camerata_server::pinned_tools::ToolEnv,
) -> Result<(String, Result<(), InspectError>), InspectError> {
    // Intel Macs are not supported (the owner's ruling): a plan says so in one line, as a run does.
    if let Some(line) = tools.machine_refusal() {
        return Err(InspectError::Failed(line.to_string()));
    }
    // #592: the repo folders a run would read, as the run fixes them, so a plan names each repo
    // (and so reads each exclusion pattern) the way the run does.
    let args = super::repo_folders::pinned(args, None)?;
    validate_args(&args, has_api_key)?;
    let mut controls = args.run_controls()?;
    let sources = args.resolve_sources()?;
    let names: Vec<String> = sources.iter().map(|(n, _)| n.clone()).collect();
    controls.scope = controls
        .scope
        .clone()
        .check_names(&names)
        .map_err(|why| InspectError::Failed(format!("--exclude: {why}")))?;
    let (refusal, warnings) =
        camerata_server::onboard::scope::start_checks(&sources, &controls.scope).await;
    if let Some(why) = refusal {
        let patterns = controls.scope.patterns();
        let why = super::repo_folders::with_rename_advice(why, &args, &names, patterns);
        return Err(InspectError::Failed(why));
    }

    let scan = camerata_server::onboard::scan_repos(&sources, Vec::new(), &controls.scope).await;
    let selected = curated_rule_selection(&scan.proposed_rules);
    let (_ai, _mechanical, preview_rules, corpus, corpus_load_failures) =
        camerata_server::split_scannable_rules(selected.clone()).await;
    // The tool set a real run provisions before its first model call (#587): the SAME server
    // computation, read-only here (nothing is downloaded or installed by a plan).
    let required = camerata_server::pinned_tools::required_tool_set(
        &sources,
        &preview_rules,
        corpus.as_ref(),
        &controls.scope,
        true,
    );
    let tool_list = camerata_server::pinned_tools::tool_set_report(tools, &required);
    // What this run still needs from the system git, refused plainly without it (#587): the
    // check a real run makes beside the machine check.
    let git_refusal = tools.git_refusal(&sources);

    let requested = if args.batch {
        Some(ScanMode::Batch)
    } else if args.realtime {
        Some(ScanMode::Parallel)
    } else {
        None
    };
    // A baseline is looked for read only.
    let (manifest_path, _) = args.state_paths();
    let incremental =
        !args.full && camerata_server::run_plan::prior_baseline_exists(&manifest_path);
    let plan = camerata_server::run_plan::plan(PlanInputs {
        sources,
        selected,
        corpus,
        corpus_load_failures,
        controls,
        backend: args.backend,
        backend_resolution: resolve_backend(args.backend, has_api_key),
        requested_mode: requested,
        model: args.model.clone(),
        calibration_model: args.calibration_model.clone(),
        incremental,
        client_engagement: args.client_engagement,
        start_warnings: warnings,
        // `camerata inspect` has no project: every stage at its default effort (#866).
        stage_efforts: camerata_api_types::limits::StageEfforts::default(),
    })
    .await
    .map_err(InspectError::Failed)?;

    let mut out = String::new();
    writeln!(
        out,
        "camerata inspect --plan-only: figures only. No model call, no network, no credential \
         read, nothing saved."
    )
    .ok();
    writeln!(
        out,
        "cost basis: {BASIS}. API key: not checked (a real run refuses without one)."
    )
    .ok();
    out.push_str(&plan.text);
    writeln!(
        out,
        "\n{} (a real run provisions these first)",
        super::TOOLS_HEADING
    )
    .ok();
    out.push_str(&tool_list.render());
    let mut verdict = match plan.refusal {
        Some(why) => Err(InspectError::Failed(why)),
        None => Ok(()),
    };
    if let Some(why) = git_refusal {
        writeln!(out, "\n{why}").ok();
        verdict = Err(InspectError::Failed(why));
    }
    if verdict.is_ok() && args.client_engagement {
        if let Some(entry) = tool_list.cannot_provision().first() {
            if let camerata_server::pinned_tools::ComponentState::CannotProvision(why) =
                &entry.state
            {
                verdict = Err(InspectError::Failed(format!(
                    "this client inspection would not start: {} {} cannot be provisioned on \
                     this machine: {why}",
                    entry.component.name(),
                    entry.component.version(),
                )));
            }
        }
    }
    Ok((out, verdict))
}
