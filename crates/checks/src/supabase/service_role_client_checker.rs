//! `SupabaseServiceRoleClientChecker`: `SUPABASE-KEY-SERVICE-ROLE-CLIENT-1`, the deterministic
//! floor port of the rule's environment-variable prong.
//!
//! Frameworks inline every variable carrying a client prefix (`NEXT_PUBLIC_`, `VITE_`,
//! `REACT_APP_`, `EXPO_PUBLIC_` and similar) into the shipped JavaScript at build time. A
//! service-role or secret Supabase key behind such a variable therefore reaches every visitor's
//! browser, however safely the value itself is loaded. This checker reads `.env*` files and the
//! common build configuration files and flags a line that puts a client prefix on:
//!
//! - a variable whose NAME marks the key: it contains `SERVICE_ROLE` or `SB_SECRET`, or it holds
//!   `SUPABASE` together with `SECRET_KEY` or with `SECRET` as its last word, the names that go
//!   with the key Supabase now calls the secret key (the name alone ships the key, so the value is
//!   not consulted and an empty value still fires), or
//! - a value with the Supabase service-role or secret key shape that `camerata-secrets`
//!   recognises (a service-role JWT or an `sb_secret_` string), under any client-prefixed name.
//!
//! The anon / publishable key is designed to ship in the browser and is never flagged. The secret
//! of another service that Supabase only passes on (an OAuth provider, a webhook) is not this
//! key, so its name does not fire here ([`OTHER_SECRET_WORDS`]). A
//! server-only variable (no client prefix) is the correct place for the service-role key and
//! does not fire either.
//!
//! The rule's second prong, a service-role-shaped value referenced from frontend source, is
//! not ported: whether a source file reaches the bundle is a judgement. The checker therefore
//! reports itself as [`ArchChecker::advisory_coexisting`], which keeps the rule in the model's
//! prompt for that prong, while its own findings stay deterministic facts
//! ([`ArchChecker::defects_need_review`] is `false`).
//!
//! A name that only server files read is reported with less weight ([`super::key_readers`]). The demo
//! key of the local stack in a test file and the role of another service are held for a reviewer.
//!
//! A finding never carries the key. Its `object` (the finding's snippet) is the variable name,
//! and the message names the file, line and variable, never the value.

use camerata_secrets::{detect_shapes, SecretShape};

use super::caller_check::held;
use super::key_readers::only_on_the_server;
use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_CRITICAL, SEVERITY_HIGH,
};
use crate::extract::paths::is_test_path;

pub const RULE_SERVICE_ROLE_CLIENT: &str = "SUPABASE-KEY-SERVICE-ROLE-CLIENT-1";

const RULE_IDS: &[&str] = &[RULE_SERVICE_ROLE_CLIENT];

/// `.env*` files and the build configuration files that name client-bundled variables.
const INTEREST_GLOBS: &[&str] = &[
    "**/.env*",
    "**/next.config.*",
    "**/vite.config.*",
    "**/nuxt.config.*",
    "**/app.config.*",
    "**/app.json",
    "**/eas.json",
    "**/vercel.json",
    "**/netlify.toml",
];

/// Variable-name prefixes a framework inlines into the browser bundle.
const CLIENT_PREFIXES: &[&str] = &[
    "NEXT_PUBLIC_",
    "VITE_",
    "REACT_APP_",
    "EXPO_PUBLIC_",
    "GATSBY_",
    "NUXT_PUBLIC_",
    "VUE_APP_",
    "PLASMO_PUBLIC_",
    "NG_APP_",
    "PUBLIC_",
];

/// Name fragments that mark a service-role or secret Supabase key.
const SECRET_NAME_FRAGMENTS: &[&str] = &["SERVICE_ROLE", "SB_SECRET"];

/// Words that say the name holds a public key.
const PUBLIC_KEY_WORDS: &[&str] = &["PUBLISHABLE", "ANON"];

