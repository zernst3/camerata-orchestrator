//! The Fix (item #1, design R-4): a set of sub-groups whose places are one change.
//!
//! A sub-group never crosses a rule family, so one committed secret can sit in five sub-groups
//! (a hardcoded secret, a vendor token, a service-role client, a public env prefix, an AI secret
//! exposure) and a sixth for its file. The place is the only key that joins them. A Fix is worked
//! out ONCE, from the rows and the tree alone: never from a decision, so a Fix id is the same
//! before, during and after the review.
//!
//! # The merge key
//!
//! A sub-group's place set is the (repo, file, line) of every row of it that says something is
//! wrong. Two sub-groups merge when their place sets are equal or one is contained in the other:
//! the smaller folds into the smallest set that contains it, and a chain folds into its largest
//! set. Overlap never merges, so a 50-place sub-group that shares one place with another cannot
//! swallow it and nothing chains through a shared place. A sub-group with two containing sets that
//! do not contain each other stays its own Fix (fail closed toward duplicates). A dependency
//! sub-group and a sub-group of observations (conventions, rules that could not be completed)
//! never merge.
//!
//! A whole-file place (line 0) of a file contains every line place of that file, but only when the
//! sub-group of the whole file is at least as severe as the worst row of the sub-group of lines: a
//! critical "committed `.env.production`" absorbs line 6 of it, a low "license header" never
//! absorbs a critical secret.
//!
//! # One Fix, one repository (#612)
//!
//! A Fix lists places in one repository only. A merged Fix whose rows span several repositories is
//! split into one Fix for each repository, after the merge and before the shares are worked out.
//! The split is deterministic: the id of a per-repository Fix is the hash of the former members
//! plus the repository, the Fixes sort by their members and then their repository, and each lists
//! the others from the same former Fix in `siblings` (the same change, in another repository). A
//! Fix that is in one repository keeps its id, so a decision on it is unchanged. The former Fix id
//! is kept in `split_from`, so a decision recorded on it before the split still reads on each
//! per-repository Fix ([`ReviewTree::decision_ids_of`]).
//!
//! # An open question is a Fix of its own
//!
//! A sub-group of open questions takes no part in the merge: it folds into nothing, takes nothing
//! in and is one Fix for each question ([`super::questions`]).
//!
//! Nothing here removes, hides or changes a row. The merge is a ledger entry
//! ([`FixMergeBlock`]), not a decision record.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::questions::{all_questions, fixes_of_questions};
use super::{is_thrown_out_id, NodeLevel, ReviewTree};
use crate::onboard::Finding;

/// The id prefix of a node-scope decision on a Fix (`fix:<id>`).
pub const FIX_PREFIX: &str = "fix:";

/// The ledger stage name of the merge.
pub const FIX_MERGE_STAGE: &str = "fix-merge";

/// One place: a file and line of a repo (line 0 is the whole file).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FixPlace {
    pub repo: String,
    pub path: String,
    pub line: usize,
}

/// A place two Fixes both list without one containing the other (a true partial overlap).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixShare {
    /// The other Fix.
    pub fix: String,
    /// How many places the two have in common.
    pub places: usize,
}

/// One Fix: the sub-groups that are one change, and everything it covers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixNode {
    /// Twelve hex digits, the same for the same members on every run.
    pub id: String,
    /// The sub-group node ids, sorted. The first is the Fix's anchor; the rest were folded in.
    pub members: Vec<String>,
    /// The union of the members' places, sorted.
    pub places: Vec<FixPlace>,
    /// Every rule id of the members' rows, sorted. A row whose invented id fits a library rule
    /// (#616) is listed by that rule.
    pub rules: Vec<String>,
    /// The Fixes this one shares a place with and does not contain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shares: Vec<FixShare>,
    /// The repository of a Fix split from a Fix that spanned several (#612); empty for a Fix that
    /// was never split (its places name their one repository).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repo: String,
    /// The id of the Fix this one was split from, empty when it was not split.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub split_from: String,
    /// The other Fixes split from the same Fix: the same change in another repository. Sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub siblings: Vec<String>,
    /// The site keys of a split Fix, sorted: the rows of its members that are in its repository
    /// (a member can be shared with a sibling). Empty for a Fix that was not split, which covers
    /// every row of its members.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub site_keys: Vec<String>,
}

