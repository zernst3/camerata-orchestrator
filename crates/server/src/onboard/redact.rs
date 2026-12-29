//! Construction-time secret redaction: the ONE choke point where a secret value stops being
//! client-visible text (docs/design/2026-10-23_secret-redaction-and-release-gate.md section 4).
//!
//! The governing law: a value that matches a secret shape never appears in full in anything the
//! client receives, and never reaches a model when we can avoid it. Redaction happens ONCE, where
//! a finding is built (every producer calls [`redact_finding`] the moment the row is complete),
//! and again, as belt and braces, in [`ScanReport::seal`](super::ScanReport::seal) and
//! `report_export::sanitize_finding_text`. The release gate (`crate::release_gate`) then proves it
//! over the exact bytes shipped. Every function here is idempotent: a redacted form matches no
//! shape.
//!
//! [`files_for_model`] is the model-side half: the code a model reads is redacted too, with every
//! line number preserved, so a `path:line` the model cites still resolves.

use std::borrow::Cow;

use super::{Finding, ScanReport};
use crate::report_export::strip_zero_width;
use camerata_api_types::audit::FindingKind;

/// [`redact_visible`] for text a CLIENT receives: also masks a published documentation key
/// (see `camerata_secrets::redact_str_for_client`). Never use it for model input.
pub(crate) fn redact_visible_for_client(text: &str) -> Cow<'_, str> {
    let clean = strip_zero_width(text);
    match camerata_secrets::redact_str_for_client(&clean) {
        Cow::Owned(redacted) => Cow::Owned(redacted),
        Cow::Borrowed(_) => clean,
    }
}

/// `text` with zero-width characters stripped, then with every secret value replaced by its
/// redacted form. This is the MODEL-side redaction: a published documentation key stays readable.
/// Stripping FIRST means a zero-width character inserted inside a key cannot hide it from the
/// detector while a reader still sees the key. Borrows when nothing changed.
pub(crate) fn redact_visible(text: &str) -> Cow<'_, str> {
    let clean = strip_zero_width(text);
    let redacted = match camerata_secrets::redact_str(&clean) {
        Cow::Owned(redacted) => Some(redacted),
        Cow::Borrowed(_) => None,
    };
    redacted.map_or(clean, Cow::Owned)
}

/// Redact `text` in place. Returns the number of values replaced. Zero-width characters are
/// stripped first (see [`redact_visible`]).
pub(crate) fn redact_string(text: &mut String) -> usize {
    if let Cow::Owned(clean) = strip_zero_width(text) {
        *text = clean;
    }
    let redacted = camerata_secrets::redact_for_client(text);
    let count = redacted.redactions.len();
    if count > 0 {
        *text = redacted.text;
    }
    // Text a model wrote may quote a line of a raw file whose wallet word was on the line above
    // (#856 story 3, review round 4).
    if let Cow::Owned(masked) = mask_model_written(text) {
        *text = masked;
    }
    count
}

/// Whether a run this process works on, or has worked on, carries the raw model input mark (see
/// [`note_run_model_redaction`]). Set once and never cleared. In a test the mark is per thread.
#[cfg(not(test))]
static RUN_MARKED_RAW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    static RUN_MARKED_RAW_ON_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn set_run_marked_raw() {
    #[cfg(not(test))]
    RUN_MARKED_RAW.store(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    RUN_MARKED_RAW_ON_THIS_THREAD.with(|m| m.set(true));
}

/// A new process: forgets the mark (test only).
#[cfg(test)]
pub(crate) fn forget_run_mark_for_test() {
    RUN_MARKED_RAW_ON_THIS_THREAD.with(|m| m.set(false));
}

fn run_marked_raw() -> bool {
    #[cfg(not(test))]
    return RUN_MARKED_RAW.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    return RUN_MARKED_RAW_ON_THIS_THREAD.with(std::cell::Cell::get);
}

/// Called on every start, resume, recheck and import of a run with what its record holds
/// (`recorded`: `Some(true)` a stage ran with model redaction off, `Some(false)` none did, `None`
/// a run saved before this was recorded). Returns what the record must hold from now on: the mark
/// is set when the switch is off now and never cleared, and a run with no record keeps no record
/// (it is treated as marked). While the process works on a run that carries the mark, or on a
/// run with no record, or while the switch is off, model-written text is masked
/// ([`mask_model_written`]): a stored model reply replays in a process whose switch differs from
/// the one the model ran under (#856 story 3, review round 5).
pub(crate) fn note_run_model_redaction(recorded: Option<bool>) -> Option<bool> {
    let off_now = !files_for_model_redaction_on();
    if off_now || recorded != Some(false) {
        set_run_marked_raw();
    }
    if off_now || recorded == Some(true) {
        Some(true)
    } else {
        recorded
    }
}

/// `text` written by a model, with every 64-hex run that could be a key and every run of 12 or
/// more recovery phrase words masked as a fragment ([`camerata_secrets::redact_fragment_for_client`])
/// when model redaction is off now or a run this process works on carries the raw model input
/// mark ([`note_run_model_redaction`]): the only cases in which a model can have read such a key
/// and quoted it. Borrows when neither holds (nothing changes) or nothing is masked. A masked
/// row may lose an unnamed digest.
pub(crate) fn mask_model_written(text: &str) -> Cow<'_, str> {
    if files_for_model_redaction_on() && !run_marked_raw() {
        return Cow::Borrowed(text);
    }
    camerata_secrets::redact_fragment_for_client(text)
}

