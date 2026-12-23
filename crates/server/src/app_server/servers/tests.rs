use super::*;
use camerata_api_types::app_server::{Fields, Gap, Place, Shown, ThrownOut};

fn place(path: &str) -> Place {
    Place {
        path: path.into(),
        line: 1,
        end_line: 1,
    }
}

fn route(on: On, address: &str, path: &str) -> Entry {
    let none = Shown::Shown(Fields {
        names: Vec::new(),
        all: true,
    });
    Entry::Route(Route {
        method: Shown::Shown("GET".into()),
        address: Shown::Shown(address.into()),
        on,
        place: place(path),
        needs: none.clone(),
        gives: none,
    })
}

fn mount(address: &str, file: &str, path: &str) -> Entry {
    Entry::Mount(Mount {
        address: Shown::Shown(address.into()),
        file: Shown::Shown(file.into()),
        place: place(path),
    })
}

fn joined(lists: RepoLists) -> (Vec<String>, Option<&'static str>) {
    let repos = BTreeMap::from([("acme/api".to_string(), Saved::Read(lists))]);
    let mut all = servers(&repos);
    let Some(server) = all.pop() else {
        return (Vec::new(), None);
    };
    let answers = server.answers.iter().map(|a| a.address.clone()).collect();
    (answers, server.gap)
}

fn of(entries: Vec<Entry>) -> (Vec<String>, Option<&'static str>) {
    joined(RepoLists {
        entries,
        ..Default::default()
    })
}

#[test]
fn a_router_answers_under_every_prefix_it_is_put_under() {
    let (answers, gap) = of(vec![
        route(On::Server, "/health", "server.js"),
        route(On::Router, "/", "orders.js"),
        route(On::Router, "/{}", "orders.js"),
        mount("/orders", "orders.js", "api.js"),
        mount("/api", "api.js", "server.js"),
        mount("/v2", "api.js", "server.js"),
    ]);
    assert_eq!(gap, None);
    assert_eq!(
        answers,
        [
            "/health",
            "/api/orders",
            "/v2/orders",
            "/api/orders/{}",
            "/v2/orders/{}"
        ]
    );
}

#[test]
fn a_router_put_in_place_in_its_own_file_answers_there() {
    let (answers, gap) = of(vec![
        route(On::Router, "/{}", "server.js"),
        mount("/orders", "server.js", "server.js"),
    ]);
    assert_eq!((answers, gap), (vec!["/orders/{}".to_string()], None));
}

#[test]
fn an_address_that_already_holds_its_prefix_answers_as_written_too() {
    let (answers, _) = of(vec![
        route(On::Router, "/api/orders", "orders.js"),
        route(On::Router, "/apiary", "orders.js"),
        mount("/api", "orders.js", "server.js"),
    ]);
    assert_eq!(answers, ["/api/orders", "/api/api/orders", "/api/apiary"]);
}

#[test]
fn a_router_without_a_known_prefix_leaves_a_gap() {
    let (answers, gap) = of(vec![
        route(On::Server, "/health", "server.js"),
        route(On::Router, "/{}", "orders.js"),
    ]);
    assert_eq!((answers.len(), gap), (1, Some(NO_PREFIX)));
}

#[test]
fn routers_that_name_each_other_end_and_leave_a_gap() {
    let (_, gap) = of(vec![
        route(On::Router, "/{}", "a.js"),
        mount("/a", "a.js", "b.js"),
        mount("/b", "b.js", "a.js"),
    ]);
    assert_eq!(gap, Some(NO_PREFIX));
}

#[test]
fn whatever_the_server_does_not_show_leaves_a_gap() {
    let hidden = || Shown::NotShown {
        not_shown: "built in a loop".into(),
    };
    let whole = route(On::Server, "/orders", "server.js");
    let mut no_address = whole.clone();
    if let Entry::Route(r) = &mut no_address {
        r.address = hidden();
    }
    let mut no_file = mount("/api", "x.js", "server.js");
    if let Entry::Mount(m) = &mut no_file {
        m.file = hidden();
    }
    for entry in [no_address, no_file] {
        assert_eq!(of(vec![whole.clone(), entry]).1, Some(RUN_TIME));
    }

    let with = |thrown_out: Vec<ThrownOut>, gaps: Vec<Gap>| {
        joined(RepoLists {
            entries: vec![whole.clone()],
            thrown_out,
            gaps,
            ..Default::default()
        })
        .1
    };
    let thrown = |kind: &str, reason: &str| {
        vec![ThrownOut {
            kind: kind.into(),
            reason: reason.into(),
            count: 1,
        }]
    };
    assert_eq!(with(thrown("route", "x"), vec![]), Some(DID_NOT_FIT));
    assert_eq!(with(thrown("entry", "x"), vec![]), Some(DID_NOT_FIT));
    // A call says nothing about the server, and the part the file belongs to lists it itself.
    assert_eq!(with(thrown("call", "x"), vec![]), None);
    assert_eq!(with(thrown("route", OTHER_PART), vec![]), None);
    let gap = Gap {
        part: "part 2".into(),
        reason: "it was not reviewed".into(),
    };
    assert_eq!(with(vec![], vec![gap]), Some(NO_WHOLE_LIST));
}

#[test]
fn a_repository_that_answers_nothing_is_no_server_unless_its_list_has_a_gap() {
    assert_eq!(of(Vec::new()), (Vec::new(), None));
    let newer = Saved::Other(serde_json::json!({ "format": 2 }));
    let repos = BTreeMap::from([
        ("acme/api".to_string(), newer),
        ("acme/web".to_string(), Saved::Read(RepoLists::default())),
    ]);
    let all = servers(&repos);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].repo, all[0].gap), ("acme/api", Some(NO_WHOLE_LIST)));
}
