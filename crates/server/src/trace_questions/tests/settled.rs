//! One small repository for each way a value arrives, with the answer that is right for it.

use serde_json::json;

use super::super::record::Outcome;
use super::support::*;
use crate::engine_discard::{reason_of, TRACED_NO_FAULT};

fn gone(after: &After) {
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    assert!(after.findings.is_empty(), "{:?}", after.lines);
    assert_eq!(after.discarded.len(), 1);
    assert_eq!(reason_of(&after.discarded[0]), Some(TRACED_NO_FAULT));
    assert_eq!(after.traced().outcome, Outcome::NoFault);
}

fn unchanged(after: &After) {
    assert_eq!(after.findings, [open_row()], "{:?}", after.lines);
    assert!(after.discarded.is_empty());
}

#[tokio::test]
async fn a_sender_that_builds_the_value_settles_the_question_with_and_without_an_import() {
    let importing = format!("import {{ clean }} from './jobs/clean';\n{SAFE_CODE}");
    let files: Files<'_> = &[(JOB, JOB_CODE), ("src/finish.ts", &importing)];
    let sender = supplier("1-shop/src/finish.ts", 4, "data: { path: row.path }", "app");
    gone(&run(files, vec![open_row()], says(&[no_fault(&[sender])])).await);

    let files: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];
    let answer = no_fault(&[safe("1-shop/web/finish.ts")]);
    let after = run(files, vec![open_row()], says(&[answer])).await;
    gone(&after);
    let row = &after.discarded[0];
    assert!(
        row.detail
            .contains("from the app itself at web/finish.ts:3"),
        "{}",
        row.detail
    );
    assert_eq!(after.ledger.discarded().by_reason[TRACED_NO_FAULT], 1);
}

#[tokio::test]
async fn of_two_senders_the_unsafe_one_decides_and_cannot_be_left_out() {
    let files: Files<'_> = &[
        (JOB, JOB_CODE),
        ("web/finish.ts", SAFE_CODE),
        ("web/again.ts", UNSAFE_CODE),
    ];
    let both = [
        safe("1-shop/web/finish.ts"),
        unsafe_one("1-shop/web/again.ts"),
    ];
    let after = run(files, vec![open_row()], says(&[fault(&both, "high")])).await;
    assert_eq!(after.findings[0].severity, "high", "{:?}", after.lines);

    // Left out the first time: the code's search names it, and the second answer has it.
    let first = no_fault(&both[..1]);
    let agent = says(std::slice::from_ref(&first)).with_again(writes(&[fault(&both, "high")]));
    let after = run(files, vec![open_row()], agent.clone()).await;
    assert_eq!(after.findings[0].severity, "high");
    let asked = agent.messages().join("\n");
    assert!(asked.contains("1-shop/web/again.ts line 2"), "{asked}");

    // Left out again, or passed over: the question stays open.
    let after = run(files, vec![open_row()], says(std::slice::from_ref(&first))).await;
    unchanged(&after);
    assert!(
        after.open().contains("web/again.ts line 2"),
        "{}",
        after.open()
    );
    let passed = json!([{ "path": "1-shop/web/again.ts", "line": 2, "why": "an old one" }]);
    let passed = with(first, "not_suppliers", passed);
    unchanged(&run(files, vec![open_row()], says(&[passed])).await);
    // Both named, and the unsafe one said to be fine.
    let after = run(files, vec![open_row()], says(&[no_fault(&both)])).await;
    unchanged(&after);
    let lied = [
        both[0].clone(),
        supplier("1-shop/web/again.ts", 2, "path: req.body.path", "app"),
    ];
    unchanged(&run(files, vec![open_row()], says(&[no_fault(&lied)])).await);
}

#[tokio::test]
async fn a_sender_in_another_repository_counts() {
    let shop: Files<'_> = &[(JOB, JOB_CODE), ("web/finish.ts", SAFE_CODE)];
    let admin: Files<'_> = &[("src/again.ts", UNSAFE_CODE)];
    let repos = [(SHOP, shop), ("acme/admin", admin)];
    let of = |answer| {
        let controls = crate::cost_cap::RunControls::default();
        run_with(
            &repos,
            vec![open_row()],
            says(&[answer]),
            controls,
            None,
            0.0,
        )
    };
    // Folders are in the order of the names: 1-admin, 2-shop.
    let ours = safe("2-shop/web/finish.ts");
    let theirs = unsafe_one("1-admin/src/again.ts");
    let after = of(no_fault(std::slice::from_ref(&ours))).await;
    unchanged(&after);
    assert!(after.open().contains("1-admin/src/again.ts line 2"));
    let after = of(fault(&[ours, theirs], "high")).await;
    let text = &after.findings[0].detail;
    assert!(text.contains("src/again.ts:2 in acme/admin"), "{text}");
    assert!(text.contains("web/finish.ts:3: "), "{text}");
    assert!(!text.contains("1-admin/"), "{text}");
    let theirs = &after.traced().suppliers[1];
    assert_eq!((theirs.repo.as_str(), theirs.line), ("acme/admin", 2));
    assert_eq!(theirs.quote, "data: { path: req.body.path }");
    assert!(!after.traced().no_supplier_found);
}

