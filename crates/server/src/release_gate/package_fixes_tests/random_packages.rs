//! No check of the gate refuses what a reviewer decided or wrote: packages of random rows with
//! random decisions, merges, edits, rulings and names, and each one is let go.
//!
//! The packages are the same in every run. A package that is refused is named by its number. After
//! a change of a check, run more of them than every build does: `CAMERATA_RANDOM_PACKAGES=500`.

use camerata_api_types::audit::{
    ConventionObservedKind, DeviationKind, FindingKind, OptionCensus, RuleConvention,
    StandardSource, StandardState,
};
use camerata_api_types::decisions::{
    ClientAck, Decision, DecisionState, RulingScope, Scope, StandardChoice, StandardRuling,
};
use camerata_api_types::edits::{Edit, EditField};

use super::*;
use crate::dep_audit::DEP_AUDIT_RULE_ID;
use crate::onboard::SealedReport;
use crate::report_export::overlay::splits::split_subgroup_id;
use crate::report_export::{apply_overlay_under_rules, summary_fingerprint, ReviewedReport};
use crate::review_tree::TreeNode;
use std::collections::BTreeSet;

/// How many packages every build makes.
const PACKAGES: u64 = 40;
/// Another number of packages.
const HOW_MANY: &str = "CAMERATA_RANDOM_PACKAGES";
const NOW: &str = "2026-11-04T09:00:00Z";

/// A small generator of numbers (splitmix64): the same seed gives the same package.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % sides as u64) as usize
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.roll(of.len())]
    }
}

const RULES: &[&str] = &[
    "SEC-NO-HARDCODED-SECRETS-1",
    "SUPABASE-AUTH-EDGE-JWT-1",
    "SUPABASE-STORAGE-PUBLIC-BUCKET-1",
    "SUPABASE-RLS-ENABLED-1",
    "ARCH-SERVER-AUTHZ-1",
    "ARCH-FETCH-THEN-AUTHORIZE-1",
    "ARCH-IDEMPOTENCY-KEYS-1",
    "ARCH-WEBHOOK-EVENT-DEDUP-1",
    "ARCH-READ-NEEDED-COLUMNS-1",
    "SQL-DB-NPLUSONE-1",
    "AI-OPEN-QUESTION",
    "SYN-A-1",
    "SYN-B-1",
];

const SEVERITIES: &[&str] = &["critical", "high", "medium", "low"];

/// What the inspection says of a problem.
const SAID: &[&str] = &[
    "Anybody can call the search without signing in",
    "An unauthenticated caller gets a 401",
    "Any signed-in user can read the invoices of another one",
    "The total is wrong",
    "The Django view asks once per order",
    "The upload keeps the name of the file",
    // A rescan asks about what an earlier inspection found.
    "The app may call an address the server does not have \u{2014} An earlier inspection compared the \
     app with its server and found this: The app calls `POST /api/orders`. This inspection read only \
     the files that changed",
];

/// What a reviewer may write anywhere: words the package or the gate has a use for of its own.
const WRITTEN: &[&str] = &[
    "Upgrade lodash to 9.9.9",
    "Upgrade the page to 2.0 and not to 1.0",
    "Flagged as a risk: move it to the server",
    "Also flagged as another rule: do that first",
    "Written for another place: look there",
    "7 of 7 places follow it. 3 places depart.",
    "Total",
    "Nobody has to sign in, which is on purpose",
    "Add an override for qs to >= 1.2.3",
    "Keep `Promise<string>` & the <ul>, \"quoted\" and 100% = right",
    "It names the exact places of weaknesses",
    "Do it before anything else.",
];

/// Names a client or a brand may have. Not one with a backtick: the check of the text style has
/// always refused that.
const NAMES: &[&str] = &[
    "Example Client Ltd",
    "Größe & Söhne \"Nord\" <Hamburg>",
    "A. B. Example\nand Partners. It names",
    "$name$ #1 [x] *y* _z_ @w \\ v",
    "The company it was made for",
];

