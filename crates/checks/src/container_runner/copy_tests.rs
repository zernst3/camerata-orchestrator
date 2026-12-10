//! The worktree copy: what goes in, what stays out, and that links are never followed.

use super::*;
use std::fs;

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

#[test]
fn the_copy_holds_the_source_and_the_visibility_marker() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "package.json", "{}");
    write(src.path(), "src/a/b.ts", "export const b = 1;");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        fs::read_to_string(copy.path().join("src/a/b.ts")).unwrap(),
        "export const b = 1;"
    );
    assert!(copy.path().join("package.json").is_file());
    assert!(copy.path().join(COPY_MARKER).is_file());
    assert_ne!(copy.path(), src.path());
    assert_eq!(copy.files(), 2);
}

#[test]
fn build_output_installed_packages_and_git_stay_out() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "app.py", "print(1)");
    for skipped in SKIPPED_DIRS {
        write(src.path(), &format!("{skipped}/inner/file"), "host built");
        write(
            src.path(),
            &format!("pkg/{skipped}/inner/file"),
            "host built",
        );
    }
    let copy = copy_worktree(src.path()).unwrap();
    for skipped in SKIPPED_DIRS {
        assert!(!copy.path().join(skipped).exists(), "{skipped}");
        assert!(
            !copy.path().join("pkg").join(skipped).exists(),
            "pkg/{skipped}"
        );
    }
    assert!(copy.path().join("app.py").is_file());
}

#[test]
fn a_file_named_like_a_skipped_folder_is_copied() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "target", "a file, not the build folder");
    let copy = copy_worktree(src.path()).unwrap();
    assert!(copy.path().join("target").is_file());
}

#[cfg(unix)]
#[test]
fn a_link_is_copied_as_a_link_and_never_followed() {
    let src = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "id_ed25519", "host secret");
    std::os::unix::fs::symlink(outside.path().join("id_ed25519"), src.path().join("key")).unwrap();
    std::os::unix::fs::symlink(outside.path(), src.path().join("dir_link")).unwrap();
    let copy = copy_worktree(src.path()).unwrap();
    let key = copy.path().join("key");
    assert!(fs::symlink_metadata(&key).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(copy.path().join("dir_link"))
        .unwrap()
        .file_type()
        .is_symlink());
    // No byte of the file outside the worktree was copied in.
    for entry in walk(copy.path()) {
        if fs::symlink_metadata(&entry).unwrap().is_file() {
            assert_ne!(
                fs::read_to_string(&entry).unwrap(),
                "host secret",
                "{entry:?}"
            );
        }
    }
}

#[test]
fn the_copy_is_removed_when_dropped() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "a", "1");
    let copy = copy_worktree(src.path()).unwrap();
    let path = copy.path().to_path_buf();
    drop(copy);
    assert!(!path.exists());
}

#[test]
fn a_worktree_that_is_not_a_folder_is_refused() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "file", "1");
    assert!(copy_worktree(&src.path().join("file")).is_err());
    assert!(copy_worktree(&src.path().join("missing")).is_err());
}

#[tokio::test]
async fn the_async_copy_runs_off_the_runtime_threads() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "a", "1");
    let copy = copy_worktree_async(src.path().to_path_buf(), CopyOptions::default())
        .await
        .unwrap();
    assert!(copy.path().join("a").is_file());
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// The paths left out of `copy`, each with the rule that matched.
fn left_out(copy: &WorktreeCopy) -> Vec<(String, ExclusionRule)> {
    copy.left_out()
        .iter()
        .map(|f| (f.path.clone(), f.rule))
        .collect()
}

