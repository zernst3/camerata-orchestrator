//! The onboarding draft and the project's saved rules.
//!
//! The draft holds what the user ticked and picked on the inspection screen; the project holds the
//! rules that are saved. A rule can be saved without the draft: a convention is adopted, an option
//! is accepted, the Rules screen is used. So the two are kept together in both directions:
//!
//! - [`follow`] puts a change of the saved rules into an open draft;
//! - [`complete`] folds the draft into the saved rules when onboarding is completed. It removes a
//!   rule only where the draft shows it was unticked, and never one the draft does not know.
//!
//! A project keeps ONE option per rule (every reader of the rules takes one). A draft that has
//! picked different ones per repository is answered with the [`OptionConflict`]s, never decided.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};

use crate::project::{ProjectRuleset, RuleSelection};

/// The key under which the app keeps the ticks of a one-repository scan.
const ONE_REPO_KEY: &str = "\u{0}__single_repo__";

/// The part of the app's draft the rules are read from.
#[derive(serde::Deserialize)]
pub(crate) struct Draft {
    pub(crate) scan: DraftScan,
    /// Repository -> the ids ticked in it. A repository with no entry was not answered.
    #[serde(default)]
    repo_selection: HashMap<String, Vec<String>>,
    /// [`pick_key`] -> the option picked.
    #[serde(default)]
    chosen: HashMap<String, String>,
    #[serde(default)]
    pub(crate) custom: Vec<crate::project::CustomRule>,
}

#[derive(serde::Deserialize)]
pub(crate) struct DraftScan {
    #[serde(default)]
    pub(crate) repos: Vec<String>,
    /// Repos the scan could not read (`(repo, reason)`). They belong to the project all the same,
    /// so completing onboarding keeps them rather than saving the survivors.
    #[serde(default)]
    pub(crate) repos_not_inspected: Vec<(String, String)>,
    #[serde(default)]
    proposed_rules: Vec<DraftRule>,
}

#[derive(serde::Deserialize)]
struct DraftRule {
    #[serde(default)]
    id: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    default_option: Option<String>,
    #[serde(default)]
    options: Vec<DraftOption>,
}

#[derive(serde::Deserialize)]
struct DraftOption {
    #[serde(default)]
    id: String,
    #[serde(default)]
    label: String,
}

/// One rule with more than one option to keep: its option differs between repositories, or the
/// inspection recommends another one than the option a repository has.
#[derive(Debug, serde::Serialize)]
pub(crate) struct OptionConflict {
    rule_id: String,
    options: Vec<ConflictOption>,
}

#[derive(Debug, Default, serde::Serialize)]
pub(crate) struct ConflictOption {
    pub(crate) option: Option<String>,
    pub(crate) label: String,
    /// Every repository it is for.
    pub(crate) repos: Vec<String>,
    /// Those of `repos` that do not have it: it is only recommended there.
    #[serde(skip)]
    pub(crate) recommended_for: Vec<String>,
}

impl ConflictOption {
    /// `"Strict" in me/api and recommended for me/web`.
    fn sentence(&self) -> String {
        let has: Vec<&str> = self
            .repos
            .iter()
            .filter(|r| !self.recommended_for.contains(r))
            .map(String::as_str)
            .collect();
        let mut places = Vec::new();
        if !has.is_empty() {
            places.push(format!("in {}", has.join(", ")));
        }
        if !self.recommended_for.is_empty() {
            places.push(format!(
                "recommended for {}",
                self.recommended_for.join(", ")
            ));
        }
        format!("\"{}\" {}", self.label, places.join(" and "))
    }
}

impl OptionConflict {
    /// The question about `rule_id`.
    pub(crate) fn new(rule_id: &str, options: Vec<ConflictOption>) -> Self {
        Self {
            rule_id: rule_id.to_string(),
            options,
        }
    }
}

/// The sentence that asks for one option per rule. `then` is what to do with the answer.
pub(crate) fn conflict_message(conflicts: &[OptionConflict], then: &str) -> String {
    let rules: Vec<String> = conflicts
        .iter()
        .map(|c| {
            let options: Vec<String> = c.options.iter().map(ConflictOption::sentence).collect();
            format!("{}: {}", c.rule_id, options.join(" or "))
        })
        .collect();
    format!(
        "Nothing was saved yet. A project keeps one option per rule, and these rules have \
         more than one to choose from. {}. Choose one option for each, then {then}.",
        rules.join("; ")
    )
}

/// The key of a pick: options are picked per repository.
fn pick_key(repo: &str, rule_id: &str) -> String {
    format!("{repo}\u{0}{rule_id}")
}

