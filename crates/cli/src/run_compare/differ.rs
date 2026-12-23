//! What differs between finished runs.
//!
//! Two rows are the same problem when [`pair_runs`] pairs them, and only then. A row under
//! another rule at the same place is named on a line of its own and stays without a partner.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_checks::clone_rules::CloneRule;
use camerata_rules::merged_ids::current_id;
use camerata_server::dep_audit::DEP_AUDIT_RULE_ID;
use camerata_server::onboard::Finding;
use camerata_server::repeatability::{finding_match_key, finding_tier, pair_runs};
use camerata_server::report_export::row_has_a_hold_of_its_own;
use camerata_server::review_tree::same_place;
use camerata_server::rule_fit::grouping_rule_id;
use camerata_server::runtime_audit::{EOL_RULE_ID, VULN_RULE_ID};
use serde::Serialize;

use super::load::LoadedRun;
use super::settings::{differences, one_build};

/// Where a problem is, and how its run rates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub rule: String,
    /// The library rule a name the finder gave itself was fitted to, when it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counted_under: Option<String>,
    pub severity: String,
    pub tier: String,
}

/// One problem two runs share, with its place in each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shared {
    pub first: Place,
    pub second: Place,
}

/// One problem both runs hold where only one of them held it for a reviewer's decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeldInOne {
    pub first: Place,
    pub second: Place,
    /// The number of the run that held it.
    pub held_in: usize,
}

/// The counts of one pair of runs, or of one rule, severity or tier in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    /// In both runs at the same line.
    pub same: usize,
    /// In both runs at another line.
    pub moved: usize,
    pub only_first: usize,
    pub only_second: usize,
    /// Of `same` and `moved`: the severity differs.
    pub severity_differs: usize,
    /// Of `same` and `moved`: only one run held it for a reviewer's decision.
    pub held_differs: usize,
}

/// One line of a table: a rule, a severity or a tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CountRow {
    pub key: String,
    #[serde(flatten)]
    pub counts: Counts,
}

/// How many of the problems looked at differ between two runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Share {
    pub differ: usize,
    pub of: usize,
}

impl Share {
    /// Whether this share is no larger than `other`, compared in whole numbers. Nothing out of
    /// nothing is no difference.
    pub fn within(&self, other: &Share) -> bool {
        self.differ * other.of.max(1) <= other.differ * self.of.max(1)
    }

    pub fn percent(&self) -> f64 {
        100.0 * self.differ as f64 / self.of.max(1) as f64
    }
}

/// How far two runs differ, each kind of difference as a share of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Shares {
    /// Problems one run has and the other lacks, of the problems of both runs. Among critical and
    /// high the other run also lacks a problem that it rates lower.
    pub missing: Share,
    /// Shared problems the two runs rate differently, of the shared ones.
    pub severity: Share,
    /// Shared problems only one run held for review, of the shared ones.
    pub held: Share,
}

/// The words for the three shares of [`Shares`].
pub const MISSING: &str = "missing in one run";
pub const SEVERITY: &str = "rated differently";
pub const HELD: &str = "held for review in one run only";

/// Two runs against each other.
#[derive(Debug, Clone, Serialize)]
pub struct PairComparison {
    /// The numbers of the two runs.
    pub first: usize,
    pub second: usize,
    pub counts: Counts,
    /// The problems that are critical or high in at least one of the two runs.
    pub critical_and_high: Shares,
    pub all_severities: Shares,
    pub by_severity: Vec<CountRow>,
    pub by_tier: Vec<CountRow>,
    pub by_rule: Vec<CountRow>,
    pub moved: Vec<Shared>,
    pub only_first: Vec<Place>,
    pub only_second: Vec<Place>,
    /// A problem without a partner in each run, at the same place under another rule. Both also
    /// stand in `only_first` and `only_second`: this is never the same problem.
    pub same_place_other_rule: Vec<Shared>,
    pub severity_differs: Vec<Shared>,
    pub held_differs: Vec<HeldInOne>,
    /// Of `only_first`, the problems in a file that a failed part of the second run did not read.
    pub only_first_not_read_in_second: usize,
    pub only_second_not_read_in_first: usize,
}

