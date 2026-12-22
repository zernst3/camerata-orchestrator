//! Conditions that look like a limit on the caller and are none. Each keeps the grade of the same
//! rule without them. Their certain counterparts are held with the whole reason.

use super::{firestore, of, run, said, storage};
use crate::arch_checker::ViolationGrade;
use crate::firebase::{
    RULE_ADMIN_CLAIMS, RULE_AUTH_ONLY, RULE_FIELD_VALIDATION, RULE_OWNERSHIP,
    RULE_RECURSIVE_WILDCARD, RULE_STORAGE_OPEN,
};

const ME: &str = "get(/databases/$(database)/documents/people/$(request.auth.uid)).data";

/// An update that takes the owner from the caller, beside `check` and `more` blocks.
fn ownership(check: &str, more: &str) -> &'static str {
    let body = format!(
        "    match /cards/{{id}} {{ allow update: if request.auth.uid == request.resource.data.ownerId && {check}; }}\n{more}"
    );
    said(&run(&firestore(&body)), RULE_OWNERSHIP)
}

#[test]
fn a_condition_that_an_ordinary_account_passes_is_no_limit() {
    for check in [
        format!("{ME}.suspended == false"),
        format!("{ME}.active == true"),
        format!("{ME}.role in ['user', 'admin']"),
        format!("{ME}.role in ['member']"),
        format!("{ME}.role != 'guest'"),
        format!("{ME}.size() > 0"),
        format!("{ME} != null"),
        format!("exists(/databases/$(database)/documents/people/$(request.auth.uid))"),
        "(request.auth.uid in resource.data.blocked) == false".into(),
        "resource.data.members[request.auth.uid] != 'blocked'".into(),
        "resource.data.roles[request.auth.uid] in ['viewer', 'editor']".into(),
        "request.auth.token.suspended == false".into(),
        "request.auth.token.active == true".into(),
        "request.auth.token.auth_level >= 0".into(),
        "request.auth.token.role in ['user', 'admin']".into(),
        "request.auth.token.name == 'admin'".into(),
        "request.auth.token.admin != true".into(),
        "request.auth.token.admin == false".into(),
        "request.auth.token.get('admin', true) == true".into(),
        "(request.auth.token.admin == true) == false".into(),
        "(request.auth.token.admin == true ? true : true)".into(),
        "request.auth.token.email == resource.data.email".into(),
        // Anyone may sign up with an address that is not verified.
        "request.auth.token.email == 'boss@example.com'".into(),
        "request.auth.token.email == 'boss@example.com' && request.auth.token.email_verified == false".into(),
        "request.auth.token.email.matches('.*@example[.]com')".into(),
        "request.auth.token.email_verified".into(),
    ] {
        assert_eq!(ownership(&check, ""), "high", "{check}");
    }
}

#[test]
fn a_role_that_the_caller_can_write_is_no_limit() {
    let check = format!("{ME}.role == 'admin'");
    for writer in [
        "match /people/{p} { allow write: if request.auth.uid == p; }",
        "match /people/{p} { allow create: if request.auth.uid == p; }",
        "match /people/{p} { allow update: if request.auth != null; }",
        "match /people/{p} { allow write: if request.auth.uid == p && request.resource.data.role == 'admin'; }",
        "match /people/{p} { allow update: if request.resource.data.role == resource.data.role || request.auth.uid == p; }",
        "match /people/{p} { allow update: if request.resource.data.role == resource.data.get('role', 'admin'); }",
        "match /people/{p} { allow update: if request.resource.data.roleName == resource.data.roleName; }",
        "match /people/{p} { allow update: if request.resource.data.diff(resource.data).affectedKeys().hasOnly(['role']); }",
        "match /people/{p} { allow update: if resource.data.diff(resource.data).affectedKeys().hasOnly(['name']); }",
        "match /people/{p=**} { allow write: if request.auth.uid != null; }",
        "match /{any=**} { allow write: if request.auth.uid == 'x' || request.time != null; }",
        "match /{kind}/{p} { allow update: if request.auth.uid == p; }",
    ] {
        assert_eq!(ownership(&check, writer), "high", "{writer}");
    }
    let exists = "exists(/databases/$(database)/documents/admins/$(request.auth.uid))";
    for limit in ["", " && request.resource.data.keys().hasOnly(['name'])"] {
        let writer =
            format!("match /admins/{{p}} {{ allow create: if request.auth.uid == p{limit}; }}");
        assert_eq!(ownership(exists, &writer), "high", "{limit}");
    }
}