/// Words that say a `SUPABASE` ... `SECRET` name holds the secret of something other than the
/// project's own key: an OAuth provider or another service configured through Supabase, or the
/// signing secret of a webhook. Other rules cover those, and this rule's text (the key bypasses
/// Row Level Security, replace it under API Keys) would be false for them.
const OTHER_SECRET_WORDS: &[&str] = &[
    "ANTHROPIC",
    "APPLE",
    "AWS",
    "AZURE",
    "BITBUCKET",
    "CAPTCHA",
    "CLERK",
    "CRON",
    "DISCORD",
    "FACEBOOK",
    "FIGMA",
    "GITHUB",
    "GITLAB",
    "GOOGLE",
    "HCAPTCHA",
    "HOOK",
    "HOOKS",
    "KAKAO",
    "KEYCLOAK",
    "LINKEDIN",
    "NOTION",
    "OAUTH",
    "OPENAI",
    "RESEND",
    "SENDGRID",
    "SLACK",
    "SPOTIFY",
    "STRIPE",
    "TURNSTILE",
    "TWILIO",
    "TWITCH",
    "TWITTER",
    "WEBHOOK",
    "WORKOS",
    "ZOOM",
];

/// Words that say `SERVICE_ROLE` is the role of a cloud service and no key of Supabase.
const CLOUD_ROLE_WORDS: &[&str] = &["ARN", "AWS", "ECS", "EKS", "GCP", "IAM", "K8S"];

/// Parts of the keys that every local Supabase stack uses and its documentation prints: claims and
/// signature of the legacy `service_role` key, and the start of the new secret key.
const DEMO_KEYS: &[&str] = &[
    "eyJpc3MiOiJzdXBhYmFzZS1kZW1vIiwicm9sZSI6InNlcnZpY2Vfcm9sZSIsImV4cCI6MTk4MzgxMjk5Nn0.\
     EGIM96RAZx35lJzdJsyH-qQwv8Hdp7fsn3W0YpN81IU",
    "sb_secret_N7UND0UgjKTVK-",
];

/// The shapes `camerata-secrets` knows for the service-role / secret Supabase key.
const SECRET_SHAPES: &[SecretShape] = &[
    SecretShape::SupabaseSecretKey,
    SecretShape::SupabaseServiceRoleJwt,
];

pub struct SupabaseServiceRoleClientChecker;

impl ArchChecker for SupabaseServiceRoleClientChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn advisory_coexisting(&self) -> bool {
        true
    }

    fn defects_need_review(&self) -> bool {
        false
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let mut out = Vec::new();
        for (path, content) in repo.files {
            if path.split('/').any(|s| s == "node_modules")
                || !crate::arch_checker::matches_any_glob(INTEREST_GLOBS, path)
            {
                continue;
            }
            let is_env = path
                .rsplit('/')
                .next()
                .is_some_and(|f| f.starts_with(".env"));
            for (index, line) in content.lines().enumerate() {
                let hit = if is_env {
                    check_env_line(line)
                } else {
                    check_config_line(code_of(path, line))
                };
                if let Some(hit) = hit {
                    let correct = hit.correct_because(path, line, is_env);
                    let server = only_on_the_server(repo.files, &hit.name);
                    out.push(violation(path, index + 1, &hit, correct, server));
                }
            }
        }
        out.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        out
    }
}

/// What a line was flagged for.
struct Hit {
    /// What the variable ships, for the advice.
    key: Key,
    /// The client-prefixed variable name (a name is not a secret).
    name: String,
    /// What in the NAME marks the key, or `None` when only the VALUE has the key shape.
    marker: Option<&'static str>,
}

impl Hit {
    /// Why the rule's text calls the line correct, `None` when it does not.
    fn correct_because(&self, path: &str, line: &str, is_env: bool) -> Option<&'static str> {
        let file = path.rsplit('/').next().unwrap_or(path);
        let in_tests = is_env && (file.starts_with(".env.test") || is_test_path(path));
        let value = line.split_once('=').map_or("", |(_, value)| value);
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        let demo = |part: &&str| {
            value.starts_with(*part) || (value.starts_with("eyJ") && value.ends_with(*part))
        };
        if in_tests && DEMO_KEYS.iter().any(|part| demo(&part)) {
            return Some(
                "this is the well-known demo key of the local Supabase stack in a test file",
            );
        }
        let name = self.name.to_ascii_uppercase();
        let cloud = name.split('_').any(|word| CLOUD_ROLE_WORDS.contains(&word));
        (cloud && !name.contains("SUPABASE") && !value_has_secret_shape(line))
            .then_some("the name stands for the role of another service")
    }
}

