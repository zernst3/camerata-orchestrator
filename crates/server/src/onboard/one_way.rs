//! One story about the way a repository does it, after a rescan (#1839).
//!
//! An inspection counts the places of every way ("option") of a rule and says one thing of them:
//! the code follows one way, or it has no single way. The places that depart are rows of their
//! own. A rescan reads the changed files only, so its AI review says that of a few files, and says
//! it as if they were the whole repository. Here the counts of the files that did not change and
//! those of the files read again are put together, and the rows of both are made to say the same.
//!
//! What a rescan may and may not say (`docs/design/rescan-one-story.md`):
//!
//! - no single way stays until every file is read again, or until every place is known and one way
//!   is left of them;
//! - the way most of the code followed stays while two thirds of all counted places follow it. The
//!   places of another way in the files read again then depart from it;
//! - where they do not any more, the rule has no single way. A rescan never makes another way the
//!   way of the repository;
//! - "consistently" and "zero violations" are never said beside a row of the same rule that shows
//!   something else;
//! - a count that can be too high is given as the earlier inspection's, never as "n of m";
//! - what is known of the files that rescans read only is said of those files;
//! - a place that was a row stays one. Only what it says of the rest of the code changes.
//!
//! Nothing here asks a model or reads a file.

use std::collections::{BTreeSet, HashSet};

use camerata_api_types::audit::{FindingKind, RuleConvention};
use camerata_rules::RuleSet;

use super::Finding;
use crate::ai_audit::{has_trace, RuleRecommendation};
use crate::conventions;
use crate::scan_cache::{Partition, ScanManifest};

mod chosen;
mod counts;
mod named_files;
mod words;
mod wrong_ways;

use counts::{follows_no_way_now, from_rows, joined_counts, kept_counts};

/// What the earlier inspection counted in one repository.
pub(super) struct EarlierWays {
    /// The records of the rules whose places were recorded, without the places of the files that
    /// changed or are gone.
    records: Vec<RuleConvention>,
    /// The same records as they were.
    before: Vec<RuleConvention>,
    /// A rule without a record had no place then. False when nobody can say.
    recorded: bool,
    /// A file changed or is gone, so a count without its places can be too high.
    files_changed: bool,
    /// The files that are as they were.
    unchanged: HashSet<String>,
    /// The way chosen for each rule with options, as the earlier inspection said it.
    chosen: Vec<RuleRecommendation>,
}

/// The rows of a repository, by where they come from.
pub(super) struct Rows<'a> {
    /// Of the files read again.
    pub fresh: &'a mut Vec<Finding>,
    /// Kept for the files that did not change.
    pub kept: &'a mut Vec<Finding>,
    /// Kept, and naming no file.
    pub about_the_repo: &'a mut Vec<Finding>,
}

fn is_of(f: &Finding, rule: &str) -> bool {
    f.rule_id.eq_ignore_ascii_case(rule)
}

fn is_no_single_way(f: &Finding) -> bool {
    matches!(f.kind, Some(FindingKind::NoConvention(_)))
}