#[test]
fn a_role_that_only_a_server_or_an_admin_can_give_is_held() {
    for check in [
        "request.auth.token.admin == true",
        "request.auth.token.admin",
        "request.auth.token['admin'] == true",
        "request.auth.token.get('admin', false) == true",
        "request.auth.token.role == 'admin'",
        "request.auth.token.role in ['admin', 'moderator']",
        "'admin' in request.auth.token.roles",
        "request.auth.token.email == 'boss@example.com' && request.auth.token.email_verified == true",
        "request.auth.token.email in ['a@example.com', 'b@example.com'] && request.auth.token.email_verified",
        "exists(/databases/$(database)/documents/admins/$(request.auth.uid))",
        "resource.data.roles[request.auth.uid] == 'editor'",
        "resource.data.roles[request.auth.uid] in ['owner', 'editor']",
        "resource.data.members[request.auth.uid] != null",
    ] {
        assert_eq!(ownership(check, ""), "held", "{check}");
    }
    let check = format!("{ME}.role == 'admin'");
    for writer in [
        "",
        "match /people/{p} { allow write: if false; allow delete: if request.auth.uid == p; }",
        "match /people/{p} { allow write: if request.auth.token.admin == true; }",
        "match /people/{p} { allow update: if request.auth.uid == p && request.resource.data.role == resource.data.role; }",
        "match /people/{p} { allow create: if request.auth.uid == p && request.resource.data.role == 'user'; }",
        "match /people/{p} { allow update: if request.auth.uid == p && !request.resource.data.diff(resource.data).affectedKeys().hasAny(['role']); }",
        "match /people/{p} { allow update: if request.auth.uid == p && request.resource.data.diff(resource.data).affectedKeys().hasOnly(['name']); }",
    ] {
        assert_eq!(ownership(&check, writer), "held", "{writer}");
    }
}

#[test]
fn a_role_in_a_document_that_others_may_change_is_no_limit() {
    let check = "resource.data.roles[request.auth.uid] == 'editor'";
    let writer = "match /cards/{c} { allow update: if request.auth.uid in resource.data.viewers; }";
    assert_eq!(ownership(check, writer), "high");
    let writer = "match /cards/{c} { allow update: if request.auth.uid == resource.data.author; }";
    assert_eq!(ownership(check, writer), "held");
}

/// The grant of the last line reads `field` of the caller's own document, beside `writer`.
fn admin(writer: &str, field: &str, value: &str) -> &'static str {
    let body = format!(
        "    match /people/{{id}} {{ {writer} }}\n    match /reports/{{r}} {{ allow read: if {ME}.{field} == {value}; }}"
    );
    let mut all = run(&firestore(&body));
    let last = all.iter().map(|v| v.line).max().unwrap_or(0).max(5);
    all.retain(|v| v.line == last);
    said(&all, RULE_ADMIN_CLAIMS)
}

#[test]
fn a_user_who_can_make_themselves_admin_is_a_defect() {
    for check in [
        "request.auth.token.email == resource.data.email",
        "request.auth.token.email == request.resource.data.email",
        "request.auth.token.suspended == false",
        "request.auth.token.role in ['user', 'admin']",
        "request.auth.token.email == 'boss@example.com'",
        "request.resource.data.role in ['user', 'admin']",
        "request.resource.data.role != 'owner'",
        "request.resource.data.role.size() < 20",
        "request.resource.data.role is string",
        "request.resource.data.role != 'admin' == false",
        "get(/databases/$(database)/documents/settings/app).data.open == true",
        "exists(/databases/$(database)/documents/people/$(request.auth.uid))",
    ] {
        let writer = format!("allow write: if request.auth.uid == id && {check};");
        assert_eq!(admin(&writer, "role", "'admin'"), "high", "{check}");
    }
}

#[test]
fn a_field_that_a_grant_asks_for_is_a_right_whatever_its_name() {
    let own = "allow write: if request.auth.uid == id;";
    for (field, value) in [
        ("tier", "'admin'"),
        ("plan", "'pro'"),
        ("isPremium", "true"),
        ("suspended", "false"),
    ] {
        assert_eq!(admin(own, field, value), "high", "{field}");
    }
}

#[test]
fn one_open_writer_beside_a_safe_one_is_a_defect() {
    let safe = "allow write: if request.auth.uid == id && request.auth.token.admin == true;";
    assert_eq!(admin(safe, "role", "'admin'"), "held");
    for open in [
        "allow update: if request.auth.uid == id;",
        "} match /{any=**} { allow write: if request.auth.uid != null && request.time != null;",
        "} match /people/{p}/{rest=**} { allow update: if request.auth.uid == p;",
    ] {
        let both = format!("{safe} {open}");
        assert_eq!(admin(&both, "role", "'admin'"), "high", "{open}");
    }
    // Deleting is safe only while nothing lets the user write the document again.
    let delete = "allow delete: if request.auth.uid == id;";
    assert_eq!(admin(delete, "role", "'admin'"), "held");
    let again = format!("{delete} allow create: if request.auth != null;");
    assert_eq!(admin(&again, "role", "'admin'"), "high");
}

