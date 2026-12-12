//! #935, EM ruling round 1 on PR 949: the silent-copy bypasses found in review. An unreadable
//! character inserted or standing for a separator, separators other than `.`, `-` and `_`, the
//! `.env` and SSH key names with a suffix, folders that hold a secret word with a suffix, and the
//! singular `credential`. The names below are made up.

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

// ---- Must-fix 1: an unreadable character inserted or standing for a separator ----

#[test]
fn an_unreadable_character_inserted_or_standing_for_a_separator_is_unsure() {
    assert_rule(
        &[
            // U+0483 combining Cyrillic titlo, a mark the fold does not list.
            "se\u{0483}crets.yml",
            // U+A4F8, a Lisu letter that draws as a baseline dot.
            "\u{A4F8}env",
            // U+2219 bullet operator standing for the dot.
            "prod\u{2219}secret.exs",
        ],
        ExclusionRule::UnsureLookAlike,
    );
}

#[test]
fn a_folder_with_an_inserted_unreadable_character_is_left_out_as_unsure() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "se\u{0483}crets/prod.yml", "key: made-up");
    write(src.path(), "\u{13DA}ecrets/prod.yml", "key: made-up");
    let copy = copy_worktree(src.path()).unwrap();
    let mut expected = vec![
        (
            "se\u{0483}crets/prod.yml".to_string(),
            ExclusionRule::UnsureLookAlike,
        ),
        (
            "\u{13DA}ecrets/prod.yml".to_string(),
            ExclusionRule::UnsureLookAlike,
        ),
    ];
    expected.sort();
    assert_eq!(left_out(&copy), expected);
    assert_eq!(copy.files(), 0);
}

#[test]
fn folder_rule_is_unsure_on_a_swapped_or_inserted_letter() {
    for name in [
        // Cherokee `Ꮪ` (U+13DA) swapped for `S`.
        "\u{13DA}ecrets",
        "se\u{0483}crets",
        // `ǥ` (U+01E5), a look-alike the fold does not list, in `.gnupg`.
        ".\u{01E5}nupg",
        // Cherokee `Ꮃ` (U+13B3) for `w` in `.aws`.
        ".a\u{13B3}s",
    ] {
        assert_eq!(
            folder_rule(name),
            Some(ExclusionRule::UnsureLookAlike),
            "{name:?}"
        );
    }
    assert!(WATCHED_WORDS.contains(&"gnupg"));
    assert!(WATCHED_WORDS.contains(&"aws"));
}

// ---- Must-fix 2: every separator, and the exact-name rules with a suffix ----

#[test]
fn any_ascii_character_that_is_not_a_letter_or_digit_separates_words() {
    assert_rule(
        &["api key.sh", "deploy token.txt", "token~"],
        ExclusionRule::KeyOrTokenNamedFile,
    );
    assert_rule(
        &[
            "prod secrets.js",
            "prod+secrets.js",
            "prod-secrets (1).js",
            "prod-secrets copy.js",
            // A copy marker after the word does not hide it.
            "acme-secrets copy.js",
            "acme-secrets (2).js",
            "acme_secrets.bak.js",
        ],
        ExclusionRule::SeparatedSecretName,
    );
}

#[test]
fn unicode_white_space_separates_words() {
    assert_rule(
        &[
            "prod\u{00A0}secrets.js",
            "prod\u{2002}secrets.js",
            "prod\u{3000}secrets.js",
        ],
        ExclusionRule::SeparatedSecretName,
    );
    assert_rule(
        &["api\u{202F}key.sh", "deploy\u{205F}token.txt"],
        ExclusionRule::KeyOrTokenNamedFile,
    );
}

#[test]
fn an_env_file_with_any_suffix_after_a_separator_stays_out() {
    assert_rule(
        &[
            ".env-production",
            ".env_local",
            ".env~",
            ".env copy",
            ".ENV-prod",
        ],
        ExclusionRule::EnvFile,
    );
    assert_copied(&[".envoy.yml", ".environment.ts", ".envrc2.md"]);
}

