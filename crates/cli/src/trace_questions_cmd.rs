//! `camerata trace-questions --run <id>`: run only the step that traces open questions
//! ([`camerata_server::trace_questions`]) on a finished, saved run and print what it gives, so the
//! step can be measured without a new inspection. The saved run is not changed.
//!
//! It prints how many questions there are and what they are expected to cost first, and asks
//! nothing without `--max-cost-usd`. The switch of the feature is not needed: the command is the
//! wish to run it.
//!
//! Exit codes: `0` every question was asked, `1` a call failed or was not made, `2` refused.

use camerata_server::ai_audit::agent_finder::FinderChoice;
use camerata_server::cost_cap::RunControls;
use camerata_server::credentials::CredentialStore;
use camerata_server::llm::{resolve_backend, LlmPort, ProjectBackend};
use camerata_server::trace_questions::saved;

/// Exit code: refused, nothing was asked.
pub const EXIT_REFUSED: i32 = 2;

pub struct TraceArgs {
    pub run: String,
    pub backend: ProjectBackend,
    /// The model, when it is not the one of the saved run.
    pub model: Option<String>,
    pub max_cost_usd: Option<f64>,
    pub json: bool,
    pub client_engagement: bool,
}

/// Run the command: what to print, and the exit code. `before` is told what it will cost.
pub async fn trace_questions(
    args: &TraceArgs,
    creds: &dyn CredentialStore,
    has_api_key: bool,
    llm: Option<&dyn LlmPort>,
    before: &(dyn Fn(&str) + Sync),
) -> Result<(String, i32), String> {
    if let Some(line) = camerata_server::pinned_tools::platform::run_machine_refusal(None) {
        return Err(line.to_string());
    }
    let limit = args
        .max_cost_usd
        .map(RunControls::validate_cap)
        .transpose()?;
    let mut controls = RunControls {
        efficiency: camerata_server::efficiency::EfficiencyConfig::from_env()?,
        finder: FinderChoice::Agent,
        finder_model: args.model.clone().filter(|m| !m.trim().is_empty()),
        ..RunControls::default()
    };
    if controls.finder_model.is_none() {
        let record = camerata_server::run_store::read_record(&args.run);
        let record = record.map_err(|e| e.to_string())?;
        record.models.hold_finder_model(&mut controls)?;
    }
    let model = controls.finder_model_for().to_string();
    let used = [("the finder".to_string(), model.clone())];
    let refused =
        camerata_server::client_lock::refusal(args.client_engagement, args.backend, &used);
    if let Some(why) = refused {
        return Err(format!(
            "{why} Run it with `--backend api` and an Anthropic model, or pass `--internal` if \
             this is your own development and not client work."
        ));
    }
    let saved = saved::load(&args.run).await?;
    let questions = saved.questions();
    if questions == 0 {
        let none = format!("Run {} left no question that code may settle.\n", args.run);
        return Ok((none, 0));
    }
    let estimate = saved.estimate_usd(&controls);
    before(&format!(
        "Run {} left {questions} questions open. Tracing them on {model} is estimated at about \
         ${estimate:.2}.\n",
        args.run
    ));
    let Some(limit) = limit else {
        return Err("nothing was asked: give --max-cost-usd to run it".to_string());
    };
    if estimate > limit {
        return Err(format!(
            "nothing was asked: the estimate is above --max-cost-usd (${limit:.2})"
        ));
    }
    controls.max_cost_usd = Some(limit);
    if let Some(why) = controls.refuse_if_cap_unenforceable(&used) {
        return Err(why);
    }
    let backend = resolve_backend(args.backend, has_api_key);
    let answers = saved
        .trace(&controls, &backend, creds, args.client_engagement, llm)
        .await?;
    let text = if args.json {
        let json = serde_json::to_string_pretty(&answers).map_err(|e| e.to_string())?;
        json + "\n"
    } else {
        answers.text()
    };
    Ok((text, i32::from(!answers.failed.is_empty())))
}

/// The command line: run, print, return the exit code.
pub async fn run(args: TraceArgs) -> i32 {
    let creds = camerata_server::credentials::KeyringCredentialStore;
    let has_api_key = camerata_server::credentials::anthropic_api_key(&creds).is_some();
    // What it will cost goes beside the result, which may be read by a program.
    let before = |text: &str| eprint!("{text}");
    match Box::pin(trace_questions(&args, &creds, has_api_key, None, &before)).await {
        Ok((text, code)) => {
            print!("{text}");
            code
        }
        Err(why) => {
            eprintln!("camerata trace-questions: {why}");
            EXIT_REFUSED
        }
    }
}