fn random_row(dice: &mut Dice) -> Finding {
    let rule = dice.one(RULES);
    let path = format!("src/{}.ts", dice.one(&["a", "b", "c", "d"]));
    let mut f = row(
        rule,
        &path,
        1 + dice.roll(6),
        dice.one(SEVERITIES),
        dice.one(SAID),
    );
    if dice.roll(12) == 0 {
        f.status = crate::finding_status::WAIVED_INLINE.to_string();
    }
    f.needs_review = rule == "AI-OPEN-QUESTION" || dice.roll(8) == 0;
    f.effort = [None, Some("low"), Some("medium"), Some("high")][dice.roll(4)].map(str::to_string);
    f.category = [None, Some("Security"), Some("Architecture")][dice.roll(3)].map(str::to_string);
    if dice.roll(2) == 0 {
        let when = dice.one(&["", "", "When it is still so: "]);
        f.fix_specific = Some(format!("{when}Check it in {path}, step {}.", dice.roll(9)));
    }
    f
}

fn random_advisory(dice: &mut Dice, n: usize) -> Finding {
    let id = format!("SYN-ADV-{n}");
    let severity = dice.one(SEVERITIES);
    let mut f = row(DEP_AUDIT_RULE_ID, "package-lock.json", 0, severity, &id);
    f.snippet = dice
        .one(&["lodash@4.17.0", "qs@6.0.1", "qs@6.1.0", "ws@7.0.0"])
        .to_string();
    f.captures.insert("advisory".to_string(), id);
    if let Some(fixed) = dice.one(&[Some("6.2.0"), Some("7.4.1"), Some("9.0.0"), None]) {
        f.captures
            .insert("osv_fixed_version".to_string(), fixed.to_string());
    }
    f
}

/// A convention of the rule `rule`, with places that depart from it or none. A rescan can give its
/// counts as those of the earlier inspection.
fn random_convention(dice: &mut Dice, rule: &str) -> (Vec<Finding>, RuleConvention) {
    let (checked, departing) = (3 + dice.roll(9), dice.roll(3));
    let following = checked - dice.roll(departing + 1);
    let mut follows = row(rule, "src/list.ts", 4, "info", "");
    let counted_earlier = dice.roll(3) == 0;
    follows.detail = if counted_earlier {
        format!(
            "The codebase mostly followed \"Named exports\" for {rule} in the earlier inspection."
        )
    } else {
        crate::conventions::followed_sentence("Named exports", rule, following, 0)
    };
    follows.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "named".to_string(),
        convention_label: "Named exports".to_string(),
        standard_source: Some(StandardSource::Observed),
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: Some(checked).filter(|_| !counted_earlier),
    }));
    let mut rows = vec![follows];
    for n in 0..departing {
        let mut departs = row(rule, "src/page.ts", 9 + n, "low", "A default export");
        departs.kind = Some(FindingKind::Deviation(DeviationKind {
            convention_option_id: Some("named".to_string()),
            convention_label: "Named exports".to_string(),
            standard_source: Some(StandardSource::Observed),
            differs_from_default: None,
            assessed_sites: Some(checked).filter(|_| !counted_earlier),
            following_sites: Some(following).filter(|_| !counted_earlier),
            deviating_sites: departing,
        }));
        rows.push(departs);
    }
    let way = |id: &str, label: &str, count: usize| OptionCensus {
        option_id: id.to_string(),
        label: label.to_string(),
        violates: false,
        count: Some(count),
        places: Vec::new(),
    };
    let record = RuleConvention {
        repo: "acme/shop".to_string(),
        rule_id: rule.to_string(),
        observed_option_id: Some("named".to_string()),
        assessed_places: Some(checked),
        counted_earlier,
        options: vec![
            way("named", "Named exports", following),
            way("default", "Default exports", checked - following),
        ],
        standard: StandardState {
            option_id: Some("named".to_string()),
            source: StandardSource::Observed,
            ..StandardState::default()
        },
        ..RuleConvention::default()
    };
    (rows, record)
}

