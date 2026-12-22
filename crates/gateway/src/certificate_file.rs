//! Whether a `.pem` file holds only certificates (owner's answer on #1221: such a file is
//! accepted, every other one stays reported).
//!
//! A certificate is public, a private key is not, and both use the same file name. So the answer
//! is yes only when the whole text was read and nothing in it can be a key. An empty text, which
//! is what a file that can't be read looks like, is a no.

/// The names of a certificate block. The two long ones are the older and the trusted form that
/// OpenSSL writes.
const CERTIFICATE: [&str; 3] = ["CERTIFICATE", "X509 CERTIFICATE", "TRUSTED CERTIFICATE"];

/// Letters, digits, `+` and `/` in one unbroken run outside a block. Notes beside a certificate (its
/// subject, its fingerprint with colons) have none this long, the text of a key does.
const LONGEST_RUN: usize = 40;

/// The name in `-----BEGIN <name>-----` or `-----END <name>-----`.
fn block_name<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    line.strip_prefix("-----")?
        .strip_prefix(word)?
        .strip_prefix(' ')?
        .strip_suffix("-----")
}

fn is_base64(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')
}

/// Whether every block in `text` is a complete certificate, there is at least one, and nothing
/// outside the blocks looks like a key.
pub(crate) fn holds_only_certificates(text: &str) -> bool {
    let mut open: Option<&str> = None;
    let mut lines_in_block = 0;
    let mut certificates = 0;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = open {
            if block_name(line, "END") == Some(name) {
                if lines_in_block == 0 {
                    return false;
                }
                open = None;
                certificates += 1;
            } else if !line.chars().all(is_base64) {
                return false;
            } else if !line.is_empty() {
                lines_in_block += 1;
            }
        } else if let Some(name) = block_name(line, "BEGIN") {
            if !CERTIFICATE.contains(&name) {
                return false;
            }
            open = Some(name);
            lines_in_block = 0;
        } else if line.contains("-----")
            || line.to_ascii_uppercase().contains("PRIVATE KEY")
            || line
                .split(|c| c == '=' || !is_base64(c))
                .any(|run| run.len() >= LONGEST_RUN)
        {
            return false;
        }
    }
    open.is_none() && certificates > 0
}

#[cfg(test)]
mod tests {
    use super::holds_only_certificates;
    use crate::arm_sec_no_secret_file_1;

    const BODY: &str =
        "MIIDdzCCAl+gAwIBAgIEbGFrZTANBgkqhkiG9w0BAQsFADBsMRAwDgYDVQQGEwdV\nbmtub3duMRAwDgYDVQQI";

    fn block(name: &str) -> String {
        format!("-----BEGIN {name}-----\n{BODY}\n-----END {name}-----\n")
    }

    fn accepted(text: &str) -> bool {
        let accepted = holds_only_certificates(text);
        let rule = arm_sec_no_secret_file_1("certs/ca.pem", text).is_ok();
        assert_eq!(accepted, rule, "the rule follows the answer: {text}");
        accepted
    }

    #[test]
    fn a_pem_file_with_certificates_only_is_accepted() {
        let one = block("CERTIFICATE");
        assert!(accepted(&one));
        assert!(accepted(&one.replace('\n', "\r\n")), "Windows line ends");
        assert!(accepted(&format!("{one}{one}")), "a chain");
        assert!(accepted(&block("X509 CERTIFICATE")));
        assert!(accepted(&block("TRUSTED CERTIFICATE")));
        assert!(
            accepted(&format!(
                "# Example Root CA\n# SHA256 Fingerprint=AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77\n\
                 subject=C = DE, O = Example, CN = Example Root CA\n==================================================\n{one}"
            )),
            "a bundle with notes"
        );
    }

    #[test]
    fn a_private_key_anywhere_in_the_file_is_reported() {
        let cert = block("CERTIFICATE");
        for name in [
            "PRIVATE KEY",
            "RSA PRIVATE KEY",
            "EC PRIVATE KEY",
            "OPENSSH PRIVATE KEY",
            "ENCRYPTED PRIVATE KEY",
        ] {
            let key = block(name);
            assert!(!accepted(&key), "{name} alone");
            assert!(!accepted(&format!("{key}{cert}")), "{name} first");
            assert!(!accepted(&format!("{cert}{key}")), "{name} last");
            assert!(!accepted(&format!("{cert}# {key}")), "{name} in a note");
        }
        let inside = cert.replace("-----END", "-----BEGIN PRIVATE KEY-----\n-----END");
        assert!(!accepted(&inside), "a key inside the block");
        assert!(
            !accepted(&format!("{cert}{BODY}\n")),
            "a key without its first line"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_as_certificates_is_reported() {
        assert!(!accepted(""), "not read");
        assert!(!accepted("just some words"));
        assert!(
            !accepted(&block("CERTIFICATE").replace("-----END", "")),
            "cut off"
        );
        assert!(!accepted(
            "-----BEGIN CERTIFICATE-----\n-----END CERTIFICATE-----\n"
        ));
        assert!(!accepted(
            &block("CERTIFICATE").replace("MIID", "\u{fffd}ID")
        ));
        assert!(!accepted(&block("PUBLIC KEY")), "another kind of block");
    }

    /// Only the `.pem` name is ambiguous. The others always hold a key.
    #[test]
    fn certificates_under_the_name_of_a_key_are_reported() {
        let cert = block("CERTIFICATE");
        for path in ["certs/server.key", "certs/store.p12", "id_rsa", ".env"] {
            assert!(arm_sec_no_secret_file_1(path, &cert).is_err(), "{path}");
        }
        assert!(arm_sec_no_secret_file_1("certs/CA.PEM", &cert).is_ok());
    }
}
