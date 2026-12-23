//! Everything the engine asks about the NAME of a rule: whether the library has a rule of that
//! name (now, or before it was merged), whether a model made the name up, whether the engine
//! writes it itself, and which family it belongs to.
//!
//! Three rules hold here, and `tests/rule_names_guard.rs` fails when code elsewhere breaks the
//! first of them:
//!
//! - A mark or a prefix of a rule name stands in this file and in no other. Code that wants to know
//!   something about a name calls a function of this module.
//! - Which rules the library has comes from the library: [`library`] reads the ids that the build
//!   put into this crate with `CORPUS_LOCK.toml`. No list of rules is kept by hand, so a rule that
//!   is added to the library is known here once the lock is written, with no change to any code.
//! - What a rule file says about its rule is read from the file. A prefix decides only what no
//!   field of the file says.
//!
//! The library is the one this crate was built with. A corpus that is read from another folder
//! (`CAMERATA_CORPUS_PATH`) is not known here.

use crate::lock::{CorpusLock, LockError, BUNDLED_LOCK};
use crate::merged_ids::MERGED;
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// The mark the engine puts before a name that is no rule of the library. The library has rules of
/// its own that start like this (the rules on AI features), so the mark alone never says that a
/// name is made up: ask [`names_no_library_rule`].
pub const MADE_UP_MARK: &str = "AI-";

/// The mark before the name of a rule that a user wrote for their project.
pub const CUSTOM_MARK: &str = "CUSTOM-";

/// The mark of the ids that switch on the gate between the parts of a system. Its checks kept
/// their own names when the rules about the same faults were merged into others.
const INTEGRATION_GATE_MARK: &str = "INTEGRATION-";

/// The ids that the engine writes itself. They start with [`MADE_UP_MARK`], and no model made
/// them up, so they are never fitted to a rule and never listed as a rule to add.
const ENGINE_MADE_IDS: &[&str] = &["AI-OPEN-QUESTION"];

/// The rules on how a team or its agents work and not on what code looks like.
const WAY_OF_WORKING_FAMILIES: &[&str] = &["ORCH-", "SPIRIT-", "PROC-"];

/// The rules on logs. A finding of one of them is never rated above low.
const OBSERVABILITY_FAMILY: &str = "ARCH-OBSERVABILITY-";

/// The rules on Spring, which is written in Java and in Kotlin.
const SPRING_FAMILY: &str = "JAVA-SPRING-";

/// The language key of rules that apply to every language of the JVM (Java and Kotlin).
pub const JVM: &str = "jvm";

/// First words that pin a rule to one language, in upper case. Only sure ones stand here: a rule
/// whose id starts with such a word is about code in that language and no other.
const LANGUAGE_PREFIXES: &[(&str, &str)] = &[
    ("RUST", "rust"),
    ("DIOXUS", "rust"), // Dioxus is a Rust UI framework
    ("LEPTOS", "rust"),
    ("AXUM", "rust"),
    ("SEAORM", "rust"),
    ("PY", "python"),
    ("PYTHON", "python"),
    ("DJANGO", "python"),
    ("FLASK", "python"),
    ("FASTAPI", "python"),
    ("TS", "web"),
    ("TYPESCRIPT", "web"),
    ("JS", "web"),
    ("JAVASCRIPT", "web"),
    ("REACT", "web"),
    ("NEXT", "web"),
    ("NEXTJS", "web"),
    ("VUE", "web"),
    ("SVELTE", "web"),
    ("ANGULAR", "web"),
    ("NODE", "web"),
    ("GO", "go"),
    ("GOLANG", "go"),
    ("JAVA", "java"),
    // Spring runs on both JVM languages: a Spring Boot service in Kotlin is as common as one in
    // Java, and a Spring rule routed to `java` alone never saw it. `jvm` is a scope key, not an
    // `applies_to` language: it covers Java and Kotlin files (see [`language_covers`]).
    ("SPRING", JVM),
    ("KOTLIN", "kotlin"),
    ("RUBY", "ruby"),
    ("RAILS", "ruby"),
    ("PHP", "php"),
    ("LARAVEL", "php"),
    ("CSHARP", "csharp"),
    ("DOTNET", "csharp"),
    ("SWIFT", "swift"),
];