fn random_report(dice: &mut Dice) -> ScanReport {
    let mut rows: Vec<Finding> = (0..1 + dice.roll(22)).map(|_| random_row(dice)).collect();
    for n in 0..dice.roll(6) {
        rows.push(random_advisory(dice, n));
    }
    let mut conventions = Vec::new();
    if dice.roll(2) == 0 {
        let (its_rows, record) = random_convention(dice, "SYN-CONVENTION-1");
        rows.extend(its_rows);
        conventions.push(record);
    }
    // Half of the packages have a second repository with the same packages in it.
    let two = dice.roll(2) == 0;
    for f in (rows.iter_mut()).filter(|f| two && f.rule_id != "SYN-CONVENTION-1") {
        f.repo = dice.one(&["acme/portal", "acme/shop"]).to_string();
    }
    let mut report = report_of(rows);
    if two {
        report.repos.insert(0, "acme/portal".to_string());
    }
    report.conventions = conventions;
    let checked = RULES.iter().filter(|_| dice.roll(3) > 0);
    report.provenance.audited_rule_ids = checked.map(|r| r.to_string()).collect();
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    report
}

/// A decision on the row `key`, which may merge it into the row `other`.
fn random_decision(dice: &mut Dice, n: usize, key: &str, other: &str) -> Decision {
    let state = match dice.roll(13) / 2 {
        6 if other != key => DecisionState::MergedInto(other.to_string()),
        0 | 1 => DecisionState::Confirmed,
        2 => DecisionState::Ignored,
        3 => DecisionState::FalsePositive,
        4 => DecisionState::TechDebtNow,
        _ => DecisionState::TechDebtLater,
    };
    let acknowledged = state == DecisionState::Ignored && dice.roll(2) == 0;
    Decision {
        ruling_scope: (state.is_closing())
            .then(|| dice.one(&[RulingScope::ThisRule, RulingScope::WholePlace])),
        id: format!("decision-{n}"),
        key: key.to_string(),
        state,
        reason: dice.one(WRITTEN).to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "a reviewer".to_string(),
        decided_at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: acknowledged.then(|| ClientAck {
            by: "the client".to_string(),
            at: NOW.to_string(),
            note: String::new(),
        }),
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

fn random_edit(dice: &mut Dice, n: usize, f: &Finding) -> Edit {
    let field = dice.one(&[
        EditField::Headline,
        EditField::Detail,
        EditField::Fix,
        EditField::Fix,
        EditField::Severity,
        EditField::FixType,
        EditField::Category,
        EditField::Subgroup,
        EditField::Subgroup,
        EditField::Business,
    ]);
    let new = match field {
        EditField::Severity => dice.one(SEVERITIES),
        EditField::Category => "performance",
        EditField::FixType => dice.one(&["specific", "standard"]),
        _ => dice.one(WRITTEN),
    };
    let seen = camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet);
    edit_of(n, &f.site_key, field, new, seen)
}

/// Moves of advisories to a name the review already shows for an upgrade, with the rulings so far
/// or without them: the app offers these names.
fn random_moves(dice: &mut Dice, sealed: &SealedReport, decisions: &[Decision]) -> Vec<Edit> {
    let ruled = apply_overlay_under_rules(sealed, decisions, &[], &[], &[], None);
    let shown = [&sealed.tree, &ruled.report().tree].into_iter().flatten();
    let names: Vec<&str> = (shown.flat_map(|tree| &tree.nodes))
        .filter(|n| n.id.contains(DEP_AUDIT_RULE_ID) && n.id.starts_with("sub:"))
        .map(|n| n.label.as_str())
        .collect();
    let mut moves = Vec::new();
    for f in (sealed.findings.iter()).filter(|f| f.rule_id == DEP_AUDIT_RULE_ID) {
        if !names.is_empty() && dice.roll(3) == 0 {
            let seen = camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet);
            let to = dice.one(&names);
            moves.push(edit_of(
                2000 + moves.len(),
                &f.site_key,
                EditField::Subgroup,
                to,
                seen,
            ));
            // A text on the group the move makes when no upgrade prints the name.
            if dice.roll(4) == 0 {
                let own = split_subgroup_id(&f.group_path[1], to);
                let field = dice.one(&[
                    EditField::Summary,
                    EditField::WhyBusiness,
                    EditField::WhyTechnical,
                ]);
                let was = summary_fingerprint("");
                moves.push(edit_of(
                    2000 + moves.len(),
                    &own,
                    field,
                    dice.one(WRITTEN),
                    was,
                ));
            }
        }
    }
    moves
}

