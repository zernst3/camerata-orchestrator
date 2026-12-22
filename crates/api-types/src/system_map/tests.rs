use std::fmt;

use serde_json::{json, Value};

use super::*;

mod ids;
mod opening;

const REPO: &str = "acme/shop";

fn web() -> Service {
    Service {
        id: ServiceId::derive(REPO, "apps/web"),
        repository: REPO.into(),
        name: "web".into(),
        root: "apps/web".into(),
        at: Some(CodeSpot::new("apps/web/package.json", 1)),
    }
}

fn part(kind: PartKind, name: &str, path: &str, line: u32) -> Part {
    let service = Some(web().id);
    Part {
        id: PartId::derive(&PartKey {
            kind: &kind,
            repository: REPO,
            home: "apps/web",
            system: None,
            name,
        }),
        kind,
        name: name.into(),
        repository: REPO.into(),
        service,
        system: None,
        at: CodeSpot::new(path, line),
        also_at: Vec::new(),
    }
}

fn checkout() -> Part {
    let path = "apps/web/app/api/checkout/route.ts";
    part(PartKind::Endpoint, "POST /api/checkout", path, 4)
}

fn stripe() -> Part {
    part(PartKind::OutsideService, "Stripe", "apps/web/lib/pay.ts", 2)
}

fn link(from: &Part, to: &Part, certainty: Certainty, line: u32) -> Link {
    Link {
        from: from.id.clone(),
        to: to.id.clone(),
        kind: LinkKind::Calls,
        certainty,
        at: CodeSpot::new("apps/web/lib/pay.ts", line),
        also_at: Vec::new(),
    }
}

fn at_run_time() -> NotDetermined {
    NotDetermined {
        service: Some(web().id),
        link_kind: Some(LinkKind::Calls),
        part: Some(checkout().id),
        at: Some(CodeSpot::new("apps/web/lib/stock.ts", 9)),
        count: 2,
        ..NotDetermined::new(REPO, NotDeterminedReason::AddressBuiltAtRunTime)
    }
}

fn shop() -> SystemMap {
    SystemMap::new(
        vec![web()],
        vec![stripe(), checkout()],
        vec![link(&checkout(), &stripe(), Certainty::Derived, 12)],
        vec![at_run_time()],
    )
    .expect("the sample holds together")
}

/// What an inspection saves: the two parts of this module as optional fields.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Inspection {
    repos: Vec<String>,
    #[serde(default)]
    system_map: Option<SystemMap>,
    #[serde(default)]
    architecture_review: Option<ArchitectureReview>,
}

#[test]
fn the_saved_form_is_pinned() {
    // Saved inspections hold this. A change here needs a default for what is already saved, and
    // the rules in the module say when it needs a new version.
    let service = "service-05f740f9cd511b91";
    let endpoint = "endpoint-35e99336c0dff4e5";
    let outside = "outside_service-a928761dc27c8166";
    let want = json!({
        "schema_version": 1,
        "id_version": 1,
        "looked_for": {
            "parts": [
                "screen", "endpoint", "job", "message", "store", "bucket", "outside_service"
            ],
            "links": ["calls", "reads", "writes", "sends", "handles"]
        },
        "services": [{
            "id": service, "repository": "acme/shop", "name": "web", "root": "apps/web",
            "at": { "path": "apps/web/package.json", "line": 1 }
        }],
        "parts": [
            {
                "id": endpoint, "kind": "endpoint", "name": "POST /api/checkout",
                "repository": "acme/shop", "service": service, "system": null,
                "at": { "path": "apps/web/app/api/checkout/route.ts", "line": 4 }
            },
            {
                "id": outside, "kind": "outside_service", "name": "Stripe",
                "repository": "acme/shop", "service": service, "system": null,
                "at": { "path": "apps/web/lib/pay.ts", "line": 2 }
            }
        ],
        "links": [{
            "from": endpoint, "to": outside, "kind": "calls", "certainty": "derived",
            "at": { "path": "apps/web/lib/pay.ts", "line": 12 }
        }],
        "not_determined": [{
            "repository": "acme/shop", "service": service,
            "reason": "address_built_at_run_time", "part_kind": null, "link_kind": "calls",
            "part": endpoint, "subject": null,
            "at": { "path": "apps/web/lib/stock.ts", "line": 9 }, "count": 2
        }]
    });
    assert_eq!(serde_json::to_value(shop()).unwrap(), want);
    assert_eq!(serde_json::from_value::<SystemMap>(want).unwrap(), shop());
}

