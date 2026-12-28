//! What a client reads: where a name stands that is at another level, and which way out a fix names.

use camerata_api_types::app_server::{
    Comparison, Difference, OtherLevel, Place, ServerPlace, What,
};

use super::super::super::in_scan::test_support::rows_of;
use super::*;

fn difference(what: What, method: &str, names: &[&str], levels: &[(&str, &[&str])]) -> Difference {
    let place = |path: &str, line| Place {
        path: path.to_string(),
        line,
        end_line: line,
    };
    Difference {
        what,
        repo: WEB.to_string(),
        place: place("src/list.ts", 7),
        method: Some(method.to_string()),
        address: "/orders".to_string(),
        server: API.to_string(),
        compared_with: Some(ServerPlace {
            place: place("orders.js", 3),
            method: Some(method.to_string()),
            address: "/orders".to_string(),
        }),
        names: names.iter().map(|n| n.to_string()).collect(),
        other_spelling: Vec::new(),
        other_level: levels
            .iter()
            .map(|(name, at)| OtherLevel {
                name: name.to_string(),
                at: at.iter().map(|a| a.to_string()).collect(),
                inside_not_shown: false,
            })
            .collect(),
        whole_moved: false,
        worked_out_from: Some(5),
    }
}

/// The same difference where the whole answer stands at another level.
fn moved(mut difference: Difference) -> Difference {
    difference.whole_moved = true;
    difference
}

/// The text of the row and its fix.
fn row(difference: Difference) -> (String, String) {
    let one = Confirmed {
        difference,
        severity: "medium".to_string(),
        covered_by: None,
        read_at: None,
        held: None,
        disagrees: None,
    };
    let row = rows_of(vec![one]).remove(0);
    (row.detail, row.fix_specific.unwrap())
}

const SERVER: &str = "the server in acme/api (`orders.js`, line 3)";

fn holds(text: &str, words: &[&str]) {
    for words in words {
        let words = words.replace("SERVER", SERVER);
        assert!(text.contains(&words), "{words}\n{text}");
    }
    for never in ["worked out", "fits it", "fit it"] {
        assert!(!text.contains(never), "{never}\n{text}");
    }
}

#[test]
fn a_name_one_level_deeper_is_said_to_stand_there() {
    let (text, fix) = row(moved(difference(
        What::NotGiven,
        "GET",
        &["items"],
        &[("items", &["data.items"])],
    )));
    holds(
        &text,
        &[
            "The app and the server do not agree where a name stands",
            "The app calls `GET /orders` and reads `items` from the answer. The answer of SERVER \
             holds `items` one level deeper, as `data.items`.",
        ],
    );
    assert!(!text.contains("does not hold"), "{text}");
    holds(
        &fix,
        &["either the code in `src/list.ts`, line 7, reads `data.items`, or SERVER sends `items` at \
           the level where the app reads it"],
    );
}

#[test]
fn a_request_with_a_name_one_level_deeper_names_both_ways_out() {
    let (text, fix) = row(moved(difference(
        What::NotSent,
        "POST",
        &["boatId"],
        &[("boatId", &["data.boatId"])],
    )));
    holds(
        &text,
        &[
            "SERVER asks for `boatId`. The request holds `boatId` one level deeper, as \
             `data.boatId`.",
        ],
    );
    assert!(!text.contains("without `boatId`"), "{text}");
    holds(
        &fix,
        &[
            "sends `boatId` at the level where the server asks for it, or SERVER reads \
            `data.boatId`",
        ],
    );
}

#[test]
fn a_name_in_several_places_is_not_there_and_the_places_are_a_hint() {
    let places: &[&str] = &["net.total", "tax.total"];
    let (text, fix) = row(difference(
        What::NotGiven,
        "GET",
        &["total"],
        &[("total", places)],
    ));
    holds(
        &text,
        &[
            "The app reads what the server does not send",
            "does not hold `total` at that level. A field with this name stands at `net.total`, \
             `tax.total`, and the code does not show whether that is the value that is meant.",
        ],
    );
    holds(
        &fix,
        &[
            "Look at one real answer of `GET /orders` first. If it holds the value that is meant, the \
             code in `src/list.ts`, line 7, reads it there. If it does not, SERVER sends `total` \
             where the app reads it.",
        ],
    );
    assert!(!fix.contains("net.total"), "{fix}");
}

/// The table of the review: a fix that names the other record's field shows or saves a wrong value,
/// and nothing fails.
#[test]
fn a_fix_never_names_the_field_of_another_record() {
    for (what, reads, gives, name, elsewhere) in [
        (
            What::NotGiven,
            &["id", "total"][..],
            &["total", "customer.id", "customer.name"][..],
            "id",
            "customer.id",
        ),
        (
            What::NotGiven,
            &["customer.id", "customer.name"],
            &["id", "name"],
            "customer.name",
            "name",
        ),
        (
            What::NotGiven,
            &["owner.name"],
            &["name"],
            "owner.name",
            "name",
        ),
        (
            What::NotGiven,
            &["total"],
            &["orders.total"],
            "total",
            "orders.total",
        ),
        (
            What::NotSent,
            &["id"],
            &["customer.id"],
            "id",
            "customer.id",
        ),
    ] {
        let found = match what {
            What::NotSent => request(gives, reads),
            _ => answer(reads, gives),
        };
        let [one] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(one.what, what);
        let (text, fix) = row(one.clone());
        let at_that_level = match one.names.len() {
            1 => "at that level. A field with this name stands at",
            _ => "at that level. Fields with these names stand at",
        };
        assert!(text.contains(at_that_level), "{text}");
        assert!(text.contains(&format!("`{name}`")), "{text}");
        assert!(text.contains(&format!("`{elsewhere}`")), "{text}");
        assert!(!text.contains("one level"), "{text}");
        assert!(!text.contains("do not agree where a name stands"), "{text}");
        assert!(fix.starts_with("Look at one real "), "{fix}");
        assert!(!fix.contains(&format!("`{elsewhere}`")), "{fix}");
    }
}