/// Which of the three lists a scope is saved in: `selections`, `cross_repo`, `process`.
fn list_of(scope: &str) -> usize {
    match scope {
        "cross-repo" => 1,
        "process" => 2,
        _ => 0,
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

impl Draft {
    /// The ticks per real repository: the one-repository key stands for the scan's repository.
    fn ticks(&self) -> BTreeMap<String, BTreeSet<&str>> {
        let mut out: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for (key, ids) in &self.repo_selection {
            for repo in crate::normalize_repos(std::slice::from_ref(key), &self.scan.repos) {
                out.entry(repo)
                    .or_default()
                    .extend(ids.iter().map(String::as_str));
            }
        }
        out
    }

    /// The option picked for `rule` in `repo`. One the rule does not have is no pick.
    fn pick(&self, repo: &str, rule: &DraftRule) -> Option<String> {
        self.chosen
            .get(&pick_key(repo, &rule.id))
            .filter(|o| rule.options.is_empty() || rule.options.iter().any(|x| x.id == **o))
            .cloned()
    }
}

/// What an open draft holds for one rule in one repository.
#[derive(Debug, Default)]
pub(crate) struct InDraft {
    /// The option that was picked. A pick that is the rule's default counts only where the rule
    /// is ticked: the screen writes the default down for every rule it lists.
    pub(crate) pick: Option<String>,
    /// The rule's default where the rule is ticked: what completing saves without a pick.
    pub(crate) default: Option<String>,
}

impl Draft {
    /// What the draft holds, by repository and upper case rule id.
    pub(crate) fn held(&self) -> HashMap<(String, String), InDraft> {
        let ticks = self.ticks();
        let mut out = HashMap::new();
        for rule in &self.scan.proposed_rules {
            for repo in &self.scan.repos {
                let ticked = ticks
                    .get(repo)
                    .is_some_and(|ids| ids.contains(rule.id.as_str()));
                let pick = self
                    .pick(repo, rule)
                    .filter(|o| ticked || Some(o) != rule.default_option.as_ref());
                let default = rule.default_option.clone().filter(|_| ticked);
                if pick.is_some() || default.is_some() {
                    let id = rule.id.trim().to_ascii_uppercase();
                    out.insert((repo.clone(), id), InDraft { pick, default });
                }
            }
        }
        out
    }
}

/// The three lists of a project's base rules: `selections`, `cross_repo`, `process`.
pub(crate) type Lists = [Vec<RuleSelection>; 3];

/// The saved rules once `draft` is completed. `project_repos` are the project's repositories, and
/// `hidden` says which proposal (id, scope, domain) this version does not show: the user could not
/// untick it, so its saved entry stays.
pub(crate) fn complete(
    saved: &ProjectRuleset,
    project_repos: &[String],
    draft: &Draft,
    hidden: impl Fn(&str, &str, &str) -> bool,
) -> Result<Lists, Vec<OptionConflict>> {
    let ticks = draft.ticks();
    let mut all_repos = project_repos.to_vec();
    for repo in draft.scan.repos.iter().chain(ticks.keys()) {
        if !all_repos.contains(repo) {
            all_repos.push(repo.clone());
        }
    }
    let mut lists: Lists = [
        saved.selections.clone(),
        saved.cross_repo.clone(),
        saved.process.clone(),
    ];
    // Rules completed before this carry the one-repository key where the repository belongs.
    for s in lists.iter_mut().flatten() {
        s.repos = crate::normalize_repos(&s.repos, &all_repos);
    }
    let hidden = |r: &DraftRule| hidden(&r.id, &r.scope, &r.domain);
    let shown = |r: &&DraftRule| !hidden(r);
    let mut conflicts = Vec::new();
    for (i, rule) in draft.scan.proposed_rules.iter().enumerate() {
        let list = list_of(&rule.scope);
        let twins = || draft.scan.proposed_rules.iter().filter(|r| r.id == rule.id);
        let ticked: Vec<&String> = ticks
            .iter()
            .filter(|(_, ids)| ids.contains(rule.id.as_str()))
            .map(|(repo, _)| repo)
            .collect();
        if hidden(rule) {
            // Ticked by an earlier version that showed it, unless the tick is a shown rule's.
            let known = lists[list].iter().any(|s| same(&s.rule_id, &rule.id));
            if !known && !ticked.is_empty() && !twins().any(|r| shown(&r)) {
                lists[list].push(RuleSelection {
                    rule_id: rule.id.clone(),
                    chosen_option: draft.pick(ticked[0], rule).or(rule.default_option.clone()),
                    repos: ticked.into_iter().cloned().collect(),
                    ..Default::default()
                });
            }
            continue;
        }
        // A tick carries only the id. When two scopes propose it, it is for the list that has the
        // rule already, else for the last one.
        let has = |l: usize| lists[l].iter().any(|s| same(&s.rule_id, &rule.id));
        let last = draft.scan.proposed_rules[i + 1..]
            .iter()
            .filter(shown)
            .all(|r| r.id != rule.id);
        let here = has(list) || (last && !twins().filter(shown).any(|r| has(list_of(&r.scope))));
        let ticked = if here { ticked } else { Vec::new() };
        match fold(&lists[list], rule, &ticked, &ticks, &all_repos, draft) {
            Ok(next) => lists[list] = next,
            Err(conflict) => conflicts.push(conflict),
        }
    }
    if conflicts.is_empty() {
        Ok(lists)
    } else {
        Err(conflicts)
    }
}

/// `list` with the draft's answer for `rule` in it.
fn fold(
    list: &[RuleSelection],
    rule: &DraftRule,
    ticked: &[&String],
    ticks: &BTreeMap<String, BTreeSet<&str>>,
    all_repos: &[String],
    draft: &Draft,
) -> Result<Vec<RuleSelection>, OptionConflict> {
    let mine = |s: &RuleSelection| same(&s.rule_id, &rule.id);
    // Where a saved entry stands whatever the draft says: the repositories it was not asked about.
    let kept = |s: &RuleSelection| -> Vec<String> {
        let repos = if s.repos.is_empty() {
            all_repos
        } else {
            &s.repos
        };
        repos
            .iter()
            .filter(|r| !ticks.contains_key(*r))
            .cloned()
            .collect()
    };
    if ticked.is_empty() {
        return Ok(list
            .iter()
            .filter_map(|s| {
                let mut s = s.clone();
                if mine(&s) {
                    let left = kept(&s);
                    if left.is_empty() && !(all_repos.is_empty() && s.repos.is_empty()) {
                        return None;
                    }
                    let whole = if s.repos.is_empty() {
                        all_repos
                    } else {
                        &s.repos
                    };
                    if left.len() != whole.len() {
                        s.repos = left;
                    }
                }
                Some(s)
            })
            .collect());
    }

    // Option -> repositories, in the order they are met. No option is the rule's default.
    let mut options: Vec<(Option<String>, Vec<String>)> = Vec::new();
    let mut put = |option: Option<String>, repo: String| {
        let option = option.or_else(|| rule.default_option.clone());
        match options.iter_mut().find(|(o, _)| *o == option) {
            Some((_, repos)) if repos.contains(&repo) => {}
            Some((_, repos)) => repos.push(repo),
            None => options.push((option, vec![repo])),
        }
    };
    for repo in ticked {
        let before = list
            .iter()
            .find(|s| mine(s) && (s.repos.is_empty() || s.repos.contains(*repo)));
        let option = draft
            .pick(repo, rule)
            .or_else(|| before.and_then(|s| s.chosen_option.clone()));
        put(option, (*repo).clone());
    }
    for s in list.iter().filter(|s| mine(s)) {
        for repo in kept(s) {
            let option = draft.pick(&repo, rule).or_else(|| s.chosen_option.clone());
            put(option, repo);
        }
    }
    if options.len() > 1 {
        return Err(OptionConflict::new(
            &rule.id,
            options
                .into_iter()
                .map(|(option, repos)| ConflictOption {
                    label: label_of(rule, option.as_deref()),
                    option,
                    repos,
                    ..Default::default()
                })
                .collect(),
        ));
    }
    let (chosen_option, mut repos) = options.remove(0);
    repos.sort();
    // A rule for the whole project stays one while it is ticked everywhere.
    if list.iter().any(|s| mine(s) && s.repos.is_empty()) && repos.len() == all_repos.len() {
        repos.clear();
    }
    let entry = RuleSelection {
        rule_id: rule.id.clone(),
        chosen_option,
        repos,
        ..Default::default()
    };
    let at = list.iter().position(mine);
    let mut out: Vec<RuleSelection> = list.iter().filter(|s| !mine(s)).cloned().collect();
    out.insert(at.unwrap_or(out.len()).min(out.len()), entry);
    Ok(out)
}

fn label_of(rule: &DraftRule, option: Option<&str>) -> String {
    let Some(id) = option else {
        return "no option".to_string();
    };
    rule.options
        .iter()
        .find(|o| o.id == id && !o.label.is_empty())
        .map_or_else(|| id.to_string(), |o| o.label.clone())
}

/// A saved rule, as the scan answers it to the screen.
#[derive(Debug, serde::Serialize)]
pub(crate) struct SavedRule {
    pub(crate) rule_id: String,
    /// The scope of the proposals this entry is about (see [`list_of`]).
    list: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    chosen_option: Option<String>,
    /// Empty: the whole project.
    pub(crate) repos: Vec<String>,
}

/// The rules `project` has saved for the repositories of a scan.
pub(crate) fn saved(project: &crate::project::Project, scanned: &[String]) -> Vec<SavedRule> {
    let rules = &project.ruleset;
    let lists = [
        ("selections", &rules.selections),
        ("cross_repo", &rules.cross_repo),
        ("process", &rules.process),
    ];
    let entries = lists
        .into_iter()
        .flat_map(|(list, rules)| rules.iter().map(move |s| (list, s)));
    entries
        .map(|(list, s)| SavedRule {
            rule_id: s.rule_id.clone(),
            list,
            chosen_option: s.chosen_option.clone(),
            repos: crate::normalize_repos(&s.repos, &project.repos),
        })
        .filter(|s| s.repos.is_empty() || s.repos.iter().any(|r| scanned.contains(r)))
        .collect()
}

/// Put what changed between two states of the saved rules into the open draft of the project, so
/// the inspection screen shows it and completing onboarding does not undo it.
pub(crate) fn follow(
    drafts: &crate::draft::DraftStore,
    project_id: &str,
    before: &ProjectRuleset,
    after: &ProjectRuleset,
) {
    let Some(mut draft) = drafts.load(project_id) else {
        return;
    };
    if put_changes(&mut draft, before, after) {
        drafts.save(project_id, draft);
    }
}

/// (rule id, repository) -> option, for the repositories of the draft's scan.
fn placed<'a>(
    rules: &'a ProjectRuleset,
    repos: &'a [String],
) -> BTreeMap<(&'a str, &'a str), Option<&'a str>> {
    let mut out = BTreeMap::new();
    let all = rules.selections.iter().chain(&rules.cross_repo);
    for s in all.chain(&rules.process) {
        let named = crate::normalize_repos(&s.repos, repos);
        for repo in repos {
            if s.repos.is_empty() || named.contains(repo) {
                out.entry((s.rule_id.as_str(), repo.as_str()))
                    .or_insert(s.chosen_option.as_deref());
            }
        }
    }
    out
}