impl Rows<'_> {
    fn earlier(&self) -> impl Iterator<Item = &Finding> + Clone {
        self.kept.iter().chain(self.about_the_repo.iter())
    }

    fn earlier_mut(&mut self) -> impl Iterator<Item = &mut Finding> {
        self.kept.iter_mut().chain(self.about_the_repo.iter_mut())
    }

    fn all(&self) -> impl Iterator<Item = &Finding> + Clone {
        self.earlier().chain(self.fresh.iter())
    }

    fn all_mut(&mut self) -> impl Iterator<Item = &mut Finding> {
        let kept = self.kept.iter_mut().chain(self.about_the_repo.iter_mut());
        kept.chain(self.fresh.iter_mut())
    }

    /// The row about no single way does not say that no place is listed.
    fn list_the_places_of(&mut self, rule: &str) {
        for f in self.all_mut().filter(|f| is_of(f, rule)) {
            words::places_are_listed(f);
        }
    }

    /// Whether a problem of the rule or a place that departs is among the rows: not the row about
    /// the way, nor one that says that no file was in the rule's scope.
    fn show_a_place_of(&self, rule: &str) -> bool {
        self.earlier().chain(self.fresh.iter()).any(|f| {
            !conventions::is_info_kind(f)
                && !matches!(f.kind, Some(FindingKind::NotAssessed(_)))
                && has_trace(std::slice::from_ref(f), rule)
        })
    }

    /// Whether a row speaks against "zero violations" of the way of `c`: also a problem that stands
    /// under another rule and breaks this one, as in a full inspection.
    fn speak_against(&self, c: &RuleConvention) -> bool {
        let one = |f: &Finding| conventions::has_departing_finder_row(c, std::slice::from_ref(f));
        self.show_a_place_of(&c.rule_id) || self.earlier().chain(self.fresh.iter()).any(one)
    }

    /// Take away the row about the way of `rule` that `gone` names.
    fn drop_ways(&mut self, rule: &str, gone: impl Fn(&Finding) -> bool) {
        let stays = |f: &Finding| !(is_of(f, rule) && conventions::is_info_kind(f) && gone(f));
        self.kept.retain(stays);
        self.about_the_repo.retain(stays);
        self.fresh.retain(stays);
    }

    /// Take away the places that were rows because the rule had no single way, and that follow the
    /// way it has now.
    fn drop_places_of(&mut self, rule: &str, way: &str) {
        let of_the_way = |f: &Finding| {
            is_of(f, rule)
                && conventions::is_engine_departure(f)
                && conventions::place_capture(f).is_some_and(|(option, _)| option == way)
        };
        self.kept.retain(|f| !of_the_way(f));
        self.about_the_repo.retain(|f| !of_the_way(f));
    }

    /// Take away the row that says for the whole app that it takes the wrong way `way`.
    fn drop_rows_for_the_app(&mut self, rule: &str, way: &str) {
        let stays = |f: &Finding| !(is_of(f, rule) && wrong_ways::is_row_for_the_app(f, way));
        self.kept.retain(stays);
        self.about_the_repo.retain(stays);
        self.fresh.retain(stays);
    }

    fn drop_fresh_way(&mut self, rule: &str) {
        self.fresh
            .retain(|f| !(is_of(f, rule) && conventions::is_info_kind(f)));
    }

    /// Give every row its kind by the records, as a full inspection ends.
    fn tag(&mut self, records: &mut [RuleConvention]) {
        let (kept, about) = (self.kept.len(), self.about_the_repo.len());
        let mut all = std::mem::take(self.kept);
        all.append(self.about_the_repo);
        all.append(self.fresh);
        conventions::tag(&mut all, records);
        crate::ai_audit::uncap_what_is_no_deviation(&mut all);
        *self.fresh = all.split_off(kept + about);
        *self.about_the_repo = all.split_off(kept);
        *self.kept = all;
    }
}

impl EarlierWays {
    /// `None` when every file of the repository is read now: nothing earlier counts then.
    pub(super) fn of(
        prior: Option<&ScanManifest>,
        repo: &str,
        files: &[(String, String)],
        part: &Partition,
    ) -> Option<Self> {
        let prior = prior.filter(|_| part.unchanged_count > 0)?;
        let is_same = |name: &str| name.eq_ignore_ascii_case(repo);
        let read_again: HashSet<&str> = part.changed.iter().map(|(p, _)| p.as_str()).collect();
        let unchanged: HashSet<&str> = files
            .iter()
            .map(|(path, _)| path.as_str())
            .filter(|path| !read_again.contains(path))
            .collect();
        let is_gone = |path: &String| !files.iter().any(|(there, _)| there == path);
        let earlier_files = prior.files.iter().filter(|(r, _)| is_same(r));
        let files_changed = !part.changed.is_empty()
            || prior.files_gone.iter().any(|r| is_same(r))
            || earlier_files.flat_map(|(_, of)| of.keys()).any(is_gone);
        let saved = prior.conventions_of(repo);
        let before: Vec<RuleConvention> = saved
            .unwrap_or_default()
            .iter()
            .filter(|c| c.places_recorded)
            .cloned()
            .collect();
        Some(Self {
            records: before
                .iter()
                .map(|c| {
                    let mut c = kept_counts(c, &unchanged);
                    c.counted_earlier |= files_changed && counts::has_unlisted_places(&c);
                    c
                })
                .collect(),
            before,
            recorded: saved
                .is_some_and(|all| all.iter().all(|c| c.places_recorded && !c.read_again_only)),
            files_changed,
            unchanged: unchanged.iter().map(|path| path.to_string()).collect(),
            chosen: prior.recommendations_of(repo).to_vec(),
        })
    }

