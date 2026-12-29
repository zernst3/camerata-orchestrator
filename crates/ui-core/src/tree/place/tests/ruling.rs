//! #333 round 3: a ruling about one rule reaches the row it names, even when that row is held.

use super::*;
use crate::tree::batch::decision_request;
use crate::tree::views::ViewState;
use camerata_api_types::decisions::{RulingScope, Scope};

/// A carrier the gate holds for a decision of its own (Critical or unsure) is left out of every
/// place decision. "Only this rule here" is a ruling on exactly that rule, so it is written on the
/// row by name (a site decision, the ruling the hold needs), not as a place record that would
/// write nothing.
#[test]
fn only_this_rule_on_a_held_carrier_is_a_ruling_on_that_row_by_name() {
    for hold in ["needs own decision", "held", "decided alone"] {
        let mut c = carrier();
        match hold {
            "needs own decision" => c.needs_own_decision = true,
            "held" => c.held = Some(HoldReason::EvidenceUnverified),
            _ => c.decided_alone = true,
        }
        let (plan, choice) = place_ruling(&c, &DecisionState::FalsePositive, &BTreeSet::new());
        assert!(choice.is_some(), "{hold}: the question is asked");
        assert_eq!(plan.keys, vec!["key0".to_string()], "{hold}: {plan:?}");
        let req = decision_request(&plan, "the input is a constant", "run-1");
        assert!(req.is_ok(), "{hold}: the ruling writes something: {req:?}");
        let req = req.unwrap();
        assert_eq!(req.scope, Scope::Site, "{hold}: by name: {req:?}");
        assert_eq!(req.key, "key0");
        assert_eq!(req.ruling_scope, Some(RulingScope::ThisRule));
        assert!(req.except.is_empty(), "{req:?}");
        // The sentence names the rule it writes and says it is written by name.
        let sentence = place_sentence(&plan);
        assert!(
            sentence.contains("This writes 1 rule record at this place: SEC-0"),
            "{hold}: {sentence}"
        );
        assert!(sentence.contains("by name"), "{hold}: {sentence}");
        // The other rules stay open, each as a problem of its own.
        assert!(
            sentence.contains("Still open, each as a problem of its own"),
            "{hold}: {sentence}"
        );
    }
}

/// The prompt of a place says how many of its records the view hides (#1789), for the answer
/// picked now and for the other one: each writes its own rules.
#[test]
fn a_place_says_how_many_of_its_records_the_view_hides_for_either_answer() {
    let mut head = carrier();
    head.severity = "medium".to_string();
    let mut place = vec![head.clone()];
    place.extend(head.carries.iter().map(|c| SiteRow {
        site_key: c.site_key.clone(),
        rule_id: c.rule_id.clone(),
        ..head.clone()
    }));
    let view = ViewState {
        query: head.rule_id.clone(),
        ..ViewState::default()
    };
    let state = DecisionState::FalsePositive;
    let (mut plan, mut ruling) = place_ruling(&head, &state, &BTreeSet::new());
    note_place_hidden_by_view(&mut plan, ruling.as_mut(), &place, &view);
    assert!(!place_sentence(&plan).contains("The view hides"));
    let mut ruling = ruling.expect("the question is asked");
    ruling.pick(&mut plan, true);
    let sentence = place_sentence(&plan);
    // Not the high one: a ruling on the whole place leaves that one open.
    let closed = head.carries.iter().filter(|c| c.severity != "high").count();
    let hidden = format!("The view hides {closed} of them.");
    assert!(sentence.contains(&hidden), "{sentence}");
}

/// A record whose row was not found is counted as hidden: the reviewer cannot see it either. With no
/// filter on, nothing is hidden and no row has to be read.
#[test]
fn a_record_of_a_place_whose_row_is_not_found_counts_as_hidden() {
    let mut head = carrier();
    head.severity = "medium".to_string();
    let state = DecisionState::Confirmed;
    let (plan, _) = place_ruling(&head, &state, &BTreeSet::new());
    let carried = plan.keys.iter().filter(|k| **k != head.site_key).count();
    assert!(carried > 0, "{plan:?}");
    let hidden = |view: &ViewState| {
        let mut plan = plan.clone();
        note_place_hidden_by_view(&mut plan, None, std::slice::from_ref(&head), view);
        plan.hidden_by_view
    };
    let filtered = ViewState {
        query: head.rule_id.clone(),
        ..ViewState::default()
    };
    assert_eq!(hidden(&filtered), carried);
    assert_eq!(hidden(&ViewState::default()), 0);
}

