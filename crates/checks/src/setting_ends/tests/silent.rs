use super::super::super::schedule_ends::tests::proof_apps::proof_app;
use super::{app, compared, lines, owned, quiet, view, SEND, SILENT};
use crate::setting_ends::form::Quiet;
use crate::setting_ends::in_repo;

#[test]
fn a_default_or_a_test_in_the_code_makes_a_setting_optional() {
    let found = app(
        "export const key = process.env.MAIL_API_KEY ?? 'none';",
        &[],
    );
    assert_eq!(lines(&found), SILENT);
    assert_eq!(quiet(&found, Quiet::Optional), 1);
    // At one of two places is enough.
    let both = format!("{SEND}\nif (process.env.MAIL_API_KEY) start();");
    assert_eq!(lines(&app(&both, &[])), SILENT);
}

#[test]
fn what_the_platform_sets_is_silent() {
    let code = "go(process.env.PORT!, process.env.NODE_ENV!, process.env.CI!,
        process.env.VERCEL_URL!, process.env.NEXT_RUNTIME!, process.env.GITHUB_SHA!,
        import.meta.env.MODE!, process.env.SUPABASE_URL!);";
    let found = app(
        code,
        &[(
            "supabase/functions/mail/index.ts",
            "Deno.env.get('SUPABASE_URL')!",
        )],
    );
    assert_eq!(quiet(&found, Quiet::Platform), 7, "{found:#?}");
    // Outside an edge function nothing sets this one by itself.
    assert_eq!(
        lines(&found),
        ["missing: SUPABASE_URL @ src/app.ts:3 and .env.example:1"]
    );
    let edge = app(
        "",
        &[(
            "supabase/functions/mail/index.ts",
            "go(Deno.env.get('SUPABASE_URL')!)",
        )],
    );
    assert_eq!(lines(&edge), SILENT);
}

#[test]
fn tests_scripts_and_the_settings_of_tools_are_silent() {
    for path in ["src/mail.test.ts", "e2e/mail.ts"] {
        assert_eq!(app("", &[(path, SEND)]).names, 2, "{path}");
    }
    for path in [
        "scripts/send.ts",
        "playwright.config.ts",
        "prisma/seed.ts",
        "tools/x.mjs",
    ] {
        let found = app("", &[(path, SEND)]);
        assert_eq!(lines(&found), SILENT, "{path}");
        assert_eq!(quiet(&found, Quiet::OnlyScripts), 1, "{path}");
    }
}

#[test]
fn a_name_that_any_other_file_mentions_is_silent() {
    for other in [
        ("README.md", "Set `MAIL_API_KEY` in the dashboard."),
        ("docker-compose.yml", "environment:\n  - MAIL_API_KEY"),
        (
            ".github/workflows/x.yml",
            "MAIL_API_KEY: ${{ secrets.MAIL_API_KEY }}",
        ),
        ("infra/main.tf", "MAIL_API_KEY = var.key"),
        (
            "next.config.js",
            "module.exports = { env: { MAIL_API_KEY: load() } };",
        ),
        (
            "package.json",
            r#"{"scripts":{"dev":"MAIL_API_KEY=x next dev"}}"#,
        ),
        (
            "config/.env.example",
            "# MAIL_API_KEY=  only when mails are sent\n",
        ),
    ] {
        let found = app(SEND, &[other]);
        assert_eq!(lines(&found), SILENT, "{other:?}");
        assert_eq!(quiet(&found, Quiet::MentionedElsewhere), 1, "{other:?}");
    }
    // Part of a longer name is no mention.
    let longer = app(SEND, &[("README.md", "Set `OLD_MAIL_API_KEY_2`.")]);
    assert_eq!(longer.missing.len(), 1);
}

#[test]
fn the_shop_and_its_twin_are_silent_and_compared() {
    for (name, least) in [("acme-arch-shop", 8), ("acme-arch-shop-right", 9)] {
        let files = proof_app(name);
        let found = in_repo(&view(&files), true, true).unwrap();
        assert!(found.missing.is_empty(), "{name}: {:#?}", found.missing);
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
