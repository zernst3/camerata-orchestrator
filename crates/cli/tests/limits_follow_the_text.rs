//! A finding that is rated as its rule's own text says keeps that rating, all the way.
//!
//! A rule with several accepted ways rates a departure `medium` at most unless it sets a
//! `deviation_ceiling`. Some of these rules say in their text that a fault is high or critical, and
//! the limit pulled a finding down that the finder had rated as the text asks (ended by the owner
//! decision of 2026-12-26). Here the planted fault of each such rule's own proof case is reported
//! with the severity of the text, and goes through the two whole ways there are: `camerata
//! prove-rule`, and a client inspection up to its saved report, which triage shows. No model and
//! no network.
//!
//! Before that decision four rules lost their rating here: ARCH-DESTRUCTIVE-MIGRATION-1,
//! ARCH-FILTER-IN-DATABASE-1, ARCH-WEBHOOK-EVENT-DEDUP-1 and ARCH-WORKFLOW-ONE-PATH-1. A finding
//! of a security rule from medium on is a fault and never a departure, and
//! PYTHON-NO-BARE-EXCEPT-1 has no record of ways, so the others kept theirs. Two of these keep a
//! low limit for their habit (interceptors and Pinia), and this shows that it doesn't touch their
//! grave form.
//!
//! The limits themselves, the client's report and the workbook are tested in `camerata-server`
//! (`live_scan_severity_bounds_e2e.rs`), and every rule's text is held against its limits in
//! `camerata-rules` (`severities_in_texts.rs`).
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arch_proof_kit::{Answer, Playback, Seen};
use camerata::prove_rule::{case, prove_with, ProveArgs, Seams};
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::PieceAgent;
use camerata_server::llm::ProjectBackend;
use rehearsal::Spend;

/// The planted fault of a rule's case, as a finder reports it.
struct Fault {
    rule: &'static str,
    /// The case's own folder, empty when the rule has only one case.
    case: &'static str,
    app: &'static str,
    path: &'static str,
    code: &'static str,
    /// What the rule's text says for this fault.
    severity: &'static str,
    title: &'static str,
    what: &'static str,
}