/// How the problems of two runs pair, as indices into [`LoadedRun::problems`].
pub struct Paired {
    /// The two runs, as indices.
    first: usize,
    second: usize,
    shared: Vec<(usize, usize)>,
    only_first: Vec<usize>,
    only_second: Vec<usize>,
}

/// One problem and the runs that found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Presence {
    #[serde(flatten)]
    pub place: Place,
    /// The numbers of the runs that found it. `place` is the one of the first of them.
    pub found_in: Vec<usize>,
}

/// A row of the tier that must be equal, held by one run and not by the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeterministicDifference {
    pub in_run: usize,
    pub not_in_run: usize,
    /// Whether one build made both runs. When it did not, or a run does not say, the difference
    /// can come from a change of Camerata between them.
    pub one_build: bool,
    pub place: Place,
}

/// One severity group of a baseline verdict, for one kind of difference.
#[derive(Debug, Clone, Serialize)]
pub struct BaselineGroup {
    /// `critical and high` or `all severities`.
    pub severities: &'static str,
    /// What the shares count: see [`Shares`].
    pub difference: &'static str,
    /// Between the two runs of the baseline.
    pub baseline: Share,
    /// Between the judged run and the first run of the baseline, then the second.
    pub to_first: Share,
    pub to_second: Share,
    pub within: bool,
}

/// Whether a run differs from the two of the baseline by no more than they differ from each other.
#[derive(Debug, Clone, Serialize)]
pub struct Baseline {
    /// The number of the judged run.
    pub run: usize,
    /// `None` when no verdict can be given, with the reason in `not_judged`.
    pub within: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_judged: Option<String>,
    pub groups: Vec<BaselineGroup>,
}

/// The tier a row is shown under: [`finding_tier`], but for two kinds of row that no model wrote
/// and that still need not be equal. Copied code is found by comparing tokens and then judged by a
/// model, so its rows follow the model's answer. Known vulnerabilities and ended support come from
/// lists that change from day to day.
pub fn tier_of(f: &Finding) -> &'static str {
    let id = current_id(&f.rule_id);
    match finding_tier(f) {
        "deterministic" if CloneRule::ALL.iter().any(|r| current_id(r.id()) == id) => {
            "judged copies"
        }
        "deterministic" if [DEP_AUDIT_RULE_ID, VULN_RULE_ID, EOL_RULE_ID].contains(&id) => {
            "vulnerability data"
        }
        tier => tier,
    }
}

fn severity_of(f: &Finding) -> String {
    f.severity.to_ascii_lowercase()
}

fn major(f: &Finding) -> bool {
    matches!(severity_of(f).as_str(), "critical" | "high")
}

fn place(f: &Finding) -> Place {
    let counted = grouping_rule_id(f);
    Place {
        repo: f.repo.clone(),
        path: f.path.clone(),
        line: f.line,
        rule: f.rule_id.clone(),
        counted_under: (counted != f.rule_id).then(|| counted.to_string()),
        severity: severity_of(f),
        tier: tier_of(f).to_string(),
    }
}

