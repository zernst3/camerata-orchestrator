use super::*;

fn said(files: &[(&str, &str)]) -> Vec<String> {
    let own = |(p, t): &(&str, &str)| (p.to_string(), t.to_string());
    let files: Vec<(String, String)> = files.iter().map(own).collect();
    let found = Coverage.read(&files);
    let line = |n: &camerata_api_types::app_database::NotCovered| {
        format!(
            "{} ({}) {}:{}",
            n.what, n.places, n.first.path, n.first.line
        )
    };
    found.not_covered.iter().map(line).collect()
}

#[test]
fn a_package_that_builds_queries_is_said_once_with_its_files() {
    let found = said(&[
        (
            "src/a.ts",
            "import { x } from './x';\nimport { eq } from 'drizzle-orm';\n",
        ),
        ("src/b.ts", "const { and } = require(\"drizzle-orm\");"),
        (
            "src/schema.ts",
            "import { pgTable } from 'drizzle-orm/pg-core';",
        ),
        ("src/types.ts", "import type { SQL } from 'drizzle-orm';"),
        (
            "src/c.ts",
            "import { prisma } from './db';\nawait prisma.order.findMany({});",
        ),
    ]);
    assert_eq!(
        found,
        [
            "queries that `drizzle-orm` builds (2) src/a.ts:2",
            "queries that Prisma builds (1) src/c.ts:2",
        ]
    );
}

#[test]
fn a_request_to_the_address_is_said_and_a_comment_is_not() {
    let found = said(&[(
        "src/a.ts",
        "// GET /rest/v1/orders\nfetch(`${url}/rest/v1/orders?select=id`);",
    )]);
    assert_eq!(
        found,
        ["requests to the address of the database (1) src/a.ts:2"]
    );
}

#[test]
fn another_language_is_said_with_what_asks() {
    let found = said(&[
        (
            "api/a.py",
            "import os\nfrom sqlalchemy import select\nfrom sqlalchemy.orm import Session\n",
        ),
        ("api/b.go", "import (\n\t\"database/sql\"\n)"),
        ("api/c.py", "text = 'from sqlalchemy'\n"),
    ]);
    assert_eq!(
        found,
        [
            "queries in Python through sqlalchemy (1) api/a.py:2",
            "queries in Go through database/sql (1) api/b.go:2",
        ]
    );
}

#[test]
fn a_repository_that_asks_nothing_has_no_line() {
    assert_eq!(
        said(&[
            ("src/a.ts", "import { z } from 'zod';\nlist.update(1);"),
            ("node_modules/x/a.ts", "import { eq } from 'drizzle-orm';"),
            ("docs/a.md", "import { eq } from 'drizzle-orm';"),
        ]),
        Vec::<String>::new()
    );
}

#[test]
fn a_file_that_only_describes_tables_builds_no_query() {
    let schema = "import { relations, sql, type InferSelectModel } from 'drizzle-orm';";
    assert!(said(&[("src/schema.ts", schema)]).is_empty());
    let asks = "import { sql, eq } from 'drizzle-orm';";
    assert_eq!(said(&[("src/a.ts", asks)]).len(), 1);
}

#[test]
fn a_database_on_the_device_is_said() {
    let found = said(&[(
        "src/a.ts",
        "import * as SQLite from 'expo-sqlite';\nimport type { X } from 'expo-sqlite';",
    )]);
    assert_eq!(
        found,
        ["queries of `expo-sqlite` on the device (1) src/a.ts:1"]
    );
}