/// The rules on Firebase.
const FIREBASE_FAMILY: &str = "FIREBASE-";

/// The security rules that a check of the engine answers.
const SECURITY_FLOOR_FAMILY: &str = "SEC-";

/// The families in which every rule is about security.
const SECURITY_FAMILIES: &[&str] = &[SECURITY_FLOOR_FAMILY, "SUPABASE-"];

/// The rules of one library, by name.
#[derive(Debug, Clone, Default)]
pub struct LibraryNames {
    rules: BTreeSet<String>,
}

/// The rules of the library this crate was built with.
pub fn library() -> &'static LibraryNames {
    static NAMES: OnceLock<LibraryNames> = OnceLock::new();
    // The lock is compiled in, and a test reads it, so it parses. Were it broken, every `AI-` name
    // would count as made up, which holds a row for a person and drops none.
    NAMES.get_or_init(|| LibraryNames::from_lock(BUNDLED_LOCK).unwrap_or_default())
}

impl LibraryNames {
    /// The names in the text of a `CORPUS_LOCK.toml`.
    pub fn from_lock(text: &str) -> Result<Self, LockError> {
        Ok(LibraryNames {
            rules: CorpusLock::parse(text)?.rules.into_keys().collect(),
        })
    }

    /// Whether the library has a rule of this name.
    pub fn has_rule(&self, rule_id: &str) -> bool {
        self.rules.contains(rule_id)
    }

    /// Whether `rule_id` carries the made-up mark and names no rule of the library, now or before
    /// it was merged into another one.
    pub fn names_no_library_rule(&self, rule_id: &str) -> bool {
        carries_made_up_mark(rule_id) && !self.has_rule(rule_id) && !was_merged(rule_id)
    }

    /// Whether a model made the name up: it carries the mark and is neither a rule of the library
    /// nor one of the engine's own ids.
    pub fn is_invented_id(&self, rule_id: &str) -> bool {
        self.names_no_library_rule(rule_id) && !ENGINE_MADE_IDS.contains(&rule_id)
    }

    /// The id without the engine's made-up mark, so a stray that names an adopted rule
    /// (`AI-MULTI-RULE-1`) is compared with that rule. A library rule keeps its whole id, also when
    /// the mark stands before it (`AI-AI-APP-SEARCH-SCOPED-1` is `AI-APP-SEARCH-SCOPED-1`).
    pub fn unmarked_rule_id<'a>(&self, rule_id: &'a str) -> &'a str {
        let mut id = rule_id;
        while self.names_no_library_rule(id) {
            id = &id[MADE_UP_MARK.len()..];
        }
        id
    }
}

/// Whether an older version of the library had a rule of this name that is part of another now.
fn was_merged(rule_id: &str) -> bool {
    MERGED.iter().any(|(old, _)| *old == rule_id)
}

/// Whether `rule_id` is an `AI-` id that the library has no rule for: a name a model made up, or
/// one of the engine's own (`AI-OPEN-QUESTION`). Every place that treats a row differently because
/// no library rule stands behind it asks this and never the prefix alone, because the library has
/// rules of its own whose ids start with `AI-`.
pub fn names_no_library_rule(rule_id: &str) -> bool {
    library().names_no_library_rule(rule_id)
}

/// [`LibraryNames::is_invented_id`] for the library this crate was built with.
pub fn is_invented_id(rule_id: &str) -> bool {
    library().is_invented_id(rule_id)
}