impl FixNode {
    /// Whether this Fix was split from a Fix that spanned several repositories.
    pub fn is_split(&self) -> bool {
        !self.split_from.is_empty()
    }

    /// The node-scope decision id of this Fix.
    pub fn node_id(&self) -> String {
        format!("{FIX_PREFIX}{}", self.id)
    }
}

/// The merge as the ledger records it: sub-groups in equals Fixes out plus those folded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixMergeBlock {
    pub stage: String,
    pub sub_groups_in: usize,
    pub fixes_out: usize,
    /// How many of `fixes_out` are extra per-repository Fixes split from a Fix (#612): a split
    /// into three repositories is three Fixes out and two extra.
    #[serde(default)]
    pub split_extra: usize,
    /// Each folded sub-group and the Fix it was folded into.
    pub folded: Vec<(String, String)>,
}

impl FixMergeBlock {
    /// Sub-groups in equals Fixes out plus those folded.
    pub fn is_integral(&self) -> bool {
        self.sub_groups_in + self.split_extra == self.fixes_out + self.folded.len()
    }

    /// The block for `fixes` over `sub_groups_in` sub-groups.
    pub fn of(fixes: &[FixNode], sub_groups_in: usize) -> Self {
        // The per-repository Fixes of one former Fix share members: the former Fix's members are
        // folded once, over the union of its parts' members, the first sub-group standing as the
        // anchor and each other one folded into the first part.
        let mut folded: Vec<(String, String)> = Vec::new();
        let mut seen_split: BTreeSet<&str> = BTreeSet::new();
        for fx in fixes {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            if fx.split_from.is_empty() {
                folded.extend(fx.members.iter().skip(1).map(|m| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    (m.clone(), fx.id.clone())
                }));
            } else if seen_split.insert(fx.split_from.as_str()) {
                let union: BTreeSet<&String> = fixes
                    .iter()
                    .filter(|o| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        o.split_from == fx.split_from
                    })
                    .flat_map(|o| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        o.members.iter()
                    })
                    .collect();
                // Each folded sub-group is recorded against the first part that holds it.
                for m in union.into_iter().skip(1) {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    let holder = fixes
                        .iter()
                        .find(|o| {
                            #[cfg(test)]
                            super::work_count::tick(super::work_count::Site::TreeAssembly);
                            o.split_from == fx.split_from && o.members.contains(m)
                        })
                        .map_or(fx.id.as_str(), |o| o.id.as_str());
                    folded.push((m.clone(), holder.to_string()));
                }
            }
        }
        let split = fixes.iter().filter(|fx| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            fx.is_split()
        });
        let split_extra = split.clone().count()
            - split
                .map(|fx| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    fx.split_from.as_str()
                })
                .collect::<BTreeSet<_>>()
                .len();
        Self {
            stage: FIX_MERGE_STAGE.to_string(),
            sub_groups_in,
            fixes_out: fixes.len(),
            split_extra,
            folded,
        }
    }
}

/// The id of a Fix of `members` (sub-group ids, in any order).
pub fn fix_id_of(members: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut sorted: Vec<&str> = members
        .iter()
        .map(|m| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            m.as_str()
        })
        .collect();
    sorted.sort_unstable();
    Sha256::digest(sorted.join("\n").as_bytes())
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One sub-group as the merge sees it.
struct Candidate {
    id: String,
    places: BTreeSet<FixPlace>,
    /// Rank of the worst row (0 is critical); smaller is worse.
    worst: u8,
    mergeable: bool,
    rules: BTreeSet<String>,
    /// The (repo, file) of every whole-file place, worked out once.
    whole_files: BTreeSet<(String, String)>,
}

impl Candidate {
    /// Whether `self` contains every place of `other`, a whole-file place counting for the lines
    /// of its file when `self` is at least as severe as `other`'s worst row.
    fn covers(&self, other: &Self) -> bool {
        // A set absorbs another only if it is at least as severe: a critical row on a line a
        // low lint group also flags keeps its own Fix.
        self.worst <= other.worst
            && other.places.iter().all(|p| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                self.places.contains(p)
                    || (p.line > 0 && self.whole_files.contains(&(p.repo.clone(), p.path.clone())))
            })
    }
}

