//! Nothing, one, very many, damaged and missing files, and code written to break the reader.

use super::*;

const PAGE: &str = "import { db } from '@/lib/db';\nexport default async function Page() {\n  return <p>{(await db.invoice.findMany()).length}</p>;\n}\n";

#[test]
fn nothing_to_read_gives_nothing() {
    assert!(inspect(&[]).is_empty());
    assert!(inspect(&[("app/page.tsx".into(), String::new())]).is_empty());
    assert!(inspect(&[("package.json".into(), String::new())]).is_empty());
    assert_silent(&[("app/page.tsx", "")]);
    // Another framework with a folder called `app` and a file called `middleware.ts`.
    let express = [
        ("package.json", "{ \"dependencies\": { \"express\": \"5.0.0\" } }"),
        ("middleware.ts", "import { getUser } from './user';\nexport function middleware(req, res, next) { if (!getUser(req)) return res.redirect('/login'); next(); }\n"),
        DB,
        ("app/admin/page.tsx", PAGE),
    ];
    assert_silent(&express);
    // None of these reads as "checked and clean".
    for files in [Vec::new(), repo(&express)] {
        assert!(NextAccessChecker.config_unsatisfied_for(&RepoView {
            spec: "acme/app",
            files: &files
        }));
    }
    let next = repo(&[DB]);
    assert!(!NextAccessChecker.config_unsatisfied_for(&RepoView {
        spec: "acme/app",
        files: &next
    }));
}

#[test]
fn a_damaged_gate_and_a_damaged_page_are_said() {
    let cut = &PROXY.1[..PROXY.1.find("return NextResponse.next").unwrap()];
    let rows = run(&[AUTH, DB, ("proxy.ts", cut), ("app/invoices/page.tsx", PAGE)]);
    assert!(!rows.is_empty(), "a damaged gate is not silence");
    let half = "import { db } from '@/lib/db';\nexport default async function Page( {\n  const = await db.invoice.findMany(;\n";
    let rows = run(&[AUTH, DB, PROXY, ("app/invoices/page.tsx", half)]);
    assert!(!rows.is_empty(), "a damaged page is not silence");
}

#[test]
fn a_gate_that_cannot_be_followed_is_said() {
    let gate = "import { guard } from '@acme/edge';\nexport const proxy = guard;\n";
    assert_not_determined(
        &[
            AUTH,
            DB,
            ("proxy.ts", gate),
            ("app/invoices/page.tsx", PAGE),
        ],
        "`guard` from `@acme/edge`",
    );
    // A matcher that is worked out while the app is built.
    let gate = PROXY.1.replace(
        "matcher: ['/((?!_next/static|_next/image|favicon.ico).*)']",
        "matcher: [...paths]",
    );
    assert_not_determined(
        &[
            AUTH,
            DB,
            ("proxy.ts", &gate),
            ("app/invoices/page.tsx", PAGE),
        ],
        "whether the proxy runs for it",
    );
}

#[test]
fn a_data_file_that_is_missing_is_said() {
    let page = "import { listInvoices } from '@/lib/invoices';\nexport default async function Page() {\n  return <p>{(await listInvoices()).length}</p>;\n}\n";
    assert_not_determined(
        &[AUTH, PROXY, ("app/invoices/page.tsx", page)],
        "it calls `listInvoices` from `@/lib/invoices`, and that code is not in what was inspected",
    );
}

#[test]
fn a_damaged_manifest_still_says_next() {
    let files = [
        (
            "package.json",
            "{ \"dependencies\": { \"next\": \"16.0.0\", ",
        ),
        AUTH,
        DB,
        PROXY,
        ("app/invoices/page.tsx", PAGE),
    ];
    assert_fault(&files, "app/invoices/page.tsx:3");
}

#[test]
fn tests_and_generated_code_are_no_places() {
    assert_silent(&[
        AUTH,
        DB,
        PROXY,
        ("app/invoices/page.test.tsx", PAGE),
        ("app/__tests__/page.tsx", PAGE),
        (".next/server/app/invoices/page.js", PAGE),
        ("node_modules/x/app/invoices/page.tsx", PAGE),
    ]);
}