fn put_changes(draft: &mut Value, before: &ProjectRuleset, after: &ProjectRuleset) -> bool {
    let repos: Vec<String> =
        serde_json::from_value(draft["scan"]["repos"].clone()).unwrap_or_default();
    let (was, now) = (placed(before, &repos), placed(after, &repos));
    if was == now {
        return false;
    }
    let mut changed = false;
    for ((rule, repo), option) in &now {
        if !was.contains_key(&(*rule, *repo)) {
            changed |= tick(draft, repos.len(), repo, rule, true);
        }
        let Some(option) = option else { continue };
        if was.get(&(*rule, *repo)) != Some(&Some(*option)) {
            if !draft["chosen"].is_object() {
                draft["chosen"] = json!({});
            }
            draft["chosen"][pick_key(repo, rule)] = json!(option);
            changed = true;
        }
    }
    for (rule, repo) in was.keys().filter(|k| !now.contains_key(*k)) {
        changed |= tick(draft, repos.len(), repo, rule, false);
    }
    changed
}

/// Tick or untick `rule` in `repo`. A repository the draft holds no ticks for stays without: the
/// screen starts it from the recommended and the saved rules.
fn tick(draft: &mut Value, scanned: usize, repo: &str, rule: &str, on: bool) -> bool {
    let keys = [repo, if scanned == 1 { ONE_REPO_KEY } else { repo }];
    let mut changed = false;
    for key in keys {
        let Some(ids) = draft
            .get_mut("repo_selection")
            .and_then(|s| s.get_mut(key))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        let has = ids.iter().any(|id| id == rule);
        if on && !has {
            ids.push(json!(rule));
        } else if !on && has {
            ids.retain(|id| id != rule);
        }
        changed |= on != has;
    }
    changed
}

