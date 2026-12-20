//! PR 1033 (#1026) review: secret-shaped names still copied, plus the product owner's rulings
//! on a digit joined to an exact name and on a name that starts with `env`. The names below are
//! made up.

use super::*;
use std::fs;

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn left_out(copy: &WorktreeCopy) -> Vec<(String, ExclusionRule)> {
    let mut named: Vec<(String, ExclusionRule)> = copy
        .left_out()
        .iter()
        .map(|f| (f.path.clone(), f.rule))
        .collect();
    named.sort();
    named
}

fn assert_rule(names: &[&str], rule: ExclusionRule) {
    for name in names {
        assert_eq!(exclusion_rule(name), Some(rule), "{name:?}");
    }
}

fn assert_copied(names: &[&str]) {
    for name in names {
        assert_eq!(exclusion_rule(name), None, "{name:?} must be copied");
    }
}

// ---- Environment words and copy markers go through `is_one_of` ----

#[test]
fn a_digit_joined_to_an_environment_word_does_not_hide_a_separated_secret_name() {
    assert_rule(&["secrets-prod2.js"], ExclusionRule::SeparatedSecretName);
}

#[test]
fn a_digit_joined_to_an_environment_word_does_not_hide_a_key_or_token_name() {
    assert_rule(&["token-prod2.js"], ExclusionRule::UnsureKeyOrTokenName);
}

#[test]
fn a_digit_joined_to_an_environment_word_in_a_folder_keeps_the_secret_folder_rule() {
    assert_eq!(
        folder_rule("secrets-prod2"),
        Some(ExclusionRule::SecretFolder)
    );
}

#[test]
fn a_digit_joined_to_a_copy_marker_does_not_hide_a_secret_name_or_folder() {
    assert_rule(
        &["acme-secrets copy2.js"],
        ExclusionRule::SeparatedSecretName,
    );
    assert_eq!(
        folder_rule("secrets_backup2"),
        Some(ExclusionRule::SecretFolder)
    );
}

// ---- Dotted env names with common suffixes ----

#[test]
fn app_env_test_is_an_env_file() {
    assert_rule(&["app.env.test"], ExclusionRule::EnvFile);
}

#[test]
fn app_env_ci_is_an_env_file() {
    assert_rule(&["app.env.ci"], ExclusionRule::EnvFile);
}

#[test]
fn app_env_save_is_an_env_file() {
    assert_rule(&["app.env.save"], ExclusionRule::EnvFile);
}

#[test]
fn app_env_txt_is_an_env_file() {
    assert_rule(&["app.env.txt"], ExclusionRule::EnvFile);
}

// ---- Plural qualifiers and unlisted kinds ----

