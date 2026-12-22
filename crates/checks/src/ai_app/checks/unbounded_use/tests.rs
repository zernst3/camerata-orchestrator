//! `AI-APP-MODEL-USE-BOUNDED-1` over real maps: the harmful case, the correct ways, a mix, what
//! the code does not settle, and the neighbor rules.

use super::*;
use crate::ai_app::inventory::{Found, Language, Location, RepoPath, Scope, UnsetLimits};
use crate::arch_checker::all_checkers;
use crate::model_calls::{model_call_inventory, AiAppDomain};

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

/// The check's report over the map of `files`.
fn report(files: &[(&str, &str)]) -> AiCheckReport {
    let files = owned(files);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    let map = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    UnboundedUseCheck.check(&map, &repo)
}

/// The findings as `file:line severity`, and the number of coverage notes.
fn rows(files: &[(&str, &str)]) -> (Vec<String>, usize) {
    let report = report(files);
    let found = report
        .violations
        .iter()
        .map(|v| format!("{}:{} {}", v.file, v.line, v.severity))
        .collect();
    (found, report.coverage_notes.len())
}

const NO_CAP: &str = "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport const ask = (q) => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n";

const NOTHING: &str = "import { GoogleGenAI } from \"@google/genai\";\nconst ai = new GoogleGenAI({ apiKey: process.env.KEY });\nexport const ask = (q) => ai.models.generateContent({ model: \"gemini-2.0-flash\", contents: q });\n";

#[test]
fn the_slot_registers_the_check_for_its_rule() {
    let check = register().expect("filled by #382");
    assert_eq!(check.rule_ids(), [RULE_MODEL_USE_BOUNDED]);
}

#[test]
fn a_call_with_no_cap_is_one_low_finding_at_the_call() {
    assert_eq!(
        rows(&[("src/ask.ts", NO_CAP)]),
        (vec!["src/ask.ts:3 low".to_string()], 0)
    );
}

/// PO ruling on #374: one finding per call, whichever limits are missing.
#[test]
fn a_call_that_lacks_two_limits_is_still_one_finding_that_names_both() {
    let report = report(&[("src/ask.ts", NOTHING)]);
    assert_eq!(report.violations.len(), 1, "{:?}", report.violations);
    assert!(
        report.coverage_notes.is_empty(),
        "{:?}",
        report.coverage_notes
    );
    assert_eq!(
        report.violations[0].message,
        "This model call has no limit on the length of the answer and no time limit. One answer \
         can run to the longest the model allows. Every part of it is billed. When the \
         provider is slow or down, the request waits with no end."
    );
}

#[test]
fn an_agent_loop_with_no_step_limit_is_one_medium_finding_that_cites_the_loop() {
    let source = "from openai import OpenAI\nclient = OpenAI()\ndef run(messages):\n    while True:\n        reply = client.chat.completions.create(model=\"gpt-4o\", messages=messages, tools=TOOLS, max_tokens=500)\n        if not reply.choices[0].message.tool_calls:\n            return reply\n        messages.append({\"role\": \"tool\", \"content\": use(reply)})\n";
    let report = report(&[("app/agent.py", source)]);
    assert_eq!(report.violations.len(), 1, "{report:?}");
    let v = &report.violations[0];
    assert_eq!((v.line, v.severity), (5, "medium"));
    assert_eq!(
        v.message,
        "This model call has no limit on the number of steps. The loop at app/agent.py:4 calls \
         the model again after every tool result, until the model stops asking for tools. One \
         request that keeps going runs up the bill."
    );
}

#[test]
fn a_limit_that_is_turned_off_is_a_finding_that_cites_the_line() {
    let source = "from openai import OpenAI\nclient = OpenAI(timeout=None)\ndef ask(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=500)\n";
    let report = report(&[("app/ask.py", source)]);
    assert_eq!(report.violations.len(), 1, "{report:?}");
    assert!(
        report.violations[0]
            .message
            .ends_with("The code turns the limit off at app/ask.py:2."),
        "{}",
        report.violations[0].message
    );
}

