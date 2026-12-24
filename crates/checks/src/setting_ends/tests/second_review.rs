//! What the second review found (#1808): sentences that said more than the files show, and places
//! that were taken for settings and are none.

use super::{compared, lines, SILENT};

const SHOP: (&str, &str) = (".env.example", "SHOP_URL=\nREDIS_URI=\n");
const READ: &str = "go(process.env.REDIS_URL!);";
const FOUND: [&str; 1] = ["other name: REDIS_URL @ src/app.ts:1 and REDIS_URI @ .env.example:2"];
const NOTHING: &str = "nothing in the files sets it, and a host may";

#[test]
fn a_difference_waits_for_a_person_and_says_what_was_looked_at() {
    let found = compared(&[SHOP, ("src/app.ts", READ)]);
    let [other] = found.other_names.as_slice() else {
        panic!("{found:#?}");
    };
    assert!(other.is_held());
    let words = other.words();
    assert!(words.contains("no file we read uses it"), "{words}");
    assert!(
        words.contains("an installed package may read it by itself"),
        "{words}"
    );
    // No sentence says more than that. One word more was only "can't tell" before the third review;
    // now it is held too, with words of its own.
    let similar = compared(&[
        (".env.example", "MAIL_KEY=\n"),
        ("a.ts", "go(process.env.MAIL_API_KEY!);"),
    ]);
    assert!(similar.other_names[0].is_held());
    let words = similar.other_names[0].words();
    assert!(words.contains("no file we read uses it"), "{words}");
}

#[test]
fn nothing_sets_it_is_only_said_beside_a_file_that_would_name_it() {
    for (file, text) in [
        (".env.example", "SHOP_URL=\n"),
        ("docker-compose.yml", "services: {}\n"),
        ("Dockerfile", "FROM node\n"),
        ("fly.toml", "app = 'shop'\n"),
    ] {
        let found = compared(&[(file, text), ("src/app.ts", READ)]);
        assert_eq!(
            lines(&found),
            [format!("not compared: REDIS_URL: {NOTHING}")],
            "{file}"
        );
        assert_eq!(found.not_stated, 0);
    }
    let found = compared(&[("package.json", "{}"), ("src/app.ts", READ)]);
    assert_eq!((lines(&found), found.not_stated), (Vec::new(), 1));
}

#[test]
fn an_example_of_another_part_is_never_called_nothing() {
    let package = "{}";
    // One example at the top, the code below it.
    let top = [
        ("package.json", package),
        (".env.example", "REDIS_URL=\n"),
        ("apps/web/package.json", package),
        ("apps/web/a.ts", READ),
    ];
    let found = compared(&top);
    assert_eq!((lines(&found), found.not_stated), (Vec::new(), 1));
    // The package has an example of its own, and only another one names it.
    let own = [
        ("apps/api/package.json", package),
        ("apps/api/.env.example", "REDIS_URL=\n"),
        ("apps/web/package.json", package),
        ("apps/web/.env.example", "SHOP_URL=\n"),
        ("apps/web/a.ts", READ),
    ];
    assert_eq!(
        lines(&compared(&own)),
        ["not compared: REDIS_URL: only an example file of another part of the repository names it"]
    );
    // The one at the top has another spelling. Whether it is meant for this package is open.
    let spelling = [
        ("package.json", package),
        (".env.example", "REDIS_URI=\n"),
        ("apps/web/package.json", package),
        ("apps/web/a.ts", READ),
    ];
    assert_eq!(
        lines(&compared(&spelling)),
        ["not compared: REDIS_URL: an example file names a similar setting, and no file we read uses it"]
    );
}

#[test]
fn deno_sets_a_setting() {
    let read = "go(Deno.env.get('REDIS_URL')!);";
    let with = |write: &str| {
        let code = format!("{write}\n{read}");
        lines(&compared(&[SHOP, ("supabase/functions/x/index.ts", &code)]))
    };
    assert_eq!(
        with("Deno.env.set('REDIS_URL', make());"),
        ["not compared: REDIS_URL: the code or another file may set it"]
    );
    assert_eq!(
        with("Deno.env.set(name(), make());"),
        ["not compared: REDIS_URL: a part that is not read may use or set the name"]
    );
}

#[test]
fn an_object_called_env_sets_nothing_unless_a_known_place_takes_it() {
    for code in [
        "trackers.init({ env: { REDIS_URL: 'eu' } });",
        "const env = { REDIS_URL: 'eu' }; trackers.init({ env });",
        "export default { environment: { REDIS_URL: 'eu' } };",
    ] {
        let files = [SHOP, ("src/app.ts", READ), ("src/track.ts", code)];
        assert_eq!(lines(&compared(&files)), FOUND, "{code}");
    }
    for path in ["next.config.js", "ecosystem.config.js"] {
        let code = "module.exports = { env: { REDIS_URL: make() } };";
        let files = [SHOP, ("src/app.ts", READ), (path, code)];
        assert_eq!(
            lines(&compared(&files)),
            ["not compared: REDIS_URL: the code or another file may set it"],
            "{path}"
        );
    }
}

#[test]
fn only_files_that_can_set_a_setting_may_set_it() {
    for (path, text) in [
        ("api/App.java", "// REDIS_URL"),
        ("notes.html", "REDIS_URL"),
        ("jobs/a.rb", "x = 'REDIS_URL'"),
    ] {
        assert_eq!(
            lines(&compared(&[SHOP, ("src/app.ts", READ), (path, text)])),
            FOUND,
            "{path}"
        );
    }
}

#[test]
fn a_name_in_a_comment_of_the_example_is_named_there() {
    let example = "REDIS_URI=\n# REDIS_URL=redis://localhost\n#MAIL_KEY=\n# See SHOP_URL= below\n";
    let found = compared(&[(".env.example", example), ("src/app.ts", READ)]);
    assert_eq!((lines(&found), found.agree), (Vec::new(), 1));
    // It is no other spelling of anything: whoever wrote it took it out.
    let old = compared(&[(".env.example", "# REDIS_URI=\n"), ("src/app.ts", READ)]);
    assert_eq!(lines(&old), [format!("not compared: REDIS_URL: {NOTHING}")]);
    assert!(old.set_and_not_used.is_empty());
}

#[test]
fn a_file_of_types_uses_no_setting() {
    let types = "declare namespace NodeJS { interface ProcessEnv { REDIS_URI: string } }";
    let files = [SHOP, ("src/app.ts", READ), ("src/env.d.ts", types)];
    assert_eq!(lines(&compared(&files)), FOUND);
    assert_ne!(lines(&compared(&files)), SILENT);
}
