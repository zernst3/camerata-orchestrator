//! OWNERSHIP, FIELD-VALIDATION and ADMIN-CLAIMS against their own texts: what a text calls correct
//! is held for a reviewer with the reason, and look-alikes of it still fire.

use super::{firestore, of, run, said};
use crate::firebase::{RULE_ADMIN_CLAIMS, RULE_FIELD_VALIDATION, RULE_OWNERSHIP};

const USERS: &str = "/databases/$(database)/documents/users/$(request.auth.uid)";

fn ownership(check: &str) -> &'static str {
    let body = format!(
        "    function isOk() {{ return true; }}\n    match /posts/{{id}} {{ allow update: if request.auth.uid == request.resource.data.owner && {check}; }}"
    );
    said(&run(&firestore(&body)), RULE_OWNERSHIP)
}

#[test]
fn an_incoming_owner_beside_another_check_of_the_caller_is_held() {
    for check in [
        "request.auth.token.admin == true".to_string(),
        "request.auth.token.role == 'moderator'".to_string(),
        "request.auth.token.role in ['staff', 'admin']".to_string(),
        "request.auth.token.email == 'boss@example.com' && request.auth.token.email_verified"
            .to_string(),
        format!("get({USERS}).data.role == 'admin'"),
    ] {
        assert_eq!(ownership(&check), "held", "{check}");
    }
    for check in [
        // The file does not show who fills the roles of the document.
        "resource.data.roles[request.auth.uid] == 'editor'".to_string(),
        "resource.data.members[request.auth.uid] != null".to_string(),
        // Any registered user, or a claim that does not show who has it.
        format!("exists({USERS})"),
        "request.auth.token.role == 'editor'".to_string(),
        "request.auth.token.email == 'boss@example.com'".to_string(),
        "request.auth.token.email.matches('.*@example[.]com')".to_string(),
    ] {
        assert_eq!(ownership(&check), "high", "{check}");
    }
}

#[test]
fn a_check_that_every_caller_passes_does_not_help_an_incoming_owner() {
    for check in [
        "request.auth != null",
        "isOk()",
        "request.auth.token.email_verified == true",
        "request.auth.token.firebase.sign_in_provider == 'google.com'",
        "request.auth.token.email == request.resource.data.email",
        "request.auth.token.banned != true",
        "!request.auth.token.keys().hasAny(['banned'])",
        "resource.data.open == true",
        "request.resource.data.roles[request.auth.uid] == 'editor'",
        "get(/databases/$(database)/documents/teams/$(request.resource.data.team)).data.roles[request.auth.uid] == 'lead'",
        "!exists(/databases/$(database)/documents/banned/$(request.auth.uid))",
        "request.resource.data.note == 'request.auth.token.admin == true'",
    ] {
        assert_eq!(ownership(check), "high", "{check}");
    }
}

fn fields(condition: &str) -> String {
    let body = format!(
        "    function isOk() {{ return true; }}\n    match /notes/{{uid}} {{ allow write: if {condition}; }}"
    );
    let all = run(&firestore(&body));
    let said = said(&all, RULE_FIELD_VALIDATION);
    let message = of(&all, RULE_FIELD_VALIDATION)
        .first()
        .map_or("", |v| v.message.as_str());
    format!("{said} {message}")
}

#[test]
fn a_write_by_one_fixed_person_needs_no_field_check() {
    assert!(fields("request.auth.uid == 'Xk2ab81'").starts_with("held"));
    assert!(fields("request.auth.uid in ['Xk2ab81', 'pp9']").starts_with("held"));
    for condition in [
        "request.auth.uid == 'Xk2ab81' || request.auth.uid == uid",
        "request.auth.uid != 'Xk2ab81'",
        "request.auth.uid in resource.data.members",
        "request.auth.uid == uid && isOk()",
    ] {
        assert!(fields(condition).starts_with("review"), "{condition}");
    }
}

#[test]
fn a_document_of_ones_own_may_be_private() {
    let own = fields("request.auth.uid == uid");
    assert!(
        own.contains("private documents with no protected field"),
        "{own}"
    );
    let shared = fields("request.auth.uid in resource.data.members");
    assert!(!shared.contains("private documents"), "{shared}");
}

/// A grant that reads `role` (or `field`) of the caller's own document, beside `writer`.
fn admin(writer: &str, field: &str) -> &'static str {
    let body = format!(
        "    function isOk() {{ return true; }}\n    function isAdmin() {{ return get({USERS}).data.{field} == 'admin'; }}\n    match /users/{{id}} {{ {writer} }}\n    match /reports/{{r}} {{ allow read: if isAdmin(); }}"
    );
    // The writer may read the role as well; the grant is the last line of the body.
    let mut all = run(&firestore(&body));
    all.retain(|v| v.line == 7);
    said(&all, RULE_ADMIN_CLAIMS)
}

#[test]
fn a_role_that_its_holder_can_not_raise_is_held() {
    for writer in [
        "allow delete: if request.auth.uid == id;",
        "allow write: if request.auth.uid == id && isAdmin();",
        "allow write: if request.auth.uid == id && request.auth.token.admin == true;",
    ] {
        assert_eq!(admin(writer, "role"), "held", "{writer}");
    }
}

#[test]
fn a_limit_on_the_role_that_is_written_another_way_is_held() {
    for limit in [
        "request.resource.data.get('role', 'user') == 'user'",
        "request.resource.data['role'] == resource.data['role']",
        "request.resource.data.role in ['user', 'guest']",
    ] {
        let writer = format!("allow write: if request.auth.uid == id && {limit};");
        assert_eq!(admin(&writer, "role"), "held", "{limit}");
    }
}

#[test]
fn a_role_that_its_holder_can_raise_still_fires() {
    let user = format!("get({USERS}).data.role == 'user'");
    for writer in [
        "allow create: if request.auth.uid == id; allow delete: if request.auth.uid == id;"
            .to_string(),
        "allow write: if request.auth.uid == id || isAdmin();".to_string(),
        "allow write: if request.auth.uid == id && isOk();".to_string(),
        format!("allow write: if request.auth.uid == id && {user};"),
        "allow write: if request.auth.uid == id && request.auth.token.email_verified == true;"
            .to_string(),
        "allow write: if request.auth.uid == id && resource.data.role == 'user';".to_string(),
        "allow write: if request.auth.uid == id && request.resource.data.role is string;"
            .to_string(),
        "allow write: if request.auth.uid == id && request.resource.data.role != null;".to_string(),
        "allow write: if request.auth.uid == id && 'role' in request.resource.data;".to_string(),
        "allow write: if request.auth.uid == id && request.resource.data.roleName == 'x';"
            .to_string(),
    ] {
        assert_eq!(admin(&writer, "role"), "high", "{writer}");
    }
}

#[test]
fn a_field_that_a_grant_reads_is_a_right_and_a_team_is_not_an_admin_value() {
    let own = "allow write: if request.auth.uid == id;";
    for field in [
        "plan",
        "credits",
        "banned",
        "role",
        "isAdmin",
        "orgId",
        "status",
        "planAdmin",
    ] {
        assert_eq!(admin(own, field), "high", "{field}");
    }
    let body = format!(
        "    match /users/{{id}} {{ {own} }}\n    match /teams/{{team}} {{ allow read: if get({USERS}).data.teamId == team; }}"
    );
    let all = run(&firestore(&body));
    let message = &of(&all, RULE_ADMIN_CLAIMS)[0].message;
    assert!(!message.contains("admin value"), "{message}");
}
