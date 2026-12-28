//! The rule options: the one source behind the Option popover on a Queue group header and the
//! **Rule options (n)** view of the same table (#800).
//!
//! The standalone "Rule alternatives" panel is gone. Its capability lives in two places that read
//! ONE source, so they cannot disagree:
//!
//! * the **Option** popover on the header of a multi-option rule's group ([`OptionPopover`]),
//! * the **Rule options (n)** view beside the Queue's other view buttons ([`RuleOptionsView`]):
//!   one row per multi-option rule the inspection evaluated, including rules with no violations.
//!
//! The source is [`RuleOptionsHost`]. It owns the staged overrides, the accepted set, the Why?
//! modal and the re-run flow, derives every rule's line once ([`rule_option_entries`], pure and
//! unit-tested) and hands both surfaces the same [`RuleOptionsCtx`] through context.

use super::*;
use crate::cockpit::tree::{run_to_the_end_of, LeftBehind};

/// One multi-option rule as both surfaces show it: its control line and the convention record a
/// pick rules on, when the rule has one.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct RuleOptionEntry {
    /// The flattened control line (`alternative_controls_row`, with the record's badge applied).
    pub row: AlternativeControlsRow,
    /// The convention record of the rule: a pick on a rule with one is a ruling, not a staged
    /// override for a re-run.
    pub record: Option<camerata_api_types::audit::RuleConvention>,
}

/// The rules the inspection evaluated that have a choice: what the Rule options button counts and
/// its view lists.
pub(super) fn multi_option_rules<'a>(
    proposed_rules: &'a [ProposedRuleView],
    recommendations: &'a std::collections::HashMap<String, RuleRecommendationView>,
) -> impl Iterator<Item = &'a ProposedRuleView> {
    proposed_rules
        .iter()
        .filter(|r| recommendations.contains_key(&r.id) && r.options.len() >= 2)
}

/// Every multi-option rule the inspection evaluated, in rule id order, joined into the lines both
/// surfaces draw. PURE: the same inputs always give the same lines, and a rule with no findings
/// is a normal entry (the review is of the option, not of the violations).
pub(in crate::cockpit) fn rule_option_entries(
    proposed_rules: &[ProposedRuleView],
    findings: &[FindingView],
    repos: &[String],
    recommendations: &std::collections::HashMap<String, RuleRecommendationView>,
    conventions: &[camerata_api_types::audit::RuleConvention],
    pending: &std::collections::HashMap<String, String>,
    accepted: &std::collections::HashSet<String>,
) -> Vec<RuleOptionEntry> {
    let mut rules: Vec<&ProposedRuleView> =
        multi_option_rules(proposed_rules, recommendations).collect();
    rules.sort_by(|a, b| a.id.cmp(&b.id));

    // rule_id -> finding count (0 for a clean rule) + the option id its findings were actually
    // evaluated under (every finding for one rule shares the same evaluated_option_id).
    let mut finding_counts: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::new();
    let mut evaluated_by_rule: std::collections::HashMap<&str, &str> =
        std::collections::HashMap::new();
    for f in findings {
        *finding_counts.entry(f.rule_id.as_str()).or_insert(0) += 1;
        if let Some(oid) = &f.evaluated_option_id {
            evaluated_by_rule.entry(f.rule_id.as_str()).or_insert(oid);
        }
    }

    rules
        .into_iter()
        .map(|r| {
            let rec = recommendations.get(&r.id).cloned().unwrap_or_default();
            let mut row = alternative_controls_row(
                r,
                &rec,
                finding_counts.get(r.id.as_str()).copied().unwrap_or(0),
                evaluated_by_rule.get(r.id.as_str()).copied(),
                pending.get(&r.id).map(String::as_str),
                accepted.contains(&r.id),
            );
            // A rule with a convention record is ruled on, not staged for a rescan.
            let record = record_for_rule(conventions, repos, &r.id, &rec.repo).cloned();
            if let Some(c) = &record {
                (row.badge_class, row.badge_text) = convention_badge(c);
                row.staged = false;
                // With several repos the row says which repo it rules on.
                if repos.len() > 1 {
                    row.title = format!("{} ({})", row.title, c.repo);
                }
            }
            RuleOptionEntry { row, record }
        })
        .collect()
}

/// The label of a group header's Option button: `Option: <name>`, with "(AI recommended)" when
/// the model's pick is the one in force.
pub(in crate::cockpit) fn option_button_label(row: &AlternativeControlsRow) -> String {
    if row.badge_text == "AI recommended" {
        format!("Option: {} (AI recommended)", row.evaluated_label)
    } else {
        format!("Option: {}", row.evaluated_label)
    }
}

