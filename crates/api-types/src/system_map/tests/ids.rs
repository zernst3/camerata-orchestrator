//! One test for each line of the table in the module `ids`.

use super::*;

/// A part of `kind` as a reader of the code gives it.
struct Seen<'a> {
    kind: PartKind,
    /// The folder it is made in.
    home: &'a str,
    system: Option<&'a str>,
    name: &'a str,
    service: Option<&'a str>,
    at: (&'a str, u32),
}

fn seen(kind: PartKind, name: &'static str) -> Seen<'static> {
    Seen {
        kind,
        home: "",
        system: None,
        name,
        service: Some("apps/web"),
        at: ("apps/web/a.ts", 1),
    }
}

fn service(root: &str) -> Service {
    Service {
        id: ServiceId::derive(REPO, root),
        repository: REPO.into(),
        name: root.into(),
        root: root.into(),
        at: None,
    }
}

fn made(seen: &Seen<'_>) -> Part {
    let id = PartId::derive(&PartKey {
        kind: &seen.kind,
        repository: REPO,
        home: seen.home,
        system: seen.system,
        name: seen.name,
    });
    Part {
        id,
        kind: seen.kind.clone(),
        name: seen.name.into(),
        repository: REPO.into(),
        service: seen.service.map(|root| ServiceId::derive(REPO, root)),
        system: seen.system.map(Into::into),
        at: CodeSpot::new(seen.at.0, seen.at.1),
        also_at: Vec::new(),
    }
}

fn map(all: &[Seen<'_>]) -> SystemMap {
    let services = vec![service("apps/web"), service("worker")];
    let parts = all.iter().map(made).collect();
    SystemMap::new(services, parts, vec![], vec![]).expect("the map holds together")
}

#[test]
fn it_stays_when_the_code_moves() {
    for kind in PartKind::KNOWN {
        let before = made(&seen(kind.clone(), "orders"));
        let mut moved = seen(kind.clone(), "orders");
        moved.at = ("apps/web/server/b.ts", 90);
        assert_eq!(made(&moved).id, before.id, "{kind}");
    }
}

#[test]
fn it_stays_when_a_second_service_starts_to_use_the_part() {
    for kind in [
        PartKind::Store,
        PartKind::Bucket,
        PartKind::Message,
        PartKind::OutsideService,
    ] {
        let one = map(&[seen(kind.clone(), "orders")]);
        let mut second = seen(kind.clone(), "orders");
        second.service = Some("worker");
        second.at = ("worker/tasks.ts", 3);
        let two = map(&[seen(kind.clone(), "orders"), second]);
        assert_eq!(
            one.parts[0].service,
            Some(ServiceId::derive(REPO, "apps/web"))
        );
        assert_eq!(two.parts.len(), 1, "{kind}");
        assert_eq!(two.parts[0].service, None);
        assert_eq!(two.parts[0].id, one.parts[0].id, "{kind}");
    }
}

#[test]
fn it_stays_when_a_second_place_makes_the_part_and_both_places_are_named() {
    let health = |path| Seen {
        home: "apps/web",
        at: (path, 4),
        ..seen(PartKind::Endpoint, "GET /health")
    };
    let one = map(&[health("apps/web/server.ts")]);
    let two = map(&[health("apps/web/server.ts"), health("apps/web/metrics.ts")]);
    assert_eq!(two.parts.len(), 1);
    assert_eq!(two.parts[0].id, one.parts[0].id);
    assert_eq!(two.parts[0].at, CodeSpot::new("apps/web/metrics.ts", 4));
    assert_eq!(
        two.parts[0].also_at,
        [CodeSpot::new("apps/web/server.ts", 4)]
    );
    // What was joined once stays as it is.
    let again = SystemMap::new(two.services.clone(), two.parts.clone(), vec![], vec![]);
    assert_eq!(again.unwrap(), two);
}

#[test]
fn it_stays_whatever_the_order_the_parts_are_found_in() {
    let mut all = Vec::new();
    for (path, root) in [("b.ts", "worker"), ("a.ts", "apps/web"), ("c.ts", "worker")] {
        for name in ["orders", "carts"] {
            all.push(Seen {
                service: Some(root),
                at: (path, 1),
                ..seen(PartKind::Store, name)
            });
        }
    }
    let first = serde_json::to_string(&map(&all)).unwrap();
    for _ in 0..all.len() {
        all.rotate_left(1);
        assert_eq!(serde_json::to_string(&map(&all)).unwrap(), first);
        all.reverse();
        assert_eq!(serde_json::to_string(&map(&all)).unwrap(), first);
        all.reverse();
    }
}

#[test]
fn it_stays_when_a_service_is_added_or_gets_another_name() {
    let orders = made(&seen(PartKind::Endpoint, "GET /orders"));
    let before = SystemMap::new(vec![web()], vec![orders.clone()], vec![], vec![]).unwrap();
    let renamed = Service {
        name: "storefront".into(),
        ..web()
    };
    let services = vec![service("worker"), renamed];
    let after = SystemMap::new(services, vec![orders], vec![], vec![]).unwrap();
    assert_eq!(before.parts[0].id, after.parts[0].id);
    assert_eq!(before.services[0].id, after.services[0].id);
}

#[test]
fn it_changes_with_the_name_the_kind_the_system_and_the_repository() {
    let id = |kind: &PartKind, repository, system, name| {
        PartId::derive(&PartKey {
            kind,
            repository,
            home: "",
            system,
            name,
        })
    };
    let supabase = Some("Supabase");
    let all = [
        id(&PartKind::Store, REPO, supabase, "events"),
        id(&PartKind::Store, REPO, supabase, "event"),
        id(&PartKind::Bucket, REPO, supabase, "events"),
        id(&PartKind::Store, REPO, Some("ClickHouse"), "events"),
        id(&PartKind::Store, REPO, None, "events"),
        id(&PartKind::Store, "acme/api", supabase, "events"),
        // The fields do not run into each other.
        id(&PartKind::Store, REPO, Some("Supabasee"), "vents"),
    ];
    let different: BTreeSet<&PartId> = all.iter().collect();
    assert_eq!(different.len(), all.len());
    // Both are in one map, each with its place.
    let events = |system| Seen {
        system: Some(system),
        ..seen(PartKind::Store, "events")
    };
    assert_eq!(
        map(&[events("Supabase"), events("ClickHouse")]).parts.len(),
        2
    );
}

#[test]
fn it_changes_with_the_folder_the_part_is_made_in() {
    let made_in = |kind: PartKind, home| Seen {
        home,
        ..seen(kind, "orders")
    };
    for kind in [
        PartKind::Screen,
        PartKind::Endpoint,
        PartKind::Job,
        PartKind::Store,
        PartKind::Bucket,
    ] {
        // Two databases with a table `orders` are two tables.
        let two = map(&[made_in(kind.clone(), "apps/web"), made_in(kind, "worker")]);
        assert_eq!(two.parts.len(), 2);
    }
    for kind in [PartKind::Message, PartKind::OutsideService] {
        let one = map(&[made_in(kind.clone(), "apps/web"), made_in(kind, "worker")]);
        assert_eq!(one.parts.len(), 1);
    }
    assert_ne!(
        ServiceId::derive(REPO, "web"),
        ServiceId::derive(REPO, "apps/web")
    );
    assert_ne!(
        ServiceId::derive("acme/a", "b"),
        ServiceId::derive("acme/", "ab")
    );
}
