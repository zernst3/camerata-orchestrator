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
        worked_out_from: Some(5),
    }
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
    for never in ["does not send", "worked out", "fits it", "fit it"] {
        assert!(!text.contains(never), "{never}\n{text}");
    }
}

#[test]
fn a_name_one_level_deeper_is_said_to_stand_there() {
    let (text, fix) = row(difference(
        What::NotGiven,
        "GET",
        &["items"],
        &[("items", &["data.items"])],
    ));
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
    let (text, fix) = row(difference(
        What::NotSent,
        "POST",
        &["boatId"],
        &[("boatId", &["booking.boatId"])],
    ));
    holds(
        &text,
        &[
            "SERVER asks for `boatId`. The request holds `boatId` one level deeper, as \
             `booking.boatId`.",
        ],
    );
    assert!(!text.contains("without `boatId`"), "{text}");
    holds(
        &fix,
        &[
            "sends `boatId` at the level where the server asks for it, or SERVER reads \
            `booking.boatId`",
        ],
    );
}

#[test]
fn a_name_in_several_places_is_shown_there_and_never_called_missing() {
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
            "holds this name at another level: `net.total`, `tax.total`. The code does not show \
            whether that is the value that is meant.",
        ],
    );
    assert!(!text.contains("does not hold"), "{text}");
    holds(
        &fix,
        &[
            "Look at one real answer of `GET /orders`",
            "change the level on one side",
        ],
    );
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
    let (text, fix) = row(difference(
        What::NotGiven,
        "GET",
        &["items", "page"],
        &[("items", &["data.items"])],
    ));
    assert!(text.contains("one level deeper, as `data.items`. It does not hold `page`."));
    assert!(fix.contains("For `page`: either the server sends it"));
}

/// The two sides of one address, compared as an inspection does it.
fn answer(app_reads: &[&str], server_gives: &[&str]) -> Vec<Difference> {
    let mut code = code("");
    let web =
        "import { http } from './http';\nexport const all = () => http.get('/orders').then((r) \
               => [r.items, r.data, r.total]);\n";
    let api =
        "app.get('/orders', (req, res) => res.json({ data: { items: [], total: 0 }, ok: 1 }));\n";
    more_files(&mut code, &[("src/orders.ts", web)], &[("orders.js", api)]);
    let lists = lists(&RepoCode::of_run(code), |web, api| {
        let mut call = web[0].clone();
        call["path"] = json!("src/orders.ts");
        call["address"] = json!("/orders");
        call["reads"] = names(app_reads);
        web.push(call);
        let mut route = api[0].clone();
        route["path"] = json!("orders.js");
        route["address"] = json!("/orders");
        route["gives"] = names(server_gives);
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
