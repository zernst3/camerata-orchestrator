//! `setCustomUserClaims` for a person whom the request names (FIREBASE-FUNCTIONS-AUTH-1): the call
//! gives rights, so it counts like any other write with the Admin SDK by an id from the request.

use super::files;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, SEVERITY_MEDIUM};
use crate::firebase::{FirebaseFunctionsChecker, RULE_FUNCTIONS_AUTH};

const MANIFEST: &str =
    r#"{ "dependencies": { "firebase-functions": "^5.0.0", "firebase-admin": "^12.0.0" } }"#;
const HEAD: &str = "import { onRequest, onCall } from \"firebase-functions/v2/https\";
import { getAuth } from \"firebase-admin/auth\";
";

fn rows_of(more: &[(&str, &str)]) -> Vec<ArchViolation> {
    let mut all = vec![("functions/package.json", MANIFEST)];
    all.extend(more);
    let all = files(&all);
    let found = FirebaseFunctionsChecker.check(&RepoView {
        spec: "t/r",
        files: &all,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    let is_it = |v: &ArchViolation| v.rule_id == RULE_FUNCTIONS_AUTH;
    found.into_iter().filter(is_it).collect()
}

fn rows(source: &str) -> Vec<ArchViolation> {
    rows_of(&[("functions/src/index.ts", &format!("{HEAD}{source}\n"))])
}

/// A callable function with this body.
fn callable(body: &str) -> String {
    format!("export const give = onCall(async (request) => {{ {body} }});")
}

/// An HTTP function with this body.
fn http(body: &str) -> String {
    format!("export const give = onRequest(async (req, res) => {{ {body} res.end(); }});")
}

const SET: &str = "await getAuth().setCustomUserClaims(uid, { admin: true });";

#[test]
fn a_callable_that_gives_rights_to_a_person_of_the_request_is_held() {
    let found = rows(&callable(
        "await getAuth().setCustomUserClaims(request.data.uid, { admin: true });",
    ));
    assert_eq!(found.len(), 1, "{found:#?}");
    let row = &found[0];
    assert_eq!((row.severity, row.line), (SEVERITY_MEDIUM, 3));
    assert_eq!(row.object.as_deref(), Some("give"));
    for said in [
        "never checks `request.auth`",
        "an unauthenticated client can call it",
        "sets the rights of a person whom the caller's input names (`setCustomUserClaims`)",
    ] {
        assert!(row.message.contains(said), "{}", row.message);
    }
    assert!(!row.message.contains("path"), "{}", row.message);
}

#[test]
fn an_http_function_that_gives_rights_to_a_person_of_the_request_is_held() {
    for body in [
        "await getAuth().setCustomUserClaims(req.body.uid, { admin: true });",
        "await getAuth().setCustomUserClaims(String(req.query.uid), { role: \"staff\" });",
        &format!("const {{ uid }} = req.params; {SET}"),
    ] {
        let found = rows(&http(body));
        assert_eq!(found.len(), 1, "{body}: {found:#?}");
        let said = &found[0].message;
        assert!(said.contains("reachable by anyone"), "{said}");
        assert!(said.contains("setCustomUserClaims"), "{said}");
    }
}

/// The id takes a way through names, a lookup by the email address, a loop or a helper.
#[test]
fn the_person_is_followed_from_the_request_to_the_call() {
    let by_email = "getAuth().getUserByEmail(request.data.email)";
    let set_user = "getAuth().setCustomUserClaims(user.uid, { admin: true })";
    for body in [
        format!("const uid = request.data.uid; {SET}"),
        format!("const uid = request.data.uid\n const auth2 = getAuth()\n {SET}"),
        format!("const {{ uid }} = request.data; {SET}"),
        format!("const {{ target: uid = \"\" }} = request.data as Input; {SET}"),
        format!("const {{ data }} = request; const uid = data.uid; {SET}"),
        format!("const input = Schema.parse(request.data); const uid = input.uid.trim(); {SET}"),
        format!("let uid; uid = request.data.uid ?? \"\"; {SET}"),
        format!("const user = await {by_email}; await {set_user};"),
        format!("return {by_email}.then((user) => {set_user});"),
        format!("for (const uid of request.data.uids) {{ {SET} }}"),
        format!("await Promise.all(request.data.uids.map(async (uid) => {{ {SET} }}));"),
        "const { setCustomUserClaims } = getAuth(); await setCustomUserClaims(request.data.uid, {});"
            .to_string(),
    ] {
        assert_eq!(rows(&callable(&body)).len(), 1, "{body}");
    }
    let helper = format!("async function grant(uid: string, role: string) {{ {SET} }}\n");
    let call = callable("await grant(request.data.uid, \"admin\");");
    assert_eq!(rows(&format!("{helper}{call}")).len(), 1);
    // The first generation gets the input itself.
    let first = "import * as functions from \"firebase-functions\";
export const give = functions.https.onCall(async (data, context) => {
  await admin.auth().setCustomUserClaims(data.uid, { admin: true });
});";
    assert_eq!(rows(first).len(), 1);
    let destructured = format!(
        "export const give = onCall(async ({{ data }}) => {{ const uid = data.uid; {SET} }});"
    );
    assert_eq!(rows(&destructured).len(), 1);
}

/// The input goes through a schema that says whether it fits and doesn't throw, as in a function that wants
/// to answer with 400.
#[test]
fn the_person_is_followed_through_a_schema() {
    let zod = |read: &str, input: &str| {
        format!("const parsed = {read}({input}); if (!parsed.success) {{ return; }} await getAuth().setCustomUserClaims(parsed.data.uid, {{ admin: true }});")
    };
    let taken = |read: &str| {
        format!("const {{ value, error }} = {read}(request.data); const {{ uid }} = value; {SET}")
    };
    for body in [
        zod("Schema.safeParse", "request.data"),
        zod("await Schema.safeParseAsync", "request.data"),
        format!("const {{ data }} = Schema.safeParse(request.data); const {{ uid }} = data; {SET}"),
        // Joi and Yup.
        taken("schema.validate"),
        format!("const {{ uid }} = await schema.validate(request.data); {SET}"),
        format!("const {{ uid }} = await schema.validateAsync(request.data); {SET}"),
        format!("const {{ uid }} = schema.validateSync(request.data); {SET}"),
    ] {
        assert_eq!(rows(&callable(&body)).len(), 1, "{body}");
    }
    let body = zod("Schema.safeParse", "req.body");
    assert_eq!(rows(&http(&body)).len(), 1);
    // What the schema reads was not sent by the caller.
    let body = zod("Schema.safeParse", "process.env");
    assert!(rows(&callable(&body)).is_empty());
}

#[test]
fn the_routes_of_an_app_are_read_too() {
    let app = |route: &str| {
        format!("import express from \"express\";\nconst app = express();\n{route}\nexport const api = onRequest(app);")
    };
    let set = "await getAuth().setCustomUserClaims(req.body.uid, { admin: true }); res.end();";
    let open = app(&format!(
        "app.post(\"/staff\", async (req, res) => {{ {set} }});"
    ));
    assert_eq!(rows(&open).len(), 1);
    let named = app(&format!(
        "async function staff(req, res) {{ {set} }}\napp.post(\"/staff\", staff);"
    ));
    assert_eq!(rows(&named).len(), 1);
    let checked = app(&format!(
        "app.post(\"/staff\", requireAdmin, async (req, res) => {{ {set} }});"
    ));
    assert_eq!(rows(&checked).len(), 0);
}

/// Any signed in user may call it, and gives rights to whom they like.
#[test]
fn a_policy_that_asks_only_for_a_sign_in_does_not_decide_who_gives_rights() {
    let give = |policy: &str| {
        rows(&format!(
            "export const give = onCall({{ authPolicy: {policy} }}, async (request) => {{ await getAuth().setCustomUserClaims(request.data.uid, {{ admin: true }}); }});"
        ))
    };
    let found = give("isSignedIn()");
    assert_eq!(found.len(), 1, "{found:#?}");
    let said = &found[0].message;
    assert!(said.contains("any signed in user"), "{said}");
    assert!(!said.contains("unauthenticated client"), "{said}");
    assert!(give("hasClaim(\"admin\")").is_empty());
}

#[test]
fn the_callers_own_verified_id_is_silent() {
    for body in [
        "await getAuth().setCustomUserClaims(request.auth.uid, { plan: \"free\" });".to_string(),
        format!("const uid = request.auth?.uid; {SET}"),
        "const me = await getAuth().verifyIdToken(request.data.token); await getAuth().setCustomUserClaims(me.uid, { plan: \"free\" });".to_string(),
    ] {
        assert!(rows(&callable(&body)).is_empty(), "{body}");
    }
    let body = "const me = await getAuth().verifyIdToken(req.body.token); await getAuth().setCustomUserClaims(me.uid, { plan: \"free\" });";
    assert!(rows(&http(body)).is_empty());
}

#[test]
fn a_caller_who_was_checked_as_an_admin_before_is_silent() {
    const GIVE: &str = "await getAuth().setCustomUserClaims(request.data.uid, { admin: true });";
    for check in [
        "if (request.auth?.token.admin !== true) { throw new HttpsError(\"permission-denied\", \"x\"); }",
        "await requireAdmin(request);",
        "if (!(await isAdmin(request))) { throw new HttpsError(\"permission-denied\", \"x\"); }",
        "const me = await getAuth().verifyIdToken(request.data.token); if (!me.admin) { throw new Error(\"x\"); }",
    ] {
        let body = format!("{check} {GIVE}");
        assert!(rows(&callable(&body)).is_empty(), "{check}");
    }
    let wrapped =
        format!("export const give = onCall(adminOnly(async (request) => {{ {GIVE} }}));");
    assert!(rows(&wrapped).is_empty());
    let helper = "async function grant(uid) { await getAuth().setCustomUserClaims(uid, { admin: true }); }\n";
    let body = callable("requireAdmin(request); await grant(request.data.uid);");
    assert!(rows(&format!("{helper}{body}")).is_empty());
}

/// The check stands in another file or is made by one, and this file only gives it a name. What it asks
/// nobody can read here.
#[test]
fn an_admin_check_that_the_file_loads_or_makes_is_silent() {
    let give = |loads: &str, check: &str| {
        let source = format!(
            "const functions = require(\"firebase-functions\");
const admin = require(\"firebase-admin\");
{loads}
exports.give = functions.https.onCall(async (data, context) => {{
  {check}
  await admin.auth().setCustomUserClaims(data.uid, {{ admin: true }});
}});
"
        );
        rows_of(&[("functions/index.js", &source)])
    };
    assert_eq!(give("", "").len(), 1);
    let check = "await requireAdmin(context);";
    for loads in [
        "const requireAdmin = require(\"./requireAdmin\");",
        "const requireAdmin = require(\"./guards\").requireAdmin;",
        "const { requireAdmin } = require(\"./guards\");",
        "const requireAdmin = guards.role(\"admin\");",
    ] {
        assert!(give(loads, check).is_empty(), "{loads}");
    }
    let asks = "if (!(await isAdmin(context))) { throw new Error(\"x\"); }";
    assert!(give("const isAdmin = require(\"./isAdmin\");", asks).is_empty());
    // A body in this file that asks nothing about the caller, in each way to write a function.
    for own in [
        "const requireAdmin = async (context) => { console.log(\"asked\"); };",
        "const requireAdmin = function (context) { console.log(\"asked\"); };",
        "function requireAdmin(context) { console.log(\"asked\"); }",
    ] {
        assert_eq!(give(own, check).len(), 1, "{own}");
    }
}

/// These look like the check of an admin and are none: the row stays.
#[test]
fn what_only_looks_like_a_check_of_the_caller_keeps_the_row() {
    const GIVE: &str = "await getAuth().setCustomUserClaims(request.data.uid, { admin: true });";
    for body in [
        // Behind the call.
        format!("{GIVE} await requireAdmin(request);"),
        // Under a condition that the call is not under.
        format!("if (request.data.strict) {{ await requireAdmin(request); }} {GIVE}"),
        // About the person who gets the rights, and not about the caller.
        format!("if (await isAdmin(request.data.uid)) {{ return; }} {GIVE}"),
        // It gives rights itself.
        format!("await makeAdmin(request); {GIVE}"),
        // A right that the caller sends.
        format!("if (!request.data.isAdmin) {{ return; }} {GIVE}"),
    ] {
        assert_eq!(rows(&callable(&body)).len(), 1, "{body}");
    }
    // Its body stands in the file and asks nothing about the caller.
    let own =
        "function requireAdmin(request) { if (!request.data.admin) { throw new Error(\"x\"); } }\n";
    let body = callable(&format!("requireAdmin(request); {GIVE}"));
    assert_eq!(rows(&format!("{own}{body}")).len(), 1);
}

/// A script, a trigger and a function that names the person itself: no request names anybody.
#[test]
fn rights_that_no_request_gives_are_silent() {
    let script = "import { getAuth } from \"firebase-admin/auth\";
const uid = process.argv[2];
await getAuth().setCustomUserClaims(uid, { admin: true });
";
    let quiet = format!("{HEAD}export const ping = onCall((request) => 1);\n");
    let found = rows_of(&[
        ("functions/scripts/give.ts", script),
        ("functions/src/index.ts", &quiet),
    ]);
    assert!(found.is_empty(), "{found:#?}");
    // In one file with a function that doesn't call it.
    let beside = format!("async function give(uid) {{ {SET} }}\ngive(process.argv[2]);\nexport const ping = onCall((request) => request.data.uid);");
    assert!(rows(&beside).is_empty());
    let trigger = format!("export const onUser = onDocumentCreated(\"staff/{{uid}}\", async (event) => {{ const uid = event.params.uid; {SET} }});");
    assert!(rows(&trigger).is_empty());
    for body in [
        // Somebody who signs up gets the rights that everybody starts with.
        "const user = await getAuth().createUser({ email: request.data.email }); await getAuth().setCustomUserClaims(user.uid, { plan: \"free\" });",
        "await getAuth().setCustomUserClaims(process.env.OWNER, { admin: true });",
        "// getAuth().setCustomUserClaims(request.data.uid, { admin: true });\n return 1;",
    ] {
        assert!(rows(&callable(body)).is_empty(), "{body}");
    }
}

/// A function that writes anything else keeps the sentence it had.
#[test]
fn another_write_beside_it_still_says_what_it_said() {
    let body = "await getFirestore().doc(`users/${request.data.uid}`).update({ admin: true }); await getAuth().setCustomUserClaims(request.data.uid, { admin: true });";
    let found = rows(&callable(body));
    assert_eq!(found.len(), 1);
    let said = &found[0].message;
    assert!(
        said.contains("writes with the Admin SDK to a path built from the caller's input"),
        "{said}"
    );
}
