//! A run of the reviewer over a given list of files of one repository (#422, epic #264).
//!
//! The chosen files are owed; every other file of the repository is served for context and never
//! owed. The planner is the full inspection's own ([`super::find_repo_in`]), so a run with every
//! file chosen is a full inspection.
//!
//! The run returns its result and stores no inspection: it is given no handle on a store and it
//! does not take the project's claim on a run. The caller stores the result where it belongs. The
//! one thing it writes is the checkpoint folder the caller names, so an interrupted run pays only
//! for what is left. See `docs/design/inspect-changed-code.md`.

mod questions;
mod types;

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::audit::FindingKind;
use camerata_api_types::features::Feature;
use sha2::{Digest, Sha256};

pub use questions::{BRIEF as QUESTIONS_BRIEF, PER_SHEET as QUESTIONS_PER_SHEET};
pub use types::{
    Answer, Answered, Caller, CallerId, CallerKind, FileRead, PartRecord, Question, QuestionId,
    Read, Refused, RuleOutcome, RuleRecord, Rules, ScopedRequest, ScopedResult, SetApart,
};

use super::super::checklist;
use super::super::coverage::{FileState, PieceCoverage};
use super::scope::Scope;
use super::{FinderOptions, FinderResult};
use crate::llm::BackendResolution;
use crate::onboard::Finding;
use crate::reinspection::changed::tree;
pub use crate::reinspection::changed::tree::{Tree, TreeRefused};
pub use crate::reinspection::changed::ChosenFile;

/// Review the chosen files and answer the questions. `Err` means that nothing was run and nothing
/// was spent; a run that started always gives a result, which says what is missing.
pub async fn run_scoped(request: ScopedRequest<'_>) -> Result<ScopedResult, Refused> {
    let setup = request.setup.clone();
    let checkpoints = request.checkpoints.clone();
    let run = Box::pin(run_here(request));
    super::with_optional_finder_setup(
        setup,
        crate::checkpoint::with_only_run_checkpoints(checkpoints, run),
    )
    .await
}

/// The refusals that need no look at the folder.
fn refuse(request: &ScopedRequest<'_>, options: &FinderOptions) -> Result<(), Refused> {
    if !request.flags.is_on(Feature::InspectChangedCode) {
        return Err(Refused::SwitchedOff);
    }
    if let BackendResolution::Blocked { message } = request.backend {
        return Err(Refused::ReviewBlocked(message.clone()));
    }
    if request.chosen.is_empty() && request.questions.is_empty() {
        return Err(Refused::NothingAsked);
    }
    let mut seen = BTreeSet::new();
    for chosen in request.chosen {
        if !seen.insert(&chosen.path) {
            return Err(Refused::ChosenTwice(chosen.path.clone()));
        }
    }
    let mut ids = BTreeSet::new();
    for question in request.questions {
        if !ids.insert(&question.id) {
            return Err(Refused::AskedTwice(question.id.clone()));
        }
    }
    let models = [("the finder".to_string(), options.model.clone())];
    let controls = request.meter.controls();
    if let Some(why) = controls.refuse_if_cap_unenforceable(&models) {
        return Err(Refused::LimitNotEnforceable(why));
    }
    if request.meter.cap_reached() {
        return Err(Refused::LimitReached);
    }
    Ok(())
}

async fn run_here(request: ScopedRequest<'_>) -> Result<ScopedResult, Refused> {
    let backend = super::backend_of(request.backend);
    let controls = request.meter.controls();
    let mut options = FinderOptions {
        // The comparison of the app with its server is a later step of a full inspection. Nothing
        // here reads its lists, so the reviewer isn't asked for them.
        app_server_lists: false,
        ..super::options_for(controls, &request.rules.chosen_options, backend)
    };
    refuse(&request, &options)?;
    let tree = tree::read(&request.tree).await?;
    options.left_out = tree.left_out.clone();

    // A chosen file the inspection does not read is named with its reason; the others are read.
    let in_tree: BTreeSet<&str> = tree.files.iter().map(|(p, _)| p.as_str()).collect();
    let served: BTreeSet<String> = request
        .chosen
        .iter()
        .map(|c| c.path.clone())
        .filter(|path| in_tree.contains(path.as_str()))
        .collect();
    let mark = mark_of(&request, &options, &tree.files);
    let agent = super::agent_for_run(
        request.llm,
        controls,
        backend,
        Some(request.meter),
        &super::real_agent,
    )
    .map_err(|e| Refused::NoReviewer(e.to_string()))?;

    let found = if served.is_empty() {
        None
    } else {
        let owed = served.clone();
        let standards = request.rules.standards.clone();
        let scope = Scope::new(owed, &tree.files, mark.clone(), standards);
        Some(
            Box::pin(super::find_repo_in(
                &*agent,
                request.repo,
                &tree.files,
                request.rules.rules,
                request.rules.corpus,
                controls,
                &options,
                Some(&**request.meter),
                Some(&scope),
            ))
            .await
            .map_err(|e| Refused::NoReviewer(e.to_string()))?,
        )
    };
    let mut result = ScopedResult::of(&request);
    if let Some(found) = found {
        take_found(&mut result, found, &served);
    }
    result.files = files_read(&request, &tree, &served, &result);

    let asked = questions::Asking {
        agent: &*agent,
        repo: request.repo,
        files: &tree.files,
        corpus: request.rules.corpus,
        options: &options,
        meter: request.meter,
        mark: &mark,
    };
    let answered = Box::pin(questions::ask(&asked, request.questions)).await;
    result.answers = answered.answers;
    result.parts.extend(answered.parts);
    result.failed.extend(answered.failed);
    let opened: BTreeSet<&String> = result.parts.iter().flat_map(|p| &p.opened).collect();
    result.context_read = opened
        .into_iter()
        .filter(|path| in_tree.contains(path.as_str()) && !served.contains(*path))
        .cloned()
        .collect();
    Ok(result)
}

