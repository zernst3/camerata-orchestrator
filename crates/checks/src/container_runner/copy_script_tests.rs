//! #909: scripts named for credentials or secrets, names with a dotted secret or credentials
//! part, and names whose first part is a secret word followed by a part that is not a code role,
//! stay out of the container's copy. The names below are made up.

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

/// The shell and script-runner extensions the product owner took off the source list (#909).
const SCRIPT_EXTENSIONS: &[&str] = &[
    "sh", "bash", "zsh", "fish", "ksh", "ps1", "psm1", "bat", "cmd",
];

#[test]
fn no_shell_or_script_runner_extension_is_a_source_extension() {
    for ext in SCRIPT_EXTENSIONS {
        assert!(!SOURCE_EXTENSIONS.contains(ext), "{ext} must not be listed");
        assert_eq!(
            exclusion_rule(&format!("secrets.{ext}")),
            Some(ExclusionRule::SecretNamedFile),
            "secrets.{ext}"
        );
        assert_eq!(
            exclusion_rule(&format!("credentials.{ext}")),
            Some(ExclusionRule::CredentialsFile),
            "credentials.{ext}"
        );
        assert_eq!(
            exclusion_rule(&format!("deploy.{ext}")),
            None,
            "deploy.{ext}"
        );
    }
}

#[test]
fn the_issue_names_stay_out_and_are_named_while_deploy_and_source_are_copied() {
    let src = tempfile::tempdir().unwrap();
    for name in [
        "credentials.sh",
        "scripts/secrets.sh",
        "config/prod.secret.exs",
        "web/config.secrets.js",
        "deploy.sh",
        "src/credentials.rs",
    ] {
        write(src.path(), name, "export ACME_API_KEY=made-up");
    }
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (
                "config/prod.secret.exs".to_string(),
                ExclusionRule::DottedSecretPart
            ),
            ("credentials.sh".to_string(), ExclusionRule::CredentialsFile),
            (
                "scripts/secrets.sh".to_string(),
                ExclusionRule::SecretNamedFile
            ),
            (
                "web/config.secrets.js".to_string(),
                ExclusionRule::DottedSecretPart
            ),
        ]
    );
    assert!(copy.path().join("deploy.sh").is_file());
    assert!(copy.path().join("src/credentials.rs").is_file());
    assert_eq!(copy.files(), 2);
    // Each reason in the run record is true of its file: the two with a source extension are
    // not called files with no source code extension (EM ruling, round 1 of PR 928).
    assert_eq!(
        record_lines(&copy),
        vec![
            "Left out of the container's copy: config/prod.secret.exs (a name with \"secret\" or \
             \"secrets\" as a dotted part, left out whatever its extension)"
                .to_string(),
            "Left out of the container's copy: credentials.sh (a credentials file)".to_string(),
            "Left out of the container's copy: scripts/secrets.sh (a file with \"secret\" in its \
             name and no source code extension)"
                .to_string(),
            "Left out of the container's copy: web/config.secrets.js (a name with \"secret\" or \
             \"secrets\" as a dotted part, left out whatever its extension)"
                .to_string(),
        ]
    );
}

#[test]
fn a_dotted_secret_part_stays_out_whatever_the_extension() {
    for name in [
        "prod.secret.exs",
        "config.secrets.js",
        "app.SECRET.yaml",
        ".secrets.ts",
        "a.b.secrets.rs",
        "dev.secret.py",
        "staging.secrets.go",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::DottedSecretPart),
            "{name}"
        );
    }
}

#[test]
fn a_dotted_credentials_part_gets_the_hard_credentials_rule() {
    for name in [
        "aws.credentials.js",
        "prod.credentials.exs",
        "app.CREDENTIALS.ts",
        ".credentials.py",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::CredentialsFile),
            "{name}"
        );
    }
}

#[test]
fn a_dotted_part_that_may_name_a_secret_stays_out_and_says_it_is_unsure() {
    for name in [
        "prod.secret_key.exs",
        "config.secrets-v2.js",
        "aws.credentials_v2.js",
        "app.client_secret.rb",
    ] {
        assert_eq!(
            exclusion_rule(name),
            Some(ExclusionRule::UnsureSecretName),
            "{name}"
        );
    }
    let text = ExclusionRule::UnsureSecretName.describe();
    assert!(text.contains("unsure"), "{text}");
    assert!(text.contains("opt"), "{text}");
}

#[test]
fn a_first_part_naming_a_secret_with_a_middle_part_that_is_not_a_code_role_is_unsure() {
    let src = tempfile::tempdir().unwrap();
    let unsure = [
        "secrets.prod.js",
        "config/secret.local.exs",
        "credentials.prod.js",
        "secret.config.js",
        "secrets.service.prod.ts",
    ];
    for name in unsure {
        write(src.path(), name, "module.exports = { key: \"made-up\" }");
    }
    for name in ["secrets.service.ts", "secrets.spec.ts"] {
        write(src.path(), name, "export {}");
    }
    let copy = copy_worktree(src.path()).unwrap();
    let mut expected: Vec<(String, ExclusionRule)> = unsure
        .iter()
        .map(|n| (n.to_string(), ExclusionRule::UnsureSecretName))
        .collect();
    expected.sort();
    assert_eq!(left_out(&copy), expected);
    assert!(copy.path().join("secrets.service.ts").is_file());
    assert!(copy.path().join("secrets.spec.ts").is_file());
    let lines = record_lines(&copy);
    assert_eq!(lines.len(), unsure.len(), "{lines:?}");
    let credentials_line = "Left out of the container's copy: credentials.prod.js (a name that \
                            may name a secret or credentials file (unsure, so left out to be \
                            safe; a job can opt it in if it is source code))";
    assert!(lines.iter().any(|l| l == credentials_line), "{lines:?}");
}

#[test]
fn source_files_whose_first_part_names_a_secret_are_still_copied() {
    for name in [
        "secret.go",
        "secrets.rs",
        "secrets_manager.rs",
        "secret-store.ts",
        "credentials.rs",
        "credentials.service.ts",
        "credentials.spec.ts",
        "credentials.test.ts",
        "secrets.service.ts",
        "secrets.spec.ts",
        "secrets.d.ts",
        "secrets.service.spec.ts",
        "test_secret_rotation.py",
        "secretary.config.js",
    ] {
        assert_eq!(exclusion_rule(name), None, "{name} must be copied");
    }
}

#[test]
fn a_left_out_script_can_still_be_opted_in_per_job() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "credentials.sh", "export ACME_TOKEN=made-up");
    write(src.path(), "config/prod.secret.exs", "config :acme, key: 1");
    write(src.path(), "secrets.prod.js", "module.exports = {}");
    let options = CopyOptions {
        opt_in: vec![
            "credentials.sh".to_string(),
            "config/prod.secret.exs".to_string(),
            "secrets.prod.js".to_string(),
        ],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.left_out().is_empty(), "{:?}", copy.left_out());
    assert_eq!(
        copy.opted_in(),
        &[
            LeftOutFile {
                path: "config/prod.secret.exs".to_string(),
                rule: ExclusionRule::DottedSecretPart
            },
            LeftOutFile {
                path: "credentials.sh".to_string(),
                rule: ExclusionRule::CredentialsFile
            },
            LeftOutFile {
                path: "secrets.prod.js".to_string(),
                rule: ExclusionRule::UnsureSecretName
            },
        ]
    );
    assert!(copy.path().join("credentials.sh").is_file());
}
