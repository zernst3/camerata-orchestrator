//! #909: scripts named for credentials or secrets, and names with a dotted secret part, stay out
//! of the container's copy. The names below are made up.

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
                ExclusionRule::SecretNamedFile
            ),
            ("credentials.sh".to_string(), ExclusionRule::CredentialsFile),
            (
                "scripts/secrets.sh".to_string(),
                ExclusionRule::SecretNamedFile
            ),
            (
                "web/config.secrets.js".to_string(),
                ExclusionRule::SecretNamedFile
            ),
        ]
    );
    assert!(copy.path().join("deploy.sh").is_file());
    assert!(copy.path().join("src/credentials.rs").is_file());
    assert_eq!(copy.files(), 2);
    // The run record's lines name each one with its rule.
    let record = ContainerRunRecord {
        left_out: copy.left_out().to_vec(),
        ..ContainerRunRecord::default()
    };
    let lines = record.left_out_lines().join("\n");
    for name in [
        "credentials.sh",
        "scripts/secrets.sh",
        "config/prod.secret.exs",
        "web/config.secrets.js",
    ] {
        assert!(lines.contains(name), "{name} not named: {lines}");
    }
    assert!(!lines.contains("deploy.sh"), "{lines}");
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
            Some(ExclusionRule::SecretNamedFile),
            "{name}"
        );
    }
}

#[test]
fn a_dotted_part_that_may_name_a_secret_stays_out_and_says_it_is_unsure() {
    for name in [
        "prod.secret_key.exs",
        "config.secrets-v2.js",
        "aws.credentials.js",
        "prod.credentials.exs",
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
fn source_files_whose_first_part_names_a_secret_are_still_copied() {
    for name in [
        "secret.go",
        "secrets.rs",
        "secrets_manager.rs",
        "secret-store.ts",
        "credentials.rs",
        "credentials.service.ts",
        "credentials.spec.ts",
        "secrets.service.ts",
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
    write(src.path(), "aws.credentials.js", "module.exports = {}");
    let options = CopyOptions {
        opt_in: vec![
            "credentials.sh".to_string(),
            "config/prod.secret.exs".to_string(),
            "aws.credentials.js".to_string(),
        ],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.left_out().is_empty(), "{:?}", copy.left_out());
    assert_eq!(
        copy.opted_in(),
        &[
            LeftOutFile {
                path: "aws.credentials.js".to_string(),
                rule: ExclusionRule::UnsureSecretName
            },
            LeftOutFile {
                path: "config/prod.secret.exs".to_string(),
                rule: ExclusionRule::SecretNamedFile
            },
            LeftOutFile {
                path: "credentials.sh".to_string(),
                rule: ExclusionRule::CredentialsFile
            },
        ]
    );
    assert!(copy.path().join("credentials.sh").is_file());
}