/// What the two surfaces read and call. Provided by [`RuleOptionsHost`].
#[derive(Clone, Copy)]
pub(in crate::cockpit) struct RuleOptionsCtx {
    /// Every multi-option rule's line: the ONE source of the popover and the view.
    pub entries: Memo<Vec<RuleOptionEntry>>,
    /// `(rule id, picked option id)`: stage an override, clear one, or save a ruling.
    pub on_pick: Callback<(String, String)>,
    /// Open the Why? modal for a rule.
    pub on_why: Callback<String>,
    /// Persist the current picks of every rule in scope.
    pub on_accept: Callback<()>,
    pub accepting: Signal<bool>,
    /// Accepting waits for the draft, and that takes long.
    pub accept_waits: Signal<bool>,
    /// Which option to keep, for the rules whose option differs between repositories.
    pub question: Signal<Option<CompleteRefusal>>,
    /// The answer: rule id and option id.
    pub on_choose: Callback<(String, String)>,
    /// Overrides staged and not re-run yet.
    pub pending_count: Memo<usize>,
}

impl RuleOptionsCtx {
    /// The line of `rule_id`, when it is a multi-option rule the inspection evaluated.
    pub(in crate::cockpit) fn entry(&self, rule_id: &str) -> Option<AlternativeControlsRow> {
        self.entries
            .read()
            .iter()
            .find(|e| e.row.rule_id == rule_id)
            .map(|e| e.row.clone())
    }
}