fn severity_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

/// Whether a row says something is wrong at its place (a defect, a departure, or a row with no
/// kind), as opposed to an observation.
fn is_problem(f: &Finding) -> bool {
    use camerata_api_types::audit::FindingKind;
    matches!(
        f.kind,
        None | Some(FindingKind::Defect) | Some(FindingKind::Deviation(_))
    )
}

fn place_of(f: &Finding) -> FixPlace {
    FixPlace {
        repo: f.repo.clone(),
        path: f.path.clone(),
        line: f.line,
    }
}

/// The Fixes of `findings` over the sub-groups of `tree`, sorted by their members and then their
/// repository. Pure and deterministic. Every sub-group of the tree is in at least one Fix, a
/// sub-group with no rows included; a sub-group with rows in several repositories is in one Fix
/// for each ([`split_by_repo`]).
pub fn merge_fixes(tree: &ReviewTree, findings: &[Finding]) -> Vec<FixNode> {
    let mut rows_of: HashMap<&str, Vec<&Finding>> = HashMap::new();
    for f in findings {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        if let Some(sub) = f.group_path.get(2) {
            rows_of.entry(sub.as_str()).or_default().push(f);
        }
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut questions: Vec<FixNode> = Vec::new();
    let mut all_places: HashMap<String, BTreeSet<FixPlace>> = HashMap::new();
    let mut subs: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            n.level == NodeLevel::Subgroup && !is_thrown_out_id(&n.id)
        })
        .map(|n| n.id.as_str())
        .collect();
    subs.sort_unstable();
    subs.dedup();
    for id in subs {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let rows = rows_of.get(id).map(Vec::as_slice).unwrap_or_default();
        if all_questions(rows) {
            questions.extend(fixes_of_questions(id, rows));
            continue;
        }
        let is_dependency = rows.iter().any(|f| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID
        });
        let problems: Vec<&&Finding> = rows
            .iter()
            .filter(|f| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                is_problem(f)
            })
            .collect();
        let places: BTreeSet<FixPlace> = problems
            .iter()
            .map(|f| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                place_of(f)
            })
            .collect();
        all_places.insert(
            id.to_string(),
            rows.iter()
                .map(|f| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    place_of(f)
                })
                .collect::<BTreeSet<_>>(),
        );
        candidates.push(Candidate {
            whole_files: places
                .iter()
                .filter(|p| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    p.line == 0
                })
                .map(|p| (p.repo.clone(), p.path.clone()))
                .collect(),
            id: id.to_string(),
            worst: problems
                .iter()
                .map(|f| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    severity_rank(&f.severity)
                })
                .min()
                .unwrap_or(3),
            mergeable: !is_dependency && !places.is_empty(),
            places,
            rules: rows
                .iter()
                .map(|f| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    crate::rule_fit::grouping_rule_id(f).to_string()
                })
                .collect(),
        });
    }

    // Sub-groups with exactly the same places are one class from the start.
    let mut class_of: Vec<usize> = vec![0; candidates.len()];
    let mut classes: Vec<Vec<usize>> = Vec::new();
    let mut by_places: BTreeMap<&BTreeSet<FixPlace>, usize> = BTreeMap::new();
    for (i, c) in candidates.iter().enumerate() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        if !c.mergeable {
            class_of[i] = classes.len();
            classes.push(vec![i]);
            continue;
        }
        let at = *by_places.entry(&c.places).or_insert(classes.len());
        if at == classes.len() {
            classes.push(Vec::new());
        }
        classes[at].push(i);
        class_of[i] = at;
    }
    // A class's stand-in is its first sub-group, with the worst severity of all of them.
    let stand_in = |class: usize| -> Candidate {
        let first = &candidates[classes[class][0]];
        Candidate {
            id: first.id.clone(),
            places: first.places.clone(),
            worst: classes[class]
                .iter()
                .map(|&i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    candidates[i].worst
                })
                .min()
                .unwrap_or(3),
            mergeable: first.mergeable,
            rules: BTreeSet::new(),
            whole_files: first.whole_files.clone(),
        }
    };
    let reps: Vec<Candidate> = (0..classes.len())
        .map(|class| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            stand_in(class)
        })
        .collect();

    // Each class folds into the smallest class that contains it, when there is exactly one. A
    // container must hold the class's first place or the whole file of it, so only those are asked.
    let mut holding: HashMap<&FixPlace, Vec<usize>> = HashMap::new();
    let mut whole_of: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (i, rep) in reps.iter().enumerate().filter(|(_, r)| {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        r.mergeable
    }) {
        for p in &rep.places {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            holding.entry(p).or_default().push(i);
        }
        for (repo, path) in &rep.whole_files {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            whole_of
                .entry((repo.as_str(), path.as_str()))
                .or_default()
                .push(i);
        }
    }
    let mut parent: Vec<Option<usize>> = vec![None; classes.len()];
    for s in 0..classes.len() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        if !reps[s].mergeable {
            continue;
        }
        let Some(first) = reps[s].places.iter().next() else {
            continue;
        };
        let mut asked: BTreeSet<usize> =
            holding.get(first).into_iter().flatten().copied().collect();
        if first.line > 0 {
            asked.extend(
                whole_of
                    .get(&(first.repo.as_str(), first.path.as_str()))
                    .into_iter()
                    .flatten()
                    .copied(),
            );
        }
        let containers: Vec<usize> = asked
            .into_iter()
            .filter(|&t| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                t != s && reps[t].covers(&reps[s]) && !reps[s].covers(&reps[t])
            })
            .collect();
        let minimal: Vec<usize> = containers
            .iter()
            .copied()
            .filter(|&t| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                !containers.iter().any(|&u| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    u != t && reps[t].covers(&reps[u]) && !reps[u].covers(&reps[t])
                })
            })
            .collect();
        if let [only] = minimal.as_slice() {
            parent[s] = Some(*only);
        } else if minimal.len() > 1 {
            // R-4a: two containers that do not contain each other. When exactly one of them holds
            // at least one place of the class through its whole file (ruling 1's severity
            // condition already holds, or it would not cover) and the rest hold the class by
            // place, the class folds into that whole-file container: the file and its lines are
            // one change.
            let by_whole_file: Vec<usize> = minimal
                .iter()
                .copied()
                .filter(|&t| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    reps[s].places.iter().any(|p| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        !reps[t].places.contains(p)
                    })
                })
                .collect();
            if let [only] = by_whole_file.as_slice() {
                parent[s] = Some(*only);
            }
        }
    }
    let root_of = |start: usize| -> usize {
        let mut at = start;
        let mut seen = BTreeSet::new();
        while let Some(next) = parent[at] {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            if !seen.insert(at) {
                break;
            }
            at = next;
        }
        at
    };

    let mut by_root: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for class in 0..classes.len() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        by_root.entry(root_of(class)).or_default().push(class);
    }
    let mut fixes: Vec<FixNode> = by_root
        .into_values()
        .map(|group| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            let mut members: Vec<String> = group
                .iter()
                .flat_map(|&class| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    classes[class].iter().map(|&i| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        candidates[i].id.clone()
                    })
                })
                .collect();
            members.sort();
            let places: BTreeSet<FixPlace> = members
                .iter()
                .flat_map(|m| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    all_places.get(m).into_iter().flatten().cloned()
                })
                .collect();
            let rules: BTreeSet<String> = group
                .iter()
                .flat_map(|&class| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    classes[class].iter()
                })
                .flat_map(|&i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    candidates[i].rules.iter().cloned()
                })
                .collect();
            FixNode {
                id: fix_id_of(&members),
                members,
                places: places.into_iter().collect(),
                rules: rules.into_iter().collect(),
                shares: Vec::new(),
                ..FixNode::default()
            }
        })
        .collect();
    fixes.sort_by(|a, b| a.members.cmp(&b.members));
    let mut fixes = split_by_repo(fixes, &rows_of);
    fixes.extend(questions);
    fixes.sort_by(|a, b| {
        (&a.members, &a.repo, &a.site_keys).cmp(&(&b.members, &b.repo, &b.site_keys))
    });

    // Fixes that list one place between them and do not contain each other say so, both ways.
    let mut at_place: BTreeMap<&FixPlace, Vec<usize>> = BTreeMap::new();
    for (i, fx) in fixes.iter().enumerate() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        for p in &fx.places {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            at_place.entry(p).or_default().push(i);
        }
    }
    let mut shared: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for list in at_place.values() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        for (n, &a) in list.iter().enumerate() {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            for &b in &list[n + 1..] {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                *shared.entry((a, b)).or_default() += 1;
            }
        }
    }
    // A whole-file place shares each line place of its file that another Fix holds and this Fix
    // does not already hold itself (that one place is counted above).
    /// Per file: each Fix that holds lines of it, with those lines.
    type LinesIn<'a> = HashMap<(&'a str, &'a str), Vec<(usize, Vec<usize>)>>;
    let mut lines_in: LinesIn = HashMap::new();
    for (i, fx) in fixes.iter().enumerate() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let mut per_file: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for p in fx.places.iter().filter(|p| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            p.line > 0
        }) {
            per_file
                .entry((p.repo.as_str(), p.path.as_str()))
                .or_default()
                .push(p.line);
        }
        for (file, lines) in per_file {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            lines_in.entry(file).or_default().push((i, lines));
        }
    }
    for (a, fx) in fixes.iter().enumerate() {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        for p in fx.places.iter().filter(|p| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            p.line == 0
        }) {
            for (b, lines) in lines_in
                .get(&(p.repo.as_str(), p.path.as_str()))
                .into_iter()
                .flatten()
                .filter(|(b, _)| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    *b != a
                })
            {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                let n = lines
                    .iter()
                    .filter(|line| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        !fx.places.iter().any(|q| {
                            #[cfg(test)]
                            super::work_count::tick(super::work_count::Site::TreeAssembly);
                            q.repo == p.repo && q.path == p.path && q.line == **line
                        })
                    })
                    .count();
                if n > 0 {
                    *shared.entry((a.min(*b), a.max(*b))).or_default() += n;
                }
            }
        }
    }
    for ((a, b), places) in shared {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let (ida, idb) = (fixes[a].id.clone(), fixes[b].id.clone());
        fixes[a].shares.push(FixShare { fix: idb, places });
        fixes[b].shares.push(FixShare { fix: ida, places });
    }
    fixes
}

