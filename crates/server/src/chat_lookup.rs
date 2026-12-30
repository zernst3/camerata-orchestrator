//! The chat's look-ups in the code of the finding asked about: find a name, open a piece of a
//! file, both at the inspected commit.
//!
//! The request names a finding, never a repository or a commit: both are read from the inspection
//! here, so an answer steered by hostile text cannot reach another repository or another state of
//! this one. The working tree is never read in the commit's place.
//!
//! Nothing here is a second reader. The place, the path check, the exclusion list and the
//! redaction are the ones of the code viewer ([`crate::client_source::read::source_for_read`],
//! [`crate::onboard::source_file`], [`crate::onboard::symbol_refs`]). The rule for client material
//! is the chat's own ([`chat_lock`]) and runs before anything is read. Nothing is stored and no
//! model is called.
//!
//! What comes back stands between marks ([`crate::prompt_frame`]). Everything from the repository
//! is inside them, file names included.

use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use camerata_api_types::chat_look_up::{
    is_mark, CodeAccess, LookUp, LookUpReq, LookUpResp, LookedUp, Place, FIND_MAX_LINES,
    LOOK_UPS_PER_QUESTION, OPEN_MAX_LINES,
};
use camerata_api_types::symbol::is_valid_symbol;

use crate::chat_finding::read_refusal;
use crate::client_source::git::is_full_sha;
use crate::client_source::read::{project_owns_repo, source_for_read, SourceRead};
use crate::inspections::InspectionEntry;
use crate::onboard::finding_context::FindingContextOutcome;
use crate::onboard::redact::redact_visible;
use crate::onboard::source_file::{read_bytes, redacted_lines, Origin, MAX_VIEWER_BYTES};
use crate::onboard::Finding;
use crate::prompt_frame::{frame_untrusted, with_seed, with_untrusted_clause, FrameNonce};
use crate::routes::{chat_lock, ChatReq};
use crate::AppState;

/// How long one look-up may take.
const TIME_LIMIT: Duration = Duration::from_secs(15);

/// The most text one opened piece has, in bytes: about the size of the chat's largest piece.
const OPEN_MAX_BYTES: usize = 14_000;
/// A longer line is cut.
const LINE_MAX_CHARS: usize = 1_000;

const NO_COMMIT: &str = "The inspection did not record which commit it read.";
const COMMIT_GONE: &str = "The inspected commit is not in the local copy of the repository.";
const TOO_SLOW: &str = "This took too long and was stopped.";
const NO_SUCH_NAME: &str =
    "This cannot be searched for. A name has only letters, digits and _ $ - . : in it.";
/// The name was found, and no line of it can be shown.
const NOT_SHOWN: &str = "The name is there, but its line is too long to be shown here or the \
                         name of its file cannot be read.";
const NO_SUCH_PLACE: &str = "This is not a path inside the repository.";
const LEFT_OUT: &str =
    "The inspection leaves this file out, because it is generated, comes from outside or was \
     excluded by agreement.";
const MARK_IN_TEXT: &str = "The result could not be marked as coming from the repository.";

// ── What stands with the finding ──────────────────────────────────────────────────────────

/// `text`, all that the review holds about a finding, between marks and with what they mean, and
/// what the chat may do with the finding's code. The same text gets the same marks for as long as
/// the server runs, so a second question about the finding sends the same words.
pub(crate) async fn with_code_access(
    state: &AppState,
    project: &crate::project::Project,
    entry: &InspectionEntry,
    f: &Finding,
    text: &str,
    shown: Option<Place>,
) -> (String, CodeAccess) {
    let nonce = with_seed(Some(seed()), async {
        FrameNonce::generate_avoiding(&[text])
    })
    .await;
    let framed = format!(
        "{}\n\n{}",
        with_untrusted_clause(String::new(), &nonce).trim_start(),
        frame_untrusted(&nonce, "the finding", text)
    );
    let (commit, refused) = match source_of(state, project, entry, f).await {
        Ok((_, sha)) => (sha, None),
        Err(why) => (String::new(), Some(why)),
    };
    let access = CodeAccess {
        mark: nonce.as_str().to_string(),
        commit,
        shown,
        refused,
    };
    (framed, access)
}

/// Random, drawn once per process.
fn seed() -> [u8; crate::prompt_frame::NONCE_BYTES] {
    static SEED: std::sync::OnceLock<[u8; crate::prompt_frame::NONCE_BYTES]> =
        std::sync::OnceLock::new();
    *SEED.get_or_init(|| {
        let mut bytes = [0u8; crate::prompt_frame::NONCE_BYTES];
        getrandom::getrandom(&mut bytes).expect("the operating system has a random source");
        bytes
    })
}

