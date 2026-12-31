//! Objects of one form in two places: in one the arguments are a text, in the other an object.

use super::compare_ecma::compared;

const TEXT: &str = r#"
export async function relay(reply) {
  for (const item of reply.output) if (item.type === "function_call") send({ params: { name: item.name, arguments: item.arguments } });
}
const send = (sent) => post(sent.params.name, sent.params.arguments);
"#;

fn told(reads: &str) -> Vec<String> {
    let source = format!(
        r#"
import {{ relay }} from "./relay";
const tides = {{ name: "tides", description: "d", inputSchema: {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }}, async run(args) {{ return look({reads}); }} }};
const winds = {{ name: "winds", description: "d", inputSchema: {{ type: "object", properties: {{ port: {{ type: "string" }} }}, required: ["port"] }}, async run(args) {{ return look(args.port); }} }};
const all = [tides, winds];
async function call(rpc) {{
  const name = rpc.params.name;
  const tool = all.find((one) => one.name === name);
  if (!tool) return {{ status: 200 }};
  const args = rpc.params.arguments && typeof rpc.params.arguments === "object" ? rpc.params.arguments : {{}};
  return tool.run(args);
}}
export async function answer(request) {{
  const rpc = await request.json();
  if (rpc.method === "tools/list") return {{ tools: all.map((one) => ({{ name: one.name, description: one.description, inputSchema: one.inputSchema }})) }};
  if (rpc.method === "tools/call") return call(rpc);
  return relay(rpc);
}}
"#
    );
    compared(&[("a.ts", &source), ("relay.ts", TEXT)]).lines()
}

#[test]
fn code_that_reads_described_fields_gets_an_object() {
    assert_eq!(told("args.port"), [""; 0]);
}
