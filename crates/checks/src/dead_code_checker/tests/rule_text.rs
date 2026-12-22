//! The files the text of ARCH-DEAD-CODE-1 names as correct although nothing imports them, and
//! the near misses that stay a fault.

use super::*;

const PACKAGE: (&str, &str) = ("package.json", r#"{"private":true}"#);
const APP: (&str, &str) = ("src/app.ts", "export {};\n");

fn silent(path: &str, content: &str) {
    let vs = run(&files(vec![PACKAGE, APP, (path, content)]));
    assert!(vs.is_empty(), "{path}: {vs:#?}");
}

fn flags(path: &str, content: &str) {
    let vs = run(&files(vec![PACKAGE, APP, (path, content)]));
    assert_eq!(vs.len(), 1, "{path}");
}

// ── files copied in from a library ─────────────────────────────────────────

#[test]
fn ready_made_components_copied_into_the_project_are_correct() {
    for path in [
        "src/components/ui/hover-card.tsx",
        "components/ui/hover-card.tsx",
        "apps/web/src/components/ui/charts/hover-card.tsx",
    ] {
        silent(path, "export const HoverCard = () => null;\n");
    }
    // A project's own component beside that folder is not one of them.
    flags(
        "src/components/hover-card.tsx",
        "export const HoverCard = () => null;\n",
    );
}

// ── a comment that says how the file is loaded or why it is kept ───────────

#[test]
fn any_comment_that_says_how_the_file_is_loaded_or_why_it_is_kept_will_do() {
    for (path, head) in [
        (
            "src/hover.ts",
            "// Loaded by the host app under its file name.\n",
        ),
        (
            "src/hover.ts",
            "/**\n * Kept for customers on the old contract.\n */\n",
        ),
        (
            "src/hover.ts",
            "/* Do not delete: the kiosk image starts it. */\n",
        ),
        (
            "src/hover.ts",
            "'use client';\n\n// Injected into the page by the support widget\n",
        ),
        ("src/hover.ts", "// Run with: npx tsx src/hover.ts\n"),
        (
            "app/hover.py",
            "# started by the nightly job on the queue host\n",
        ),
        (
            "app/hover.py",
            "\"\"\"Backfill of the orders.\n\nUsage: python -m app.hover\n\"\"\"\n",
        ),
        ("app/hover.py", "\"\"\"Imported by the deploy tool.\"\"\"\n"),
    ] {
        silent(path, &format!("{head}\nx = 1\n"));
    }
}

#[test]
fn a_comment_that_gives_no_reason_and_text_in_the_code_do_not_keep_a_file() {
    for (path, content) in [
        (
            "src/hover.ts",
            "// Formats the hover label of an order.\nexport const x = 1;\n",
        ),
        ("src/hover.ts", "// keep-file:\nexport const x = 1;\n"),
        (
            "src/hover.ts",
            "// TODO: is this still used?\nexport const x = 1;\n",
        ),
        ("src/hover.ts", "export const x = 'loaded by the host';\n"),
        (
            "src/hover.ts",
            "const a = 1;\nexport const x = a; // run by the host\n",
        ),
        ("app/hover.py", "x = 'started by the job'\n"),
        (
            "app/hover.py",
            "\"\"\"Labels.\"\"\"\nx = 'started by the job'\n",
        ),
        // No longer in use, and the comment says so.
        (
            "src/hover.ts",
            "// No longer loaded by the host app.\nexport const x = 1;\n",
        ),
        (
            "src/hover.ts",
            "// This is not used by anything.\nexport const x = 1;\n",
        ),
    ] {
        flags(path, content);
    }
}

// ── files a tool finds by name or place, and scripts run by hand ───────────

#[test]
fn scripts_and_examples_are_correct_at_any_depth() {
    for path in [
        "src/scripts/backfill-orders.ts",
        "backend/scripts/backfill_orders.py",
        "backend/examples/hover_label.py",
    ] {
        silent(path, "x = 1\n");
    }
}

#[test]
fn a_supabase_edge_function_is_loaded_by_the_platform_at_any_depth() {
    silent(
        "backend/supabase/functions/hover-label/index.ts",
        "Deno.serve(() => new Response('ok'));\n",
    );
}

#[test]
fn a_database_table_that_a_migration_tool_reads_is_correct() {
    for (path, content) in [
        (
            "src/persistence/refunds.ts",
            "import { pgTable, text } from 'drizzle-orm/pg-core';\nexport const refunds = pgTable('refunds', { id: text('id') });\n",
        ),
        (
            "src/persistence/refunds.ts",
            "import { Entity } from 'typeorm';\n@Entity('refunds')\nexport class Refund {}\n",
        ),
        (
            "app/persistence/refunds.py",
            "class Refund(Base):\n    __tablename__ = 'refunds'\n",
        ),
    ] {
        silent(path, content);
    }
    // A file that only talks about tables defines none.
    flags(
        "src/persistence/refunds.ts",
        "// builds the pgTable name\nexport const refunds = 1;\n",
    );
}

#[test]
fn a_task_module_that_a_worker_discovers_is_correct() {
    for content in [
        "from celery import shared_task\n\n@shared_task\ndef send(): ...\n",
        "from .worker import app\n\n@app.task(bind=True)\ndef send(self): ...\n",
        "import dramatiq\n\n@dramatiq.actor\ndef send(): ...\n",
    ] {
        silent("app/billing/reminders.py", content);
    }
    flags(
        "app/billing/reminders.py",
        "def send():\n    task = 1\n    return task\n",
    );
}

#[test]
fn helpers_and_mocks_for_tests_are_correct() {
    for path in [
        "src/mocks/hover.ts",
        "src/testing/hover.ts",
        "src/test-utils/hover.ts",
        "src/orders/hover.mock.ts",
        "src/orders/hover.fixture.ts",
    ] {
        silent(path, "export const hover = 1;\n");
    }
}

#[test]
fn every_special_file_of_the_next_app_router_is_loaded_by_the_framework() {
    for stem in ["forbidden", "unauthorized", "global-not-found"] {
        let path = format!("app/{stem}.tsx");
        let f = files(vec![
            (
                "package.json",
                r#"{"private":true,"dependencies":{"next":"15"}}"#,
            ),
            (&path, "export default function X() { return null; }\n"),
        ]);
        assert_silent(&f);
    }
}

#[test]
fn folders_a_framework_reads_by_itself_are_correct() {
    for (dependency, path) in [
        ("@fastify/autoload", "src/plugins/hover.ts"),
        ("@fastify/autoload", "src/routes/orders/hover.ts"),
        ("@trigger.dev/sdk", "src/trigger/hover.ts"),
        ("@strapi/strapi", "src/api/order/content-types/hover.ts"),
        ("@solidjs/start", "src/routes/hover.tsx"),
        ("@medusajs/medusa", "src/subscribers/hover.ts"),
    ] {
        let manifest = format!(r#"{{"private":true,"dependencies":{{"{dependency}":"1"}}}}"#);
        let f = files(vec![
            ("package.json", &manifest),
            APP,
            (path, "export default 1;\n"),
        ]);
        let vs = run(&f);
        assert!(vs.is_empty(), "{dependency}: {vs:#?}");
        // Without the framework the same file is ordinary code.
        flags(path, "export default 1;\n");
    }
}

#[test]
fn a_streamlit_page_is_loaded_by_its_place() {
    let f = files(vec![
        ("requirements.txt", "streamlit==1.40\n"),
        (
            "app/home.py",
            "import streamlit as st\nif __name__ == '__main__':\n    st.write(1)\n",
        ),
        (
            "app/pages/1_Overview.py",
            "import streamlit as st\nst.title('x')\n",
        ),
    ]);
    assert_silent(&f);
    flags("app/pages/overview_helper.py", "x = 1\n");
}

// ── files that only import each other are one problem ──────────────────────

#[test]
fn files_that_only_import_each_other_are_one_finding() {
    let f = files(vec![
        PACKAGE,
        APP,
        ("src/legacy.ts", "import './legacy-helper';\n"),
        ("src/legacy-helper.ts", "import './legacy-rows';\n"),
        ("src/legacy-rows.ts", "export const h = 1;\n"),
        ("src/other-orphan.ts", "export const o = 1;\n"),
    ]);
    let vs = run(&f);
    let got: Vec<&str> = vs.iter().map(|v| v.file.as_str()).collect();
    assert_eq!(got, ["src/legacy.ts", "src/other-orphan.ts"], "{vs:#?}");
    for path in [
        "src/legacy.ts",
        "src/legacy-helper.ts",
        "src/legacy-rows.ts",
    ] {
        assert!(vs[0].message.contains(path), "{path}: {}", vs[0].message);
    }
}

#[test]
fn an_unused_file_and_the_unused_folder_it_imports_are_one_finding() {
    let f = files(vec![
        PACKAGE,
        APP,
        (
            "src/legacy.ts",
            "import './old/alpha';\nimport './old/beta';\n",
        ),
        ("src/old/alpha.ts", "export const a = 1;\n"),
        ("src/old/beta.ts", "export const b = 1;\n"),
    ]);
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].file, "src/legacy.ts");
    assert!(vs[0].message.contains("`src/old/`"), "{}", vs[0].message);
}

#[test]
fn two_unused_folders_that_import_each_other_are_one_finding() {
    let f = files(vec![
        PACKAGE,
        APP,
        ("src/old/alpha.ts", "import '../older/gamma';\n"),
        ("src/old/beta.ts", "export const b = 1;\n"),
        ("src/older/gamma.ts", "import '../old/beta';\n"),
        ("src/older/delta.ts", "export const d = 1;\n"),
    ]);
    let vs = run(&f);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    for dir in ["`src/old/`", "`src/older/`"] {
        assert!(vs[0].message.contains(dir), "{}", vs[0].message);
    }
}

#[test]
fn the_message_accepts_any_comment_as_the_reason() {
    let vs = run(&files(vec![PACKAGE, APP, ("src/hover.ts", "x = 1\n")]));
    assert!(
        vs[0]
            .message
            .contains("in a comment at the top of the file"),
        "{}",
        vs[0].message
    );
}