/// The source of the rule options: state, derivation and the re-run flow, wrapped around the
/// screen that shows them. Render it keyed on the audit's own start stamp, so a fresh inspection
/// gets clean staged-override state.
#[component]
pub(in crate::cockpit) fn RuleOptionsHost(
    project_id: String,
    proposed_rules: Vec<ProposedRuleView>,
    findings: Vec<FindingView>,
    repos: Vec<String>,
    recommendations: std::collections::HashMap<String, RuleRecommendationView>,
    audit: Signal<Option<ScanReportView>>,
    /// The scan's convention records. A rule with one is ruled on through the standards routes:
    /// the Change select saves a ruling and no override is staged for a rescan.
    #[props(default)]
    conventions: Vec<camerata_api_types::audit::RuleConvention>,
    children: Element,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let shell_refresh = try_use_context::<crate::cockpit::tree::ShellRefresh>();
    // The architect's per-repo alternative choices (ScanResults provides this via context),
    // updated after a successful rescan so Arm's directive resolution matches the forced choice.
    let mut chosen = use_context::<Signal<std::collections::HashMap<String, String>>>();

    // rule_id -> staged override option id. A failed rescan leaves the override in place (so the
    // architect can retry or adjust) rather than silently discarding it. And the rule ids accepted
    // THIS session: a local echo of the server-persisted chosen option so the "Accepted" badge
    // updates without a re-fetch.
    // Held above the page with the rest of the review, so another screen drops none of them.
    let own = (
        use_signal(std::collections::HashMap::<String, String>::new),
        use_signal(std::collections::HashSet::<String>::new),
    );
    let (mut pending, mut accepted_ids) = use_hook(|| {
        let of = audit
            .peek()
            .as_ref()
            .map(|a| a.provenance.started_at.clone());
        try_consume_context::<ReviewNow>().map_or(own, |now| now.options(&of.unwrap_or_default()))
    });
    // Which rule's Why modal is open (None = closed).
    let mut why_open = use_signal(|| Option::<String>::None);
    let mut rescanning = use_signal(|| false);
    let mut accepting = use_signal(|| false);
    let accept_waits = use_signal(|| false);
    let saves = try_use_context::<DraftSaves>();
    let mut question = use_signal(|| Option::<CompleteRefusal>::None);
    let mut answers = use_signal(std::collections::HashMap::<String, String>::new);
    let repos_now = use_memo(use_reactive(&repos, move |r| r));

    let entries = use_memo(use_reactive(
        (
            &proposed_rules,
            &findings,
            &repos,
            &recommendations,
            &conventions,
        ),
        move |(proposed_rules, findings, repos, recommendations, conventions)| {
            rule_option_entries(
                &proposed_rules,
                &findings,
                &repos,
                &recommendations,
                &conventions,
                &pending.read(),
                &accepted_ids.read(),
            )
        },
    ));
    // Only count overrides for rules STILL in scope: a stale entry from a previous audit must
    // never inflate the sticky bar or be sent to the rescan endpoint.
    let pending_count = use_memo(move || {
        let p = pending.read();
        entries
            .read()
            .iter()
            .filter(|e| p.contains_key(&e.row.rule_id))
            .count()
    });

    let pid_for_pick = project_id.clone();
    let folder = use_app_folder();
    let on_pick = use_callback(move |(rule_id, picked): (String, String)| {
        let Some(entry) = entries
            .peek()
            .iter()
            .find(|e| e.row.rule_id == rule_id)
            .cloned()
        else {
            return;
        };
        if let Some(c) = entry.record {
            let (folder, pid) = (folder.clone(), pid_for_pick.clone());
            let action = super::queue_table::RulingAction::Accept(picked);
            let (project, rule) = (pid.clone(), c.rule_id.clone());
            let left = LeftBehind::here();
            run_to_the_end_of(
                &project,
                async move {
                    let seen = c.standard.ruling_id.clone();
                    super::wire::post_ruling(&folder, &pid, &c.repo, &c.rule_id, &action, seen)
                        .await
                },
                move |stored| {
                    let changed = camerata_api_types::decisions::RULING_CHANGED_MESSAGE;
                    if stored.as_ref().err().is_none_or(|why| why == changed) {
                        if let Some(mut r) = shell_refresh {
                            r.0 += 1;
                        }
                    }
                    if let Err(msg) = stored {
                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, msg)
                    }
                },
                move |stored| left.hear(&rule, stored),
            );
            return;
        }
        stage_or_clear_override(
            &mut pending.write(),
            &rule_id,
            &entry.row.evaluated_option_id,
            &picked,
        );
    });
    let on_why = use_callback(move |rule_id: String| why_open.set(Some(rule_id)));

    let pid_for_accept = project_id.clone();
    let on_accept = use_callback(move |()| {
        let pid = pid_for_accept.clone();
        let listed: Vec<String> = entries
            .peek()
            .iter()
            .map(|e| e.row.rule_id.clone())
            .collect();
        let repos = repos_now.peek().clone();
        let choices = answers.peek().clone();
        accepting.set(true);
        question.set(None);
        let saves = saves.clone();
        let left = LeftBehind::here();
        let answered = move |resp: Option<AcceptAlternativesResp>| {
            match resp {
                Some(resp) if resp.ok => {
                    answers.write().clear();
                    // The option the server accepted for each rule on this screen.
                    let options: Vec<(String, String)> = listed
                        .into_iter()
                        .filter_map(|rule| {
                            let (_, option) = resp
                                .options
                                .iter()
                                .find(|(id, _)| id.eq_ignore_ascii_case(&rule))?;
                            Some((rule, option.clone()))
                        })
                        .collect();
                    let waiting = resp
                        .skipped
                        .iter()
                        .filter(|rule| resp.options.contains_key(*rule))
                        .count();
                    // The draft takes every accepted option, so completing onboarding saves it
                    // too. Only a rule the server has saved is marked accepted.
                    for (rule, option) in &options {
                        pick_everywhere(&mut chosen.write(), &repos, rule, option);
                    }
                    accepted_ids.write().extend(
                        options.into_iter().map(|(rule, _)| rule).filter(|rule| {
                            !resp.skipped.iter().any(|s| s.eq_ignore_ascii_case(rule))
                        }),
                    );
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Info,
                        accepted_line(resp.accepted, waiting),
                    );
                }
                Some(resp) if !resp.conflicts.is_empty() => {
                    question.set(Some(CompleteRefusal {
                        message: resp.message.unwrap_or_default(),
                        conflicts: resp.conflicts,
                    }));
                }
                Some(resp) => {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        resp.message.unwrap_or_else(|| "Accept failed.".to_string()),
                    );
                }
                None => {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        "Accept failed. Could not reach the server.",
                    );
                }
            }
            accepting.set(false);
        };
        spawn(async move {
            if let Some(saves) = saves {
                draft_is_saved(&saves, accept_waits).await;
            }
            let folder = app_folder();
            let project = pid.clone();
            run_to_the_end_of(
                &project,
                async move { accept_alternatives(&folder, &pid, None, &choices).await },
                answered,
                move |resp| {
                    let stored = match resp {
                        Some(resp) if resp.ok => Ok(()),
                        Some(resp) => Err(resp.message.unwrap_or_else(|| "Accept failed.".into())),
                        None => Err("Accept failed. Could not reach the server.".to_string()),
                    };
                    left.hear("Rule options", stored);
                },
            );
        });
    });

    let on_choose = use_callback(move |(rule, option): (String, String)| {
        let left = question.peek().clone();
        question.set(left.and_then(|q| q.without(&rule)));
        answers.write().insert(rule, option);
    });

    use_context_provider(|| RuleOptionsCtx {
        entries,
        on_pick,
        on_why,
        on_accept,
        accepting,
        accept_waits,
        question,
        on_choose,
        pending_count,
    });

    let pid_for_rescan = project_id.clone();
    let on_rescan = move |()| {
        // Filtered to rules still in scope.
        let in_scope: Vec<String> = entries
            .peek()
            .iter()
            .map(|e| e.row.rule_id.clone())
            .collect();
        let overrides: Vec<AlternativeOverride> = pending
            .read()
            .iter()
            .filter(|(rule_id, _)| in_scope.contains(rule_id))
            .map(|(rule_id, chosen_option_id)| AlternativeOverride {
                rule_id: rule_id.clone(),
                chosen_option_id: chosen_option_id.clone(),
            })
            .collect();
        if overrides.is_empty() {
            return;
        }
        let pid = pid_for_rescan.clone();
        let repos = repos_now.peek().clone();
        let rescanned_ids: std::collections::HashSet<String> =
            overrides.iter().map(|o| o.rule_id.clone()).collect();
        rescanning.set(true);
        spawn(async move {
            match rescan_alternatives(&app_folder(), &pid, &overrides).await {
                Some(resp) if resp.ok => {
                    let current_report = audit.peek().clone();
                    if let Some(current) = current_report {
                        let (merged_findings, merged_recs) = merge_rescanned_alternatives(
                            &current.findings,
                            &current.recommendations,
                            &rescanned_ids,
                            resp.findings,
                            resp.recommendations,
                        );
                        let mut updated = current;
                        updated.findings = merged_findings;
                        updated.recommendations = merged_recs;
                        audit.set(Some(updated));
                    }
                    for o in &overrides {
                        for repo in &repos {
                            chosen
                                .write()
                                .insert(chosen_key(repo, &o.rule_id), o.chosen_option_id.clone());
                        }
                    }
                    pending.write().clear();
                    let msg = resp
                        .message
                        .unwrap_or_else(|| format!("Rescanned {} rule(s).", overrides.len()));
                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, msg);
                }
                Some(resp) => {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        resp.message.unwrap_or_else(|| "Rescan failed.".to_string()),
                    );
                }
                None => {
                    crate::toast::push_toast(
                        toasts,
                        crate::toast::ToastKind::Error,
                        "Rescan failed. Could not reach the server.",
                    );
                }
            }
            rescanning.set(false);
        });
    };

    rsx! {
        // The sticky batched re-run bar: once at least one override is staged, from either
        // surface. Drives the centralized LoadingGuard (inside `rescan_alternatives`) for the
        // whole round trip; `rescanning` only swaps the button's own label.
        if pending_count() > 0 {
            RescanStickyBar {
                pending_count: pending_count(),
                rescanning: rescanning(),
                on_rescan,
            }
        }
        {children}
        // Why modal: shared by both surfaces, keyed by whichever rule's "Why?" was clicked.
        if let Some(rid) = why_open() {
            {
                let row = entries.read().iter().find(|e| e.row.rule_id == rid).map(|e| e.row.clone());
                match row {
                    Some(row) => rsx! {
                        RuleWhyModal {
                            rule_id: rid,
                            title: row.title,
                            reasoning: row.reasoning,
                            hallucinated: row.hallucinated,
                            on_close: move |_| why_open.set(None),
                        }
                    },
                    None => rsx! {},
                }
            }
        }
    }
}