#[tokio::test]
async fn an_event_that_nobody_sends_is_a_check_for_a_person() {
    let files: Files<'_> = &[(JOB, JOB_CODE)];
    let after = run(files, vec![open_row()], says(&[no_fault(&[])])).await;
    unchanged(&after);
    // A place that is no sender does not help.
    let itself = supplier(
        "1-shop/src/jobs/clean.ts",
        4,
        "event: 'file/uploaded'",
        "app",
    );
    unchanged(&run(files, vec![open_row()], says(&[no_fault(&[itself])])).await);

    let after = run(files, vec![open_row()], says(&[cannot_tell(&[], "high")])).await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "high");
    let expected = "This is high if somebody outside can send the event, because the job then \
                    deletes any file they name. It is no problem if only the app holds the key. To \
                    find out, look at the keys of the event service in its dashboard.";
    assert!(row.detail.ends_with(expected), "{}", row.detail);
    assert!(after.traced().no_supplier_found);
    let check = after.traced().check.as_ref().unwrap();
    assert_eq!(check.what, "who may send the event");
    let severities: Vec<_> = check
        .answers
        .iter()
        .map(|a| a.severity.as_deref())
        .collect();
    assert_eq!(severities, [Some("high"), None]);
}

const HOOK: &str = "src/api/hook.ts";
const SIGNED: &str = "app.post('/api/hook', async (req, res) => {
  if (!verifySignature(req.headers['x-signature'], req.rawBody)) return res.sendStatus(401);
  await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });
});
";
const NOT_SIGNED: &str = "app.post('/api/hook', async (req, res) => {
  log('hook');
  await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });
});
";

#[tokio::test]
async fn a_webhook_is_as_good_as_its_signature_check() {
    let sender = || {
        supplier(
            "1-shop/src/api/hook.ts",
            3,
            "path: req.body.path",
            "other_system",
        )
    };
    let signed = behind(sender(), "signature", 2, "verifySignature(req.headers");
    let files: Files<'_> = &[(JOB, JOB_CODE), (HOOK, SIGNED)];
    gone(
        &run(
            files,
            vec![open_row()],
            says(&[no_fault(std::slice::from_ref(&signed))]),
        )
        .await,
    );
    // A login says nothing about the value, and no barrier at all says less.
    let login = behind(sender(), "login", 2, "verifySignature(req.headers");
    unchanged(&run(files, vec![open_row()], says(&[no_fault(&[login])])).await);
    unchanged(&run(files, vec![open_row()], says(&[no_fault(&[sender()])])).await);
    // The signature check has to stand there.
    let files: Files<'_> = &[(JOB, JOB_CODE), (HOOK, NOT_SIGNED)];
    let after = run(files, vec![open_row()], says(&[no_fault(&[signed])])).await;
    unchanged(&after);
    assert!(after.open().contains("does not stand there"));
    let after = run(
        files,
        vec![open_row()],
        says(&[fault(&[sender()], "critical")]),
    )
    .await;
    assert_eq!(after.findings[0].severity, "critical");
}

const HELPER: &str = "src/lib/paths.ts";
const HELPER_CODE: &str = "export function removeFile(path: string) {
  return fs.unlink(path);
}
";