/// Pair the problems of two runs with [`pair_runs`]. Among rows it cannot tell apart (the same
/// rule and the same quoted code) it takes them in the order given, so those at a line both runs
/// report come first: a copy of a line that only one run reports then stands without a partner,
/// not the copy both report.
fn pair(first: usize, second: usize, runs: &[LoadedRun]) -> Paired {
    let (a, b) = (&runs[first].problems, &runs[second].problems);
    let sites = |rows: &[Finding]| -> BTreeSet<(String, usize)> {
        rows.iter()
            .map(|f| (finding_match_key(f), f.line))
            .collect()
    };
    let (in_a, in_b) = (sites(a), sites(b));
    let order = |rows: &[Finding], other: &BTreeSet<(String, usize)>| -> Vec<usize> {
        let mut order: Vec<usize> = (0..rows.len()).collect();
        // A stable sort: the rows are in line order already.
        order.sort_by_key(|&i| !other.contains(&(finding_match_key(&rows[i]), rows[i].line)));
        order
    };
    let (order_a, order_b) = (order(a, &in_b), order(b, &in_a));
    let rows_a: Vec<&Finding> = order_a.iter().map(|&i| &a[i]).collect();
    let rows_b: Vec<&Finding> = order_b.iter().map(|&i| &b[i]).collect();
    let found = pair_runs(&rows_a, &rows_b);
    let mut shared: Vec<(usize, usize)> = found
        .exact
        .iter()
        .chain(&found.by_site)
        .map(|&(i, j)| (order_a[i], order_b[j]))
        .collect();
    shared.sort_unstable();
    let sorted = |left: &[usize], order: &[usize]| {
        let mut left: Vec<usize> = left.iter().map(|&i| order[i]).collect();
        left.sort_unstable();
        left
    };
    Paired {
        first,
        second,
        shared,
        only_first: sorted(&found.only_first, &order_a),
        only_second: sorted(&found.only_second, &order_b),
    }
}

/// Every pair of runs: 1 and 2, 1 and 3, 2 and 3 and so on.
pub fn pair_all(runs: &[LoadedRun]) -> Vec<Paired> {
    (0..runs.len())
        .flat_map(|a| (a + 1..runs.len()).map(move |b| (a, b)))
        .map(|(a, b)| pair(a, b, runs))
        .collect()
}

/// The rows without a partner that sit at the same place under another rule, each used once. Rows
/// at the nearest line pair first.
fn other_rule_at_place(a: &[Finding], b: &[Finding], pairing: &Paired) -> Vec<(usize, usize)> {
    let mut by_file: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for &j in &pairing.only_second {
        by_file.entry((&b[j].repo, &b[j].path)).or_default().push(j);
    }
    let mut near: Vec<(usize, usize, usize)> = Vec::new();
    for &i in &pairing.only_first {
        for &j in by_file
            .get(&(a[i].repo.as_str(), a[i].path.as_str()))
            .into_iter()
            .flatten()
        {
            let other_rule = current_id(&a[i].rule_id) != current_id(&b[j].rule_id);
            if other_rule && same_place(&a[i], &b[j]) {
                near.push((a[i].line.abs_diff(b[j].line), i, j));
            }
        }
    }
    near.sort_unstable();
    let (mut used_a, mut used_b) = (BTreeSet::new(), BTreeSet::new());
    let mut out = Vec::new();
    for (_, i, j) in near {
        if !used_a.contains(&i) && !used_b.contains(&j) {
            used_a.insert(i);
            used_b.insert(j);
            out.push((i, j));
        }
    }
    out.sort_unstable();
    out
}

/// The rank of a severity word in a table, the gravest first.
fn severity_order(word: &str) -> usize {
    ["critical", "high", "medium", "low", "info"]
        .iter()
        .position(|w| *w == word)
        .unwrap_or(usize::MAX)
}

/// The graver of two severities: a shared problem the runs rate differently counts under it.
fn graver(a: String, b: String) -> String {
    if severity_order(&b) < severity_order(&a) {
        b
    } else {
        a
    }
}

