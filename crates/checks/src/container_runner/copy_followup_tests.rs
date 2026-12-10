//! #1004, the review follow-ups to #935 (PR 949): camelCase names, key or token qualifiers on
//! source files, unreadable characters in mixed roles, `env` files and `keys/` folders. The
//! names below are made up.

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

// ---- Item 1: camelCase words are split before the secret word check ----

#[test]
fn a_camel_case_secret_or_key_name_stays_out() {
    assert_rule(
        &["prodSecrets.js", "awsCredentials.py", "AcmeSecrets.ts"],
        ExclusionRule::SeparatedSecretName,
    );
    assert_rule(
        &["privateKey.txt", "deployToken.json"],
        ExclusionRule::KeyOrTokenNamedFile,
    );
    // An acronym before a word is split as well (`AWSSecrets` reads `aws secrets`).
    assert_rule(&["AWSSecrets.js"], ExclusionRule::SeparatedSecretName);
    // An environment name joined by case reads as one beside the word.
    assert_rule(&["secretsProd.js"], ExclusionRule::SeparatedSecretName);
    assert_rule(&["prodToken.js"], ExclusionRule::UnsureKeyOrTokenName);
}

#[test]
fn camel_case_code_about_secrets_is_still_copied() {
    assert_copied(&[
        "SecretsManager.ts",
        "secretStore.js",
        "TokenService.ts",
        "getToken.js",
        "cacheKey.rs",
        "testSecretRotation.py",
        "README.md",
    ]);
}

#[test]
fn a_split_never_hides_a_name_the_rules_know_in_any_case() {
    // Mixed case may split a known name (`.NetRc` reads `.net-rc`); the unsplit reading still
    // leaves it out.
    assert_rule(&[".NetRc", ".PyPirc"], ExclusionRule::PackageLogin);
    assert_rule(&[".NpmRc"], ExclusionRule::RegistryConfig);
    assert_rule(&["Id_Rsa"], ExclusionRule::SshKey);
}

#[test]
fn a_camel_case_secret_folder_is_read_by_its_words() {
    assert_eq!(
        folder_rule("prodSecrets"),
        Some(ExclusionRule::SecretFolder)
    );
    assert_eq!(folder_rule("k8sSecrets"), Some(ExclusionRule::SecretFolder));
    assert_eq!(
        folder_rule("secretStore"),
        Some(ExclusionRule::FileInSecretNamedFolder)
    );
}

#[test]
fn a_route_folder_named_secret_in_brackets_is_still_a_secret_folder() {
    // A Next.js or SvelteKit dynamic route folder: the brackets separate, so `[secret]` is the
    // word alone and every file below it stays out.
    assert_eq!(folder_rule("[secret]"), Some(ExclusionRule::SecretFolder));
    assert_eq!(
        folder_rule("[...secrets]"),
        Some(ExclusionRule::SecretFolder)
    );
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "app/[secret]/page.tsx", "export default 1");
    write(src.path(), "src/routes/[secret]/+page.svelte", "<p></p>");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (
                "app/[secret]/page.tsx".to_string(),
                ExclusionRule::SecretFolder
            ),
            (
                "src/routes/[secret]/+page.svelte".to_string(),
                ExclusionRule::SecretFolder
            ),
        ]
    );
}

#[test]
fn a_camel_case_file_is_left_out_of_a_real_copy() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "config/prodSecrets.js", "module.exports = {}");
    write(src.path(), "keys/privateKey.txt", "made-up");
    write(src.path(), "src/SecretsManager.ts", "export {}");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (
                "config/prodSecrets.js".to_string(),
                ExclusionRule::SeparatedSecretName
            ),
            (
                "keys/privateKey.txt".to_string(),
                ExclusionRule::KeyOrTokenNamedFile
            ),
        ]
    );
    assert!(copy.path().join("src/SecretsManager.ts").is_file());
}
