use camerata_api_types::app_server::{
    Base, Call, ComparedWith, Fields, Gap, NotConfirmed, On, Route, SecondLook, Shown, ThrownOut,
};

use super::*;

const CALL: &str = "export const remind = () => api.post(`/api/orders/${id}/remind`);";

fn row(title: &str) -> Finding {
    let mut f = Finding {
        repo: "acme/app".to_string(),
        path: "src/api.ts".to_string(),
        line: 7,
        rule_id: RULE.to_string(),
        severity: "high".to_string(),
        snippet: CALL.to_string(),
        detail: format!(
            "{title}{HEADLINE_SEP}The app calls `POST /api/orders/{{}}/remind`. The server in \
             acme/app has no such address."
        ),
        fix_specific: Some("Make the two sides agree.".to_string()),
        ..Finding::default()
    };
    f.captures
        .insert(FINDER_PIECE_CAPTURE.to_string(), PIECE.to_string());
    f
}

const SAYS: &str = "The app calls an address the server does not have";

#[test]
fn only_the_rows_that_the_comparison_made_are_asked_about() {
    let of = |rule: &str, piece: Option<&str>| {
        let mut f = row(SAYS);
        f.rule_id = rule.to_string();
        f.captures.clear();
        let piece = piece.map(|p| (FINDER_PIECE_CAPTURE.to_string(), p.to_string()));
        f.captures.extend(piece);
        is_of_the_comparison(&f)
    };
    assert!(of(RULE, Some("compare")));
    assert!(of(RULE, Some("compare^0123456^")));
    assert!(!of(RULE, Some("acme/app#1:abcd1234")));
    assert!(!of(RULE, None));
    assert!(!of("ARCH-OTHER-1", Some("compare")));
}

#[test]
fn a_changed_file_says_whether_the_call_still_stands_there() {
    let f = row(SAYS);
    let line_of = |text: &str| {
        let changed = [(f.path.clone(), text.to_string())];
        match where_it_stands(&f, &changed, true) {
            Stands::At(f) => Some((f.line, f.snippet)),
            stands => {
                // Its own file doesn't say that the call is gone.
                assert_eq!(stands, Stands::NotShown(f.clone()));
                None
            }
        }
    };
    let at = |line: usize, code: &str| Some((line, code.to_string()));
    let moved = format!("\n\n  {CALL}\n");
    assert_eq!(line_of(&moved), at(3, CALL), "moved and indented");
    // The nearest one when the quoted line stands there twice.
    let twice = format!("{CALL}\n\n\n\n\n\n\n\n{CALL}\n");
    assert_eq!(line_of(&twice), at(9, CALL));
    let anew = "api.post(\n  `/api/orders/${order.id}/remind`,\n);\n";
    assert_eq!(line_of(anew), at(2, "`/api/orders/${order.id}/remind`,"));
    for not_shown in [
        "",
        "export const remind = () => api.post(paths.remind);\n",
        "export const list = () => api.get(\"/api/orders\");\n",
        "const reminder = 1; // remind them\n",
        "api.post(\"/api/reminders\");\n",
    ] {
        assert_eq!(line_of(not_shown), None, "{not_shown}");
    }
}

