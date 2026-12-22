//! The check itself: collect every rule's `[[sources]]`, fetch each distinct page politely, judge
//! each cited URL, compare cited sections against the sidecar, and produce a [`SourceCheckReport`]
//! plus the sidecar to save. Nothing here writes to disk or edits a rule; the caller decides.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use camerata_rules::RuleSet;
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};

use crate::closed_site::is_closed;
use crate::diff::{diff_sections, DiffLine};
use crate::fetch::{FetchOutcome, Fetcher};
use crate::section::{extract_section, hash_text, split_fragment, SectionLookup};
use crate::sidecar::{
    cap_excerpt, LinkState, PendingChange, SourceHashes, SourceRecord, EXCERPT_CAP_CHARS,
};

/// Politeness and clock settings for one run.
#[derive(Debug, Clone)]
pub struct CheckConfig {
    /// The run date, `YYYY-MM-DD`, stamped on the report and the sidecar.
    pub today: String,
    /// Pause between two requests to the SAME host. Zero in tests.
    pub delay: Duration,
    /// How many different hosts are worked at once. Each host still gets one request at a time.
    pub max_parallel_hosts: usize,
    /// The repository root that cited repo documents (`AGENTS.md`, `docs/...`) are looked up in.
    pub repo_root: PathBuf,
}

/// A rule named in a report list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRef {
    /// The rule id, e.g. `SEC-NO-HARDCODED-SECRETS-1`.
    pub id: String,
    /// The rule's corpus domain.
    pub domain: String,
    /// The rule's title.
    pub title: String,
}

/// A cited URL whose link state needs attention (dead, unreachable, redirected).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkFinding {
    /// The URL exactly as the rule cites it.
    pub url: String,
    /// Its state.
    pub state: LinkState,
    /// What happened ("HTTP 404", "timed out"); empty for a plain redirect, set for one that
    /// lands on a site's home page.
    pub detail: String,
    /// Where a redirect ended up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_url: Option<String>,
    /// The rules that cite this URL, sorted.
    pub rules: Vec<String>,
}

/// A cited section whose text differs from the last ACCEPTED text and has not been reviewed. It
/// is listed on every run until it is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionChange {
    /// The cited URL, anchor included.
    pub url: String,
    /// The rules that cite it, sorted.
    pub rules: Vec<String>,
    /// Date (YYYY-MM-DD) of the first run that saw the section differ.
    pub first_seen: String,
    /// Hash of the last accepted text.
    pub old_hash: String,
    /// Hash of the newest text seen.
    pub new_hash: String,
    /// What was removed and added, in reading order.
    pub diff: Vec<DiffLine>,
    /// True when the section is longer than the stored excerpt, so a change past the excerpt
    /// shows in the hash but not in the diff.
    pub beyond_excerpt: bool,
    /// True when this run did NOT read the page's text (it was down, the anchor is gone, ...):
    /// the change is carried over from an earlier run.
    pub carried_over: bool,
}

/// Why a cited section could not be checked even though its page answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorProblem {
    /// The page does not contain the anchor.
    NotFound,
    /// The page was larger than the download limit, so the anchor may be in the part not read.
    /// Nothing was hashed.
    PageTruncated,
}

/// A cited anchor that could not be found (or looked for) in the fetched page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingAnchor {
    /// The cited URL, anchor included.
    pub url: String,
    /// The rules that cite it, sorted.
    pub rules: Vec<String>,
    /// Why.
    pub reason: AnchorProblem,
}

