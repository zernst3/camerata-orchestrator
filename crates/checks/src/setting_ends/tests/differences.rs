use super::{app, compared, compared_in, lines, SEND, SILENT};
use crate::setting_ends::form::Kind;

const BASE: &str = "SHOP_URL=\nSHOP_KEY=\n";

fn with_example(set: &str) -> Vec<String> {
    let example = format!("{BASE}{set}");
    let base = "export const a = new Shop(process.env.SHOP_URL!, process.env.SHOP_KEY!);";
    lines(&compared(&[
        (".env.example", &example),
        ("src/base.ts", base),
        ("src/app.ts", SEND),
    ]))
}

#[test]
fn a_needed_name_that_the_example_leaves_out_is_found_and_a_named_one_is_not() {
    assert_eq!(
        with_example(""),
        ["missing: MAIL_API_KEY @ src/app.ts:1 and .env.example:1"]
    );
    assert_eq!(with_example("MAIL_API_KEY=\n"), SILENT);
}

#[test]
fn two_names_that_were_meant_to_be_one_are_found() {
    let found = |set: &str| {
        [format!(
            "other name: MAIL_API_KEY @ src/app.ts:1 and {set} @ .env.example:3"
        )]
    };
    for set in [
        "MAIL_KEY",
        "API_MAIL_KEY",
        "MAIL_API_KEYS",
        "MIAL_API_KEY",
        "VITE_MAIL_API_KEY",
    ] {
        assert_eq!(with_example(&format!("{set}=\n")), found(set), "{set}");
    }
    // Both names are there, so nothing was mixed up.
    assert_eq!(with_example("MAIL_KEY=\nMAIL_API_KEY=\n"), SILENT);
}

#[test]
fn a_setting_of_another_thing_is_no_partner() {
    let missing = ["missing: MAIL_API_KEY @ src/app.ts:1 and .env.example:1"];
    for set in [
        "MAIL_API_TOKEN",
        "MAIL_WEBHOOK_API_KEY",
        "TEST_MAIL_API_KEY",
        "API_KEY_OLD",
        "KEY",
        "SMS_API_KEY",
        "MAIL_API_KEY_2",
    ] {
        assert_eq!(with_example(&format!("{set}=\n")), missing, "{set}");
    }
    // Two that fit equally well show nothing.
    assert_eq!(with_example("MAIL_KEY=\nMAIL_API=\n"), missing);
}

#[test]
fn a_partner_that_something_reads_is_none() {
    let example = ("config/.env.example", "MAIL_KEY=\n");
    let missing = ["missing: MAIL_API_KEY @ src/app.ts:1 and .env.example:1"];
    for reader in [
        ("src/other.ts", "send(process.env.MAIL_KEY!);"),
        ("src/other.ts", "send(config.get('MAIL_KEY'));"),
        ("scripts/send.sh", "curl -H \"$MAIL_KEY\""),
        ("jobs/mail.py", "os.environ['MAIL_KEY']"),
        (
            "src/mail.vue",
            "<script>send(import.meta.env.MAIL_KEY)</script>",
        ),
    ] {
        assert_eq!(lines(&app(SEND, &[example, reader])), missing, "{reader:?}");
    }
    // A library may read it by itself.
    let database = "connect(process.env.DATABASE_POOL_URL!);";
    let found = app(database, &[("config/.env.example", "DATABASE_URL=\n")]);
    assert_eq!(
        lines(&found),
        ["missing: DATABASE_POOL_URL @ src/app.ts:1 and .env.example:1"]
    );
}

#[test]
fn code_that_reads_any_name_leaves_a_partner_open() {
    let more = [
        ("config/.env.example", "MAIL_KEY=\n"),
        (
            "src/any.ts",
            "export const of = (kind: string) => process.env[`${kind}_KEY`];",
        ),
    ];
    assert_eq!(
        lines(&app(SEND, &more)),
        ["not compared: MAIL_API_KEY: a part that is not read may hold the name"]
    );
}