/// A row that stands where the app reads a name is looked for by the name. The call can be in another
/// file, and an address on the line can be another one.
#[test]
fn a_row_where_a_name_is_read_is_looked_for_by_the_name() {
    let of = |line: &str| {
        let mut f = row("The app reads what the server does not send");
        f.snippet = line.to_string();
        f.detail = f.detail.replace(
            ". The server in acme/app has no such address.",
            " and reads `customer.due_on`, `total` from the answer. The answer of the server in \
             acme/app (`src/server.js`, line 1) does not hold it. The call is in `src/calls.ts`, \
             line 3.",
        );
        f
    };
    let stands = |f: &Finding, text: &str| {
        let changed = [(f.path.clone(), text.to_string())];
        where_it_stands(f, &changed, true)
    };
    let at = |f: &Finding, text: &str| match stands(f, text) {
        Stands::At(f) => f.line,
        other => panic!("{other:?}"),
    };
    let own = of("show(order.customer.due_on);");
    assert_eq!(at(&own, "\nshow(\n  order.customer.due_on,\n);\n"), 3);
    assert_eq!(at(&own, "// remind\nlink(\"/remind\");\nsum(total);\n"), 3);
    for without in [
        "show(order.customer.name);\n",
        "link(\"/remind\", due_once);\n",
        "",
    ] {
        assert_eq!(stands(&own, without), Stands::Gone, "{without}");
    }
    // The line of the call, which reads the name too.
    let call = of("api.post(`/api/orders/${id}/remind`).then(({ total }) => total);");
    assert_eq!(
        at(
            &call,
            "sum(total);\napi.post(`/api/orders/${id}/remind`);\n"
        ),
        2
    );
    assert_eq!(
        stands(&call, "sum(total);\n"),
        Stands::NotShown(call.clone())
    );
}

/// A file that is gone was perhaps renamed. Only the quoted line says where the call is now: the
/// server names the same address.
#[test]
fn a_call_is_found_again_in_a_renamed_file() {
    let f = row(SAYS);
    let server = "app.post(\"/api/orders/:id/remind\", remind);\n";
    let file = |path: &str, text: &str| (path.to_string(), text.to_string());
    let changed = [
        file("server.js", server),
        file("src/calls.ts", &format!("\n{CALL}\n")),
    ];
    let Stands::At(found) = where_it_stands(&f, &changed, false) else {
        panic!("the quoted line is there");
    };
    assert_eq!((found.path.as_str(), found.line), ("src/calls.ts", 2));
    assert_eq!(where_it_stands(&f, &changed[..1], false), Stands::Gone);
}

/// Every title that the comparison gives has one that asks, and asking twice changes nothing.
#[test]
fn a_question_claims_nothing_and_stays_as_it_is() {
    for title in [
        SAYS,
        "The app calls the server with a method it does not answer",
        "The app leaves out what the server asks for",
        "The app reads what the server does not send",
        "The app and the server do not agree where a name stands",
        "The app and the server may write a name differently",
        "A title that somebody else wrote",
    ] {
        let asked = as_question(row(title));
        let (now, said) = title_and_explanation(&asked);
        assert!(now.contains(" may "), "{now}");
        assert!(said.starts_with(FOUND_THEN) && said.ends_with(NOT_AGAIN));
        assert!(said.contains("has no such address."), "{said}");
        assert!(asked.needs_review && crate::ai_audit::is_held_row(&asked));
        assert_eq!(asked.severity, "high");
        assert_eq!(as_question(asked.clone()), asked);
    }
}

#[test]
fn a_difference_that_the_rescan_finds_itself_is_not_asked_about() {
    let asked = as_question(row(SAYS));
    let is_found = |now: Finding| is_found_again(&asked, &[now]);
    assert!(is_found(row(SAYS)));
    let mut elsewhere = row(SAYS);
    elsewhere.line = 9;
    assert!(!is_found(elsewhere));
    assert!(!is_found(row(
        "The app leaves out what the server asks for"
    )));
}

/// A call of `src/api.ts` or, with a base that is not given, an address of the server.
fn entry(base: Option<Base>, line: usize, method: &str, address: &str) -> Entry {
    let shown = |text: &str| Shown::Shown(text.to_string());
    let none = || {
        Shown::Shown(Fields {
            names: Vec::new(),
            all: true,
        })
    };
    let place = |path: &str| Place {
        path: path.to_string(),
        line,
        end_line: line,
    };
    let (method, address) = (shown(method), shown(address));
    match base {
        Some(base) => Entry::Call(Call {
            method,
            address,
            base,
            place: place("src/api.ts"),
            sends: none(),
            reads: none(),
        }),
        None => Entry::Route(Route {
            method,
            address,
            on: On::Server,
            place: place("src/server.js"),
            needs: none(),
            gives: none(),
        }),
    }
}

