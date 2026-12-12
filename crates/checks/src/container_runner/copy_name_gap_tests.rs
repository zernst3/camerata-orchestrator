//! #1026, the secret-shaped names the PR 1015 review found still copied: six more key or token
//! qualifiers (the product owner's ruling on #1026), a dotted `env` part followed only by
//! environment or copy-marker words, and a digit joined to a secret word. Each case has a copied
//! twin. The names below are made up.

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

// ---- Item 1: `secret`, `ssh`, `jwt`, `client`, `session` and `oauth` are qualifiers ----

#[test]
fn the_six_qualifiers_before_key_or_token_leave_a_source_file_out() {
    assert_rule(
        &[
            "secret_key.py",
            "secretKey.js",
            "secret_token.rb",
            "api_secret_key.py",
            "ssh_key.py",
            "jwt_key.ts",
            "client_token.js",
            "session_token.py",
            "oauth_token.py",
            // Already out before #1026, because camelCase splits it to `o-auth-token`.
            "OAuthToken.ts",
            // The plural word and the joined form, as for the first eleven qualifiers.
            "client_keys.py",
            "session-tokens.ts",
            "jwtkey.ts",
            "sessiontoken.js",
        ],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
}

#[test]
fn a_new_qualifier_joined_to_the_word_on_a_file_with_no_source_extension_names_a_key_word() {
    assert_rule(
        &["sshkey.txt", "jwtkey.json", "clienttoken"],
        ExclusionRule::KeyOrTokenNamedFile,
    );
}

#[test]
fn the_six_qualifier_words_without_key_or_token_after_them_are_still_copied() {
    assert_copied(&[
        "secret_store.py",
        "ssh_config_parser.py",
        "jwt.ts",
        "jwt_decoder.ts",
        "client.js",
        "api_client.ts",
        "session.py",
        "session_store.py",
        "oauth_client.ts",
        // The qualifier after the word is not one (`token_auth.py` is pinned copied).
        "token_client.js",
        "key_session.py",
    ]);
}

#[test]
fn a_session_token_module_is_left_out_of_a_real_copy_and_named_with_a_true_reason() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "app/session_token.py",
        "def issue(): return 'made-up'",
    );
    write(src.path(), "app/session.py", "class Session: pass");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "app/session_token.py".to_string(),
            ExclusionRule::QualifiedKeyOrTokenName
        )]
    );
    assert!(copy.path().join("app/session.py").is_file());
    assert!(!copy.path().join("app/session_token.py").exists());
}

// ---- Item 2: a dotted `env` part followed only by environment or copy-marker words ----

#[test]
fn a_dotted_env_part_followed_only_by_environment_or_copy_marker_words_is_an_env_file() {
    assert_rule(
        &[
            "prod.env.bak",
            "prod.env~",
            "app.env.local",
            "app.env.production",
            // Several such words, a copy marker with a space, a number and a separator.
            "app.env.prod.bak",
            "prod.env copy",
            "prod.env (1)",
            "app.env-staging",
            "config.prod.env.local",
            "APP.ENV.LOCAL",
        ],
        ExclusionRule::EnvFile,
    );
}

#[test]
fn a_dotted_env_part_followed_by_any_other_word_is_still_copied() {
    assert_copied(&[
        "README.env.md",
        "app.env.example",
        "app.env.sample",
        "prod.env.js",
        "config.env.ts",
        "env.d.ts",
        "prod.environment.json",
        "app.envoy.local",
    ]);
}

#[test]
fn env_copies_are_left_out_of_a_real_copy() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "deploy/prod.env.bak", "ACME_API_KEY=made-up");
    write(src.path(), "deploy/prod.env~", "ACME_API_KEY=made-up");
    write(src.path(), "app.env.local", "ACME_API_KEY=made-up");
    write(src.path(), "docs/README.env.md", "# Environment");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            ("app.env.local".to_string(), ExclusionRule::EnvFile),
            ("deploy/prod.env.bak".to_string(), ExclusionRule::EnvFile),
            ("deploy/prod.env~".to_string(), ExclusionRule::EnvFile),
        ]
    );
    assert!(copy.path().join("docs/README.env.md").is_file());
}

// ---- Item 3: a digit joined to a secret word still matches ----

#[test]
fn a_digit_joined_to_a_key_or_token_word_still_matches() {
    assert_rule(
        &["api_key2.txt", "token2.txt", "apikey2.json", "keys10"],
        ExclusionRule::KeyOrTokenNamedFile,
    );
    assert_rule(
        &["api_key2.py", "oauth2_token.py", "access_token2.js"],
        ExclusionRule::QualifiedKeyOrTokenName,
    );
    assert_rule(
        &["prod.token2.js", "prod2.key3.ts"],
        ExclusionRule::UnsureKeyOrTokenName,
    );
}

#[test]
fn a_digit_joined_to_a_secret_word_still_matches() {
    assert_rule(&["prod-secrets2.js"], ExclusionRule::SeparatedSecretName);
    assert_rule(&["secrets2.prod.js"], ExclusionRule::UnsureSecretName);
}

#[test]
fn a_digit_joined_to_another_word_is_still_copied() {
    assert_copied(&[
        "token2.rs",
        "cache_key2.rs",
        "md5.txt",
        "sha256.txt",
        "key2value.txt",
        "monkey2.txt",
        "keyboard2.txt",
        ".envoy2.yml",
        // The exact-name rules read a joined digit as part of the name, as pinned on PR 949
        // (`id_rsa2.md` and `.envrc2.md` are copied); #1026 widens the word rules only.
        "id_rsa2.md",
        ".envrc2.md",
        "prod.env2",
    ]);
}