fn redact_option(text: &mut Option<String>) -> usize {
    text.as_mut().map_or(0, redact_string)
}

/// Redact every client-visible free-text field of a finding IN PLACE: `snippet`, `detail`,
/// `fix_specific`, `calibration_rationale`, every `captures` value, every `also_locations`
/// snippet and headline, and the string payload of the finding's kind. Returns the number of values replaced.
/// Idempotent. Called by every producer the moment a row is complete.
pub(crate) fn redact_finding(f: &mut Finding) -> usize {
    let mut count = redact_string(&mut f.snippet)
        + redact_string(&mut f.detail)
        + redact_option(&mut f.fix_specific)
        + redact_option(&mut f.calibration_rationale);
    for value in f.captures.values_mut() {
        count += redact_string(value);
    }
    for site in &mut f.also_locations {
        count += redact_string(&mut site.snippet);
        count += redact_string(&mut site.headline);
    }
    count += match &mut f.kind {
        Some(FindingKind::Deviation(d)) => redact_string(&mut d.convention_label),
        Some(FindingKind::ConventionObserved(c)) => redact_string(&mut c.convention_label),
        Some(FindingKind::NoConvention(n)) => n
            .observed_options
            .iter_mut()
            .map(|option| redact_string(&mut option.label))
            .sum(),
        Some(FindingKind::NotAssessed(n)) => redact_string(&mut n.reason_detail),
        Some(FindingKind::Defect) | None => 0,
    };
    count
}

/// [`redact_finding`] over a slice. Returns the total number of values replaced.
pub(crate) fn redact_findings(findings: &mut [Finding]) -> usize {
    findings.iter_mut().map(redact_finding).sum()
}

/// The ONE way a code line becomes a snippet: trim, redact, THEN cap at `max` chars. Redacting
/// before the cap means a cap can never cut a secret in half and leave a prefix plus a partial
/// body that neither the redactor nor the release gate could recognise.
pub(crate) fn snippet_from_line(line: &str, max: usize) -> String {
    redact_visible_for_client(line.trim())
        .chars()
        .take(max)
        .collect()
}

/// [`snippet_from_line`] that, when the redacted line is longer than `max`, shows a window of
/// `max` characters around the first redacted value instead of the head of the line: on a
/// minified 100 KB line the head says nothing about the secret. Still redacted first, still at
/// most `max` characters, and the masked form is always whole inside the window. A line with no
/// redacted value (a hit from a rule that is not secret-shaped) keeps the head of the line.
pub(crate) fn snippet_around_secret(line: &str, max: usize) -> String {
    let trimmed = line.trim();
    let clean = strip_zero_width(trimmed);
    if clean.chars().count() <= max {
        return snippet_from_line(line, max);
    }
    let redacted = camerata_secrets::redact_for_client(&clean);
    let Some(first) = redacted.redactions.first() else {
        return snippet_from_line(line, max);
    };
    // Nothing before the first value changed, so its byte start is the same in the output.
    let start_byte = first.span.start.min(redacted.text.len());
    let at = redacted.text[..start_byte].chars().count();
    let form = first.form.chars().count();
    let lead = if form >= max {
        0
    } else {
        ((max - form) / 2).min(at)
    };
    redacted.text.chars().skip(at - lead).take(max).collect()
}