/// What the variable ships. Each is closed in another way, so each has its own advice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// `sb_secret_...`: replaced on its own, the other keys keep working.
    Secret,
    /// The legacy `service_role` key: a JWT signed by the legacy JWT secret and switched off
    /// together with the legacy `anon` key.
    LegacyServiceRole,
    /// The secret that signs the project's tokens. No API key replaces it.
    LegacyJwtSecret,
}

impl Key {
    /// `text` is the value, or the line that holds it.
    fn of(name: &str, text: &str) -> Self {
        let name = name.to_ascii_uppercase();
        if name.contains("JWT_SECRET") {
            Self::LegacyJwtSecret
        } else if detect_shapes(text, &[SecretShape::SupabaseServiceRoleJwt])
            .iter()
            .any(camerata_secrets::SecretMatch::is_secret)
            || (name.contains("SERVICE_ROLE") && !text.contains("sb_secret_"))
        {
            Self::LegacyServiceRole
        } else {
            Self::Secret
        }
    }

    /// What it is, as the object of "puts".
    fn name(self) -> &'static str {
        match self {
            Self::Secret | Self::LegacyServiceRole => "a Supabase service-role / secret key",
            Self::LegacyJwtSecret => "the project's legacy JWT secret",
        }
    }

    /// What a visitor who copies it can do.
    fn effect(self) -> &'static str {
        match self {
            Self::Secret | Self::LegacyServiceRole => {
                "That key bypasses every Row Level Security policy, so every visitor to the site can read and write the project's data."
            }
            Self::LegacyJwtSecret => {
                "That secret signs the project's access tokens, so every visitor to the site can sign a token as any user or as the `service_role` role and read and write the project's data with it."
            }
        }
    }

    /// How the leak is closed in Supabase.
    fn fix(self) -> &'static str {
        match self {
            Self::Secret => {
                "Replace the key now in the Supabase dashboard under Settings > API Keys (treat it as already exposed) and delete the exposed one there."
            }
            Self::LegacyServiceRole => {
                "Replace the key now with a new secret key in the Supabase dashboard under Settings > API Keys (treat it as already exposed) and move the browser and mobile clients from the anon key to a publishable key. Then disable the legacy keys there, which stops the service_role key and the anon key together, and revoke the legacy JWT secret on the JWT signing keys page, because it signed the exposed key."
            }
            Self::LegacyJwtSecret => {
                "Treat it as already exposed. A new API key does not change it: move the project to JWT signing keys in the Supabase dashboard, move every client from the legacy anon and service_role keys to a publishable or secret key, disable the legacy keys and revoke the legacy JWT secret."
            }
        }
    }
}

/// `correct`: why the text calls it correct. `server`: only server files read the variable.
fn violation(
    path: &str,
    line: usize,
    hit: &Hit,
    correct: Option<&str>,
    server: bool,
) -> ArchViolation {
    let why = match hit.marker {
        Some(marker) => format!("its name carries a client-bundle prefix together with {marker}, so a build inlines the value into the JavaScript of every browser file that reads it"),
        None => "its value has the shape of a Supabase service-role or secret key, and the client-bundle prefix on its name makes a build inline it into the JavaScript of every browser file that reads it".to_string(),
    };
    let mut message = format!(
        "`{}` ({path}:{line}) puts {} behind a client-bundled variable: {why}.",
        hit.name,
        hit.key.name(),
    );
    if let Some(why) = correct {
        message = format!("{} {message}", held(why));
    }
    if server {
        message.push_str(
            " In this repository only server files read it, so nothing has leaked yet as far as the \
             code shows. The first browser file that reads it ships the key to every visitor. Give \
             it a name without the client prefix now, and replace the key if a browser file read \
             it before.",
        );
    } else {
        message.push_str(&format!(
            " {} {} Remove the client prefix and keep the value in a server-only variable used from \
             a server route or Edge Function.",
            hit.key.effect(),
            hit.key.fix()
        ));
    }
    message.push_str(" The anon / publishable key is the one designed to ship in the browser.");
    ArchViolation {
        grade: if correct.is_some() {
            ViolationGrade::Review
        } else {
            ViolationGrade::Defect
        },
        rule_id: RULE_SERVICE_ROLE_CLIENT.to_string(),
        file: path.to_string(),
        line,
        object: Some(hit.name.clone()),
        severity: if server {
            SEVERITY_HIGH
        } else {
            SEVERITY_CRITICAL
        },
        message,
    }
}

