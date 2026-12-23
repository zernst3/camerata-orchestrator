//! Imports that ARCH-NO-CROSS-BOUNDARY-IMPORTS-1, ARCH-STRICT-LAYERING-1 and ARCH-API-DTOS-1 call
//! correct are quiet, an unclear statement is held, and a forbidden import is still a defect.

use super::*;

const LAYERS: &str = "version = 1\n[layers]\nhandlers = [\"src/routes/**\"]\n\
    repositories = [\"src/repositories/**\"]\ndomain = [\"src/domain/**\"]\n";

fn rows(config: Option<&str>, sources: &[(&str, &str)]) -> Vec<(String, String, ViolationGrade)> {
    let mut files: Vec<(String, String)> = sources
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    files.extend(config.map(|c| (ARCHITECTURE_CONFIG_PATH.to_string(), c.to_string())));
    ImportBoundaryChecker
        .check(&RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        })
        .into_iter()
        .map(|v| (v.rule_id, v.file, v.grade))
        .collect()
}

const REPO: (&str, &str) = ("src/repositories/orders.ts", "export class Orders {}\n");
const IMPORTS_REPO: &str = "import { Orders } from '../repositories/orders';\n";

#[test]
fn a_repo_that_states_no_boundary_is_quiet_however_its_folders_are_named() {
    // An "upward" import: a repository that imports a controller.
    let sources = [
        (
            "src/repositories/orders.ts",
            "import { Ctx } from '../controllers/orders';\n",
        ),
        ("src/controllers/orders.ts", "export class Ctx {}\n"),
    ];
    assert_eq!(rows(None, &sources), vec![]);
    // Layers with no word on imports state no boundary either.
    let sources = [("src/routes/orders.ts", IMPORTS_REPO), REPO];
    assert_eq!(rows(Some(LAYERS), &sources), vec![]);
}

#[test]
fn an_import_inside_one_layer_crosses_no_boundary() {
    let config = format!("{LAYERS}[imports]\nhandlers = []\nrepositories = []\ndomain = []\n");
    let sources = [
        (
            "src/repositories/items.ts",
            "import { Orders } from './orders';\n",
        ),
        REPO,
    ];
    assert_eq!(rows(Some(&config), &sources), vec![]);
}

#[test]
fn tests_and_the_file_that_puts_the_app_together_are_quiet_unless_named() {
    let config = format!("{LAYERS}[imports]\nhandlers = [\"domain\"]\n");
    let sources = [("src/routes/orders.test.ts", IMPORTS_REPO), REPO];
    assert_eq!(rows(Some(&config), &sources), vec![]);

    let whole_tree = "version = 1\n[layers]\nweb = [\"src/*.ts\"]\n\
        repositories = [\"src/repositories/**\"]\n[imports]\nweb = []\n";
    let main = (
        "src/main.ts",
        "import { Orders } from './repositories/orders';\n",
    );
    assert_eq!(rows(Some(whole_tree), &[main, REPO]), vec![]);

    // Hostile to the exemption: the map names the file, or it only sounds like one.
    let named = whole_tree.replace("src/*.ts", "src/main.ts");
    assert_eq!(rows(Some(&named), &[main, REPO]).len(), 1);
    let page = ("src/maintenance.ts", main.1);
    assert_eq!(rows(Some(whole_tree), &[page, REPO]).len(), 1);
}

#[test]
fn a_layer_the_map_says_nothing_about_is_held() {
    let config = format!("{LAYERS}[imports]\nrepositories = [\"domain\"]\n");
    let sources = [("src/routes/orders.ts", IMPORTS_REPO), REPO];
    assert_eq!(
        rows(Some(&config), &sources),
        vec![(
            RULE_NO_CROSS_BOUNDARY_IMPORTS.to_string(),
            "src/routes/orders.ts".to_string(),
            ViolationGrade::Review
        )]
    );
}

#[test]
fn a_forbidden_import_is_still_a_defect() {
    let config = format!("{LAYERS}[imports]\nhandlers = [\"domain\"]\n");
    let sources = [("src/routes/orders.ts", IMPORTS_REPO), REPO];
    assert_eq!(
        rows(Some(&config), &sources),
        vec![(
            RULE_NO_CROSS_BOUNDARY_IMPORTS.to_string(),
            "src/routes/orders.ts".to_string(),
            ViolationGrade::Defect
        )]
    );
}

/// "A handler that maps has to import both types, so that import is correct."
#[test]
fn a_handler_may_import_the_apps_own_types() {
    let config = format!(
        "{LAYERS}[imports]\nhandlers = [\"domain\"]\n[dtos]\ndomain_types = [\"src/domain/**\"]\n\
         controllers = [\"src/routes/**\"]\n"
    );
    let sources = [
        (
            "src/routes/orders.ts",
            "import { Order } from '../domain/order';\n",
        ),
        ("src/domain/order.ts", "export class Order {}\n"),
    ];
    assert_eq!(rows(Some(&config), &sources), vec![]);
}

#[test]
fn a_database_client_import_is_held_once_and_a_type_or_a_script_is_quiet() {
    let config = format!(
        "{LAYERS}scripts = [\"scripts/**\"]\n[imports]\nhandlers = [\"domain\"]\n[db]\n\
         handles = [\"prisma\"]\nallowed_in = [\"repositories\"]\n"
    );
    let import = "import { PrismaClient } from '@prisma/client';\n";
    for (path, content) in [
        (
            "src/routes/a.ts",
            "import type { Order } from '@prisma/client';\n".to_string(),
        ),
        ("src/routes/a.test.ts", import.to_string()),
        ("scripts/backfill.ts", import.to_string()),
        ("src/routes/panel.tsx", format!("'use client';\n{import}")),
    ] {
        assert_eq!(rows(Some(&config), &[(path, &content)]), vec![], "{path}");
    }
    let twice = format!("{import}import {{ Prisma }} from '@prisma/client';\n");
    assert_eq!(
        rows(Some(&config), &[("src/routes/a.ts", &twice)]),
        vec![(
            RULE_STRICT_LAYERING.to_string(),
            "src/routes/a.ts".to_string(),
            ViolationGrade::Review
        )]
    );
}
