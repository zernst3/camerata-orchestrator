//! #855 and #856 story 1: blockchain client detection (one test per library), the Anchor program
//! label, and the "read under the general rules only" line for every detected stack with no rule
//! group of its own, derived from the stack to rule group tables.

use super::{
    chain_client_libraries, detect_stack, detect_stack_with_ai_manifests, domains_for_stack,
    general_rules_only_lines, FRAMEWORK_DOMAINS, LANGUAGE_DOMAINS,
};
use crate::feature_flags::LanguageParking;
use crate::onboard::RepoStack;

fn stack(pairs: &[(&str, &str)]) -> RepoStack {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    detect_stack("acme/app", &files)
}

/// The libraries and the label of a repo, after checking they agree: the `Blockchain client`
/// label exactly when a library was found.
fn chain(pairs: &[(&str, &str)]) -> Vec<String> {
    let s = stack(pairs);
    let labelled = s.frameworks.iter().any(|f| f == "Blockchain client");
    assert_eq!(labelled, !s.chain_libraries.is_empty(), "{s:?}");
    s.chain_libraries
}

fn package_json(dep: &str) -> String {
    format!(r#"{{"name":"acme-donate","dependencies":{{"{dep}":"^1.0.0","react":"^18"}}}}"#)
}

#[test]
fn ethers_in_package_json_is_a_blockchain_client() {
    assert_eq!(
        chain(&[("package.json", &package_json("ethers"))]),
        ["ethers"]
    );
}

#[test]
fn viem_in_package_json_is_a_blockchain_client() {
    assert_eq!(chain(&[("package.json", &package_json("viem"))]), ["viem"]);
}

#[test]
fn web3_in_package_json_is_a_blockchain_client() {
    assert_eq!(chain(&[("package.json", &package_json("web3"))]), ["web3"]);
}

#[test]
fn wagmi_in_package_json_is_a_blockchain_client() {
    assert_eq!(
        chain(&[("package.json", &package_json("wagmi"))]),
        ["wagmi"]
    );
}

#[test]
fn solana_web3_js_in_package_json_is_a_blockchain_client() {
    assert_eq!(
        chain(&[("package.json", &package_json("@solana/web3.js"))]),
        ["@solana/web3.js"]
    );
}

#[test]
fn solana_kit_in_package_json_is_a_blockchain_client() {
    assert_eq!(
        chain(&[("package.json", &package_json("@solana/kit"))]),
        ["@solana/kit"]
    );
}

#[test]
fn coral_xyz_anchor_in_package_json_is_a_blockchain_client() {
    assert_eq!(
        chain(&[("package.json", &package_json("@coral-xyz/anchor"))]),
        ["@coral-xyz/anchor"]
    );
}

#[test]
fn web3_py_in_requirements_or_pyproject_is_a_blockchain_client() {
    assert_eq!(
        chain(&[("requirements.txt", "flask==3.0\nweb3>=6.15\n")]),
        ["web3.py"]
    );
    assert_eq!(
        chain(&[(
            "pyproject.toml",
            "[project]\nname = \"acme-donate\"\ndependencies = [\"web3>=6\", \"fastapi\"]\n"
        )]),
        ["web3.py"]
    );
    assert_eq!(
        chain(&[(
            "pyproject.toml",
            "[tool.poetry.dependencies]\npython = \"^3.12\"\nweb3 = \"^6.0\"\n"
        )]),
        ["web3.py"]
    );
}

#[test]
fn go_ethereum_in_go_mod_is_a_blockchain_client() {
    let go_mod =
        "module acme/donate\n\ngo 1.22\n\nrequire github.com/ethereum/go-ethereum v1.14.0\n";
    assert_eq!(chain(&[("go.mod", go_mod)]), ["go-ethereum"]);
    // A run never reads `go.mod` for the inspection: it is opened for detection alone, and the
    // label still comes through that path.
    let s = detect_stack_with_ai_manifests(
        "acme/app",
        &[("main.go".to_string(), "package main\n".to_string())],
        &[("go.mod".to_string(), go_mod.to_string())],
    );
    assert!(
        s.frameworks.iter().any(|f| f == "Blockchain client"),
        "{s:?}"
    );
    assert_eq!(s.chain_libraries, ["go-ethereum"]);
}

#[test]
fn every_library_is_named_and_a_lookalike_is_not() {
    let all = r#"{"dependencies":{"ethers":"6","viem":"2","web3":"4","wagmi":"2","@solana/web3.js":"1","@solana/kit":"2","@coral-xyz/anchor":"0.30"}}"#;
    assert_eq!(
        chain_client_libraries("package.json", all),
        [
            "ethers",
            "viem",
            "web3",
            "wagmi",
            "@solana/web3.js",
            "@solana/kit",
            "@coral-xyz/anchor"
        ]
    );
    // A keyword, a longer package name or a Python package that only starts with the name is
    // not a blockchain client.
    assert!(chain(&[(
        "package.json",
        r#"{"keywords":["web3","ethers"],"dependencies":{"web3modal":"1","ethers-utils":"1"}}"#
    )])
    .is_empty());
    assert!(chain(&[("requirements.txt", "web3-utils==1.0\nmyweb3==2\n")]).is_empty());
    assert!(chain(&[("src/app.ts", "import { ethers } from 'ethers';\n")]).is_empty());
}

#[test]
fn a_blockchain_client_maps_to_no_rule_group_yet() {
    let s = stack(&[("package.json", &package_json("ethers"))]);
    let plain = stack(&[("package.json", &package_json("left-pad"))]);
    assert_eq!(domains_for_stack(&s), domains_for_stack(&plain));
}

#[test]
fn anchor_lang_in_cargo_toml_is_an_anchor_program() {
    let s = stack(&[
        (
            "programs/donate/Cargo.toml",
            "[dependencies]\nanchor-lang = \"0.30.1\"\n",
        ),
        (
            "programs/donate/src/lib.rs",
            "use anchor_lang::prelude::*;\n",
        ),
    ]);
    assert!(s.frameworks.iter().any(|f| f == "Anchor program"), "{s:?}");
    assert!(s.chain_libraries.is_empty(), "{s:?}");
}

#[test]
fn the_coverage_line_for_a_blockchain_client_names_the_library() {
    let s = stack(&[
        ("package.json", &package_json("ethers")),
        ("src/app.ts", "export const a = 1;\n"),
    ]);
    assert_eq!(
        general_rules_only_lines(&s, &LanguageParking::none()),
        ["Blockchain client (ethers): read under the general rules only; no blockchain rules yet."]
    );
}

#[test]
fn the_coverage_line_for_an_anchor_program_says_smart_contract_checks_are_outside() {
    let s = stack(&[
        ("Cargo.toml", "[dependencies]\nanchor-lang = \"0.30\"\n"),
        ("src/lib.rs", "pub fn a() {}\n"),
    ]);
    assert_eq!(
        general_rules_only_lines(&s, &LanguageParking::none()),
        [
            "Anchor program: read under the general Rust rules only; smart contract checks are \
          outside this inspection."
        ]
    );
    // With the Rust rules off (#1787) the line does not claim them.
    assert_eq!(
        general_rules_only_lines(&s, &LanguageParking::of_groups(&["rust"])),
        [
            "Rust: read under the general rules only; the rules for Rust were not applied in this \
             inspection.",
            "Anchor program: read under the general rules only; smart contract checks are outside \
             this inspection."
        ]
    );
}

#[test]
fn a_kotlin_repo_is_read_under_the_general_rules_only() {
    let s = stack(&[("app/src/Main.kt", "fun main() {}\n")]);
    assert_eq!(
        general_rules_only_lines(&s, &LanguageParking::none()),
        ["Kotlin: read under the general rules only; no rules written for Kotlin yet."]
    );
}

#[test]
fn every_language_and_framework_the_issue_names_gets_the_line() {
    let s = stack(&[
        ("a.kt", "x\n"),
        ("b.php", "x\n"),
        ("c.swift", "x\n"),
        ("d.c", "x\n"),
        ("e.cpp", "x\n"),
        ("package.json", r#"{"dependencies":{"svelte":"4"}}"#),
    ]);
    let lines = general_rules_only_lines(&s, &LanguageParking::none());
    for name in ["Kotlin", "PHP", "Swift", "C", "C++", "Svelte"] {
        assert!(
            lines.contains(&format!(
                "{name}: read under the general rules only; no rules written for {name} yet."
            )),
            "{name}: {lines:?}"
        );
    }
}

/// The negative case: a repo whose detected stacks all have a rule group of their own gets no
/// line. It fails if the line were printed for every stack.
#[test]
fn a_repo_whose_stacks_all_have_rule_groups_gets_no_line() {
    let s = stack(&[
        ("src/app.tsx", "export const A = () => null;\n"),
        ("src/server.py", "x = 1\n"),
        (
            "package.json",
            r#"{"dependencies":{"react":"18","next":"14","@supabase/supabase-js":"2"}}"#,
        ),
        (".github/workflows/ci.yml", "on: push\n"),
        ("go.mod", "module acme/x\n"),
    ]);
    assert!(!s.languages.is_empty() && !s.frameworks.is_empty(), "{s:?}");
    assert_eq!(
        general_rules_only_lines(&s, &LanguageParking::none()),
        Vec::<String>::new(),
        "{s:?}"
    );
}

/// The line is derived from the tables, never from a list of names: every language and framework
/// with a row naming a group of its own gets no line, and one with none does.
#[test]
fn the_line_follows_the_tables() {
    for (lang, _) in LANGUAGE_DOMAINS {
        let s = RepoStack {
            repo: "acme/app".into(),
            languages: vec![lang.to_string()],
            ..RepoStack::default()
        };
        assert!(
            general_rules_only_lines(&s, &LanguageParking::none()).is_empty(),
            "{lang}"
        );
    }
    let general_only: Vec<&str> = FRAMEWORK_DOMAINS
        .iter()
        .filter(|(fw, _)| {
            let s = RepoStack {
                repo: "acme/app".into(),
                frameworks: vec![fw.to_string()],
                ..RepoStack::default()
            };
            !general_rules_only_lines(&s, &LanguageParking::none()).is_empty()
        })
        .map(|(fw, _)| *fw)
        .collect();
    // The frameworks whose rows name only the shared groups (api-layer, ui, fullstack) or none.
    assert_eq!(general_only, ["Leptos", "Actix", "Svelte", "Neo4j driver"]);
}

/// Review round 3: AI app has its first rule (#371), so its own `ai-app` group has rules and a
/// stack with AI libraries is not "read under the general rules only". The domain left
/// DOMAINS_AWAITING_FIRST_RULE with that rule, so no AI app line remains.
#[test]
fn an_ai_app_gets_no_general_rules_line_once_it_has_a_rule() {
    let s = stack(&[
        ("src/ai.ts", "export const a = 1;\n"),
        (
            "package.json",
            r#"{"name":"acme-chat","dependencies":{"openai":"^4.0.0"}}"#,
        ),
    ]);
    assert!(s.frameworks.iter().any(|f| f == "AI app"), "{s:?}");
    assert!(
        general_rules_only_lines(&s, &LanguageParking::none()).is_empty(),
        "{:?}",
        general_rules_only_lines(&s, &LanguageParking::none())
    );
    assert!(!super::DOMAINS_AWAITING_FIRST_RULE.contains(&"ai-app"));
}

/// #862: a `go.mod` opened for detection only arms the Go frameworks it names, as an admitted
/// manifest would, and never a language; a file opened for detection only that is not in
/// `READ_FOR_FRAMEWORK_DETECTION` (a `Gemfile`; a `Pipfile` is in it since #996 item 2) still adds
/// AI and blockchain client labels alone, so its stack is unchanged.
#[test]
fn a_go_mod_read_for_detection_arms_the_go_frameworks_and_no_language() {
    let go_mod = "module acme/api\n\ngo 1.22\n\nrequire (\n\tgithub.com/gin-gonic/gin v1.9.1\n\tgorm.io/gorm v1.25.0\n)\n";
    let s = detect_stack_with_ai_manifests(
        "acme/api",
        &[],
        &[("svc/go.mod".to_string(), go_mod.to_string())],
    );
    assert_eq!(s.frameworks, ["GORM", "Gin", "Go modules"], "{s:?}");
    assert!(s.languages.is_empty(), "{s:?}");
    assert_eq!(
        s,
        detect_stack(
            "acme/api",
            &[("svc/go.mod".to_string(), go_mod.to_string())]
        ),
        "the same stack as an admitted go.mod gives"
    );

    let gemfile = "source \"https://rubygems.org\"\ngem \"rails\"\n";
    let p = detect_stack_with_ai_manifests(
        "acme/web",
        &[],
        &[("Gemfile".to_string(), gemfile.to_string())],
    );
    assert!(p.frameworks.is_empty(), "{p:?}");
}