/// `line` without a comment at its end, in a file that can hold one. `//` counts only outside quotes
/// and after white space or the end of a value, so a URL or a pattern is none.
fn code_of<'a>(path: &str, line: &'a str) -> &'a str {
    if path.ends_with(".json") || path.ends_with(".toml") {
        return line;
    }
    let mut quote = None;
    let mut previous = ' ';
    for (i, c) in line.char_indices() {
        match quote {
            Some(open) if c == open && previous != '\\' => quote = None,
            Some(_) => {}
            None if matches!(c, '\'' | '"' | '`') => quote = Some(c),
            None if line[i..].starts_with("//")
                && (previous.is_whitespace() || matches!(previous, ',' | ';')) =>
            {
                return &line[..i];
            }
            None => {}
        }
        previous = c;
    }
    line
}

/// `NAME=value` (optionally `export NAME=value`), comments and blank lines skipped.
fn check_env_line(line: &str) -> Option<Hit> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let trimmed = trimmed
        .strip_prefix("export ")
        .map_or(trimmed, str::trim_start);
    let (name, value) = trimmed.split_once('=')?;
    let name = name.trim();
    if !is_identifier(name) || !has_client_prefix(name) {
        return None;
    }
    if let Some(marker) = secret_marker(name) {
        return Some(Hit {
            name: name.to_string(),
            key: Key::of(name, value),
            marker: Some(marker),
        });
    }
    let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
    value_has_secret_shape(value).then(|| Hit {
        name: name.to_string(),
        key: Key::of(name, value),
        marker: None,
    })
}

/// A configuration line (`process.env.NEXT_PUBLIC_X`, a JSON key, a TOML key): any identifier
/// token with a client prefix, flagged by name, or by a key-shaped value on the same line.
fn check_config_line(line: &str) -> Option<Hit> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
        return None;
    }
    if trimmed.starts_with('#') {
        return None;
    }
    let prefixed: Vec<&str> = line
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|t| !t.is_empty() && has_client_prefix(t))
        .collect();
    if let Some((name, marker)) = prefixed
        .iter()
        .find_map(|t| secret_marker(t).map(|marker| (*t, marker)))
    {
        return Some(Hit {
            name: name.to_string(),
            key: Key::of(name, line),
            marker: Some(marker),
        });
    }
    let first = prefixed.first()?;
    value_has_secret_shape(line).then(|| Hit {
        name: (*first).to_string(),
        key: Key::of(first, line),
        marker: None,
    })
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn has_client_prefix(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    CLIENT_PREFIXES.iter().any(|p| upper.starts_with(p))
}

/// What in `name` marks the service-role or secret Supabase key, in the words the message uses.
fn secret_marker(name: &str) -> Option<&'static str> {
    let upper = name.to_ascii_uppercase();
    if let Some(fragment) = SECRET_NAME_FRAGMENTS.iter().find(|f| upper.contains(**f)) {
        return Some(fragment);
    }
    let words: Vec<&str> = upper.split('_').filter(|w| !w.is_empty()).collect();
    if !upper.contains("SUPABASE")
        || words.ends_with(&["CLIENT", "SECRET"])
        || words
            .iter()
            .any(|w| PUBLIC_KEY_WORDS.contains(w) || OTHER_SECRET_WORDS.contains(w))
    {
        return None;
    }
    if upper.contains("SECRET_KEY") {
        Some("SUPABASE and SECRET_KEY")
    } else if words.last() == Some(&"SECRET") {
        Some("SUPABASE and SECRET")
    } else {
        None
    }
}