/// Compare two runs over their pairing.
pub fn compare_pair(runs: &[LoadedRun], pairing: &Paired) -> PairComparison {
    let (run_a, run_b) = (&runs[pairing.first], &runs[pairing.second]);
    let (a, b) = (&run_a.problems, &run_b.problems);
    let mut counts = Counts::default();
    let mut tables: [BTreeMap<String, Counts>; 3] = Default::default();
    let mut count = |keys: [String; 3], add: &dyn Fn(&mut Counts)| {
        add(&mut counts);
        for (table, key) in tables.iter_mut().zip(keys) {
            add(table.entry(key).or_default());
        }
    };
    let keys = |f: &Finding, severity: String| {
        [
            severity,
            tier_of(f).to_string(),
            current_id(&f.rule_id).to_string(),
        ]
    };
    let mut moved = Vec::new();
    let mut severity_differs = Vec::new();
    let mut held_differs = Vec::new();
    let mut critical_and_high = Shares::default();
    let mut all_severities = Shares::default();
    let add = |share: &mut Share, differs: bool| {
        share.of += 1;
        share.differ += usize::from(differs);
    };
    for &(i, j) in &pairing.shared {
        let (x, y) = (&a[i], &b[j]);
        let (at_other_line, other_severity) = (x.line != y.line, severity_of(x) != severity_of(y));
        let (held_x, held_y) = (row_has_a_hold_of_its_own(x), row_has_a_hold_of_its_own(y));
        for (row, other) in [(x, y), (y, x)] {
            add(&mut all_severities.missing, false);
            if major(row) {
                add(&mut critical_and_high.missing, !major(other));
            }
        }
        for shares in std::iter::once(&mut all_severities)
            .chain((major(x) || major(y)).then_some(&mut critical_and_high))
        {
            add(&mut shares.severity, other_severity);
            add(&mut shares.held, held_x != held_y);
        }
        let shared = || Shared {
            first: place(x),
            second: place(y),
        };
        if at_other_line {
            moved.push(shared());
        }
        if other_severity {
            severity_differs.push(shared());
        }
        if held_x != held_y {
            held_differs.push(HeldInOne {
                first: place(x),
                second: place(y),
                held_in: if held_x { run_a.number } else { run_b.number },
            });
        }
        count(keys(x, graver(severity_of(x), severity_of(y))), &|c| {
            if at_other_line {
                c.moved += 1;
            } else {
                c.same += 1;
            }
            c.severity_differs += usize::from(other_severity);
            c.held_differs += usize::from(held_x != held_y);
        });
    }
    for &i in &pairing.only_first {
        count(keys(&a[i], severity_of(&a[i])), &|c| c.only_first += 1);
    }
    for &j in &pairing.only_second {
        count(keys(&b[j], severity_of(&b[j])), &|c| c.only_second += 1);
    }
    let alone_in_a = pairing.only_first.iter().map(|&i| &a[i]);
    for row in alone_in_a.chain(pairing.only_second.iter().map(|&j| &b[j])) {
        add(&mut all_severities.missing, true);
        if major(row) {
            add(&mut critical_and_high.missing, true);
        }
    }
    let not_read = |rows: &[Finding], only: &[usize], other: &LoadedRun| {
        let files = other.files_not_read();
        only.iter()
            .filter(|&&i| files.contains(&(rows[i].repo.as_str(), rows[i].path.as_str())))
            .count()
    };
    let [by_severity, by_tier, by_rule] = tables.map(|t| {
        t.into_iter()
            .map(|(key, counts)| CountRow { key, counts })
            .collect::<Vec<_>>()
    });
    let mut by_severity = by_severity;
    by_severity.sort_by_key(|r| severity_order(&r.key));
    PairComparison {
        first: run_a.number,
        second: run_b.number,
        counts,
        critical_and_high,
        all_severities,
        by_severity,
        by_tier,
        by_rule,
        moved,
        only_first: pairing.only_first.iter().map(|&i| place(&a[i])).collect(),
        only_second: pairing.only_second.iter().map(|&j| place(&b[j])).collect(),
        same_place_other_rule: other_rule_at_place(a, b, pairing)
            .into_iter()
            .map(|(i, j)| Shared {
                first: place(&a[i]),
                second: place(&b[j]),
            })
            .collect(),
        severity_differs,
        held_differs,
        only_first_not_read_in_second: not_read(a, &pairing.only_first, run_b),
        only_second_not_read_in_first: not_read(b, &pairing.only_second, run_a),
    }
}

