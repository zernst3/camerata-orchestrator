//! The focused context of ONE finding for the chat (#454): what the reviewer asks about when they
//! press "Ask about this finding" on a row.
//!
//! The review chat context ([`crate::chat_review_context`]) is a capped summary of the whole
//! inspection. This is the opposite: everything about one row, read from the SAME sealed and
//! overlaid report the review screen and the exports read ([`crate::edits::routes::review_of`]):
//!
//! 1. the rule's full text: its directive, why, enforcement kind, options and sources;
//! 2. the evidence and the suggested fix;
//! 3. why the row is held (the release gate's own holds);
//! 4. the group reviewer's columns and the stage 2 verdict (the review context's own row block);
//! 5. a possible duplicate, the row it was merged into and the rows merged into it;
//! 6. the earlier decisions on rows of the same rule;
//! 7. a wide code window: the enclosing function or [`WINDOW_RADIUS`] lines either side,
//!    whichever is larger, capped at [`WINDOW_CAP`] lines (owner answer 2026-11-30);
//! 8. what each word on the row means and the flags of the row's group ([`crate::chat_words`]).
//!
//! # Repository reads
//!
//! The code is read from the project's own clone and nowhere else: the repo must be one of the
//! project's repositories, and the path a plain relative path inside it ([`read_refusal`]; the
//! reader then refuses anything that resolves outside the clone, a symlink out of it included).
//! It is read only, and it goes through the model-input checkpoint
//! ([`crate::onboard::redact::files_for_model_with`], redaction forced on) before it is part of
//! any text, so a secret value in the file never reaches the model. A file the project's
//! exclusion list names is not read. The whole focused text then passes the checkpoint again,
//! forced on whatever the feature flag says, so nothing the reviewer typed into the review (an
//! added finding's snippet, a decision's reason) reaches the model raw either.

use std::collections::BTreeMap;

use camerata_api_types::decisions::Decision;

use crate::onboard::Finding;
use crate::report_export::ReviewedReport;

/// Lines either side of the cited line when no larger enclosing function is found.
pub(crate) const WINDOW_RADIUS: usize = 80;
/// The most lines the window holds.
pub(crate) const WINDOW_CAP: usize = 400;
/// The most earlier decisions listed.
const MAX_EARLIER: usize = 20;

/// A window of a file around the cited line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeWindow {
    /// 1-based, inclusive.
    pub start: usize,
    pub end: usize,
    /// Whether the window is the enclosing function.
    pub function: bool,
    /// The lines, numbered, the cited line marked with `>`.
    pub text: String,
}

/// The wide window around `line` (1-based) of `source`: the enclosing function or
/// [`WINDOW_RADIUS`] lines either side, whichever is larger, capped at [`WINDOW_CAP`] lines and
/// kept around the cited line. Line 0 (a whole-file problem) is the top of the file. `None` when
/// the line is past the end of the file (it changed since the inspection).
pub(crate) fn wide_window(path: &str, source: &str, line: usize) -> Option<CodeWindow> {
    let lines: Vec<&str> = source.lines().collect();
    let total = lines.len();
    if total == 0 || line > total {
        return None;
    }
    let at = line.max(1);
    let mut start = at.saturating_sub(WINDOW_RADIUS).max(1);
    let mut end = (at + WINDOW_RADIUS).min(total);
    let mut function = false;
    if line > 0 {
        if let Some(block) = camerata_checks::extract::enclosing::enclosing_block(path, source, at)
        {
            let is_fn = block.kind == camerata_checks::extract::enclosing::BlockKind::Function;
            if is_fn && block.end_line - block.start_line > end - start {
                start = block.start_line;
                end = block.end_line.min(total);
                function = true;
            }
        }
    }
    if end - start + 1 > WINDOW_CAP {
        // Keep the cited line inside, as near the middle as the bounds allow.
        let mut from = at.saturating_sub(WINDOW_CAP / 2).max(start);
        let mut to = from + WINDOW_CAP - 1;
        if to > end {
            to = end;
            from = to + 1 - WINDOW_CAP;
        }
        start = from;
        end = to;
    }
    let mut text = String::new();
    for n in start..=end {
        let marker = if n == line { ">" } else { " " };
        text.push_str(&format!("{marker} {n}: {}\n", lines[n - 1]));
    }
    Some(CodeWindow {
        start,
        end,
        function,
        text,
    })
}