/// The folder and the commit `f` was seen in, or why its code cannot be read.
async fn source_of(
    state: &AppState,
    project: &crate::project::Project,
    entry: &InspectionEntry,
    f: &Finding,
) -> Result<(std::path::PathBuf, String), String> {
    // The viewer's own test: a project in its first review owns a repository through its
    // inspection, before the rules are saved.
    if !project_owns_repo(state, project, &f.repo) {
        return Err("The finding's repository does not belong to this project.".to_string());
    }
    let Some(sha) = entry.sha_for(&f.repo).filter(|s| is_full_sha(s)) else {
        return Err(NO_COMMIT.to_string());
    };
    let read = source_for_read(state, Some(&project.id), &f.repo, Some(sha)).await;
    match read {
        Ok(SourceRead::Git { dir, sha, .. }) => {
            if crate::client_source::git::commit_exists(&dir, &sha).await {
                Ok((dir, sha))
            } else {
                Err(COMMIT_GONE.to_string())
            }
        }
        Ok(SourceRead::Deleted { .. }) => {
            Err("The local copy of the repository was deleted.".to_string())
        }
        // The resolver's reason names a folder on this computer; a model is not told that.
        Ok(SourceRead::Unresolved { .. }) => {
            Err("The repository has no folder on this computer.".to_string())
        }
        Ok(SourceRead::WorkingTree { .. }) => Err(NO_COMMIT.to_string()),
        Err(refusal) => Err(refusal.message),
    }
}

// ── The route ─────────────────────────────────────────────────────────────────────────────

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "ok": false, "code": code, "message": message })),
    )
        .into_response()
}

/// `POST /api/projects/:id/chat/look-up[?inspection=<id>]`. Reads only.
pub(crate) async fn look_up_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<crate::served_inspection::InspectionQuery>,
    Json(req): Json<LookUpReq>,
) -> Response {
    let Some(project) = state.projects.get(&id) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "no_such_project",
            "There is no such project.",
        );
    };
    if !is_mark(&req.mark) {
        return refuse(
            StatusCode::BAD_REQUEST,
            "invalid_mark",
            "The mark is not one this app made.",
        );
    }
    if req.look_ups.is_empty() || req.look_ups.len() > LOOK_UPS_PER_QUESTION {
        return refuse(
            StatusCode::BAD_REQUEST,
            "too_many_look_ups",
            &format!("One question has 1 to {LOOK_UPS_PER_QUESTION} look-ups."),
        );
    }
    let entry = match crate::served_inspection::served(&state, &id, q.id()) {
        Ok(Some(shown)) => shown.entry,
        Ok(None) => {
            return refuse(
                StatusCode::NOT_FOUND,
                "no_inspection",
                "The project has no inspection yet.",
            )
        }
        Err(r) => return r,
    };
    // What is read goes to this model: the chat's rule for client material decides first.
    let ask = ChatReq {
        project_id: Some(id.clone()),
        model: req.model.clone(),
        ..ChatReq::default()
    };
    if let Err(refusal) = chat_lock(&state, &ask, &req.model) {
        return refusal.into_response();
    }
    let (_, reviewed) = crate::edits::routes::review_of(&state, &id, &entry);
    let findings = &reviewed.report().findings;
    let Some(f) = findings.iter().find(|f| f.site_key == req.key).cloned() else {
        return refuse(
            StatusCode::NOT_FOUND,
            "no_such_row",
            "The inspection has no such row.",
        );
    };
    let source = source_of(&state, &project, &entry, &f).await;
    let nonce = FrameNonce::from_mark(&req.mark);
    let mut looked_up = Vec::with_capacity(req.look_ups.len());
    state
        .usage_ledger
        .record_code_look_ups(req.look_ups.len() as u64);
    for look_up in req.look_ups {
        let read = match &source {
            Err(why) => Err(why.clone()),
            Ok((dir, sha)) => {
                let one = look_up_at(&state, &id, &f.repo, dir, sha, &look_up);
                tokio::time::timeout(TIME_LIMIT, one)
                    .await
                    .unwrap_or_else(|_| Err(TOO_SLOW.to_string()))
            }
        };
        looked_up.push(answered(&nonce, look_up, read));
    }
    Json(LookUpResp { looked_up }).into_response()
}

// ── One look-up ───────────────────────────────────────────────────────────────────────────

/// What one look-up read: the places, whether there was more and the lines for the model.
struct Read {
    places: Vec<Place>,
    more: bool,
    lines: String,
    /// What the model is told outside the marks. Nothing from the repository stands in it.
    told: String,
}

/// The look-up with its text for the model.
fn answered(nonce: &FrameNonce, look_up: LookUp, read: Result<Read, String>) -> LookedUp {
    let asked = match &look_up {
        LookUp::Find { name } => format!("find: {name}"),
        LookUp::Open { path, from, to } => format!("open: {path} {from}-{to}"),
    };
    // The model wrote this line, but it can have copied it from the repository.
    let asked = redact_visible(&asked).replace(['\n', '\r'], " ");
    let read = match read {
        Ok(read) if read.lines.contains(nonce.as_str()) || asked.contains(nonce.as_str()) => {
            Err(MARK_IN_TEXT.to_string())
        }
        other => other,
    };
    let (told, body, places, more, refused) = match read {
        Ok(r) => (r.told, r.lines, r.places, r.more, None),
        Err(why) => (
            format!("It did not run, so nothing was found out: {why}"),
            String::new(),
            Vec::new(),
            false,
            Some(why),
        ),
    };
    let mut text = format!("{told}\n");
    if !asked.contains(nonce.as_str()) {
        text.push_str(&frame_untrusted(nonce, &asked, &body));
    }
    LookedUp {
        look_up,
        refused,
        places,
        more,
        text,
    }
}

