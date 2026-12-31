//! Keys and names that stand elsewhere, calls that go in a circle, and files that are left out.

use super::compare_ecma::compared;
use super::{described, ends};

fn told(files: &[(&str, &str)]) -> (usize, usize, usize) {
    let found = compared(files);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

fn tool(body: &str) -> String {
    format!(
        r#"
import {{ createHash }} from "node:crypto";
import {{ tool }} from "ai";
import {{ z }} from "zod";
import {{ PORT }} from "./keys";
export const find = tool({{ description: "b", inputSchema: z.object({{ harbour: z.string() }}), execute: async (args) => {{ {body} }} }});
"#
    )
}

#[test]
fn a_key_with_a_name_of_its_own_is_taken_out_and_the_rest_is_known() {
    let with = |body: &str, keys: &str| told(&[("a.ts", &tool(body)), ("keys.ts", keys)]);
    let keys = "export const PORT = \"port\";\n";
    let body = "const { [PORT]: _port, ...rest } = args; return load(rest.harbour.trim());";
    let fault = body.replace("rest.harbour", "rest.haven");
    assert_eq!(with(body, keys), (1, 0, 0));
    assert_eq!(with(&fault, keys), (0, 1, 0));
    // Nobody shows which key that is.
    assert_eq!(
        with(&fault, "export const PORT = process.env.PORT;\n"),
        (0, 0, 1)
    );
}

#[test]
fn a_sum_of_the_arguments_takes_no_field_out() {
    let hash = "const key = createHash(\"sha256\").update(JSON.stringify(args)).digest(\"hex\");";
    let with = |body: &str| told(&[("a.ts", &tool(body)), ("keys.ts", "")]);
    assert_eq!(
        with(&format!("{hash} return load(key, args.harbour.trim());")),
        (1, 0, 0)
    );
    assert_eq!(
        with(&format!("{hash} return load(key, args.haven.trim());")),
        (0, 1, 0)
    );
    // Another object with an `update` may read them.
    let other = hash.replace("createHash(\"sha256\")", "store(\"sha256\")");
    assert_eq!(
        with(&format!("{other} return load(key, args.haven.trim());")).2,
        1
    );
}

#[test]
fn a_schema_of_a_package_whose_build_keeps_the_source_folder_is_found() {
    let app = r#"
import { tool } from "ai";
import { shipSchema } from "@acme/shared";
export const find = tool({ description: "b", inputSchema: shipSchema, execute: async (args) => load(args.haven.trim()) });
"#;
    let with = |entry: &str| {
        let manifest =
            format!(r#"{{"name":"@acme/shared","exports":{{".":{{"import":"{entry}"}}}}}}"#);
        told(&[
            ("package.json", r#"{"workspaces":["packages/*","web"]}"#),
            ("web/a.ts", app),
            ("packages/shared/package.json", &manifest),
            ("packages/shared/src/index.ts", "export * from \"./ships\";\n"),
            (
                "packages/shared/src/ships.ts",
                "import { z } from \"zod\";\nexport const shipSchema = z.object({ harbour: z.string() });\n",
            ),
        ])
    };
    assert_eq!(with("./dist/index.js"), (0, 1, 0));
    assert_eq!(with("./dist/src/index.js"), (0, 1, 0));
    assert_eq!(with("./dist/other/index.js"), (0, 0, 1));
}

#[test]
fn tests_with_a_runner_of_their_own_are_left_out() {
    let source = tool("return load(args.haven.trim());");
    for path in [
        "a.clienttest.ts",
        "a.servertest.tsx",
        "a.vitest.ts",
        "a.e2e-spec.ts",
    ] {
        assert_eq!(
            described(&ends(&[(path, &source)])),
            Vec::<String>::new(),
            "{path}"
        );
    }
    for path in ["a.latest.config.ts", "contest.ts", "a.tools.ts"] {
        let found = described(&ends(&[(path, &source)])).len();
        assert_eq!(found, 1, "{path}");
    }
}

#[test]
fn functions_that_call_one_another_end() {
    let ecma = r#"
import { client } from "./client";
export const tools = [{ name: "find_ship", description: "b", input_schema: { type: "object", properties: { harbour: { type: "string" } }, required: ["harbour"] } }];
export async function answer(messages) {
  const response = await client.messages.create({ messages, tools });
  for (const block of response.content) if (block.type === "tool_use") messages.push(await one(block, block.input));
}
async function one(call, args) { return call.retry ? other(call, args) : args.haven.trim(); }
async function other(call, args) { return call.last ? third(call, args) : one(call, args); }
async function third(call, args) { return one(call, args) ?? other(call, args); }
"#;
    let python = r#"
TOOLS = [{"name": "find_ship", "description": "b", "input_schema": {"type": "object", "properties": {"harbour": {"type": "string"}}, "required": ["harbour"]}}]
def answer(client, messages):
    response = client.messages.create(messages=messages, tools=TOOLS)
    for block in response.content:
        if block.type == "tool_use":
            messages.append(one(block, block.input))
def one(call, args):
    return other(call, args) if call.retry else args["haven"].strip()
def other(call, args):
    return third(call, args) if call.last else one(call, args)
def third(call, args):
    return one(call, args) or other(call, args)
"#;
    for (path, source) in [("a.ts", ecma), ("a.py", python)] {
        let (agree, certain, open) = told(&[(path, source)]);
        assert_eq!((agree, certain + open), (0, 1), "{path}");
    }
}