#[test]
fn functions_that_call_each_other_in_a_circle_end() {
    let lib = "import { db } from '@/lib/db';\nexport async function a(n) { return n ? b(n - 1) : db.invoice.findMany(); }\nexport async function b(n) { return a(n); }\nexport function c() { return c(); }\n";
    let page = "import { a, c } from '@/lib/loop';\nexport default async function Page() {\n  c();\n  return <p>{(await a(3)).length}</p>;\n}\n";
    assert_fault(
        &[
            AUTH,
            DB,
            PROXY,
            ("lib/loop.ts", lib),
            ("app/invoices/page.tsx", page),
        ],
        "app/invoices/page.tsx:4",
    );
    let back = [
        AUTH,
        PROXY,
        ("lib/x.ts", "export * from './y';\n"),
        ("lib/y.ts", "export * from './x';\nexport { z } from './x';\n"),
        ("app/invoices/page.tsx", "import { z } from '@/lib/x';\nexport default async function Page() {\n  return <p>{await z()}</p>;\n}\n"),
    ];
    let _ = run(&back);
}

#[test]
fn hostile_text_does_not_break_the_reader() {
    let deep = format!(
        "export default function Page() {{ return {}1{}; }}\n",
        "(".repeat(3000),
        ")".repeat(3000)
    );
    let calls = format!(
        "export default function Page() {{ return a{}; }}\n",
        ".b()".repeat(3000)
    );
    for text in [
        deep.as_str(),
        calls.as_str(),
        "\u{0}\u{feff}export default 1",
        "export default async function Page() { `${`${`${x}`}`}` }",
        "\u{1F600}'use server';\u{1F600}",
        "export { default } from './page';\n",
    ] {
        let _ = run(&[AUTH, PROXY, ("app/x/page.tsx", text), ("proxy.js", text)]);
    }
}

#[test]
fn many_places_give_a_row_each_and_a_message_that_stays_short() {
    let mut files = vec![
        (AUTH.0.to_string(), AUTH.1.to_string()),
        (DB.0.to_string(), DB.1.to_string()),
        (PROXY.0.to_string(), PROXY.1.to_string()),
        ("package.json".to_string(), PACKAGE.to_string()),
    ];
    for i in 0..400 {
        files.push((format!("app/area{i}/page.tsx"), PAGE.to_string()));
        files.push((
            format!("app/lost{i}/page.tsx"),
            "import { load } from '@/lib/gone';\nexport default async function Page() {\n  return <p>{await load()}</p>;\n}\n".to_string(),
        ));
    }
    let rows = inspect(&files);
    assert_eq!(faults(&rows).len(), 400);
    assert!(rows.iter().all(|r| r.message.len() < 6000));
    assert!(rows[0].message.contains("374 more"), "{}", rows[0].message);
    let doubts = doubts(&rows);
    assert_eq!(doubts.len(), 1);
    assert!(
        doubts[0].contains("Not determined for 400 places"),
        "{}",
        doubts[0]
    );
    assert!(
        doubts[0].contains("375 more are not named here"),
        "{}",
        doubts[0]
    );
}

#[test]
fn a_large_app_is_read_in_a_bounded_time() {
    // 3,000 files whose helpers fan out to each other, the shape that grows fastest.
    let mut files = vec![
        (AUTH.0.to_string(), AUTH.1.to_string()),
        (DB.0.to_string(), DB.1.to_string()),
        (PROXY.0.to_string(), PROXY.1.to_string()),
        ("package.json".to_string(), PACKAGE.to_string()),
    ];
    for i in 0..1500 {
        let next: Vec<usize> = (1..=4).map(|k| (i * 4 + k) % 1500).collect();
        let imports: String = next
            .iter()
            .map(|n| format!("import {{ f{n} }} from './m{n}';\n"))
            .collect();
        let calls: String = next.iter().map(|n| format!("  await f{n}(x);\n")).collect();
        files.push((
            format!("lib/m{i}.ts"),
            format!("{imports}import {{ db }} from './db';\nexport async function f{i}(x) {{\n{calls}  return db.invoice.findMany();\n}}\n"),
        ));
        files.push((
            format!("app/p{i}/page.tsx"),
            format!("import {{ f{i} }} from '@/lib/m{i}';\nexport default async function Page() {{\n  return <p>{{(await f{i}(1)).length}}</p>;\n}}\n"),
        ));
    }
    let start = std::time::Instant::now();
    let rows = inspect(&files);
    assert!(!rows.is_empty());
    let took = start.elapsed();
    assert!(took.as_secs() < 60, "took {took:?}");
}