/// These lists, compared.
fn compared(entries: Vec<Entry>) -> AppServer {
    let lists = RepoLists {
        entries,
        ..RepoLists::default()
    };
    let repos = [("acme/app".to_string(), Saved::Read(lists))].into();
    let comparison = Some(Saved::Read(pair::compare(&repos)));
    AppServer { repos, comparison }
}

fn is_settled(now: &AppServer) -> bool {
    Compared::of(now).is_some_and(|now| now.has_settled(&row(SAYS)))
}

const REMIND: &str = "/api/orders/{}/remind";

#[test]
fn a_call_that_was_compared_and_fits_is_settled() {
    let own = || Some(Base::SameOrigin);
    let server = entry(None, 1, "POST", REMIND);
    let is_settled_with = |calls: Vec<Entry>| {
        let entries = calls.into_iter().chain([server.clone()]).collect();
        is_settled(&compared(entries))
    };
    assert!(is_settled_with(vec![entry(own(), 7, "POST", REMIND)]));
    // The list of the file doesn't have the call.
    assert!(!is_settled_with(vec![]));
    assert!(!is_settled_with(vec![entry(own(), 7, "PUT", REMIND)]));
    assert!(!is_settled_with(vec![entry(
        own(),
        7,
        "POST",
        "/api/orders"
    )]));
    // Nothing was compared at all.
    let mut lists = compared(vec![entry(own(), 7, "POST", REMIND), server.clone()]);
    lists.comparison = None;
    assert!(!is_settled(&lists));
}

/// The file of the row shows neither its line nor the address. The list of the file says where the call
/// is, or that it is gone when the list is whole and none of its calls can be the one.
#[test]
fn the_list_of_its_file_says_whether_a_call_that_it_does_not_show_is_gone() {
    let own = || Some(Base::SameOrigin);
    let files = [("src/api.ts".to_string(), "a\n  b\nc\nd\n".to_string())];
    let line_of = |now: &AppServer| {
        let now = Compared::of(now).unwrap();
        let found = now.in_its_list(row(SAYS), &files);
        found.map(|f| (f.line, f.snippet))
    };
    let server = || entry(None, 1, "GET", "/api/orders");
    let other = || entry(own(), 1, "GET", "/api/orders");
    let is = |line: usize, code: &str| Some((line, code.to_string()));
    let twice = [2, 4].map(|line| entry(own(), line, "POST", REMIND));
    let listed = compared([server()].into_iter().chain(twice).collect());
    assert_eq!(line_of(&listed), is(4, "d"), "the nearest one");
    let as_it_was = is(7, CALL);

    // One of the calls can be it.
    let mut hidden = entry(own(), 2, "POST", REMIND);
    if let Entry::Call(call) = &mut hidden {
        let not_shown = "it is put together".to_string();
        call.address = Shown::NotShown { not_shown };
    }
    assert_eq!(line_of(&compared(vec![server(), hidden])), as_it_was);

    let whole = compared(vec![server(), other()]);
    assert_eq!(line_of(&whole), None);
    let with = |change: &dyn Fn(&mut RepoLists)| {
        let mut now = whole.clone();
        let Some(Saved::Read(list)) = now.repos.get_mut("acme/app") else {
            unreachable!()
        };
        change(list);
        line_of(&now)
    };
    let gap = |part: &str, reason: &str| Gap {
        part: part.to_string(),
        reason: reason.to_string(),
        only_calls: false,
    };
    let thrown_out = |kind: &str, reason: &str| ThrownOut {
        kind: kind.to_string(),
        reason: reason.to_string(),
        count: 1,
    };
    let unread = "3 files were not listed: unchanged since the last inspection";
    assert_eq!(
        with(&|list| {
            list.gaps.push(gap("the whole repository", unread));
            list.thrown_out.push(thrown_out("route", "it does not fit"));
            list.thrown_out
                .push(thrown_out("call", entries::OTHER_PART));
        }),
        None
    );
    for (part, reason) in [
        ("the whole repository", "it was not reviewed"),
        ("src", "1 of its files were not read in full"),
    ] {
        let left = with(&|list| list.gaps.push(gap(part, reason)));
        assert_eq!(left, as_it_was, "{reason}");
    }
    let left = with(&|list| list.thrown_out.push(thrown_out("call", "it does not fit")));
    assert_eq!(left, as_it_was);
}

