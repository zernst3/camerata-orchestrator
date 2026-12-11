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
fn camel_case_leaves_out_code_named_for_a_kind_of_key_or_a_local_key() {
    // Accepted on review round 1 of PR 1015, and said so in the docs: a qualifier before the
    // word, or an environment name beside it, now reads in camelCase too.
    assert_rule(
        &["AuthTokenService.ts", "apiKeyProvider.ts"],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
    assert_rule(
        &["localStorageKeys.ts"],
        ExclusionRule::UnsureKeyOrTokenName,
    );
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

// ---- Item 2: a qualifier before `key` or `token` makes a source file name a secret ----

#[test]
fn a_source_file_named_for_a_kind_of_key_or_token_stays_out() {
    assert_rule(
        &[
            "api_key.py",
            "access_token.js",
            "private-key.ts",
            "auth_token.rb",
            "deploy-key.go",
            "signing_key.rs",
            "master-key.ex",
            "refresh_token.ts",
            "bearer-token.java",
            "service_key.py",
            "service-account-key.ts",
            "api_keys.py",
            "access-tokens.js",
            // Joined with no separator, as `apikey` is.
            "privatekey.ts",
            "authtoken.js",
            // camelCase reads as words (item 1).
            "apiKey.ts",
            "accessToken.js",
            // A code role part after it does not make it code: the name still names the key.
            "api_key.service.ts",
        ],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
}

#[test]
fn a_joined_qualifier_on_a_file_with_no_source_extension_names_a_key_word() {
    // The reason stays true of the file: it has no source code extension.
    assert_rule(
        &["privatekey.txt", "authtoken", "masterkey.json"],
        ExclusionRule::KeyOrTokenNamedFile,
    );
}

#[test]
fn a_key_or_token_source_file_without_a_qualifier_before_the_word_is_copied() {
    assert_copied(&[
        "token.rs",
        "cache_key.rs",
        "getToken.js",
        "TokenService.ts",
        "token.service.ts",
        "key_value_store.py",
        "primary_key.py",
        "token_auth.py",
        "api_client.ts",
        "access_log.rs",
    ]);
}

#[test]
fn a_qualified_key_name_is_named_in_the_run_record_with_a_true_reason() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "src/api_key.py", "ACME_API_KEY = 'made-up'");
    write(src.path(), "src/token.rs", "pub struct Token;");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "src/api_key.py".to_string(),
            ExclusionRule::QualifiedKeyOrTokenName
        )]
    );
    assert!(copy.path().join("src/token.rs").is_file());
    let describe = ExclusionRule::QualifiedKeyOrTokenName.describe();
    assert!(describe.contains("a kind of key or token"), "{describe}");
}

// ---- Item 3: unreadable characters in mixed roles fail closed ----

#[test]
fn two_unreadable_characters_in_different_roles_leave_the_name_out() {
    assert_rule(
        &[
            // `∙` (U+2219) for a separator and a combining Cyrillic titlo (U+0483) inserted.
            "prod\u{2219}se\u{0483}crets.exs",
            // Cherokee `Ꮪ` (U+13DA) for `S` and the titlo inserted.
            "\u{13DA}e\u{0483}crets.yml",
            // A separator look-alike and a swapped letter in `token`.
            "prod\u{2219}t\u{13A4}ken.js",
            // A separator look-alike before `.env`'s swapped letter.
            "app\u{2219}\u{13AC}nv.txt",
            // Side by side: Cherokee `Ꭱ` (U+13A1) for `r` carrying the titlo, in either order
            // (review round 1 on PR 1015).
            "sec\u{13A1}\u{0483}ets.yml",
            "sec\u{0483}\u{13A1}ets.yml",
            "prod-sec\u{13A1}\u{0483}ets.exs",
        ],
        ExclusionRule::UnsureLookAlike,
    );
}

#[test]
fn a_folder_with_unreadable_characters_in_different_roles_is_left_out() {
    assert_eq!(
        folder_rule("\u{13DA}e\u{0483}crets"),
        Some(ExclusionRule::UnsureLookAlike)
    );
    assert_eq!(
        folder_rule("k8s\u{2219}se\u{0483}crets"),
        Some(ExclusionRule::UnsureLookAlike)
    );
    assert_eq!(
        folder_rule("sec\u{13A1}\u{0483}ets"),
        Some(ExclusionRule::UnsureLookAlike)
    );
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "\u{13DA}e\u{0483}crets/prod.yml",
        "key: made-up",
    );
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "\u{13DA}e\u{0483}crets/prod.yml".to_string(),
            ExclusionRule::UnsureLookAlike
        )]
    );
}