async fn look_up_at(
    state: &AppState,
    project_id: &str,
    repo: &str,
    dir: &std::path::Path,
    sha: &str,
    look_up: &LookUp,
) -> Result<Read, String> {
    let scope = crate::onboard::scope::scope_for_read(state, Some(project_id));
    match look_up {
        LookUp::Find { name } => {
            if !is_valid_symbol(name) {
                return Err(NO_SUCH_NAME.to_string());
            }
            let repo = repo.to_string();
            let admit = std::sync::Arc::new(move |path: &str| scope.admits(&repo, path));
            let (mut hits, mut more) =
                crate::onboard::symbol_refs::find_at_commit(dir, sha, name, admit)
                    .await
                    .map_err(|o| reason_of(&o))?;
            if hits.len() > FIND_MAX_LINES {
                hits.truncate(FIND_MAX_LINES);
                more = true;
            }
            if hits.is_empty() && more {
                return Err(NOT_SHOWN.to_string());
            }
            let told = match (hits.len(), more) {
                (0, _) => "The search ran. This name does not stand in any file the inspection \
                           covers."
                    .to_string(),
                (n, false) => format!("The search ran. All lines with this name: {n}."),
                (1, true) => "The search ran. The first line; there are more.".to_string(),
                (n, true) => format!("The search ran. The first {n} lines; there are more."),
            };
            // The lines are redacted; their paths are not yet.
            let lines = hits
                .iter()
                .map(|h| format!("{}:{}: {}\n", redact_visible(&h.path), h.line, h.text))
                .collect();
            let places = hits
                .into_iter()
                .map(|h| Place {
                    path: h.path,
                    from: h.line,
                    to: h.line,
                })
                .collect();
            Ok(Read {
                places,
                more,
                lines,
                told,
            })
        }
        LookUp::Open { path, from, to } => {
            if read_refusal(&[repo.to_string()], repo, path).is_some() {
                return Err(NO_SUCH_PLACE.to_string());
            }
            let extra = crate::onboard::files::extra_exclude_dirs();
            if !scope.admits(repo, path) || crate::onboard::files::is_noise_path(path, &extra) {
                return Err(LEFT_OUT.to_string());
            }
            let bytes = read_bytes(Origin::Git { dir, sha }, path, MAX_VIEWER_BYTES)
                .await
                .map_err(|r| reason_of(&r.into()))?;
            // The whole file is redacted and then cut, so a key that began above the piece is
            // still seen as one.
            let lines =
                tokio::task::spawn_blocking(move || redacted_lines(bytes, MAX_VIEWER_BYTES))
                    .await
                    .map_err(|_| TOO_SLOW.to_string())?
                    .map_err(|r| reason_of(&r.into()))?;
            let total = lines.len();
            if *from == 0 || *from > total || to < from {
                return Err(format!("The file has {total} lines and not these."));
            }
            let wanted = (*to).min(total).min(from + OPEN_MAX_LINES - 1);
            let mut numbered = String::new();
            let mut to = *from;
            for n in *from..=wanted {
                let line = numbered_line(n, &lines[n - 1]);
                if n > *from && numbered.len() + line.len() > OPEN_MAX_BYTES {
                    break;
                }
                numbered.push_str(&line);
                to = n;
            }
            let short = if to < wanted {
                " The lines after them did not fit."
            } else {
                ""
            };
            Ok(Read {
                places: vec![Place {
                    path: path.clone(),
                    from: *from,
                    to,
                }],
                more: false,
                lines: redact_visible(&numbered).into_owned(),
                told: format!("Lines {from} to {to} of the {total} lines of this file.{short}"),
            })
        }
    }
}

fn numbered_line(n: usize, line: &str) -> String {
    match line.char_indices().nth(LINE_MAX_CHARS) {
        Some((at, _)) => format!("{n}: {}... (the line goes on)\n", &line[..at]),
        None => format!("{n}: {line}\n"),
    }
}

/// A failed read in words for the model and the reviewer. A search that failed is never "nothing
/// found".
fn reason_of(outcome: &FindingContextOutcome) -> String {
    match outcome {
        FindingContextOutcome::FileMissing => "There is no such file at the inspected commit.",
        FindingContextOutcome::NotUtf8 => "The file is not text.",
        FindingContextOutcome::TooLarge | FindingContextOutcome::TooLargeToView => {
            "The file is too large to open here."
        }
        FindingContextOutcome::PathTraversal => NO_SUCH_PLACE,
        FindingContextOutcome::CommitUnavailable => COMMIT_GONE,
        FindingContextOutcome::SearchTooSlow => TOO_SLOW,
        FindingContextOutcome::Busy => "Too many reads of the code are running.",
        _ => "The search could not run.",
    }
    .to_string()
}

#[cfg(test)]
mod tests;