/// In how many of the runs each problem was found, read from the same pairings the tables count.
/// A problem of a later run joins the problem of the earliest run it pairs with, and a run holds a
/// problem at most once.
pub fn presence(runs: &[LoadedRun], pairings: &[Paired]) -> Vec<Presence> {
    // For each run, the group of each of its problems.
    let mut group_of: Vec<Vec<Option<usize>>> =
        runs.iter().map(|r| vec![None; r.problems.len()]).collect();
    // For each group, its place in each run that found it.
    let mut groups: Vec<BTreeMap<usize, usize>> = Vec::new();
    for later in 0..runs.len() {
        for p in pairings.iter().filter(|p| p.second == later) {
            for &(i, j) in &p.shared {
                let Some(group) = group_of[p.first][i] else {
                    continue;
                };
                if group_of[later][j].is_none() && !groups[group].contains_key(&later) {
                    group_of[later][j] = Some(group);
                    groups[group].insert(later, j);
                }
            }
        }
        for (j, group) in group_of[later].iter_mut().enumerate() {
            if group.is_none() {
                *group = Some(groups.len());
                groups.push(BTreeMap::from([(later, j)]));
            }
        }
    }
    let mut out: Vec<Presence> = groups
        .iter()
        .filter_map(|g| {
            let (&run, &row) = g.iter().next()?;
            Some(Presence {
                place: place(&runs[run].problems[row]),
                found_in: g.keys().map(|&r| runs[r].number).collect(),
            })
        })
        .collect();
    out.sort_by(|x, y| {
        let key = |p: &Presence| {
            (
                p.place.repo.clone(),
                p.place.path.clone(),
                p.place.line,
                p.place.rule.clone(),
            )
        };
        key(x).cmp(&key(y))
    });
    out
}

/// What a deterministic row says, without its severity: a row of the model at the same place can be
/// folded into it and then raises its severity.
type Exact = (String, String, usize, String, String);

fn exact(f: &Finding) -> Exact {
    (
        f.repo.clone(),
        f.path.clone(),
        f.line,
        current_id(&f.rule_id).to_string(),
        f.snippet.clone(),
    )
}

/// Where a deterministic row was reported and by which tool.
type Site = (String, String, usize, String, Option<String>);

fn site(f: &Finding) -> Site {
    (
        f.repo.clone(),
        f.path.clone(),
        f.line,
        current_id(&f.rule_id).to_string(),
        f.preview_tool.clone(),
    )
}

/// The deterministic rows a run holds that are not rows of their own: folded into another row at
/// their place, or set aside after a model's answer about their rule. The check gave the same
/// result; only what became of it follows the model.
fn elsewhere(run: &LoadedRun) -> BTreeSet<Site> {
    let folded = run.report.findings.iter().flat_map(|f| {
        f.flagged_by.iter().map(move |b| {
            (
                f.repo.clone(),
                b.path.clone(),
                b.line,
                current_id(&b.rule_id).to_string(),
                b.tool.clone(),
            )
        })
    });
    let aside = run
        .report
        .discarded
        .iter()
        .filter(|f| tier_of(f) == "deterministic")
        .map(site);
    folded.chain(aside).collect()
}

/// The deterministic rows only one of two runs holds, each run against the first. No model takes
/// part in them, so with the same code and the same rules there must be none.
pub fn deterministic_differences(runs: &[LoadedRun]) -> Vec<DeterministicDifference> {
    let Some((first, others)) = runs.split_first() else {
        return Vec::new();
    };
    others
        .iter()
        .flat_map(|other| {
            let mut out = missing(first, other);
            out.extend(missing(other, first));
            out
        })
        .collect()
}

/// The deterministic rows of `run` that `other` lacks.
fn missing(run: &LoadedRun, other: &LoadedRun) -> Vec<DeterministicDifference> {
    let rows = |r: &LoadedRun| -> Vec<Finding> {
        r.problems
            .iter()
            .filter(|f| tier_of(f) == "deterministic")
            .cloned()
            .collect()
    };
    let mut there: HashMap<Exact, usize> = HashMap::new();
    for f in rows(other) {
        *there.entry(exact(&f)).or_default() += 1;
    }
    let kept_elsewhere = elsewhere(other);
    rows(run)
        .iter()
        .filter(|f| {
            if let Some(left) = there.get_mut(&exact(f)).filter(|n| **n > 0) {
                *left -= 1;
                return false;
            }
            !kept_elsewhere.contains(&site(f))
        })
        .map(|f| DeterministicDifference {
            in_run: run.number,
            not_in_run: other.number,
            one_build: one_build(run, other),
            place: place(f),
        })
        .collect()
}