/// Why a repository read is refused, or `None` when it may go ahead: the repo must be one of the
/// project's, and the path a plain relative path (no root, no drive, no `..`, no NUL). A `:`
/// elsewhere in the path is allowed.
pub(crate) fn read_refusal(
    project_repos: &[String],
    repo: &str,
    path: &str,
) -> Option<&'static str> {
    if !project_repos.iter().any(|r| r == repo) {
        return Some("not_in_project");
    }
    // A `:` is an ordinary file-name character inside a relative path; only a drive prefix
    // (`C:`) makes the path a root. The reader's jail still resolves the path inside the clone.
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let plain = !path.is_empty()
        && !path.contains('\0')
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !drive
        && path
            .split(['/', '\\'])
            .all(|part| part != ".." && part != ".");
    (!plain).then_some("outside_the_clone")
}

pub(crate) fn rule_section(rule_id: &str, rule: Option<&camerata_rules::Rule>) -> String {
    let Some(rule) = rule else {
        return format!(
            "Rule {rule_id}: its text is not in the rule corpus (a model-named or tool rule). \
             Say so if the question needs it.\n"
        );
    };
    let mut out = format!(
        "Rule {}: {}\nKind (how it is enforced): {}\nDirective: {}\n",
        rule.id.0,
        rule.title,
        rule.enforcement.as_str(),
        rule.summary.trim()
    );
    let choice = crate::choice_rules::Choice::of(rule);
    if let Some(choice) = &choice {
        out.push_str(&format!(
            "{} {}\n",
            crate::choice_rules::CHOICE_SENTENCE,
            crate::choice_rules::HARM_SENTENCE
        ));
        if choice.note_only {
            out.push_str("The rule reports nothing: it only notes which way the app does it.\n");
        }
    }
    if let Some(q) = rule
        .decision_question
        .as_deref()
        .filter(|q| !q.trim().is_empty())
    {
        out.push_str(&format!("Question it frames: {}\n", q.trim()));
    }
    if let Some(why) = rule
        .decision_why
        .as_deref()
        .filter(|w| !w.trim().is_empty())
    {
        out.push_str(&format!("Why: {}\n", why.trim()));
    }
    if !rule.options.is_empty() {
        out.push_str("Options:\n");
        for o in &rule.options {
            let default = if rule.default_option.as_deref() == Some(o.id.as_str()) {
                " (the default)"
            } else {
                ""
            };
            let fault = if crate::choice_rules::is_fault(rule.id_str(), &o.id, o.violates) {
                " (always wrong)".to_string()
            } else if choice.is_some() {
                let mark = crate::choice_rules::mark_of(rule.id_str(), &o.id, o.violates);
                format!(" ({mark})")
            } else {
                String::new()
            };
            out.push_str(&format!(
                "  - {}{default}{fault}: {} Why: {}\n",
                o.label,
                o.directive.trim(),
                o.why.trim()
            ));
        }
    }
    if !rule.sources.is_empty() {
        out.push_str("Sources:\n");
        for s in &rule.sources {
            out.push_str(&format!("  - {} {}\n", s.title, s.url));
        }
    }
    out
}

