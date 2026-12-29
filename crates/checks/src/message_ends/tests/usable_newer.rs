//! Correct code that the parser takes for damaged.

use super::{repo, Seen};

const SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.emit(\"saved\", { id: 1 });\nio.on(\"connection\", (socket) => { socket.on(\"load\", () => 1); });\n";

fn page(code: &str, listen: &str) -> Seen {
    let page = format!("import {{ io }} from \"socket.io-client\";\n{code}\nconst socket = io();\nsocket.on(\"{listen}\", (m) => m.id);\nsocket.emit(\"load\");\n");
    repo(&[("server/app.ts", SERVER), ("web/Page.tsx", &page)])
}

/// With one of these in the file, a name in it could be anything.
#[test]
fn a_fault_beside_newer_code_is_certain() {
    for code in [
        "",
        "export const A = () => <b>Terms & Conditions</b>;",
        "export const A = () => (\n  <a href=\"x\">\n    Save &amp; close & more\n  </a>\n);",
        "export const A = () => <><i/> a & {b} & c</>;",
        "const a = (p: { x: import('./a').Item[] }) => p.x;",
        "export type * from './a';",
        "class A { \n  accessor x = 1;\n  static accessor y = 2;\n}",
    ] {
        let seen = page(code, "saved");
        assert_eq!(seen.differences(), Vec::<String>::new(), "{code}");
        assert_eq!(seen.notes(), Vec::<String>::new(), "{code}");
        let seen = page(code, "stored");
        assert_eq!(seen.differences().len(), 2, "{code}: {:?}", seen.notes());
        let lines = seen.found.lines(&seen.lists);
        let line = format!("web/Page.tsx:{}", code.matches('\n').count() + 4);
        assert!(
            lines.iter().any(|l| l.contains(&line)),
            "{code}: {lines:#?}"
        );
    }
}

/// These look like it and are something else.
#[test]
fn what_is_read_already_stays_as_it_is() {
    use crate::message_ends::readers::newer::readable;
    for code in [
        "type A = Array<B> & C;",
        "const a = (x: Map<string, B> & C) => <b/>;",
        "const a = x > b & c; const d = <b></b>;",
        "const load = () => import('./a').then((m) => m.default);",
        "const accessor = 1; f(accessor );",
        "const a = (b) => b & c < d; <b></b>",
    ] {
        assert_eq!(readable("web/Page.tsx", code), None, "{code}");
    }
}
