//! The grant rules against their own texts: what a text calls correct is held for a reviewer with
//! the reason, and look-alikes of it still fire.

use super::{files, firestore, of, rtdb, run, said, storage};
use crate::arch_checker::{ArchViolation, ViolationGrade};
use crate::firebase::{
    RULE_AUTH_ONLY, RULE_OPEN, RULE_RECURSIVE_WILDCARD, RULE_RTDB_OPEN, RULE_STORAGE_OPEN,
    RULE_TEST_MODE,
};

const OK: &str = "    function isOk() { return true; }\n";

fn fire(body: &str) -> Vec<ArchViolation> {
    run(&firestore(body))
}

#[test]
fn a_condition_that_is_true_through_a_function_is_open() {
    for (condition, rule) in [
        ("isOk()", RULE_OPEN),
        ("isOk() || request.auth.uid == id", RULE_OPEN),
        ("request.auth != null && isOk()", RULE_AUTH_ONLY),
        (
            "request.time < timestamp.date(2027, 1, 1) && isOk()",
            RULE_TEST_MODE,
        ),
    ] {
        let body = format!("{OK}    match /orders/{{id}} {{ allow write: if {condition}; }}");
        assert_eq!(said(&fire(&body), rule), "high", "{condition}");
    }
    let chained = "    function a() { return b(); }\n    function b() { let c = true; return c; }\n    match /{all=**} { allow read, write: if a(); }";
    assert_eq!(said(&fire(chained), RULE_OPEN), "critical");
}

/// A `firebase.json` of the tests deploys nothing.
#[test]
fn rules_that_only_the_tests_load_are_held() {
    let named = r#"{ "firestore": { "rules": "open.rules" } }"#;
    let open = "service cloud.firestore {\n  match /databases/{d}/documents {\n    match /{all=**} { allow read, write: if true; }\n  }\n}\n";
    for folder in ["test", "e2e/app", "emulator"] {
        let (config, rules) = (
            format!("{folder}/firebase.json"),
            format!("{folder}/open.rules"),
        );
        let repo = files(&[(config.as_str(), named), (rules.as_str(), open)]);
        assert_eq!(said(&run(&repo), RULE_OPEN), "held", "{folder}");
    }
    // The project's own configuration names the same file, whatever its folder.
    let root = r#"{ "firestore": { "rules": "e2e/open.rules" } }"#;
    let repo = files(&[
        ("e2e/firebase.json", named),
        ("e2e/open.rules", open),
        ("firebase.json", root),
    ]);
    assert_eq!(said(&run(&repo), RULE_OPEN), "critical");
    let repo = files(&[("firebase.json", root), ("e2e/open.rules", open)]);
    assert_eq!(said(&run(&repo), RULE_OPEN), "critical");
    let repo = files(&[
        ("contest/firebase.json", named),
        ("contest/open.rules", open),
    ]);
    assert_eq!(said(&run(&repo), RULE_OPEN), "critical");
}

#[test]
fn a_date_that_has_passed_ends_only_its_own_alternative() {
    let past = "request.time < timestamp.date(2025, 1, 1)";
    let message = |condition: &str| {
        let body = format!("    match /orders/{{id}} {{ allow read, write: if {condition}; }}");
        let all = fire(&body);
        assert_eq!(said(&all, RULE_TEST_MODE), "review", "{condition}");
        of(&all, RULE_TEST_MODE)[0].message.clone()
    };
    assert!(message(past).contains("every client request is now denied"));
    let other = message(&format!(
        "{past} || request.auth.uid == resource.data.owner"
    ));
    assert!(!other.contains("every client request"), "{other}");
    assert!(
        other.contains("the other alternatives still decide"),
        "{other}"
    );
}

#[test]
fn an_upload_that_replaces_nothing_is_held() {
    for path in ["/inbox/{file}", "/{all=**}", "/public/{file}"] {
        let body = format!("    match {path} {{ allow create: if request.auth != null; }}");
        assert_eq!(
            said(&run(&storage(&body)), RULE_STORAGE_OPEN),
            "held",
            "{path}"
        );
    }
}

#[test]
fn an_upload_that_may_replace_or_comes_from_anyone_still_fires() {
    for allow in [
        "allow write: if request.auth != null;",
        "allow create, update: if request.auth != null;",
        "allow create, delete: if request.auth != null;",
        "allow create: if true;",
        "allow create: if request.auth != null || isOk();",
    ] {
        let body = format!("{OK}    match /inbox/{{file}} {{ {allow} }}");
        assert_eq!(
            said(&run(&storage(&body)), RULE_STORAGE_OPEN),
            "high",
            "{allow}"
        );
    }
    // The held upload takes nothing from the read or the delete beside it.
    for allow in [
        "allow read, create: if request.auth != null;",
        "allow create: if request.auth != null; allow read: if request.auth != null;",
    ] {
        let all = run(&storage(&format!("    match /{{all=**}} {{ {allow} }}")));
        let read = of(&all, RULE_STORAGE_OPEN)
            .iter()
            .any(|v| v.grade == ViolationGrade::Defect && v.severity == "medium");
        assert!(read, "{allow}: {all:#?}");
    }
}