/// The `data-control` marks of the view button and of its **Accept alternatives**.
pub(in crate::cockpit) const CTRL_RULE_OPTIONS_TAB: &str = "rule-options-tab";
pub(in crate::cockpit) const CTRL_RULE_OPTIONS_ACCEPT: &str = "rule-options-accept";

/// The **Rule options (n)** view button, drawn beside the Queue's other view buttons. Draws
/// nothing when the inspection evaluated no multi-option rule.
#[component]
pub(in crate::cockpit) fn RuleOptionsTab(active: bool, on_click: Callback<()>) -> Element {
    let Some(ctx) = try_use_context::<RuleOptionsCtx>() else {
        return rsx! {};
    };
    let n = ctx.entries.read().len();
    if n == 0 {
        return rsx! {};
    }
    rsx! {
        button {
            class: if active { "triage-tab active rule-options-tab" } else { "triage-tab rule-options-tab" },
            "data-control": CTRL_RULE_OPTIONS_TAB,
            title: "Every rule with more than one adopted alternative, including rules with no violations: which option each was evaluated against, why, and a way to change it.",
            onclick: move |_| on_click.call(()),
            "Rule options "
            span { class: "triage-tab-count", "({n})" }
        }
    }
}

/// The Option button of a group header and the small popover it opens: the rule's control line
/// (Why?, the Change select and the staged override). Its own component, because the open state
/// is a hook and a group-header renderer cannot hold hooks. Esc or a click outside closes it.
///
/// Draws nothing for a rule that has no alternatives.
#[component]
pub(in crate::cockpit) fn OptionPopover(rule_id: String, group_slug: String) -> Element {
    let Some(ctx) = try_use_context::<RuleOptionsCtx>() else {
        return rsx! {};
    };
    let mut open = use_signal(|| false);
    let Some(row) = ctx.entry(&rule_id) else {
        return rsx! {};
    };
    let button_id = option_button_id(&group_slug);
    let change_id = header_control_id("change", &rule_slug(&rule_id));
    let label = option_button_label(&row);
    let why_rule = rule_id.clone();
    let pick_rule = rule_id.clone();
    let button_for_focus = button_id.clone();
    // The popover is `position: fixed` (the table's scroll box would clip an absolute one), so it
    // is placed from the button's rect and the window height, read once in the click handler:
    // its right edge on the button's, below it (never taller than the room under it), or above it
    // when there is under `POPOVER_MIN_ROOM_BELOW` of room below and more above (`popover_place`).
    // No effect is involved, so nothing re-runs after the popover opens.
    let mut button_el = use_signal(|| None::<std::rc::Rc<MountedData>>);
    let mut place = use_signal(|| (PopoverPlace::below(0.0, 600.0), 0.0_f64));
    let change_for_click = change_id.clone();
    rsx! {
        span {
            class: "queue-opt",
            // Esc anywhere in the Option control (the button or the popover) closes an open
            // popover and returns to the button. Closed, it bubbles to the header (leave).
            onkeydown: move |e: KeyboardEvent| {
                if e.key() == Key::Escape && open() {
                    e.stop_propagation();
                    open.set(false);
                    super::viewer::focus_element(&button_for_focus);
                }
            },
            button {
                id: "{button_id}",
                class: "btn-edit-sm queue-opt-button",
                "data-control": "queue-hdr-option",
                "data-rule": "{rule_id}",
                "aria-haspopup": "dialog",
                "aria-expanded": "{open()}",
                title: "The option this rule is evaluated against. Open it to see why, or to change it.",
                onmounted: move |e| button_el.set(Some(e.data())),
                onclick: move |_| {
                    let change = change_for_click.clone();
                    async move {
                    if open() {
                        open.set(false);
                        return;
                    }
                    if let Some(el) = button_el() {
                        if let Ok(r) = el.get_client_rect().await {
                            let vh = dioxus::document::eval("dioxus.send(window.innerHeight);")
                                .recv::<f64>()
                                .await
                                .unwrap_or(f64::MAX / 4.0);
                            place.set((popover_place(r.min_y(), r.max_y(), vh), r.max_x()));
                        }
                    }
                    open.set(true);
                    // The popover is not in the page yet: this logs the move (and tries it), and
                    // the script keeps trying for a moment until the Change select exists.
                    super::viewer::focus_element(&change);
                    dioxus::document::eval(&format!(
                        "var n=0,t=setInterval(function(){{var e=document.getElementById('{change}');\
                         if(e){{e.focus();clearInterval(t);}}else if(++n>40)clearInterval(t);}},25);"
                    ));
                }
                },
                "{label}"
            }
            if open() {
                // A click outside lands on the backdrop and closes the popover.
                div {
                    id: "{header_control_id(\"backdrop\", &group_slug)}",
                    class: "queue-opt-backdrop",
                    "data-control": "queue-hdr-option-backdrop",
                    onclick: move |_| open.set(false),
                }
                div {
                    id: "{header_control_id(\"pop\", &group_slug)}",
                    class: "queue-opt-pop",
                    style: "{place().0.css()} left: max(0px, calc({place().1}px - 360px));",
                    role: "dialog",
                    "aria-label": "Options for {rule_id}",
                    crate::cockpit::esc::EscLayer { on_close: move |()| open.set(false) }
                    RuleAlternativeControls {
                        row: row.clone(),
                        on_why: Callback::new(move |()| ctx.on_why.call(why_rule.clone())),
                        on_pick: Callback::new(move |picked: String| {
                            ctx.on_pick.call((pick_rule.clone(), picked));
                        }),
                    }
                }
            }
        }
    }
}

