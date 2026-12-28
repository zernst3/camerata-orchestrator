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
        where_it_stands(&f, &changed, true).map(|f| (f.line, f.snippet))
    };
    let at = |line: usize, code: &str| Some((line, code.to_string()));
    let moved = format!("\n\n  {CALL}\n");
    assert_eq!(line_of(&moved), at(3, CALL), "moved and indented");
    // The nearest one when the quoted line stands there twice.
    let twice = format!("{CALL}\n\n\n\n\n\n\n\n{CALL}\n");
    assert_eq!(line_of(&twice), at(9, CALL));
    let anew = "api.post(\n  `/api/orders/${order.id}/remind`,\n);\n";
    assert_eq!(line_of(anew), at(2, "`/api/orders/${order.id}/remind`,"));
    for gone in [
        "",
        "export const list = () => api.get(\"/api/orders\");\n",
        "const reminder = 1; // remind them\n",
        "api.post(\"/api/reminders\");\n",
    ] {
        assert_eq!(line_of(gone), None, "{gone}");
    }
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
    let found = where_it_stands(&f, &changed, false).unwrap();
    assert_eq!((found.path.as_str(), found.line), ("src/calls.ts", 2));
    assert_eq!(where_it_stands(&f, &changed[..1], false), None);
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
