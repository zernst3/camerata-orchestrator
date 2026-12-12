//! #935: the other forms a secret takes in a worktree stay out of the container's copy too:
//! secret folders, files named for a key or token, `-` and `_` separators, look-alike letters
//! and hard links. Each form is named in the run record with a reason that is true of the file.
//! The `d` code role marks only a type declaration file (`.d.ts`, `.d.mts`, `.d.cts`). The names
//! below are made up.

use super::*;
use crate::container_runner::record::ContainerRunRecord;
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

fn record_lines(copy: &WorktreeCopy) -> Vec<String> {
    ContainerRunRecord {
        left_out: copy.left_out().to_vec(),
        ..ContainerRunRecord::default()
    }
    .left_out_lines()
}

fn out(names: &[&str], rule: ExclusionRule) -> Vec<(String, ExclusionRule)> {
    names.iter().map(|n| (n.to_string(), rule)).collect()
}

// ---- Folders ----

#[test]
fn every_file_under_a_secret_folder_stays_out_and_each_is_named() {
    let src = tempfile::tempdir().unwrap();
    let below_secret_folders = [
        "secrets/production.yml",
        "secrets/nested/deeper/app.js",
        ".secrets/x.txt",
        ".ssh/known_hosts",
        ".ssh/config",
        ".gnupg/pubring.kbx",
        ".aws/config",
        "config/secrets/prod.js",
        "deploy/k8s-secrets/db.yaml",
        "deploy/prod_credentials/db.json",
        "infra/secrets-prod/vars.tf",
        "credentials/service.rs",
        ".api-keys/acme.txt",
        ".tokens/ci.txt",
    ];
    for name in below_secret_folders {
        write(src.path(), name, "ACME_API_KEY=made-up");
    }
    // A folder that is about secrets rather than named for them keeps its code.
    let copied = [
        "src/secret-store/mod.rs",
        "src/secrets_manager/lib.rs",
        "tests/test_secret_rotation/main.py",
        "src/keys.rs",
        "src/app.rs",
    ];
    for name in copied {
        write(src.path(), name, "fn main() {}");
    }
    let copy = copy_worktree(src.path()).unwrap();
    let mut expected = out(&below_secret_folders, ExclusionRule::SecretFolder);
    expected.sort();
    assert_eq!(left_out(&copy), expected);
    for name in copied {
        assert!(copy.path().join(name).is_file(), "{name} must be copied");
    }
    assert_eq!(copy.files(), copied.len());
    // Nothing of a secret folder reaches the copy, not even the empty folder.
    assert!(!copy.path().join("secrets").exists());
    assert!(!copy.path().join(".ssh").exists());
    assert!(!copy.path().join("config/secrets").exists());
    assert!(record_lines(&copy).contains(
        &"Left out of the container's copy: secrets/production.yml (a file inside a folder \
          named for secrets, credentials, keys or tokens, or a folder that holds keys or logins \
          by convention (.ssh, .gnupg, .aws), left out whatever its extension)"
            .to_string()
    ));
}

#[test]
fn a_file_own_rule_wins_over_its_secret_folder() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "secrets/.env", "ACME=1");
    write(src.path(), "secrets/readme.md", "notes");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            ("secrets/.env".to_string(), ExclusionRule::EnvFile),
            ("secrets/readme.md".to_string(), ExclusionRule::SecretFolder),
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_link_inside_a_secret_folder_stays_out_and_is_named() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "notes.txt", "public");
    fs::create_dir_all(src.path().join(".ssh")).unwrap();
    std::os::unix::fs::symlink("../notes.txt", src.path().join(".ssh/authorized_keys")).unwrap();
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            ".ssh/authorized_keys".to_string(),
            ExclusionRule::SecretFolder
        )]
    );
    assert!(copy.path().join("notes.txt").is_file());
}

#[test]
fn a_secret_folder_file_can_be_opted_in_by_its_path() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "secrets/fixture.json", "{}");
    write(src.path(), "secrets/prod.yml", "key: made-up");
    let options = CopyOptions {
        opt_in: vec!["secrets/fixture.json".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![("secrets/prod.yml".to_string(), ExclusionRule::SecretFolder)]
    );
    assert_eq!(
        copy.opted_in(),
        &[LeftOutFile {
            path: "secrets/fixture.json".to_string(),
            rule: ExclusionRule::SecretFolder
        }]
    );
    assert!(copy.path().join("secrets/fixture.json").is_file());
    assert!(copy.opt_in_unmatched().is_empty());
}