/// Every correct way is silent: no finding and, where the code settles it, no note.
#[test]
fn every_correct_way_is_silent() {
    let ways: Vec<(&str, Vec<(&str, &str)>)> = vec![
        ("on the call", vec![("a.ts", "import OpenAI from \"openai\";\nconst o = new OpenAI();\nexport const a = () => o.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 5 }, { timeout: 9000 });\n")]),
        ("on the client", vec![("a.ts", "import { GoogleGenAI } from \"@google/genai\";\nconst ai = new GoogleGenAI({ httpOptions: { timeout: 9000 } });\nexport const a = () => ai.models.generateContent({ model: \"gemini-2.0-flash\", contents: \"\", config: { maxOutputTokens: 5 } });\n")]),
        ("in a shared wrapper", vec![
            ("lib/ask.ts", "import OpenAI from \"openai\";\nconst o = new OpenAI({ timeout: 9000 });\nexport const limited = (request) => o.chat.completions.create({ ...request, model: \"gpt-4o\", max_tokens: 500 });\n"),
            ("routes/chat.ts", "import { limited } from \"../lib/ask\";\nexport const POST = (req) => limited({ messages: [] });\n"),
        ]),
        ("from a setting that is read", vec![("a.py", "from openai import OpenAI\nfrom app.settings import settings\nclient = OpenAI(timeout=settings.llm_timeout)\ndef a(q):\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], max_tokens=settings.max_answer)\n")]),
        ("a library that sets it", vec![("a.py", "from llama_index.llms.mistralai import MistralAI\nllm = MistralAI(model=\"mistral-small\")\n")]),
        ("a bounded agent", vec![("a.ts", "import { generateText, stepCountIs } from \"ai\";\nimport { openai } from \"@ai-sdk/openai\";\nexport const a = (q) => generateText({ model: openai(\"gpt-4o\"), prompt: q, tools, stopWhen: stepCountIs(8), maxOutputTokens: 500, timeout: 9000 });\n")]),
        ("no answer to limit", vec![("a.ts", "import OpenAI from \"openai\";\nconst o = new OpenAI();\nexport const a = (q) => o.embeddings.create({ model: \"text-embedding-3-small\", input: q });\n")]),
    ];
    for (name, files) in ways {
        assert_eq!(rows(&files), (vec![], 0), "{name}");
    }
}

/// Limits a gateway or middleware may set are not a finding, and they are not hidden either.
#[test]
fn a_limit_the_code_does_not_settle_is_one_note_and_never_a_finding() {
    let cases = [
        ("a gateway", "import OpenAI from \"openai\";\nconst o = new OpenAI({ baseURL: process.env.LLM_GATEWAY });\nexport const a = () => o.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n"),
        ("middleware", "import { generateText, wrapLanguageModel } from \"ai\";\nimport { openai } from \"@ai-sdk/openai\";\nconst model = wrapLanguageModel({ model: openai(\"gpt-4o\"), middleware: limits });\nexport const a = (q) => generateText({ model, prompt: q, timeout: 9000 });\n"),
        ("the caller", "import OpenAI from \"openai\";\nexport const a = (client, options) => client.chat.completions.create({ ...options, model: \"gpt-4o\", messages: [] });\n"),
    ];
    for (name, source) in cases {
        let report = report(&[("src/a.ts", source)]);
        assert!(
            report.violations.is_empty(),
            "{name}: {:?}",
            report.violations
        );
        assert_eq!(report.coverage_notes.len(), 1, "{name}");
        let note = &report.coverage_notes[0];
        assert_eq!(note.rule_id, RULE_MODEL_USE_BOUNDED);
        assert!(note.entry.is_some(), "{name}: the note says where");
    }
}

