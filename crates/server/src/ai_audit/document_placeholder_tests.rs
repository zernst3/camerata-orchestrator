//! A placeholder for a key in a document (`your_harbour_api_key` in a README) is no leak. The row of the
//! check is low only when its one line holds nothing else; everything else stays critical.

use super::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
use super::*;
use crate::onboard::audit::title_for;

const RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
const PLACEHOLDER: &str = "HARBOUR_API_KEY=your_harbour_api_key";

/// 32 letters and digits that read as random, built here so that no key stands in the source.
fn random_value() -> String {
    (0..32)
        .map(|i| char::from(b"aZ3kQ9mT7xLw2Vb8"[(i * 7) % 16]))
        .collect()
}

/// The row that the check itself writes.
fn row(path: &str, snippet: &str) -> Finding {
    Finding {
        repo: "acme/harbour".to_string(),
        path: path.to_string(),
        line: 12,
        rule_id: RULE.to_string(),
        severity: "critical".to_string(),
        snippet: snippet.to_string(),
        detail: title_for(RULE),
        ..Finding::default()
    }
}

/// The rating of the row after grouping, and what is recorded about a change of it.
fn rated(row: Finding) -> (String, Vec<String>) {
    let out = cluster_heads(vec![row], &[]);
    assert_eq!(out.len(), 1, "the row stays a row: {out:?}");
    let why = crate::severity_bounds::recorded_adjustments(&out[0]);
    (out[0].severity.clone(), why)
}