#[test]
fn a_plural_qualifier_before_token_is_a_qualified_key_or_token_name() {
    assert_rule(
        &["sessions_token.py"],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
    assert_rule(
        &["clients_key.py", "apis_token.js", "sessionstoken.py"],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
}

#[test]
fn an_encryption_key_source_file_is_a_qualified_key_or_token_name() {
    assert_rule(
        &["encryption_key.py"],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
}

#[test]
fn an_id_token_source_file_is_a_qualified_key_or_token_name() {
    assert_rule(&["id_token.py"], ExclusionRule::QualifiedKeyOrTokenName);
}

// ---- Product owner ruling 1: a digit on an exact name is the same name ----

#[test]
fn a_digit_on_an_env_exact_name_is_an_env_file() {
    assert_rule(
        &[".env2", ".envrc2", ".envrc2.md", "prod.env2"],
        ExclusionRule::EnvFile,
    );
}

#[test]
fn a_digit_on_an_ssh_key_name_is_a_private_ssh_key() {
    assert_rule(
        &["id_rsa2", "id_rsa2.md", "id_ed25519_work2"],
        ExclusionRule::SshKey,
    );
    assert_copied(&["id_rsa.pub", "id_rsa2.pub", "id_rsa2x.md"]);
}

#[test]
fn a_digit_on_another_exact_name_is_the_same_name() {
    assert_rule(&[".netrc2", ".pypirc2"], ExclusionRule::PackageLogin);
    assert_rule(&[".npmrc2", ".yarnrc.yml2"], ExclusionRule::RegistryConfig);
    assert_rule(&[".git-credentials2"], ExclusionRule::CredentialsFile);
    assert_rule(&["server.pem2"], ExclusionRule::KeyOrCertificate);
    assert_eq!(folder_rule(".ssh2"), Some(ExclusionRule::SecretFolder));
    assert_eq!(folder_rule(".gnupg2"), Some(ExclusionRule::SecretFolder));
    assert_eq!(folder_rule(".aws2"), Some(ExclusionRule::SecretFolder));
}

// ---- Product owner ruling 2: `env` first with an environment or copy word after it ----

#[test]
fn env_first_with_an_environment_or_copy_word_after_it_is_an_env_file() {
    assert_rule(
        &[
            "env.local",
            "env.prod",
            "env.backup",
            "env.local.bak",
            "ENV.LOCAL",
        ],
        ExclusionRule::EnvFile,
    );
}

#[test]
fn env_first_without_an_environment_or_copy_word_stays_copied() {
    assert_copied(&[
        "env",
        "env.ts",
        "env.d.ts",
        "env.1",
        "env.example",
        "environment.ts",
    ]);
    assert_eq!(folder_rule("env"), None);
    assert_eq!(folder_rule("environment"), None);
}

// ---- Every new form is left out of a real copy and recorded, and the opt-in still overrides ----

#[test]
fn every_new_secret_shaped_name_is_left_out_of_a_real_copy_and_recorded() {
    let src = tempfile::tempdir().unwrap();
    let left = [
        ("secrets-prod2.js", ExclusionRule::SeparatedSecretName),
        ("token-prod2.js", ExclusionRule::UnsureKeyOrTokenName),
        ("secrets-prod2/config.rs", ExclusionRule::SecretFolder),
        ("acme-secrets copy2.js", ExclusionRule::SeparatedSecretName),
        ("app.env.test", ExclusionRule::EnvFile),
        ("app.env.ci", ExclusionRule::EnvFile),
        ("app.env.save", ExclusionRule::EnvFile),
        ("app.env.txt", ExclusionRule::EnvFile),
        ("sessions_token.py", ExclusionRule::QualifiedKeyOrTokenName),
        ("encryption_key.py", ExclusionRule::QualifiedKeyOrTokenName),
        ("id_token.py", ExclusionRule::QualifiedKeyOrTokenName),
        (".env2", ExclusionRule::EnvFile),
        ("id_rsa2", ExclusionRule::SshKey),
        ("env.local", ExclusionRule::EnvFile),
        ("env.prod", ExclusionRule::EnvFile),
        ("env.backup", ExclusionRule::EnvFile),
    ];
    for (name, _) in left {
        write(src.path(), name, "made-up");
    }
    let copied = [
        "src/env.ts",
        "src/environment.ts",
        "docs/README.env.md",
        "app.env.example",
        "src/token.rs",
        "id_rsa2.pub",
    ];
    for name in copied {
        write(src.path(), name, "fn main() {}");
    }
    let copy = copy_worktree(src.path()).unwrap();
    let mut expected: Vec<(String, ExclusionRule)> =
        left.iter().map(|(n, r)| (n.to_string(), *r)).collect();
    expected.sort();
    assert_eq!(left_out(&copy), expected);
    for name in copied {
        assert!(copy.path().join(name).is_file(), "{name} must be copied");
    }
    assert_eq!(copy.files(), copied.len());
}

#[test]
fn the_opt_in_still_overrides_every_new_form() {
    let src = tempfile::tempdir().unwrap();
    let left = [
        ("secrets-prod2.js", ExclusionRule::SeparatedSecretName),
        ("token-prod2.js", ExclusionRule::UnsureKeyOrTokenName),
        ("secrets-prod2/config.rs", ExclusionRule::SecretFolder),
        ("app.env.test", ExclusionRule::EnvFile),
        ("app.env.txt", ExclusionRule::EnvFile),
        ("sessions_token.py", ExclusionRule::QualifiedKeyOrTokenName),
        ("encryption_key.py", ExclusionRule::QualifiedKeyOrTokenName),
        ("id_token.py", ExclusionRule::QualifiedKeyOrTokenName),
        (".env2", ExclusionRule::EnvFile),
        ("id_rsa2", ExclusionRule::SshKey),
        ("env.local", ExclusionRule::EnvFile),
    ];
    for (name, _) in left {
        write(src.path(), name, "made-up");
    }
    let options = CopyOptions {
        opt_in: left.iter().map(|(name, _)| (*name).to_string()).collect(),
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.left_out().is_empty(), "{:?}", copy.left_out());
    for (name, _) in left {
        assert!(copy.path().join(name).is_file(), "{name} must be copied");
    }
    let mut expected: Vec<(String, ExclusionRule)> =
        left.iter().map(|(n, r)| (n.to_string(), *r)).collect();
    expected.sort();
    let mut opted: Vec<(String, ExclusionRule)> = copy
        .opted_in()
        .iter()
        .map(|f| (f.path.clone(), f.rule))
        .collect();
    opted.sort();
    assert_eq!(opted, expected);
}