/// Split every Fix whose rows span more than one repository into one Fix per repository (#612).
/// Pure and deterministic: the same Fixes and rows give the same ids, order and text.
fn split_by_repo(fixes: Vec<FixNode>, rows_of: &HashMap<&str, Vec<&Finding>>) -> Vec<FixNode> {
    let mut out: Vec<FixNode> = Vec::with_capacity(fixes.len());
    for fx in fixes {
        #[cfg(test)]
        super::work_count::tick(super::work_count::Site::TreeAssembly);
        let mut by_repo: BTreeMap<&str, Vec<(&str, &Finding)>> = BTreeMap::new();
        for m in &fx.members {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            for f in rows_of.get(m.as_str()).into_iter().flatten() {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                by_repo.entry(f.repo.as_str()).or_default().push((m, f));
            }
        }
        if by_repo.len() < 2 {
            out.push(fx);
            continue;
        }
        let mut parts: Vec<FixNode> = Vec::new();
        for (repo, rows) in &by_repo {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            let members: BTreeSet<String> = rows
                .iter()
                .map(|(m, _)| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    (*m).to_string()
                })
                .collect();
            let members: Vec<String> = members.into_iter().collect();
            let mut keyed = members.clone();
            keyed.push(format!("repo:{repo}"));
            let site_keys: BTreeSet<String> = rows
                .iter()
                .map(|(_, f)| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    f.site_key.clone()
                })
                .collect();
            parts.push(FixNode {
                id: fix_id_of(&keyed),
                places: rows
                    .iter()
                    .map(|(_, f)| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        place_of(f)
                    })
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                rules: rows
                    .iter()
                    .map(|(_, f)| {
                        #[cfg(test)]
                        super::work_count::tick(super::work_count::Site::TreeAssembly);
                        crate::rule_fit::grouping_rule_id(f).to_string()
                    })
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                members,
                shares: Vec::new(),
                repo: (*repo).to_string(),
                split_from: fx.id.clone(),
                siblings: Vec::new(),
                site_keys: site_keys.into_iter().collect(),
            });
        }
        let ids: Vec<String> = parts.iter().map(|p| p.id.clone()).collect();
        for part in &mut parts {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            part.siblings = ids
                .iter()
                .filter(|i| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    **i != part.id
                })
                .cloned()
                .collect();
            part.siblings.sort();
        }
        out.extend(parts);
    }
    out.sort_by(|a, b| (&a.members, &a.repo).cmp(&(&b.members, &b.repo)));
    out
}