/// The rules read from the repositories, added to what is saved. While rules cannot be written
/// into a repository, its files do not hold what the project adopted since: nothing saved is
/// removed and a saved option stands.
pub(crate) fn add_read(saved: &mut ProjectRuleset, read: &[RuleSelection]) {
    for found in read {
        let known = saved
            .selections
            .iter_mut()
            .find(|s| same(&s.rule_id, &found.rule_id));
        match known {
            // A rule for the whole project covers every repository already.
            Some(s) if s.repos.is_empty() => {}
            Some(s) => {
                for repo in &found.repos {
                    if !s.repos.contains(repo) {
                        s.repos.push(repo.clone());
                    }
                }
            }
            None => saved.selections.push(found.clone()),
        }
    }
}

/// The options picked for `rule_id` in the draft, one per repository that has a pick, for the
/// chat's list of selected rules. Older drafts keyed a pick by the rule alone.
pub(crate) fn picks_of<'a>(
    chosen: &'a HashMap<String, String>,
    rule_id: &str,
) -> BTreeSet<&'a str> {
    let suffix = pick_key("", rule_id);
    chosen
        .iter()
        .filter(|(key, _)| *key == rule_id || key.ends_with(&suffix))
        .map(|(_, option)| option.as_str())
        .collect()
}