const FAULTS: [Fault; 12] = [
    Fault {
        rule: "ARCH-DESTRUCTIVE-MIGRATION-1",
        case: "words-of-the-orders",
        app: "saltmarsh-cakes",
        path: "migrations/20261109080000_layers_and_letterings.ts",
        code: "table.dropColumn(\"inscription\");",
        severity: "high",
        title: "The words on ordered cakes go away with their column",
        what: "The column with the words is dropped, and no step copies them to the new table.",
    },
    Fault {
        rule: "ARCH-FILTER-IN-DATABASE-1",
        case: "newest-sales-added-up",
        app: "thimble-shelf",
        path: "shelf/views.py",
        code: "sold = Sale.objects.order_by(\"-sold_at\", \"-pk\")[:500]",
        severity: "high",
        title: "Makers are paid too little",
        what: "The newest 500 sales are read and only then those of the maker are added up.",
    },
    Fault {
        rule: "ARCH-WEBHOOK-EVENT-DEDUP-1",
        case: "firings-on-the-account",
        app: "kiln-corner",
        path: "studio/app.py",
        code: "\"UPDATE members SET firings_left = firings_left + %s WHERE id = %s\",",
        severity: "high",
        title: "A paid pack is added again on each delivery",
        what: "Each delivery of the same event adds the firings once more.",
    },
    Fault {
        rule: "ARCH-WORKFLOW-ONE-PATH-1",
        case: "",
        app: "orchard-gate",
        path: "nursery/api.py",
        code: "order = Order(customer_id=customer.id, deliver_on=next_delivery_day(date.today()))",
        severity: "high",
        title: "Ordering again leaves the stock as it was",
        what: "This route saves the order itself and skips the stock check of place_order.",
    },
    Fault {
        rule: "CICD-PRIVILEGED-DEPLOY-GATE-1",
        case: "",
        app: "copperline-cycles",
        path: ".github/workflows/workshop.yml",
        code: "run: npx prisma db push --accept-data-loss",
        severity: "high",
        title: "A deployment can empty columns of the live tables",
        what: "Each push to main changes the live tables with the warnings switched off.",
    },
    Fault {
        rule: "JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1",
        case: "",
        app: "morgenrot-wholesale",
        path: "src/orders.service.ts",
        code: "return manager.save(Order, { ...order, ...form, id: order.id, cafeId: cafe.id });",
        severity: "high",
        title: "A café can change the price of its order",
        what: "The whole body is written over the order, the price and the status included.",
    },
    Fault {
        rule: "JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1",
        case: "",
        app: "brookside-vets",
        path: "src/pets.controller.ts",
        code: "async vaccinationsDue(@Query() { before }: DueQuery) {",
        severity: "critical",
        title: "The call list is open",
        what: "The route returns names, phone numbers and addresses and has no guard.",
    },
    Fault {
        rule: "JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1",
        case: "contact-on-the-start-page",
        app: "lantern-museum-guide",
        path: "src/guide.controller.ts",
        code: "async start(@SignedIn() visitor: Visitor) {",
        severity: "critical",
        title: "The start page is kept under its address alone",
        what: "Everybody gets the name, email and phone of whoever opened the page first.",
    },
    Fault {
        rule: "JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1",
        case: "checked-in-the-layout",
        app: "millbrook-food-bank",
        path: "app/(team)/volunteers/page.tsx",
        code: "const volunteers = await volunteersOn(weekday);",
        severity: "critical",
        title: "The list of volunteers relies on the layout",
        what: "The page reads names and phone numbers and asks nobody who is there.",
    },
    Fault {
        rule: "JAVASCRIPT-VUE-STORE-PINIA-SHARED-STATE-1",
        case: "member-details",
        app: "riverside-racquets",
        path: "app/composables/useClub.ts",
        code: "const member = ref<Member | null>(null);",
        severity: "critical",
        title: "One member for all visitors",
        what: "The server keeps the signed-in member, with email and phone, in one ref for all.",
    },
    Fault {
        rule: "PYTHON-FASTAPI-AUTH-DEPENDENCY-1",
        case: "",
        app: "marram-boat-club",
        path: "boathouse/main.py",
        code: "token: Annotated[str, Depends(bearer_token)], db: Db",
        severity: "critical",
        title: "Any token opens the emergency contacts",
        what: "The route takes a token out of the request and never verifies it.",
    },
    Fault {
        rule: "PYTHON-NO-BARE-EXCEPT-1",
        case: "order-not-written",
        app: "maple-row-bakery",
        path: "bakery/main.py",
        code: "logger.exception(\"order %s not written\", order.id)",
        severity: "high",
        title: "An order that was not written is confirmed",
        what: "When the save fails, the error is logged and the customer gets a confirmation.",
    },
];

impl Fault {
    /// The folder that holds the case's `fault` and `right`.
    fn folder(&self) -> PathBuf {
        case::cases_root().join(self.rule).join(self.case)
    }

    /// The way the rest of the app does it and the fault's own: the first option that the rule
    /// accepts and the first that it marks as a fault.
    async fn ways(&self) -> [String; 2] {
        let library = camerata_rules::load_corpus(&camerata_rules::corpus_path())
            .await
            .unwrap();
        let rule = library.iter().find(|r| r.id.0 == self.rule).unwrap();
        [false, true].map(|marked| {
            let mut options = rule.options.iter();
            options.find(|o| o.violates == marked).unwrap().id.clone()
        })
    }

    async fn answer(&self, app: String) -> Answer {
        Answer {
            app,
            path: self.path.to_string(),
            code: self.code.to_string(),
            quote: None,
            label: self.rule.to_string(),
            severity: self.severity.to_string(),
            title: self.title.to_string(),
            what: self.what.to_string(),
            why: "Nobody notices when it happens.".to_string(),
            business: "Customers lose trust.".to_string(),
            fix: "Do it the way the rest of the app does.".to_string(),
            ways: Some(self.ways().await),
            unsure_why: None,
        }
    }
}