impl ReviewTree {
    /// Work the Fixes out again from `findings` and store them. Returns what the ledger records.
    pub fn refresh_fixes(&mut self, findings: &[Finding]) -> FixMergeBlock {
        self.fixes = merge_fixes(self, findings);
        self.fix_merge_block()
    }

    /// The merge as the ledger records it: the sub-groups of the tree in, the stored Fixes out.
    pub fn fix_merge_block(&self) -> FixMergeBlock {
        let sub_groups = self
            .nodes
            .iter()
            .filter(|n| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                n.level == NodeLevel::Subgroup && !is_thrown_out_id(&n.id)
            })
            .count();
        FixMergeBlock::of(&self.fixes, sub_groups)
    }

    /// The first Fix a sub-group is in. A sub-group with rows in several repositories is in one
    /// Fix for each of them: [`Self::fixes_of`] lists all, [`Self::fix_of_row`] picks by repository.
    pub fn fix_of(&self, subgroup_id: &str) -> Option<&FixNode> {
        self.fixes.iter().find(|f| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            f.members.iter().any(|m| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                m == subgroup_id
            })
        })
    }

    /// Every Fix a sub-group is in (more than one only for a sub-group split by repository).
    pub fn fixes_of<'a>(&'a self, subgroup_id: &'a str) -> impl Iterator<Item = &'a FixNode> + 'a {
        self.fixes.iter().filter(move |f| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            f.members.iter().any(|m| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                m == subgroup_id
            })
        })
    }

    /// The Fix of the row `site_key` of `subgroup_id` in `repo`.
    pub fn fix_of_row(&self, subgroup_id: &str, repo: &str, site_key: &str) -> Option<&FixNode> {
        // A split Fix is matched by its repository exactly (a row with no repository is a repository
        // of its own) and one of questions by its row; a Fix that was never split holds every row of
        // its members.
        self.fixes
            .iter()
            .filter(|f| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                f.members.iter().any(|m| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    m == subgroup_id
                })
            })
            .find(|f| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                !f.is_split()
                    || (f.repo == repo
                        && (!f.is_of_questions() || f.site_keys.iter().any(|k| k == site_key)))
            })
    }

    /// The ids a decision on the Fix `node_id` may be recorded under: its own, and the id of the
    /// Fix it was split from (a decision made before the split reads on each per-repository Fix).
    pub fn decision_ids_of(&self, node_id: &str) -> Vec<String> {
        let mut ids = vec![node_id.to_string()];
        if let Some(fx) = self.fix(node_id).filter(|f| f.is_split()) {
            ids.push(format!("{FIX_PREFIX}{}", fx.split_from));
        }
        ids
    }

    /// Whether `node_id` names a Fix that no longer exists but that one or more Fixes were split
    /// from.
    pub fn is_split_origin(&self, node_id: &str) -> bool {
        node_id
            .strip_prefix(FIX_PREFIX)
            .is_some_and(|bare| self.fixes.iter().any(|f| f.split_from == bare))
    }

    /// Whether a stored Fix lists places in more than one repository: a tree stored before the
    /// split by repository (#612). Work the Fixes out again ([`Self::refresh_fixes`]).
    pub fn fixes_span_repos(&self) -> bool {
        self.fixes.iter().any(|fx| {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            fx.places
                .iter()
                .map(|p| {
                    #[cfg(test)]
                    super::work_count::tick(super::work_count::Site::TreeAssembly);
                    p.repo.as_str()
                })
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        })
    }

    /// Whether the stored Fixes are older than a rule they are drawn by: work them out again
    /// ([`Self::refresh_fixes`]).
    pub fn fixes_are_stale(&self) -> bool {
        self.fixes_span_repos() || self.questions_share_a_fix()
    }

    /// The Fix with this id, or `fix:<id>`.
    pub fn fix(&self, id: &str) -> Option<&FixNode> {
        let bare = id.strip_prefix(FIX_PREFIX).unwrap_or(id);
        self.fixes.iter().find(|f| f.id == bare)
    }

    /// Whether a decision can be made at this id: a tree node, a Fix or a place.
    pub fn is_decidable(&self, id: &str) -> bool {
        if let Some(bare) = id.strip_prefix(FIX_PREFIX) {
            return self.fixes.iter().any(|f| f.id == bare) || self.is_split_origin(id);
        }
        if id.starts_with(super::PLACE_PREFIX) {
            return self.place(id).is_some();
        }
        self.node(id).is_some()
    }
}