/// Below this much room under its button the popover opens upward, if there is more room above.
const POPOVER_MIN_ROOM_BELOW: f64 = 240.0;

/// Where the Option popover sits: under its button (`top`) or above it (`bottom`, measured from
/// the viewport's bottom edge), and the tallest it may be (it scrolls inside beyond that).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::cockpit) struct PopoverPlace {
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub max_height: f64,
}

impl PopoverPlace {
    fn below(button_bottom: f64, viewport_h: f64) -> Self {
        Self {
            top: Some(button_bottom + 4.0),
            bottom: None,
            max_height: (viewport_h - button_bottom - 12.0).max(0.0),
        }
    }

    /// The inline style for the placement.
    fn css(&self) -> String {
        let edge = match (self.top, self.bottom) {
            (Some(t), _) => format!("top: {t}px;"),
            (None, Some(b)) => format!("bottom: {b}px;"),
            (None, None) => "top: 0px;".to_string(),
        };
        format!("{edge} max-height: {}px;", self.max_height)
    }
}

/// Place the popover for a button spanning `button_top`..`button_bottom` in a viewport
/// `viewport_h` tall: below it, unless there is little room below and more above.
pub(in crate::cockpit) fn popover_place(
    button_top: f64,
    button_bottom: f64,
    viewport_h: f64,
) -> PopoverPlace {
    let below = viewport_h - button_bottom - 12.0;
    let above = button_top - 12.0;
    if below < POPOVER_MIN_ROOM_BELOW && above > below {
        PopoverPlace {
            top: None,
            bottom: Some(viewport_h - button_top + 4.0),
            max_height: above.max(0.0),
        }
    } else {
        PopoverPlace::below(button_bottom, viewport_h)
    }
}