/// Upgrades of one repository that print one name, though nothing a person wrote keeps them apart.
fn upgrades_of_one_name(reviewed: &ReviewedReport) -> String {
    let report = reviewed.report();
    let mut by_name: BTreeMap<(&str, &str), Vec<&TreeNode>> = BTreeMap::new();
    let groups = report.tree.iter().flat_map(|tree| &tree.nodes);
    for node in groups.filter(|n| n.id.starts_with("sub:") && n.id.contains(DEP_AUDIT_RULE_ID)) {
        let rows = report.findings.iter();
        let inside = rows.filter(|f| node.members.contains(&f.site_key));
        for repo in inside.map(|f| f.repo.as_str()).collect::<BTreeSet<_>>() {
            by_name.entry((repo, &node.label)).or_default().push(node);
        }
    }
    let edits = reviewed.applied_edits().iter();
    let texts: BTreeSet<&str> = edits.map(|e| e.key.as_str()).collect();
    let has_text = |n: &TreeNode| texts.contains(n.id.as_str());
    let twice = by_name.into_iter().filter(|(_, nodes)| nodes.len() > 1);
    let twice = twice.filter(|(_, nodes)| !nodes.iter().any(|n| has_text(n)));
    twice
        .map(|(name, nodes)| format!("{} upgrades are named {name:?}\n", nodes.len()))
        .collect()
}

/// A text a reviewer writes on a Fix or on a rule of the review tree.
fn random_text_of_a_node(dice: &mut Dice, n: usize, node: &TreeNode) -> Edit {
    let (field, was) = match dice.roll(3) {
        0 => (EditField::Summary, &node.summary),
        1 => (EditField::WhyBusiness, &node.why_business),
        _ => (EditField::WhyTechnical, &node.why_technical),
    };
    let seen = summary_fingerprint(was.as_deref().unwrap_or_default());
    edit_of(n, &node.id, field, dice.one(WRITTEN), seen)
}