#[test]
fn a_folder_named_for_a_secret_or_key_word_with_a_digit_keeps_its_rule() {
    assert_eq!(folder_rule("secrets2"), Some(ExclusionRule::SecretFolder));
    assert_eq!(folder_rule(".keys2"), Some(ExclusionRule::SecretFolder));
    assert_eq!(folder_rule("keys2"), Some(ExclusionRule::FileInKeysFolder));
    assert_eq!(folder_rule("tokens2"), None);
}

#[test]
fn digit_joined_names_are_left_out_of_a_real_copy() {
    let src = tempfile::tempdir().unwrap();
    write(src.path(), "config/api_key2.txt", "made-up");
    write(src.path(), "token2.txt", "made-up");
    write(src.path(), "src/token2.rs", "pub struct Token2;");
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![
            (
                "config/api_key2.txt".to_string(),
                ExclusionRule::KeyOrTokenNamedFile
            ),
            ("token2.txt".to_string(), ExclusionRule::KeyOrTokenNamedFile),
        ]
    );
    assert!(copy.path().join("src/token2.rs").is_file());
}

// ---- The opt-in lets a false refusal back in (the product owner's ruling on #1026) ----

#[test]
fn an_opted_in_session_token_module_is_copied_and_listed() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "app/session_token.py",
        "def issue(): return 'made-up'",
    );
    let options = CopyOptions {
        opt_in: vec!["app/session_token.py".to_string()],
    };
    let copy = copy_worktree_with(src.path(), options).unwrap();
    assert!(copy.left_out().is_empty(), "{:?}", copy.left_out());
    assert!(copy.path().join("app/session_token.py").is_file());
    assert_eq!(
        copy.opted_in(),
        &[LeftOutFile {
            path: "app/session_token.py".to_string(),
            rule: ExclusionRule::QualifiedKeyOrTokenName,
        }]
    );
}

#[test]
fn a_left_out_file_with_a_source_extension_is_known_as_source_code() {
    assert!(is_source_file("app/session_token.py"));
    assert!(is_source_file("src/Api.TS"));
    assert!(!is_source_file("config/api_key2.txt"));
    assert!(!is_source_file("deploy/prod.env.bak"));
}

// ---- A look-alike letter inside a qualifier or environment word (PR 1015 round 2 review,
// #1063) ----

// U+13A4 (Cherokee `Ꭴ`), U+13C1 (`Ꮑ`), U+13A2 (`Ꭲ`), U+13AC (`Ꭼ`) and U+13C2 (`Ꮒ`) are letters
// the fold cannot read; Cyrillic `д` (U+0434) is one too, and `а` (U+0430) reads `a`.

#[test]
fn an_unreadable_letter_inside_an_environment_word_leaves_the_name_out() {
    assert_rule(
        &[
            // `prod`, `staging` and `qa` beside a secret word or a key or token word.
            "secrets-pr\u{13A4}d.js",
            "token-pr\u{13A4}d.js",
            "secrets-stagi\u{13C1}g.js",
            "secrets-\u{13A2}a.js",
            // With a separator look-alike (U+2219) beside it (#1063).
            "pr\u{13A4}d\u{2219}token.js",
            "token\u{2219}pr\u{13A4}d.js",
        ],
        ExclusionRule::UnsureLookAlike,
    );
}

#[test]
fn an_unreadable_letter_inside_a_qualifier_leaves_the_name_out() {
    // Already out before the review addition (the separator reading makes `_token` a dotted
    // part); pinned so the qualifier words keep it out.
    assert_rule(
        &[
            "aut\u{13C2}_token.js",
            "a\u{13A4}th_token.js",
            "sess\u{13A5}on_token.py",
            "cli\u{13AC}nt_token.js",
            // With a separator look-alike (U+2219) beside it (#1063).
            "aut\u{13C2}\u{2219}token.js",
            "sess\u{13A5}on\u{2219}token.py",
        ],
        ExclusionRule::UnsureLookAlike,
    );
}

#[test]
fn an_unreadable_letter_that_completes_no_rule_word_where_it_counts_is_still_copied() {
    assert_copied(&[
        // A qualifier after the word is not one, whatever its letters.
        "token_s\u{13AC}ssion.py",
        // `pr?dx` cannot be `prod`.
        "secrets-pr\u{13A4}dx.js",
        // A short Cyrillic name: `?a` could spell `qa`, but no secret word is beside it.
        "\u{0434}\u{0430}.md",
        "\u{0434}\u{0430}-\u{0434}\u{0430}.txt",
    ]);
}

#[test]
fn a_folder_whose_unreadable_letter_may_complete_an_environment_word_gets_the_strong_rule() {
    assert_eq!(
        folder_rule("secrets-pr\u{13A4}d"),
        Some(ExclusionRule::UnsureLookAlike)
    );
    // A weaker-rule folder whose letter cannot make it a secret folder keeps the weaker rule.
    assert_eq!(
        folder_rule("secret-st\u{13A4}re"),
        Some(ExclusionRule::FileInSecretNamedFolder)
    );
}

#[test]
fn source_files_below_such_a_folder_are_left_out_of_a_real_copy() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "secrets-pr\u{13A4}d/config.rs",
        "pub const K: &str = \"made-up\";",
    );
    write(
        src.path(),
        "secret-st\u{13A4}re/lib.rs",
        "pub fn rotate() {}",
    );
    let copy = copy_worktree(src.path()).unwrap();
    assert_eq!(
        left_out(&copy),
        vec![(
            "secrets-pr\u{13A4}d/config.rs".to_string(),
            ExclusionRule::UnsureLookAlike
        )]
    );
    assert!(copy.path().join("secret-st\u{13A4}re/lib.rs").is_file());
}