/// A carrier the gate does not hold keeps the place record, as before: the server's refusal of a
/// place ruling over several rules and the gate's check of what it closed read it.
#[test]
fn only_this_rule_on_an_open_carrier_stays_a_place_record() {
    let (plan, _) = place_ruling(&carrier(), &DecisionState::Ignored, &BTreeSet::new());
    let req = decision_request(&plan, "accepted for now", "run-1").unwrap();
    assert_eq!(req.scope, Scope::Node("place:abc".to_string()));
    assert_eq!(req.ruling_scope, Some(RulingScope::ThisRule));
    assert!(!place_sentence(&plan).contains("by name"));
}

/// A held carrier ruled on as the whole place is still left out: the whole-place ruling closes the
/// rules it may close, and the carrier waits for its ruling by name.
#[test]
fn the_whole_place_answer_still_leaves_a_held_carrier_out() {
    let mut c = carrier();
    c.severity = "medium".to_string();
    c.needs_own_decision = true;
    c.carries.retain(|r| r.severity == "low");
    let (mut plan, choice) = place_ruling(&c, &DecisionState::FalsePositive, &BTreeSet::new());
    let mut choice = choice.expect("asked");
    choice.pick(&mut plan, true);
    assert_eq!(plan.keys, vec!["key3".to_string()], "{plan:?}");
    let req = decision_request(&plan, "test fixture code", "run-1").unwrap();
    assert_eq!(req.scope, Scope::Node("place:abc".to_string()));
    assert_eq!(req.ruling_scope, Some(RulingScope::WholePlace));
}

/// Review round 2, item 2, in the app: after a closing ruling on a place the bar offers no
/// "Apply to them too", whatever the record says kept its own decision. Any other group decision
/// still offers it.
#[test]
fn no_apply_offer_follows_a_closing_place_ruling() {
    use crate::tree::batch::offers_apply_after;
    use camerata_api_types::decisions::Decision;
    let record = |node: &str, state: DecisionState| Decision {
        id: "dec-000001".to_string(),
        key: node.to_string(),
        state,
        reason: "r".to_string(),
        scope: Scope::Node(node.to_string()),
        applies_to: vec!["key0".to_string()],
        except: vec!["key1".to_string()],
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: "2026-12-01T09:00:00Z".to_string(),
        run_id: "run-1".to_string(),
        engine_version: "0.0.0".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: None,
        kept_own: vec!["key1".to_string()],
        replaces: None,
    };
    for state in [DecisionState::FalsePositive, DecisionState::Ignored] {
        assert!(
            !offers_apply_after(&record("place:abc", state.clone())),
            "{state:?} on a place"
        );
        assert!(
            offers_apply_after(&record("sub:SEC-1/0", state.clone())),
            "{state:?} on a rule group"
        );
    }
    assert!(offers_apply_after(&record(
        "place:abc",
        DecisionState::Confirmed
    )));
}

/// #1200: a held critical carrier with one merged duplicate. Confirmed with a reason is a ruling
/// on the carrier by name: exactly one decision, for the carrier, and nothing is held any more.
#[test]
fn confirmed_on_a_held_carrier_with_a_merged_duplicate_rules_on_the_carrier_by_name() {
    let mut c = carrier();
    c.held = Some(HoldReason::EvidenceUnverified);
    c.carries.truncate(1);
    c.carries[0].decision = Some(decided(DecisionState::MergedInto("key0".to_string())));
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    assert_eq!(plan.keys, vec!["key0".to_string()], "{plan:?}");
    assert!(plan.excluded_held.is_empty(), "Held drops to 0: {plan:?}");
    assert_eq!(plan.excluded_merged, vec!["key1".to_string()], "{plan:?}");
    let req = decision_request(&plan, "a real finding", "run-1").unwrap();
    assert_eq!(req.scope, Scope::Site);
    assert_eq!(req.key, "key0");
    assert_eq!(req.state, DecisionState::Confirmed);
    let sentence = place_sentence(&plan);
    assert!(!sentence.contains("writes no rule records"), "{sentence}");
    assert!(sentence.contains("by name"), "{sentence}");
}