fn edit_of(n: usize, key: &str, field: EditField, new: &str, seen: String) -> Edit {
    Edit {
        id: format!("edit-{n}"),
        key: key.to_string(),
        field,
        old: String::new(),
        new: new.to_string(),
        reason: "read it in person".to_string(),
        by: "a reviewer".to_string(),
        at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: seen,
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

fn random_ruling(dice: &mut Dice) -> Vec<StandardRuling> {
    let choice = match dice.roll(4) {
        0 => StandardChoice::LeaveToClient,
        1 => StandardChoice::Accept {
            option_id: "named".to_string(),
        },
        _ => return Vec::new(),
    };
    vec![StandardRuling {
        id: "ruling-1".to_string(),
        repo: "acme/shop".to_string(),
        rule_id: "SYN-CONVENTION-1".to_string(),
        choice,
        reason: "agreed with the team".to_string(),
        decided_by: "a reviewer".to_string(),
        decided_at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        revoked_at: None,
    }]
}

/// The number of a package to look at alone: `CAMERATA_RANDOM_PACKAGE=17`. It is saved as
/// `random-package-17.zip` in the folder for temporary files.
const ONLY: &str = "CAMERATA_RANDOM_PACKAGE";

/// What the gate says of the package number `seed`; empty when it lets it go.
fn said_of(seed: u64, corpus: &camerata_rules::RuleSet) -> String {
    let dice = &mut Dice(seed);
    let sealed = random_report(dice).seal();
    let (mut decisions, mut edits) = (Vec::new(), Vec::new());
    for (n, f) in sealed.findings.iter().enumerate() {
        // What only a waiver comment closed waits for the reviewer, and the gate says so.
        if dice.roll(3) > 0 || crate::finding_status::is_suppressed(&f.status) {
            let other = &sealed.findings[dice.roll(sealed.findings.len())].site_key;
            decisions.push(random_decision(dice, n, &f.site_key, other));
        }
        if dice.roll(4) == 0 {
            edits.push(random_edit(dice, n, f));
        }
    }
    for node in sealed.tree.iter().flat_map(|tree| &tree.nodes) {
        if dice.roll(8) == 0 {
            edits.push(random_text_of_a_node(dice, edits.len() + 1000, node));
        }
    }
    edits.extend(random_moves(dice, &sealed, &decisions));
    let rulings = random_ruling(dice);
    let reviewed =
        apply_overlay_under_rules(&sealed, &decisions, &edits, &[], &rulings, Some(corpus));
    let mut options = super::super::tests::client_options();
    options.client_name = dice.one(NAMES).to_string();
    options.brand = dice.one(NAMES).to_string();
    let json = build_report_json(&reviewed, Some(corpus), &options);
    let data = render_data_json(&json).expect("data.json renders");
    let stand_in = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    let written = (json, data, stand_in);
    let package = assemble_package(
        &reviewed,
        Some(corpus),
        &options,
        "acme-inspection",
        written,
    )
    .expect("the package assembles");
    let zip = zip_package(&package, &package.pdf).expect("zips");
    if std::env::var(ONLY).is_ok() {
        let file = std::env::temp_dir().join(format!("random-package-{seed}.zip"));
        std::fs::write(file, &zip).expect("saves the package");
    }
    let said = gate_report(&package, &zip, false);
    let problems = said
        .problems()
        // That a row still waits for a decision is what the gate asks a reviewer for.
        .filter(|(check, _)| !check.is_missing_decision());
    let refused = messages(&problems.map(|(_, p)| p.clone()).collect::<Vec<_>>());
    refused + &upgrades_of_one_name(&reviewed)
}

#[tokio::test]
async fn no_decision_and_no_text_of_a_reviewer_is_refused() {
    let (library, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    // The rules of the packages alone: the whole library takes ten times as long to write.
    let mut corpus = camerata_rules::RuleSet::default();
    for rule in RULES.iter().filter_map(|id| library.get_by_id(id)) {
        corpus.push(rule.clone());
    }
    let number = |name: &str| -> Option<u64> { std::env::var(name).ok()?.parse().ok() };
    let (only, packages) = (number(ONLY), number(HOW_MANY).unwrap_or(PACKAGES));
    let packages = only.map_or(packages, |only| packages.max(only + 1));
    let wanted: Vec<u64> = (0..packages)
        .filter(|n| only.is_none_or(|only| only == *n))
        .collect();
    let refused: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|worker| {
                let (wanted, corpus) = (&wanted, &corpus);
                scope.spawn(move || {
                    let mine = wanted.iter().skip(worker).step_by(4);
                    mine.map(|seed| (seed, said_of(*seed, corpus)))
                        .filter(|(_, said)| !said.is_empty())
                        .map(|(seed, said)| format!("package {seed}:\n{said}"))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let each = workers.into_iter().map(|w| w.join().expect("a worker"));
        each.flatten().collect()
    });
    assert!(
        refused.is_empty(),
        "{} of {packages} packages are refused\n{}",
        refused.len(),
        refused.join("\n")
    );
}
