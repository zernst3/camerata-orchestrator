//! A row of the review never stands for a difference, whatever the reviewer writes: both rows stay
//! and name each other (#1776, fourth review).

use super::*;

fn web(line: usize, text: &str) -> Finding {
    known(WEB, "src/api.ts", line, "low", text)
}

fn api(line: usize, text: &str) -> Finding {
    known(API, "server.js", line, "low", text)
}

fn view(text: &str) -> Finding {
    known(WEB, "src/view.ts", 2, "low", text)
}

fn place(row: &Finding) -> String {
    format!("in {} (`{}`, line {})", row.repo, row.path, row.line)
}

/// The four differences have a row each beside the first one, which stays as it was. Whether the
/// first one and the row of difference `n` name each other.
fn linked(after: &After, n: usize, said: &str) -> bool {
    let rows: Vec<(&str, usize)> = after.findings[1..]
        .iter()
        .map(|row| (row.title_words(), row.line))
        .collect();
    let all = [
        ("has no such address", 4),
        ("answers only", 5),
        ("without `customer`", 6),
        ("reads `due_on`", 3),
    ];
    assert_eq!(rows, all, "{said}");
    let look = after.done().second_look.as_ref().unwrap();
    assert!(look.already_reported.is_empty(), "{said}");
    let (first, own) = (&after.findings[0], &after.findings[n]);
    assert!(first.detail.starts_with(said), "{}", first.detail);
    assert_eq!(
        (first.severity.as_str(), &first.compared_with),
        ("low", &None)
    );
    let both = (
        first.detail.contains(&place(own)),
        own.detail.contains(&place(first)),
    );
    assert_eq!(both.0, both.1, "{said}");
    both.0
}

trait TitleWords {
    fn title_words(&self) -> &'static str;
}

impl TitleWords for Finding {
    /// The words of our text that say which difference it is.
    fn title_words(&self) -> &'static str {
        let kinds = [
            "has no such address",
            "answers only",
            "without `customer`",
            "reads `due_on`",
        ];
        let mut kinds = kinds.into_iter();
        kinds.find(|k| self.detail.contains(k)).unwrap_or("none")
    }
}