#[tokio::test]
async fn a_helper_that_trusts_its_caller_is_followed_to_every_call() {
    let row = || {
        open_at(
            HELPER,
            2,
            "Whether the callers check the path is not settled.",
        )
    };
    let by_name = json!([{ "kind": "function", "name": "removeFile" }]);
    let of = |s: &[_]| with(no_fault(s), "reached_by", by_name.clone());
    let safe_call = "import { removeFile } from './lib/paths';
export const drop = async (id) => removeFile((await db.files.find(id)).path);
";
    let unsafe_call = "import { removeFile } from './lib/paths';
export const drop = (req) => removeFile(req.query.path);
";
    let quote = "removeFile((await db.files.find(id)).path)";
    let first = supplier("1-shop/src/a.ts", 2, quote, "app");
    let files: Files<'_> = &[(HELPER, HELPER_CODE), ("src/a.ts", safe_call)];
    gone(
        &run(
            files,
            vec![row()],
            says(&[of(std::slice::from_ref(&first))]),
        )
        .await,
    );

    let files: Files<'_> = &[
        (HELPER, HELPER_CODE),
        ("src/a.ts", safe_call),
        ("src/b.ts", unsafe_call),
    ];
    let after = run(
        files,
        vec![row()],
        says(&[of(std::slice::from_ref(&first))]),
    )
    .await;
    assert_eq!(after.findings, [row()]);
    assert!(after.open().contains("src/b.ts line 2"), "{}", after.open());
    // A test that calls it supplies nothing in the running app.
    let files: Files<'_> = &[
        (HELPER, HELPER_CODE),
        ("src/a.ts", safe_call),
        ("src/b.test.ts", unsafe_call),
    ];
    gone(&run(files, vec![row()], says(&[of(&[first])])).await);
}

#[tokio::test]
async fn a_logged_payload_is_rated_by_what_it_holds() {
    let job = "export const mail = inngest.createFunction(
  { id: 'mail' },
  { event: 'mail/send' },
  async ({ event }) => { console.log(event.data); },
);
";
    let sender = "export const invite = (user) =>
  inngest.send({ name: 'mail/send', data: { link: confirmationLink(user) } });
";
    let files: Files<'_> = &[("src/mail.ts", job), ("web/invite.ts", sender)];
    let row = open_at(
        "src/mail.ts",
        4,
        "What the logged event holds is not settled.",
    );
    let link = supplier(
        "1-shop/web/invite.ts",
        2,
        "link: confirmationLink(user)",
        "app",
    );
    let by = json!([{ "kind": "event", "name": "mail/send" }]);
    let answer = with(fault(&[link], "high"), "reached_by", by);
    let answer = with(
        answer,
        "why",
        json!("the log then holds a link that signs its reader in"),
    );
    let after = run(files, vec![row], says(&[answer])).await;
    let row = &after.findings[0];
    assert_eq!(row.severity, "high");
    let end = "The log then holds a link that signs its reader in.";
    assert!(row.detail.ends_with(end), "{}", row.detail);
}

#[tokio::test]
async fn an_address_behind_a_gateway_is_no_problem_only_when_the_code_shows_the_check() {
    let route = "app.post('/internal/price', async (req, res) => {
  await setPrice(req.body.price);
});
";
    let gateway = "export const price = (req) =>
  fetch(`${INTERNAL}/internal/price`, { method: 'POST', body: priceSchema.parse(req.body) });
";
    let files: Files<'_> = &[("src/price.ts", route), ("gateway/price.ts", gateway)];
    let row = || {
        open_at(
            "src/price.ts",
            2,
            "Whether only the gateway reaches this is not settled.",
        )
    };
    let by = json!([{ "kind": "address", "name": "/internal/price" }]);
    let call = supplier(
        "1-shop/gateway/price.ts",
        2,
        "fetch(`${INTERNAL}/internal/price`",
        "app",
    );
    let answer = |s| with(no_fault(&[s]), "reached_by", by.clone());
    // The gateway checks the value, but nothing shows that the address is closed to others.
    let after = run(files, vec![row()], says(&[answer(call.clone())])).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    let checked = behind(call.clone(), "check", 2, "priceSchema.parse(req.body)");
    let open = with(answer(checked.clone()), "others_can_send", json!("unknown"));
    let after = run(files, vec![row()], says(&[open])).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    let can = with(cannot_tell(&[checked], "medium"), "reached_by", by);
    let after = run(files, vec![row()], says(&[can])).await;
    assert_eq!(after.traced().outcome, Outcome::CannotTell);
    assert!(after.findings[0].detail.contains("This is medium if"));
}

