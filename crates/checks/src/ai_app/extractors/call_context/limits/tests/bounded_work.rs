//! The work is bounded: values that refer to each other end, and the steps grow with the file.

use super::super::steps_for_tests;
use super::one;

#[test]
fn values_that_refer_to_each_other_end() {
    assert_eq!(
        one(
            "src/ask.ts",
            "import OpenAI from \"openai\";\nconst A = B;\nconst B = A;\nconst P = { ...Q };\nconst Q = { ...P };\nconst openai = new OpenAI(P);\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [], max_tokens: A });\n"
        ),
        "open / open / n/a"
    );
}

#[test]
fn files_that_import_a_client_from_each_other_end() {
    let a = "export { openai } from \"./b\";\n";
    let b = "export { openai } from \"./a\";\n";
    assert_eq!(
        super::one_of(&[
            ("src/ask.ts", "import { openai } from \"./a\";\nexport const ask = () => openai.chat.completions.create({ model: \"gpt-4o\", messages: [] });\n"),
            ("src/a.ts", a),
            ("src/b.ts", b),
        ]),
        "open / open / n/a"
    );
}

/// A file of `calls` calls, each with settings spread from constants that spread each other.
fn spreading_file(calls: usize) -> String {
    let mut source = String::from("import OpenAI from \"openai\";\nconst openai = new OpenAI();\nconst S0 = { temperature: 0 };\n");
    for i in 1..12 {
        source.push_str(&format!(
            "const S{i} = {{ ...S{}, ...S{} }};\n",
            i - 1,
            i - 1
        ));
    }
    for i in 0..calls {
        source.push_str(&format!("export const ask{i} = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], ...S11 }});\n"));
    }
    source
}

/// Counted steps, never a clock. Eight times the calls takes about eight times the steps, and
/// constants that spread each other twice at each level do not multiply.
#[test]
fn the_steps_grow_with_the_file() {
    let few = steps_for_tests("src/ask.ts", &spreading_file(10));
    let many = steps_for_tests("src/ask.ts", &spreading_file(80));
    assert!(few > 0);
    assert!(many <= few * 9, "{few} steps for 10 calls, {many} for 80");
    assert!(few <= 10 * 400, "{few} steps for 10 calls");
}

/// A question about every file is asked once, however many calls need the answer.
#[test]
fn the_files_are_read_once_for_all_calls() {
    let call = "axios.post(\"https://api.openai.com/v1/chat/completions\", { model: \"gpt-4o\", messages: [], max_tokens: 5 })";
    let file = |calls: usize| {
        let mut source = String::from("import axios from \"axios\";\n");
        for i in 0..calls {
            source.push_str(&format!("export const ask{i} = () => {call};\n"));
        }
        source
    };
    let steps_with_files = |calls: usize| {
        let mut files = vec![("src/ask.ts".to_string(), file(calls))];
        for i in 0..200 {
            files.push((
                format!("src/other{i}.ts"),
                "export const x = 1;\n".to_string(),
            ));
        }
        super::super::steps_for_files(&files)
    };
    let alone = steps_for_tests("src/ask.ts", &file(20));
    let among_many = steps_with_files(20);
    // Two texts are looked for, each in 200 more files, once.
    assert!(
        among_many <= alone + 2 * 201,
        "{alone} alone, {among_many} among 200 files"
    );
}

/// A very long chain of constants ends as not determined, and never runs out of stack.
#[test]
fn a_very_long_chain_of_constants_ends() {
    let mut source = String::from("import OpenAI from \"openai\";\nconst openai = new OpenAI();\nconst S0 = { max_tokens: 5 };\n");
    for i in 1..3000 {
        source.push_str(&format!("const S{i} = {{ ...S{} }};\n", i - 1));
    }
    let calls = |level: usize| {
        format!("{source}export const ask = () => openai.chat.completions.create({{ model: \"gpt-4o\", messages: [], ...S{level} }});\n")
    };
    assert_eq!(one("src/ask.ts", &calls(20)), "set:3 / library / n/a");
    assert_eq!(one("src/ask.ts", &calls(2999)), "open / library / n/a");
}