#[tokio::test]
async fn nothing_takes_the_row_of_a_difference_away() {
    let cases = vec![
        // A missing address.
        (1, web(4, "The page has no handler for a failed answer of POST /invoices/{id}/remind, so the reader sees an endless spinner.")),
        (1, web(4, "There is no route for the error page, so a failed POST /invoices/{id}/remind leaves a blank screen.")),
        (1, web(4, "The page offers POST /invoices/{id}/remind although the customer has no address.")),
        (1, web(4, "POST /invoices/{id}/remind sends the letter even though the postal address is missing.")),
        (1, web(4, "The answer of POST /invoices/{id}/remind has no url in it, so the page cannot open the letter.")),
        // A wrong method.
        (2, web(5, "The page shows nothing when PUT /invoices/{id} fails with 405. The calls with GET and PATCH show a message.")),
        (2, web(5, "The page offers PUT /invoices/{id} to everybody, but the server accepts only PATCH for admins.")),
        // A name that is not sent.
        (3, api(5, "The server answers 500 and not 400 when a client leaves out `customer`.")),
        (3, api(5, "If the app omits `customer`, the server writes the whole request to its log.")),
        (3, api(5, "An invoice is saved for any tenant.\nRefuse every request without `customer`.")),
        (3, api(5, "The server trusts `customer` from the body, and the app never sends a token that proves who asks.")),
        (3, api(5, "The error page shows the invoice without `customer`.")),
        // A name that is not given.
        (4, view("The page sorts by `due_on` of GET /invoices/{id}, and the server does not return an error when the database is down.")),
        (4, view("GET /invoices/{id} does not send `due_on` to customers who have not signed in, but the page asks them for it.")),
        (4, view("The page shows `due_on` of GET /invoices/{id} as a number, because the server leaves out the time zone.")),
        (1, web(4, "The page says nothing when POST /invoices/{id}/remind fails.")),
        (1, web(4, "POST /invoices/{id}/remind is called twice on a double click.")),
        (1, web(4, "The app reads `sent_at` from the answer of POST /invoices/{id}/remind.")),
        (2, web(5, "PUT and PATCH /invoices/{id} may be called by anybody.")),
        (3, api(5, "`customer` is not checked for its length.")),
        (3, api(5, "POST /invoices needs a check that `customer` belongs to the caller.")),
        (4, view("The page shows `due_on` of GET /invoices/{id} in the wrong time zone.")),
        // The very fault.
        (1, web(4, "The app calls POST /invoices/{id}/remind, which the server never defines.")),
        (1, web(4, "POST /invoices/{id}/remind isn't defined on the server.")),
        (1, web(4, "No route matches POST /invoices/{id}/remind.")),
        (1, web(4, "POST /invoices/{id}/remind returns 404 because no such route is registered.")),
        (1, web(4, "The page calls an endpoint that does not exist: POST /invoices/{id}/remind.")),
        (2, web(5, "The app uses PUT where the server only defines GET and PATCH.")),
        (2, web(5, "The server registers PATCH, not PUT, for /invoices/{id}.")),
        (2, web(5, "PUT /invoices/{id} is not supported; the server expects PATCH.")),
        (3, api(5, "The server requires `customer`, but the form only sends `total`.")),
        (3, web(6, "`customer` is missing from the request body.")),
        (3, web(6, "The app doesn't include `customer` in the request.")),
        (3, web(6, "The request body lacks `customer`.")),
        (4, view("The page reads `due_on`, but the server returns `due_date`.")),
        (4, view("`due_on` is always undefined, because the API returns `due_date`.")),
        (4, view("`due_on` is missing from the response of GET /invoices/{id}.")),
        (4, view("The response of GET /invoices/{id} has no `due_on`.")),
        (4, view("The page reads `due_on`, which does not exist in the response of GET /invoices/{id}.")),
        // The words of our own rows (`rows.rs`, `problem`).
        (1, web(4, "The app calls `POST /invoices/{}/remind`. The server in acme/api has no such address.")),
        (2, web(5, "The app calls `PUT /invoices/{}`. At this address the server in acme/api answers only `GET`, `PATCH`.")),
        (3, web(6, "The app calls `POST /invoices` without `customer`. For this request the server in acme/api asks for it.")),
        (4, view("The app calls `GET /invoices/{}` and reads `due_on` from the answer. The answer of the server in acme/api does not hold it.")),
    ];
    for (n, row) in cases {
        let said = row.detail.clone();
        // The number, and the fields that once took it away.
        for form in [json!(1), problem_1_is(n)] {
            let after = said_of(n, form, row.clone()).await;
            assert!(linked(&after, n, &said), "{said}");
        }
    }
}

/// The field is a help. A wrong form of it leaves the answer as good as it was.
#[tokio::test]
async fn a_field_in_any_form_keeps_the_answer() {
    let said = "The page shows `due_on` in the wrong time zone.";
    for (form, links) in [
        (json!(1), true),
        (json!("1"), true),
        (json!({ "problem": 1 }), true),
        (
            json!({ "problem": "1", "kind": 7, "names": "customer" }),
            true,
        ),
        (json!(null), false),
        (json!([1]), false),
        (json!({}), false),
        (json!("the first"), false),
        (json!(-1), false),
        (json!(1.5), false),
        // A number it was not offered.
        (json!(0), false),
        (json!(9), false),
    ] {
        let after = said_of(4, form.clone(), view(said)).await;
        assert_eq!(linked(&after, 4, said), links, "{form}");
    }
}

#[tokio::test]
async fn a_row_at_the_place_of_another_address_is_not_linked() {
    let customers = known(API, "customers.js", 2, "low", "It does not send `due_on`.");
    for (n, row) in [
        (3, api(1, "GET /invoices needs `customer`.")),
        (4, customers),
    ] {
        let said = row.detail.clone();
        let after = said_of(n, json!(1), row).await;
        assert!(!linked(&after, n, &said), "{said}");
    }
}

/// The reviewer says nothing of a row that stands on the same lines.
#[tokio::test]
async fn a_row_at_the_same_place_is_linked_without_a_word_of_the_reviewer() {
    let said = "The server does not check who is asking.";
    let after = run(reviewer(&right_answers()), vec![api(5, said)], |_, _| {}).await;
    assert!(linked(&after, 3, said));
}

/// Difference `n` in the fields that once let a row take it.
fn problem_1_is(n: usize) -> Value {
    let (kind, name) = [
        ("missing_address", "POST /invoices/{}/remind"),
        ("wrong_method", "PUT /invoices/{}"),
        ("not_sent", "customer"),
        ("not_given", "due_on"),
    ][n - 1];
    json!({ "problem": 1, "kind": kind, "names": [name] })
}