/// [`LibraryNames::unmarked_rule_id`] for the library this crate was built with.
pub fn unmarked_rule_id(rule_id: &str) -> &str {
    library().unmarked_rule_id(rule_id)
}

/// Whether the id starts with the mark, whoever wrote it: a made-up name, one of the engine's own
/// or a library rule on AI features. It is the question of last resort for a saved row whose run
/// says nothing else about its rule.
pub fn carries_made_up_mark(rule_id: &str) -> bool {
    rule_id.starts_with(MADE_UP_MARK)
}

/// The name a user gave their own rule, or `None` when `rule_id` is no such rule.
pub fn custom_rule_name(rule_id: &str) -> Option<&str> {
    rule_id.strip_prefix(CUSTOM_MARK)
}

/// Whether `rule_id` switches on a check of the gate between the parts of a system.
pub fn is_integration_gate_id(rule_id: &str) -> bool {
    rule_id.starts_with(INTEGRATION_GATE_MARK)
}

/// Whether the rule is about how a team or its agents work, so there is no code to hold against
/// it. No field of a rule file says this, so the family decides.
pub fn is_about_way_of_working(rule_id: &str) -> bool {
    WAY_OF_WORKING_FAMILIES
        .iter()
        .any(|family| rule_id.starts_with(family))
}

/// Whether the rule is one of the rules on logs, whose findings are never rated above low.
pub fn is_observability_rule(rule_id: &str) -> bool {
    rule_id.starts_with(OBSERVABILITY_FAMILY)
}

/// The language that the first word of the id pins the rule to, in any case of its letters, or
/// `None` when the rule isn't about one language. It serves the ids of tools and models, which
/// have no rule file; the `applies_to` of a rule file goes first wherever the file is at hand.
pub fn language_of(rule_id: &str) -> Option<&'static str> {
    let id = rule_id.to_ascii_uppercase();
    // The first word of the Spring rules says Java, and Spring is as often written in Kotlin.
    if id.starts_with(SPRING_FAMILY) {
        return Some(JVM);
    }
    let first = id.split(['-', '_', ':']).next().unwrap_or("");
    LANGUAGE_PREFIXES
        .iter()
        .find(|(word, _)| *word == first)
        .map(|(_, language)| *language)
}

/// Whether the rule is about tests: `TESTING` is one of the words of its id.
pub fn is_about_tests(rule_id: &str) -> bool {
    rule_id
        .split('-')
        .any(|word| word.eq_ignore_ascii_case("TESTING"))
}

/// Whether the rule is about Firebase.
pub fn is_firebase_rule(rule_id: &str) -> bool {
    rule_id.starts_with(FIREBASE_FAMILY)
}

/// Whether the rule is one of the security rules that a check of the engine answers.
pub fn is_security_floor_rule(rule_id: &str) -> bool {
    rule_id.starts_with(SECURITY_FLOOR_FAMILY)
}