#[test]
fn a_name_with_more_unreadable_runs_than_the_rules_read_fails_closed() {
    // Seven separate unreadable characters cannot all be read every way, so the name is out.
    // `z`, `q` and `j` are in no watched word, so no single reading meets a rule.
    let seven = "z\u{13A0}q\u{13A0}j\u{13A0}z\u{13A0}q\u{13A0}j\u{13A0}z\u{13A0}.md";
    assert_eq!(exclusion_rule(seven), Some(ExclusionRule::UnsureLookAlike));
    // Six are read every way, and this one meets no rule in any reading.
    let six = "z\u{13A0}q\u{13A0}j\u{13A0}z\u{13A0}q\u{13A0}j\u{13A0}.md";
    assert_eq!(exclusion_rule(six), None);
}

#[test]
fn a_name_whose_runs_would_need_more_readings_than_the_cap_fails_closed() {
    // Six runs of two characters (5 to the power of 6 readings) are read every way and meet no
    // rule; six runs of three (6 to the power of 6) are past the cap, so the name is out.
    let two = "z\u{53E3}\u{53E3}q\u{53E3}\u{53E3}j\u{53E3}\u{53E3}z\u{53E3}\u{53E3}q\u{53E3}\u{53E3}j\u{53E3}\u{53E3}.md";
    assert_eq!(exclusion_rule(two), None);
    let three = "z\u{53E3}\u{53E3}\u{53E3}q\u{53E3}\u{53E3}\u{53E3}j\u{53E3}\u{53E3}\u{53E3}z\u{53E3}\u{53E3}\u{53E3}q\u{53E3}\u{53E3}\u{53E3}j\u{53E3}\u{53E3}\u{53E3}.md";
    assert_eq!(exclusion_rule(three), Some(ExclusionRule::UnsureLookAlike));
}

#[test]
fn names_in_other_scripts_with_unreadable_characters_are_still_copied() {
    assert_copied(&[
        "\u{30C9}\u{30AD}\u{30E5}\u{30E1}\u{30F3}\u{30C8}.md",
        "\u{8BF4}\u{660E}-\u{6587}\u{6863}.md",
        "\u{0440}\u{0435}\u{0430}\u{0434}\u{043C}\u{0435}.md",
        "caf\u{00E9}.rs",
        "notes\u{2219}draft.md",
    ]);
}

// ---- Item 4: the `env` extension and direnv's `.envrc` are env files ----

#[test]
fn a_file_with_the_env_extension_or_an_envrc_stays_out() {
    assert_rule(
        &[
            "prod.env",
            "app.env",
            "APP.ENV",
            "docker/web.env",
            ".envrc",
            ".envrc.local",
            ".envrc~",
        ],
        ExclusionRule::EnvFile,
    );
}

#[test]
fn code_and_names_that_only_hold_env_are_still_copied() {
    assert_copied(&[
        "env.ts",
        "environment.ts",
        "config.env.ts",
        "env.d.ts",
        ".envoy.yml",
        "envrc.md",
        "dotenv.rs",
        "prod.environment.json",
        // A dotted `env` part is not the extension (`docs/README.env.md` is pinned copied).
        "README.env.md",
    ]);
}

#[test]
fn an_env_extension_file_is_left_out_of_a_real_copy() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "deploy/prod.env", "ACME_API_KEY=made-up");
    write(src.path(), ".envrc", "export ACME_API_KEY=made-up");
    write(src.path(), "src/env.ts", "export const env = {}");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (".envrc".to_string(), ExclusionRule::EnvFile),
            ("deploy/prod.env".to_string(), ExclusionRule::EnvFile),
        ]
    );
    assert!(copy.path().join("src/env.ts").is_file());
}

// ---- Item 5: plain `keys/` folders pass down the weaker folder rule; `tokens/` is copied ----

#[test]
fn a_keys_folder_leaves_out_its_files_with_no_source_extension() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "keys/server.pem", "made-up");
    write(src.path(), "keys/acme.json", "{\"key\": \"made-up\"}");
    write(src.path(), "keys/mod.rs", "pub mod rotation;");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (
                "keys/acme.json".to_string(),
                ExclusionRule::FileInKeysFolder
            ),
            (
                "keys/server.pem".to_string(),
                ExclusionRule::KeyOrCertificate
            ),
        ]
    );
    assert!(copy.path().join("keys/mod.rs").is_file());
    assert_eq!(copy.files(), 1);
    let describe = ExclusionRule::FileInKeysFolder.describe();
    assert!(describe.contains("named for keys"), "{describe}");
    assert!(describe.contains("no source code extension"), "{describe}");
}