    fn record<'c>(from: &'c [RuleConvention], rule: &str) -> Option<&'c RuleConvention> {
        from.iter().find(|c| c.rule_id.eq_ignore_ascii_case(rule))
    }

    /// Put the counts and the rows together. `counted` are the records of the files read again,
    /// empty when none was. Returns the records of the repository as it is now.
    pub(super) fn join(
        &self,
        corpus: Option<&RuleSet>,
        counted: Vec<RuleConvention>,
        mut rows: Rows<'_>,
    ) -> Vec<RuleConvention> {
        let says_a_way =
            |f: &&Finding| conventions::is_info_kind(f) || conventions::is_engine_departure(f);
        let rules: BTreeSet<String> = self
            .records
            .iter()
            .chain(&counted)
            .map(|c| c.rule_id.to_ascii_uppercase())
            .chain(
                rows.earlier()
                    .chain(rows.fresh.iter())
                    .filter(says_a_way)
                    .map(|f| f.rule_id.to_ascii_uppercase()),
            )
            .collect();
        let mut records: Vec<RuleConvention> = rules
            .iter()
            .filter_map(|rule| {
                let now = Self::record(&counted, rule).cloned();
                self.settle(corpus, rule, now, &mut rows)
            })
            .collect();
        rows.tag(&mut records);
        records
    }

    /// Make the rows of one rule tell one story, and return its record.
    fn settle(
        &self,
        corpus: Option<&RuleSet>,
        rule: &str,
        counted: Option<RuleConvention>,
        rows: &mut Rows<'_>,
    ) -> Option<RuleConvention> {
        let earlier = Self::record(&self.records, rule).cloned();
        let on_record = earlier.is_some();
        let from_rows_kept = || {
            let mut c = from_rows(rows.earlier(), rule)?;
            // Nobody recorded which files the places were in.
            c.counted_earlier |= self.files_changed;
            Some(c)
        };
        let Some(earlier) = earlier.or_else(from_rows_kept) else {
            return self.first_seen(rule, counted, rows);
        };
        let has_new_counts = counted.is_some();
        let now = counted.or_else(|| from_rows(rows.fresh.iter(), rule));
        if !on_record && now.is_none() {
            // Nobody recorded which way a new problem of another rule breaks, only that it was cited
            // to this one.
            let cited =
                |f: &Finding| conventions::is_finder_row(f) && conventions::cites_rule(f, rule);
            if rows.speak_against(&earlier) || rows.fresh.iter().any(cited) {
                rows.drop_ways(rule, |f| !is_no_single_way(f));
            }
            if rows.show_a_place_of(rule) {
                rows.list_the_places_of(rule);
            }
            self.say_when_it_was_counted(rule, rows);
            return None;
        }
        // What is known of the files that rescans read is put together as if they were the
        // repository, and said of them alone in the end.
        if earlier.read_again_only {
            for f in rows.earlier_mut().filter(|f| is_of(f, rule)) {
                words::of_the_whole(f);
            }
        }
        let mut all = joined_counts(&earlier, now.as_ref());
        wrong_ways::as_the_rule_says(&mut all, corpus.and_then(|c| c.get_by_id(rule)));
        let mut had_no_single_way = rows
            .earlier()
            .any(|f| is_of(f, rule) && is_no_single_way(f));
        if on_record && all.assessed_places == Some(0) {
            // Every counted place is gone: nothing is known of the way, and the ledger says so.
            rows.drop_ways(rule, |_| true);
            return None;
        }
        if had_no_single_way && on_record && counts::one_way_is_left(&mut all) {
            rows.drop_ways(rule, is_no_single_way);
            rows.drop_places_of(rule, all.standard.option_id.as_deref().unwrap_or_default());
            had_no_single_way = false;
        }
        let other_way_now = || {
            let way = |c: &RuleConvention| c.standard.option_id.clone();
            now.as_ref().is_some_and(|now| way(now) != way(&earlier))
        };
        // Two parts of the code that nobody counted, each with a way of its own.
        let parts_differ =
            earlier.read_again_only && all.assessed_places.is_none() && other_way_now();
        let splits = !had_no_single_way && (follows_no_way_now(&all) || parts_differ);
        if splits {
            counts::has_no_standard(&mut all);
        }
        // A way that is the rule's own defect is no measure for a place.
        if conventions::usable_standard(&all).is_some() {
            if let Some(now) = &now {
                depart_from_the_way_of_the_repository(corpus, &all, now, rows.fresh);
            }
        } else {
            for f in rows.all_mut().filter(|f| is_of(f, rule)) {
                words::say_no_single_way(f, &all);
            }
        }
        let halves = wrong_ways::Halves {
            before: Self::record(&self.before, rule),
            kept: &earlier,
            now: now.as_ref(),
        };
        wrong_ways::rows_of_wrong_ways(corpus, &all, &halves, rows);
        for f in rows.all_mut().filter(|f| is_of(f, rule)) {
            words::say_the_way_of(f, &all);
        }
        if all.counted_earlier {
            for f in rows.earlier_mut().filter(|f| is_of(f, rule)) {
                words::the_rest_was_counted_earlier(f);
            }
        }
        words::tell_the_rest_apart(rows.fresh, rows.about_the_repo, rule);

        let shows_a_place = rows.show_a_place_of(rule);
        if had_no_single_way {
            rows.drop_fresh_way(rule);
        } else if splits {
            rows.drop_ways(rule, |_| true);
            rows.fresh.push(words::no_single_way_row(&earlier, &all));
        } else if rows.speak_against(&all) {
            // As a full inspection: the rows of the places say which way the code follows.
            rows.drop_ways(rule, |_| true);
        } else {
            self.one_followed_way(rule, &all, on_record, rows);
        }
        if shows_a_place {
            rows.list_the_places_of(rule);
        }
        if all.note_only {
            for f in rows.all_mut().filter(|f| is_of(f, rule)) {
                words::only_note(f, &all);
            }
        }
        let before = Self::record(&self.before, rule);
        if had_no_single_way && !before.is_some_and(|before| counts::are_the_same(before, &all)) {
            self.say_when_it_was_counted(rule, rows);
        }
        if all.read_again_only {
            for f in rows.all_mut().filter(|f| is_of(f, rule)) {
                words::only_of_the_files_read_again(f);
            }
        }
        (on_record || has_new_counts).then_some(all)
    }

    /// The row about no single way has the counts of the inspection that wrote it, and a decision
    /// hangs on them: it says which inspection that was.
    fn say_when_it_was_counted(&self, rule: &str, rows: &mut Rows<'_>) {
        if self.files_changed {
            for f in rows.earlier_mut().filter(|f| is_of(f, rule)) {
                words::counted_in_its_own_inspection(f);
            }
        }
    }

    /// The repository follows the way of `all` and no row shows anything else: one row says so.
    fn one_followed_way(
        &self,
        rule: &str,
        all: &RuleConvention,
        on_record: bool,
        rows: &mut Rows<'_>,
    ) {
        let the_way = |f: &Finding| {
            is_of(f, rule)
                && matches!(&f.kind, Some(FindingKind::ConventionObserved(k))
                    if all.standard.option_id.as_ref() == Some(&k.convention_option_id))
        };
        rows.drop_ways(rule, |f| !the_way(f));
        if rows.earlier().any(the_way) {
            rows.drop_fresh_way(rule);
        }
        let before = Self::record(&self.before, rule);
        let mut said = false;
        for f in rows.all_mut().filter(|f| the_way(f)) {
            words::say_the_counts(f, before, all);
            said = true;
        }
        if !said && on_record {
            // The file whose line stood for the way changed or is gone, and others follow it.
            rows.fresh.extend(conventions::followed_row(all));
        }
    }

    /// The earlier inspection says nothing of the rule's way, so `counted` is all there is.
    fn first_seen(
        &self,
        rule: &str,
        counted: Option<RuleConvention>,
        rows: &mut Rows<'_>,
    ) -> Option<RuleConvention> {
        let speaks = |c: &RuleConvention| rows.speak_against(c);
        if rows.show_a_place_of(rule) || counted.as_ref().is_some_and(speaks) {
            rows.drop_ways(rule, |f| !is_no_single_way(f));
        }
        if self.recorded {
            // No place of it then, so these are all the places there are.
            return counted;
        }
        for f in rows.fresh.iter_mut().filter(|f| is_of(f, rule)) {
            words::only_of_the_files_read_again(f);
        }
        counted.map(|c| RuleConvention {
            read_again_only: true,
            ..c
        })
    }
}