/// Rule-id tokens that mark a rule as being about security:
/// secrets/credentials, RLS/access policy, authn/authz, injection (SQL/XSS/SSRF/deserialization/
/// RCE), transport security (TLS/CORS), resource exposure, open redirect, weak crypto/
/// randomness, and CSRF concerns — exactly the families
/// the codebase-inspection hardening notes P1 names as Security. This is a
/// CONTENT scan over the rule id's hyphen-delimited WORDS ([`has_token`]), not a
/// prefix rule: `SEC-*`/`SUPABASE-*` deterministic floor rules match via their own prefix
/// shortcut below (belt-and-suspenders — every current one also matches a token), but so do
/// `ARCH-*`/`AI-*` ids that happen to encode a security concern (`ARCH-NO-SECRETS-IN-URL-1`,
/// `ARCH-FETCH-THEN-AUTHORIZE-1`, an invented `AI-CORS-...` finding) — the corpus does NOT
/// reserve security naming to one prefix family, so prefix-only matching would misclassify real
/// cases in both directions.
///
/// Word-boundary matched (not raw substring), on purpose: a naive `rule_id.contains(token)` scan
/// was cross-checked against every rule id in `crates/rules/principles/**` and produced real
/// false positives — `"RCE"` (meant for remote-code-execution) matched inside `"RESOURCE"` and
/// `"INTERCEPTORS"` (`ARCH-RESOURCE-LIFECYCLE-1`, a subprocess/temp-file cleanup rule;
/// `JAVA-RESOURCE-MANAGEMENT-1`, a try-with-resources rule; two interceptor-pattern rules), none
/// of which are security. `has_token` requires a token to match a WHOLE
/// hyphen-delimited word (or be a prefix of one, so `"DESERIAL"` still matches
/// `"DESERIALIZATION"`), which eliminates that whole class of accidental substring hits while
/// keeping every genuine match (`"RLS"` as its own word in `SUPABASE-RLS-ENABLED-1`, `"AUTH"` as
/// a prefix of `"AUTHORIZE"`/`"AUTHZ"`).
///
/// Two more corpus-verified removals from an earlier draft of this list, kept out for the same
/// reason: bare `"INJECT"` — every CURRENT corpus id containing an "inject"-rooted word
/// (`CSHARP-DEPENDENCY-INJECTION-CONSTRUCTOR-1`, `JAVA-SPRING-CONSTRUCTOR-INJECTION-1`,
/// `JAVASCRIPT-ANGULAR-DI-CONSTRUCTOR-OR-INJECT-1`) is a DEPENDENCY-injection pattern rule, not
/// an injection-VULNERABILITY rule; real SQL-injection rules are already caught via `"SQL"`.
/// Bare `"SESSION"` — the one hit (`PYTHON-FASTAPI-DI-SESSION-1`) is a DATABASE-session
/// lifecycle rule, not an authentication session; real auth-session rules are already caught via
/// `"AUTH"` (`SUPABASE-AUTH-GETSESSION-SERVER-1`). Both words are common enough in non-security
/// naming that keeping them would re-introduce the fail-safe-direction violation this whole
/// section exists to prevent: a Hygiene finding mislabeled Security can still beat a GENUINE
/// Security finding it clusters with, via the severity/confidence/specificity tiebreaks, since
/// both would tie at `class_rank` — so a wrong Security label is not harmless.
///
/// Deliberately excludes the bare word "BYPASS": the engine's own `categorize_rule_id`
/// authorization bucket treats bare "BYPASS" as an authz signal, which over-fires on a purely
/// architectural finding like "the handler bypasses the repository layer" (no auth concept at
/// all). Every genuine auth-bypass rule name already carries a more specific token this list
/// covers directly (`AUTH`, `RBAC`, `ACCESS-CONTROL`, `SERVICE-ROLE`, `PERMISSION`), so dropping
/// the bare word loses no real coverage while removing that false-positive source from the
/// rule-id scan. The engine's `finding_class` still consults `category`, so a finding whose `category` was
/// explicitly backfilled to `"authorization"` via that same bare-"BYPASS" heuristic can still be
/// classified Security through that path — a known, narrow residual imprecision inherited from
/// `categorize_rule_id`, not from this list; flagged for review rather than silently accepted.
#[rustfmt::skip]
const SECURITY_RULE_TOKENS: &[&str] = &[
    // Secrets / credentials
    "SECRET", "CREDENTIAL", "PASSWORD", "API-KEY", "APIKEY", "PRIVATE-KEY", "HARDCODED",
    // RLS / access policy
    "RLS", "ROW-LEVEL", "POLICY", "SEARCH-PATH",
    // Authn / authz
    "AUTH", "RBAC", "PERMISSION", "ACCESS-CONTROL", "SERVICE-ROLE", "LOGIN", "JWT", "CSRF",
    // Injection. Deliberately NOT bare "SQL": that matched every SQL-adjacent rule regardless
    // of topic (indexing, N+1, connection pooling, migrations-checked-in, `SQLX` itself via
    // prefix matching), none of which are injection concerns. The specific SQL-injection
    // shapes the corpus actually uses are "raw SQL" / "string SQL" / "parameterized" (its
    // ABSENCE is the vulnerability) — each is its own token below, plus explicit
    // "*-INJECTION" compounds for command/code/SQL injection so a future/invented id like
    // `AI-SQL-INJECTION` still matches without bare "INJECT" reintroducing the
    // dependency-injection false positive documented above.
    "RAW-SQL", "STRING-SQL", "PARAMETERIZED", "SQL-INJECTION", "COMMAND-INJECTION",
    "CODE-INJECTION", "XSS", "SSRF", "DESERIAL", "RCE",
    // Transport security / resource exposure
    "TLS", "SSL", "HTTPS", "CERT", "CORS", "EXPOSE", "EXPOSURE", "EXPOSED", "PUBLIC-BUCKET",
    // Redirect / crypto / tokens
    "REDIRECT", "CRYPTO", "RANDOM", "NONCE", "TOKEN",
    // Object-level access, path handling and privilege (H5): ids the model invents for these
    // classes ("AI-IDOR-INVOICES", "AI-PATH-TRAVERSAL-DOWNLOAD") carry none of the tokens above.
    "IDOR", "TRAVERSAL", "MASS-ASSIGNMENT", "UNAUTHENTICATED", "PRIVILEGE",
    // A Next.js page outside the folder whose layout asks for a sign-in.
    "ROUTE-PLACEMENT",
    // The list of addresses a sign-in service may send people back to.
    "SIGNIN",
    // A cached answer that reaches other people, an address or a file path that a request
    // chooses and a payment that is taken for another order.
    "CACHE-SCOPE", "OUTBOUND-ADDRESS", "PATH-STAYS", "PAYMENT-MATCHES",
    // Firebase access rules that let everybody read or write.
    "RULES-OPEN", "RECURSIVE-WILDCARD", "RULES-TEST-MODE",
    // Stored card numbers, a webhook that anybody can call and a check that is skipped for a
    // value made for tests.
    "PAN-STORAGE", "WEBHOOK-SIGNATURE", "TEST-BRANCH",
    // The library's rules on AI features that are about who may reach data or run an action, the
    // provider key, and text from outside that steers the model.
    "ENDPOINT-CALLER", "MODEL-OUTPUT", "BROWSER-PROVIDER", "DANGEROUS-SETTINGS", "OUTSIDE-TEXT",
    "SEARCH-SCOPED", "THREE-RISKS", "TOOLS-ACT", "TOOLS-ASK",
    // Explicit "security" naming (CI security-scan rules, security-headers/method-security
    // rules) — a rule that names itself "security" in its own id is Security almost by
    // definition, and this token catches `CICD-*-SECURITY-SCAN-1`,
    // `JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1`, `JAVA-SPRING-METHOD-SECURITY-1`, none of which
    // any other token above reaches.
    "SECURITY",
];

