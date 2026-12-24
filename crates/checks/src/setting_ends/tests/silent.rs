use super::super::super::schedule_ends::tests::proof_apps::proof_app;
use super::{app, compared, lines, owned, view, SEND, SILENT};
use crate::setting_ends::in_repo;

const NOTHING: [&str; 1] =
    ["not compared: MAIL_API_KEY: nothing in the files sets it, and a host may"];

#[test]
fn a_name_that_nothing_sets_or_that_another_file_names_is_open() {
    assert_eq!(lines(&app(SEND, &[])), NOTHING);
    // A page sets nothing, and part of a longer name is another name.
    for other in [
        ("README.md", "Set `MAIL_API_KEY` in the dashboard."),
        ("start.sh", "export OLD_MAIL_API_KEY_2=x"),
        (
            ".env.example",
            "# MAIL_API_KEY=  only when mails are sent\n",
        ),
    ] {
        assert_eq!(lines(&app(SEND, &[other])), NOTHING, "{other:?}");
    }
    for other in [
        ("docker-compose.yml", "environment:\n  - MAIL_API_KEY"),
        ("infra/main.tf", "MAIL_API_KEY = var.key"),
        (
            "package.json",
            r#"{"scripts":{"dev":"MAIL_API_KEY=x next dev"}}"#,
        ),
    ] {
        assert_eq!(
            lines(&app(SEND, &[other])),
            ["not compared: MAIL_API_KEY: the code or another file may set it"],
            "{other:?}"
        );
    }
}

#[test]
fn a_name_the_code_sets_itself_agrees() {
    let found = app(
        SEND,
        &[("src/start.ts", "process.env.MAIL_API_KEY = make();")],
    );
    assert_eq!(lines(&found), SILENT);
    assert_eq!(found.agree, 3);
}

#[test]
fn tests_are_not_read() {
    for path in ["src/mail.test.ts", "e2e/mail.ts"] {
        assert_eq!(app("", &[(path, SEND)]).names, 2, "{path}");
    }
}

#[test]
fn the_proof_apps_show_no_difference_and_the_shops_are_compared() {
    for (name, least) in [
        ("acme-arch-shop", 8),
        ("acme-arch-shop-right", 9),
        ("acme-arch-club-right", 0),
    ] {
        let files = proof_app(name);
        assert!(!files.is_empty(), "{name}");
        let found = in_repo(&view(&files), true, true).unwrap();
        assert!(
            found.other_names.is_empty(),
            "{name}: {:#?}",
            found.other_names
        );
        assert!(found.agree >= least, "{name}: {found:#?}");
    }
}

#[test]
fn switched_off_it_does_nothing() {
    let files = owned(&[("src/app.ts", SEND)]);
    assert_eq!(in_repo(&view(&files), true, false), None);
    assert_eq!(compared(&[]).names, 0);
}
