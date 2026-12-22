//! The map checks, as the inspection runs them.

use std::collections::BTreeSet;

use super::*;
use crate::arch_checker::{all_checker_rule_ids, all_checkers, checker_applies};

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn rows(files: &[(&str, &str)]) -> Vec<(String, usize, &'static str)> {
    let files = owned(files);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    AiMapChecker
        .check(&repo)
        .into_iter()
        .map(|v| (v.file, v.line, v.grade.as_str()))
        .collect()
}

/// Every map check runs in the inspection: none is left for a model to judge.
#[test]
fn every_registered_map_check_is_answered_here_and_never_sent_to_a_model() {
    let registered: BTreeSet<&str> = registered_checks()
        .iter()
        .flat_map(|c| c.rule_ids().iter().copied())
        .collect();
    let listed: BTreeSet<&str> = MAP_RULE_IDS.iter().copied().collect();
    assert_eq!(registered, listed);
    let deterministic = all_checker_rule_ids();
    for id in MAP_RULE_IDS {
        assert!(deterministic.contains(id), "{id}");
        let answering = all_checkers()
            .iter()
            .filter(|c| c.rule_ids().contains(id))
            .count();
        assert_eq!(answering, 1, "{id} is answered by one checker");
    }
}

#[test]
fn a_finding_and_an_open_question_are_two_kinds_of_row() {
    let files = [
        ("src/a.ts", "import OpenAI from \"openai\";\nconst o = new OpenAI();\nexport const a = () => o.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n"),
        ("src/b.ts", "import OpenAI from \"openai\";\nexport const b = (o) => o.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 });\n"),
    ];
    assert_eq!(
        rows(&files),
        [
            ("src/a.ts".to_string(), 3, "defect"),
            ("src/b.ts".to_string(), 2, "not_assessed"),
        ]
    );
}

#[test]
fn a_repository_with_no_model_call_has_no_row() {
    assert_eq!(rows(&[("src/a.ts", "export const a = 1;\n")]), []);
    let files = owned(&[("README.md", "openai")]);
    assert!(!checker_applies(&AiMapChecker, &files));
}

/// A file the map cannot read is said, never read as clean.
#[test]
fn a_file_the_map_cannot_read_is_a_row_at_the_file() {
    let deep = format!(
        "import OpenAI from \"openai\";\nconst x = {}1{};\n",
        "(".repeat(4000),
        ")".repeat(4000)
    );
    let found = rows(&[("src/deep.ts", deep.as_str())]);
    assert_eq!(found, [("src/deep.ts".to_string(), 1, "not_assessed")]);
}

/// One place gives one finding, whichever of the two AI rules runs first: the browser rule's.
#[test]
fn a_browser_call_gives_one_finding_in_either_order() {
    let files = owned(&[(
        "src/components/Ask.tsx",
        "\"use client\";\nimport OpenAI from \"openai\";\nconst openai = new OpenAI({ apiKey: k, dangerouslyAllowBrowser: true });\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\nexport const raw = () => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", headers: { Authorization: k }, body: JSON.stringify({ model: \"gpt-4o\", messages: [] }) });\n",
    )]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    let ai_rows = |turned: bool| {
        let mut checkers = all_checkers();
        if turned {
            checkers.reverse();
        }
        let mut found: Vec<(String, usize)> = checkers
            .iter()
            .flat_map(|c| c.check(&repo))
            .filter(|v| v.rule_id.starts_with("AI-APP-"))
            .map(|v| (v.rule_id, v.line))
            .collect();
        found.sort();
        found
    };
    let browser = crate::ai_app::patterns::browser_provider::RULE_BROWSER_PROVIDER_CALLS;
    let want = vec![(browser.to_string(), 3), (browser.to_string(), 5)];
    assert_eq!(ai_rows(false), want);
    assert_eq!(ai_rows(true), want);
}

/// PO on PR 1746: many calls with one reason are one row, with every place.
#[test]
fn open_questions_with_one_reason_are_one_row_with_its_places() {
    let ask = |name: &str| {
        format!("export const {name} = (b) => fetch(\"https://api.openai.com/v1/chat/completions\", {{ method: \"POST\", body: JSON.stringify({{ model: \"gpt-4o\", messages: b, max_tokens: 5 }}) }});\n")
    };
    let (one, two) = (format!("{}{}", ask("a"), ask("b")), ask("c"));
    let files = owned(&[("src/one.ts", one.as_str()), ("src/two.ts", two.as_str())]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    let found = AiMapChecker.check(&repo);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].file.as_str(), found[0].line), ("src/one.ts", 1));
    assert!(
        found[0]
            .message
            .starts_with("Not determined for 3 model calls: ")
            && found[0]
                .message
                .ends_with(" The calls: src/one.ts:1, src/one.ts:2 and src/two.ts:1."),
        "{}",
        found[0].message
    );
    let places: Vec<(String, usize)> = places_of(&found[0]);
    let want = [("src/one.ts", 1), ("src/one.ts", 2), ("src/two.ts", 1)];
    assert_eq!(places, want.map(|(f, l)| (f.to_string(), l)));
}

/// PO on PR 1746: an agent library the map does not read is named where it is loaded.
#[test]
fn an_agent_library_that_is_not_read_is_named() {
    for (path, source, name) in [
        (
            "app/agent.py",
            "import os\nfrom langgraph.graph import StateGraph\n",
            "LangGraph",
        ),
        (
            "app/agent.py",
            "import os\nfrom langchain.agents import create_agent\n",
            "LangChain's agents",
        ),
        (
            "app/agent.py",
            "import os\nfrom agents import Agent, Runner\n",
            "the OpenAI Agents SDK",
        ),
        (
            "src/agent.ts",
            "// a\nimport { StateGraph } from \"@langchain/langgraph\";\n",
            "LangGraph",
        ),
        (
            "src/agent.ts",
            "// a\nimport { createAgent } from \"langchain\";\n",
            "LangChain's agents",
        ),
        (
            "src/agent.ts",
            "// a\nimport { Agent, run } from '@openai/agents';\n",
            "the OpenAI Agents SDK",
        ),
    ] {
        let files = owned(&[(path, source), ("src/z.ts", source), ("z.py", source)]);
        let repo = RepoView {
            spec: "acme/acme-shop",
            files: &files[..1],
        };
        let found = AiMapChecker.check(&repo);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(
            (found[0].line, found[0].grade),
            (2, ViolationGrade::NotAssessed)
        );
        assert_eq!(
            found[0].message,
            format!("This app uses {name}. Its step limits were not looked at.")
        );
    }
    for (path, source) in [
        ("app/a.py", "from agents import billing\n"),
        ("app/a.py", "# from langgraph.graph import StateGraph\n"),
        (
            "src/a.ts",
            "import { PromptTemplate } from \"langchain\";\n",
        ),
        ("src/a.ts", "// import { Agent } from \"@openai/agents\";\n"),
        (
            "tests/agent.test.ts",
            "import { Agent } from \"@openai/agents\";\n",
        ),
    ] {
        assert_eq!(rows(&[(path, source)]), [], "{source}");
    }
}
