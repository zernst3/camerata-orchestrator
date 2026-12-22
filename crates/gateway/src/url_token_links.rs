//! The links ARCH-NO-SECRETS-IN-URL-1 does not decide by its pattern.
//!
//! A link sent by email for a password reset, an email check, an invitation or a sign-in carries
//! a random token in its query string by design. Whether that is safe depends on single use,
//! expiry and the referrer policy of the page, which a pattern can't see, so a `token` parameter
//! filled from a variable in such an address is left to the reviewer. A literal token value and
//! every other parameter name stay with the pattern, in any address.

use std::sync::OnceLock;

use regex::Regex;

/// The words of a path that say what the link is for, after the path is split into words.
const LINK_WORDS: &[&str] = &[
    "reset",
    "resetpassword",
    "passwordreset",
    "verify",
    "verifyemail",
    "verification",
    "confirm",
    "confirmemail",
    "confirmation",
    "invite",
    "invites",
    "invitation",
    "invitations",
    "magic",
    "magiclink",
    "signin",
];

fn secret_param_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            "(?i)[?&]({})=",
            camerata_secrets::URL_SECRET_PARAMS
        ))
        .expect("a valid pattern")
    })
}

/// The value starts with a variable: an interpolation (`${t}`, `{t}`, `{{t}}`, `#{t}`, `$t`,
/// `%s`, `<%= t %>`) or the end of the string and a concatenation with a name (`" + t`, `' . $t`).
fn variable_value_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?x)^(?:
                [\$\#]?\{{1,2}[-\s]*[A-Za-z_$@.][^}"'`]*\}
              | \{\}
              | \$[A-Za-z_]
              | %[svq](?:[^A-Za-z0-9]|$)
              | %\([A-Za-z_]+\)s
              | <%=?\s*[A-Za-z_@$]
              | ["'`]\s*(?:\+|\.)\s*[A-Za-z_$@]
            )"#,
        )
        .expect("a valid pattern")
    })
}

/// Whether the pattern match at `start..end` of `content` holds only email link tokens, so the
/// pattern does not decide it.
pub(crate) fn is_left_to_the_reviewer(content: &str, start: usize, end: usize) -> bool {
    let mut params = secret_param_regex()
        .captures_iter(&content[start..end])
        .peekable();
    params.peek().is_some()
        && params.all(|param| {
            let (Some(whole), Some(name)) = (param.get(0), param.get(1)) else {
                return false;
            };
            name.as_str().eq_ignore_ascii_case("token")
                && variable_value_regex().is_match(&content[start + whole.end()..])
                && path_names_an_email_link(&content[..start + whole.start()])
        })
}