/// A call gives one row: what is open on a call with a finding is said in the finding.
#[test]
fn a_finding_names_what_is_still_open_on_the_same_call() {
    let source = "export const ask = (q) => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", body: JSON.stringify({ model: \"gpt-4o\", messages: [] }) });\n";
    let report = report(&[("src/ask.ts", source)]);
    assert_eq!(report.violations.len(), 1, "{report:?}");
    assert!(report.coverage_notes.is_empty(), "{report:?}");
    assert_eq!(
        report.violations[0].message,
        "This model call has no limit on the length of the answer. One answer can run to the \
         longest the model allows. Every part of it is billed. Not determined for this call: \
         time limit (the code sets none, and whether the place it runs in ends a long request by \
         itself is not shown in the code)."
    );
}

/// Two limits open on one call are one note that names both.
#[test]
fn two_open_limits_are_one_note_that_names_both() {
    let source = "import OpenAI from \"openai\";\nexport const a = (client, options) => client.chat.completions.create({ ...options, model: \"gpt-4o\", messages: [] });\n";
    let report = report(&[("src/a.ts", source)]);
    let text = report.coverage_notes[0].reason.as_str();
    assert!(
        text.starts_with("limit on the length of the answer ("),
        "{text}"
    );
    assert!(text.contains("; time limit ("), "{text}");
}

/// One app that sets the limits in two correct ways, with one call that has none.
#[test]
fn an_app_that_mixes_two_correct_ways_reports_only_the_third_call() {
    let files = [
        ("lib/openai.ts", "import OpenAI from \"openai\";\nexport const openai = new OpenAI({ timeout: 9000 });\n"),
        ("src/a.ts", "import { openai } from \"../lib/openai\";\nexport const a = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: 300 });\n"),
        ("src/b.ts", "import { openai } from \"../lib/openai\";\nimport { LIMITS } from \"../lib/limits\";\nexport const b = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: LIMITS.answer }, { timeout: 5000 });\n"),
        ("src/c.ts", "import { openai } from \"../lib/openai\";\nexport const c = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n"),
    ];
    assert_eq!(rows(&files), (vec!["src/c.ts:2 low".to_string()], 0));
}

/// A map from an older inspection holds no limits: every call is a note, none a finding.
#[test]
fn a_map_with_no_limits_read_gives_notes_only() {
    let site = |line| {
        CallSite::new(
            Location {
                file: RepoPath::new("src/a.ts").unwrap(),
                line,
                column: 1,
                scope: Scope::function(vec!["a".to_string()]),
            },
            Language::TypeScript,
            "openai",
        )
    };
    let mut half_read = site(9);
    half_read.limits.output_cap = Fact::determined(Setting::NotSet);
    half_read.limits.unset = UnsetLimits::default();
    let map = AiInventory::build(Found {
        call_sites: vec![site(3), half_read],
        ..Found::default()
    });
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &[],
    };
    let report = UnboundedUseCheck.check(&map, &repo);
    assert!(report.violations.is_empty(), "{:?}", report.violations);
    assert_eq!(report.coverage_notes.len(), 2);
}

/// The browser rule keeps the place: one finding for the call, and it is that rule's.
#[test]
fn a_browser_call_the_browser_rule_reports_is_reported_once() {
    let page = "\"use client\";\nexport const Ask = () => {\n  const go = () => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", headers: { Authorization: `Bearer ${key}` }, body: JSON.stringify({ model: \"gpt-4o\", messages: [] }) });\n  return go;\n};\n";
    let server = "export const ask = () => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", headers: { Authorization: `Bearer ${key}` }, body: JSON.stringify({ model: \"gpt-4o\", messages: [] }) });\n";
    let files = owned(&[
        ("src/components/Ask.tsx", page),
        ("app/api/ask/route.ts", server),
    ]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    let browser: Vec<String> = BrowserProviderChecker
        .check(&repo)
        .into_iter()
        .map(|v| v.file)
        .collect();
    assert_eq!(browser, ["src/components/Ask.tsx"]);
    // The same answer with the files in either order.
    let pairs = [
        ("src/components/Ask.tsx", page),
        ("app/api/ask/route.ts", server),
    ];
    let mut turned = pairs;
    turned.reverse();
    for order in [pairs, turned] {
        assert_eq!(
            rows(&order).0,
            ["app/api/ask/route.ts:1 low"],
            "only the server call is this rule's"
        );
    }
}

/// Browser code the browser rule does not report (no key in it) is still this rule's.
#[test]
fn a_browser_call_the_browser_rule_leaves_alone_is_reported_here() {
    let page = "\"use client\";\nexport const go = () => fetch(\"https://api.openai.com/v1/chat/completions\", { method: \"POST\", body: JSON.stringify({ model: \"gpt-4o\", messages: [] }) });\n";
    assert_eq!(
        rows(&[("src/components/Ask.tsx", page)]).0,
        ["src/components/Ask.tsx:2 low"]
    );
}

/// No other checker of this build reports the same places.
#[test]
fn no_other_checker_reports_the_same_places() {
    let files = owned(&[("src/ask.ts", NOTHING), ("src/two.ts", NO_CAP)]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    let others = all_checkers()
        .into_iter()
        .filter(|c| !c.rule_ids().contains(&RULE_MODEL_USE_BOUNDED));
    for checker in others {
        let same: Vec<_> = checker
            .check(&repo)
            .into_iter()
            .filter(|v| v.line == 3)
            .collect();
        assert!(same.is_empty(), "{:?}: {same:?}", checker.rule_ids());
    }
}

/// Client text: plain words, no dashes, no serial comma, "inspection" and never "scan".
#[test]
fn the_text_a_client_reads_follows_the_rules() {
    let sources = [
        ("a.ts", NOTHING.to_string()),
        ("b.ts", NOTHING.replace("ai.models.generateContent({", "x.models.generateContent({ ...y,")),
        ("c.py", "from openai import OpenAI\nclient = OpenAI(timeout=None)\ndef run(m, o):\n    while True:\n        r = client.chat.completions.create(model=\"gpt-4o\", messages=m, tools=T)\n        m.append({\"role\": \"tool\"})\n        client.chat.completions.create(model=\"gpt-4o\", messages=m, max_tokens=o.x, timeout=o.y)\n".to_string()),
    ];
    let files: Vec<(&str, &str)> = sources.iter().map(|(p, s)| (*p, s.as_str())).collect();
    let report = report(&files);
    assert!(report.violations.len() >= 2 && !report.coverage_notes.is_empty());
    let texts = report
        .violations
        .iter()
        .map(|v| v.message.clone())
        .chain(report.coverage_notes.iter().map(|n| n.reason.to_string()));
    for text in texts {
        for bad in ['\u{2013}', '\u{2014}'] {
            assert!(!text.contains(bad), "{text}");
        }
        assert!(
            !text.contains(", and ") && !text.contains(", or "),
            "{text}"
        );
        assert!(!text.to_lowercase().contains("scan"), "{text}");
        assert!(!text.contains("Camerata"), "{text}");
    }
}