fn value_has_secret_shape(text: &str) -> bool {
    detect_shapes(text, SECRET_SHAPES)
        .iter()
        .any(camerata_secrets::SecretMatch::is_secret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_secrets::fixtures::{jwt, planted};

    fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
            .collect()
    }

    fn run(f: &[(String, String)]) -> Vec<ArchViolation> {
        SupabaseServiceRoleClientChecker.check(&RepoView {
            spec: "test/repo",
            files: f,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        })
    }

    #[test]
    fn the_fixture_shape_env_production_with_a_client_prefixed_service_role_key_fires_once() {
        let secret = planted(SecretShape::SupabaseServiceRoleJwt).value;
        let env = format!(
            "# Production environment configuration\n\nNEXT_PUBLIC_SUPABASE_URL=https://abcdefghij.supabase.co\nNEXT_PUBLIC_SUPABASE_ANON_KEY=anon\n\nNEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY={secret}\n"
        );
        let f = files(&[(".env.production", &env)]);
        let vs = run(&f);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        let v = &vs[0];
        assert_eq!(v.rule_id, RULE_SERVICE_ROLE_CLIENT);
        assert_eq!(v.file, ".env.production");
        assert_eq!(v.line, 6);
        assert_eq!(v.severity, SEVERITY_CRITICAL);
        assert_eq!(v.grade, ViolationGrade::Defect);
        assert_eq!(
            v.object.as_deref(),
            Some("NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY")
        );
        assert!(
            !v.message.contains(&secret) && !v.object.as_deref().unwrap().contains(&secret),
            "the finding never carries the key"
        );
    }

    #[test]
    fn a_server_only_service_role_variable_does_not_fire() {
        let secret = planted(SecretShape::SupabaseServiceRoleJwt).value;
        let env = format!(
            "NEXT_PUBLIC_SUPABASE_URL=https://abcdefghij.supabase.co\nSUPABASE_SERVICE_ROLE_KEY={secret}\nSB_SECRET_KEY={}\n",
            planted(SecretShape::SupabaseSecretKey).value
        );
        let f = files(&[
            (".env.production", &env),
            (".env.example", "SUPABASE_SERVICE_ROLE_KEY=\n"),
        ]);
        assert!(run(&f).is_empty());
    }

    #[test]
    fn the_name_alone_fires_even_with_an_empty_or_placeholder_value() {
        let f = files(&[(
            ".env.example",
            "VITE_SUPABASE_SERVICE_ROLE_KEY=\nEXPO_PUBLIC_SB_SECRET=\"your-key-here\"\n",
        )]);
        let vs = run(&f);
        assert_eq!(vs.len(), 2, "{vs:#?}");
        assert_eq!(vs[0].line, 1);
        assert_eq!(vs[1].line, 2);
    }

    #[test]
    fn a_key_shaped_value_under_a_client_prefixed_name_fires_whatever_the_name() {
        let by_jwt = format!("NEXT_PUBLIC_SUPABASE_KEY={}\n", jwt(Some("service_role")));
        let by_sb = format!(
            "export VITE_ADMIN_TOKEN='{}'\n",
            planted(SecretShape::SupabaseSecretKey).value
        );
        let f = files(&[(".env.local", &by_jwt), (".env.staging", &by_sb)]);
        let vs = run(&f);
        assert_eq!(vs.len(), 2, "{vs:#?}");
        assert!(vs.iter().all(|v| !v.message.contains("eyJ")));
    }

    #[test]
    fn the_anon_key_under_a_client_prefix_is_never_flagged() {
        let env = format!(
            "NEXT_PUBLIC_SUPABASE_ANON_KEY={}\nNEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY=sb_publishable_abcdefghijklmnop\n",
            jwt(Some("anon"))
        );
        let f = files(&[(".env.production", &env)]);
        assert!(run(&f).is_empty());
    }

    #[test]
    fn a_commented_line_does_not_fire() {
        let f = files(&[(".env", "# NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=x\n")]);
        assert!(run(&f).is_empty());
    }

    #[test]
    fn a_config_file_naming_a_client_prefixed_service_role_variable_fires() {
        let f = files(&[
            (
                "next.config.mjs",
                "export default {\n  env: {\n    NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY: process.env.SUPABASE_SERVICE_ROLE_KEY,\n  },\n};\n",
            ),
            (
                "vite.config.ts",
                "// VITE_SUPABASE_SERVICE_ROLE_KEY is read on the server\nexport default {};\n",
            ),
            (
                "server/next.config.js",
                "module.exports = { serverKey: process.env.SUPABASE_SERVICE_ROLE_KEY };\n",
            ),
        ]);
        let vs = run(&f);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert_eq!(vs[0].file, "next.config.mjs");
        assert_eq!(vs[0].line, 3);
    }

    /// Every file kind the checker reads beside `.env*`, one path per interest glob.
    const BUILD_SETTINGS_FILES: &[&str] = &[
        "next.config.mjs",
        "vite.config.ts",
        "nuxt.config.ts",
        "app.config.ts",
        "app.json",
        "eas.json",
        "vercel.json",
        "netlify.toml",
    ];

    #[test]
    fn the_new_secret_key_name_fires_in_an_env_file_even_with_no_value() {
        let f = files(&[(
            ".env",
            "NEXT_PUBLIC_SUPABASE_URL=https://abcdefghij.supabase.co\nNEXT_PUBLIC_SUPABASE_SECRET_KEY=\n",
        )]);
        let vs = run(&f);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        let v = &vs[0];
        assert_eq!(v.rule_id, RULE_SERVICE_ROLE_CLIENT);
        assert_eq!((v.file.as_str(), v.line), (".env", 2));
        assert_eq!(v.severity, SEVERITY_CRITICAL);
        assert_eq!(v.grade, ViolationGrade::Defect);
        assert_eq!(v.object.as_deref(), Some("NEXT_PUBLIC_SUPABASE_SECRET_KEY"));
        assert!(v.message.contains("`NEXT_PUBLIC_SUPABASE_SECRET_KEY`"));
    }

    #[test]
    fn the_new_secret_key_name_fires_in_every_build_settings_file() {
        for path in BUILD_SETTINGS_FILES {
            let f = files(&[(path, "\"NEXT_PUBLIC_SUPABASE_SECRET_KEY\": \"\"\n")]);
            let vs = run(&f);
            assert_eq!(vs.len(), 1, "{path}: {vs:#?}");
            assert_eq!(
                vs[0].object.as_deref(),
                Some("NEXT_PUBLIC_SUPABASE_SECRET_KEY"),
                "{path}"
            );
        }
    }

    #[test]
    fn the_new_secret_key_names_fire_behind_every_client_prefix() {
        for prefix in CLIENT_PREFIXES {
            for name in [
                "SUPABASE_SECRET_KEY",
                "SUPABASE_SECRET_KEYS",
                "SUPABASE_SECRET",
                "MY_SUPABASE_PROD_SECRET_KEY",
            ] {
                let f = files(&[(".env.example", &format!("{prefix}{name}=\n"))]);
                let vs = run(&f);
                assert_eq!(vs.len(), 1, "{prefix}{name}: {vs:#?}");
            }
        }
    }

    #[test]
    fn the_secret_key_name_without_a_client_prefix_does_not_fire() {
        let value = planted(SecretShape::SupabaseSecretKey).value;
        let mut f = files(&[(
            ".env",
            &format!("SUPABASE_SECRET_KEY={value}\nSUPABASE_SECRET_KEYS=\nSUPABASE_SECRET=\n"),
        )]);
        for path in BUILD_SETTINGS_FILES {
            f.push((
                (*path).to_string(),
                "\"SUPABASE_SECRET_KEY\": \"\"\n".to_string(),
            ));
        }
        assert!(run(&f).is_empty(), "{:#?}", run(&f));
    }

    #[test]
    fn a_public_key_name_or_another_services_secret_stays_silent() {
        for name in [
            "SUPABASE_KEY",
            "SUPABASE_ANON_KEY",
            "SUPABASE_PUBLISHABLE_KEY",
            "SUPABASE_PUBLISHABLE_DEFAULT_KEY",
            // A public key whose name also says "not the secret one".
            "SUPABASE_PUBLISHABLE_NOT_SECRET_KEY",
            "SUPABASE_ANON_NOT_SECRET",
            // "SECRET" is neither followed by KEY nor the last word.
            "SUPABASE_SECRET_SANTA_TABLE",
            // The secret of another service, beside Supabase or on its own.
            "STRIPE_SECRET_KEY",
            "CLERK_SECRET_KEY",
            "SUPABASE_STRIPE_SECRET_KEY",
            "SUPABASE_AUTH_GOOGLE_SECRET",
            "SUPABASE_AUTH_KEYCLOAK_CLIENT_SECRET",
            "SUPABASE_WEBHOOK_SECRET",
        ] {
            for prefix in CLIENT_PREFIXES {
                let f = files(&[
                    (".env", &format!("{prefix}{name}=\n")),
                    ("vercel.json", &format!("\"{prefix}{name}\": \"\"\n")),
                ]);
                assert!(run(&f).is_empty(), "{prefix}{name}: {:#?}", run(&f));
            }
        }
    }

    #[test]
    fn the_message_names_what_marked_the_variable() {
        for (name, marker) in [
            ("NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY", "SERVICE_ROLE"),
            ("NEXT_PUBLIC_SB_SECRET", "SB_SECRET"),
            ("NEXT_PUBLIC_SUPABASE_SECRET_KEY", "SUPABASE and SECRET_KEY"),
            ("NEXT_PUBLIC_SUPABASE_SECRET", "SUPABASE and SECRET"),
        ] {
            let vs = run(&files(&[(".env", &format!("{name}=\n"))]));
            assert_eq!(vs.len(), 1, "{name}: {vs:#?}");
            assert!(
                vs[0]
                    .message
                    .contains(&format!("together with {marker}, so")),
                "{name}: {}",
                vs[0].message
            );
        }
    }

    #[test]
    fn the_message_says_where_a_secret_key_is_replaced() {
        let vs = run(&files(&[(".env", "NEXT_PUBLIC_SUPABASE_SECRET_KEY=\n")]));
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert!(
            vs[0].message.contains("Settings > API Keys"),
            "{}",
            vs[0].message
        );
    }

    fn message_for(line: &str) -> String {
        let hits = run(&files(&[("apps/web/.env", line)]));
        assert_eq!(hits.len(), 1, "{line}: {hits:?}");
        hits[0].message.clone()
    }

    #[test]
    fn a_leaked_legacy_key_is_told_every_step_that_closes_it() {
        for line in [
            "NEXT_PUBLIC_SUPABASE_SERVICE_ROLE_KEY=\n".to_string(),
            format!(
                "VITE_BACKEND={}\n",
                planted(SecretShape::SupabaseServiceRoleJwt).value
            ),
        ] {
            let message = message_for(&line);
            // Disabling the legacy keys stops the anon key too, so the clients move first.
            let clients = message.find("move the browser and mobile clients from the anon key");
            let disable = message.find("disable the legacy keys");
            let revoke = message.find("revoke the legacy JWT secret");
            assert!(
                clients.is_some() && clients < disable && disable < revoke,
                "{message}"
            );
        }
    }

    #[test]
    fn a_leaked_secret_key_is_told_nothing_about_the_legacy_keys() {
        for line in [
            "NEXT_PUBLIC_SUPABASE_SECRET_KEY=\n",
            "NEXT_PUBLIC_SB_SECRET=\n",
        ] {
            let message = message_for(line);
            assert!(message.contains("Settings > API Keys"), "{message}");
            assert!(!message.contains("legacy"), "{message}");
        }
    }

    #[test]
    fn the_jwt_secret_is_named_for_what_it_is_and_gets_its_own_fix() {
        for name in [
            "NEXT_PUBLIC_SUPABASE_JWT_SECRET",
            "VITE_SUPABASE_JWT_SECRET",
        ] {
            let message = message_for(&format!("{name}=\n"));
            assert!(
                message.contains("puts the project's legacy JWT secret behind"),
                "{message}"
            );
            assert!(
                message.contains("signs the project's access tokens"),
                "{message}"
            );
            assert!(
                message.contains("A new API key does not change it"),
                "{message}"
            );
            assert!(
                message.contains("revoke the legacy JWT secret"),
                "{message}"
            );
            assert!(!message.contains("service-role / secret key"), "{message}");
        }
    }

    #[test]
    fn a_client_secret_is_another_services_and_a_client_secret_key_is_not() {
        assert!(run(&files(&[(
            ".env",
            "VITE_SUPABASE_AUTH_ACME_CLIENT_SECRET=\n"
        )]))
        .is_empty());
        assert_eq!(
            run(&files(&[(".env", "VITE_SUPABASE_CLIENT_SECRET_KEY=\n")])).len(),
            1
        );
        // The shared secret of a scheduled job or of an auth hook is not the project's key.
        for name in ["VITE_SUPABASE_CRON_SECRET", "VITE_SUPABASE_HOOKS_SECRET"] {
            assert!(
                run(&files(&[(".env", &format!("{name}=\n"))])).is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn it_is_deterministic_and_keeps_the_rule_in_the_model_prompt_for_the_source_prong() {
        let c = SupabaseServiceRoleClientChecker;
        assert!(c.advisory_coexisting());
        assert!(!c.defects_need_review());
        assert_eq!(c.rule_ids(), &[RULE_SERVICE_ROLE_CLIENT]);
    }

    #[test]
    fn it_is_registered_in_the_checker_registry() {
        assert!(crate::arch_checker::all_checkers()
            .iter()
            .any(|c| c.rule_ids().contains(&RULE_SERVICE_ROLE_CLIENT)));
    }
}
