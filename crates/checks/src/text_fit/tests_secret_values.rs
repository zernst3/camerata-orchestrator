//! Which value beside a credential name is a secret, a label or a blank to fill in. A value here is
//! judged with its name: the same words can be a label under one name and the secret under another.

use super::*;

fn kind(fit: Fit) -> &'static str {
    match fit {
        Fit::Correct(_) => "correct",
        Fit::Unclear(_) => "open",
        Fit::Low(_) => "low",
        Fit::Fault => "fault",
    }
}

fn all(wanted: &str, pairs: &[(&str, &str)]) {
    for (name, value) in pairs {
        let source = format!("{name} = \"{value}\"");
        let fit = FileText::new("app/settings.py", &source).lint_row("S105", 1, "");
        assert_eq!(kind(fit), wanted, "{fit:?} of {source}");
    }
}

fn floor(path: &str, rule: &str, source: &str) -> &'static str {
    kind(FileText::new(path, source).floor_row(rule, 1))
}

#[test]
fn a_blank_to_fill_in_is_no_secret_and_a_word_like_one_is() {
    all(
        "correct",
        &[
            ("token", "***"),
            ("token", "****"),
            ("token", "xxx"),
            ("token", "<token>"),
            ("token", "[your token]"),
            ("token", "your-token"),
            ("token", "sk_test_..."),
            ("token", "None"),
        ],
    );
    all(
        "fault",
        &[
            ("token", "xx"),
            ("token", "a"),
            ("token", "ab1"),
            ("token", "<token]"),
            ("token", "<tr0ub4dor>"),
            ("token", "yourtoken"),
            ("token", "your-company-rocks"),
            ("token", "hunter..."),
            ("token", "correct-horse-battery-..."),
        ],
    );
}

#[test]
fn a_place_where_a_secret_is_kept_is_no_secret() {
    all(
        "correct",
        &[
            ("db_password", "${DB_PASSWORD}"),
            ("db_password", "${DB_2}"),
            ("db_password", "arn:aws:secretsmanager:eu:1:secret:db"),
            ("db_password", "op://vault/db/password"),
            ("db_password", "projects/p/secrets/db"),
        ],
    );
    all(
        "fault",
        &[
            ("db_password", "${db}"),
            ("db_password", "${2DB}"),
            ("db_password", "${DB-2}"),
            ("db_password", "${DBpass}"),
            ("db_password", "op://vault/db hunter"),
            ("db_password", "projects/p/other/db"),
            ("db_password", "my/projects/p/secrets/db"),
            ("db_password", "projects/p/secrets/db!"),
        ],
    );
}

/// The key in such an address only sends events in.
#[test]
fn the_address_for_error_reports_is_public_and_no_other_is() {
    all(
        "correct",
        &[("dsn_key", "https://abc123@o1.ingest.sentry.io/42")],
    );
    all(
        "fault",
        &[
            ("dsn_key", "https://abc:def@o1.ingest.sentry.io/42"),
            ("dsn_key", "https://ab-c@o1.ingest.sentry.io/42"),
            ("dsn_key", "https://abc123@sentry.example.com/42"),
            ("dsn_key", "https://abc123@o1.ingest.sentry.io/x42"),
        ],
    );
}

#[test]
fn a_public_page_is_one_of_which_every_part_is_known() {
    all(
        "correct",
        &[
            ("token_url", "https://example.com:8080/oauth2/token"),
            ("tokenUrl", "https://example.com/oauth/token/"),
        ],
    );
    all(
        "open",
        &[
            ("token_url", "https://example.com/hooks/abc"),
            ("token_url", "https://exa_mple.com/token"),
            ("token_url", "ht-tp://example.com/token"),
            ("token_url", "https:///token"),
            ("token_url", "https://example.com/?token="),
            ("token_url", "https://example.com/?token={t}"),
            ("token_url", "https://example.com/?page=abc"),
            ("token_url", "https://example.com/2026/10/01"),
        ],
    );
    all(
        "fault",
        &[
            ("token_url", "https://example.com/?token=abc"),
            ("token_url", "https://example.com/?page=1&token=abc"),
            ("token_url", "https://bot:pass@example.com/"),
        ],
    );
}

/// Under a name that speaks of a label. A long run of mixed letters and digits is none, and nor is
/// one long word: it can be several without their blanks.
#[test]
fn a_label_does_not_look_like_a_key() {
    let letters = "abcdefgh".repeat(4);
    all(
        "open",
        &[
            ("token_type", "bearer"),
            ("password_field", "abcdefghijk"),
            ("password_field", "field12"),
            ("password_hint", "Is it A&B ?"),
            ("token_name", "aBcdEfgHi12"),
            ("token_name", "aBcdEfgHijk1"),
            ("token_name", "abcdefghij12"),
            ("token_name", "ABCDEFGHIJ12"),
            ("token_path", "/abcdefghi123"),
            ("token_path", "/123456789012"),
            ("password_hint", &format!("a {}", &letters[1..])),
        ],
    );
    all(
        "fault",
        &[
            ("token", "bearer"),
            ("password_field", "abcdefghijkl"),
            ("password_field", "field123"),
            ("password_field", "ab~c"),
            ("token_name", "aBcdEfgHij12"),
            ("token_path", "/abcdefgh1234"),
            ("password_hint", &format!("a {letters}")),
        ],
    );
}