/// The numbers at the top of the report. URL counts are per distinct cited URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Rules in the corpus.
    pub rules: usize,
    /// Rules with an empty `[[sources]]` list.
    pub rules_without_source: usize,
    /// Rules that have sources but none is a web URL (all are internal documents).
    pub rules_internal_sources_only: usize,
    /// Distinct cited web URLs.
    pub web_urls: usize,
    /// Cited sources that are not web URLs (repo documents) and were not fetched.
    pub internal_sources_skipped: usize,
    /// Distinct cited repo documents that do not exist in the repository.
    #[serde(default)]
    pub internal_sources_missing: usize,
    /// URLs that answered directly.
    pub ok: usize,
    /// URLs that answered after a redirect.
    pub redirected: usize,
    /// The redirected URLs that land on a site's home page: the cited page is probably gone. A
    /// project that moved to a site of its own lands here too; cite its new address.
    #[serde(default)]
    pub redirected_to_home: usize,
    /// URLs the server says are gone.
    pub dead: usize,
    /// URLs that could not be reached this run (not a verdict on the page).
    pub unreachable: usize,
    /// URLs the network policy refused to contact (nothing was requested).
    pub refused: usize,
    /// Cited URLs carrying an anchor ("cited sections"). Every one falls in exactly one of the
    /// six categories below, so they add up to this number.
    pub sections_checked: usize,
    /// Page read, text matches the last accepted text.
    pub sections_unchanged: usize,
    /// Page read this run, text differs from the last accepted text, not yet reviewed.
    pub sections_changed: usize,
    /// Page read, first sight: a baseline was recorded, nothing to compare.
    pub sections_new_baseline: usize,
    /// Page read, anchor not in it (and no unreviewed change on record).
    pub sections_anchor_missing: usize,
    /// An unreviewed change from an EARLIER run that this run could not re-read (the page was
    /// down, the anchor is gone, the page was cut at the size limit). Still listed in the report.
    pub sections_pending_carried: usize,
    /// Page not read this run, or cut at the size limit, and nothing unreviewed on record.
    pub sections_unverified: usize,
}

/// The full, date-stamped result of one run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCheckReport {
    /// The run date, `YYYY-MM-DD`.
    pub checked_on: String,
    /// The headline numbers.
    pub counts: Counts,
    /// URLs the server says are gone, or that are on a site its publisher closed.
    pub dead: Vec<LinkFinding>,
    /// Cited repo documents that are not files in this repository.
    #[serde(default)]
    pub missing_documents: Vec<LinkFinding>,
    /// Sections changed since the last accepted text and not yet reviewed.
    pub changed: Vec<SectionChange>,
    /// Rules with no `[[sources]]` at all (ungrounded).
    pub rules_without_source: Vec<RuleRef>,
    /// Rules whose only sources are internal documents.
    pub rules_internal_sources_only: Vec<RuleRef>,
    /// URLs that moved; the rule's source should be updated to `final_url`.
    pub redirected: Vec<LinkFinding>,
    /// URLs that could not be reached this run.
    pub unreachable: Vec<LinkFinding>,
    /// URLs the network policy refused to contact (loopback, private, non-web scheme, ...).
    pub refused: Vec<LinkFinding>,
    /// Cited anchors missing from the fetched page (may be a JavaScript-rendered page), or not
    /// checkable because the page was cut at the size limit.
    pub anchor_missing: Vec<MissingAnchor>,
}

/// "1 dead link" or "2 dead links": `n` of a thing named by its singular and plural.
fn count_of(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl SourceCheckReport {
    /// What keeps this run from showing that every cited source works, one phrase per kind; empty
    /// when every one answered. A link with no verdict counts, so a run that reached nothing can
    /// never pass for a corpus with no dead links. A plain redirect does not count: the page
    /// answered, and the report lists its new address. Sections are counted from the list, not from
    /// `sections_anchor_missing`, which leaves out a missing section with an unreviewed change.
    pub fn unresolved(&self) -> Vec<String> {
        let c = &self.counts;
        let sections = |reason: AnchorProblem| {
            self.anchor_missing
                .iter()
                .filter(|m| m.reason == reason)
                .count()
        };
        [
            (c.dead, "dead link", "dead links"),
            (
                c.redirected_to_home,
                "link that lands on a home page",
                "links that land on a home page",
            ),
            (
                c.internal_sources_missing,
                "cited repository document that does not exist",
                "cited repository documents that do not exist",
            ),
            (
                sections(AnchorProblem::NotFound),
                "cited section not found on its page",
                "cited sections not found on their page",
            ),
            (
                sections(AnchorProblem::PageTruncated),
                "cited section not checked (its page is over the size limit)",
                "cited sections not checked (their page is over the size limit)",
            ),
            (
                c.unreachable + c.refused,
                "link with no verdict (unreachable or refused)",
                "links with no verdict (unreachable or refused)",
            ),
        ]
        .into_iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| count_of(n, one, many))
        .collect()
    }
}

