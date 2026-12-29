//! The Start panel: what starts from the ticked rules, below the rules table.

use super::*;
use crate::cockpit::rules::{
    apply_rules, chosen_key, is_custom_rule_id, open_governance_pr, preflight_apply,
    resolve_selection_repos, ticked_rule_ids, unresolved_rule_ids, ApplyPreflightRepo, ArmRuleReq,
    TicksOnScreen, RUN_INSPECTION_ID, SINGLE_REPO_SELECTION_KEY,
};

/// Gives the rules a press on **Inspect code against selected rules** would send at this moment.
pub(in crate::cockpit) type RulesNow = Callback<(), Vec<SelectedAuditRule>>;

/// Whether two lists ask for the same rules, each with the same text for the same repositories. The
/// order they were ticked in doesn't matter.
pub(in crate::cockpit) fn same_rules(a: &[SelectedAuditRule], b: &[SelectedAuditRule]) -> bool {
    let sorted = |rules: &[SelectedAuditRule]| {
        let mut all: Vec<_> = rules
            .iter()
            .map(|r| (r.id.clone(), r.repos.clone(), r.directive.clone()))
            .collect();
        all.sort();
        all
    };
    a.len() == b.len() && sorted(a) == sorted(b)
}

/// The missing source notice, the read limit notice, **Inspect code against selected rules**,
/// **Add rules to repo(s)** with its overwrite confirm, **Open governance PR** and the note under
/// them.
///
/// Start and Add rules act on exactly the rules ticked on screen. For the repository in view they
/// ask the rules table at the press ([`TicksOnScreen`]), so a tick made a moment ago counts and a
/// saved draft still being read changes nothing. With no rules table on the page, and for the other
/// repositories, the ticks come from `repo_selection`, which the table keeps up to date on every
/// tick; where the map has no entry, [`ticked_rule_ids`] gives the same recommended rules the table
/// starts from. The panel only reads the map: a saved draft is never overwritten from here.
#[component]
pub(in crate::cockpit) fn StartPanel(
    /// The rules of the repository in view (`view_repo`), as the rules table lists them.
    rules: Vec<ProposedRuleView>,
    /// Every repository's rules, to resolve the other repositories' ticks. Empty: `rules`.
    #[props(default)]
    all_rules: Vec<ProposedRuleView>,
    /// The repository in view, empty for a project of one repository.
    #[props(default)]
    view_repo: String,
    /// The ticked rule ids by repository, shared with the rules table.
    repo_selection: Signal<std::collections::HashMap<String, Vec<String>>>,
    findings: Vec<FindingView>,
    on_audit: EventHandler<Vec<SelectedAuditRule>>,
    /// Counted up by another part of the screen (the pre-flight's "Work out the pre-flight again") to
    /// ask for the same as a press on Inspect, with the rules as they are ticked then.
    #[props(default)]
    ask_again: Option<Signal<u32>>,
    /// Where the panel leaves the way to ask for the rules a press on Inspect would send now, so the
    /// screen can tell that a pre-flight was made with other ones.
    #[props(default)]
    would_inspect: Option<Signal<Option<RulesNow>>>,
    auditing: bool,
    /// Set when an audited repo's source was deleted from this machine: audit, apply and
    /// open-PR then need source that is not there, so they are disabled (the notice carries the
    /// way back).
    #[props(default)]
    scan_block: Option<camerata_ui_core::readiness::ScanBlock>,
    /// Files over the read limit that the project's exclusion list does not name (a warning that
    /// leaves Start on, each with an "Exclude by agreement" action), and patterns that hold Start.
    #[props(default)]
    over_limit: Option<camerata_ui_core::readiness::OverLimitBlock>,
    /// Whether the run's security floor is on (it is off for "AI review only").
    #[props(default = true)]
    floor_on: bool,
    /// Told `(repo, path)` when a listed file's "Exclude by agreement" is clicked.
    #[props(default)]
    on_exclude: Option<EventHandler<(String, String)>>,
    /// Told the pattern when a listed pattern's "Remove pattern" is clicked.
    #[props(default)]
    on_remove: Option<EventHandler<String>>,
    /// The rules table's own control in the panel's row (Export CSV), drawn last.
    children: Element,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let chosen = use_context::<Signal<std::collections::HashMap<String, String>>>();
    // Option choices (`chosen`) are keyed per repo: the hint reads the repo in view.
    let viewed_repo = use_context::<Signal<String>>();
    let placement = use_context::<Signal<std::collections::HashMap<String, Vec<String>>>>();
    // Full cross-repo rule lookup (by rule id) for building audit/arm requests that span
    // every repo's saved selection, not just the one in view.
    let all_by_id: std::collections::HashMap<String, ProposedRuleView> = if all_rules.is_empty() {
        rules.iter().map(|r| (r.id.clone(), r.clone())).collect()
    } else {
        all_rules
            .iter()
            .map(|r| (r.id.clone(), r.clone()))
            .collect()
    };
    // The ticks of the repository in view, at the moment of the call.
    let on_screen = use_hook(try_consume_context::<TicksOnScreen>);
    let ticks_in_view = move |view_repo: &str, rules: &[ProposedRuleView]| -> Vec<String> {
        match on_screen.and_then(|t| *t.0.peek()) {
            Some(ticks) => ticks.call(()),
            None => ticked_rule_ids(&repo_selection.peek(), view_repo, rules),
        }
    };
    let mut arming = use_signal(|| false);
    let mut opening_pr = use_signal(|| false);
    // The delivery notice under Apply and under Open governance PR (#814): set when the server
    // refuses delivery on a client engagement (the whole request or one repository of it),
    // cleared when the control is clicked again.
    let mut apply_notice = use_signal(|| Option::<String>::None);
    let mut gov_pr_notice = use_signal(|| Option::<String>::None);
    // Apply-overwrite confirm gate: when the pre-apply preflight finds hand-written governance
    // files that Apply would clobber, we stash the conflict list + the resolved apply payload
    // here and show a confirm modal. The architect must explicitly acknowledge before we
    // overwrite. `None` = no pending confirm (Apply either ran or hasn't been requested).
    #[allow(clippy::type_complexity)]
    let mut pending_apply_overwrite: Signal<
        Option<(
            Vec<ApplyPreflightRepo>,
            Vec<ArmRuleReq>,
            Vec<CustomRuleView>,
            Vec<FindingView>,
        )>,
    > = use_signal(|| None);
    // Repos that the Apply step wrote a governance branch into (local + pushed). The "Open
    // governance PR" button targets exactly these, and is disabled until something is applied.
    let mut applied_repos = use_signal(Vec::<String>::new);
    // On a client engagement Apply is refused, so nothing is ever applied and the button below
    // would be a dead end with no reason. It stays enabled there, and a click sends the request
    // for the repositories in view so the server's notice explains (#785).
    let project_res = use_resource(crate::cockpit::bff::fetch_active_project);
    let client_engagement = project_res
        .read()
        .clone()
        .flatten()
        .is_some_and(|p| p.client_engagement);
    let pr_fallback_repos: Vec<String> = if !view_repo.is_empty() {
        vec![view_repo.clone()]
    } else {
        let mut seen: Vec<String> = Vec::new();
        for r in all_by_id.values() {
            for repo in &r.repos {
                if repo != SINGLE_REPO_SELECTION_KEY && !seen.contains(repo) {
                    seen.push(repo.clone());
                }
            }
        }
        seen
    };
    // Fire the actual Apply with a resolved payload and surface the per-repo results. Shared by
    // the Apply button's "no conflicts → go straight through" path and the overwrite-confirm
    // modal's "Overwrite & apply" button, so both run identical result handling.
    let run_apply = use_callback(
        move |(arm_reqs, custom_reqs, findings): (
            Vec<ArmRuleReq>,
            Vec<CustomRuleView>,
            Vec<FindingView>,
        )| {
            arming.set(true);
            apply_notice.set(None);
            spawn(async move {
                match apply_rules(&app_folder(), &arm_reqs, &custom_reqs, &findings).await {
                    // Refused on a client engagement: the notice under Apply, nothing else (#814).
                    crate::delivery_notice::Delivery::Refused(notice) => {
                        apply_notice.set(Some(notice))
                    }
                    crate::delivery_notice::Delivery::Done((ok, message, results)) => {
                        if !ok && results.is_empty() {
                            crate::toast::push_toast(
                                toasts,
                                crate::toast::ToastKind::Error,
                                if message.is_empty() {
                                    "Apply failed.".to_string()
                                } else {
                                    message
                                },
                            );
                        } else {
                            let mut done = Vec::new();
                            for r in results {
                                if r.is_refused() {
                                    // One repository refused (#814): the notice under Apply.
                                    if apply_notice.peek().is_none() {
                                        apply_notice.set(Some(r.notice()));
                                    }
                                } else if r.ok {
                                    let branch = r.branch.unwrap_or_default();
                                    let path = r.path.unwrap_or_default();
                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{}: applied to branch '{branch}' (local + pushed, no PR) — {path}", r.repo));
                                    done.push(r.repo);
                                } else {
                                    crate::toast::push_toast(
                                        toasts,
                                        crate::toast::ToastKind::Error,
                                        format!("{}: {}", r.repo, r.message.unwrap_or_default()),
                                    );
                                }
                            }
                            if !done.is_empty() {
                                applied_repos.set(done);
                            }
                        }
                    }
                    crate::delivery_notice::Delivery::Failed => crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        "Apply failed — set a workspace folder + connect GitHub (Contents write).",
                    ),
                }
                arming.set(false);
            });
        },
    );
    let arm_findings = findings;

    // Dedicated clones for the audit closure; the originals are consumed by the arm closure.
    let all_by_id_audit = all_by_id.clone();
    let view_repo_audit = view_repo.clone();
    let rules_audit = rules.clone();

    let rules_now: RulesNow = use_callback(move |()| {
        // Build the audit request from EVERY repo's saved selection, so one scan
        // covers all repos, each against its own chosen rules.
        // Resolve a rule's adopted directive for a SPECIFIC repo (choices are per-repo).
        let resolve_directive = |repo: &str, r: &ProposedRuleView| -> String {
            if r.options.is_empty() {
                r.title.clone()
            } else {
                let oid = chosen
                    .read()
                    .get(&chosen_key(repo, &r.id))
                    .cloned()
                    .or_else(|| r.default_option.clone());
                oid.and_then(|o| {
                    r.options
                        .iter()
                        .find(|x| x.id == o)
                        .map(|x| x.directive.clone())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| r.title.clone())
            }
        };
        let live_ids = ticks_in_view(&view_repo_audit, &rules_audit);
        if view_repo_audit.is_empty() {
            // Single-repo / non-split: audit the ticked rules, each carrying
            // the rule's own repo binding (a rule bound to every repo = project-level).
            live_ids
                .iter()
                .filter_map(|id| all_by_id_audit.get(id))
                .map(|r| {
                    let repo = r.repos.first().cloned().unwrap_or_default();
                    SelectedAuditRule {
                        id: r.id.clone(),
                        directive: resolve_directive(&repo, r),
                        repos: r.repos.clone(),
                    }
                })
                .collect()
        } else {
            // Per-repo: each (repo, selected rule) becomes one entry scoped to that
            // repo, with THAT repo's chosen directive. The backend audits each repo
            // against only the rules bound to it.
            let mut map = repo_selection.peek().clone();
            map.insert(view_repo_audit.clone(), live_ids);
            let mut out = Vec::new();
            for (repo, ids) in &map {
                for id in ids {
                    if let Some(r) = all_by_id_audit.get(id) {
                        out.push(SelectedAuditRule {
                            id: r.id.clone(),
                            directive: resolve_directive(repo, r),
                            repos: vec![repo.clone()],
                        });
                    }
                }
            }
            out
        }
    });
    use_hook(move || {
        if let Some(mut would_inspect) = would_inspect {
            would_inspect.set(Some(rules_now));
        }
    });
    let inspect = use_callback(move |()| {
        let chosen_rules = rules_now.call(());
        if chosen_rules.is_empty() {
            crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Warning,
                "Select at least one rule (tick its checkbox) to inspect against.",
            );
            return;
        }
        on_audit.call(chosen_rules);
    });
    let mut answered = use_signal(|| ask_again.map_or(0, |a| *a.peek()));
    use_effect(move || {
        let asked = ask_again.map_or(0, |a| a());
        if asked != *answered.peek() {
            answered.set(asked);
            inspect.call(());
        }
    });

    // The hint on the Start and Add rules buttons, from the list the rules table shows above.
    let unresolved_selected = {
        let map = repo_selection.read();
        let ticked = ticked_rule_ids(&map, &view_repo, &rules);
        unresolved_rule_ids(
            &rules,
            &map,
            &view_repo,
            &ticked,
            &viewed_repo(),
            &chosen.read(),
        )
    };
    let unresolved_hint = if unresolved_selected.is_empty() {
        String::new()
    } else {
        format!(
            "No alternative chosen yet for: {}. The inspection will recommend one automatically.",
            unresolved_selected.join(", ")
        )
    };

    // Writing rules into a repository (Add rules, Open governance PR) can be switched off.
    let emit_rules = crate::features::on(crate::features::Feature::EmitRulesToRepos);

    rsx! {
        if let Some(block) = scan_block.clone() {
            crate::source_ui::ScanBlockNotice { block }
        }
        if let Some(block) = over_limit.clone() {
            crate::source_ui::OverLimitNotice { block, on_exclude, on_remove, floor_on }
        }
        div { class: "findings-toolbar",
            button {
                id: "{RUN_INSPECTION_ID}",
                class: "btn-run",
                "data-tour": camerata_ui_core::walkthrough::target::RUN_INSPECTION,
                disabled: auditing
                    || scan_block.is_some()
                    || over_limit.as_ref().is_some_and(|b| b.blocks()),
                title: unresolved_hint.clone(),
                onclick: move |_| inspect.call(()),
                if auditing {
                    span { class: "spinner" }
                    "Inspecting\u{2026}"
                } else {
                    "Inspect code against selected rules"
                }
            }
            if emit_rules {
            div { class: "delivery-control",
            button {
                class: "btn-run",
                "data-control": crate::delivery_notice::CTRL_APPLY_RULES,
                disabled: arming() || scan_block.is_some(),
                title: unresolved_hint.clone(),
                onclick: move |_| {
                    // Arm across EVERY repo's selection: a rule selected in one or more repos'
                    // tables arms to exactly those repos (an explicit placement override still
                    // wins).
                    let live_ids = ticks_in_view(&view_repo, &rules);
                    // The project's REAL repos (distinct, non-sentinel) known to this table — used
                    // to resolve the single-repo sentinel out of the emit payload below. In the
                    // single-repo case this is exactly the one repo.
                    let arm_real_repos: Vec<String> = {
                        let mut seen: Vec<String> = Vec::new();
                        for r in all_by_id.values() {
                            for repo in &r.repos {
                                if repo != SINGLE_REPO_SELECTION_KEY && !seen.contains(repo) {
                                    seen.push(repo.clone());
                                }
                            }
                        }
                        seen
                    };
                    // rule id -> the repos that selected it.
                    let mut rule_repos: std::collections::BTreeMap<String, Vec<String>> = Default::default();
                    if view_repo.is_empty() {
                        // Single-repo / non-split: each picked rule keeps its own repo binding.
                        for id in &live_ids {
                            if let Some(r) = all_by_id.get(id) {
                                rule_repos.insert(id.clone(), r.repos.clone());
                            }
                        }
                    } else {
                        let mut map = repo_selection.peek().clone();
                        map.insert(view_repo.clone(), live_ids);
                        for (repo, ids) in &map {
                            for id in ids {
                                rule_repos.entry(id.clone()).or_default().push(repo.clone());
                            }
                        }
                    }
                    if rule_repos.is_empty() {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, "Select at least one rule (tick its checkbox) before arming.");
                        return;
                    }
                    // Resolve each selected rule to its adopted directive; a rule
                    // with alternatives and no choice yet blocks arming.
                    let mut arm_reqs = Vec::new();
                    let mut custom_reqs: Vec<CustomRuleView> = Vec::new();
                    let mut unresolved = Vec::new();
                    for (id, selected_repos) in &rule_repos {
                        let Some(r) = all_by_id.get(id) else { continue; };
                        // Custom rules route through the project's ruleset.custom (rendered as
                        // CUSTOM-<name> blocks), NOT the arm-request path — a base RuleSelection
                        // with a CUSTOM- id has no corpus rule to resolve on reconcile.
                        if is_custom_rule_id(id) {
                            let is_global = r.domain == "Custom Global";
                            let body = r.options.first().map(|o| o.directive.clone()).unwrap_or_default();
                            let domain = if is_global {
                                "*".to_string()
                            } else {
                                selected_repos.first().cloned().unwrap_or_default()
                            };
                            if !custom_reqs.iter().any(|c| c.name == r.title) {
                                custom_reqs.push(CustomRuleView { name: r.title.clone(), body, domain });
                            }
                            continue;
                        }
                        // Architect's explicit placement override wins; otherwise arm to the
                        // repos that selected this rule. A rule routed to zero repos is skipped.
                        let target_repos = placement.read().get(&r.id).cloned().unwrap_or_else(|| selected_repos.clone());
                        // Resolve the single-repo sentinel out of the target repos BEFORE the POST:
                        // the sentinel is a valid internal selection-map key, but must never be
                        // sent to emit (it reaches the server clone path as `git clone
                        // "\0__single_repo__"`). Map it to the project's real repo(s) — the
                        // distinct non-sentinel repos this table knows about (single-repo → the one).
                        let target_repos = resolve_selection_repos(&target_repos, &arm_real_repos);
                        // One arm request PER REPO, each carrying THAT repo's chosen directive —
                        // option choices are per-repo, so a rule armed to two repos can adopt a
                        // different alternative in each.
                        for repo in &target_repos {
                            let (directive, option) = if r.options.is_empty() {
                                (r.title.clone(), None)
                            } else {
                                let oid = chosen.read().get(&chosen_key(repo, &r.id)).cloned().or_else(|| r.default_option.clone());
                                match oid.clone().and_then(|o| r.options.iter().find(|x| x.id == o).map(|x| x.directive.clone())) {
                                    Some(d) if !d.is_empty() => (d, oid),
                                    _ => { unresolved.push(format!("{} ({repo})", r.id)); continue; }
                                }
                            };
                            arm_reqs.push(ArmRuleReq {
                                id: r.id.clone(),
                                title: r.title.clone(),
                                directive,
                                option,
                                enforcement: r.enforcement.clone(),
                                scope: r.scope.clone(),
                                repos: vec![repo.clone()],
                            });
                        }
                    }
                    if !unresolved.is_empty() {
                        unresolved.sort();
                        unresolved.dedup();
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Warning, format!("Choose an alternative first for: {}", unresolved.join(", ")));
                        return;
                    }
                    // Preflight FIRST: detect any hand-written governance files Apply would
                    // overwrite, and require explicit acknowledgement before clobbering them. If
                    // nothing would be overwritten (or the preflight can't run), apply directly —
                    // no nagging on the safe path.
                    let findings = arm_findings.clone();
                    arming.set(true);
                    spawn(async move {
                        let conflicts = preflight_apply(&arm_reqs, &custom_reqs, &findings).await;
                        arming.set(false);
                        match conflicts {
                            Some(repos) if !repos.is_empty() => {
                                // Stash the conflicts + the resolved payload; the modal confirms.
                                pending_apply_overwrite.set(Some((repos, arm_reqs, custom_reqs, findings)));
                            }
                            // No conflicts, or preflight unavailable: proceed straight to Apply.
                            _ => run_apply.call((arm_reqs, custom_reqs, findings)),
                        }
                    });
                },
                if arming() { "Applying…" } else { "Add rules to repo(s) (branch + push)" }
            }
            if let Some(notice) = apply_notice() {
                crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_APPLY_RULES.to_string() }
            }
            }
            }
            if emit_rules {
            div { class: "delivery-control",
            button {
                class: "btn-run",
                "data-control": crate::delivery_notice::CTRL_OPEN_GOV_PR,
                disabled: opening_pr() || (applied_repos().is_empty() && !client_engagement) || scan_block.is_some(),
                title: if applied_repos().is_empty() && !client_engagement { "Apply the rules first; then open the PR from the pushed branch." } else { "" },
                onclick: move |_| {
                    let mut repos = applied_repos();
                    if repos.is_empty() && client_engagement { repos = pr_fallback_repos.clone(); }
                    if repos.is_empty() { return; }
                    opening_pr.set(true);
                    gov_pr_notice.set(None);
                    spawn(async move {
                        match open_governance_pr(&app_folder(), &repos).await {
                            // The owner's notice, word for word, under the button: the server
                            // refuses delivery on a client engagement and the button stays
                            // enabled to say so (#785, #814).
                            crate::delivery_notice::Delivery::Refused(notice) => gov_pr_notice.set(Some(notice)),
                            crate::delivery_notice::Delivery::Done(results) => {
                                for r in results {
                                    if r.is_refused() {
                                        // One repository refused (#814): the notice under the button.
                                        if gov_pr_notice.peek().is_none() {
                                            gov_pr_notice.set(Some(r.notice()));
                                        }
                                    } else if r.ok {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("{}: governance PR → {}", r.repo, r.url.unwrap_or_default()));
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("{}: {}", r.repo, r.message.unwrap_or_default()));
                                    }
                                }
                            }
                            crate::delivery_notice::Delivery::Failed => crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Open PR failed: needs PR write on the connected token."),
                        }
                        opening_pr.set(false);
                    });
                },
                if opening_pr() { "Opening PR…" } else { "Open governance PR" }
            }
            if let Some(notice) = gov_pr_notice() {
                crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_OPEN_GOV_PR.to_string() }
            }
            }
            }
            // The rules table's own Export CSV goes last, consistently with the FindingsTable
            // toolbar.
            {children}
        }
        if emit_rules {
        p { class: "arm-note",
            "Add rules to repo(s) writes the governance files (AGENTS.md / CONVENTIONS.md / CI gate / baseline) onto a "
            code { "camerata/onboard-governance" }
            " branch in each repo's local clone AND pushes it to origin — no PR is opened. Edit the working copy as much as you want, then Open governance PR when ready."
        }
        }

        // Overwrite-confirm modal — shown when the pre-apply preflight finds hand-written
        // governance files that Apply would clobber. Lists EXACTLY which files in which repos
        // will be overwritten; the architect must explicitly confirm before we proceed.
        if let Some((conflicts, _, _, _)) = pending_apply_overwrite() {
            div { class: "rule-modal-overlay", onclick: move |_| pending_apply_overwrite.set(None),
                div { class: "rule-modal", onclick: move |e| e.stop_propagation(),
                    div { class: "rule-modal-head",
                        span { class: "rule-modal-id", "Overwrite existing files?" }
                        button {
                            class: "rule-modal-close",
                            onclick: move |_| pending_apply_overwrite.set(None),
                            "\u{2715}"
                        }
                    }
                    p { class: "rule-modal-detail",
                        "Some of these repos already have governance files that Apply will "
                        strong { "overwrite" }
                        " on the "
                        code { "camerata/onboard-governance" }
                        " branch. Review what will be replaced, then confirm to proceed."
                    }
                    div { class: "apply-overwrite-list",
                        for repo in conflicts.iter() {
                            div { class: "apply-overwrite-repo", key: "{repo.repo}",
                                span { class: "apply-overwrite-repo-name", "{repo.repo}" }
                                ul { class: "apply-overwrite-files",
                                    for f in repo.existing_files.iter() {
                                        li { key: "{f}", code { "{f}" } }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "onboard-leave-actions",
                        button {
                            class: "btn-edit-sm",
                            onclick: move |_| pending_apply_overwrite.set(None),
                            "Cancel"
                        }
                        button {
                            class: "btn-edit-sm pg-btn-danger",
                            onclick: move |_| {
                                // Take the stashed payload and run the actual Apply.
                                if let Some((_, arm_reqs, custom_reqs, findings)) = pending_apply_overwrite.take() {
                                    run_apply.call((arm_reqs, custom_reqs, findings));
                                }
                            },
                            "Overwrite & apply"
                        }
                    }
                }
            }
        }
    }
}