/// Words with a credential word among them read like the name of a field, but for a name that
/// says that the secret itself stands there.
#[test]
fn joined_words_are_a_label_unless_the_name_is_the_secret() {
    all(
        "open",
        &[
            ("auth_token", "csrf_token"),
            ("auth_token", "app.auth.password"),
        ],
    );
    all(
        "fault",
        &[
            ("app_secret", "csrf_token"),
            ("auth_token", "csrf_t0ken"),
            ("auth_token", "token_"),
            ("auth_token", "token"),
            ("auth_token", "blue_bird"),
        ],
    );
}

/// Something else on the line can be the value the check means.
#[test]
fn another_long_value_on_the_line_keeps_the_row() {
    let of = |source: &str| kind(FileText::new("app/settings.py", source).lint_row("S105", 1, ""));
    let letters = "abcdefghijklmnopqrstuvwx";
    let line = |other: &str| format!("token_type = \"bearer\"; use(\"{other}\")");
    assert_eq!(of(&line(letters)), "fault");
    assert_eq!(of(&line(&letters[1..])), "open");
    // The next line is another row.
    let next = "token_type = \"bearer\"\npassword = \"correcthorse\"";
    assert_eq!(of(next), "open");
}

const KEY: &str = "SEC-NO-PRIVATE-KEY-1";

/// Built from pieces so that no file here holds the shape of a real key.
fn header() -> String {
    format!("-----BEGIN {} KEY-----", "PRIVATE")
}

#[test]
fn key_text_is_long_and_mixed_or_stands_between_the_marks() {
    let of = |rest: &str| {
        floor(
            "src/a.ts",
            KEY,
            &format!("const h = '{}';\n{rest}", header()),
        )
    };
    let mixed = "Fake1".repeat(8);
    assert_eq!(of(&format!("const t = '{mixed}';")), "fault");
    for none in [
        // One letter less, no digit, no capital, no small letter, and words that are short.
        mixed[1..].to_string(),
        "FakeA".repeat(8),
        "fake1".repeat(8),
        "FAKE1".repeat(8),
        "Fake1Fake1Fake1 ".repeat(4),
    ] {
        assert_eq!(of(&format!("const t = '{none}';")), "correct", "{none}");
    }
    let body = |text: &str| {
        let source = format!("const k = '{}\\n{text}\\n-----END';", header());
        floor("src/a.ts", KEY, &source)
    };
    assert_eq!(body(&"fake".repeat(10)), "fault");
    assert_eq!(body(&"fake,".repeat(10)), "fault");
    assert_eq!(body(&"fake".repeat(9)), "correct");
    assert_eq!(body(&"fake-".repeat(10)), "correct");
    // The words alone are no header.
    let title = "const keyTitle = 'PRIVATE KEY';";
    assert_eq!(
        floor("src/a.ts", "SEC-NO-HARDCODED-SECRETS-1", title),
        "open"
    );
}

/// An access key id signs in only with its secret of forty mixed letters, in one piece or two.
#[test]
fn an_access_key_id_is_low_until_its_secret_stands_near() {
    let id = format!("{}{}", "AK", "IA2FAKEFAKEFAKE4");
    let of = |rest: &str| {
        let source = format!("const id = '{id}';\n{rest}");
        floor("src/a.ts", "SEC-NO-VENDOR-TOKEN-1", &source)
    };
    let half = "Fake1".repeat(4);
    assert_eq!(of(&format!("const s = '{half}{half}';")), "fault");
    assert_eq!(of(&format!("const s = '{half}' +\n  '{half}';")), "fault");
    for no_secret in [
        format!("const s = '{half}{half}F';"),
        format!("const s = '{}';", "fake".repeat(10)),
        format!("const s = '{half}' + x + '{half}';"),
        format!("const s = '{half}' + {half};"),
        format!("const s = {half} + '{half}';"),
    ] {
        assert_eq!(of(&no_secret), "low", "{no_secret}");
    }
}

/// A web configuration has two more of its fields in the same object.
#[test]
fn a_web_configuration_is_known_by_the_fields_beside_the_key() {
    let google = format!("{}{}", "AI", "zaSyFakeFakeFakeFakeFakeFakeFakeFake123");
    let of = |source: &str| {
        let source = source.replace("KEY", &google);
        floor("src/a.ts", "SEC-NO-VENDOR-TOKEN-1", &source)
    };
    let fields = "authDomain: 'a', projectId: 'a'";
    assert_eq!(
        of(&format!("const c = {{ apiKey: 'KEY', {fields} }};")),
        "correct"
    );
    for open in [
        "const c = { apiKey: 'KEY', projectId: 'a' };".to_string(),
        format!("const c = {{ apiKey: 'KEY' }}; const d = {{ {fields} }};"),
        format!("const d = {{ {fields} }}; const c = {{ apiKey: 'KEY' }};"),
        format!("const c = {{ apiKey: x, other: 'KEY', {fields} }};"),
    ] {
        assert_eq!(of(&open), "open", "{open}");
    }
}

#[test]
fn a_written_out_value_in_a_link_is_the_secret() {
    let of = |line: &str| floor("src/a.ts", "ARCH-NO-SECRETS-IN-URL-1", line);
    for open in ["`${base}/f?sig=${sig}`", "`${base}/f?signature=${mySig}`"] {
        assert_eq!(of(open), "open", "{open}");
    }
    for fault in [
        "'https://example.com/unsubscribe?token=t'",
        "'https://example.com/f?signature=sigabc'",
        "'https://example.com/f?sig=sigabc'",
        "`${base}/f?sig=${token}`",
        "`${base}/unsubscribe?key=${token}`",
    ] {
        assert_eq!(of(fault), "fault", "{fault}");
    }
}