#[test]
fn secret_files_stay_out_of_the_copy() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "app.js", "1");
    let secrets = [
        (".env", ExclusionRule::EnvFile),
        (".env.production", ExclusionRule::EnvFile),
        ("config/.ENV.local", ExclusionRule::EnvFile),
        ("certs/server.pem", ExclusionRule::KeyOrCertificate),
        ("certs/server.key", ExclusionRule::KeyOrCertificate),
        ("store.p12", ExclusionRule::KeyOrCertificate),
        ("store.pfx", ExclusionRule::KeyOrCertificate),
        ("id_rsa", ExclusionRule::SshKey),
        ("home/id_ed25519", ExclusionRule::SshKey),
        ("aws/credentials", ExclusionRule::CredentialsFile),
        (".netrc", ExclusionRule::PackageLogin),
        ("py/.pypirc", ExclusionRule::PackageLogin),
        ("config/secrets.yml", ExclusionRule::SecretNamedFile),
    ];
    for (secret, _) in secrets {
        write(src.path(), secret, "TOKEN=value");
    }
    write(src.path(), "docs/README.env.md", "kept: not a secret name");
    let copy = copy_worktree(src.path()).unwrap();
    for (secret, _) in secrets {
        assert!(!copy.path().join(secret).exists(), "{secret}");
    }
    assert!(copy.path().join("app.js").is_file());
    assert!(copy.path().join("docs/README.env.md").is_file());
    let mut named = left_out(&copy);
    named.sort();
    let mut expected: Vec<(String, ExclusionRule)> =
        secrets.iter().map(|(p, r)| (p.to_string(), *r)).collect();
    expected.sort();
    assert_eq!(named, expected);
}

#[test]
fn a_file_with_secret_in_its_name_and_no_source_extension_stays_out() {
    let src = tempfile::tempdir().unwrap();
    let config = [
        "config/secrets.yml",
        "secret.yaml",
        "k8s/app-secret.json",
        "Secrets.toml",
        "db_secret.ini",
        "secret.env",
        "notes/secret.txt",
        "tls/secret.pem",
        "tls/secret.key",
    ];
    for name in config {
        write(src.path(), name, "value");
    }
    let copy = copy_worktree(src.path()).unwrap();
    for name in config {
        assert!(!copy.path().join(name).exists(), "{name}");
    }
    let rules: Vec<ExclusionRule> = copy.left_out().iter().map(|f| f.rule).collect();
    assert_eq!(rules.len(), config.len(), "{:?}", copy.left_out());
    // `.pem` and `.key` are key files first: that is the rule named.
    let secret_config = rules
        .iter()
        .filter(|r| **r == ExclusionRule::SecretNamedFile)
        .count();
    assert_eq!(secret_config, 7, "{:?}", copy.left_out());
}

#[test]
fn a_source_or_test_file_with_secret_in_its_name_is_copied() {
    let src = tempfile::tempdir().unwrap();
    let source = [
        "src/secrets_manager.rs",
        "tests/test_secret_rotation.py",
        "lib/secret-store.ts",
        "app/SecretService.java",
        "pkg/secret.go",
    ];
    for name in source {
        write(src.path(), name, "code");
    }
    let copy = copy_worktree(src.path()).unwrap();
    for name in source {
        assert!(copy.path().join(name).is_file(), "{name} must be copied");
    }
    assert_eq!(copy.left_out(), &[] as &[LeftOutFile]);
    assert_eq!(copy.files(), source.len());
}

#[test]
fn npmrc_stays_out_by_default_and_is_named() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), ".npmrc", "//registry.example.com/:_authToken=x");
    write(
        src.path(),
        "web/.npmrc",
        "//registry.example.com/:_authToken=x",
    );
    let copy = copy_worktree(src.path()).unwrap();
    assert!(!copy.path().join(".npmrc").exists());
    assert!(!copy.path().join("web/.npmrc").exists());
    let mut named = left_out(&copy);
    named.sort();
    assert_eq!(
        named,
        vec![
            (".npmrc".to_string(), ExclusionRule::RegistryConfig),
            ("web/.npmrc".to_string(), ExclusionRule::RegistryConfig),
        ]
    );
    assert!(copy.opted_in().is_empty());
}

#[test]
fn a_job_that_opts_npmrc_in_gets_it_and_the_copy_says_so() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        ".npmrc",
        "registry=https://registry.example.com/",
    );
    write(src.path(), ".env", "TOKEN=value");
    let options = CopyOptions {
        opt_in: vec![".npmrc".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.path().join(".npmrc").is_file());
    assert_eq!(
        copy.opted_in(),
        &[LeftOutFile {
            path: ".npmrc".to_string(),
            rule: ExclusionRule::RegistryConfig
        }]
    );
    // The opt-in is for `.npmrc` only.
    assert_eq!(
        left_out(&copy),
        vec![(".env".to_string(), ExclusionRule::EnvFile)]
    );
}