/// Whether a redirect took a deeper page to a site's home page, which is how many sites answer
/// for a page they removed.
fn lands_on_home_page(cited: &str, final_url: &str) -> bool {
    let is_home =
        |url: &str| reqwest::Url::parse(url).is_ok_and(|u| u.path() == "/" && u.query().is_none());
    !is_home(cited) && is_home(final_url)
}

/// Whether `cited` (a repo-relative path, maybe with a `#heading`) is a file inside `root`.
fn is_repo_file(root: &Path, cited: &str) -> bool {
    let path = Path::new(split_fragment(cited).0);
    path.components().all(|c| matches!(c, Component::Normal(_))) && root.join(path).is_file()
}

/// Whether a cited source is a fetchable web URL.
fn is_web_url(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Every cited web URL mapped to the sorted rule ids citing it, plus the rule lists and the
/// internal-source count.
struct Collected {
    urls: BTreeMap<String, BTreeSet<String>>,
    /// Every cited repo document mapped to the sorted rule ids citing it.
    documents: BTreeMap<String, BTreeSet<String>>,
    without_source: Vec<RuleRef>,
    internal_only: Vec<RuleRef>,
    internal_skipped: usize,
    rule_count: usize,
}

fn collect(rules: &RuleSet) -> Collected {
    let mut c = Collected {
        urls: BTreeMap::new(),
        documents: BTreeMap::new(),
        without_source: Vec::new(),
        internal_only: Vec::new(),
        internal_skipped: 0,
        rule_count: 0,
    };
    for rule in rules.iter() {
        c.rule_count += 1;
        let rule_ref = || RuleRef {
            id: rule.id.0.clone(),
            domain: rule.domain.clone(),
            title: rule.title.clone(),
        };
        if rule.sources.is_empty() {
            c.without_source.push(rule_ref());
            continue;
        }
        let mut any_web = false;
        for source in &rule.sources {
            let url = source.url.trim();
            if is_web_url(url) {
                any_web = true;
                c.urls
                    .entry(url.to_string())
                    .or_default()
                    .insert(rule.id.0.clone());
            } else {
                c.internal_skipped += 1;
                c.documents
                    .entry(url.to_string())
                    .or_default()
                    .insert(rule.id.0.clone());
            }
        }
        if !any_web {
            c.internal_only.push(rule_ref());
        }
    }
    c.without_source.sort_by(|a, b| a.id.cmp(&b.id));
    c.internal_only.sort_by(|a, b| a.id.cmp(&b.id));
    c
}

/// Host (with port) a page URL lives on, the unit of politeness.
fn host_key(page_url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(page_url).ok()?;
    let host = parsed.host_str()?;
    Some(match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// Fetch every distinct page once. Pages on one host are fetched one at a time with `delay`
/// between them; different hosts run side by side, up to `max_parallel_hosts`.
async fn fetch_pages(
    fetcher: &dyn Fetcher,
    pages: &BTreeMap<String, bool>,
    cfg: &CheckConfig,
) -> HashMap<String, FetchOutcome> {
    let mut by_host: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    let mut outcomes = HashMap::new();
    for (page, &want_body) in pages {
        match host_key(page) {
            Some(host) => by_host
                .entry(host)
                .or_default()
                .push((page.clone(), want_body)),
            None => {
                outcomes.insert(
                    page.clone(),
                    FetchOutcome::Dead {
                        detail: "malformed URL".to_string(),
                    },
                );
            }
        }
    }
    let delay = cfg.delay;
    let results: Vec<Vec<(String, FetchOutcome)>> = stream::iter(by_host.into_values())
        .map(|queue| async move {
            let mut done = Vec::with_capacity(queue.len());
            for (n, (page, want_body)) in queue.into_iter().enumerate() {
                if n > 0 && !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                let outcome = fetcher.fetch(&page, want_body).await;
                done.push((page, outcome));
            }
            done
        })
        .buffer_unordered(cfg.max_parallel_hosts.max(1))
        .collect()
        .await;
    outcomes.extend(results.into_iter().flatten());
    outcomes
}

/// Judge one cited URL against its fetched page and the previous record, updating the report and
/// the new sidecar entry.
struct Judge<'a> {
    prev: &'a SourceHashes,
    today: &'a str,
    report: SourceCheckReport,
    next: BTreeMap<String, SourceRecord>,
    /// URLs whose change was observed by reading the page THIS run (the rest of the pending
    /// changes are carried over from earlier runs).
    fresh: BTreeSet<String>,
}

impl Judge<'_> {
    fn judge(&mut self, url: &str, rules: &BTreeSet<String>, outcome: &FetchOutcome) {
        let rules: Vec<String> = rules.iter().cloned().collect();
        let prev = self.prev.entries.get(url);
        let (_, fragment) = split_fragment(url);
        let finding = |state, detail: &str, final_url: Option<String>| LinkFinding {
            url: url.to_string(),
            state,
            detail: detail.to_string(),
            final_url,
            rules: rules.clone(),
        };
        match outcome {
            FetchOutcome::Unreachable { detail } => {
                self.report.counts.unreachable += 1;
                self.report
                    .unreachable
                    .push(finding(LinkState::Unreachable, detail, None));
                self.keep_prev(url, prev, fragment.is_some());
            }
            FetchOutcome::Refused { detail } => {
                self.report.counts.refused += 1;
                self.report
                    .refused
                    .push(finding(LinkState::Refused, detail, None));
                self.keep_prev(url, prev, fragment.is_some());
            }
            FetchOutcome::Dead { detail } => {
                self.report.counts.dead += 1;
                self.report
                    .dead
                    .push(finding(LinkState::Dead, detail, None));
                // A page that is down today keeps its section state for when it returns.
                let mut record = blank_record(self.today, LinkState::Dead);
                carry_section(&mut record, prev);
                self.count_unread_section(fragment.is_some(), &record);
                self.next.insert(url.to_string(), record);
            }
            FetchOutcome::Ok {
                final_url,
                redirected,
                body,
                truncated,
            } => {
                let mut record = blank_record(
                    self.today,
                    if *redirected {
                        LinkState::Redirected
                    } else {
                        LinkState::Ok
                    },
                );
                if *redirected {
                    self.report.counts.redirected += 1;
                    let detail = if lands_on_home_page(url, final_url) {
                        self.report.counts.redirected_to_home += 1;
                        "lands on the site's home page: the cited page is probably gone"
                    } else {
                        ""
                    };
                    record.redirected_to = Some(final_url.clone());
                    self.report.redirected.push(finding(
                        LinkState::Redirected,
                        detail,
                        Some(final_url.clone()),
                    ));
                } else {
                    self.report.counts.ok += 1;
                }
                carry_section(&mut record, prev);
                if let Some(anchor) = fragment {
                    match (body.as_deref(), *truncated) {
                        (Some(body), false) => {
                            self.judge_section(url, anchor, body, &rules, prev, &mut record);
                        }
                        _ => {
                            // No body, or a body cut at the size limit: the section cannot be
                            // verified either way, so nothing is hashed.
                            if *truncated {
                                self.report.anchor_missing.push(MissingAnchor {
                                    url: url.to_string(),
                                    rules: rules.clone(),
                                    reason: AnchorProblem::PageTruncated,
                                });
                            }
                            self.count_unread_section(true, &record);
                        }
                    }
                }
                self.next.insert(url.to_string(), record);
            }
        }
    }

    /// The page gave no verdict this run: keep the last record untouched.
    fn keep_prev(&mut self, url: &str, prev: Option<&SourceRecord>, has_fragment: bool) {
        if let Some(prev) = prev {
            self.count_unread_section(has_fragment, prev);
            self.next.insert(url.to_string(), prev.clone());
        } else if has_fragment {
            self.report.counts.sections_checked += 1;
            self.report.counts.sections_unverified += 1;
        }
    }

    /// Count a cited section whose page text could not be read this run: an unreviewed change
    /// already on record is carried over, anything else is simply unverified.
    fn count_unread_section(&mut self, has_fragment: bool, record: &SourceRecord) {
        if !has_fragment {
            return;
        }
        let counts = &mut self.report.counts;
        counts.sections_checked += 1;
        if record.pending.is_some() {
            counts.sections_pending_carried += 1;
        } else {
            counts.sections_unverified += 1;
        }
    }

    fn judge_section(
        &mut self,
        url: &str,
        anchor: &str,
        body: &str,
        rules: &[String],
        prev: Option<&SourceRecord>,
        record: &mut SourceRecord,
    ) {
        let SectionLookup::Found(text) = extract_section(body, anchor) else {
            // The page answered but does not contain the anchor: remember since when, and keep
            // the baseline and any pending change.
            if record.anchor_missing_since.is_none() {
                record.anchor_missing_since = Some(self.today.to_string());
            }
            self.report.anchor_missing.push(MissingAnchor {
                url: url.to_string(),
                rules: rules.to_vec(),
                reason: AnchorProblem::NotFound,
            });
            let counts = &mut self.report.counts;
            counts.sections_checked += 1;
            if record.pending.is_some() {
                counts.sections_pending_carried += 1;
            } else {
                counts.sections_anchor_missing += 1;
            }
            return;
        };
        record.anchor_missing_since = None;
        let counts = &mut self.report.counts;
        counts.sections_checked += 1;
        let new_hash = hash_text(&text);
        // `record` already carries the accepted baseline (and any pending change) from `prev`.
        match record.section_hash.clone() {
            None => {
                counts.sections_new_baseline += 1;
                record.section_hash = Some(new_hash);
                record.section_excerpt = Some(cap_excerpt(&text));
            }
            Some(baseline) if baseline == new_hash => {
                // Same as the accepted text, including a page that reverted a pending change.
                counts.sections_unchanged += 1;
                record.pending = None;
            }
            Some(_) => {
                // Differs from the accepted baseline: record it as pending and leave the
                // baseline alone. `run_check` lists it on the report.
                counts.sections_changed += 1;
                self.fresh.insert(url.to_string());
                let first_seen = prev
                    .and_then(|p| p.pending.as_ref())
                    .map_or_else(|| self.today.to_string(), |p| p.first_seen.clone());
                record.pending = Some(PendingChange {
                    hash: new_hash,
                    excerpt: cap_excerpt(&text),
                    first_seen,
                });
            }
        }
    }
}

/// A page that answers on a site its publisher closed shows a notice and not what the rule cites, so
/// it counts as gone.
fn dead_if_closed(cited: &str, outcome: FetchOutcome) -> FetchOutcome {
    match outcome {
        FetchOutcome::Ok { final_url, .. } if is_closed(cited) || is_closed(&final_url) => {
            FetchOutcome::Dead {
                detail: "its publisher closed this site: the page answers, but only with a notice"
                    .to_string(),
            }
        }
        other => other,
    }
}

fn blank_record(today: &str, link: LinkState) -> SourceRecord {
    SourceRecord {
        last_checked: today.to_string(),
        link,
        redirected_to: None,
        section_hash: None,
        section_excerpt: None,
        pending: None,
        accepted: None,
        anchor_missing_since: None,
    }
}

/// Carry the section review state (accepted baseline, pending change, acceptance, vanished-anchor
/// date) from the previous record, so a link problem or a missing anchor never erases it.
fn carry_section(record: &mut SourceRecord, prev: Option<&SourceRecord>) {
    if let Some(prev) = prev {
        record.section_hash.clone_from(&prev.section_hash);
        record.section_excerpt.clone_from(&prev.section_excerpt);
        record.pending.clone_from(&prev.pending);
        record.accepted.clone_from(&prev.accepted);
        record
            .anchor_missing_since
            .clone_from(&prev.anchor_missing_since);
    }
}

/// Run the check. Returns the report and the sidecar as it should be saved; the caller decides
/// whether to save it. URLs no longer cited by any rule are dropped from the new sidecar.
pub async fn run_check(
    rules: &RuleSet,
    fetcher: &dyn Fetcher,
    prev: &SourceHashes,
    cfg: &CheckConfig,
) -> (SourceCheckReport, SourceHashes) {
    let collected = collect(rules);

    // One fetch per distinct page (the URL without its fragment); the body is kept only when some
    // cited URL on that page carries an anchor.
    let mut pages: BTreeMap<String, bool> = BTreeMap::new();
    for url in collected.urls.keys() {
        let (page, fragment) = split_fragment(url);
        let want_body = pages.entry(page.to_string()).or_insert(false);
        *want_body |= fragment.is_some();
    }
    let outcomes = fetch_pages(fetcher, &pages, cfg).await;

    let missing_documents: Vec<LinkFinding> = collected
        .documents
        .iter()
        .filter(|(cited, _)| !is_repo_file(&cfg.repo_root, cited))
        .map(|(cited, citing)| LinkFinding {
            url: cited.clone(),
            state: LinkState::Dead,
            detail: "no such file in this repository".to_string(),
            final_url: None,
            rules: citing.iter().cloned().collect(),
        })
        .collect();

    let mut judge = Judge {
        prev,
        today: &cfg.today,
        report: SourceCheckReport {
            checked_on: cfg.today.clone(),
            counts: Counts {
                rules: collected.rule_count,
                rules_without_source: collected.without_source.len(),
                rules_internal_sources_only: collected.internal_only.len(),
                web_urls: collected.urls.len(),
                internal_sources_skipped: collected.internal_skipped,
                internal_sources_missing: missing_documents.len(),
                ..Counts::default()
            },
            missing_documents,
            rules_without_source: collected.without_source.clone(),
            rules_internal_sources_only: collected.internal_only.clone(),
            ..SourceCheckReport::default()
        },
        next: BTreeMap::new(),
        fresh: BTreeSet::new(),
    };
    for (url, citing) in &collected.urls {
        let (page, _) = split_fragment(url);
        let outcome = outcomes
            .get(page)
            .cloned()
            .unwrap_or(FetchOutcome::Unreachable {
                detail: "not fetched".to_string(),
            });
        judge.judge(url, citing, &dead_if_closed(url, outcome));
    }

    let Judge {
        mut report,
        next,
        fresh,
        ..
    } = judge;
    // Every section with an unreviewed change is listed, whether or not the page answered this
    // run: a change stays on the report until someone accepts it.
    for (url, record) in &next {
        let Some(pending) = &record.pending else {
            continue;
        };
        let citing = collected.urls.get(url).map(|r| r.iter().cloned().collect());
        report.changed.push(SectionChange {
            carried_over: !fresh.contains(url),
            url: url.clone(),
            rules: citing.unwrap_or_default(),
            first_seen: pending.first_seen.clone(),
            old_hash: record.section_hash.clone().unwrap_or_default(),
            new_hash: pending.hash.clone(),
            diff: diff_sections(
                record.section_excerpt.as_deref().unwrap_or_default(),
                &pending.excerpt,
            ),
            beyond_excerpt: pending.excerpt.chars().count() >= EXCERPT_CAP_CHARS,
        });
    }
    report.dead.sort_by(|a, b| a.url.cmp(&b.url));
    report.redirected.sort_by(|a, b| a.url.cmp(&b.url));
    report.unreachable.sort_by(|a, b| a.url.cmp(&b.url));
    report.refused.sort_by(|a, b| a.url.cmp(&b.url));
    report.changed.sort_by(|a, b| a.url.cmp(&b.url));
    report.anchor_missing.sort_by(|a, b| a.url.cmp(&b.url));
    let sidecar = SourceHashes {
        schema_version: prev.schema_version,
        entries: next,
    };
    (report, sidecar)
}