/// Make the departure rows of the files read again for the way of the whole repository (`all`),
/// where their own count (`now`) said another one.
fn depart_from_the_way_of_the_repository(
    corpus: Option<&RuleSet>,
    all: &RuleConvention,
    now: &RuleConvention,
    fresh: &mut Vec<Finding>,
) {
    let same = now.standard.option_id == all.standard.option_id
        && now.standard.source == all.standard.source;
    if same {
        return;
    }
    let mut part = RuleConvention {
        standard: all.standard.clone(),
        judged_option_id: all.judged_option_id.clone(),
        default_option_id: all.default_option_id.clone(),
        ..now.clone()
    };
    for o in &all.options {
        if !part.options.iter().any(|p| p.option_id == o.option_id) {
            part.options.push(camerata_api_types::audit::OptionCensus {
                count: Some(0),
                places: Vec::new(),
                ..o.clone()
            });
        }
    }
    fresh.retain(|f| !(is_of(f, &all.rule_id) && conventions::is_engine_departure(f)));
    let rule = corpus.and_then(|c| c.get_by_id(&all.rule_id));
    let is_choice = rule.is_some_and(crate::choice_rules::is_choice);
    let title = rule.map_or("", |r| r.title.as_str());
    let mut made = conventions::departure_rows(&part, fresh);
    made.retain(|f| !(is_choice && conventions::only_differs_from_default(&part, f)));
    let held = conventions::held_place_rows(&part, fresh, title);
    fresh.extend(made);
    fresh.extend(held.into_iter().map(|(_, f)| f));
}

#[cfg(test)]
#[path = "one_way_tests.rs"]
mod tests;
