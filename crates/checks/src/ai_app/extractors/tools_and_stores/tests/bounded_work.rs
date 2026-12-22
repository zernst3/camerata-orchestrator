//! The tool reader's work is bounded: the client's code decides how its constants spread each
//! other, so each constant counts once. Steps are counted, never a clock.

use crate::ai_app::extractors::tools_and_stores::{fill_counted, scan_stores};
use crate::ai_app::inventory::{Completeness, ToolRef, Traced};
use crate::ai_app::registry::{build_map, AiExtractor};
use crate::arch_checker::RepoView;
use crate::model_calls::ModelCallExtractor;

/// The steps for a one-file repository, and the tools of its first call.
fn read(path: &str, source: &str) -> (usize, Traced<ToolRef>) {
    let files = vec![(path.to_string(), source.to_string())];
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
    };
    // The call sites only, so no other reader runs.
    let calls: Vec<Box<dyn AiExtractor>> = vec![Box::new(ModelCallExtractor)];
    let mut map = build_map(&repo, &calls).unwrap();
    let steps = fill_counted(&repo, &mut map, &scan_stores(&repo));
    (steps, map.call_sites()[0].tools.clone())
}

const HEAD: &str = "import OpenAI from \"openai\";\nconst openai = new OpenAI();\n";

/// `levels` constants, each holding the one before it twice.
fn levels(first: &str, next: impl Fn(usize) -> String, levels: usize) -> String {
    let mut out = format!("{first}\n");
    for i in 1..levels {
        out.push_str(&next(i));
        out.push('\n');
    }
    out
}

fn requests(count: usize, calls: usize) -> String {
    let constants = levels(
        "const S0 = { temperature: 0 };",
        |i| format!("const S{i} = {{ ...S{0}, ...S{0} }};", i - 1),
        count,
    );
    let mut out = format!("{HEAD}{constants}");
    for i in 0..calls {
        out.push_str(&format!("export const ask{i} = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], ...S{} }});\n", count - 1));
    }
    out
}

fn lists(count: usize) -> String {
    let constants = levels(
        "const T0 = [{ type: \"function\", function: { name: \"find\" } }];",
        |i| format!("const T{i} = [...T{0}, ...T{0}];", i - 1),
        count,
    );
    format!("{HEAD}{constants}export const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], tools: T{} }});\n", count - 1)
}

fn tool_sets(count: usize) -> String {
    let constants = levels(
        "const T0 = { find: tool({}) };",
        |i| format!("const T{i} = {{ ...T{0}, ...T{0} }};", i - 1),
        count,
    );
    format!("import {{ generateText, tool }} from \"ai\";\nimport {{ openai }} from \"@ai-sdk/openai\";\n{constants}export const ask = () => generateText({{ model: openai(\"gpt-4o\"), prompt: \"\", tools: T{} }});\n", count - 1)
}

fn python_lists(count: usize) -> String {
    let constants = levels(
        "T0 = [{\"type\": \"function\", \"function\": {\"name\": \"find\"}}]",
        |i| format!("T{i} = T{0} + T{0}", i - 1),
        count,
    );
    format!("from openai import OpenAI\nclient = OpenAI()\n{constants}def ask():\n    return client.chat.completions.create(model=\"gpt-4o\", messages=[], tools=T{})\n", count - 1)
}

/// Forty levels take about four times the steps of ten, and not a billion times.
#[test]
fn constants_that_hold_each_other_twice_count_once() {
    type Shape = (&'static str, &'static str, fn(usize) -> String);
    let shapes: [Shape; 4] = [
        ("request options", "src/ask.ts", |n| requests(n, 1)),
        ("tool lists", "src/ask.ts", lists),
        ("tool sets", "src/ask.ts", tool_sets),
        ("python lists", "app/ask.py", python_lists),
    ];
    let mut wrong = Vec::new();
    for (name, path, source) in shapes {
        let (ten, _) = read(path, &source(10));
        let (forty, _) = read(path, &source(40));
        if forty == 0 || forty > ten * 5 || forty > 40 * 20 {
            wrong.push(format!("{name}: {ten} steps for 10 levels, {forty} for 40"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Six times in each constant instead of twice: the limit on the hops alone would still allow six
/// to the eighth reads.
#[test]
fn constants_that_hold_each_other_six_times_count_once() {
    let six = |i: usize, name: &str| vec![format!("...{name}{}", i - 1); 6].join(", ");
    let options = levels(
        "const S0 = { temperature: 0 };",
        |i| format!("const S{i} = {{ {} }};", six(i, "S")),
        12,
    );
    let list = levels(
        "const T0 = [{ type: \"function\", function: { name: \"find\" } }];",
        |i| format!("const T{i} = [{}];", six(i, "T")),
        12,
    );
    for (constants, given) in [(options, "...S11"), (list, "tools: T11")] {
        let source = format!("{HEAD}{constants}export const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], {given} }});\n");
        let (steps, _) = read("src/ask.ts", &source);
        // 218 and 98 steps when each constant is read once.
        assert!(steps > 0 && steps < 500, "{given}: {steps} steps");
    }
}

/// Eight times the calls on the same constants take about eight times the steps at most.
#[test]
fn more_calls_do_not_read_the_constants_again() {
    let (few, _) = read("src/ask.ts", &requests(12, 10));
    let (many, _) = read("src/ask.ts", &requests(12, 80));
    assert!(
        few > 0 && many <= few * 9,
        "{few} steps for 10 calls, {many} for 80"
    );
}

/// Reading a constant once changes no answer: the tool is still found, and the list is whole. (A
/// tool set spread from a constant was not determined before either, so it is not here.)
#[test]
fn a_tool_held_twice_is_one_tool_in_a_whole_list() {
    for (path, source) in [("src/ask.ts", lists(4)), ("app/ask.py", python_lists(4))] {
        let (_, tools) = read(path, &source);
        let names: Vec<&str> = tools.items.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["find"], "{source}");
        assert_eq!(tools.completeness, Completeness::Complete, "{source}");
    }
}

/// Constants that hold each other in a circle, and a very long chain, both end.
#[test]
fn a_circle_and_a_very_long_chain_end() {
    let circle = format!("{HEAD}const A = {{ ...B }};\nconst B = {{ ...A }};\nexport const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], ...A }});\n");
    assert_ne!(
        read("src/ask.ts", &circle).1.completeness,
        Completeness::Complete
    );
    let chain = levels(
        "const S0 = { temperature: 0 };",
        |i| format!("const S{i} = {{ ...S{} }};", i - 1),
        3000,
    );
    let long = format!("{HEAD}{chain}export const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], ...S2999 }});\n");
    assert_ne!(
        read("src/ask.ts", &long).1.completeness,
        Completeness::Complete
    );
}