/// Which Fix each sub-group is in, as an export reads it: the tree's stored Fixes when they cover
/// every sub-group, else worked out here from the rows (a report stored before Fixes existed).
#[derive(Debug, Clone, Default)]
pub struct FixIndex {
    /// Each sub-group's Fixes as (repository, Fix id): one entry with no repository unless the
    /// sub-group was split by repository (#612).
    by_subgroup: HashMap<String, Vec<(Option<String>, String)>>,
    /// The Fix of each open question split from its sub-group, by the question's site key.
    by_question: HashMap<String, String>,
    fixes: Vec<FixNode>,
}

impl FixIndex {
    pub fn new(tree: Option<&ReviewTree>, findings: &[Finding]) -> Self {
        let Some(tree) = tree else {
            return Self::default();
        };
        // Read once: a large report holds nearly as many Fixes as sub-groups, so looking through
        // every Fix for each sub-group costs the square of them (#683).
        let mut in_a_fix: HashSet<&str> = HashSet::new();
        for m in tree.fixes.iter().flat_map(|f| f.members.iter()) {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            in_a_fix.insert(m);
        }
        let covers_all = tree
            .nodes
            .iter()
            .filter(|n| {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                n.level == NodeLevel::Subgroup && !is_thrown_out_id(&n.id)
            })
            .all(|n| in_a_fix.contains(n.id.as_str()));
        // A Fix stored before the split by repository (#612) can list places in two repositories, and
        // one stored before each question was its own can hold several: they are worked out again
        // here, so every export draws them the same way a fresh tree does.
        let fixes = if covers_all && !tree.fixes.is_empty() && !tree.fixes_are_stale() {
            tree.fixes.clone()
        } else {
            merge_fixes(tree, findings)
        };
        let mut by_subgroup: HashMap<String, Vec<(Option<String>, String)>> = HashMap::new();
        let mut by_question: HashMap<String, String> = HashMap::new();
        for fx in &fixes {
            #[cfg(test)]
            super::work_count::tick(super::work_count::Site::TreeAssembly);
            if fx.is_split() && fx.is_of_questions() {
                let keys = fx.site_keys.iter().cloned();
                by_question.extend(keys.map(|k| (k, fx.id.clone())));
            }
            for m in &fx.members {
                #[cfg(test)]
                super::work_count::tick(super::work_count::Site::TreeAssembly);
                by_subgroup
                    .entry(m.clone())
                    .or_default()
                    .push((fx.is_split().then(|| fx.repo.clone()), fx.id.clone()));
            }
        }
        Self {
            by_subgroup,
            by_question,
            fixes,
        }
    }

    /// The Fix id of a row, or empty for a row in no sub-group.
    pub fn fix_id_of(&self, f: &Finding) -> String {
        if let Some(id) = self.by_question.get(&f.site_key) {
            return id.clone();
        }
        f.group_path
            .get(2)
            .and_then(|sub| self.by_subgroup.get(sub))
            .and_then(|list| {
                list.iter()
                    .find(|(repo, _)| repo.as_ref().is_none_or(|r| *r == f.repo))
            })
            .map(|(_, id)| id.clone())
            .unwrap_or_default()
    }

    /// The first Fix id of a sub-group (the only one unless it was split by repository).
    pub fn fix_of_subgroup(&self, subgroup_id: &str) -> Option<&str> {
        self.by_subgroup
            .get(subgroup_id)
            .and_then(|l| l.first())
            .map(|(_, id)| id.as_str())
    }

    /// Every Fix of a sub-group as (repository, Fix id); the repository is `None` for a Fix that
    /// was not split.
    pub fn fixes_of_subgroup(&self, subgroup_id: &str) -> &[(Option<String>, String)] {
        self.by_subgroup
            .get(subgroup_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn fixes(&self) -> &[FixNode] {
        &self.fixes
    }
}
