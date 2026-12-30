use super::{app, compared, compared_in, lines, SEND, SILENT};
use crate::setting_ends::form::{Kind, Near};
use crate::setting_ends::names::near;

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

fn open(why: &str) -> [String; 1] {
    [format!("not compared: MAIL_API_KEY: {why}")]
}

const SIMILAR: &str = "another place names a similar setting, and no file we read uses it";

#[test]
fn another_spelling_is_found_and_the_same_one_is_not() {
    for set in ["API_MAIL_KEY", "MIAL_API_KEY", "MAILAPI_KEY"] {
        assert_eq!(
            with_example(&format!("{set}=\n")),
            [format!(
                "other name: MAIL_API_KEY @ src/app.ts:1 and {set} @ .env.example:3"
            )],
            "{set}"
        );
    }
    assert_eq!(with_example("MAIL_API_KEY=\n"), SILENT);
    // Both names are there, so nothing was mixed up.
    assert_eq!(with_example("API_MAIL_KEY=\nMAIL_API_KEY=\n"), SILENT);
}

#[test]
fn names_that_are_like_each_other_or_not() {
    for (a, b, expected) in [
        ("REDIS_URL", "REDIS_URI", Some(Near::Spelling)),
        ("MAIL_FROM", "MAIL_FORM", Some(Near::Slip)),
        ("MAILKEY", "MAIL_KEY", Some(Near::Slip)),
        ("STORAGE_KEY", "STORAGA_KEY", Some(Near::Slip)),
        ("STORAGE_KEY", "STORGE_KEY", Some(Near::Slip)),
        ("MAIL_URL", "MAIL_UL", Some(Near::Slip)),
        ("LOG_LEVEL", "LOG_LEEL", Some(Near::Slip)),
        ("SHOP_API_KEY", "SHOP_API_EY", Some(Near::Slip)),
        ("SHOP_API_KEY", "SHOP_API_TOKEN", Some(Near::SameEnds)),
        ("API_KEY", "API_TOKEN", None),
        ("DB_ID", "DB_D", None),
        ("MAIL_KEY", "MAIL_KEYS", Some(Near::Similar)),
        ("MAIL_KEY", "MAIL_API_KEY", Some(Near::Similar)),
        ("MAIL_KEY", "VITE_MAIL_KEY", Some(Near::Similar)),
        ("MAIL_KEY", "NEXT_PUBLIC_MAIL_KEY", Some(Near::Similar)),
        ("MAIL_KEY", "MAIL_KEY", None),
        ("MAIL_KEY", "MAIL_KEY_OF_THE_SHOP", None),
        ("APP_KEY", "API_KEY", None),
        ("TEXT_KEY", "TEST_KEY", None),
        ("LIGHT_KEY", "RIGHT_KEY", None),
        ("DB_HOST", "DB_PORT", None),
        ("S3_KEY", "S4_KEY", None),
        ("NODE10_KEY", "NODE11_KEY", None),
        ("URL", "URLS", None),
        ("URL", "MAIL_URL", None),
    ] {
        assert_eq!(near(a, b), expected, "{a} {b}");
        assert_eq!(near(b, a), expected, "{b} {a}");
    }
}

#[test]
fn where_more_than_one_pair_fits_nothing_is_certain() {
    assert_eq!(
        with_example("MIAL_API_KEY=\nMAIL_API_KYE=\nMAIL_AIP_KEY=\nMAILAPI_KEY=\n"),
        open(SIMILAR)
    );
    // Two names of the code for one of the example.
    let code = "go(process.env.MAIL_API_KEY!, process.env.API_KEY_MAIL!);";
    let found = compared(&[(".env.example", "API_MAIL_KEY=\n"), ("src/a.ts", code)]);
    assert_eq!(found.not_compared.len(), 2, "{found:#?}");
}