/// #1200: the hold is not loosened. A held member that is not the head stays left out, and a
/// Confirmed place decision never writes it.
#[test]
fn confirmed_on_an_open_carrier_still_leaves_a_held_member_out() {
    let mut c = carrier();
    c.carries.truncate(1);
    c.carries[0].held = Some(HoldReason::EvidenceUnverified);
    let plan = place_plan_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new(), false);
    assert_eq!(plan.keys, vec!["key0".to_string()], "{plan:?}");
    assert_eq!(plan.excluded_held, vec!["key1".to_string()], "{plan:?}");
    assert_eq!(plan.by_name, None, "{plan:?}");
}

/// #1200: a held head whose only other member is a held member is not decided by name for the
/// member: the member stays left out.
#[test]
fn confirmed_on_a_held_carrier_leaves_a_held_member_out() {
    let mut c = carrier();
    c.held = Some(HoldReason::EvidenceUnverified);
    c.carries.truncate(1);
    c.carries[0].held = Some(HoldReason::JunkContent);
    let plan = place_plan_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new(), false);
    assert_eq!(plan.keys, vec!["key0".to_string()], "{plan:?}");
    assert_eq!(plan.excluded_held, vec!["key1".to_string()], "{plan:?}");
}

/// #1200: a held carrier that also carries ticked open rules. Confirmed writes those rules in the
/// place record AND rules on the carrier by name, so the row Confirmed was pressed on is not left
/// held. The prompt names the head's by-name record.
#[test]
fn confirmed_on_a_held_carrier_with_open_rules_also_rules_on_the_carrier_by_name() {
    use crate::tree::batch::head_by_name_request;
    let mut c = carrier();
    c.held = Some(HoldReason::EvidenceUnverified);
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    assert_eq!(plan.keys, ["key1", "key2", "key3"], "{plan:?}");
    assert_eq!(plan.by_name, None, "{plan:?}");
    assert_eq!(
        plan.head_by_name.as_ref().map(|h| h.0.as_str()),
        Some("key0")
    );
    let place = decision_request(&plan, "a real finding", "run-1").unwrap();
    assert_eq!(place.scope, Scope::Node("place:abc".to_string()));
    assert!(place.except.contains(&"key0".to_string()), "{place:?}");
    let head = head_by_name_request(&plan, "a real finding", "run-1")
        .unwrap()
        .expect("the head's own request");
    assert_eq!(head.scope, Scope::Site);
    assert_eq!(head.key, "key0");
    assert_eq!(head.state, DecisionState::Confirmed);
    // A Confirm needs no reason, by name either.
    let bare = head_by_name_request(&plan, "  ", "run-1").unwrap();
    assert_eq!(bare.expect("the head's own request").reason, "");
    let sentence = place_sentence(&plan);
    assert!(
        sentence.contains("also writes a ruling on SEC-0 (critical, defect) by name"),
        "{sentence}"
    );
    assert!(!sentence.contains("Held and left out"), "{sentence}");
}

/// #1200 review: a critical head that already has its own decision is not held. Confirmed on it
/// writes no extra record and the prompt does not claim a hold.
#[test]
fn confirmed_on_a_critical_head_with_its_own_decision_writes_no_extra_record() {
    let mut c = carrier();
    c.needs_own_decision = true;
    c.decided_alone = true;
    c.held = None;
    c.decision = Some(decided(DecisionState::Confirmed));
    c.carries.truncate(1);
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    assert_eq!(plan.head_by_name, None, "{plan:?}");
    assert_eq!(plan.by_name, None, "{plan:?}");
    assert_eq!(plan.keys, vec!["key1".to_string()], "{plan:?}");
    let sentence = place_sentence(&plan);
    assert!(!sentence.contains("its hold needs"), "{sentence}");
    // Alone, with nothing else to write, the plan writes nothing.
    c.carries.clear();
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    assert!(plan.keys.is_empty() && plan.by_name.is_none(), "{plan:?}");
}