/// True when `token` matches one of `id`'s hyphen-delimited WORDS — either exactly, or as a
/// prefix of that word (so a fragment like `"DESERIAL"` still matches the word
/// `"DESERIALIZATION"`). A single-word token (`"AUTH"`) is checked against each word of `id`; a
/// token that is ITSELF hyphenated (`"API-KEY"`, `"PRIVATE-KEY"`) is checked against every
/// CONSECUTIVE run of `id`'s words of the same length, so `"PRIVATE-KEY"` matches
/// `SEC-NO-PRIVATE-KEY-1`'s `["PRIVATE", "KEY"]` run without matching `"PRIVATE"` or `"KEY"`
/// alone elsewhere. Deliberately NOT a raw substring scan — see `SECURITY_RULE_TOKENS`'s doc
/// comment for the false positives (`"RCE"` inside `"RESOURCE"`) that motivated this.
pub fn has_token(id_words: &[&str], token: &str) -> bool {
    let token_words: Vec<&str> = token.split('-').collect();
    if token_words.len() == 1 {
        let t = token_words[0];
        id_words.iter().any(|w| w.starts_with(t))
    } else {
        id_words
            .windows(token_words.len())
            .any(|window| window == token_words.as_slice())
    }
}

/// Whether the words of a rule's name say that it is about security: one of the two families whose
/// rules all are, or one of [`SECURITY_RULE_TOKENS`].
pub fn name_says_security(rule_id: &str) -> bool {
    let id = rule_id.to_ascii_uppercase();
    if SECURITY_FAMILIES.iter().any(|f| id.starts_with(f)) {
        return true;
    }
    let id_words: Vec<&str> = id.split('-').collect();
    SECURITY_RULE_TOKENS.iter().any(|t| has_token(&id_words, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bare_rule, load_corpus, RuleSet};

    /// A library of these rules, read the way the real one is.
    fn library_of(ids: &[&str]) -> LibraryNames {
        let mut set = RuleSet::default();
        for id in ids {
            let mut rule = bare_rule(id, "universal");
            rule.version = Some(1);
            set.push(rule);
        }
        let lock = CorpusLock::from_corpus(&set).expect("each rule has a version");
        LibraryNames::from_lock(&lock.render()).expect("a lock that was just written")
    }

    /// The reason this module exists (#1789): fourteen rules on AI features joined the library, and
    /// the engine took them for names that a model had made up.
    #[test]
    fn a_new_ai_rule_of_the_library_is_known_with_no_change_to_any_code() {
        let id = "AI-APP-A-RULE-OF-TOMORROW-1";
        let before = library_of(&["ARCH-SERVER-AUTHZ-1"]);
        assert!(before.names_no_library_rule(id));
        assert!(before.is_invented_id(id));
        assert_eq!(before.unmarked_rule_id(id), "APP-A-RULE-OF-TOMORROW-1");

        let after = library_of(&["ARCH-SERVER-AUTHZ-1", id]);
        assert!(after.has_rule(id));
        assert!(!after.names_no_library_rule(id));
        assert!(!after.is_invented_id(id));
        assert_eq!(after.unmarked_rule_id(id), id);
        assert_eq!(after.unmarked_rule_id(&format!("AI-{id}")), id);
    }

    #[tokio::test]
    async fn the_built_in_names_are_exactly_the_rules_of_the_library() {
        let corpus = load_corpus(&crate::corpus_path())
            .await
            .expect("the shipped library loads");
        let ids: BTreeSet<String> = corpus.iter().map(|r| r.id_str().to_string()).collect();
        assert_eq!(library().rules, ids);
        for id in &ids {
            assert!(!names_no_library_rule(id), "{id}");
            assert_eq!(unmarked_rule_id(id), id);
            // The mark before a library rule comes off, and only the mark.
            let marked = format!("{MADE_UP_MARK}{id}");
            assert!(names_no_library_rule(&marked), "{marked}");
            assert_eq!(unmarked_rule_id(&marked), id);
        }
    }

    /// The move of the security mark from the names into the rule files changes the class of no
    /// rule: each file says what the words of the name said.
    #[tokio::test]
    async fn every_rule_file_says_of_security_what_its_name_said() {
        let corpus = load_corpus(&crate::corpus_path())
            .await
            .expect("the shipped library loads");
        let different: Vec<&str> = corpus
            .iter()
            .filter(|r| r.security != name_says_security(r.id_str()))
            .map(|r| r.id_str())
            .collect();
        assert_eq!(different, Vec::<&str>::new());
        let marked = corpus.iter().filter(|r| r.security).count();
        assert_eq!((marked, corpus.len()), (116, 496));
    }

    /// An inspection that was saved before a merge names the old rule. An empty library shows that
    /// the list of merged rules answers and not the library.
    #[test]
    fn a_rule_that_was_merged_since_is_no_made_up_name() {
        for (old, _) in MERGED {
            assert!(was_merged(old));
            assert!(!library_of(&[]).names_no_library_rule(old), "{old}");
        }
        assert!(!was_merged("AI-RAW-SQL-CONCAT"));
    }

    #[test]
    fn an_id_the_engine_writes_itself_is_neither_a_rule_nor_made_up() {
        for id in ENGINE_MADE_IDS {
            assert!(names_no_library_rule(id), "{id}");
            assert!(!is_invented_id(id), "{id}");
        }
        assert!(!is_invented_id("SEC-NO-RAW-SQL-CONCAT-1"));
        assert!(is_invented_id("AI-RAW-SQL-CONCAT"));
        assert!(is_invented_id("AI-APP-SEARCH-SCOPED-2"));
    }

    #[test]
    fn the_mark_comes_off_a_made_up_name_and_the_engine_s_own_id() {
        assert_eq!(unmarked_rule_id("AI-OPEN-QUESTION"), "OPEN-QUESTION");
        assert_eq!(unmarked_rule_id("AI-RETRY-STORM"), "RETRY-STORM");
        assert_eq!(unmarked_rule_id("AI-AI-RETRY-STORM"), "RETRY-STORM");
        assert_eq!(unmarked_rule_id("AI-"), "");
    }

    #[test]
    fn a_rule_of_the_user_is_told_by_its_mark() {
        assert_eq!(custom_rule_name("CUSTOM-no-friday"), Some("no-friday"));
        assert_eq!(custom_rule_name("ARCH-CUSTOM-1"), None);
    }

    #[test]
    fn the_first_word_of_an_id_says_its_language() {
        for (id, language) in [
            ("RUST-DOMAIN-2", Some("rust")),
            ("java-spring-scopes-1", Some(JVM)),
            ("SPRING-SCOPES-1", Some(JVM)),
            ("JAVA-RESOURCES-1", Some("java")),
            ("python:S5659", Some("python")),
            ("ARCH-RUST-1", None),
            ("", None),
        ] {
            assert_eq!(language_of(id), language, "{id}");
        }
    }

    #[test]
    fn each_family_is_told_by_its_whole_prefix() {
        type Case = (
            fn(&str) -> bool,
            &'static [&'static str],
            &'static [&'static str],
        );
        let cases: &[Case] = &[
            (
                is_integration_gate_id,
                &["INTEGRATION-API-CONTRACT-1"],
                &["ARCH-INTEGRATION-1", "INTEGRATIONS-1"],
            ),
            (
                is_about_way_of_working,
                &["ORCH-BUDGET-1", "SPIRIT-ROBUSTNESS-1", "PROC-CI-1"],
                &["ARCH-SPIRIT-1", "PROCESS-1", "SEC-NO-1"],
            ),
            (
                is_observability_rule,
                &["ARCH-OBSERVABILITY-LOG-LEVELS-1"],
                &["ARCH-OBSERVABLE-1", "AI-OBSERVABILITY-1"],
            ),
            (
                is_about_tests,
                &["TESTING-DETERMINISTIC-1", "JAVASCRIPT-TESTING-1"],
                &["SEC-NO-ATTESTING-TOKEN-1"],
            ),
            (
                is_firebase_rule,
                &["FIREBASE-RULES-OPEN-1"],
                &["AI-FIREBASE-RULES-OPEN"],
            ),
            (
                is_security_floor_rule,
                &["SEC-NO-RAW-SQL-CONCAT-1"],
                &["SECURITY-1", "AI-SEC-1"],
            ),
        ];
        for (is, yes, no) in cases {
            for id in *yes {
                assert!(is(id), "{id}");
            }
            for id in *no {
                assert!(!is(id), "{id}");
            }
        }
    }
}