#[test]
fn folder_rule_reads_names_like_the_file_rule() {
    for name in [
        "secrets",
        "secret",
        "credentials",
        ".secrets",
        ".ssh",
        ".gnupg",
        ".aws",
        "k8s-secrets",
        "prod_credentials",
        "secrets-prod",
        "SECRETS",
        "config.secrets",
        ".keys",
        ".tokens",
        ".api_keys",
        // A digit joined to the secret word is read as the word (#1026, item 3).
        "secrets2",
    ] {
        assert_eq!(
            folder_rule(name),
            Some(ExclusionRule::SecretFolder),
            "{name}"
        );
    }
    // A folder that only holds a secret word leaves out its files with no source code
    // extension, so its code is still copied (EM ruling round 1 on PR 949).
    for name in [
        "secret-store",
        "secrets_manager",
        "test_secret_rotation",
        "secretary",
        "secrets.d",
        "secret_files",
    ] {
        assert_eq!(
            folder_rule(name),
            Some(ExclusionRule::FileInSecretNamedFolder),
            "{name}"
        );
    }
    // A plain `keys` folder passes down the weaker rule (the product owner's ruling on #1004);
    // `tokens` is copied, because design token JSON is a build input.
    assert_eq!(folder_rule("keys"), Some(ExclusionRule::FileInKeysFolder));
    for name in ["src", "tokens", "keyboard", ".github", ".config"] {
        assert_eq!(folder_rule(name), None, "{name}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_folder_whose_name_is_not_text_leaves_its_files_out() {
    use std::os::unix::ffi::OsStrExt;
    let src = tempfile::tempdir().unwrap();
    let folder = src.path().join(std::ffi::OsStr::from_bytes(b"s\xffcrets"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("prod.yml"), "key: made-up").unwrap();
    let copy = copy_worktree(src.path()).unwrap();
    let named = left_out(&copy);
    assert_eq!(named.len(), 1, "{named:?}");
    assert_eq!(named[0].1, ExclusionRule::FolderNameNotText);
    assert!(named[0].0.ends_with("/prod.yml"), "{named:?}");
    assert_eq!(copy.files(), 0);
}

// ---- SSH key names ----

#[test]
fn every_private_ssh_key_name_stays_out() {
    for name in [
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        "id_ecdsa_sk",
        "id_ed25519_sk",
    ] {
        assert_eq!(exclusion_rule(name), Some(ExclusionRule::SshKey), "{name}");
    }
    assert_eq!(exclusion_rule("id_rsa.pub"), None);
}

// ---- Key or token names ----

#[test]
fn a_script_or_plain_file_named_for_a_key_or_token_stays_out() {
    for name in [
        "api_key.sh",
        "deploy-token.sh",
        "set_api_keys.ps1",
        "token",
        ".token",
        "api-key",
        "keys.txt",
        "github.token",
        "service-account-key.json",
        "apikey.bat",
        "TOKENS.yml",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::KeyOrTokenNamedFile),
            "{name}"
        );
    }
}

#[test]
fn a_key_or_token_dotted_part_or_environment_pair_is_unsure_whatever_the_extension() {
    for name in [
        "prod.token.js",
        "app.keys.ts",
        "aws.apikey.py",
        "prod-token.js",
        "token_prod.ts",
        "staging-api-key.rb",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::UnsureKeyOrTokenName),
            "{name}"
        );
    }
    let text = ExclusionRule::UnsureKeyOrTokenName.describe();
    assert!(text.contains("unsure"), "{text}");
    assert!(text.contains("opt"), "{text}");
}

#[test]
fn source_and_words_that_only_hold_key_or_token_are_copied() {
    for name in [
        "monkey.sh",
        "keyboard.sh",
        "hotkeys.json",
        "tokenizer.rs",
        "cache_key.rs",
        "token.rs",
        "next_token.ts",
        "keys.rs",
        "token.service.ts",
        "deploy.sh",
    ] {
        assert_eq!(exclusion_rule(name), None, "{name} must be copied");
    }
}

