//! A function that gets the arguments and other objects, too. A field it reads and that no
//! description has may be one of the others, so it stays open, unless the description has one of
//! nearly the same name that nobody reads.

use super::compare_ecma::{compared, lines};

/// A tool that is told `DESCRIBED`. The function it uses for itself and for a part reads `READ`.
const SOURCE: &str = r#"
import { tool } from "ai";
import { z } from "zod";
export const berths = tool({
  description: "b",
  inputSchema: z.object({ port: z.string(), next: z.object({ port: z.string() }), DESCRIBED: z.string() }),
  execute: async (args) => find(args.port.trim(), cost(args), cost(args.next)),
});
function cost(ship) { return ship.READ.trim(); }
"#;

fn with(described: &str, read: &str) -> (Vec<String>, Vec<String>) {
    let source = SOURCE.replace("DESCRIBED", described).replace("READ", read);
    let found = compared(&[("src/tools.ts", &source)]);
    let open = found.not_compared.iter().map(|one| one.reason.clone());
    (lines(&found), open.collect())
}

#[test]
fn a_field_that_nobody_reads_beside_one_of_nearly_its_name_is_a_fault() {
    assert_eq!(with("berth_size", "berth_size").0, Vec::<String>::new());
    let (found, open) = with("berth_length", "berth_size");
    assert_eq!((found.len(), open.len()), (1, 0), "{found:?} {open:?}");
    assert!(found[0].contains("berth_size"), "{found:?}");
}

#[test]
fn a_field_of_another_name_may_be_one_of_the_other_object() {
    let (found, open) = with("season", "berth_size");
    assert!(found.is_empty(), "{found:?}");
    assert!(
        open.iter()
            .any(|one| one.contains("also gets other objects than the arguments")),
        "{open:?}"
    );
}

/// One tool hands on what the model wrote, another one what it found itself.
#[test]
fn a_function_that_one_tool_gives_its_own_values_reads_no_field_of_that_tool() {
    let source = r#"
import { tool } from "ai";
import { z } from "zod";
export const berth = tool({
  description: "b",
  inputSchema: z.object({ harbour: z.string(), berth: z.string() }),
  execute: async (args) => show({ harbour: args.harbour, berth: args.berth }),
});
export const ship = tool({
  description: "s",
  inputSchema: z.object({ harbour: z.string(), ship: z.string() }),
  execute: async (args) => {
    const found = await db.ships.find(args.ship.trim());
    return show({ harbour: args.harbour, berth: found.berth });
  },
});
async function show(asked) { return db.berths.find(asked.harbour.trim(), asked.berth.trim()); }
"#;
    let found = compared(&[("src/tools.ts", source)]);
    assert_eq!((found.agree, found.lines()), (2, vec![]));
}