/// The DOM id of a group header's Option button, safe for `getElementById`. `slug` is the
/// header's own [`group_slug`]: one per group, so a rule that has a header under two files
/// (By file) never repeats an id.
pub(in crate::cockpit) fn option_button_id(slug: &str) -> String {
    format!("queue-hdr-option-{slug}")
}

/// The DOM id of one of a group header's controls (`kind`: `hdr`, `confirm`, `fp`, `pop`,
/// `backdrop`, or, for the Change select, `change` with a rule slug), safe for
/// `getElementById`. Tests find the controls by these ids.
pub(in crate::cockpit) fn header_control_id(kind: &str, slug: &str) -> String {
    format!("queue-{kind}-{slug}")
}

/// The DOM id of the first control of a group header (its rule id button), the target of the
/// **G** shortcut.
pub(in crate::cockpit) fn header_first_control_id(slug: &str) -> String {
    format!("queue-hdr-rule-{slug}")
}

/// The id slug of one group header: its chorale group key (which names the file too when the
/// rule is the inner group), so two headers of one rule never share an id.
pub(in crate::cockpit) fn group_slug(key: &chorale_core::GroupKey) -> String {
    dom_slug(&key.to_string())
}

/// The id slug of a rule (the Change select of a rule, the Rule options view's controls).
pub(in crate::cockpit) fn rule_slug(rule_id: &str) -> String {
    dom_slug(rule_id)
}

/// `text` with everything but ASCII letters, digits and dashes turned into a dash.
fn dom_slug(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// One row of the Rule options view.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct RuleOptionRow {
    pub rule_id: String,
    pub title: String,
    pub evaluated: String,
    pub violations: usize,
    /// The `file:line` the pick was grounded in, empty when there is none.
    pub evidence: String,
}

fn rule_option_rows(entries: &[RuleOptionEntry]) -> Vec<(RowId, RuleOptionRow)> {
    entries
        .iter()
        .map(|e| {
            (
                RowId::new(),
                RuleOptionRow {
                    rule_id: e.row.rule_id.clone(),
                    title: e.row.title.clone(),
                    evaluated: e.row.evaluated_label.clone(),
                    violations: e.row.finding_count,
                    evidence: e.row.evidence.clone().unwrap_or_default(),
                },
            )
        })
        .collect()
}

const RULE_COL: ColumnId = ColumnId("rule");
const TITLE_COL: ColumnId = ColumnId("title");
const EVALUATED_COL: ColumnId = ColumnId("evaluated");
const EVIDENCE_COL: ColumnId = ColumnId("evidence");
const BASIS_COL: ColumnId = ColumnId("basis");
const VIOLATIONS_COL: ColumnId = ColumnId("violations");
const WHY_COL: ColumnId = ColumnId("why");
const CHANGE_COL: ColumnId = ColumnId("change");