#[test]
fn an_answer_whose_inside_is_not_shown_is_said_to_be_that() {
    let mut one = difference(What::NotGiven, "GET", &["items"], &[("items", &["data"])]);
    one.other_level[0].inside_not_shown = true;
    let (text, fix) = row(one);
    holds(
        &text,
        &[
            "holds `data`, and the code that was read does not show whether `items` stands inside it.",
        ],
    );
    holds(&fix, &["Look at one real answer"]);
}

#[test]
fn a_name_that_is_nowhere_is_told_apart_from_one_at_another_level() {
    let (text, fix) = row(moved(difference(
        What::NotGiven,
        "GET",
        &["items", "page"],
        &[("items", &["data.items"])],
    )));
    assert!(text.contains("one level deeper, as `data.items`. It does not hold `page`."));
    assert!(fix.contains("For `page`: either the server sends it"));
}

/// The two sides of one address, compared as an inspection does it.
fn answer(app_reads: &[&str], server_gives: &[&str]) -> Vec<Difference> {
    compared(("reads", app_reads), ("gives", server_gives))
}

fn request(app_sends: &[&str], server_needs: &[&str]) -> Vec<Difference> {
    compared(("sends", app_sends), ("needs", server_needs))
}

fn compared(app: (&str, &[&str]), server: (&str, &[&str])) -> Vec<Difference> {
    let mut code = code("");
    // An entry may only hold names that stand in the code.
    let spelled = |names: &[&str]| names.join(", ").replace('.', ": { ");
    let web = format!(
        "import {{ http }} from './http';\nexport const all = () => http.get('/orders', [{}]);\n",
        spelled(app.1)
    );
    let api = format!(
        "app.get('/orders', (req, res) => res.json([{}]));\n",
        spelled(server.1)
    );
    more_files(
        &mut code,
        &[("src/orders.ts", &web)],
        &[("orders.js", &api)],
    );
    let lists = lists(&RepoCode::of_run(code), |web, api| {
        let mut call = web[0].clone();
        call["path"] = json!("src/orders.ts");
        call["address"] = json!("/orders");
        call["reads"] = names(&[]);
        call["sends"] = names(&[]);
        call[app.0] = names(app.1);
        web.push(call);
        let mut route = api[0].clone();
        route["path"] = json!("orders.js");
        route["address"] = json!("/orders");
        route["gives"] = names(&[]);
        route["needs"] = names(&[]);
        route[server.0] = names(server.1);
        api.push(route);
    });
    let done: Comparison = crate::app_server::pair::compare(&lists);
    let mut all = done.differences;
    all.retain(|d| d.address == "/orders");
    all
}

#[test]
fn the_comparison_itself_finds_the_level() {
    let found = answer(&["items"], &["data.items", "data.total", "ok"]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].other_level[0].at, ["data.items"]);
    let (text, _) = row(found.into_iter().next().unwrap());
    assert!(text.contains("one level deeper, as `data.items`"), "{text}");
}

#[test]
fn the_fix_of_a_wrong_method_names_the_one_that_does_the_work() {
    let of = |own: &str, there: &str| {
        let mut one = difference(What::WrongMethod, own, &["GET", "PATCH"], &[]);
        one.compared_with.as_mut().unwrap().method = Some(there.to_string());
        row(one)
    };
    let (text, fix) = of("PUT", "PATCH");
    assert!(text.contains("answers only `GET`, `PATCH`"), "{text}");
    assert!(fix.contains("line 7, uses `PATCH`, or"), "{fix}");
    assert!(!fix.contains("`GET`"), "{fix}");
    // A call that removes something is not mended by a method that reads or changes it.
    let (_, fix) = of("DELETE", "GET");
    assert!(fix.starts_with("No method that the server answers here does what this call is for."));
    assert!(!fix.contains("uses `GET`"), "{fix}");
}

/// Which of several methods the row compares the call with.
#[test]
fn a_wrong_method_is_held_against_the_one_that_does_the_work() {
    let done = crate::app_server::pair::compare(&lists(&RepoCode::of_run(code("")), |_, _| {}));
    let wrong = done
        .differences
        .iter()
        .find(|d| d.what == What::WrongMethod);
    let to = wrong.unwrap().compared_with.as_ref().unwrap();
    assert_eq!((to.method.as_deref(), to.place.line), (Some("PATCH"), 3));
}