#[test]
fn one_name_read_at_several_places_is_one_entry_with_all_of_them() {
    let twice = format!("{SEND}\nexport const again = () => mail(process.env.MAIL_API_KEY!);");
    let found = app(&twice, &[]);
    assert_eq!(found.missing.len(), 1);
    assert_eq!(found.missing[0].at.len(), 2);
}

#[test]
fn an_example_that_nobody_keeps_as_a_list_shows_nothing() {
    let code = "go(process.env.A_URL!, process.env.B_URL!, process.env.C_URL!);";
    let found = compared(&[(".env.example", "A_URL=\n"), ("src/app.ts", code)]);
    let why = "the example file names fewer than half of the needed settings, so it is no list";
    assert_eq!(
        lines(&found),
        [
            format!("not compared: B_URL: {why}"),
            format!("not compared: C_URL: {why}")
        ]
    );
}

#[test]
fn without_an_example_or_with_a_list_that_was_cut_off_nothing_is_missing() {
    assert_eq!(
        lines(&compared(&[("src/app.ts", SEND)])),
        ["not compared: MAIL_API_KEY: no example file stands for this part of the repository"]
    );
    let code = "go(process.env.MAIL_API_KEY!, process.env.SHOP_URL!);";
    let files = [(".env.example", BASE), ("src/app.ts", code)];
    assert_eq!(
        lines(&compared_in(&files, false)),
        ["not compared: MAIL_API_KEY: not every file of the repository was looked at"]
    );
}

#[test]
fn each_package_is_held_against_the_example_that_stands_for_it() {
    let package = r#"{"name":"x"}"#;
    let web = "go(process.env.WEB_URL!, process.env.WEB_KEY!);";
    let files = [
        ("apps/web/package.json", package),
        ("apps/web/.env.example", "WEB_URL=\n"),
        ("apps/web/src/a.ts", web),
        ("apps/api/package.json", package),
        ("apps/api/src/b.ts", "go(process.env.QUEUE_URL!);"),
    ];
    assert_eq!(
        lines(&compared(&files)),
        [
            "missing: WEB_KEY @ apps/web/src/a.ts:1 and apps/web/.env.example:1",
            "not compared: QUEUE_URL: no example file stands for this part of the repository",
        ]
    );
}

#[test]
fn a_name_only_an_example_has_is_counted_and_is_no_fault() {
    let found = app("", &[("config/.env.example", "ANALYTICS_ID=\n")]);
    assert_eq!(lines(&found), SILENT);
    assert_eq!((found.agree, found.set_and_not_read), (2, 1));
}

#[test]
fn a_wrong_name_in_an_example_says_that_it_is_an_example() {
    let found = app(SEND, &[("config/.env.example", "MAIL_KEY=\n")]);
    assert_eq!(found.other_names[0].kind, Kind::Example);
}

#[test]
fn one_letter_is_a_slip_only_where_the_words_are_long_enough() {
    let near = crate::setting_ends::names::are_nearly_one;
    for (a, b) in [
        ("REDIS_URL", "REDIS_URI"),
        ("MAIL_KEY", "MAIL_KEYS"),
        ("MAIL_FROM", "MAIL_FORM"),
        ("MAILKEY", "MAIL_KEY"),
        ("STORAGE_KEY", "STORAGA_KEY"),
    ] {
        assert!(near(a, b) && near(b, a), "{a} {b}");
    }
    for (a, b) in [
        ("APP_KEY", "API_KEY"),
        ("TEXT_KEY", "TEST_KEY"),
        ("DB_HOST", "DB_PORT"),
        ("S3_KEY", "S4_KEY"),
        ("URL", "URLS"),
        ("MAIL_KEY", "MAIL_KEY"),
    ] {
        assert!(!near(a, b) && !near(b, a), "{a} {b}");
    }
}