fn rule_option_columns() -> Vec<ColumnDef<RuleOptionRow>> {
    vec![
        ColumnDef::new(RULE_COL, "Rule", |r: &RuleOptionRow| {
            CellValue::Text(r.rule_id.clone())
        })
        .sortable()
        .filter(FilterKind::Text)
        .initial_width(220.0),
        ColumnDef::new(TITLE_COL, "Title", |r: &RuleOptionRow| {
            CellValue::Text(r.title.clone())
        })
        .sortable()
        .initial_width(260.0),
        ColumnDef::new(EVALUATED_COL, "Evaluated against", |r: &RuleOptionRow| {
            CellValue::Text(r.evaluated.clone())
        })
        .sortable()
        .initial_width(240.0),
        ColumnDef::new(EVIDENCE_COL, "Evidence", |r: &RuleOptionRow| {
            CellValue::Text(r.evidence.clone())
        })
        .filter(FilterKind::Text)
        .initial_width(220.0),
        ColumnDef::new(BASIS_COL, "Basis", |_r: &RuleOptionRow| {
            CellValue::Text(String::new())
        })
        .initial_width(190.0),
        ColumnDef::new(VIOLATIONS_COL, "Violations", |r: &RuleOptionRow| {
            CellValue::Text(format!("{:06}", r.violations))
        })
        .sortable()
        .initial_width(110.0),
        ColumnDef::new(WHY_COL, "Why?", |_r: &RuleOptionRow| {
            CellValue::Text(String::new())
        })
        .initial_width(90.0),
        ColumnDef::new(CHANGE_COL, "Change", |_r: &RuleOptionRow| {
            CellValue::Text(String::new())
        })
        .initial_width(280.0),
    ]
}

/// The "Evaluated against" cell: the option's name, and the staged note while an override waits.
#[component]
fn RuleOptionEvaluatedCell(rule_id: String) -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let Some(row) = ctx.entry(&rule_id) else {
        return rsx! {};
    };
    rsx! {
        strong { "{row.evaluated_label}" }
        if !row.applicable {
            span { class: "rec-not-applicable", " Not applicable to this repo" }
        }
    }
}

/// The "Evidence" cell: the `file:line` the pick was grounded in, on one line (the table's rows
/// have a fixed height), the full text in the tooltip.
#[component]
fn RuleOptionEvidenceCell(rule_id: String) -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let Some(row) = ctx.entry(&rule_id) else {
        return rsx! {};
    };
    let Some(ev) = row.evidence.clone() else {
        return rsx! {};
    };
    rsx! {
        span {
            class: "rule-options-evidence",
            title: "{ev}",
            style: "display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;",
            "{ev}"
        }
    }
}

/// The "Basis" cell: AI recommended, your choice, accepted, or a pending override.
#[component]
fn RuleOptionBasisCell(rule_id: String) -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let Some(row) = ctx.entry(&rule_id) else {
        return rsx! {};
    };
    rsx! {
        span { class: "{row.badge_class}", "{row.badge_text}" }
        if row.accepted {
            span { class: "rec-badge rec-badge-accepted", "Accepted" }
        }
    }
}

/// The "Violations" cell: how many findings the rule has, zero included.
#[component]
fn RuleOptionViolationsCell(rule_id: String) -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let Some(row) = ctx.entry(&rule_id) else {
        return rsx! {};
    };
    rsx! {
        span { class: "rule-options-violations",
            if row.finding_count == 0 { "0" } else { "{row.finding_count}" }
        }
    }
}

/// The "Why?" cell: opens the shared Why modal.
#[component]
fn RuleOptionWhyCell(rule_id: String) -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let rule = rule_id.clone();
    rsx! {
        button {
            class: "btn-edit-sm rec-why",
            "data-control": "rule-options-why",
            "data-rule": "{rule_id}",
            onclick: move |_| ctx.on_why.call(rule.clone()),
            "Why?"
        }
    }
}

/// The "Change" cell: the Change select, over the same pick path as the header popover.
#[component]
fn RuleOptionChangeCell(rule_id: String) -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let Some(row) = ctx.entry(&rule_id) else {
        return rsx! {};
    };
    let rule = rule_id.clone();
    let evaluated = row.evaluated_option_id.clone();
    rsx! {
        select {
            id: "{header_control_id(\"viewchange\", &rule_slug(&rule_id))}",
            class: "rec-select",
            "data-control": "rule-options-change",
            "data-rule": "{rule_id}",
            value: "{evaluated}",
            onchange: move |e: Event<FormData>| ctx.on_pick.call((rule.clone(), e.value())),
            for (id , label) in row.options.iter() {
                option { key: "{id}", value: "{id}", "{label}" }
            }
        }
        if row.staged {
            span { class: "rec-badge rec-badge-pending", " Pending re-run" }
        }
    }
}