#[test]
fn a_holder_of_one_role_may_not_take_a_higher_one() {
    let writer = format!("allow write: if request.auth.uid == id && {ME}.role == 'editor';");
    let body = |grant: &str| {
        let body = format!("    match /people/{{id}} {{ {writer} }}\n    match /reports/{{r}} {{ allow read: if {grant}; }}");
        let mut all = run(&firestore(&body));
        all.retain(|v| v.line == 5 && v.message.contains("`role` field"));
        all.iter()
            .filter(|v| v.grade == ViolationGrade::Defect)
            .count()
    };
    let (editor, admin) = (
        format!("{ME}.role == 'editor'"),
        format!("{ME}.role == 'admin'"),
    );
    assert_eq!(body(&editor), 0);
    assert_eq!(body(&admin), 1);
    assert_eq!(body(&format!("{admin} || {editor}")), 1);
    assert_eq!(body(&format!("{admin} && {ME}.roleName == 'x'")), 1);
}

#[test]
fn a_wildcard_for_every_account_is_a_defect_beside_any_narrower_rule() {
    for narrower in [
        "allow create: if request.resource.data.total > 0;",
        "allow update: if request.resource.data.price == resource.data.price;",
        "allow write: if request.resource.data.keys().hasOnly(['a']);",
        "allow read: if resource.data.published == true;",
        "allow read: if resource.data.published == true || resource.data.shared == true;",
        "allow write: if request.resource.data.title is string;",
        "allow write: if false;",
    ] {
        let body = format!("    match /{{all=**}} {{ allow read, write: if request.auth != null; }}\n    match /orders/{{id}} {{ {narrower} }}");
        let all = run(&firestore(&body));
        assert_eq!(said(&all, RULE_RECURSIVE_WILDCARD), "high", "{narrower}");
    }
    // A rule that lets in the same callers leaves the wildcard to the rule on signed-in access.
    let all = run(&firestore("    match /{all=**} { allow read, write: if request.auth != null; }\n    match /orders/{id} { allow write: if request.auth.uid != null && true; }"));
    let wide = of(&all, RULE_AUTH_ONLY);
    assert!(wide
        .iter()
        .any(|v| v.line == 4 && v.grade == ViolationGrade::Defect && v.severity == "high"));
}

#[test]
fn an_upload_is_held_only_while_nobody_else_may_replace_the_file() {
    let upload = "match /inbox/{f} { allow create: if request.auth != null; }";
    let first = |more: &str| {
        let all = run(&storage(&format!("    {upload}\n    {more}")));
        let row = all
            .iter()
            .find(|v| v.rule_id == RULE_STORAGE_OPEN && v.line == 4);
        let row = row.unwrap_or_else(|| panic!("{more}: {all:#?}"));
        (
            row.grade,
            row.severity,
            row.message.contains("calls this correct"),
        )
    };
    for safe in [
        "",
        "match /inbox/{f} { allow update, delete: if false; }",
        "match /users/{u}/{f} { allow write: if request.auth.uid == u; }",
        "match /inbox/{f} { allow read: if request.auth != null; }",
        "match /inbox/{f} { allow delete: if resource.metadata.owner == request.auth.uid; }",
    ] {
        assert_eq!(
            first(safe),
            (ViolationGrade::Review, "medium", true),
            "{safe}"
        );
    }
    for open in [
        "match /inbox/{f} { allow update: if request.auth != null; }",
        "match /inbox/{f} { allow delete: if request.resource.size < 5; }",
        "match /inbox/{f} { allow update: if request.resource.metadata.owner == request.auth.uid; }",
        "match /{all=**} { allow write: if request.resource.contentType == 'image/png'; }",
        "match /{folder}/{f} { allow update: if request.auth.token.email_verified == true; }",
    ] {
        assert_eq!(
            first(open),
            (ViolationGrade::Defect, "high", false),
            "{open}"
        );
    }
}

#[test]
fn a_write_by_a_fixed_person_is_held_only_while_nobody_else_may_write() {
    let fixed = "    match /notes/{id} { allow write: if request.auth.uid == 'Xk2'; }";
    let first = |more: &str| {
        let all = run(&firestore(&format!("{fixed}\n    {more}")));
        let row = all
            .iter()
            .find(|v| v.rule_id == RULE_FIELD_VALIDATION && v.line == 4);
        row.map(|v| v.message.contains("calls this correct"))
    };
    assert_eq!(first(""), Some(true));
    assert_eq!(
        first("match /notes/{n} { allow write: if false; }"),
        Some(true)
    );
    for other in [
        "match /notes/{n} { allow write: if request.auth.uid == n; }",
        "match /{kind}/{n} { allow create: if request.auth.uid == n; }",
        "match /notes/{n} { allow update: if request.auth.uid in resource.data.members; }",
    ] {
        assert_eq!(first(other), Some(false), "{other}");
    }
}

/// The caller's own document always equals itself, so a comparison with it asks for nothing.
#[test]
fn a_comparison_with_ones_own_document_is_no_limit() {
    let same = format!("resource.data.team == {ME}.team");
    let body = format!("    match /people/{{id}} {{ allow write: if request.auth.uid == id && {same}; }}\n    match /reports/{{r}} {{ allow read: if {same}; }}");
    let mut all = run(&firestore(&body));
    all.retain(|v| v.line == 5);
    assert_eq!(said(&all, RULE_ADMIN_CLAIMS), "high");
}