#[test]
fn an_open_read_of_files_asks_for_no_special_folder() {
    let all = run(&storage("    match /products/{file} { allow read; }"));
    let message = &of(&all, RULE_STORAGE_OPEN)[0].message;
    assert!(!message.contains("belong under"), "{message}");
    assert!(message.contains("meant to be seen"), "{message}");
}

#[test]
fn a_narrower_rule_that_gives_more_is_not_overridden() {
    let wide = "    match /{all=**} { allow read: if request.auth != null; }\n";
    for condition in [
        "request.auth != null || resource.data.public == true",
        "resource.data.public == true || request.auth.uid != null",
    ] {
        let body = format!("{wide}    match /posts/{{id}} {{ allow read: if {condition}; }}");
        let all = fire(&body);
        assert_eq!(said(&all, RULE_RECURSIVE_WILDCARD), "quiet", "{condition}");
        // The wildcard itself is still reported, on the same line.
        assert_eq!(said(&all, RULE_AUTH_ONLY), "high", "{condition}");
    }
    // Published posts for everyone may widen the wildcard or be meant as a limit.
    let body = format!(
        "{wide}    match /posts/{{id}} {{ allow read: if resource.data.published == true; }}"
    );
    let all = fire(&body);
    assert_eq!(said(&all, RULE_RECURSIVE_WILDCARD), "review");
    let message = &of(&all, RULE_RECURSIVE_WILDCARD)[0].message;
    assert!(message.contains("may be meant to give more"), "{message}");
}

#[test]
fn a_narrower_rule_that_asks_for_more_is_overridden() {
    let wide = "    match /{all=**} { allow read: if request.auth != null; }\n";
    for condition in [
        "false",
        "request.auth.uid == id",
        "request.auth != null && resource.data.public == true",
        "resource.data.published == true || request.auth.uid == resource.data.owner",
        "resource.data.published == true && request.auth != null",
        "signedIn() && resource.data.published == true",
    ] {
        let body = format!(
            "    function signedIn() {{ return request.auth != null; }}\n{wide}    match /posts/{{id}} {{ allow read: if {condition}; }}"
        );
        assert_eq!(
            said(&fire(&body), RULE_RECURSIVE_WILDCARD),
            "high",
            "{condition}"
        );
    }
    // An upload that would be held alone overrides a stricter rule.
    let all = run(&storage("    match /{all=**} { allow create: if request.auth != null; }\n    match /private/{f} { allow create: if false; }"));
    assert_eq!(said(&all, RULE_RECURSIVE_WILDCARD), "high");
    // Under a wildcard for everyone, every condition asks for more.
    let body = format!(
        "{OK}    match /{{all=**}} {{ allow read: if isOk(); }}\n    match /posts/{{id}} {{ allow read: if resource.data.published == true; }}"
    );
    assert_eq!(said(&fire(&body), RULE_RECURSIVE_WILDCARD), "high");
    // One rule that gives more hides no stricter one.
    let body = format!(
        "{wide}    match /posts/{{id}} {{ allow read: if resource.data.published == true; }}\n    match /users/{{id}} {{ allow read: if request.auth.uid == id; }}"
    );
    assert_eq!(said(&fire(&body), RULE_RECURSIVE_WILDCARD), "high");
}

#[test]
fn what_the_realtime_database_text_calls_correct_is_quiet_and_its_twins_fire() {
    let correct = r#"{ "rules": {
        "catalog": { ".read": true, ".write": "root.child('admins').child(auth.uid).exists()" },
        "rooms": { "$room": { ".read": "root.child('members').child($room).child(auth.uid).exists()", ".validate": true, ".indexOn": ["at"] } },
        "posts": { ".read": "query.limitToFirst <= 10", "drafts": { ".read": false } },
        "users": { "$uid": { ".write": "$uid === auth.uid" } }
    } }"#;
    assert_eq!(said(&run(&rtdb(correct)), RULE_RTDB_OPEN), "quiet");
    for (node, severity) in [
        (r#""rooms": { ".write": "auth != null || true" }"#, "high"),
        (r#""catalog": { ".write": true }"#, "high"),
        (r#"".write": "true""#, "critical"),
        (
            r#""posts": { ".read": "auth != null", "drafts": { ".read": false } }"#,
            "medium",
        ),
    ] {
        let json = format!("{{ \"rules\": {{ {node} }} }}");
        assert_eq!(said(&run(&rtdb(&json)), RULE_RTDB_OPEN), severity, "{node}");
    }
}
