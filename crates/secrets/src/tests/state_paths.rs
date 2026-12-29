//! The `key` of a Terraform state backend is the path of the state file in its bucket. It stays
//! readable, and a real secret in the same block or under the same name stays hidden. Every secret
//! value is built at run time.

use crate::fixtures::body;
use crate::{match_lines_for_rule_in_file, redact_str, redact_str_for_client, SecretShape};

const HEX: &str = "0123456789abcdef";
const LOWER_DIGITS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";
const ALNUM: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

fn assert_readable(text: &str) {
    assert_eq!(redact_str(text), text);
    assert_eq!(redact_str_for_client(text), text);
}

fn assert_hidden(text: &str, value: &str) {
    assert!(!redact_str(text).contains(value), "{text}");
    assert!(!redact_str_for_client(text).contains(value), "{text}");
}

fn backend(kind: &str, line: &str) -> String {
    format!(
        "terraform {{\n  required_version = \">= 1.10\"\n\n  backend \"{kind}\" {{\n    \
         bucket = \"acme-state\"\n    {line}\n    region = \"eu-central-1\"\n  }}\n}}\n"
    )
}

#[test]
fn the_state_path_of_a_backend_stays_readable() {
    for path in [
        "client-portal/production.tfstate",
        "env:/production/network.tfstate",
        "Shop/Production/network.tfstate",
        "shop.production.eu-central-1.tfstate",
        "client-portal/2026/production.tfstate",
    ] {
        assert_readable(&backend("s3", &format!("key = \"{path}\"")));
        // A finding quotes the line alone.
        assert_readable(&format!("key          = \"{path}\""));
    }
}

#[test]
fn a_state_path_without_the_usual_ending_stays_readable_in_its_block() {
    let path = ["client-portal/", "production-network"].concat();
    let line = format!("key = \"{path}\"");
    assert_readable(&backend("s3", &line));
    assert_readable(&backend("azurerm", &line));
    assert_readable(&format!(
        "data \"terraform_remote_state\" \"network\" {{\n  backend = \"s3\"\n  config = {{\n    \
         bucket = \"acme-state\"\n    {line}\n  }}\n}}\n"
    ));
    // Elsewhere nothing says that the value is a path.
    assert_hidden(&format!("resource \"x\" \"y\" {{\n  {line}\n}}\n"), &path);
    // The block is closed before the line.
    assert_hidden(
        &format!("{}{line}\n", backend("s3", "encrypt = true")),
        &path,
    );
}

/// The name is `key` alone, the value has a folder and words, and the block is a backend's.
#[test]
fn a_path_is_only_known_in_the_block_under_its_name() {
    let path = ["client-portal/", "production-network"].concat();
    let line = format!("key = \"{path}\"");
    assert_readable(&format!(
        "remote_state {{\n  config = {{\n    {line}\n  }}\n}}\n"
    ));
    assert_readable(&backend(
        "s3",
        &format!("assume_role = {{\n      a = 1\n    }}\n    {line}"),
    ));
    // Under another name, or in another part of the block.
    let other = format!("kms_key = \"{path}\"");
    assert_hidden(&backend("s3", &other), &path);
    let inner = format!("assume_role = {{\n      {line}\n    }}");
    assert_hidden(&backend("s3", &inner), &path);
    // Without a folder, and with a part that is no word.
    let flat = ["clientportal-", "productionnetwork"].concat();
    assert_hidden(&backend("s3", &format!("key = \"{flat}\"")), &flat);
    let mixed = ["client-portal/", "proDuction-neTwork"].concat();
    assert_hidden(&backend("s3", &format!("key = \"{mixed}\"")), &mixed);
    // An empty part is no fault: a leading slash.
    assert_readable(&backend("s3", &format!("key = \"/{path}\"")));
}

#[test]
fn a_state_path_is_no_finding() {
    let text = backend("s3", "key = \"client-portal/production.tfstate\"");
    let lines =
        match_lines_for_rule_in_file(&text, "SEC-NO-HARDCODED-SECRETS-1", "infra/main.tf", true);
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn a_real_secret_beside_the_state_path_stays_hidden() {
    let secret = body(40, ALNUM, 3);
    for name in ["secret_key", "access_key", "sse_customer_key", "token"] {
        let text = backend(
            "s3",
            &format!("key = \"client-portal/production.tfstate\"\n    {name} = \"{secret}\""),
        );
        assert_hidden(&text, &secret);
        assert!(redact_str(&text).contains("client-portal/production.tfstate"));
    }
}

#[test]
fn a_random_text_under_the_bare_name_stays_hidden() {
    for value in [
        body(32, ALNUM, 5),
        body(32, HEX, 7),
        body(32, LOWER_DIGITS, 9),
        format!("shared/{}", body(32, ALNUM, 11)),
    ] {
        assert_hidden(&backend("s3", &format!("key = \"{value}\"")), &value);
        let as_file = format!("{value}.tfstate");
        assert_hidden(&backend("s3", &format!("key = \"{as_file}\"")), &value);
    }
}

#[test]
fn the_ending_alone_does_not_clear_a_secret_name() {
    for name in [
        "password",
        "client_secret",
        "api_key",
        "access_key",
        "x-api-key",
    ] {
        let value = "client-portal/production.tfstate";
        assert_hidden(&format!("{name} = \"{value}\""), value);
        assert_hidden(&backend("s3", &format!("{name} = \"{value}\"")), value);
    }
}

#[test]
fn a_vendor_key_as_the_state_path_stays_hidden() {
    let planted = crate::fixtures::planted(SecretShape::GitHubToken);
    assert_hidden(
        &backend("s3", &format!("key = \"{}/x.tfstate\"", planted.value)),
        &planted.value,
    );
}