/// Why the first two runs are no baseline: what they differ in must come from the answers alone.
fn no_baseline(a: &LoadedRun, b: &LoadedRun) -> Option<String> {
    let differ = differences(a, b);
    (!differ.is_empty()).then(|| {
        format!(
            "runs {} and {} are no baseline, because it needs two runs with equal settings: {}",
            a.number,
            b.number,
            differ.join(", ")
        )
    })
}

/// Why a run cannot be judged, or be judged against: a failed part, a rule that was not assessed
/// or a reused answer makes the runs differ, or agree, for another reason than the model's answers.
/// The rules in `without_files` were not assessed in any of the runs, because the code they all read
/// holds no file for them (a rule about CI files in a repository without any). That is a fact about
/// the code, and none of the runs missed anything.
fn not_judged(run: &LoadedRun, without_files: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let n = run.number;
    if run.failed_part_changes_problems() {
        out.push(format!(
            "a part of run {n} failed, and what it did not read is no difference between answers"
        ));
    }
    let rules: Vec<String> = run
        .not_assessed()
        .into_keys()
        .filter(|rule| !without_files.contains(rule))
        .collect();
    if !rules.is_empty() {
        out.push(format!("run {n} did not assess {}", rules.join(", ")));
    }
    if run.files_reused() > 0 {
        out.push(format!(
            "run {n} took the problems of {} from an earlier inspection, so they are no answer of \
             its own (start a run with `--full` for this)",
            crate::arch_proof::counted(run.files_reused(), "file", "files")
        ));
    }
    out
}

/// The verdict on every run after the first two, which are the baseline.
pub fn baselines(runs: &[LoadedRun], pairs: &[PairComparison]) -> Vec<Baseline> {
    let [a, b, others @ ..] = runs else {
        return Vec::new();
    };
    let between = |x: &LoadedRun, y: &LoadedRun| {
        pairs
            .iter()
            .find(|p| p.first == x.number && p.second == y.number)
    };
    let Some(baseline) = between(a, b) else {
        return Vec::new();
    };
    type Group = fn(&PairComparison) -> Shares;
    type Kind = fn(Shares) -> Share;
    let severities: [(&'static str, Group); 2] = [
        ("critical and high", |p| p.critical_and_high),
        ("all severities", |p| p.all_severities),
    ];
    let kinds: [(&'static str, Kind); 3] = [
        (MISSING, |s| s.missing),
        (SEVERITY, |s| s.severity),
        (HELD, |s| s.held),
    ];
    others
        .iter()
        .filter_map(|run| {
            let (to_a, to_b) = (between(a, run)?, between(b, run)?);
            let mut groups = Vec::new();
            for (severities, group) in severities {
                for (difference, kind) in kinds {
                    let pick = |p: &PairComparison| kind(group(p));
                    let (base, to_first, to_second) = (pick(baseline), pick(to_a), pick(to_b));
                    groups.push(BaselineGroup {
                        severities,
                        difference,
                        baseline: base,
                        to_first,
                        to_second,
                        within: to_first.within(&base) && to_second.within(&base),
                    });
                }
            }
            let mut why: Vec<String> = no_baseline(a, b).into_iter().collect();
            let three = [a, b, run];
            let without_files = three
                .map(|r| -> BTreeSet<String> {
                    let rules = r.not_assessed().into_iter();
                    rules
                        .filter(|(_, no_file)| *no_file)
                        .map(|(rule, _)| rule)
                        .collect()
                })
                .into_iter()
                .reduce(|x, y| &x & &y)
                .unwrap_or_default();
            why.extend(
                three
                    .into_iter()
                    .flat_map(|r| not_judged(r, &without_files)),
            );
            Some(Baseline {
                run: run.number,
                within: why.is_empty().then(|| groups.iter().all(|g| g.within)),
                not_judged: (!why.is_empty()).then(|| why.join("; ")),
                groups,
            })
        })
        .collect()
}