/// Each of `quotes` in a README is rated as it was, and nothing is recorded about it.
fn all_stay_critical(quotes: &[String]) {
    let wrong: Vec<_> = quotes
        .iter()
        .map(|quote| (quote, rated(row("README.md", quote))))
        .filter(|(_, (severity, why))| severity != "critical" || !why.is_empty())
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn of(quotes: &[&str]) -> Vec<String> {
    quotes.iter().map(|quote| (*quote).to_string()).collect()
}

#[test]
fn a_placeholder_word_in_a_document_is_low() {
    for path in ["README.md", "docs/setup.mdx", "README"] {
        for snippet in [
            PLACEHOLDER,
            "HARBOUR_API_KEY=\"your_api_key_here\"",
            "HARBOUR_CLIENT_SECRET: your-harbour-client-secret",
            "- `HARBOUR_API_KEY=your-api-key`",
            "export HARBOUR_ACCESS_TOKEN=replace-with-your-harbour-token",
        ] {
            let (severity, why) = rated(row(path, snippet));
            assert_eq!(severity, "low", "{snippet} in {path}");
            assert!(why.iter().any(|w| w.contains("placeholder")), "{why:?}");
        }
    }
}

/// The scan of a whole README: each line has a row of its own, so the placeholder hides nothing.
#[test]
fn the_check_rates_a_real_value_below_a_placeholder_on_its_own() {
    let real = format!("HARBOUR_SECRET_KEY={}", random_value());
    let readme = format!("# Harbour\n\n{PLACEHOLDER}\n{real}\n");
    let rows = crate::onboard::audit_content("acme/harbour", "README.md", &readme);
    let rated: Vec<_> = rows.into_iter().map(|f| (f.line, rated(f).0)).collect();
    let expected = [(3, "low".to_string()), (4, "critical".to_string())];
    assert_eq!(rated, expected);
}

#[test]
fn a_value_that_may_be_real_stays_critical() {
    let mut quotes = of(&[
        "HARBOUR_PASSWORD=Harbour-Sample-7731xQ-Prod",
        "HARBOUR_API_KEY=your_winterstorm",
        "HARBOUR_API_KEY=your_harbour_api_key_winterstorm",
        "HARBOUR_API_KEY=your_harbour_api_key1907",
        "ADMIN_PASSWORD=changeme",
        "ADMIN_PASSWORD=\"changeme\"",
        "DB_PASSWORD=password",
        "ADMIN_PASSWORD=changeme-harbour-admin",
        "ADMIN_PASSWORD=your_admin_password",
        "JWT_SECRET=example-harbour-production-signing-secret",
        "JWT_SECRET=your-harbour-signing-secret-here",
        "SESSION_SECRET=replace-with-your-session-secret",
        "ADMIN_API_KEY=your_admin_api_key",
        "HARBOUR_API_KEY=changeme_harbour_api_key",
        "HARBOUR_API_KEY=example_harbour_api_key",
        "HARBOUR_API_KEY=sample_harbour_test_key",
        "HARBOUR_SECRET=your-harbour-secret",
    ]);
    quotes.push(format!("HARBOUR_API_KEY={}", random_value()));
    quotes.push(format!("HARBOUR_API_KEY=your_{}", random_value()));
    all_stay_critical(&quotes);
}

/// Every other line keeps the row critical, whatever it holds and wherever it stands.
#[test]
fn another_line_beside_a_placeholder_stays_critical() {
    let real = format!("HARBOUR_SECRET={}", random_value());
    let mut lines = of(&[
        "ADMIN_PASSWORD",
        "`ADMIN_PASSWORD`",
        "ADMIN_PASSWORD=Kiel1907",
        "ADMIN_PASSWORD=changeme",
        "ADMIN_PASSWORD=***",
        "ADMIN_PASSWORD=",
        "ADMIN_PASSWORD=<redacted>",
        "ADMIN_PASSWORD=[hidden]",
        "ADMIN_PASSWORD=<winterstorm>",
        "HARBOUR_TOKEN=",
        "HARBOUR_ENV=winterstorm",
        "HARBOUR_HOST=keeper:Kiel1907@db",
        "HARBOUR_PORT=Kiel1907",
        "HARBOUR_PIN=1907",
        "HARBOUR_USER=keeper",
        "HARBOUR_PASS_LEVEL=winterstorm",
        "BASIC=<Kiel1907>",
        "MAIL_LOGIN=keeper/Kiel1907",
        "| password | Kiel1907 |",
        "Log in with keeper and the password Kiel1907",
        "# keeper / Kiel1907",
        "Admin: keeper",
        "password: Kiel1907",
        "DATABASE_URL=postgres://harbour:Kiel1907@db:5432/boats",
        // Tried beside the examples of the reviews.
        "ADMIN_PASSWORD=your_admin_password",
        "ADMIN_PASSWORD=${ADMIN_PASSWORD}",
        "ADMIN_PASSWORD=\"\"",
        "HARBOUR_DOMAIN=winterstorm.harbour.example",
        "HARBOUR_REGION=winterstorm",
        "HARBOUR_VERSION=1907",
        "PORT=3000",
        "***",
        "winterstorm",
        "# the keeper's word is winterstorm",
    ]);
    lines.push(real);
    let quotes: Vec<String> = lines
        .iter()
        .flat_map(|line| {
            [
                format!("{PLACEHOLDER}\n{line}"),
                format!("{line}\n{PLACEHOLDER}"),
            ]
        })
        .collect();
    all_stay_critical(&quotes);
}

/// The same line may hold more than the name and the placeholder.
#[test]
fn more_text_on_the_line_stays_critical() {
    let long = format!("{PLACEHOLDER}{}", " ".repeat(200));
    let mut quotes = of(&[
        "HARBOUR_API_KEY=\"your_harbour_api_key\" # keeper / winterstorm",
        "HARBOUR_API_KEY='your_harbour_api_key' winterstorm",
        "HARBOUR_API_KEY=your_harbour_api_key # or Kiel1907",
        "HARBOUR_API_KEY=your_harbour_api_key (keeper)",
        "HARBOUR_API_KEY=your_harbour_api_key;ADMIN_PASSWORD=winterstorm",
        "ADMIN_PASSWORD=Kiel1907 HARBOUR_API_KEY=your_harbour_api_key",
        "keeper: winterstorm, HARBOUR_API_KEY=your_harbour_api_key",
        "| HARBOUR_API_KEY=your_harbour_api_key | winterstorm |",
        "HARBOUR_API_KEY=your_harbour_api_key \\",
    ]);
    quotes.push(format!("{long}winterstorm"));
    // The check cuts a long line, and nobody sees here what stood behind.
    quotes.push(long.chars().take(160).collect());
    all_stay_critical(&quotes);
}

/// A reviewer's text may speak of what the quoted line doesn't show, so his row is never lowered.
#[test]
fn the_row_of_a_reviewer_stays_critical() {
    for text in [
        "A key is committed in this file.",
        "HARBOUR_API_KEY and ADMIN_PASSWORD are committed in this file.",
        "The key is a placeholder, and keeper gets in with Kiel1907.",
        "The key is a placeholder, and keeper gets in with winterstorm.",
    ] {
        let mut f = row("README.md", PLACEHOLDER);
        f.detail = text.to_string();
        assert_eq!(rated(f.clone()).0, "critical", "{text}");
        f.captures
            .insert(FINDER_PROBLEM_CAPTURE.to_string(), "1".to_string());
        assert_eq!(rated(f).0, "critical", "the agent: {text}");
    }
}

/// A row that stands for further places shows only one of them.
#[test]
fn a_row_with_further_places_stays_critical() {
    let mut f = row("README.md", PLACEHOLDER);
    let place =
        crate::onboard::MergedLocation::site("acme/harbour", "docs/setup.md", 3, RULE, "", false);
    f.also_locations.push(place);
    assert_eq!(rated(f).0, "critical");
}

#[test]
fn a_placeholder_in_a_file_that_the_app_loads_stays_critical() {
    for path in [
        ".env.production",
        "src/config.ts",
        "docs/config.ts",
        "README.md.env",
        "public/index.html",
        "config/harbour.txt",
    ] {
        assert_eq!(rated(row(path, PLACEHOLDER)).0, "critical", "{path}");
    }
}

/// A key with a provider's prefix has a shape of its own: a word in it proves nothing.
#[test]
fn a_key_with_a_providers_prefix_in_a_document_stays_critical() {
    let random = format!("sb_secret_FAKE_{}", random_value());
    for key in [&random, "sb_secret_your_service_role_key_here"] {
        let mut f = row("README.md", &format!("SUPABASE_SERVICE_ROLE_KEY={key}"));
        f.rule_id = "SEC-NO-VENDOR-TOKEN-1".to_string();
        f.detail = title_for(&f.rule_id);
        assert_eq!(rated(f).0, "critical", "{key}");
    }
}

/// Another rule's row on the same line says nothing about the value.
#[test]
fn a_row_of_another_rule_in_a_document_is_untouched() {
    let mut f = row("README.md", PLACEHOLDER);
    f.rule_id = "SEC-NO-OPEN-REDIRECT-1".to_string();
    f.detail = title_for(&f.rule_id);
    assert_eq!(rated(f).0, "critical");
}