/// [`snippet_around_secret`] for a line whose file was redacted as a whole (#856 story 3):
/// `masked` is that line cut from the redacted file, `raw` the same line as read. A value whose
/// shape needs context (a wallet key whose wallet word is on the line above) is already masked in
/// `masked` and cannot be found again in it, so the window centres on the first character where
/// the two lines differ, which is where the first masked form starts. The text shown still comes
/// only from `masked`, redacted once more on its own, so nothing raw is ever cut into the window.
/// When the lines do not differ, this is [`snippet_around_secret`] of `masked`.
pub(crate) fn snippet_around_masked(raw: &str, masked: &str, max: usize) -> String {
    let clean = strip_zero_width(masked.trim());
    if clean.chars().count() <= max {
        return snippet_from_line(masked, max);
    }
    let shown: Vec<char> = redact_visible_for_client(&clean).chars().collect();
    let read: Vec<char> = strip_zero_width(raw.trim()).chars().collect();
    let at = shown
        .iter()
        .zip(&read)
        .take_while(|(shown, read)| shown == read)
        .count();
    if at == shown.len() && shown.len() == read.len() {
        return snippet_around_secret(masked, max);
    }
    let tail = shown[at..]
        .iter()
        .rev()
        .zip(read[at..].iter().rev())
        .take_while(|(shown, read)| shown == read)
        .count();
    let form = shown.len() - at - tail;
    let lead = if form >= max {
        0
    } else {
        ((max - form) / 2).min(at)
    };
    shown.iter().skip(at - lead).take(max).collect()
}

/// Redact every model-written string of a deep-tier report: the lens prose and error, the SOC-2
/// gap rows, the threat rows and the deep-security findings. Used on the way into a stored
/// [`ScanReport`] and again by the deep-report export, which reads the report back from the job
/// store. Returns the number of values replaced. Idempotent.
pub(crate) fn redact_deep_report(deep: &mut crate::ai_audit::DeepReport) -> usize {
    let mut count = redact_string(&mut deep.disclaimer);
    for lens in &mut deep.lenses {
        count += redact_string(&mut lens.summary);
        count += redact_option(&mut lens.error);
        count += redact_findings(&mut lens.security_findings);
        for gap in &mut lens.soc2_gaps {
            count += redact_string(&mut gap.control);
            count += redact_string(&mut gap.title);
            count += redact_string(&mut gap.status);
            count += redact_string(&mut gap.observed);
            count += redact_string(&mut gap.gap);
        }
        for threat in &mut lens.threats {
            count += redact_string(&mut threat.component);
            count += redact_string(&mut threat.kind);
            count += redact_string(&mut threat.threat);
            count += redact_string(&mut threat.category);
            count += redact_string(&mut threat.mitigation);
        }
    }
    count
}

/// `text` with every absolute local path cut down to its file name (the report is read by the
/// client, who has no use for the auditor's directory layout). Repository-relative paths and
/// URLs are left alone.
fn scrub_machine_paths(text: &str) -> String {
    crate::dep_audit::scrub_local_paths(text, std::path::Path::new(""))
}

/// Redact the text of one recommendation. Returns the number of values replaced.
pub(crate) fn redact_recommendation(rec: &mut crate::ai_audit::RuleRecommendation) -> usize {
    let mut count = redact_option(&mut rec.evidence);
    count += redact_string(&mut rec.recommendation_reasoning);
    for option in &mut rec.observed_options {
        count += redact_string(&mut option.label);
    }
    count
}

/// Redact ScanReport-level text that bypasses `Finding`: the per-rule recommendations
/// (`evidence`, `recommendation_reasoning`, observed option labels), coverage notes, failed
/// passes, the AI error and block reason, the report message, the proposed rules' text, and the
/// deep tier's prose. Returns the number of values replaced.
pub(crate) fn redact_report_text(report: &mut ScanReport) -> usize {
    let mut count = 0;
    // The by-rule view and the per-(rule, repo) list carry the same kinds of text.
    for rec in report
        .recommendations
        .values_mut()
        .chain(report.recommendations_by_repo.iter_mut())
    {
        count += redact_recommendation(rec);
    }
    for note in &mut report.coverage_notes {
        count += redact_string(&mut note.message);
    }
    // The failure text comes straight from a tool or the model service and is printed under
    // Coverage, so a path on the machine that ran the scan goes too, after any secret does.
    for pass in &mut report.failed_passes {
        count += redact_string(&mut pass.reason);
        pass.reason = scrub_machine_paths(&pass.reason);
    }
    count += redact_option(&mut report.ai_error);
    count += redact_option(&mut report.ai_blocked_reason);
    for text in [&mut report.ai_error, &mut report.ai_blocked_reason]
        .into_iter()
        .flatten()
    {
        *text = scrub_machine_paths(text);
    }
    count += redact_option(&mut report.message);
    for rule in &mut report.proposed_rules {
        count += redact_string(&mut rule.title);
        count += redact_option(&mut rule.decision_question);
        count += redact_option(&mut rule.decision_why);
        for option in &mut rule.options {
            count += redact_string(&mut option.label);
            count += redact_string(&mut option.directive);
            count += redact_string(&mut option.why);
        }
    }
    if let Some(deep) = &mut report.deep {
        count += redact_deep_report(deep);
    }
    count += report.ledger.redact_text(&mut redact_string);
    count
}