/// #1200 review: Tech debt on a held head has the same dead end as Confirmed and takes the same
/// way out, by name, alone or beside the place record.
#[test]
fn tech_debt_on_a_held_head_rules_on_the_head_by_name() {
    use crate::tree::batch::head_by_name_request;
    for state in [DecisionState::TechDebtNow, DecisionState::TechDebtLater] {
        let mut alone = carrier();
        alone.held = Some(HoldReason::EvidenceUnverified);
        alone.carries.clear();
        let (plan, _) = place_ruling(&alone, &state, &BTreeSet::new());
        assert_eq!(plan.by_name.as_deref(), Some("key0"), "{state:?}: {plan:?}");
        let req = decision_request(&plan, "ticket PORTAL-1", "run-1").unwrap();
        assert_eq!((req.scope, req.state), (Scope::Site, state.clone()));

        let mut mixed = carrier();
        mixed.held = Some(HoldReason::EvidenceUnverified);
        let (plan, _) = place_ruling(&mixed, &state, &BTreeSet::new());
        assert!(plan.head_by_name.is_some(), "{state:?}: {plan:?}");
        let head = head_by_name_request(&plan, "ticket PORTAL-1", "run-1")
            .unwrap()
            .unwrap();
        assert_eq!((head.key.as_str(), head.state), ("key0", state));
    }
}

/// #1200: the held head the commit ruled on by name is not offered "Apply to them too": it is the
/// row just ruled on, not one that kept an older decision. Other kept rows still are.
#[test]
fn the_head_ruled_on_by_name_is_not_offered_as_a_kept_row() {
    use crate::tree::batch::kept_own_to_offer;
    use camerata_api_types::decisions::Decision;
    let mut c = carrier();
    c.held = Some(HoldReason::EvidenceUnverified);
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    assert!(plan.head_by_name.is_some());
    let record = |kept: &[&str]| Decision {
        id: "dec-000002".to_string(),
        key: "place:abc".to_string(),
        state: DecisionState::Confirmed,
        reason: "r".to_string(),
        scope: Scope::Node("place:abc".to_string()),
        applies_to: vec!["key1".to_string()],
        except: vec!["key0".to_string()],
        inherited_from: None,
        decided_by: "auditor".to_string(),
        decided_at: "2026-12-01T09:00:00Z".to_string(),
        run_id: "run-1".to_string(),
        engine_version: "0.0.0".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: None,
        kept_own: kept.iter().map(|k| k.to_string()).collect(),
        replaces: None,
    };
    assert!(kept_own_to_offer(&record(&["key0"]), &plan).is_empty());
    // The server's apply action takes no row list and would write on the head too: with the head
    // among the kept rows nothing is offered.
    assert!(kept_own_to_offer(&record(&["key0", "key2"]), &plan).is_empty());
    // A plan with no head ruled on by name changes nothing.
    let (plain, _) = place_ruling(&carrier(), &DecisionState::Confirmed, &BTreeSet::new());
    assert!(plain.head_by_name.is_none());
    assert_eq!(
        kept_own_to_offer(&record(&["key2"]), &plain),
        vec!["key2".to_string()]
    );
}