#[test]
fn the_issue_key_and_token_scripts_stay_out_and_are_named() {
    let src = tempfile::tempdir().unwrap();
    for name in ["api_key.sh", "web/prod.token.js", "src/token.rs"] {
        write(src.path(), name, "export ACME_TOKEN=made-up");
    }
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            ("api_key.sh".to_string(), ExclusionRule::KeyOrTokenNamedFile),
            (
                "web/prod.token.js".to_string(),
                ExclusionRule::UnsureKeyOrTokenName
            ),
        ]
    );
    assert!(copy.path().join("src/token.rs").is_file());
    assert_eq!(
        record_lines(&copy)[0],
        "Left out of the container's copy: api_key.sh (a file with \"key\" or \"token\" as a \
         word of its name and no source code extension)"
    );
}

// ---- Separators ----

#[test]
fn a_secret_word_after_a_separator_or_beside_an_environment_name_is_unsure() {
    for name in [
        "prod-secrets.js",
        "prod_secrets.py",
        "acme-secret.ts",
        "aws_credentials.py",
        "app-credentials.js",
        "secrets-prod.js",
        "secrets_staging.rb",
        "secret-local.exs",
        "PROD-SECRETS.JS",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::SeparatedSecretName),
            "{name}"
        );
    }
    let text = ExclusionRule::SeparatedSecretName.describe();
    assert!(text.contains("unsure"), "{text}");
    assert!(text.contains("opt"), "{text}");
}

#[test]
fn a_separated_name_that_is_about_secrets_is_still_copied() {
    for name in [
        "secret-store.ts",
        "secrets_manager.rs",
        "test_secret_rotation.py",
        "credentials_provider.ts",
        "secret-store.spec.ts",
        "test_credentials.py",
        "test_secrets.py",
        "spec_secrets.rb",
    ] {
        assert_eq!(exclusion_rule(name), None, "{name} must be copied");
    }
}

#[test]
fn the_issue_separator_name_stays_out_and_is_named() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "config/prod-secrets.js", "module.exports = {}");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "config/prod-secrets.js".to_string(),
            ExclusionRule::SeparatedSecretName
        )]
    );
}

// ---- Look-alike letters ----

#[test]
fn look_alike_letters_are_read_as_the_letters_they_imitate() {
    let cases: &[(&str, ExclusionRule)] = &[
        // Cyrillic `е` (U+0435) for `e`.
        ("s\u{0435}crets.yml", ExclusionRule::SecretNamedFile),
        // Cyrillic `ѕ` (U+0455) for `s`.
        ("\u{0455}ecrets.sh", ExclusionRule::SecretNamedFile),
        // Fullwidth letters.
        (
            "\u{FF53}\u{FF45}\u{FF43}\u{FF52}\u{FF45}\u{FF54}\u{FF53}.txt",
            ExclusionRule::SecretNamedFile,
        ),
        // Greek omicron (U+03BF) for `o`.
        ("t\u{03BF}ken.sh", ExclusionRule::KeyOrTokenNamedFile),
        // Cyrillic `е` in `.env`.
        (".\u{0435}nv", ExclusionRule::EnvFile),
        // Cyrillic `і` (U+0456) in `id_rsa`.
        ("\u{0456}d_rsa", ExclusionRule::SshKey),
        // An accent and a combining mark.
        ("s\u{00E9}crets.yml", ExclusionRule::SecretNamedFile),
        ("se\u{0301}crets.yml", ExclusionRule::SecretNamedFile),
        // A zero-width space and a soft hyphen inside the word.
        ("secr\u{200B}ets.txt", ExclusionRule::SecretNamedFile),
        ("cred\u{00AD}entials.json", ExclusionRule::CredentialsFile),
        // Mathematical bold small `s` (U+1D42C).
        ("\u{1D42C}ecrets.yml", ExclusionRule::SecretNamedFile),
        // A fullwidth dot as the dotted part separator.
        ("prod\u{FF0E}secret.exs", ExclusionRule::DottedSecretPart),
        // A non-ASCII hyphen as a separator.
        ("prod\u{2010}secrets.js", ExclusionRule::SeparatedSecretName),
        // Upper case look-alikes.
        ("\u{0405}ECRETS.yml", ExclusionRule::SecretNamedFile),
    ];
    for (name, rule) in cases {
        assert_eq!(exclusion_rule(name), Some(*rule), "{name:?}");
    }
}

#[test]
fn a_letter_the_rules_cannot_read_inside_a_watched_word_stays_out_as_unsure() {
    for name in [
        // Cherokee `Ꮪ` (U+13DA) for `S`.
        "\u{13DA}ecrets.txt",
        // A CJK character in place of the `o` of token, beside readable letters.
        "t\u{53E3}ken.sh",
        // Cherokee `Ꭲ` (U+13A2) for `T`.
        "\u{13A2}oken.txt",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::UnsureLookAlike),
            "{name:?}"
        );
    }
    let text = ExclusionRule::UnsureLookAlike.describe();
    assert!(text.contains("unsure"), "{text}");
}