/// The focused context of the row with site key `key`, or `None` when the report has no such row.
/// `rule` is the row's rule from the corpus, `decisions` every live decision record of the
/// project, `window` the code around the cited line. The text is NOT redacted here: the route
/// passes all of it through the model-input checkpoint ([`finding_route`]).
pub(crate) fn focused_context(
    reviewed: &ReviewedReport,
    key: &str,
    rule: Option<&camerata_rules::Rule>,
    decisions: &[Decision],
    window: Option<&CodeWindow>,
) -> Option<String> {
    let findings = &reviewed.report().findings;
    let f: &Finding = findings.iter().find(|f| f.site_key == key)?;
    let holds = crate::chat_review_context::holds_by_key(reviewed);
    let mut out = String::new();
    out.push_str(&rule_section(&f.rule_id, rule));
    out.push_str("\nThe row, as the review screen shows it:\n");
    out.push_str(&crate::chat_review_context::row_block(f, &holds, None));
    out.push_str(&format!(
        "\nEvidence (the code the finding cites): {}\nExplanation: {}\n",
        crate::scan_tools::code_line::shown_code(f).trim(),
        f.detail.trim()
    ));
    match f
        .fix_specific
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(fix) => out.push_str(&format!("Suggested fix: {fix}\n")),
        None => out.push_str("Suggested fix: none recorded.\n"),
    }
    match holds.get(key) {
        Some(reasons) if !reasons.is_empty() => {
            out.push_str("Why it is held:\n");
            for (reason, detail) in reasons {
                if detail.is_empty() {
                    out.push_str(&format!("  - {}\n", reason.phrase()));
                } else {
                    out.push_str(&format!("  - {}: {detail}\n", reason.phrase()));
                }
            }
        }
        _ => out.push_str("Why it is held: it is not held.\n"),
    }
    let merged_here: Vec<&Finding> = findings
        .iter()
        .filter(|o| crate::report_export::overlay::merged_target(o) == Some(key))
        .collect();
    if !merged_here.is_empty() {
        out.push_str("Rows merged into this one:\n");
        for o in merged_here {
            out.push_str(&format!("  - {} at {}:{}\n", o.rule_id, o.path, o.line));
        }
    }
    let rule_of: BTreeMap<&str, &str> = findings
        .iter()
        .map(|o| (o.site_key.as_str(), o.rule_id.as_str()))
        .collect();
    let earlier: Vec<&Decision> = decisions
        .iter()
        .filter(|d| d.is_active() && d.key != key)
        .filter(|d| rule_of.get(d.key.as_str()) == Some(&f.rule_id.as_str()))
        .take(MAX_EARLIER)
        .collect();
    if earlier.is_empty() {
        out.push_str("Earlier decisions on this rule: none.\n");
    } else {
        out.push_str("Earlier decisions on this rule (another row each):\n");
        for d in earlier {
            let at = findings
                .iter()
                .find(|o| o.site_key == d.key)
                .map(|o| format!("{}:{}", o.path, o.line))
                .unwrap_or_default();
            out.push_str(&format!(
                "  - {at}: {:?}, reason: {}\n",
                d.state,
                d.reason.trim()
            ));
        }
    }
    match window {
        Some(w) => out.push_str(&format!(
            "\nThe code, lines {} to {} of {} ({}):\n{}",
            w.start,
            w.end,
            f.path,
            if w.function {
                "the enclosing function"
            } else {
                "around the cited line"
            },
            w.text
        )),
        None => out.push_str(
            "\nThe code could not be read from the project's clone (the file moved, is excluded \
             or the clone is gone). Say so if the question needs it.\n",
        ),
    }
    Some(out)
}

/// `?key=` of the route: the site key of the row asked about.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct FindingQuery {
    pub key: String,
    /// The inspection the row is read from; none is the latest (#790).
    #[serde(default)]
    pub inspection: Option<String>,
}

/// What the route answers.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct FocusedFinding {
    pub key: String,
    /// The focused context, for the chat's focused-finding layer.
    pub text: String,
    /// Whether the code window was read from the clone.
    pub code_read: bool,
    /// The marks `text` stands between and what the chat may look up in the code.
    #[serde(default)]
    pub code: camerata_api_types::chat_look_up::CodeAccess,
    /// The inspection the row was read from.
    #[serde(default)]
    pub inspection: String,
}

/// Whether the code of `repo` is read at a commit that some inspection recorded, and not from its
/// folder.
async fn read_at_a_commit(state: &crate::AppState, project: &str, repo: &str) -> bool {
    use crate::client_source::read::{source_for_read, SourceRead};
    let read = source_for_read(state, Some(project), repo, None).await;
    matches!(read, Ok(SourceRead::Git { .. }))
}