#[test]
fn a_partner_that_something_uses_is_none() {
    let example = ("config/.env.example", "API_MAIL_KEY=\n");
    // The code has both, and a second file has this one too: these are two settings.
    let nothing = ["left out: MAIL_API_KEY: nothing in the files sets it, and a host may"];
    let both = ["not compared: MAIL_API_KEY: another place names a similar setting, and the code writes both names"];
    // Only one file has it, and all others the one of the example.
    let wrong =
        ["other name: MAIL_API_KEY @ src/app.ts:1 and API_MAIL_KEY @ config/.env.example:1"];
    let more = ("notes.txt", "MAIL_API_KEY is for the shop");
    for (user, two) in [
        (
            ("src/other.ts", "send(process.env.API_MAIL_KEY!);"),
            nothing,
        ),
        (
            ("jobs/mail.py", "import os\na = os.environ['API_MAIL_KEY']"),
            nothing,
        ),
        (("src/other.ts", "send(config.get('API_MAIL_KEY'));"), both),
        (("scripts/send.sh", "curl -H \"$API_MAIL_KEY\""), both),
        (
            ("prisma/schema.prisma", "url = env(\"API_MAIL_KEY\")"),
            both,
        ),
    ] {
        assert_eq!(lines(&app(SEND, &[example, user, more])), two, "{user:?}");
        assert_eq!(lines(&app(SEND, &[example, user])), wrong, "{user:?}");
    }
}

#[test]
fn a_list_of_files_that_was_cut_off_shows_no_difference() {
    let example = format!("{BASE}API_MAIL_KEY=\n");
    let files = [(".env.example", example.as_str()), ("src/app.ts", SEND)];
    assert_eq!(
        lines(&compared_in(&files, false)),
        open("not every file of the repo was looked at")
    );
}

#[test]
fn one_name_read_at_several_places_is_one_entry_with_all_of_them() {
    let twice = format!("{SEND}\nexport const again = () => mail(process.env.MAIL_API_KEY!);");
    let found = app(&twice, &[("config/.env.example", "API_MAIL_KEY=\n")]);
    assert_eq!(found.other_names.len(), 1);
    assert_eq!(found.other_names[0].at.len(), 2);
    assert_eq!(found.other_names[0].kind, Kind::Example);
}

#[test]
fn a_name_that_only_an_example_has_is_listed_and_is_no_difference() {
    // `next start` reads the port by itself.
    let found = app("", &[("config/.env.example", "PORT=\nANALYTICS_ID=\n")]);
    assert_eq!(lines(&found), SILENT);
    let listed: Vec<(&str, u32)> = found
        .set_and_not_used
        .iter()
        .map(|s| (s.name.as_str(), s.place.line))
        .collect();
    assert_eq!(listed, [("PORT", 1), ("ANALYTICS_ID", 2)]);
}

/// It was "can't tell" before the third review, and waited for a person until the files were looked
/// through for everything that could use the other name.
#[test]
fn the_only_similar_name_is_certain_and_names_both_places() {
    let found = app(SEND, &[("config/.env.example", "MAIL_KEY=\n")]);
    assert_eq!(
        lines(&found),
        ["other name: MAIL_API_KEY @ src/app.ts:1 and MAIL_KEY @ config/.env.example:1"]
    );
    assert!(!found.other_names[0].is_held());
}

/// What the operator reads: names and places, and never what stands behind a name.
#[test]
fn the_operator_reads_the_numbers_and_each_pair_of_names() {
    let found = compared(&[
        (
            ".env.example",
            "SHOP_URL=http://shop\nMAIL_API_KEY=hidden\n",
        ),
        (
            "src/a.ts",
            "go(process.env.SHOP_URL!);\nmail(process.env.MAIL_KEY!);\n",
        ),
    ]);
    let lines = found.lines();
    assert_eq!(
        lines[0],
        "Names the code reads: 2. Agree: 1, set by a tool: 0, not needed: 0, another \
         spelling: 1, missing: 0, nobody can tell: 0, left out of the example file: 0, without an example file: 0."
    );
    assert!(
        lines[1].starts_with(
            "The code reads `MAIL_KEY` in src/a.ts:2, and `MAIL_API_KEY` \
             stands in .env.example:2: "
        ),
        "{lines:?}"
    );
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(!lines.concat().contains("hidden"));
    assert!(compared(&[("src/a.ts", "go();\n")]).lines().is_empty());
}
