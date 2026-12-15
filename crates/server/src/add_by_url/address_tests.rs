//! The address an operator types (#1186): what is accepted, and that no refusal ever repeats it.

use super::address::{parse_github_address, AddressError, GithubRepo};

fn repo(owner: &str, name: &str) -> GithubRepo {
    GithubRepo {
        owner: owner.to_string(),
        name: name.to_string(),
    }
}

#[test]
fn the_https_address_of_a_repository_is_accepted_in_each_form_github_shows_it() {
    for typed in [
        "https://github.com/acme/portal",
        "https://github.com/acme/portal.git",
        "https://github.com/acme/portal/",
        "  https://github.com/acme/portal  ",
        "HTTPS://GitHub.com/acme/portal",
        "https://www.github.com/acme/portal",
    ] {
        assert_eq!(
            parse_github_address(typed),
            Ok(repo("acme", "portal")),
            "{typed}"
        );
    }
    assert_eq!(repo("acme", "portal").full_name(), "acme/portal");
}

#[test]
fn an_address_that_is_not_https_github_is_refused_with_what_to_type_instead() {
    let cases = [
        ("", AddressError::Empty),
        ("   ", AddressError::Empty),
        ("acme/portal", AddressError::NotAnAddress),
        ("github.com/acme/portal", AddressError::NotAnAddress),
        ("http://github.com/acme/portal", AddressError::NotHttps),
        ("git@github.com:acme/portal.git", AddressError::NotAnAddress),
        (
            "ssh://git@github.com/acme/portal.git",
            AddressError::NotHttps,
        ),
        ("https://gitlab.com/acme/portal", AddressError::NotGithub),
        (
            "https://github.com.evil.example/acme/portal",
            AddressError::NotGithub,
        ),
        ("https://github.com/acme", AddressError::NotARepository),
        ("https://github.com/", AddressError::NotARepository),
        (
            "https://github.com/acme/portal/tree/main",
            AddressError::NotARepository,
        ),
        (
            "https://github.com/acme/portal?tab=readme",
            AddressError::NotARepository,
        ),
        (
            "https://github.com/acme/portal#readme",
            AddressError::NotARepository,
        ),
        ("https://github.com/../portal", AddressError::NotARepository),
        ("https://github.com/acme/..", AddressError::NotARepository),
        (
            "https://github.com/ac me/portal",
            AddressError::NotARepository,
        ),
    ];
    for (typed, expected) in cases {
        assert_eq!(parse_github_address(typed), Err(expected), "{typed:?}");
    }
}

#[test]
fn a_user_name_or_token_in_the_address_is_refused_before_the_host_is_looked_at() {
    for typed in [
        "https://x-access-token:T0KEN@github.com/acme/portal",
        "https://T0KEN@github.com/acme/portal.git",
        // Right host after the credentials: still refused.
        "https://user:pw@www.github.com/acme/portal",
        // The host is wrong too: the credentials are the thing to say.
        "https://user:pw@gitlab.com/acme/portal",
    ] {
        assert_eq!(
            parse_github_address(typed),
            Err(AddressError::HasCredentials),
            "{typed}"
        );
    }
}

#[test]
fn no_refusal_repeats_what_was_typed() {
    // A made-up token pasted into every position an address can hold text.
    let token = "ghp_made_up_0123456789abcdef0123456789abcdef";
    let typed = [
        format!("https://x-access-token:{token}@github.com/acme/portal"),
        format!("https://{token}@github.com/acme/portal"),
        format!("http://github.com/{token}/portal"),
        format!("https://github.com/{token}"),
        format!("https://github.com/acme/portal?access_token={token}"),
        format!("https://example.com/{token}/portal"),
        format!("{token}"),
    ];
    for typed in typed {
        let error = parse_github_address(&typed).expect_err("none of them is an address to add");
        let shown = format!("{error} | {error:?} | {}", error.message());
        assert!(!shown.contains(token), "{typed} was echoed in: {shown}");
        assert!(
            !shown.contains(typed.trim()),
            "{typed} was echoed in: {shown}"
        );
    }
}

#[test]
fn every_refusal_says_what_to_do_and_none_says_scan() {
    let all = [
        AddressError::Empty,
        AddressError::NotAnAddress,
        AddressError::NotHttps,
        AddressError::NotGithub,
        AddressError::HasCredentials,
        AddressError::NotARepository,
    ];
    for error in all {
        let text = error.message();
        assert!(text.ends_with('.'), "{text}");
        assert!(!text.to_lowercase().contains("scan"), "{text}");
        assert!(!text.contains('\u{2014}'), "{text}");
    }
}