/// The lists say that it differs. Until a reviewer confirmed that, no row says it.
#[test]
fn a_difference_that_nobody_confirmed_settles_nothing() {
    let call = entry(Some(Base::SameOrigin), 7, "POST", REMIND);
    let mut lists = compared(vec![call, entry(None, 1, "GET", REMIND)]);
    let Some(Saved::Read(done)) = &mut lists.comparison else {
        unreachable!()
    };
    assert_eq!(done.differences.len(), 1);
    assert_eq!(
        (done.not_compared.len(), done.fields_not_compared.len()),
        (0, 0)
    );
    let mut unconfirmed = lists.clone();
    assert!(!is_settled(&unconfirmed));

    let Some(Saved::Read(done)) = &mut unconfirmed.comparison else {
        unreachable!()
    };
    let difference = done.differences.remove(0);
    let why = "nobody read it again".to_string();
    done.second_look = Some(SecondLook {
        not_confirmed: vec![NotConfirmed { difference, why }],
        ..SecondLook::default()
    });
    assert!(!is_settled(&unconfirmed));
}

/// The app calls its own server by the public name, and only the app's file was read again. The
/// comparison counts that call as one to somebody else and lists it nowhere.
#[test]
fn a_call_that_went_outside_the_lists_is_not_settled() {
    let host = || Some(Base::Host("https://api.example.com".to_string()));
    let lists = compared(vec![entry(host(), 7, "POST", REMIND)]);
    let done = lists.comparison.as_ref().and_then(Saved::read).unwrap();
    assert_eq!((done.outside, done.not_compared.len()), (1, 0));
    assert!(!is_settled(&lists));
}

/// Two servers have the address. The app reaches them by a setting, and the calls show which one is
/// meant. Only the server that the row names settles the row.
#[test]
fn only_the_server_that_the_row_names_settles_it() {
    let setting = || Some(Base::Setting("API_URL".to_string()));
    let others = ["/api/customers", "/api/invoices", "/api/payments"];
    let calls = others.iter().map(|a| entry(setting(), 1, "GET", a));
    let calls = calls.chain([entry(setting(), 7, "POST", REMIND)]);
    let routes = others.iter().map(|a| entry(None, 1, "GET", a));
    let routes = routes.chain([entry(None, 9, "POST", REMIND)]);
    let of = |entries: Vec<Entry>| {
        let lists = RepoLists {
            entries,
            ..RepoLists::default()
        };
        Saved::Read(lists)
    };
    let repos = [
        ("acme/app".to_string(), of(calls.collect())),
        ("acme/lib".to_string(), of(routes.collect())),
    ];
    let repos = repos.into();
    let comparison = Some(Saved::Read(pair::compare(&repos)));
    let now = AppServer { repos, comparison };
    let now = Compared::of(&now).unwrap();

    // `row` has no closest address, so only its text names the server.
    let names_app = row(SAYS);
    assert!(!now.has_settled(&names_app));
    let mut names_lib = names_app.clone();
    names_lib.detail = names_app
        .detail
        .replace("server in acme/app", "server in acme/lib");
    assert!(now.has_settled(&names_lib));
    // With one, the row says it itself.
    let mut with_closest = |repo: &str| {
        names_lib.compared_with = Some(ComparedWith {
            repo: repo.to_string(),
            path: "src/server.js".to_string(),
            line: 1,
        });
        now.has_settled(&names_lib)
    };
    assert!(!with_closest("acme/app"));
    assert!(with_closest("acme/lib"));
    names_lib.compared_with = None;
    names_lib.detail = names_app.detail.replace("The server in acme/app", "Nobody");
    assert!(!now.has_settled(&names_lib), "the text names no server");
}