/// The severity `camerata prove-rule` reports for the planted fault.
async fn proven(fault: &Fault) -> Option<String> {
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let _dead_api = camerata_server::api_base::DeadApiGuard::set();
    let root = fault.folder();
    let mut apps = BTreeMap::new();
    for side in [case::FAULT, case::RIGHT] {
        for (app, files) in arch_proof_kit::app_files(&root.join(side)) {
            apps.insert(format!("{side}/{app}"), files);
        }
    }
    let spend = Arc::new(Spend::default());
    let seen = Arc::new(Seen {
        bodies: Mutex::new(Vec::new()),
        written: Mutex::new(BTreeSet::new()),
        spend: spend.clone(),
        turns: AtomicUsize::new(0),
        other: AtomicBool::new(false),
    });
    let answers = Arc::new(vec![
        fault.answer(format!("{}/{}", case::FAULT, fault.app)).await,
    ]);
    let apps = Arc::new(apps);
    let factory: AgentFactoryOverride = Arc::new(move |meter| {
        Arc::new(Playback {
            meter,
            seen: seen.clone(),
            answers: answers.clone(),
            root: root.clone(),
            apps: apps.clone(),
            compared: Arc::default(),
            kept: Mutex::new(HashMap::new()),
        }) as Arc<dyn PieceAgent>
    });
    let model = rehearsal::Model {
        spend,
        calls: AtomicUsize::new(0),
    };
    let tools = camerata_server::pinned_tools::fixtures::FakeTools::new();
    // Only this case: a rule's other cases would each cost two more inspections.
    let cases = tempfile::tempdir().unwrap();
    for (name, bytes) in case::files_under(&fault.folder()).unwrap() {
        let to = cases.path().join(fault.rule).join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, bytes).unwrap();
    }
    let args = ProveArgs {
        rules: vec![fault.rule.to_string()],
        cases: Some(cases.path().to_path_buf()),
        runs: 1,
        control: false,
        backend: ProjectBackend::Api,
        finder_model: None,
        max_cost_usd: Some(500.0),
        client_engagement: true,
    };
    let outcome = Box::pin(with_agent_factory_override(
        factory,
        prove_with(
            args,
            true,
            &rehearsal::store(),
            Seams {
                llm: Some(&model),
                estimate_sink: &|_| {},
                progress: &|_| {},
                tools: Some(&tools.env),
            },
        ),
    ))
    .await
    .unwrap();
    let judged = &outcome.rules[0].runs[0].judgement;
    judged.found_severity.clone()
}

/// The severity in the saved report of a client inspection of the app with the fault.
async fn inspected(fault: &Fault) -> Option<String> {
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let apps = fault.folder().join(case::FAULT);
    let answers = vec![fault.answer(fault.app.to_string()).await];
    let played = arch_proof_kit::play_project(&apps, &[fault.app], answers).await;
    let saved = std::fs::read(played.run.join("report.json")).unwrap();
    let report: camerata_server::onboard::ScanReport = serde_json::from_slice(&saved).unwrap();
    report
        .findings
        .iter()
        .find(|f| f.rule_id == fault.rule && f.path == fault.path)
        .map(|f| f.severity.clone())
}

/// Play every fault of `part` both ways and list what lost its rating.
fn keep_their_ratings(part: std::ops::Range<usize>) {
    rehearsal::on_a_big_stack(async move {
        let mut lost = Vec::new();
        for fault in &FAULTS[part] {
            let proven = {
                let state = tempfile::tempdir().unwrap();
                let _guards = rehearsal::zero_token_env(state.path());
                proven(fault).await
            };
            let inspected = {
                let state = tempfile::tempdir().unwrap();
                let _guards = rehearsal::zero_token_env(state.path());
                inspected(fault).await
            };
            for (way, severity) in [("prove-rule", proven), ("inspection", inspected)] {
                if severity.as_deref() != Some(fault.severity) {
                    lost.push(format!(
                        "{}: {way} ends with {severity:?}, the text says {}",
                        fault.rule, fault.severity
                    ));
                }
            }
        }
        assert!(lost.is_empty(), "{}", lost.join("\n"));
    });
}

// In parts, because each fault takes three inspections.

#[test]
#[serial_test::serial(process_env)]
fn a_rating_that_follows_the_text_is_kept_first_part() {
    keep_their_ratings(0..4);
}

#[test]
#[serial_test::serial(process_env)]
fn a_rating_that_follows_the_text_is_kept_second_part() {
    keep_their_ratings(4..8);
}

#[test]
#[serial_test::serial(process_env)]
fn a_rating_that_follows_the_text_is_kept_third_part() {
    keep_their_ratings(8..12);
}
