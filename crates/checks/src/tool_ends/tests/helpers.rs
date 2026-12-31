//! Functions of packages that make a tool from one object with its schema and its code.

use super::compare_ecma::{compared, lines};

const ZOD: &str = "z.object({ berth: z.string(), note: z.string().optional() })";
const JSON: &str = r#"{ type: "object", properties: { berth: { type: "string" }, note: { type: "string" } }, required: ["berth"] }"#;
const LIST: &str = r#"[{ name: "berth", type: "string", description: "b" }, { name: "note", type: "string", required: false }]"#;

/// Each with its package, its key for the schema, the schema, and its key for the code.
const HELPERS: [(&str, &str, &str, &str, &str); 9] = [
    (
        "@anthropic-ai/sdk/helpers/beta/zod",
        "betaZodTool",
        "inputSchema",
        ZOD,
        "run",
    ),
    (
        "@anthropic-ai/sdk/helpers/beta/json-schema.js",
        "betaTool",
        "inputSchema",
        JSON,
        "run",
    ),
    (
        "openai/helpers/zod",
        "zodFunction",
        "parameters",
        ZOD,
        "function",
    ),
    (
        "@strands-agents/sdk",
        "tool",
        "inputSchema",
        ZOD,
        "callback",
    ),
    (
        "@copilotkit/react-core/v2",
        "useFrontendTool",
        "parameters",
        ZOD,
        "handler",
    ),
    (
        "@copilotkit/runtime/v2",
        "defineTool",
        "parameters",
        ZOD,
        "execute",
    ),
    (
        "@copilotkit/react-core/v2",
        "useComponent",
        "parameters",
        ZOD,
        "render",
    ),
    (
        "@copilotkit/react-core",
        "useCopilotAction",
        "parameters",
        ZOD,
        "handler",
    ),
    (
        "@copilotkit/react-core",
        "useCopilotAction",
        "parameters",
        LIST,
        "handler",
    ),
];

/// What is reported, how many are open, and how many agree.
fn told(helper: (&str, &str, &str, &str, &str), code: &str) -> (Vec<String>, usize, usize) {
    let (package, name, schema, fields, key) = helper;
    let source = format!(
        "import {{ {name} }} from \"{package}\";\nimport {{ z }} from \"zod\";\nexport const book = {name}({{ name: \"book_berth\", description: \"d\", {schema}: {fields}, {key}: {code} }});\n"
    );
    let found = compared(&[("a.tsx", &source)]);
    (lines(&found), found.not_compared.len(), found.agree)
}

#[test]
fn the_fields_are_held_against_the_code_in_the_same_object() {
    for helper in HELPERS {
        for (right, wrong) in [
            (
                "async ({ berth, note }) => reserve(berth.trim(), note ?? \"\")",
                "async ({ quay, note }) => reserve(quay.trim(), note ?? \"\")",
            ),
            (
                "async (input) => reserve(input.berth.trim(), input.note?.trim())",
                "async (input) => reserve(input.quay.trim(), input.note?.trim())",
            ),
        ] {
            assert_eq!(told(helper, right), (vec![], 0, 1), "{helper:?} {right}");
            let (found, open, agree) = told(helper, wrong);
            assert_eq!((found.len(), open, agree), (1, 0, 0), "{helper:?} {wrong}");
            assert!(found[0].contains("book_berth needs quay"), "{found:?}");
        }
    }
}

/// A list of fields says of each whether the model may leave it out. Without a word it may not.
#[test]
fn a_field_of_a_list_may_be_left_out_only_when_it_says_so() {
    let list = HELPERS[8];
    let (found, ..) = told(
        list,
        "async ({ berth, note }) => reserve(berth.trim(), note.trim())",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("note"), "{found:?}");
    let more = r#"[...SHARED, { name: "berth", type: "string" }]"#;
    let open = (list.0, list.1, list.2, more, list.4);
    let wrong = "async ({ berth, quay }) => reserve(berth.trim(), quay.trim())";
    let (found, open, _) = told(open, wrong);
    assert_eq!((found.len(), open), (0, 1));
}

#[test]
fn a_part_of_the_page_that_answers_gets_them_under_a_key() {
    let hook = (
        "@copilotkit/react-core/v2",
        "useHumanInTheLoop",
        "parameters",
        ZOD,
        "render",
    );
    let right = "({ args, status, respond }) => <Card berth={args.berth.trim()} status={status} onOk={respond} />";
    assert_eq!(told(hook, right), (vec![], 0, 1));
    let (found, open, _) = told(hook, &right.replace("args.berth", "args.quay"));
    assert_eq!((found.len(), open), (1, 0), "{found:?}");
}

/// The page gives such a part more than the arguments, and none of it is a field.
#[test]
fn what_else_such_a_part_gets_is_no_field() {
    let hook = |schema, code: &str| {
        let package = "@copilotkit/react-core/v2";
        told(
            (package, "useHumanInTheLoop", "parameters", schema, "render"),
            code,
        )
    };
    let none = "z.object({})";
    let without = "({ status, respond, result }) => <Card done={status.length} text={result.trim()} onOk={() => respond(1)} />";
    assert_eq!(hook(none, without), (vec![], 0, 1));
    assert_eq!(hook(ZOD, without).0, Vec::<String>::new());
    // Handed on whole, they may be read where nobody sees it.
    for on in [
        "(props) => <Card {...props} />",
        "(props) => show(props)",
        "({ args }) => <Card {...args} />",
    ] {
        let (found, open, agree) = hook(ZOD, on);
        assert_eq!((found.len(), open, agree), (0, 1, 0), "{on}");
    }
}

#[test]
fn code_that_is_not_shown_leaves_it_open() {
    for helper in HELPERS {
        let (found, open, agree) = told(helper, "elsewhere.book");
        assert_eq!((found.len(), open, agree), (0, 1, 0), "{helper:?}");
    }
}

#[test]
fn a_tool_with_a_page_of_its_own_is_registered_behind_its_server() {
    let app = |field: &str| {
        let source = format!(
            "import {{ registerAppTool }} from \"@modelcontextprotocol/ext-apps/server\";\nimport {{ z }} from \"zod\";\nexport function serve(server: any) {{ registerAppTool(server, \"book_berth\", {{ description: \"d\", inputSchema: {{ berth: z.string() }} }}, async ({{ {field} }}) => reserve({field}.trim())); }}\n"
        );
        let found = compared(&[("a.ts", &source)]);
        (
            found.differences.len(),
            found.not_compared.len(),
            found.agree,
        )
    };
    assert_eq!(app("berth"), (0, 0, 1));
    assert_eq!(app("quay"), (1, 0, 0));
}

/// What stays out is said, and a file that makes no tool with the package is not named.
#[test]
fn a_form_that_is_not_read_is_named() {
    let named = |source: &str| compared(&[("a.ts", source)]).not_read.len();
    for source in [
        "import { toolDefinition } from \"@tanstack/ai\";\nexport const x = toolDefinition({ name: \"a\", inputSchema: S }).server(run);",
        "import { makeAssistantTool } from \"@assistant-ui/react\";\nexport const x = makeAssistantTool({ toolName: \"a\", parameters: S, execute });",
        "import { useRenderTool } from \"@copilotkit/react-core/v2\";\nexport const x = useRenderTool({ name: \"a\", render });",
    ] {
        assert_eq!(named(source), 1, "{source}");
    }
    let other = "import { useCopilotChat } from \"@copilotkit/react-core\";\nexport const tools = useCopilotChat();";
    assert_eq!(named(other), 0);
}
