use super::*;

fn parse(args: &str) -> Result<Options, String> {
    options(args.split_whitespace().map(str::to_string))
}

#[test]
fn picks_once_and_rejects_unknown_or_missing_arguments() {
    let picked = parse("web --only messages,settings,messages --json worker").unwrap();
    assert_eq!(picked.folders, ["web", "worker"]);
    assert_eq!(picked.checks, [Check::Messages, Check::Settings]);
    assert!(picked.json);
    assert_eq!(parse("web").unwrap().checks, ALL);
    let rest = parse("--only schedules,ai-tools,stored-data web").unwrap();
    assert_eq!(rest.checks, [Check::Schedules, Check::Tools, Check::Stored]);
    for bad in [
        "--json",
        "web --list",
        "-x web",
        "web --only",
        "web --only tools,typo",
        "web --only messages,",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

fn folder(name: &str, files: &[(&str, &str)]) -> Folder {
    Folder {
        name: name.to_string(),
        files: files
            .iter()
            .map(|(path, text)| (path.to_string(), text.to_string()))
            .collect(),
        not_given: Vec::new(),
    }
}

const SEND: &str = r#"import { Queue } from "bullmq";
const mail = new Queue("mail");
export const go = () => mail.add("send-receipt", {});"#;
const RECEIVE: &str = r#"import { Worker } from "bullmq";
new Worker("mail", async (job) => {
  if (job.name === "send-reciept") await receipt(job.data);
});"#;

// The same mistakes as the inspection's shop, including one loose pair of storage keys.
fn shop() -> Folder {
    folder(
        "shop",
        &[
            (
                "package.json",
                r#"{"dependencies":{"next":"16","bullmq":"5"}}"#,
            ),
            ("src/send.ts", SEND),
            ("src/work.ts", RECEIVE),
            (".env.example", "SHOP_URL=\nMAIL_API_KEY=\n"),
            (
                "src/mail.ts",
                "go(process.env.SHOP_URL!);\nmail(process.env.MAIL_KEY!);",
            ),
            (
                "vercel.json",
                r#"{"crons":[{"path":"/api/cron/carts","schedule":"0 3 * * *"}]}"#,
            ),
            (
                "app/api/cron/carts/route.ts",
                "export async function POST() { return Response.json({}); }",
            ),
            (
                "src/chat.ts",
                r#"import OpenAI from "openai";
const client = new OpenAI();
const tools = [{ type: "function", function: { name: "get_order", parameters: {
  type: "object", properties: { orderId: { type: "string" } }, required: ["orderId"]
} } }];
const handlers = { get_order: ({ id }) => load(id) };
export async function answer(messages) {
  const res = await client.chat.completions.create({ model: "m", messages, tools });
  for (const call of res.choices[0].message.tool_calls ?? [])
    await handlers[call.function.name](JSON.parse(call.function.arguments));
}"#,
            ),
            (
                "src/cart.ts",
                "localStorage.setItem('basket', '1');\nconst cart = localStorage.getItem('cart');",
            ),
        ],
    )
}

#[test]
fn shop_has_a_difference_at_both_places_and_storage_only_counts() {
    let app = shop();
    let messages = counts::in_folder(Check::Messages, &app);
    assert_eq!(messages.sides["sent"], 1);
    assert_eq!(messages.sides["received"], 1);
    assert_eq!(messages.held, 2);
    assert_eq!(messages.differences.len(), 1);
    assert!(messages.differences[0].contains("src/send.ts:3"));
    assert!(messages.differences[0].contains("src/work.ts:3"));

    let settings = counts::in_folder(Check::Settings, &app);
    assert_eq!((settings.agree, settings.held), (1, 1));
    assert!(settings.differences[0].contains("src/mail.ts:2"));
    assert!(settings.differences[0].contains(".env.example:2"));

    let schedules = counts::in_folder(Check::Schedules, &app);
    assert_eq!(schedules.certain, 1);
    assert!(schedules.differences[0].contains("vercel.json:1"));
    assert!(schedules.differences[0].contains("route.ts:1"));

    let tools = counts::in_folder(Check::Tools, &app);
    assert_eq!(tools.certain, 1);
    assert!(tools.differences[0].contains("`id`"));
    assert!(tools.differences[0].contains("`orderId`"));
    assert_eq!(tools.differences[0].matches("src/chat.ts:").count(), 2);

    let stored = counts::in_folder(Check::Stored, &app);
    assert_eq!(stored.extra["loose ends"], 2);
    assert_eq!(stored.extra["pairs"], 1);
    assert!(stored.differences.is_empty());
    assert!(stored
        .notes
        .iter()
        .any(|s| s.contains("cart.ts:1") && s.contains("cart.ts:2")));
}

#[test]
fn an_empty_folder_has_only_zero_counts() {
    let app = folder("empty", &[]);
    for check in ALL {
        let result = counts::in_folder(check, &app);
        assert!(result.sides.len() >= 2 && result.sides.values().all(|n| *n == 0));
        assert_eq!((result.agree, result.certain, result.held), (0, 0, 0));
        assert_eq!((result.cant_tell, result.no_other_end), (0, 0));
        assert!(result.differences.is_empty() && result.notes.is_empty());
    }
}

#[test]
fn messages_meet_across_folders() {
    let correct = RECEIVE.replace("reciept", "receipt");
    let send = folder("send", &[("send.ts", SEND)]);
    let receive = folder("receive", &[("work.ts", &correct)]);
    let checks = [Check::Messages, Check::Settings];
    let runs = compare(&checks, vec![send, receive], true);
    assert_eq!(runs.len(), 3);
    let json = serde_json::to_value(runs).unwrap();
    assert_eq!(json[0]["agree"], 2);
    assert_eq!(json[0]["cant_tell"], 0);
    assert_eq!(json[1]["folder"], "send");
    assert_eq!(json[2]["folder"], "receive");
}

#[test]
fn a_missing_folder_stops_only_the_shared_comparison() {
    let checks = [Check::Messages, Check::Schedules];
    let runs = compare(&checks, vec![shop()], false);
    assert_eq!(runs.len(), 2);
    assert!(matches!(runs[0].result, ResultOfRun::Skipped { .. }));
    assert!(matches!(runs[1].result, ResultOfRun::Counted(_)));
}

#[test]
fn an_unread_env_file_only_limits_settings() {
    let mut app = shop();
    app.not_given
        .push((".env.sample".into(), "too large".into()));
    let settings = counts::in_folder(Check::Settings, &app);
    assert_eq!((settings.held, settings.cant_tell), (0, 1));
    assert_eq!(settings.causes.values().sum::<usize>(), 1);
    assert_eq!(counts::in_folder(Check::Schedules, &app).certain, 1);
    app.not_given.push(("more.ts".into(), "too large".into()));
    let schedules = counts::in_folder(Check::Schedules, &app);
    assert_eq!((schedules.certain, schedules.cant_tell), (0, 1));
    let tools = counts::in_folder(Check::Tools, &app);
    assert_eq!(tools.certain, 1);
    assert!(tools.notes.iter().any(|line| line.contains("more.ts")));
    let stored = counts::in_folder(Check::Stored, &app);
    assert_eq!(stored.causes["too large"], 1);
    let messages = counts::messages(&[app]);
    assert_eq!(messages.causes["too large"], 2);
}

#[test]
fn timeout_is_reported_instead_of_empty_counts() {
    let (release, wait) = mpsc::channel::<()>();
    let result = within(Duration::ZERO, move || {
        let _ = wait.recv();
        Counts::default()
    });
    drop(release);
    let run = Run {
        comparison: "messages",
        folder: None,
        elapsed_ms: 0,
        result,
    };
    let json = serde_json::to_value(run).unwrap();
    assert_eq!(json["reason"], "took too long, not compared");
    assert!(json.get("agree").is_none());
}

/// Two faults, a query that the code shows only in part, and a file that was not given.
#[test]
fn the_database_counts_faults_agreements_and_what_is_open() {
    let mut app = folder(
        "shop",
        &[
            (
                "supabase/migrations/0001_start.sql",
                "create table orders (id bigint primary key, due_date date);",
            ),
            (
                "src/orders.ts",
                r#"import { createClient } from "@supabase/supabase-js";
const db = createClient(process.env.SUPABASE_URL!, process.env.KEY!);
export const one = () => db.from("orders").select("id, due_date");
export const two = () => db.from("orders").select("id, note");
export const three = () => db.from("orders").select("id, dueDate");
export const four = (column) => db.from("orders").select("id").eq(column, 1);"#,
            ),
        ],
    );
    let found = counts::in_folder(Check::Database, &app);
    assert_eq!(found.sides["queries"], 4);
    assert_eq!((found.agree, found.certain, found.held), (1, 1, 1));
    assert_eq!(found.cant_tell, 1, "{:?}", found.causes);
    assert!(found.differences[0].starts_with("src/orders.ts:4: column `orders.note`"));
    assert!(found.differences[1].contains("the files have `due_date`"));

    app.not_given.push((
        "supabase/migrations/0002_big.sql".into(),
        "too large".into(),
    ));
    let found = counts::in_folder(Check::Database, &app);
    assert_eq!(found.certain + found.held, 0, "{:?}", found.differences);
    assert_eq!(found.cant_tell, 3);
}