#[test]
fn an_older_inspection_has_no_map_and_that_is_not_an_empty_map() {
    for saved in [
        json!({ "repos": ["acme/shop"] }),
        json!({ "repos": ["acme/shop"], "system_map": null, "architecture_review": null }),
    ] {
        let read: Inspection = serde_json::from_value(saved).unwrap();
        assert_eq!(read.system_map, None);
        assert_eq!(read.architecture_review, None);
    }
    let empty = SystemMap::new(vec![], vec![], vec![], vec![]).unwrap();
    let saved = serde_json::to_value(Inspection {
        repos: vec![],
        system_map: Some(empty.clone()),
        architecture_review: Some(ArchitectureReview::default()),
    })
    .unwrap();
    let read: Inspection = serde_json::from_value(saved).unwrap();
    assert_eq!(read.system_map, Some(empty));
    assert_eq!(
        read.architecture_review,
        Some(ArchitectureReview::default())
    );
}

#[test]
fn a_kind_this_build_does_not_know_is_kept_and_written_back() {
    let mut saved = serde_json::to_value(shop()).unwrap();
    saved["parts"][0]["kind"] = json!("cache");
    saved["links"][0]["kind"] = json!("subscribes");
    saved["links"][0]["certainty"] = json!("observed");
    saved["not_determined"][0]["reason"] = json!("signed_address");
    let read: SystemMap = serde_json::from_value(saved.clone()).unwrap();
    assert!(matches!(&read.parts[0].kind, PartKind::Unknown(w) if w.as_str() == "cache"));
    assert_eq!(read.links[0].kind.to_string(), "subscribes");
    assert_eq!(serde_json::to_value(&read).unwrap(), saved);
}

#[test]
fn every_known_word_reads_back_as_itself_and_no_two_are_the_same() {
    fn round<T>(known: &[T])
    where
        T: Clone + PartialEq + fmt::Debug + From<String> + Into<String>,
    {
        let words: BTreeSet<String> = known.iter().cloned().map(Into::into).collect();
        assert_eq!(words.len(), known.len());
        for word in known {
            let text: String = word.clone().into();
            assert_eq!(T::from(text), *word);
        }
    }
    round(PartKind::KNOWN);
    round(LinkKind::KNOWN);
    round(Certainty::KNOWN);
    round(NotDeterminedReason::KNOWN);
    round(NotFollowedReason::KNOWN);
}

#[test]
fn a_map_from_a_newer_build_opens_and_never_reads_as_complete() {
    let mut saved = serde_json::to_value(shop()).unwrap();
    saved["schema_version"] = json!(SCHEMA_VERSION + 1);
    saved["not_determined"] = json!([]);
    saved["not_looked_at"] = json!(["a field this build does not know"]);
    let read: SystemMap = serde_json::from_value(saved).unwrap();
    assert!(read.is_from_a_newer_build());
    assert_eq!(read.not_determined.len(), 1);
    let entry = &read.not_determined[0];
    assert_eq!(entry.reason, NotDeterminedReason::NewerVersion);
    assert_eq!(entry.repository, REPO);
    // Saved and read again it is still said once.
    let again: SystemMap = serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
    assert_eq!(again, read);
}

#[test]
fn the_same_parts_in_any_order_give_the_same_bytes() {
    let tables: Vec<Part> = (1..=6)
        .map(|n| part(PartKind::Store, &format!("public.t{n}"), "db/a.sql", n))
        .collect();
    let mut links: Vec<Link> = tables
        .iter()
        .flat_map(|t| [3, 1, 2].map(|line| link(&checkout(), t, Certainty::Exact, line)))
        .collect();
    let mut parts = tables;
    parts.push(checkout());
    let mut gaps = vec![
        at_run_time(),
        NotDetermined::new(REPO, NotDeterminedReason::LimitReached),
    ];
    let bytes = |p: &[Part], l: &[Link], n: &[NotDetermined]| {
        let map = SystemMap::new(vec![web()], p.to_vec(), l.to_vec(), n.to_vec()).unwrap();
        serde_json::to_string(&map).unwrap()
    };
    let first = bytes(&parts, &links, &gaps);
    parts.reverse();
    links.reverse();
    gaps.reverse();
    assert_eq!(bytes(&parts, &links, &gaps), first);
    links.rotate_left(5);
    parts.rotate_left(2);
    assert_eq!(bytes(&parts, &links, &gaps), first);
}

