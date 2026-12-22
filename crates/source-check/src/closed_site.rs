//! Sites whose publisher closed them. Their old addresses still answer, with a notice in place of the
//! page, so an HTTP status alone calls them healthy.

use reqwest::Url;

/// A closed site: its host and the start of the path that is gone (`/` for all of it).
///
/// Add an entry only after reading the notice, and take it out if the site opens again.
const CLOSED: &[(&str, &str)] = &[
    // Sonar's rules website, notice read on 2026-12-22. Every rule address lands on the second one.
    ("rules.sonarsource.com", "/"),
    ("www.sonarsource.com", "/products/sonarqube/rules/"),
];

/// Whether `url` is on a site that its publisher closed.
pub(crate) fn is_closed(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    let path = format!("{}/", url.path().trim_end_matches('/'));
    CLOSED
        .iter()
        .any(|(host, start)| url.host_str() == Some(*host) && path.starts_with(start))
}