/// `GET /api/projects/:id/chat/finding?key=<site key>[&inspection=<id>]`: the focused context of
/// one row of the project's latest inspection, or of the inspection named. Reads only the
/// project's own clone, redacted.
pub(crate) async fn finding_route(
    axum::extract::State(state): axum::extract::State<crate::AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    axum::extract::Query(q): axum::extract::Query<FindingQuery>,
) -> axum::response::Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let refuse = |status: StatusCode, code: &str, message: &str| {
        (
            status,
            axum::Json(serde_json::json!({ "ok": false, "code": code, "message": message })),
        )
            .into_response()
    };
    let Some(project) = state.projects.get(&id) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "no_such_project",
            "There is no such project.",
        );
    };
    let latest = match crate::served_inspection::served(&state, &id, q.inspection.as_deref()) {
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
    let (_, reviewed) = crate::edits::routes::review_of(&state, &id, &latest);
    let Some(f) = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.site_key == q.key)
        .cloned()
    else {
        return refuse(
            StatusCode::NOT_FOUND,
            "no_such_row",
            "The latest inspection has no such row.",
        );
    };
    // The clone only, read only, through the model-input checkpoint (`source_of` redacts).
    // At the commit of the inspection the row is read from, as the look-ups read it. When it recorded
    // none, a commit would be another inspection's, and nothing would say so.
    let sha = latest
        .sha_for(&f.repo)
        .filter(|s| crate::client_source::git::is_full_sha(s));
    let of_another = sha.is_none() && read_at_a_commit(&state, &id, &f.repo).await;
    let window = match read_refusal(&project.repos, &f.repo, &f.path) {
        Some(_) => None,
        None if of_another => None,
        None => {
            crate::edits::routes::source_at(&state, &id, &f.repo, &f.path, sha)
                .await
                .into_iter()
                .next()
                .and_then(|(path, text)| {
                    // The checkpoint again, with redaction forced on whatever the feature flag says:
                    // the chat never sends raw code (idempotent on already redacted text).
                    let checked =
                        crate::onboard::redact::files_for_model_with(&[(path, text)], true);
                    let (_, text) = checked.into_iter().next()?;
                    wide_window(&f.path, &text, f.line)
                })
        }
    };
    let corpus = crate::routes::load_review_corpus_strict(&state, &id, Some(latest.id.as_str()))
        .await
        .ok();
    let rule = corpus.as_ref().and_then(|c| c.get_by_id(&f.rule_id));
    let decisions = state.decisions.active(&id);
    let Some(text) = focused_context(&reviewed, &q.key, rule, &decisions, window.as_ref()) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "no_such_row",
            "The latest inspection has no such row.",
        );
    };
    // What the words on the row mean and the flags of its group, from the review the screen shows.
    let words = crate::kept_review::review(&state, &id, &latest.id)
        .and_then(|kept| kept.compose(|c| c.row_with_group_flags(&q.key)))
        .map(|(row, groups)| crate::chat_words::words_section(&row, &groups))
        .unwrap_or_default();
    let text = format!("{text}{words}");
    // The WHOLE focused text goes through the model-input checkpoint with redaction forced on,
    // whatever the feature flag says: the row's text, evidence and fix, earlier decision reasons
    // and merged rows come from the overlay applied after the seal (a reviewer-added finding's
    // snippet and a decision's reason are stored as typed), and the code window. Idempotent on
    // text already redacted.
    let text = crate::onboard::redact::redact_visible(&text).into_owned();
    let shown = window
        .as_ref()
        .map(|w| camerata_api_types::chat_look_up::Place {
            path: f.path.clone(),
            from: w.start,
            to: w.end,
        });
    let (text, code) =
        crate::chat_lookup::with_code_access(&state, &project, &latest, &f, &text, shown).await;
    axum::Json(FocusedFinding {
        key: q.key,
        text,
        code_read: window.is_some(),
        code,
        inspection: latest.id,
    })
    .into_response()
}

#[cfg(test)]
mod tests;