#[test]
fn an_ssh_key_name_with_any_suffix_after_a_separator_stays_out() {
    assert_rule(
        &[
            "id_rsa.bak",
            "id_rsa-old",
            "id_ed25519_work",
            "id_rsa~",
            "id_ecdsa copy",
        ],
        ExclusionRule::SshKey,
    );
    assert_copied(&["id_rsa.pub", "id_ed25519_work.pub", "id_rsa2.md"]);
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "backup/id_rsa.bak", "made-up key");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![("backup/id_rsa.bak".to_string(), ExclusionRule::SshKey)]
    );
}

#[test]
fn the_copied_lists_stay_copied_with_the_wider_separators() {
    assert_copied(&[
        "monkey.sh",
        "secret.go",
        "secrets.rs",
        "secrets_manager.rs",
        "secrets_manager copy.rs",
        "secret-store.ts",
        "credentials.rs",
        "credentials.service.ts",
        "credentials.spec.ts",
        "secrets.service.ts",
        "secrets.spec.ts",
        "secrets.d.ts",
        "test_secret_rotation.py",
        "test_credentials.py",
        "secretary.config.js",
        "token.rs",
        "cache_key.rs",
        "next_token.ts",
        "deploy.sh",
    ]);
}

// ---- Must-fix 3: a folder that holds a secret word with a suffix ----

#[test]
fn a_folder_holding_a_secret_word_with_a_suffix_leaves_out_its_non_source_files() {
    let src = tempfile::tempdir().unwrap();
    let left = [
        ("secrets.d/prod.yml", ExclusionRule::FileInSecretNamedFolder),
        ("secrets.d/hook.sh", ExclusionRule::FileInSecretNamedFolder),
        ("secrets_backup/db.yml", ExclusionRule::SecretFolder),
        ("secrets-old/prod.json", ExclusionRule::SecretFolder),
        ("secret_files/x.txt", ExclusionRule::FileInSecretNamedFolder),
        ("credentials_2024/aws.json", ExclusionRule::SecretFolder),
        // A digit joined to the secret word is read as the word (#1026, item 3): the folder is
        // named for secrets, so the strong rule.
        ("secrets2/prod.yml", ExclusionRule::SecretFolder),
        (
            "src/secret-store/dev.yml",
            ExclusionRule::FileInSecretNamedFolder,
        ),
        // A secret folder inside a weaker one leaves out everything below it.
        ("src/secret-store/.ssh/config", ExclusionRule::SecretFolder),
        // A weaker folder inside a secret folder keeps the secret folder's rule.
        ("secrets/secret-store/mod.rs", ExclusionRule::SecretFolder),
    ];
    for (name, _) in left {
        write(src.path(), name, "key: made-up");
    }
    let copied = [
        "src/secret-store/mod.rs",
        "src/secrets_manager/lib.rs",
        "tests/test_secret_rotation/main.py",
        "secrets.d/hook.ts",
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
    let text = ExclusionRule::FileInSecretNamedFolder.describe();
    assert!(text.contains("no source code extension"), "{text}");
    assert!(text.contains("opt"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_link_in_a_folder_holding_a_secret_word_follows_the_same_test() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "notes.txt", "public");
    fs::create_dir_all(src.path().join("secrets.d")).unwrap();
    std::os::unix::fs::symlink("../notes.txt", src.path().join("secrets.d/prod.yml")).unwrap();
    std::os::unix::fs::symlink("../notes.txt", src.path().join("secrets.d/hook.ts")).unwrap();
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "secrets.d/prod.yml".to_string(),
            ExclusionRule::FileInSecretNamedFolder
        )]
    );
    assert!(fs::symlink_metadata(copy.path().join("secrets.d/hook.ts"))
        .unwrap()
        .file_type()
        .is_symlink());
}

// ---- Ruling on question 7: the singular `credential` ----

#[test]
fn the_singular_credential_is_read_like_credentials() {
    assert_rule(
        &[
            "gcp-credential.json",
            "credential",
            "credential.sh",
            "aws.credential.js",
        ],
        ExclusionRule::CredentialsFile,
    );
    assert_rule(&["app.credential_v2.js"], ExclusionRule::UnsureSecretName);
    assert_rule(&["prod-credential.ts"], ExclusionRule::SeparatedSecretName);
    assert_eq!(folder_rule("credential"), Some(ExclusionRule::SecretFolder));
    assert_copied(&[
        "credential.rs",
        "credential_provider.ts",
        "test_credential.py",
    ]);
}