/// Whether the address that ends at the end of `before` has a path that says it is a reset,
/// verification, invitation or sign-in link. The host and interpolated parts don't count: they
/// are not words of the path.
fn path_names_an_email_link(before: &str) -> bool {
    let from = before
        .rfind(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`'))
        .map_or(0, |i| i + 1);
    let address = &before[from..];
    let address = address.split('?').next().unwrap_or(address);
    let path = match address.rfind("://") {
        Some(i) => address[i + 3..].split_once('/').map_or("", |(_, p)| p),
        None => address,
    };
    let words = words_of(path);
    words.iter().any(|w| LINK_WORDS.contains(&w.as_str()))
        || words.windows(2).any(|w| w[0] == "sign" && w[1] == "in")
}

/// The lowercase words of a path, split at every sign and at a capital after a small letter,
/// without the interpolated parts.
fn words_of(path: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut depth = 0usize;
    let mut after_small = false;
    for c in path.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > 0 || !c.is_ascii_alphanumeric() {
            words.push(String::new());
            after_small = false;
            continue;
        }
        if c.is_ascii_uppercase() && after_small {
            words.push(String::new());
        }
        after_small = c.is_ascii_lowercase();
        if let Some(word) = words.last_mut() {
            word.push(c.to_ascii_lowercase());
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

#[cfg(test)]
mod tests {
    use crate::{content_match_lines, content_match_lines_in_file, lookup_arm};

    const RULE: &str = "ARCH-NO-SECRETS-IN-URL-1";

    /// The inspection and the write gate give the same answer.
    fn fires(code: &str) -> bool {
        let inspection = !content_match_lines(RULE, code).is_empty();
        assert_eq!(
            inspection,
            !content_match_lines_in_file(RULE, "src/mail.ts", code).is_empty(),
            "{code}"
        );
        let arm = lookup_arm(RULE).expect("the arm ships");
        assert_eq!(inspection, arm("src/mail.ts", code).is_err(), "{code}");
        inspection
    }

    #[test]
    fn a_token_from_a_variable_in_an_email_link_is_left_to_the_reviewer() {
        for code in [
            "const link = `https://app.acme.com/reset?token=${token}`;",
            "const link = `https://${host}/auth/reset-password?token=${encodeURIComponent(token)}`;",
            "link = f\"https://app.acme.com/verify-email?token={token}\"",
            "link = f\"https://app.acme.com/account/resetPassword?uid={uid}&token={token}\"",
            "let link = format!(\"https://app.acme.com/confirm?token={}\", token);",
            "link := fmt.Sprintf(\"https://app.acme.com/invite?token=%s\", token)",
            "const link = 'https://app.acme.com/invitation?token=' + token;",
            "$link = 'https://app.acme.com/confirmation?token=' . $token;",
            "$link = \"https://app.acme.com/magic-link?token=$token\";",
            "const link = `https://app.acme.com/sign-in?token=${token}`;",
            "const link = `https://app.acme.com/signin/callback?token=${token}`;",
            "<a href=\"https://app.acme.com/reset?token={{ token }}\">Reset</a>",
            "const link = `${base}/reset?id=${id}&token=${token}`;",
        ] {
            assert!(!fires(code), "{code}");
        }
    }

    #[test]
    fn a_literal_token_is_caught_in_an_email_link_too() {
        for code in [
            "const link = 'https://app.acme.com/reset?token=abc123def456';",
            "const link = 'https://app.acme.com/invite?token=' + 'abc123def456';",
            "const link = `https://app.acme.com/reset?token=${'abc123def456'}`;",
            "const link = `https://app.acme.com/verify?token=abc123${suffix}`;",
        ] {
            assert!(fires(code), "{code}");
        }
    }

    #[test]
    fn every_other_secret_parameter_is_caught_in_an_email_link() {
        for name in [
            "api_key",
            "apikey",
            "password",
            "secret",
            "access_token",
            "refresh_token",
            "auth_token",
            "key",
        ] {
            let alone = format!("const link = `https://app.acme.com/reset?{name}=${{value}}`;");
            assert!(fires(&alone), "{alone}");
            let beside = format!(
                "const link = `https://app.acme.com/reset?token=${{token}}&{name}=${{value}}`;"
            );
            assert!(fires(&beside), "{beside}");
            let before = format!(
                "const link = `https://app.acme.com/reset?{name}=${{value}}&token=${{token}}`;"
            );
            assert!(fires(&before), "{before}");
        }
    }

    #[test]
    fn a_token_in_any_other_address_is_caught() {
        for code in [
            "const url = `https://api.acme.com/orders?token=${token}`;",
            "const url = `https://api.acme.com/presets?token=${token}`;",
            // The host and a variable in the path are not words of the path.
            "const url = `https://verify.acme.com/orders?token=${token}`;",
            "const url = `https://app.acme.com/${resetPath}?token=${token}`;",
            // The word is in another parameter or in another address of the line.
            "const url = `https://app.acme.com/orders?next=reset&token=${token}`;",
            "go(`https://app.acme.com/reset?token=${a}`,`https://app.acme.com/orders?token=${b}`);",
            "socket = new WebSocket(`wss://x`, `https://app.acme.com/live?token=${session}`);",
        ] {
            assert!(fires(code), "{code}");
        }
    }

    #[test]
    fn a_line_after_an_email_link_is_still_read() {
        let code = "const a = `https://app.acme.com/reset?token=${token}`;\n\
                    const b = `https://api.acme.com/data?api_key=${key}`;\n";
        assert_eq!(content_match_lines(RULE, code), [2]);
        let arm = lookup_arm(RULE).expect("the arm ships");
        assert!(arm("src/mail.ts", code).is_err());
    }
}