#[test]
fn folders_named_for_keys_get_the_weaker_rule_and_dot_folders_keep_the_strong_one() {
    for name in [
        "keys",
        "key",
        "Keys",
        "api-keys",
        "signing_keys",
        "keys_backup",
    ] {
        assert_eq!(
            folder_rule(name),
            Some(ExclusionRule::FileInKeysFolder),
            "{name}"
        );
    }
    assert_eq!(folder_rule(".keys"), Some(ExclusionRule::SecretFolder));
    for name in ["tokens", "design-tokens", "keyboard", "monkey", "keys-ui"] {
        assert_eq!(folder_rule(name), None, "{name}");
    }
}

#[test]
fn a_secret_folder_inside_a_keys_folder_keeps_its_own_rule() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "keys/secrets/rotate.rs", "fn main() {}");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "keys/secrets/rotate.rs".to_string(),
            ExclusionRule::SecretFolder
        )]
    );
}

#[test]
fn a_tokens_folder_is_copied_but_its_files_keep_their_own_rules() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "tokens/colors.json",
        "{\"primary\": \"#123456\"}",
    );
    write(src.path(), "tokens/api_token.txt", "made-up");
    write(src.path(), "tokens/prod.env", "ACME_API_KEY=made-up");
    let copy = copy_worktree(src.path()).unwrap();
    assert!(copy.path().join("tokens/colors.json").is_file());
    assert_eq!(
        left_out(&copy),
        vec![
            (
                "tokens/api_token.txt".to_string(),
                ExclusionRule::KeyOrTokenNamedFile
            ),
            ("tokens/prod.env".to_string(), ExclusionRule::EnvFile),
        ]
    );
}

#[test]
fn the_rules_added_for_1004_have_plain_descriptions() {
    for rule in [
        ExclusionRule::QualifiedKeyOrTokenName,
        ExclusionRule::FileInKeysFolder,
    ] {
        let text = rule.describe();
        assert!(!text.is_empty(), "{rule:?}");
        assert!(!text.contains(['\u{2014}', '\u{2013}']), "{rule:?}");
    }
}

// ---- Item 6: a package manifest the weaker folder rule leaves out is named with the opt-in ----

#[test]
fn package_manifests_are_known_by_name_and_extension() {
    for path in [
        "crates/secret-store/Cargo.toml",
        "packages/credentials-provider/package.json",
        "keys/go.mod",
        "Gemfile",
        "src/Acme.Secrets.csproj",
    ] {
        assert!(is_package_manifest(path), "{path}");
    }
    for path in [
        "crates/secret-store/config.toml",
        "package.json5",
        "go.mod.bak",
    ] {
        assert!(!is_package_manifest(path), "{path}");
    }
}

#[test]
fn every_manifest_the_weaker_folder_rules_leave_out_is_named_with_the_opt_in() {
    use crate::container_runner::command::Phase;
    use crate::container_runner::record::ContainerRunRecord;
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "packages/credentials-provider/package.json",
        "{}",
    );
    write(
        src.path(),
        "packages/credentials-provider/index.ts",
        "export {}",
    );
    write(src.path(), "keys/go.mod", "module acme/keys");
    write(src.path(), "keys/main.go", "package keys");
    write(src.path(), "secrets/package.json", "{}");
    let copy = copy_worktree(src.path()).unwrap();
    let record = ContainerRunRecord {
        left_out: copy.left_out().to_vec(),
        ..ContainerRunRecord::default()
    };
    let note = record
        .manifest_break_note(Phase::Install)
        .expect("two manifests were left out by the weaker folder rules");
    assert!(
        note.starts_with(
            "The install likely broke because the container's copy left out package \
             manifests: keys/go.mod, packages/credentials-provider/package.json."
        ),
        "{note}"
    );
    assert!(note.contains("opt_in_files"), "{note}");
    // A file below a folder named for secrets is out by the strong rule, not the weaker one.
    assert!(!note.contains("secrets/package.json"), "{note}");
    assert!(!note.contains(['\u{2014}', '\u{2013}']), "{note}");
    assert!(!note.contains(", or"), "no serial comma: {note}");
}
