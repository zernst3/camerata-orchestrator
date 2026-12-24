//! When a row of the review stands for a difference: only by the fields the reviewer gives, never by
//! the words of the row (#1776, third review).

use super::*;

fn web(line: usize, text: &str) -> Finding {
    known(WEB, "src/api.ts", line, "high", text)
}

fn api(line: usize, text: &str) -> Finding {
    known(API, "server.js", line, "high", text)
}

fn view(text: &str) -> Finding {
    known(WEB, "src/view.ts", 2, "high", text)
}

/// Both rows stand in the report, and each names the other.
fn both_stay(after: &After, said: &str) {
    assert_eq!(after.findings.len(), 5, "{said}");
    assert_eq!(after.findings[0].compared_with, None, "{said}");
    assert_eq!(absorbed(after), [], "{said}");
    let first = &after.findings[0];
    assert!(first.detail.starts_with(said), "{}", first.detail);
    let place = |row: &Finding| format!("in {} (`{}`, line {})", row.repo, row.path, row.line);
    let mut new = after.findings[1..].iter();
    let other = new.find(|row| row.detail.contains(&place(first)));
    let other = other.unwrap_or_else(|| panic!("no new row names it: {said}"));
    assert!(first.detail.contains(&place(other)), "{}", first.detail);
}

/// The reviewer names the row and gives no fields: whatever the row says, it takes nothing.
#[tokio::test]
async fn no_sentence_takes_a_difference() {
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
    ];
    for (n, row) in cases {
        let said = row.detail.clone();
        both_stay(&said_of(n, json!(1), row).await, &said);
    }
}

/// The very fault in the words a reviewer may use: the fields say it, whatever the words are.
#[tokio::test]
async fn a_row_that_says_the_fault_in_any_words_takes_the_difference() {
    let cases = vec![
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
        let after = said_of(n, problem_1_is(n), row).await;
        assert_eq!(after.findings.len(), 4, "{said}");
        assert_eq!(after.findings[0].detail, said, "nothing is left to name");
        assert_eq!(absorbed(&after).len(), 1, "{said}");
    }
}

#[tokio::test]
async fn fields_that_do_not_fit_take_nothing() {
    let not_sent = || web(6, "`customer` is missing from the request body.");
    let fields = |kind: &str, names: &[&str]| json!({ "problem": 1, "kind": kind, "names": names });
    for (n, said, row) in [
        // Another kind, none, and one that nobody knows.
        (3, fields("not_given", &["customer"]), not_sent()),
        (3, fields("", &["customer"]), not_sent()),
        (3, fields("other", &["customer"]), not_sent()),
        // Another name and none.
        (3, fields("not_sent", &["total"]), not_sent()),
        (3, fields("not_sent", &[]), not_sent()),
        // Another method and another address.
        (
            2,
            fields("wrong_method", &["PATCH /invoices/{}"]),
            web(5, "It is refused."),
        ),
        (
            1,
            fields("missing_address", &["POST /customers/{}/remind"]),
            web(4, "It fails."),
        ),
        (
            1,
            fields("missing_address", &["remind"]),
            web(4, "It fails."),
        ),
        // The row is at the place and names another address only.
        (
            4,
            problem_1_is(4),
            api(2, "GET /customers/{id} does not send `due_on`."),
        ),
        (
            1,
            problem_1_is(1),
            web(4, "POST /customers/{id}/remind is not there."),
        ),
    ] {
        let words = row.detail.clone();
        both_stay(&said_of(n, said, row).await, &words);
    }
}

#[tokio::test]
async fn a_row_at_the_place_of_another_address_takes_nothing() {
    for (n, row) in [
        (3, api(1, "GET /invoices needs `customer`.")),
        (
            4,
            known(API, "customers.js", 2, "high", "It does not send `due_on`."),
        ),
    ] {
        let words = row.detail.clone();
        let after = said_of(n, problem_1_is(n), row).await;
        assert_eq!(after.findings.len(), 5, "{words}");
        assert_eq!(absorbed(&after), [], "{words}");
    }
}

/// The reviewer says nothing of a row that stands on the same lines.
#[tokio::test]
async fn a_row_at_the_same_place_is_named_without_a_word_of_the_reviewer() {
    let row = api(5, "The server does not check who is asking.");
    let after = run(reviewer(&right_answers()), vec![row], |_, _| {}).await;
    both_stay(&after, "The server does not check who is asking.");
}

#[tokio::test]
async fn a_row_about_the_same_difference_takes_it_and_the_comparison_says_so() {
    for (n, what, row) in [
        (
            1,
            "missing_address",
            known(
                WEB,
                "src/api.ts",
                4,
                "low",
                "The app calls POST /invoices/:id/remind and the server has no such address.",
            ),
        ),
        (
            2,
            "wrong_method",
            known(
                WEB,
                "src/api.ts",
                5,
                "low",
                "The app sends PUT and the server answers only GET and PATCH there.",
            ),
        ),
        (
            3,
            "not_sent",
            known(
                API,
                "server.js",
                5,
                "low",
                "The server asks for `customer` and the app never sends it.",
            ),
        ),
        (
            4,
            "not_given",
            known(
                WEB,
                "src/view.ts",
                2,
                "critical",
                "The page reads `due_on` of GET /api/invoices/${id}, and the server sends another \
                 name.",
            ),
        ),
    ] {
        let place = (row.path.clone(), row.line as u64);
        let before = row.severity.clone();
        let after = said_of(n, problem_1_is(n), row).await;
        assert_eq!(after.findings.len(), 4, "{what}: it is not reported twice");
        assert!(after.findings[0].compared_with.is_some(), "{what}");
        // The more serious of the two counts.
        let severity = if before == "low" {
            "medium"
        } else {
            "critical"
        };
        assert_eq!(after.findings[0].severity, severity, "{what}");
        assert_eq!(
            absorbed(&after),
            [(what.to_string(), place.0, place.1)],
            "the operator can see where it went"
        );
        // Confirmed is what has a row of its own and what another row reports.
        let done = after.done();
        let of_their_own = after.findings.len() - 1;
        assert_eq!(
            done.differences.len(),
            of_their_own + absorbed(&after).len()
        );
    }
}