#[test]
fn one_link_for_two_parts_and_a_kind_names_every_place_and_an_exact_one_first() {
    let (a, b) = (checkout(), stripe());
    let mut reads = link(&a, &b, Certainty::Exact, 7);
    reads.kind = LinkKind::Reads;
    let map = SystemMap::new(
        vec![web()],
        vec![a.clone(), b.clone()],
        vec![
            link(&a, &b, Certainty::Derived, 3),
            link(&a, &b, Certainty::Exact, 9),
            link(&a, &b, Certainty::Derived, 9),
            link(&a, &b, Certainty::Exact, 12),
            reads,
        ],
        vec![],
    )
    .unwrap();
    assert_eq!(map.links.len(), 2);
    let calls = &map.links[0];
    assert_eq!((&calls.certainty, calls.at.line), (&Certainty::Exact, 9));
    let others: Vec<u32> = calls.also_at.iter().map(|s| s.line).collect();
    assert_eq!(others, [3, 12]);
    // Merging what was merged changes nothing.
    let again = SystemMap::new(
        map.services.clone(),
        map.parts.clone(),
        map.links.clone(),
        vec![],
    );
    assert_eq!(again.unwrap(), map);
}

#[test]
fn a_map_that_does_not_hold_together_is_refused() {
    let (a, b) = (checkout(), stripe());
    let try_parts = |parts: Vec<Part>, links: Vec<Link>| {
        SystemMap::new(vec![web()], parts, links, vec![]).unwrap_err()
    };
    let mut other = a.clone();
    other.name = "GET /api/checkout".into();
    let twice = try_parts(vec![a.clone(), other], vec![]);
    assert_eq!(twice, MapFault::PartTwice(a.id.clone()));
    let gone = try_parts(vec![a.clone()], vec![link(&a, &b, Certainty::Exact, 1)]);
    assert_eq!(gone, MapFault::NoSuchPart(b.id.clone()));
    let no_line = try_parts(vec![part(PartKind::Screen, "/", "a.tsx", 0)], vec![]);
    assert_eq!(no_line, MapFault::Zero);
    let no_name = try_parts(vec![part(PartKind::Screen, " ", "a.tsx", 1)], vec![]);
    assert_eq!(no_name, MapFault::NoName);
    let outside = SystemMap::new(vec![], vec![a.clone()], vec![], vec![]).unwrap_err();
    assert_eq!(outside, MapFault::NoSuchService(web().id));
    let services = SystemMap::new(vec![web(), web()], vec![], vec![], vec![]).unwrap_err();
    assert_eq!(services, MapFault::ServiceTwice(web().id));
    let mut elsewhere = a.clone();
    elsewhere.repository = "acme/api".into();
    let apart = try_parts(vec![elsewhere], vec![]);
    assert_eq!(apart, MapFault::OtherRepository(a.id.clone()));
    let mut gap = at_run_time();
    let refused = |gap: &NotDetermined| {
        SystemMap::new(vec![web()], vec![a.clone()], vec![], vec![gap.clone()]).unwrap_err()
    };
    gap.count = 0;
    assert_eq!(refused(&gap), MapFault::Zero);
    gap = at_run_time();
    gap.part = Some(b.id.clone());
    assert_eq!(refused(&gap), MapFault::NoSuchPart(b.id));
}

#[test]
fn a_folder_of_a_machine_never_enters_the_map() {
    let folders = [
        "/srv/shop/a.ts",
        " /srv/shop/a.ts",
        "//files/shop/a.ts",
        "C:/shop/a.ts",
        "file:///srv/shop/a.ts",
        "file:/srv/shop/a.ts",
        "vscode-remote://ssh/srv/a.ts",
        "~/a.ts",
        "../a.ts",
        "a/../../b.ts",
        "a\\b.ts",
    ];
    let fault = |map: Result<SystemMap, MapFault>| map.expect_err("it is refused");
    for path in folders.into_iter().chain([""]) {
        let parts = vec![part(PartKind::Screen, "/", path, 1)];
        let refused = fault(SystemMap::new(vec![web()], parts, vec![], vec![]));
        assert_eq!(refused, MapFault::PathOutside, "{path}");
        let mut second = checkout();
        second.also_at = vec![CodeSpot::new(path, 1)];
        // The places of one part are put in order first, and all of them are looked at.
        let refused = fault(SystemMap::new(vec![web()], vec![second], vec![], vec![]));
        assert_eq!(refused, MapFault::PathOutside, "{path}");
        let step = FlowStep {
            part: checkout().id,
            at: Some(CodeSpot::new(path, 1)),
            problem_ids: vec![],
        };
        let review = ArchitectureReview::new(&shop(), vec![flow(vec![step])], vec![], vec![]);
        assert_eq!(review, Err(MapFault::PathOutside), "{path}");
    }
    for root in folders {
        let service = Service {
            root: root.into(),
            ..web()
        };
        let refused = fault(SystemMap::new(vec![service], vec![], vec![], vec![]));
        assert_eq!(refused, MapFault::PathOutside, "{root}");
    }
    let whole_repository = Service {
        root: String::new(),
        ..web()
    };
    let fine = ["app/[...slug]/page.tsx", "app/(shop)/a:b.ts", "a/~old/b.ts"]
        .map(|path| part(PartKind::Screen, path, path, 1));
    assert!(SystemMap::new(vec![whole_repository], fine.to_vec(), vec![], vec![]).is_ok());
}