/// One sentence appended to every system prompt that carries client code, so the model reads a
/// redacted value as deliberate, not as a bug in the code, and never reproduces one.
pub(crate) const MODEL_REDACTION_NOTICE: &str = "\n\nCredential values in the code appear as \
`prefix\u{2026}tail (N chars)`; this is deliberate redaction, not a bug in the code. Never reproduce \
a credential value; refer to it by its variable name and line.";

/// The file set the MODEL tiers read. Same paths, same line count, every secret value replaced by
/// its redacted form (`sb_secret_…WvXy (51 chars)`). The deterministic floor and the
/// architectural checkers keep reading the RAW set (they must still FIND the secret); only what
/// leaves the machine is redacted. Honors the `model_prompt_redaction` flag (default ON), which is
/// read from the environment only, never from a config file in a client repo.
pub(crate) fn files_for_model(files: &[(String, String)]) -> Vec<(String, String)> {
    files_for_model_with(files, files_for_model_redaction_on())
}

/// The flag as [`files_for_model`] reads it: the operator's environment, or, in a test, OFF for
/// the test's own thread while a [`RedactionOffOnThisThread`] is held (a route test switches it
/// off without touching the process environment the other tests share).
fn files_for_model_redaction_on() -> bool {
    #[cfg(test)]
    if REDACTION_OFF_ON_THIS_THREAD.with(std::cell::Cell::get) {
        return false;
    }
    crate::feature_flags::model_prompt_redaction_enabled()
}

#[cfg(test)]
thread_local! {
    static REDACTION_OFF_ON_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BYTES_MASKED_ON_THIS_THREAD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The bytes [`files_for_model`] searched for secrets on this thread since the last call. The
/// search is most of the time a pre-flight takes, so a test can hold how much of it is done.
#[cfg(test)]
pub(crate) fn take_bytes_masked_on_this_thread() -> usize {
    BYTES_MASKED_ON_THIS_THREAD.with(std::cell::Cell::take)
}

/// While held, [`files_for_model`] on this thread behaves as if the operator had switched
/// `model_prompt_redaction` off. Test only; drive the code under test on the same thread (a
/// `current_thread` runtime).
#[cfg(test)]
pub(crate) struct RedactionOffOnThisThread(());

#[cfg(test)]
impl RedactionOffOnThisThread {
    pub(crate) fn hold() -> Self {
        REDACTION_OFF_ON_THIS_THREAD.with(|off| off.set(true));
        Self(())
    }
}

#[cfg(test)]
impl Drop for RedactionOffOnThisThread {
    fn drop(&mut self) {
        REDACTION_OFF_ON_THIS_THREAD.with(|off| off.set(false));
    }
}

/// [`files_for_model`] with the flag decided by the caller (the pure, testable core). When
/// `enabled` is false the raw set is returned and a warning is logged: raw client code is
/// leaving the machine.
pub(crate) fn files_for_model_with(
    files: &[(String, String)],
    enabled: bool,
) -> Vec<(String, String)> {
    if !enabled {
        tracing::warn!(
            files = files.len(),
            "model_prompt_redaction is OFF: raw code, secret values included, is being sent to \
             the model (CAMERATA_FEATURE_MODEL_PROMPT_REDACTION=false)"
        );
        return files.to_vec();
    }
    #[cfg(test)]
    BYTES_MASKED_ON_THIS_THREAD
        .with(|n| n.set(n.get() + files.iter().map(|(_, text)| text.len()).sum::<usize>()));
    files
        .iter()
        .map(|(path, content)| (path.clone(), redact_visible(content).into_owned()))
        .collect()
}

/// The model-side file set ([`files_for_model`]) for text a CLIENT is shown cut from it: the set
/// itself while the switch is on (every file is already redacted as a whole), and the set
/// redacted as a whole here when the operator switched model redaction off (the model set is raw
/// then). A line cut from it is redacted again for the client; a key known only by its context
/// (a wallet word on the line above) is masked only by the whole-file pass (#856 story 3).
pub(crate) fn model_files_for_display(
    model_files: &[(String, String)],
) -> Cow<'_, [(String, String)]> {
    if files_for_model_redaction_on() {
        return Cow::Borrowed(model_files);
    }
    Cow::Owned(
        model_files
            .iter()
            .map(|(path, content)| (path.clone(), redact_visible(content).into_owned()))
            .collect(),
    )
}

#[cfg(test)]
mod producers;
#[cfg(test)]
mod tests;
