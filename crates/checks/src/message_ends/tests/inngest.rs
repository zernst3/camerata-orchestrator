//! Inngest: events that start background functions.

use super::{linked, repo, repos};

const CLIENT: (&str, &str) = (
    "inngest/client.ts",
    "import { Inngest } from \"inngest\";\nexport const inngest = new Inngest({ id: \"shop\" });\n",
);

const SENDER: (&str, &str) = (
    "app/checkout.ts",
    "import { inngest } from \"../inngest/client\";\n\
     export async function pay(order) {\n\
     \x20 await inngest.send({ name: \"shop/order.paid\", data: { orderId: order.id } });\n\
     }\n",
);

/// Version 3 names the trigger in the second argument.
fn v3(event: &str) -> String {
    format!(
        "import {{ inngest }} from \"./client\";\n\
         export const ship = inngest.createFunction(\n\
         \x20 {{ id: \"ship\" }},\n\
         \x20 {{ event: \"{event}\" }},\n\
         \x20 async ({{ event, step }}) => {{\n\
         \x20   await step.run(\"ship\", () => shipOrder(event.data.orderId));\n\
         \x20 }},\n\
         );\n"
    )
}

/// Version 4 names it in the first one.
fn v4(event: &str) -> String {
    format!(
        "import {{ inngest }} from \"./client\";\n\
         export const ship = inngest.createFunction(\n\
         \x20 {{ id: \"ship\", triggers: [{{ event: \"{event}\" }}] }},\n\
         \x20 async ({{ event, step }}) => {{\n\
         \x20   await step.run(\"ship\", () => shipOrder(event.data.orderId));\n\
         \x20 }},\n\
         );\n"
    )
}

#[test]
fn a_renamed_event_is_found_in_both_versions_and_the_twins_are_silent() {
    for (write, line) in [(v3 as fn(&str) -> String, 4), (v4, 3)] {
        let wrong = write("shop/order.payed");
        let seen = repo(&[CLIENT, SENDER, ("inngest/ship.ts", &wrong)]);
        assert_eq!(
            seen.differences(),
            linked(
                "Spelling",
                "app/checkout.ts:3 Sends shop/order.paid",
                &format!("inngest/ship.ts:{line} Receives shop/order.payed")
            )
        );
        let right = write("shop/order.paid");
        repo(&[CLIENT, SENDER, ("inngest/ship.ts", &right)]).is_right();
    }
}

#[test]
fn an_event_that_starts_nothing_is_found() {
    let ship = v3("shop/order.paid");
    let seen = repo(&[
        CLIENT,
        SENDER,
        ("inngest/ship.ts", &ship),
        ("app/refund.ts", "import { inngest } from \"../inngest/client\";\nexport const refund = (id) => inngest.send({ name: \"shop/refund.asked\", data: { id } });\n"),
    ]);
    assert_eq!(
        seen.differences(),
        ["NobodyReceives: app/refund.ts:2 Sends shop/refund.asked"]
    );
}

#[test]
fn a_function_for_an_event_that_nothing_sends_is_found() {
    let ship = v3("shop/order.paid");
    let stock = v4("shop/stock.counted");
    let seen = repo(&[
        CLIENT,
        SENDER,
        ("inngest/ship.ts", &ship),
        ("inngest/stock.ts", &stock),
    ]);
    assert_eq!(
        seen.differences(),
        ["NobodySends: inngest/stock.ts:3 Receives shop/stock.counted"]
    );
}