#[tokio::test]
async fn a_value_that_is_handed_on_is_followed_through_every_name() {
    // The event is sent by a helper, and the helper is called with what a request holds.
    let helper = "export const announce = (path) =>
  inngest.send({ name: 'file/uploaded', data: { path } });
";
    let caller = "import { announce } from './announce';
export const upload = (req) => announce(req.body.path);
";
    let files: Files<'_> = &[
        (JOB, JOB_CODE),
        ("src/announce.ts", helper),
        ("src/upload.ts", caller),
    ];
    let by = json!([
        { "kind": "event", "name": "file/uploaded" },
        { "kind": "function", "name": "announce" },
    ]);
    let hands_on = json!([{ "path": "1-shop/src/announce.ts", "line": 2, "why": "hands it on" }]);
    let source = supplier(
        "1-shop/src/upload.ts",
        2,
        "announce(req.body.path)",
        "outside",
    );
    let answer = with(
        fault(std::slice::from_ref(&source), "low"),
        "reached_by",
        by.clone(),
    );
    // A lower rating needs every place: the helper is one of them.
    let after = run(files, vec![open_row()], says(std::slice::from_ref(&answer))).await;
    unchanged(&after);
    let complete = with(answer, "not_suppliers", hands_on.clone());
    let after = run(files, vec![open_row()], says(&[complete])).await;
    // Then the fault is confirmed. Nothing disproves what its rating rests on, so that stays.
    assert_eq!(after.findings[0].severity, "medium", "{:?}", after.lines);
    assert!(after.traced().keeps_rating.is_some());
    // Without the second name the helper is a sender like any other.
    let short = with(no_fault(&[source]), "not_suppliers", hands_on);
    unchanged(&run(files, vec![open_row()], says(&[short])).await);
}

#[tokio::test]
async fn a_name_in_shared_constants_and_a_helper_that_sends_it_hide_no_sender() {
    let names = "export const EVENTS = {
  fileUploaded: 'file/uploaded',
} as const;
";
    let job = format!(
        "import {{ EVENTS }} from '@shop/names';\n{}",
        JOB_CODE.replace("'file/uploaded'", "EVENTS.fileUploaded")
    );
    let helper = "import { EVENTS } from '@shop/names';
export const queueCleaning = (path: string) =>
  inngest.send({ name: EVENTS.fileUploaded, data: { path } });
";
    let caller = "export const POST = async (req) => queueCleaning(req.headers.get('x-path'));\n";
    let files: Files<'_> = &[
        ("packages/names/index.ts", names),
        (JOB, &job),
        ("packages/queue/index.ts", helper),
        ("web/route.ts", caller),
    ];
    let row = || open_at(JOB, 7, "The senders of this event are outside this part.");
    // The helper alone, said to build the path: its own parameter is no proof of that.
    let helper_place = "1-shop/packages/queue/index.ts";
    let by = json!([
        { "kind": "event", "name": "file/uploaded" },
        { "kind": "function", "name": "queueCleaning" },
    ]);
    let hands_on = json!([{ "path": helper_place, "line": 3, "why": "hands the path on" }]);
    let of = |answer| {
        with(
            with(answer, "reached_by", by.clone()),
            "not_suppliers",
            hands_on.clone(),
        )
    };
    let source = |from| {
        let quote = "queueCleaning(req.headers.get('x-path'))";
        supplier("1-shop/web/route.ts", 1, quote, from)
    };
    let after = run(files, vec![row()], says(&[of(no_fault(&[source("app")]))])).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    assert!(after.open().contains("takes it out of"), "{}", after.open());
    let after = run(
        files,
        vec![row()],
        says(&[of(fault(&[source("outside")], "high"))]),
    )
    .await;
    assert_eq!(after.findings[0].severity, "high", "{:?}", after.lines);
    // Nobody named: the code's search has the helper.
    let after = run(files, vec![row()], says(&[no_fault(&[])])).await;
    assert_eq!(after.findings, [row()]);
    let agent = says(&[no_fault(&[source("app")])]);
    let asked = agent.clone();
    run(files, vec![row()], agent).await;
    let asked = asked.messages().join("");
    assert!(asked.contains("packages/queue/index.ts line 3"), "{asked}");
}

#[tokio::test]
async fn the_command_line_backend_gives_the_same_as_the_api() {
    let files: Files<'_> = &[(JOB, JOB_CODE), ("web/again.ts", UNSAFE_CODE)];
    let on = |backend| async move {
        let answer = fault(&[unsafe_one("1-shop/web/again.ts")], "high");
        let controls = crate::cost_cap::RunControls::default();
        let (repos, rows) = ([(SHOP, files)], vec![open_row()]);
        run_on(&backend, &repos, rows, says(&[answer]), controls, None, 0.0).await
    };
    let api = on(crate::llm::BackendResolution::Api).await;
    let cli = on(crate::llm::BackendResolution::Cli).await;
    assert_eq!(cli.findings, api.findings);
    assert_eq!(cli.lines, api.lines);
    assert_eq!(cli.findings[0].severity, "high");
}