#[test]
fn one_file_has_one_path() {
    for path in ["src/a.ts", "./src/a.ts", "src//a.ts", "src/./a.ts"] {
        assert_eq!(CodeSpot::new(path, 1).path, "src/a.ts");
    }
}

#[test]
fn the_total_counts_places_and_not_entries() {
    let mut map = shop();
    map.not_determined
        .push(NotDetermined::new(REPO, NotDeterminedReason::FileNotRead));
    assert_eq!(map.not_determined_total(), 3);
    map.not_determined[0].count = u32::MAX;
    map.not_determined[1].count = u32::MAX;
    assert_eq!(map.not_determined_total(), 2 * u64::from(u32::MAX));
}

#[test]
fn an_entry_saved_with_only_what_it_needs_is_read() {
    let map: SystemMap = serde_json::from_value(json!({
        "schema_version": 1,
        "looked_for": LookedFor::everything(),
        "not_determined": [{ "repository": "acme/shop", "reason": "limit_reached" }]
    }))
    .unwrap();
    let limit = NotDetermined::new(REPO, NotDeterminedReason::LimitReached);
    assert_eq!(map.not_determined, [limit]);
}

fn flow(steps: Vec<FlowStep>) -> Flow {
    Flow {
        id: FlowId::derive(REPO, Some(&web().id), "Checkout"),
        name: "Checkout".into(),
        repository: REPO.into(),
        service: Some(web().id),
        why: "This is how the shop is paid.".into(),
        steps,
        problem_ids: vec![lost()],
    }
}

fn lost() -> ProblemId {
    ProblemId::from_site_key("acme/shop\u{0}a.ts\u{0}00ff\u{0}0")
}

fn review() -> ArchitectureReview {
    let steps = vec![
        FlowStep {
            part: checkout().id,
            at: None,
            problem_ids: vec![lost()],
        },
        FlowStep {
            part: stripe().id,
            at: Some(CodeSpot::new("apps/web/lib/pay.ts", 12)),
            problem_ids: vec![],
        },
    ];
    let refund = NotFollowed {
        name: Some("Refund".into()),
        repository: REPO.into(),
        service: None,
        reason: NotFollowedReason::SpendLimit,
    };
    ArchitectureReview::new(&shop(), vec![flow(steps)], vec![lost()], vec![refund])
        .expect("the sample holds together")
}

#[test]
fn a_review_reads_back_and_points_to_parts_and_problems() {
    let saved: Value = serde_json::to_value(review()).unwrap();
    assert_eq!(saved["schema_version"], REVIEW_SCHEMA_VERSION);
    assert_eq!(saved["id_version"], shop().id_version);
    assert_eq!(saved["not_followed"][0]["reason"], "spend_limit");
    let read: ArchitectureReview = serde_json::from_value(saved).unwrap();
    assert_eq!(read, review());
}

#[test]
fn a_review_that_does_not_fit_its_map_is_refused() {
    let step = |part: PartId| FlowStep {
        part,
        at: None,
        problem_ids: vec![],
    };
    let refused = |flows: Vec<Flow>, not_followed: Vec<NotFollowed>| {
        ArchitectureReview::new(&shop(), flows, vec![], not_followed).unwrap_err()
    };
    let gone = part(PartKind::Screen, "/gone", "a.tsx", 1).id;
    assert_eq!(
        refused(vec![flow(vec![step(gone.clone())])], vec![]),
        MapFault::NoSuchPart(gone)
    );
    let elsewhere = ServiceId::derive(REPO, "apps/api");
    let mut other = flow(vec![step(checkout().id)]);
    other.service = Some(elsewhere.clone());
    assert_eq!(
        refused(vec![other], vec![]),
        MapFault::NoSuchService(elsewhere)
    );
    let mut blank = flow(vec![]);
    blank.name = " ".into();
    assert_eq!(refused(vec![blank], vec![]), MapFault::NoName);
}
