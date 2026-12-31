//! A large file that wasn't given hides an end only when it may hold code.

use super::*;
use crate::message_ends::compare;

const SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server();\nio.on(\"connection\", (s) => {\n  s.on(\"order:join\", () => {});\n});\n";
const PAGE: &str =
    "import { io } from \"socket.io-client\";\nconst s = io();\ns.emit(\"order:enter\");\n";

fn differences(left_out: &str) -> usize {
    let files = [("server/io.ts", SERVER), ("web/a.ts", PAGE)];
    let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
    let not_given = [(left_out.to_string(), "it is too large to read".to_string())];
    let lists = read(&[Source {
        spec: "acme/shop",
        files: &files,
        not_given: &not_given,
    }]);
    compare::compare(&lists).differences.len()
}

#[test]
fn a_large_table_hides_no_end() {
    for path in [
        "examples/flights.parquet",
        "data/towns.csv",
        "web/towns.geojson",
        "web/all.css",
        "package-lock.json",
        "yarn.lock",
        "web/pnpm-lock.yaml",
    ] {
        assert!(differences(path) > 0, "{path}");
    }
}

#[test]
fn a_large_file_that_may_hold_code_still_does() {
    for path in [
        "web/big.ts",
        "server/all.py",
        "config/events.json",
        "config/jobs.yaml",
        "web/plan.svg",
        "notes",
        "server/orders.unknown",
    ] {
        assert_eq!(differences(path), 0, "{path}");
    }
}