/// Every way to write it correctly.
#[test]
fn correct_code_is_silent_however_it_is_written() {
    let paid = v3("shop/order.paid");
    let cases: &[(&str, &[(&str, &str)])] = &[
        (
            "a list of events, and events made from a list",
            &[
                ("app/a.ts", "import { inngest } from \"../inngest/client\";\nawait inngest.send([{ name: \"shop/order.paid\", data: {} }, { name: \"shop/mail.asked\", data: {} }]);\nawait inngest.send(users.map((u) => ({ name: \"shop/user.told\", data: { u } })));\nconst more = [];\nfor (const x of all) more.push({ name: \"shop/more\", data: x });\nawait inngest.send(more);\n"),
                ("inngest/b.ts", "import { inngest } from \"./client\";\nexport const b = inngest.createFunction({ id: \"b\" }, [{ event: \"shop/mail.asked\" }, { event: \"shop/user.told\" }, { event: \"shop/more\" }], async () => {});\n"),
                ("inngest/ship.ts", &paid),
            ],
        ),
        (
            "waitForEvent, cancelOn and sendEvent in a step",
            &[
                SENDER,
                ("app/a.ts", "import { inngest } from \"../inngest/client\";\ninngest.send({ name: \"shop/order.packed\", data: {} });\ninngest.send({ name: \"shop/order.cancelled\", data: {} });\n"),
                ("inngest/b.ts", "import { inngest } from \"./client\";\nexport const b = inngest.createFunction(\n  { id: \"b\", cancelOn: [{ event: \"shop/order.cancelled\", match: \"data.id\" }] },\n  { event: \"shop/order.paid\" },\n  async ({ step }) => {\n    await step.waitForEvent(\"wait\", { event: \"shop/order.packed\", timeout: \"1d\" });\n    await step.sendEvent(\"done\", { name: \"shop/order.done\", data: {} });\n  },\n);\n"),
                ("inngest/c.ts", "import { inngest } from \"./client\";\nexport const c = inngest.createFunction({ id: \"c\", triggers: { event: \"shop/order.done\" } }, async () => {});\n"),
            ],
        ),
        (
            "an event type of version 4",
            &[
                ("inngest/events.ts", "import { eventType } from \"inngest\";\nexport const orderPaid = eventType(\"shop/order.paid\", { schema });\n"),
                ("app/a.ts", "import { inngest } from \"../inngest/client\";\nimport { orderPaid } from \"../inngest/events\";\nawait inngest.send(orderPaid.create({ id }));\n"),
                ("inngest/b.ts", "import { inngest } from \"./client\";\nimport { orderPaid } from \"./events\";\nexport const b = inngest.createFunction({ id: \"b\", triggers: [orderPaid] }, async () => {});\n"),
            ],
        ),
        (
            "a schedule, and an event of Inngest itself",
            &[
                SENDER,
                ("inngest/ship.ts", &paid),
                ("inngest/b.ts", "import { cron } from \"inngest\";\nimport { inngest } from \"./client\";\nexport const a = inngest.createFunction({ id: \"a\" }, { cron: \"0 8 * * *\" }, async () => {});\nexport const b = inngest.createFunction({ id: \"b\" }, { event: \"inngest/function.failed\" }, async () => {});\nexport const c = inngest.createFunction({ id: \"c\", triggers: [cron(\"0 9 * * *\")] }, async () => {});\n"),
            ],
        ),
        (
            "a wildcard",
            &[
                SENDER,
                ("inngest/b.ts", "import { inngest } from \"./client\";\nexport const b = inngest.createFunction({ id: \"b\" }, { event: \"shop/*\" }, async () => {});\n"),
            ],
        ),
        (
            "a helper that sends, given its events by its callers",
            &[
                ("lib/track.ts", "import { inngest } from \"../inngest/client\";\nexport const track = (name: string, data: object) => inngest.send({ name, data });\nexport class Bus {\n  constructor(private client = inngest) {}\n}\n"),
                ("app/a.ts", "import { track } from \"../lib/track\";\ntrack(\"shop/order.paid\", {});\n"),
                ("inngest/ship.ts", &paid),
            ],
        ),
        (
            "an old name with the same function as a new one",
            &[
                SENDER,
                ("inngest/b.ts", "import { inngest } from \"./client\";\nexport const b = inngest.createFunction({ id: \"b\" }, [{ event: \"shop/order.paid\" }, { event: \"shop/payment\" }], async () => {});\n"),
            ],
        ),
        (
            "a function that another one starts directly",
            &[
                SENDER,
                ("inngest/ship.ts", &paid),
                ("inngest/b.ts", "import { inngest } from \"./client\";\nexport const label = inngest.createFunction({ id: \"label\" }, { event: \"shop/label\" }, async () => {});\nexport const b = inngest.createFunction({ id: \"b\" }, { event: \"shop/order.paid\" }, async ({ step }) => {\n  await step.invoke(\"label\", { function: label, data: {} });\n});\n"),
            ],
        ),
    ];
    for (what, files) in cases {
        println!("{what}");
        let mut all = vec![CLIENT];
        all.extend_from_slice(files);
        let seen = repo(&all);
        assert_eq!(seen.differences(), Vec::<String>::new());
        if !what.contains("directly") {
            seen.is_right();
        }
    }
}

#[test]
fn an_event_that_a_webhook_may_send_is_not_compared() {
    let paid = v3("shop/order.paid");
    let stripe = v3("stripe/charge.succeeded");
    repo(&[
        CLIENT,
        SENDER,
        ("inngest/ship.ts", &paid),
        ("inngest/stripe.ts", &stripe),
    ])
    .is_not_compared("inngest/stripe.ts:4 Receives", "webhook");
}

#[test]
fn an_event_that_only_starts_a_scheduled_function_by_hand_is_not_compared() {
    let paid = v3("shop/order.paid");
    repo(&[
        CLIENT,
        SENDER,
        ("inngest/ship.ts", &paid),
        ("inngest/b.ts", "import { inngest } from \"./client\";\nexport const b = inngest.createFunction({ id: \"b\" }, [{ cron: \"0 8 * * *\" }, { event: \"shop/report.now\" }], async () => {});\n"),
    ])
    .is_not_compared("inngest/b.ts:2 Receives", "schedule");
}