#[test]
fn it_runs_for_the_inspection_and_not_while_code_is_written() {
    assert!(!NextAccessChecker.runs_at_write_time());
    assert!(!NextAccessChecker.advisory_coexisting());
    assert_eq!(app_named_in("Some other text"), None);
}

#[test]
fn no_text_says_scan_or_has_a_dash_or_a_serial_comma() {
    let mut texts: Vec<String> = Vec::new();
    for gate in [PROXY, MIDDLEWARE] {
        let rows = run(&[AUTH, DB, gate, ("app/dashboard/page.tsx", PAGE), ("app/admin/a/page.tsx", PAGE), ("app/admin/b/page.tsx", PAGE), ("app/dashboard/x/page.tsx", "import { load } from '@/lib/gone';\nexport default async function Page() {\n  return <p>{await load()}</p>;\n}\n")]);
        assert!(rows.len() >= 4, "{rows:#?}");
        texts.extend(rows.into_iter().map(|r| r.message));
    }
    for t in texts {
        assert!(
            !t.contains('\u{2014}')
                && !t.contains('\u{2013}')
                && !t.contains(", and `")
                && !t.contains(", or "),
            "{t}"
        );
        assert!(!t.to_lowercase().contains("scan"), "{t}");
    }
}

/// A value that is built up from itself, once in a loop and once through many filters.
#[test]
fn a_value_made_from_itself_ends() {
    let filters: String = (0..40)
        .map(|i| format!("  where = withFilter(where, searchParams.f{i});\n"))
        .collect();
    let handler = |check: &str| {
        format!(
            "import {{ db }} from '@/lib/db';\nimport {{ auth }} from '@/auth';\nfunction withFilter(where, value) {{\n  return value ? {{ ...where, value }} : where;\n}}\nexport async function GET(request) {{\n  let where = {{}};\n  let cursor = null;\n  const searchParams = Object.fromEntries(new URL(request.url).searchParams);\n{check}{filters}  do {{\n    cursor = await db.invoice.findFirst({{ where, cursor }});\n  }} while (cursor);\n  return Response.json(await db.invoice.findMany({{ where }}));\n}}\n"
        )
    };
    let faulty = handler("");
    let rows = run(&[AUTH, PROXY, DB, ("app/api/invoices/route.ts", &faulty)]);
    assert_eq!(faults(&rows).len(), 1, "{rows:#?}");
    // The person goes in first and stays in through every step.
    let correct =
        handler("  const session = await auth();\n  where = withFilter(where, session.user.id);\n");
    assert_silent(&[AUTH, PROXY, DB, ("app/api/invoices/route.ts", &correct)]);
}

/// Functions that all call each other are answered once and not once for every way through them.
#[test]
fn functions_that_all_call_each_other_end_soon() {
    let count = 24;
    let mut lib = String::from("import { db } from '@/lib/db';\nimport { auth } from '@/auth';\n");
    for i in 0..count {
        lib.push_str(&format!("export async function step{i}(id) {{\n"));
        for j in 0..count {
            if i != j {
                lib.push_str(&format!("  if (!(await step{j}(id))) return null;\n"));
            }
        }
        lib.push_str("  return db.invoice.findUnique({ where: { id } });\n}\n");
    }
    let page = "import { step0 } from '@/lib/steps';\nexport default async function Page({ params }) {\n  return <p>{(await step0((await params).id)).total}</p>;\n}\n";
    let app = [
        AUTH,
        PROXY,
        DB,
        ("lib/steps.ts", lib.as_str()),
        ("app/invoices/[id]/page.tsx", page),
    ];
    let started = std::time::Instant::now();
    assert_fault(&app, "app/invoices/[id]/page.tsx:3");
    // The check at the far end of the circle is found from everywhere.
    let last = format!("export async function step{}(id) {{\n", count - 1);
    let checked = lib.replace(
        &last,
        &format!("{last}  if (!(await auth())) throw new Error('signed out');\n"),
    );
    assert_silent(&with(&app, "lib/steps.ts", &checked));
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
