//! Cloud Functions: discovery (design section 8.3) and FIREBASE-FUNCTIONS-AUTH-1 (section 7.10).

use super::files;
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_INFO, SEVERITY_MEDIUM,
};
use crate::firebase::functions::{discover, HandlerKind};
use crate::firebase::{FirebaseFunctionsChecker, RULE_FUNCTIONS_AUTH};

const MANIFEST: &str =
    r#"{ "dependencies": { "firebase-functions": "^5.0.0", "firebase-admin": "^12.0.0" } }"#;

const HEAD_V2: &str = "import { onRequest, onCall } from \"firebase-functions/v2/https\";\nimport { getFirestore } from \"firebase-admin/firestore\";\nconst db = getFirestore();\n";

fn package(source: &str) -> Vec<(String, String)> {
    files(&[
        ("functions/package.json", MANIFEST),
        ("functions/src/index.ts", source),
    ])
}

fn run_functions(f: &[(String, String)]) -> Vec<ArchViolation> {
    FirebaseFunctionsChecker.check(&RepoView {
        spec: "t/r",
        files: f,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn auth_rows(all: &[ArchViolation]) -> Vec<&ArchViolation> {
    all.iter()
        .filter(|v| v.rule_id == RULE_FUNCTIONS_AUTH && v.grade == ViolationGrade::Review)
        .collect()
}

fn handlers(f: &[(String, String)]) -> Vec<(String, HandlerKind)> {
    discover(f)
        .packages
        .iter()
        .flat_map(|p| p.handlers.iter().map(|h| (h.name.clone(), h.kind)))
        .collect()
}

// ── discovery ───────────────────────────────────────────────────────────────────────────────

#[test]
fn finds_v2_on_request_and_on_call_with_and_without_options() {
    let src = format!(
        "{HEAD_V2}export const a = onRequest((req, res) => {{ res.send(1); }});\nexport const b = onRequest({{ cors: true }}, (req, res) => {{ res.send(1); }});\nexport const c = onCall((request) => 1);\nexport const d = onCall({{ region: \"eu\" }}, (request) => 1);\n"
    );
    let found = handlers(&package(&src));
    assert_eq!(found.len(), 4, "{found:?}");
    assert_eq!(
        found
            .iter()
            .filter(|(_, k)| *k == HandlerKind::Request)
            .count(),
        2
    );
    assert_eq!(
        found
            .iter()
            .filter(|(_, k)| *k == HandlerKind::Call)
            .count(),
        2
    );
}

#[test]
fn finds_v1_chained_https_handlers() {
    let src = "import * as functions from \"firebase-functions\";\nexport const a = functions.https.onRequest((req, res) => res.send(1));\nexport const b = functions.region(\"eu\").https.onCall((data, context) => 1);\nexport const c = functions.runWith({ memory: \"1GB\" }).https.onRequest((req, res) => res.send(1));\nexport const sched = functions.pubsub.schedule(\"every 5 minutes\").onRun(() => null);\n";
    let found = handlers(&package(src));
    let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["a", "b", "c"], "{found:?}");
}

#[test]
fn finds_express_app_handlers_and_searches_the_package() {
    let src = format!(
        "{HEAD_V2}import express from \"express\";\nconst app = express();\napp.post(\"/orders\", async (req, res) => {{ await db.collection(\"orders\").add(req.body); res.end(); }});\nexport const api = onRequest(app);\n"
    );
    let d = discover(&package(&src));
    let h = &d.packages[0].handlers[0];
    assert!(h.express_app, "{h:?}");
    assert_eq!(h.name, "api");
    // The write is in the route, not in the handler argument: the package-wide search finds it.
    let rows = run_functions(&package(&src));
    assert_eq!(auth_rows(&rows).len(), 1, "{rows:#?}");
}

#[test]
fn exported_names_are_resolved_for_const_exports_and_module_exports() {
    let src = "const { onRequest } = require(\"firebase-functions/v2/https\");\nconst one = onRequest((req, res) => res.send(1));\nexports.createUser = onRequest((req, res) => res.send(1));\nmodule.exports = { twoOfThem: onRequest((req, res) => res.send(2)) };\nonRequest((req, res) => res.send(3));\n";
    let found = handlers(&package(src));
    let mut names: Vec<String> = found.into_iter().map(|(n, _)| n).collect();
    names.sort();
    assert_eq!(names, vec!["<anonymous>", "createUser", "one", "twoOfThem"]);
}

#[test]
fn compiled_lib_and_dist_folders_are_not_read() {
    let f = files(&[
        ("functions/package.json", MANIFEST),
        (
            "functions/lib/index.js",
            "const { onRequest } = require(\"firebase-functions/v2/https\");\nexports.a = onRequest((q, s) => s.send(1));\n",
        ),
        (
            "functions/dist/index.js",
            "const { onRequest } = require(\"firebase-functions/v2/https\");\nexports.b = onRequest((q, s) => s.send(1));\n",
        ),
    ]);
    assert!(handlers(&f).is_empty());
}

#[test]
fn a_functions_folder_without_a_manifest_is_not_a_package() {
    let f = files(&[(
        "functions/src/index.ts",
        &format!("{HEAD_V2}export const a = onRequest((req, res) => res.send(1));\n"),
    )]);
    assert!(discover(&f).packages.is_empty());
}

#[test]
fn multiple_codebases_from_firebase_json_are_all_found() {
    let one = format!("{HEAD_V2}export const a = onRequest((req, res) => res.send(1));\n");
    let f = files(&[
        (
            "firebase.json",
            r#"{ "functions": [ { "source": "fn-a", "codebase": "a" }, { "source": "fn-b", "codebase": "b" } ] }"#,
        ),
        ("fn-a/package.json", MANIFEST),
        ("fn-a/src/index.ts", &one),
        ("fn-b/package.json", MANIFEST),
        ("fn-b/src/index.ts", &one),
    ]);
    let d = discover(&f);
    assert_eq!(d.packages.len(), 2);
    assert!(d.packages.iter().all(|p| p.handlers.len() == 1));
}

#[test]
fn an_unknown_handler_binding_is_not_a_candidate() {
    let src = format!(
        "{HEAD_V2}import {{ handler }} from \"./elsewhere\";\nexport const a = onRequest(handler);\n"
    );
    assert!(handlers(&package(&src)).is_empty());
}

// ── FIREBASE-FUNCTIONS-AUTH-1 ───────────────────────────────────────────────────────────────

#[test]
fn http_function_that_writes_with_admin_sdk_and_no_verify_is_review_graded() {
    let src = format!(
        "{HEAD_V2}\nexport const createOrder = onRequest(async (req, res) => {{\n  await db.collection(\"orders\").add(req.body);\n  res.send(\"ok\");\n}});\n"
    );
    let all = run_functions(&package(&src));
    let rows = auth_rows(&all);
    assert_eq!(rows.len(), 1, "{all:#?}");
    assert_eq!(rows[0].grade, ViolationGrade::Review);
    assert_eq!(rows[0].severity, SEVERITY_MEDIUM);
    assert_eq!(rows[0].file, "functions/src/index.ts");
    assert_eq!(rows[0].line, 5);
    assert_eq!(rows[0].object.as_deref(), Some("createOrder"));
    assert!(
        rows[0].message.contains("HTTP function `createOrder`"),
        "{}",
        rows[0].message
    );
    assert!(rows[0].message.contains("verifyIdToken"));
    assert!(rows[0].message.contains("bypasses security rules"));
}

#[test]
fn http_function_with_verify_id_token_middleware_anywhere_in_the_package_is_silent() {
    let src = format!(
        "{HEAD_V2}export const createOrder = onRequest(async (req, res) => {{ await db.collection(\"orders\").add(req.body); res.send(1); }});\n"
    );
    let mut f = package(&src);
    f.push((
        "functions/src/auth.ts".into(),
        "export const guard = async (t: string) => getAuth().verifyIdToken(t);\n".into(),
    ));
    assert!(auth_rows(&run_functions(&f)).is_empty());
}

/// App Check shows that the request comes from the app, not which user sent it (Firebase App Check
/// page), so it does not verify the caller. This was silent before the review of #1221.
#[test]
fn http_function_verifying_only_app_check_is_review_graded_and_says_so() {
    for call in [
        "getAppCheck().verifyToken(token)",
        "admin.appCheck().verifyToken(token)",
        "appCheck.verifyToken(token)",
    ] {
        let src = format!(
            "{HEAD_V2}export const createOrder = onRequest(async (req, res) => {{ const token = req.header(\"X-Firebase-AppCheck\"); await {call}; await db.collection(\"orders\").add(req.body); res.send(1); }});\n"
        );
        let all = run_functions(&package(&src));
        let rows = auth_rows(&all);
        assert_eq!(rows.len(), 1, "{call}: {all:#?}");
        assert!(
            rows[0].message.contains("does not say which user sent it"),
            "{}",
            rows[0].message
        );
        assert!(rows[0]
            .message
            .contains("If any user of the app may do this"));
    }
}

#[test]
fn http_function_verifying_the_user_is_silent_with_or_without_app_check() {
    for call in [
        "await getAppCheck().verifyToken(a); await getAuth().verifyIdToken(b);",
        "await getAuth().verifySessionCookie(b);",
        // Another identity provider's own check of the user's token.
        "const claims = await verifyToken(b, { secretKey });",
    ] {
        let src = format!(
            "{HEAD_V2}export const createOrder = onRequest(async (req, res) => {{ {call} await db.collection(\"orders\").add(req.body); res.send(1); }});\n"
        );
        assert!(
            auth_rows(&run_functions(&package(&src))).is_empty(),
            "{call}"
        );
    }
}

/// `authPolicy` is deprecated and still runs before the handler.
#[test]
fn callable_with_an_auth_policy_option_is_silent() {
    for (policy, path) in [
        // Any signed in user may do work that names no other user.
        ("authPolicy: isSignedIn()", "stats/total"),
        ("authPolicy: (auth) => auth !== null", "stats/total"),
        // A role, or a comparison with the input, decides about the record that is named.
        (
            "region: \"europe-west1\", authPolicy: hasClaim(\"admin\")",
            "users/${request.data.uid}",
        ),
        (
            "authPolicy: (auth) => auth?.token.admin === true",
            "users/${request.data.uid}",
        ),
        (
            "authPolicy: (auth, data) => auth?.uid === data.uid",
            "users/${request.data.uid}",
        ),
        // Defined elsewhere, so what it asks is not known here.
        ("authPolicy", "users/${request.data.uid}"),
        ("authPolicy: ownsAccount", "users/${request.data.uid}"),
    ] {
        let src = format!(
            "{HEAD_V2}export const deleteAccount = onCall({{ {policy} }}, async (request) => {{\n  await db.doc(`{path}`).delete();\n}});\n"
        );
        assert!(
            auth_rows(&run_functions(&package(&src))).is_empty(),
            "{policy}"
        );
    }
}

/// A policy that asks only for a signed in user does not decide whose record is changed.
#[test]
fn callable_whose_policy_asks_only_for_a_sign_in_and_takes_the_record_from_the_input_is_held() {
    for policy in [
        "authPolicy: isSignedIn()",
        "region: \"europe-west1\", authPolicy: isSignedIn(), memory: \"1GiB\"",
        "authPolicy: (auth) => auth !== null",
        "authPolicy: (auth) => { return !!auth; }",
    ] {
        let src = format!(
            "{HEAD_V2}export const deleteAccount = onCall({{ {policy} }}, async (request) => {{\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
        );
        let all = run_functions(&package(&src));
        let rows = auth_rows(&all);
        assert_eq!(rows.len(), 1, "{policy}: {all:#?}");
        assert!(
            rows[0].message.contains("any signed in user"),
            "{}",
            rows[0].message
        );
        assert!(
            !rows[0]
                .message
                .contains("unauthenticated client can call it"),
            "{}",
            rows[0].message
        );
    }
}

#[test]
fn callable_whose_options_check_nobody_is_review_graded() {
    for options in [
        "authPolicy: () => true",
        "authPolicy: (_auth, _data) => true",
        "authPolicy: () => { return true; }",
        "authPolicy: async () => { return true }",
        "enforceAppCheck: true",
    ] {
        let src = format!(
            "{HEAD_V2}export const deleteAccount = onCall({{ {options} }}, async (request) => {{\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
        );
        assert_eq!(
            auth_rows(&run_functions(&package(&src))).len(),
            1,
            "{options}"
        );
    }
}

#[test]
fn twin_stripe_webhook_is_silent() {
    let src = format!(
        "{HEAD_V2}export const stripeEvents = onRequest(async (req, res) => {{ const event = stripe.webhooks.constructEvent(req.rawBody, req.headers[\"stripe-signature\"], secret); await db.collection(\"payments\").add(event); res.send(1); }});\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
}

#[test]
fn twin_twilio_webhook_is_silent() {
    // Twilio's signature check is `validateRequest` (the SDK) over the `X-Twilio-Signature` header.
    for check in [
        "twilio.validateRequest(token, req.headers[\"x-twilio-signature\"], url, req.body)",
        "const sig = req.header(\"X-Twilio-Signature\");",
    ] {
        let src = format!(
            "{HEAD_V2}export const smsReply = onRequest(async (req, res) => {{ {check} await db.collection(\"messages\").add(req.body); res.send(1); }});\n"
        );
        assert!(
            auth_rows(&run_functions(&package(&src))).is_empty(),
            "{check}"
        );
    }
}

#[test]
fn twin_private_invoker_is_silent() {
    let src = format!(
        "{HEAD_V2}export const internalSync = onRequest({{ invoker: \"private\" }}, async (req, res) => {{ await db.collection(\"x\").add(req.body); res.send(1); }});\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
    // An explicitly public invoker is still a candidate.
    let public = src.replace("private", "public");
    assert_eq!(auth_rows(&run_functions(&package(&public))).len(), 1);
}

#[test]
fn twin_health_endpoint_is_silent() {
    let src = format!(
        "{HEAD_V2}export const healthCheck = onRequest(async (req, res) => {{ await db.collection(\"pings\").add({{ at: 1 }}); res.send(1); }});\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
}

#[test]
fn twin_read_only_http_function_is_silent() {
    let src = format!(
        "{HEAD_V2}export const listItems = onRequest(async (req, res) => {{ const snap = await db.collection(\"items\").get(); res.json(snap.docs.map((d) => d.data())); }});\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
}

#[test]
fn callable_without_an_auth_check_that_deletes_by_caller_id_is_review_graded() {
    let src = format!(
        "{HEAD_V2}\nexport const deleteAccount = onCall(async (request) => {{\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
    );
    let all = run_functions(&package(&src));
    let rows = auth_rows(&all);
    assert_eq!(rows.len(), 1, "{all:#?}");
    assert_eq!(rows[0].line, 5);
    assert!(
        rows[0]
            .message
            .contains("callable function `deleteAccount`"),
        "{}",
        rows[0].message
    );
    assert!(rows[0].message.contains("never checks `request.auth`"));
    assert!(rows[0].message.contains("caller's input"));
}

#[test]
fn callable_checking_request_auth_is_silent() {
    let src = format!(
        "{HEAD_V2}export const deleteAccount = onCall(async (request) => {{\n  if (!request.auth) {{ throw new HttpsError(\"unauthenticated\", \"x\"); }}\n  await db.doc(`users/${{request.auth.uid}}`).delete();\n}});\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
    // Destructured `auth`.
    let destructured = format!(
        "{HEAD_V2}export const deleteAccount = onCall(async ({{ auth, data }}) => {{ await db.doc(`users/${{data.uid}}`).delete(); }});\n"
    );
    assert!(auth_rows(&run_functions(&package(&destructured))).is_empty());
}

#[test]
fn callable_checking_context_auth_is_silent() {
    let src = "import * as functions from \"firebase-functions\";\nimport { getFirestore } from \"firebase-admin/firestore\";\nconst db = getFirestore();\nexport const del = functions.https.onCall(async (data, context) => {\n  if (!context.auth) { throw new functions.https.HttpsError(\"unauthenticated\", \"x\"); }\n  await db.doc(`users/${data.uid}`).delete();\n});\n";
    assert!(auth_rows(&run_functions(&package(src))).is_empty());
    // The same v1 callable without the check is a candidate.
    let bare = src.replace(
        "if (!context.auth) { throw new functions.https.HttpsError(\"unauthenticated\", \"x\"); }",
        "",
    );
    assert_eq!(auth_rows(&run_functions(&package(&bare))).len(), 1);
}

#[test]
fn callable_using_a_require_auth_helper_is_silent() {
    let src = format!(
        "{HEAD_V2}export const deleteAccount = onCall(async (request) => {{\n  requireAuth(request);\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
}

#[test]
fn callable_wrapped_by_with_auth_is_silent() {
    let src = format!(
        "{HEAD_V2}export const deleteAccount = onCall(withAuth(async (request) => {{ await db.doc(`users/${{request.data.uid}}`).delete(); }}));\n"
    );
    assert!(auth_rows(&run_functions(&package(&src))).is_empty());
    let unwrapped = src.replace("withAuth", "withLogging");
    assert_eq!(auth_rows(&run_functions(&package(&unwrapped))).len(), 1);
}

#[test]
fn twin_scheduled_and_firestore_triggers_are_never_candidates() {
    let src = "import { onSchedule } from \"firebase-functions/v2/scheduler\";\nimport { onDocumentWritten } from \"firebase-functions/v2/firestore\";\nimport { getFirestore } from \"firebase-admin/firestore\";\nconst db = getFirestore();\nexport const nightly = onSchedule(\"every day 00:00\", async () => { await db.collection(\"a\").add({}); });\nexport const mirror = onDocumentWritten(\"a/{id}\", async () => { await db.collection(\"b\").add({}); });\n";
    assert!(auth_rows(&run_functions(&package(src))).is_empty());
}

#[test]
fn a_python_functions_package_is_not_assessed_rather_than_clean() {
    let f = files(&[
        (
            "functions/requirements.txt",
            "firebase-functions\nfirebase-admin\n",
        ),
        (
            "functions/main.py",
            "from firebase_functions import https_fn\n",
        ),
    ]);
    let all = run_functions(&f);
    assert_eq!(all.len(), 1, "{all:#?}");
    assert_eq!(all[0].grade, ViolationGrade::NotAssessed);
    assert_eq!(all[0].severity, SEVERITY_INFO);
    assert!(all[0].message.contains("Python"), "{}", all[0].message);
    assert!(!FirebaseFunctionsChecker.config_unsatisfied_for(&RepoView {
        spec: "t/r",
        files: &f,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    }));
}

#[test]
fn test_files_inside_the_package_are_skipped() {
    let f = files(&[
        ("functions/package.json", MANIFEST),
        (
            "functions/src/index.test.ts",
            &format!("{HEAD_V2}export const a = onRequest(async (req, res) => {{ await db.collection(\"x\").add(1); }});\n"),
        ),
    ]);
    assert!(handlers(&f).is_empty());
}

#[test]
fn the_functions_checker_is_a_scan_rule_not_a_write_time_bounce() {
    assert!(!FirebaseFunctionsChecker.runs_at_write_time());
    assert!(FirebaseFunctionsChecker.advisory_coexisting());
    assert!(!FirebaseFunctionsChecker.defects_need_review());
}

/// Review of #1221: a callback written in place that lets everybody in was read as `Decides` and
/// went silent. Each form now reports: `Open` when it never looks at its first parameter,
/// `SignedIn` when it looks at it but reads no claim and no second parameter.
#[test]
fn callable_whose_in_place_policy_lets_everybody_in_is_reported() {
    for (policy, expect) in [
        (
            "authPolicy: function () { return true; }",
            "unauthenticated client can call it",
        ),
        (
            "authPolicy() { return true; }",
            "unauthenticated client can call it",
        ),
        (
            "authPolicy: () => Promise.resolve(true)",
            "unauthenticated client can call it",
        ),
        (
            "authPolicy: (auth) => { logger.info(auth?.uid); return true; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => { if (!auth) return false; return true; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => auth != null && auth.uid != null",
            "any signed in user",
        ),
        ("authPolicy: ({ uid }) => !!uid", "any signed in user"),
    ] {
        let src = format!(
            "{HEAD_V2}export const deleteAccount = onCall({{ {policy} }}, async (request) => {{\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
        );
        let all = run_functions(&package(&src));
        let rows = auth_rows(&all);
        assert_eq!(rows.len(), 1, "{policy}: {all:#?}");
        assert!(
            rows[0].message.contains(expect),
            "{policy}: {}",
            rows[0].message
        );
    }
}

/// App Check verification split over two lines, or reached through a variable, is still App Check:
/// it must be recognised, not read as a check of the caller that silences the function.
#[test]
fn app_check_over_two_lines_or_through_a_name_is_recognised() {
    for call in [
        "const t = req.header(\"X-Firebase-AppCheck\"); await getAppCheck()\n    .verifyToken(t);",
        "const ac = getAppCheck(); const t = req.header(\"X-Firebase-AppCheck\"); await ac.verifyToken(t);",
        "const ac = admin.appCheck(); const t = req.header(\"X-Firebase-AppCheck\"); await ac.verifyToken(t);",
        "const ac: AppCheck = getAppCheck(); const t = req.header(\"X-Firebase-AppCheck\"); await ac.verifyToken(t);",
    ] {
        let src = format!(
            "{HEAD_V2}export const createOrder = onRequest(async (req, res) => {{ {call} await db.collection(\"orders\").add(req.body); res.send(1); }});\n"
        );
        let all = run_functions(&package(&src));
        let rows = auth_rows(&all);
        assert_eq!(rows.len(), 1, "{call}: {all:#?}");
        assert!(
            rows[0].message.contains("does not say which user sent it"),
            "{call}: {}",
            rows[0].message
        );
    }
}

/// Second review of #1221: a policy that really decides was reported with a wrong sentence, because
/// a type stayed part of the parameter's name and only a claim or the input counted as a decision.
#[test]
fn callable_whose_in_place_policy_decides_is_silent() {
    for policy in [
        // The owner, in TypeScript.
        "authPolicy: (auth: AuthData | undefined, data: Input) => auth?.uid === data.uid",
        "authPolicy: (auth: AuthData | undefined, data: Input): boolean => auth?.uid === data.uid",
        "authPolicy: async (auth: AuthData, data: Input): Promise<boolean> => auth.uid === data.uid",
        "authPolicy: async function (auth: AuthData, data: Input) { return auth.uid === data.uid; }",
        "authPolicy: function (auth: AuthData, data: Input): boolean { return auth.uid === data.uid; }",
        "authPolicy(auth: AuthData, data: Input): boolean { return auth.uid === data.uid; }",
        "authPolicy: (auth?: AuthData, data?: Input) => auth?.uid === data?.uid",
        // The owner, with the input taken apart.
        "authPolicy: (auth, { uid }) => auth?.uid === uid",
        "authPolicy: (auth, { uid: owner = \"\" }: Input) => auth?.uid === owner",
        // A fixed list or a fixed id.
        "authPolicy: (auth) => ADMINS.includes(auth?.uid)",
        "authPolicy: (auth: AuthData) => ADMINS.includes(auth!.uid)",
        "authPolicy: (auth) => ADMINS[auth.uid] === true",
        "authPolicy: ({ uid }) => ADMINS.has(uid)",
        "authPolicy: (auth) => { const uid = auth?.uid; return ADMINS.includes(uid); }",
        "authPolicy: (auth) => auth?.uid === process.env.OWNER_UID",
        "authPolicy: (auth) => process.env.OWNER_UID === auth?.uid",
        // The same in strict mode, where the id may be missing.
        "authPolicy: (auth) => ADMINS.has(auth?.uid ?? \"\")",
        "authPolicy: (auth) => ADMINS.includes(auth?.uid || '')",
        "authPolicy: (auth) => ADMINS.includes(auth?.uid as string)",
        "authPolicy: (auth) => (auth?.uid ?? \"\") === OWNER",
        "authPolicy: (auth) => { return (auth?.uid ?? \"\") === OWNER; }",
        "authPolicy: (auth) => { const uid = auth?.uid ?? \"\"; return ADMINS.has(uid); }",
        "authPolicy: (auth) => { switch (auth?.uid) { case OWNER: return true; default: return false; } }",
        "authPolicy: (auth) => auth?.uid.startsWith(\"svc-\")",
        // Another function or a record decides.
        "authPolicy: async (auth) => { await assertAdmin(auth); return true; }",
        "authPolicy: async (auth) => isAdmin(auth)",
        "authPolicy: async (auth) => isAdmin({ uid: auth.uid })",
        "authPolicy: async (auth) => (await db.doc(`admins/${auth.uid}`).get()).exists",
        "authPolicy: async (auth) => (await db.doc(\"admins/\" + auth.uid).get()).exists",
    ] {
        let src = format!(
            "{HEAD_V2}export const deleteAccount = onCall({{ {policy} }}, async (request) => {{\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
        );
        let all = run_functions(&package(&src));
        assert!(auth_rows(&all).is_empty(), "{policy}: {all:#?}");
    }
}

/// The near neighbors of the policies above: each lets in more than the owner or a role.
#[test]
fn callable_whose_typed_policy_decides_nothing_is_reported_with_the_right_sentence() {
    for (policy, expect) in [
        (
            "authPolicy: (auth: AuthData) => !!auth",
            "any signed in user",
        ),
        (
            "authPolicy: (auth: AuthData | undefined): boolean => auth !== undefined",
            "any signed in user",
        ),
        ("authPolicy: (_auth) => !!_auth", "any signed in user"),
        ("authPolicy: (auth) => Boolean(auth)", "any signed in user"),
        (
            "authPolicy: (auth) => Boolean(auth?.uid)",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => Promise.resolve(auth != null)",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => auth?.uid !== \"\"",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => typeof auth !== \"undefined\"",
            "any signed in user",
        ),
        ("authPolicy: (auth) => null !== auth", "any signed in user"),
        (
            "authPolicy: (auth) => { if (auth) { return true; } return false; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => { console.log(`caller ${auth.uid}`); return true; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth, data) => { logger.info(\"input\", data); return !!auth; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => !!(auth?.uid ?? \"\")",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => (auth?.uid ?? \"\") !== \"\"",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => { log(auth.uid); return true; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => { Sentry.setUser({ id: auth.uid }); return true; }",
            "any signed in user",
        ),
        (
            "authPolicy: (auth) => isSignedIn(auth)",
            "any signed in user",
        ),
        (
            "authPolicy: (auth: AuthData, data: Input) => true",
            "unauthenticated client can call it",
        ),
        (
            "authPolicy: (auth, { uid }) => true",
            "unauthenticated client can call it",
        ),
        (
            "authPolicy: function (auth: AuthData): boolean { return true; }",
            "unauthenticated client can call it",
        ),
        (
            "authPolicy(auth) { return true; }, before: (uid) => ADMINS.includes(uid)",
            "unauthenticated client can call it",
        ),
    ] {
        let src = format!(
            "{HEAD_V2}export const deleteAccount = onCall({{ {policy} }}, async (request) => {{\n  await db.doc(`users/${{request.data.uid}}`).delete();\n}});\n"
        );
        let all = run_functions(&package(&src));
        let rows = auth_rows(&all);
        assert_eq!(rows.len(), 1, "{policy}: {all:#?}");
        assert!(
            rows[0].message.contains(expect),
            "{policy}: {}",
            rows[0].message
        );
    }
}