#[test]
fn without_any_function_nothing_is_a_fault() {
    repo(&[CLIENT, SENDER]).is_not_compared("app/checkout.ts:3 Sends", "no other side");
}

#[test]
fn the_function_may_stand_in_another_repository() {
    let ship = v3("shop/order.paid");
    let seen = repos(&[
        ("acme/app", &[CLIENT, SENDER]),
        (
            "acme/jobs",
            &[("inngest/client.ts", CLIENT.1), ("inngest/ship.ts", &ship)],
        ),
    ]);
    seen.is_right();
}

#[test]
fn a_payload_that_is_not_shown_is_not_compared() {
    let paid = v3("shop/order.paid");
    let stock = v3("shop/stock");
    let seen = repo(&[
        CLIENT,
        SENDER,
        ("inngest/ship.ts", &paid),
        ("inngest/stock.ts", &stock),
        ("app/a.ts", "import { inngest } from \"../inngest/client\";\nexport async function POST(request) {\n  await inngest.send(await request.json());\n}\n"),
    ]);
    seen.is_not_compared("inngest/stock.ts:4 Receives", "app/a.ts:3");
}

#[test]
fn a_sender_in_python_hides_what_nothing_else_sends() {
    let paid = v3("shop/order.paid");
    let stock = v3("shop/stock");
    let seen = repo(&[
        CLIENT,
        SENDER,
        ("inngest/ship.ts", &paid),
        ("inngest/stock.ts", &stock),
        ("api/main.py", "import inngest\nclient = inngest.Inngest(app_id=\"shop\")\nclient.send_sync(inngest.Event(name=\"shop/stock\"))\n"),
    ]);
    seen.is_not_compared("inngest/stock.ts:4 Receives", "api/main.py:1");
}

#[test]
fn the_send_of_another_library_is_no_event() {
    let seen = repo(&[
        CLIENT,
        ("app/a.ts", "import { Resend } from \"resend\";\nconst mail = new Resend(\"k\");\nmail.send({ name: \"shop/x\", data: {} });\nmail.emails.send({ name: \"shop/y\", data: {} });\n"),
    ]);
    assert_eq!(seen.ends(""), Vec::<String>::new());
}

#[test]
fn a_client_from_our_own_package_in_another_repository_still_counts() {
    let functions = "import { Inngest } from \"inngest\";\nconst inngest = new Inngest({ id: \"y\" });\ninngest.createFunction({ id: \"a\" }, { event: \"shop/paid\" }, go);\ninngest.createFunction({ id: \"b\" }, { event: \"shop/late\" }, go);\ninngest.send({ name: \"shop/paid\", data: {} });\n";
    let web = [("app/f.ts", functions)];
    assert_eq!(
        repos(&[("acme/web", &web)]).differences(),
        ["NobodySends: app/f.ts:4 Receives shop/late"]
    );
    let jobs = [("packages/jobs/package.json", "{ \"name\": \"@acme/jobs\" }")];
    let app = "import { inngest } from \"@acme/jobs\";\ninngest.send({ name: \"shop/late\", data: {} });\n";
    let admin = [("app/a.ts", app)];
    let seen = repos(&[
        ("acme/web", &web),
        ("acme/jobs", &jobs),
        ("acme/admin", &admin),
    ]);
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert!(seen
        .ends("Inngest")
        .contains(&"app/a.ts:2 Sends shop/late?".to_string()));
}

/// `send({ name: NAMES[kind] })` may well send it: the sentence must not say that nothing does.
#[test]
fn an_event_that_a_name_built_at_run_time_may_be_says_so_and_names_no_webhook() {
    let paid = v3("shop/order.paid");
    let mail = v3("mail/welcome");
    let app = "import { inngest } from \"../inngest/client\";\nexport const tell = (kind) => inngest.send({ name: NAMES[kind], data: {} });\n";
    let files = [
        CLIENT,
        SENDER,
        ("inngest/ship.ts", paid.as_str()),
        ("inngest/mail.ts", mail.as_str()),
    ];
    repo(&files).is_not_compared("inngest/mail.ts:4 Receives", "webhook");
    let mut with = files.to_vec();
    with.push(("app/tell.ts", app));
    repo(&with).is_not_compared("inngest/mail.ts:4 Receives", "at run time could fit");
    let mut with = files.to_vec();
    with.push(("app/tell.py", "import inngest\n"));
    repo(&with).is_not_compared("inngest/mail.ts:4 Receives", "not read (app/tell.py:1)");
}