#[test]
fn names_in_other_scripts_and_plain_accents_are_copied() {
    for name in [
        "\u{30C9}\u{30AD}\u{30E5}\u{30E1}\u{30F3}\u{30C8}.md",
        "\u{8BF4}\u{660E}.md",
        "\u{C124}\u{BA85}.txt",
        "caf\u{00E9}.rs",
        "na\u{00EF}ve_test.py",
        "\u{0440}\u{0435}\u{0430}\u{0434}\u{043C}\u{0435}.md",
    ] {
        assert_eq!(exclusion_rule(name), None, "{name:?} must be copied");
    }
}

#[test]
fn a_look_alike_folder_name_is_a_secret_folder() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "\u{0455}ecrets/prod.yml", "key: made-up");
    write(src.path(), ".\u{0455}sh/config", "Host acme");
    let copy = copy_worktree(src.path()).unwrap();
    let mut expected = out(
        &["\u{0455}ecrets/prod.yml", ".\u{0455}sh/config"],
        ExclusionRule::SecretFolder,
    );
    expected.sort();
    assert_eq!(left_out(&copy), expected);
}

// ---- Hard links ----

#[cfg(unix)]
#[test]
fn a_hard_link_to_a_secret_stays_out_under_its_other_name() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), ".env", "ACME_API_KEY=made-up");
    fs::hard_link(src.path().join(".env"), src.path().join("notes.txt")).unwrap();
    write(src.path(), "readme.md", "hello");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (".env".to_string(), ExclusionRule::EnvFile),
            ("notes.txt".to_string(), ExclusionRule::HardLink),
        ]
    );
    assert!(!copy.path().join("notes.txt").exists());
    assert!(copy.path().join("readme.md").is_file());
    assert_eq!(
        record_lines(&copy)[1],
        "Left out of the container's copy: notes.txt (a file with more than one name (a hard \
         link): its other name may be a secret file, so it is left out to be safe; a job can \
         opt it in)"
    );
}

#[cfg(unix)]
#[test]
fn a_hard_link_to_a_file_outside_the_worktree_stays_out() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "id_rsa", "made-up key");
    let src = tempfile::tempdir().unwrap();
    fs::hard_link(outside.path().join("id_rsa"), src.path().join("data.bin")).unwrap();
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![("data.bin".to_string(), ExclusionRule::HardLink)]
    );
    assert_eq!(copy.files(), 0);
}

#[cfg(unix)]
#[test]
fn a_hard_link_can_be_opted_in() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "shared.json", "{}");
    let src = tempfile::tempdir().unwrap();
    fs::hard_link(
        outside.path().join("shared.json"),
        src.path().join("shared.json"),
    )
    .unwrap();
    let options = CopyOptions {
        opt_in: vec!["shared.json".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.left_out().is_empty());
    assert_eq!(
        copy.opted_in(),
        &[LeftOutFile {
            path: "shared.json".to_string(),
            rule: ExclusionRule::HardLink
        }]
    );
    assert!(copy.path().join("shared.json").is_file());
}

// ---- The `d` code role ----

#[test]
fn d_marks_code_only_on_a_type_declaration_file() {
    for name in [
        "secrets.d.ts",
        "secrets.d.mts",
        "secrets.d.cts",
        "credentials.d.ts",
    ] {
        assert_eq!(exclusion_rule(name), None, "{name} must be copied");
    }
    for name in [
        "secrets.d.js",
        "secrets.d.py",
        "credentials.d.rb",
        "secret.d.go",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::UnsureSecretName),
            "{name}"
        );
    }
}

// ---- Every reason is plain ----

#[test]
fn every_new_rule_has_a_plain_description() {
    for rule in [
        ExclusionRule::SecretFolder,
        ExclusionRule::FolderNameNotText,
        ExclusionRule::KeyOrTokenNamedFile,
        ExclusionRule::UnsureKeyOrTokenName,
        ExclusionRule::SeparatedSecretName,
        ExclusionRule::UnsureLookAlike,
        ExclusionRule::HardLink,
    ] {
        let text = rule.describe();
        assert!(!text.is_empty(), "{rule:?}");
        assert!(!text.contains('\u{2014}'), "{rule:?}");
    }
}
