//! Tools that are classes with a decorator, and the services a framework gives them.

use super::compare_ecma::{compared, lines};

fn tool(field: &str, more: &str) -> String {
    format!(
        r#"
import {{ z }} from "zod";
import {{ DefineTool }} from "./define";
import {{ Ships }} from "./ships";
const schema = z.strictObject({{ harbour: z.string() }});
@DefineTool({{ name: "find_ship", description: "b" }})
export class FindShip extends BaseTool {{
  readonly inputSchema = schema;
  constructor(private readonly ships: Ships) {{ super(); }}
  async execute({{ input, context: {{ port }} }}) {{
    {more}
    return {{ found: await this.ships.find({field}, port) }};
  }}
}}
"#
    )
}

const SHIPS: &str = r#"
export class Ships {
  constructor(private readonly db: Db) {}
  async find(query, port) { return this.db.load(port, query.harbour.trim()); }
}
"#;

fn told(tool: &str, ships: &str) -> (usize, usize, usize) {
    let found = compared(&[("find.ts", tool), ("ships.ts", ships)]);
    let open = found.not_compared.len();
    (found.agree, found.differences.len(), open)
}

#[test]
fn a_decorator_says_which_tool_a_class_is() {
    assert_eq!(told(&tool("input.harbour.trim()", ""), SHIPS), (1, 0, 0));
    assert_eq!(told(&tool("input.haven.trim()", ""), SHIPS), (0, 1, 0));
    // Without a name that is written there it is no tool that can be compared.
    let unnamed = tool("input.haven.trim()", "").replace("name: \"find_ship\"", "name: NAMES.find");
    assert_eq!(told(&unnamed, SHIPS).1, 0);
}

#[test]
fn code_that_takes_only_the_context_reads_no_field() {
    let source = tool("1", "").replace("{ input, context", "{ context");
    let found = compared(&[("find.ts", &source), ("ships.ts", SHIPS)]);
    assert_eq!(lines(&found), Vec::<String>::new());
    assert!(found.not_compared.is_empty(), "{found:#?}");
}

#[test]
fn the_type_of_a_field_says_which_service_a_framework_puts_there() {
    let whole = tool("input", "");
    assert_eq!(told(&whole, SHIPS), (1, 0, 0));
    let fault = SHIPS.replace("query.harbour", "query.haven");
    assert_eq!(told(&whole, &fault), (0, 1, 0));
    // A field with a type of its own is filled in the same way.
    let field = whole.replace(
        "constructor(private readonly ships: Ships) { super(); }",
        "@Inject() private readonly ships: Ships;",
    );
    assert_ne!(field, whole);
    assert_eq!(told(&field, &fault), (0, 1, 0));
}

#[test]
fn a_service_that_may_be_another_one_is_not_read() {
    let whole = tool("input", "");
    let fault = SHIPS.replace("query.harbour", "query.haven");
    let replaced = format!(
        "{fault}\nexport class Fleet extends Ships {{ async find(query) {{ return 1; }} }}\n"
    );
    assert_eq!(told(&whole, &replaced), (0, 0, 1));
    // One that keeps the function changes nothing.
    let kept = format!("{fault}\nexport class Fleet extends Ships {{ async drop() {{}} }}\n");
    assert_eq!(told(&whole, &kept), (0, 1, 0));
    // An interface names no class.
    let interface = "export interface Ships { find(query, port): Promise<unknown> }\n";
    assert_eq!(told(&whole, interface), (0, 0, 1));
}