#[test]
fn every_rule_has_a_plain_description() {
    for rule in [
        ExclusionRule::EnvFile,
        ExclusionRule::KeyOrCertificate,
        ExclusionRule::SshKey,
        ExclusionRule::CredentialsFile,
        ExclusionRule::PackageLogin,
        ExclusionRule::SecretNamedFile,
        ExclusionRule::RegistryConfig,
        ExclusionRule::NameNotText,
        ExclusionRule::DottedSecretPart,
        ExclusionRule::UnsureSecretName,
    ] {
        let text = rule.describe();
        assert!(!text.is_empty(), "{rule:?}");
        assert!(!text.contains('\u{2014}'), "{rule:?}");
    }
    assert!(ExclusionRule::SecretNamedFile.describe().contains("secret"));
    assert!(ExclusionRule::RegistryConfig
        .describe()
        .contains("registry"));
}

#[test]
fn the_size_counts_every_file_and_never_follows_a_link() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "a", &"x".repeat(1000));
    write(src.path(), "deep/b/c", &"y".repeat(24));
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "big", &"z".repeat(5000));
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), src.path().join("link")).unwrap();
    assert_eq!(dir_size(src.path()).unwrap(), 1024);
}

#[test]
fn the_size_of_a_folder_that_is_gone_is_an_error() {
    let gone = tempfile::tempdir().unwrap().path().to_path_buf();
    assert!(dir_size(&gone).is_err());
}

#[test]
fn a_git_file_of_a_linked_worktree_stays_out() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        ".git",
        "gitdir: /somewhere/main/.git/worktrees/x",
    );
    write(src.path(), "a", "1");
    let copy = copy_worktree(src.path()).unwrap();
    assert!(!copy.path().join(".git").exists());
}

#[tokio::test]
async fn closing_the_copy_removes_it_and_reports_success() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "deep/a/b/c", "1");
    let copy = copy_worktree(src.path()).unwrap();
    let path = copy.path().to_path_buf();
    copy.close_async().await.unwrap();
    assert!(!path.exists());
}

// ---- round 3: the rule runs the other way round, credentials files, .yarnrc.yml, opt-in ----

#[test]
fn a_secret_named_file_with_an_extension_nobody_listed_stays_out() {
    let src = tempfile::tempdir().unwrap();
    let names = [
        "config/secrets.tfvars",
        "secrets",
        ".secrets",
        "application-secrets.properties",
        "secrets.xml",
        "conf/secrets.conf",
        "Secret",
        "deploy/secret.sops",
    ];
    for name in names {
        write(src.path(), name, "value");
    }
    write(src.path(), "app.js", "1");
    let copy = copy_worktree(src.path()).unwrap();
    for name in names {
        assert!(!copy.path().join(name).exists(), "{name} must stay out");
    }
    let named: Vec<(String, ExclusionRule)> = left_out(&copy);
    assert_eq!(named.len(), names.len(), "{named:?}");
    assert!(
        named
            .iter()
            .all(|(_, rule)| *rule == ExclusionRule::SecretNamedFile),
        "{named:?}"
    );
    assert!(copy.path().join("app.js").is_file());
}

#[test]
fn credentials_files_with_any_extension_and_git_credentials_stay_out() {
    let src = tempfile::tempdir().unwrap();
    let names = [
        "credentials",
        "credentials.json",
        "gcp/Credentials.TOML",
        "credentials.yaml",
        ".git-credentials",
        "home/.git-credentials",
    ];
    for name in names {
        write(src.path(), name, "value");
    }
    let copy = copy_worktree(src.path()).unwrap();
    for name in names {
        assert!(!copy.path().join(name).exists(), "{name} must stay out");
    }
    let named = left_out(&copy);
    assert_eq!(named.len(), names.len(), "{named:?}");
    assert!(
        named
            .iter()
            .all(|(_, rule)| *rule == ExclusionRule::CredentialsFile),
        "{named:?}"
    );
}

#[test]
fn yarnrc_yml_follows_the_same_opt_in_as_npmrc() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), ".yarnrc.yml", "npmAuthToken: x");
    write(src.path(), "web/.YARNRC.YML", "npmAuthToken: y");
    write(src.path(), ".yarnrc", "kept: the classic file is not ruled");
    let out = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&out),
        vec![
            (".yarnrc.yml".to_string(), ExclusionRule::RegistryConfig),
            ("web/.YARNRC.YML".to_string(), ExclusionRule::RegistryConfig),
        ]
    );
    assert!(out.path().join(".yarnrc").is_file());
    let options = CopyOptions {
        opt_in: vec![".yarnrc.yml".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.path().join(".yarnrc.yml").is_file());
    assert!(copy.path().join("web/.YARNRC.YML").is_file());
    assert_eq!(copy.opted_in().len(), 2);
    assert!(copy.left_out().is_empty());
}