/// The **Rule options** view: the same table component as the Queue's, with one row per
/// multi-option rule the inspection evaluated. Needs the [`RuleOptionsHost`] above it.
#[component]
pub(in crate::cockpit) fn RuleOptionsView() -> Element {
    let ctx = use_context::<RuleOptionsCtx>();
    let handle = use_table(move || {
        TableState::new(rule_option_rows(&ctx.entries.peek()), rule_option_columns())
    });
    // The rows only change when the rule list or a violation count does (a re-run). A pick
    // changes the cells, which read the shared source themselves, so it must not rebuild the
    // table under the select the reviewer is using.
    let mut shape = use_signal(Vec::<(String, usize)>::new);
    use_effect(move || {
        let entries = ctx.entries.read();
        let now: Vec<(String, usize)> = entries
            .iter()
            .map(|e| (e.row.rule_id.clone(), e.row.finding_count))
            .collect();
        if *shape.peek() != now {
            let first = shape.peek().is_empty();
            shape.set(now);
            if !first {
                handle.set_rows(rule_option_rows(&entries));
            }
        }
    });
    let renderers = {
        let mut m: std::collections::HashMap<ColumnId, RowCellRenderer<RuleOptionRow>> =
            std::collections::HashMap::new();
        m.insert(
            EVALUATED_COL,
            std::sync::Arc::new(|r: &RuleOptionRow, _v: &CellValue| {
                rsx! { RuleOptionEvaluatedCell { rule_id: r.rule_id.clone() } }
            }) as RowCellRenderer<RuleOptionRow>,
        );
        m.insert(
            EVIDENCE_COL,
            std::sync::Arc::new(|r: &RuleOptionRow, _v: &CellValue| {
                rsx! { RuleOptionEvidenceCell { rule_id: r.rule_id.clone() } }
            }) as RowCellRenderer<RuleOptionRow>,
        );
        m.insert(
            BASIS_COL,
            std::sync::Arc::new(|r: &RuleOptionRow, _v: &CellValue| {
                rsx! { RuleOptionBasisCell { rule_id: r.rule_id.clone() } }
            }) as RowCellRenderer<RuleOptionRow>,
        );
        m.insert(
            VIOLATIONS_COL,
            std::sync::Arc::new(|r: &RuleOptionRow, _v: &CellValue| {
                rsx! { RuleOptionViolationsCell { rule_id: r.rule_id.clone() } }
            }) as RowCellRenderer<RuleOptionRow>,
        );
        m.insert(
            WHY_COL,
            std::sync::Arc::new(|r: &RuleOptionRow, _v: &CellValue| {
                rsx! { RuleOptionWhyCell { rule_id: r.rule_id.clone() } }
            }) as RowCellRenderer<RuleOptionRow>,
        );
        m.insert(
            CHANGE_COL,
            std::sync::Arc::new(|r: &RuleOptionRow, _v: &CellValue| {
                rsx! { RuleOptionChangeCell { rule_id: r.rule_id.clone() } }
            }) as RowCellRenderer<RuleOptionRow>,
        );
        RowCellRenderers::new(m)
    };
    let pending = (ctx.pending_count)();
    let accepting = (ctx.accepting)();
    rsx! {
        div { class: "rule-options-view", "data-control": "rule-options-view",
            p { class: "rec-panel-sub",
                "For every rule with more than one adopted alternative, the inspection picked the option it judged best fitting and evaluated the codebase against it. Review each one; change any you disagree with, then re-run just the ones you changed. Rules with no violations are listed too: the review is of the option, not of the violations."
            }
            div { class: "findings-toolbar",
                button {
                    class: "btn-edit-sm",
                    "data-control": CTRL_RULE_OPTIONS_ACCEPT,
                    disabled: accepting || pending > 0,
                    title: if pending > 0 { "Re-run the pending override(s) first." } else { "" },
                    onclick: move |_| ctx.on_accept.call(()),
                    if accepting { "Accepting\u{2026}" } else { "Accept alternatives" }
                }
                if (ctx.accept_waits)() {
                    span { class: "onboard-save-error", role: "status", {WAITS_FOR_THE_DRAFT} }
                }
            }
            if let Some(refusal) = (ctx.question)() {
                OptionConflicts { refusal, on_choose: ctx.on_choose }
            }
            CamerataTable {
                handle,
                sort_enabled: true,
                filter_enabled: true,
                row_cell_renderers: renderers,
            }
        }
    }
}