/// What sets the stored parts of this run apart from those of any other: who called, the commit,
/// and a digest of everything the reviewer is given. Another caller, commit, list of files, rule
/// or line of code gives another mark, and nothing stored under it is replayed.
fn mark_of(
    request: &ScopedRequest<'_>,
    options: &FinderOptions,
    files: &[(String, String)],
) -> String {
    let mut digest = Sha256::new();
    let mut add = |text: &str| {
        digest.update((text.len() as u64).to_le_bytes());
        digest.update(text.as_bytes());
    };
    add(&request.rules.library);
    add(&format!(
        "{} {} {}",
        options.model, options.applies_to_routing, options.rule_index
    ));
    let sorted = |map: &mut dyn Iterator<Item = (&String, &String)>| {
        let lines: BTreeMap<&String, &String> = map.collect();
        format!("{lines:?}")
    };
    add(&sorted(&mut request.rules.chosen_options.iter()));
    add(&sorted(&mut request.rules.standards.iter()));
    // Each rule as the run holds it, and as the reviewer reads it: the title, the severity range
    // and the options come from the library.
    let rules = request.rules.rules;
    let by_id: BTreeMap<&str, _> = rules.iter().map(|r| (r.id.as_str(), r)).collect();
    for rule in by_id.values() {
        add(&format!("{rule:?}"));
    }
    add(&checklist::build(rules, request.rules.corpus, files, false).render());
    add(&options.left_out.text());
    add("chosen");
    for path in request
        .chosen
        .iter()
        .map(|c| &c.path)
        .collect::<BTreeSet<_>>()
    {
        add(path);
    }
    add("files");
    for (path, text) in files {
        add(path);
        add(text);
    }
    let digest: String = digest
        .finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect();
    let caller = &request.caller;
    let commit = request.tree.commit.short();
    format!("{}:{}:{commit}:{digest}", caller.kind.key(), caller.id)
}

/// Sort what the planner gave into the result. A row counts only in a chosen file.
fn take_found(result: &mut ScopedResult, found: FinderResult, chosen: &BTreeSet<String>) {
    let (rows, proposed, _, failed, samples, extras) = found;
    let (thrown_out, rows) = crate::engine_discard::split_discarded(rows);
    result.set_apart.thrown_out = thrown_out;
    for row in rows {
        if says_only_what_was_seen(&row) {
            result.set_apart.about_the_repository.push(row);
        } else if chosen.contains(row.path.trim_start_matches("./")) {
            result.rows.push(row);
        } else {
            result.set_apart.outside.push(row);
        }
    }
    result.proposed = proposed;
    result.failed = failed;
    result.samples = samples;
    result.conventions = extras.conventions;
    result.rules_left_open = extras.partial_rules;
    result.notes = extras.notes;
    result.notes.extend(extras.not_a_problem_notes);
    result.parts = extras.parts;
    result.coverage = extras.coverage;
}

/// Whether the row is one of the information rows on how the repository as a whole does a thing.
/// A few changed files say nothing about that.
fn says_only_what_was_seen(row: &Finding) -> bool {
    matches!(
        row.kind,
        Some(
            FindingKind::ConventionObserved(_)
                | FindingKind::NoConvention(_)
                | FindingKind::NotAssessed(_)
        )
    )
}

/// What was read of each chosen file, in the order they were given. The trace of the run decides,
/// never the reviewer's own word.
fn files_read(
    request: &ScopedRequest<'_>,
    tree: &tree::ReadTree,
    served: &BTreeSet<String>,
    result: &ScopedResult,
) -> Vec<FileRead> {
    let state_of = |path: &str| -> Read {
        let covered = |c: &'_ PieceCoverage| c.files.get(path).cloned();
        match result.coverage.iter().find_map(covered) {
            Some(FileState::ReadInFull) => Read::InFull,
            Some(FileState::SentAgain) => Read::SentAgain,
            Some(FileState::ReadInPart(lines)) => Read::InPart(lines),
            None if !served.contains(path) => Read::NotRead(tree.why_not_read(path)),
            Some(FileState::NotReviewed) | None => Read::NotRead(
                result
                    .failed
                    .iter()
                    .find(|f| f.files.iter().any(|p| p == path))
                    .map_or_else(
                        || "The reviewer did not open it.".to_string(),
                        |f| f.reason.clone(),
                    ),
            ),
        }
    };
    request
        .chosen
        .iter()
        .map(|chosen| FileRead {
            path: chosen.path.clone(),
            reason: chosen.reason.clone(),
            read: state_of(&chosen.path),
        })
        .collect()
}