#[test]
fn a_job_can_opt_any_named_left_out_file_back_in_and_only_that_file() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "fixtures/secrets.tfvars", "region = \"x\"");
    write(src.path(), "secrets", "bare");
    write(src.path(), "other/secrets.tfvars", "region = \"y\"");
    write(src.path(), ".env", "TOKEN=1");
    let options = CopyOptions {
        opt_in: vec!["fixtures/secrets.tfvars".to_string(), "secrets".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    // A path entry names that path; a bare name matches at any depth.
    assert!(copy.path().join("fixtures/secrets.tfvars").is_file());
    assert!(copy.path().join("secrets").is_file());
    assert!(!copy.path().join("other/secrets.tfvars").exists());
    assert!(!copy.path().join(".env").exists());
    assert_eq!(
        copy.opted_in(),
        &[
            LeftOutFile {
                path: "fixtures/secrets.tfvars".to_string(),
                rule: ExclusionRule::SecretNamedFile
            },
            LeftOutFile {
                path: "secrets".to_string(),
                rule: ExclusionRule::SecretNamedFile
            },
        ]
    );
    assert_eq!(
        left_out(&copy),
        vec![
            (".env".to_string(), ExclusionRule::EnvFile),
            (
                "other/secrets.tfvars".to_string(),
                ExclusionRule::SecretNamedFile
            ),
        ]
    );
}

#[test]
fn an_opt_in_for_a_file_no_rule_leaves_out_lists_nothing() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "app.js", "1");
    let options = CopyOptions {
        opt_in: vec!["app.js".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.path().join("app.js").is_file());
    assert!(copy.opted_in().is_empty());
}

#[test]
fn a_credentials_named_source_file_is_copied_like_a_secret_named_one() {
    let src = tempfile::tempdir().unwrap();
    let source = [
        "src/credentials.rs",
        "auth/credentials.service.ts",
        "auth/credentials.spec.ts",
        "pkg/Credentials.java",
        "tests/test_credentials.py",
    ];
    for name in source {
        write(src.path(), name, "code");
    }
    write(src.path(), "gcp/credentials.json", "{}");
    write(src.path(), "cargo/credentials.toml", "token");
    write(src.path(), "conf/credentials.yml", "k: v");
    write(src.path(), ".git-credentials", "https://u:p@host");
    write(src.path(), "home/.git-credentials", "https://u:p@host");
    let copy = copy_worktree(src.path()).unwrap();
    for name in source {
        assert!(copy.path().join(name).is_file(), "{name} must be copied");
    }
    let mut out: Vec<String> = left_out(&copy).into_iter().map(|(p, _)| p).collect();
    out.sort();
    assert_eq!(
        out,
        vec![
            ".git-credentials",
            "cargo/credentials.toml",
            "conf/credentials.yml",
            "gcp/credentials.json",
            "home/.git-credentials",
        ]
    );
}

#[test]
fn one_source_extension_list_serves_both_secret_and_credentials() {
    for ext in SOURCE_EXTENSIONS {
        assert!(exclusion_rule(&format!("secret.{ext}")).is_none(), "{ext}");
        assert!(
            exclusion_rule(&format!("credentials.{ext}")).is_none(),
            "{ext}"
        );
    }
    // Only the exact name is the always-out file. `.git-credentials.rs` has a dotted part that
    // holds "credentials", so since #909 it stays out as unsure, not as a credentials file.
    assert_eq!(
        exclusion_rule(".git-credentials.rs"),
        Some(ExclusionRule::UnsureSecretName),
        "only the exact name is the always-out file"
    );
    assert_eq!(
        exclusion_rule(".git-credentials"),
        Some(ExclusionRule::CredentialsFile)
    );
}

#[test]
fn an_opt_in_that_matches_no_left_out_file_is_named() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "web/.npmrc", "token");
    write(src.path(), "app.js", "1");
    let options = CopyOptions {
        opt_in: vec![
            "web/.npmrc".to_string(),
            "./web/.npmrc".to_string(),
            "app.js".to_string(),
            "nope/.env".to_string(),
        ],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert_eq!(copy.opted_in().len(), 1);
    assert_eq!(
        copy.opt_in_unmatched(),
        &[
            "./web/.npmrc".to_string(),
            "app.js".to_string(),
            "nope/.env".to_string()
        ]
    );
}