/// #1200 review: a critical head already ruled on by name is said to have its own decision, not
/// to still need one (the refreshed prompt after a failed place save).
#[test]
fn a_decided_critical_head_is_not_said_to_need_a_decision() {
    let mut c = carrier();
    c.needs_own_decision = true;
    c.decided_alone = true;
    c.held = None;
    c.decision = Some(decided(DecisionState::Confirmed));
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    let sentence = place_sentence(&plan);
    assert!(
        sentence.contains("Kept its own decision and is left as it is: SEC-0"),
        "{sentence}"
    );
    assert!(
        !sentence.contains("needs a decision of its own"),
        "{sentence}"
    );
    // An undecided critical head still says it needs one.
    c.decided_alone = false;
    c.decision = None;
    let (plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    assert!(place_sentence(&plan).contains("needs a decision of its own"));
}

/// #1207: a held Medium head that carries open rules below High, ruled False positive for the
/// whole place. The place record closes the carried rules and the head is ruled on by name too,
/// so the row the reviewer pressed on is not left held.
#[test]
fn false_positive_for_the_whole_place_on_a_held_head_rules_on_the_head_by_name() {
    use crate::tree::batch::head_by_name_request;
    let mut c = carrier();
    c.severity = "medium".to_string();
    c.held = Some(HoldReason::UnsureWithoutDecision);
    c.carries[0].severity = "medium".to_string();
    let (mut plan, choice) = place_ruling(&c, &DecisionState::FalsePositive, &BTreeSet::new());
    let mut choice = choice.expect("the question is asked");
    assert!(
        choice.question.whole_place.is_some(),
        "whole place is offered"
    );
    choice.pick(&mut plan, true);
    assert_eq!(plan.ruling_scope, Some(RulingScope::WholePlace), "{plan:?}");
    assert_eq!(
        plan.keys,
        vec!["key1".to_string(), "key2".to_string(), "key3".to_string()],
        "{plan:?}"
    );
    assert_eq!(plan.by_name, None, "{plan:?}");
    assert_eq!(
        plan.head_by_name.as_ref().map(|h| h.0.as_str()),
        Some("key0"),
        "{plan:?}"
    );
    let place = decision_request(&plan, "test fixture code", "run-1").unwrap();
    assert_eq!(place.scope, Scope::Node("place:abc".to_string()));
    assert_eq!(place.ruling_scope, Some(RulingScope::WholePlace));
    assert!(place.except.contains(&"key0".to_string()), "{place:?}");
    assert!(head_by_name_request(&plan, "  ", "run-1").is_err());
    let head = head_by_name_request(&plan, "test fixture code", "run-1")
        .unwrap()
        .expect("the head's own request");
    assert_eq!(head.scope, Scope::Site);
    assert_eq!(head.key, "key0");
    assert_eq!(head.state, DecisionState::FalsePositive);
    let sentence = place_sentence(&plan);
    assert!(
        sentence.contains("also writes a ruling on SEC-0 (medium, defect) by name"),
        "{sentence}"
    );
    assert!(!sentence.contains("Held and left out"), "{sentence}");
}

/// #1207: the same whole-place Ignored on a held Medium head rules on the head by name.
#[test]
fn ignored_for_the_whole_place_on_a_held_head_rules_on_the_head_by_name() {
    use crate::tree::batch::head_by_name_request;
    let mut c = carrier();
    c.severity = "medium".to_string();
    c.held = Some(HoldReason::UnsureWithoutDecision);
    c.carries[0].severity = "medium".to_string();
    let (mut plan, choice) = place_ruling(&c, &DecisionState::Ignored, &BTreeSet::new());
    let mut choice = choice.expect("the question is asked");
    choice.pick(&mut plan, true);
    assert_eq!(plan.ruling_scope, Some(RulingScope::WholePlace), "{plan:?}");
    assert_eq!(
        plan.keys,
        vec!["key1".to_string(), "key2".to_string(), "key3".to_string()],
        "{plan:?}"
    );
    assert_eq!(plan.by_name, None, "{plan:?}");
    assert_eq!(
        plan.head_by_name.as_ref().map(|h| h.0.as_str()),
        Some("key0"),
        "{plan:?}"
    );
    let place = decision_request(&plan, "accepted for now", "run-1").unwrap();
    assert_eq!(place.scope, Scope::Node("place:abc".to_string()));
    assert_eq!(place.ruling_scope, Some(RulingScope::WholePlace));
    assert!(place.except.contains(&"key0".to_string()), "{place:?}");
    assert!(head_by_name_request(&plan, "  ", "run-1").is_err());
    let head = head_by_name_request(&plan, "accepted for now", "run-1")
        .unwrap()
        .expect("the head's own request");
    assert_eq!(head.scope, Scope::Site);
    assert_eq!(head.key, "key0");
    assert_eq!(head.state, DecisionState::Ignored);
    let sentence = place_sentence(&plan);
    assert!(
        sentence.contains("also writes a ruling on SEC-0 (medium, defect) by name"),
        "{sentence}"
    );
}

/// #1207: the whole-place answer when every carried rule is High or Critical writes nothing at the
/// place, so the held head is ruled on alone by name, as a this-rule site decision.
#[test]
fn the_whole_place_answer_on_a_held_head_alone_rules_on_the_head_by_name() {
    let mut c = carrier();
    c.severity = "medium".to_string();
    c.held = Some(HoldReason::UnsureWithoutDecision);
    c.carries.retain(|r| r.severity == "high");
    let (mut plan, choice) = place_ruling(&c, &DecisionState::FalsePositive, &BTreeSet::new());
    let mut choice = choice.expect("the question is asked");
    choice.pick(&mut plan, true);
    assert_eq!(plan.keys, vec!["key0".to_string()], "{plan:?}");
    assert_eq!(plan.by_name.as_deref(), Some("key0"), "{plan:?}");
    assert_eq!(plan.head_by_name, None, "{plan:?}");
    assert_eq!(plan.ruling_scope, Some(RulingScope::ThisRule), "{plan:?}");
    assert!(decision_request(&plan, "  ", "run-1").is_err());
    let req = decision_request(&plan, "test fixture code", "run-1").unwrap();
    assert_eq!(req.scope, Scope::Site);
    assert_eq!(req.key, "key0");
    assert_eq!(req.state, DecisionState::FalsePositive);
    assert_eq!(req.ruling_scope, Some(RulingScope::ThisRule));
}

/// #1207 twin: the this-rule answer on the same held head is unchanged: only the head is ruled on
/// by name, with no place record and no second head record.
#[test]
fn this_rule_on_a_held_head_is_unchanged() {
    for state in [DecisionState::FalsePositive, DecisionState::Ignored] {
        let mut c = carrier();
        c.severity = "medium".to_string();
        c.held = Some(HoldReason::UnsureWithoutDecision);
        c.carries[0].severity = "medium".to_string();
        let (plan, choice) = place_ruling(&c, &state, &BTreeSet::new());
        assert!(choice.is_some(), "{state:?}: the question is asked");
        assert_eq!(plan.keys, vec!["key0".to_string()], "{state:?}: {plan:?}");
        assert_eq!(plan.by_name.as_deref(), Some("key0"), "{state:?}: {plan:?}");
        assert_eq!(plan.head_by_name, None, "{state:?}: {plan:?}");
        assert_eq!(
            plan.ruling_scope,
            Some(RulingScope::ThisRule),
            "{state:?}: {plan:?}"
        );
        let req = decision_request(&plan, "test fixture code", "run-1").unwrap();
        assert_eq!(req.scope, Scope::Site, "{state:?}");
        assert_eq!(req.key, "key0", "{state:?}");
        assert_eq!(req.state, state, "{state:?}");
    }
}

/// What the screen showed on each row goes with every decision that names rows: the one by name,
/// the held head's own one, and **Apply to them too** (#1713).
#[test]
fn a_decision_by_name_and_an_apply_say_what_the_screen_showed() {
    use crate::tree::batch::{head_by_name_request, kept_as_seen};
    let show = |plan: &mut crate::tree::batch::BatchPlan| {
        plan.seen.clear();
        for (key, decision) in [("key0", "dec-000007"), ("key1", "dec-000009")] {
            let mut seen = camerata_api_types::decisions::SeenMember::undecided(key, false);
            seen.decision = decision.to_string();
            plan.seen.push(seen);
        }
    };
    let mut c = carrier();
    c.held = Some(HoldReason::EvidenceUnverified);
    let (mut plan, _) = place_ruling(&c, &DecisionState::Confirmed, &BTreeSet::new());
    show(&mut plan);
    let head = head_by_name_request(&plan, "a real finding", "run-1").unwrap();
    let saw = |req: &camerata_api_types::decisions::NewDecisionReq| req.seen_decision.clone();
    assert_eq!(saw(&head.expect("one")).as_deref(), Some("dec-000007"));

    plan.by_name = Some("key1".to_string());
    let by_name = decision_request(&plan, "a real finding", "run-1").unwrap();
    assert_eq!(by_name.key, "key1");
    assert_eq!(saw(&by_name).as_deref(), Some("dec-000009"));

    let offered = ["key1", "key5"].map(str::to_string);
    let kept: Vec<_> = kept_as_seen(&plan, &offered)
        .into_iter()
        .map(|row| (row.key, row.decision, row.severity))
        .collect();
    let row = |key: &str, id: &str, severity: &str| {
        (key.to_string(), id.to_string(), severity.to_string())
    };
    let severity = &c.carries[0].severity;
    assert!(c.carries[0].site_key == "key1" && !severity.is_empty());
    assert_eq!(
        kept,
        [row("key1", "dec-000009", severity), row("key5", "", "")]
    );
}
