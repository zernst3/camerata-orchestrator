//! The code inside pages and components.

use super::{compared, differences};

const SAVE: &str = "export const save = (v) => localStorage.setItem('draft-text', JSON.stringify({ body: v, at: 1 }));";

#[test]
fn the_code_of_a_component_is_read() {
    let vue = |key: &str, field: &str| {
        format!("<template>\n  <p v-if=\"a && b\">{{{{ text }}}}</p>\n</template>\n<script setup lang=\"ts\">\nimport {{ save }} from './save';\nconst raw = JSON.parse(localStorage.getItem('{key}') ?? '{{}}');\nconst text = raw.{field}.trim(); const at = raw.at;\n</script>\n<style>p {{ color: red }}</style>\n")
    };
    let svelte = |key: &str, field: &str| {
        format!("<script>\n  const raw = JSON.parse(localStorage.getItem('{key}') ?? '{{}}');\n  let text = raw.{field}.trim(); let at = raw.at;\n</script>\n\n{{#if text}}<p>{{text}} & more</p>{{/if}}\n")
    };
    let astro = |key: &str, field: &str| {
        format!("---\nconst title = 'a';\n---\n<h1>{{title}}</h1>\n<script>\n  const raw = JSON.parse(localStorage.getItem('{key}') ?? '{{}}');\n  show(raw.{field}.trim(), raw.at);\n</script>\n")
    };
    let html = |key: &str, field: &str| {
        format!("<!doctype html>\n<html><body>\n<SCRIPT type=\"module\">\n  const raw = JSON.parse(localStorage.getItem('{key}') ?? '{{}}');\n  show(raw.{field}.trim(), raw.at);\n</SCRIPT></body></html>\n")
    };
    type Page<'a> = &'a dyn Fn(&str, &str) -> String;
    let pages: [(&str, Page<'_>, u32); 4] = [
        ("src/App.vue", &vue, 6),
        ("src/App.svelte", &svelte, 2),
        ("src/index.astro", &astro, 6),
        ("public/index.html", &html, 4),
    ];
    for (path, page, line) in pages {
        let app =
            |key: &str, field: &str| compared(&[("src/save.ts", SAVE), (path, &page(key, field))]);
        let right = app("draft-text", "body");
        assert_eq!(
            (right.both_ends, right.lines().len()),
            (1, 1),
            "{path} {:#?}",
            right.lines()
        );
        let key = differences(&app("draftText", "body"));
        assert_eq!(key.len(), 1, "{path}");
        let place = format!("`draftText` is read from local storage in {path}:{line}");
        assert!(key[0].starts_with(&place), "{key:?}");
        let field = differences(&app("draft-text", "content"));
        assert_eq!(field.len(), 1, "{path}");
        assert!(field[0].contains("reads `content`"), "{field:?}");
    }
}

/// A key in the part of a component that is no code: what is done with it is not known.
#[test]
fn a_key_beside_the_code_of_a_page_stays_open() {
    let page = "<script>\n  const text = localStorage.getItem('draftText');\n</script>\n<Field name=\"draftText\" />\n";
    let found = compared(&[("src/save.ts", SAVE), ("src/App.svelte", page)]);
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 1));
    assert!(
        found
            .lines()
            .iter()
            .any(|l| l.contains("in src/App.svelte:4")),
        "{:?}",
        found.lines()
    );
}

/// Both are valid, and the grammar stumbles over them.
#[test]
fn a_sign_in_the_text_of_a_page_leaves_the_file_whole() {
    for page in [
        "export const Page = () => <div><h2>Notes & tasks</h2>{localStorage.getItem('draft-text')}</div>;",
        "export const read = (id: import('./x').T['id']) => localStorage.getItem('draft-text');",
        "const all = (x) => db.run(sql<Row[]>`select ${x}`);\nconst some = { a: sql<Row>`x`, b: 1 };\nexport const read = (id) => localStorage.getItem('draft-text');",
        "type Id = import('./x').T['id'];\nexport const read = (id: Id) => localStorage.getItem('draft-text');",
    ] {
        let found = compared(&[("src/save.ts", SAVE), ("src/page.tsx", page)]);
        assert_eq!((found.both_ends, found.lines().len()), (1, 1), "{:?}", found.lines());
    }
    let broken = "export const Page = () => { if ( return localStorage.getItem('draft-text'); };";
    let found = compared(&[("src/save.ts", SAVE), ("src/page.tsx", broken)]);
    assert!(found
        .lines()
        .iter()
        .any(|line| line.contains("could not be read")));
}

/// A handler that stands in the page itself saves, removes, or calls what does.
#[test]
fn the_handlers_of_a_component_are_read() {
    let load = "export const mode = () => localStorage.getItem('view-mode');\nexport const keep = (key: string, v: string) => localStorage.setItem(key, v);";
    for (path, page) in [
        ("a.svelte", "<script>\n  import { keep } from './load';\n</script>\n<p class=\"a {b}\">{t('it\\'s')} & more</p>\n<button\n  on:click={() => {\n    localStorage.setItem('KEY', mode);\n  }}>Öffnen</button>{#if a}<i>{f(a)}</i>{/if}\n<style>p { color: red }</style>"),
        ("a.svelte", "<script>\n  import { keep } from './load';\n</script>\n<Panel {...rest} style={{ width: f(1), height: 2 }}\n\n  onclick={() => keep('KEY', '1')} />"),
        ("a.svelte", "<b>{f(1)}</b>\n<button\n\n\n\n onclick={() => (localStorage['KEY'] = '1')}>a</button>"),
        ("a.vue", "<template>\n  <a :href=\"url(id)\" title=\"x (y)\" v-for=\"(a, i) in rows(1)\">{{ t('a') }}</a>\n  <button\n\n    @click=\"open = false; localStorage.setItem('KEY', '1')\">a</button>\n</template>\n<script setup>\nconst open = ref(true);\n</script>"),
        ("a.vue", "<script setup>\nimport { keep } from './load';\n</script>\n<template>\n  <button @click=\"keep('KEY', '1')\">a</button>\n</template>"),
    ] {
        let app = |key: &str| {
            let files = [("load.ts", load), (path, &page.replace("KEY", key))];
            compared(&files)
        };
        let right = app("view-mode");
        assert_eq!(right.both_ends, 1, "{page}\n{:#?}", right.lines());
        let is_broken = |line: &String| line.contains("could not be read");
        assert!(!right.lines().iter().any(is_broken), "{page}");
        let wrong = differences(&app("viewMode"));
        assert_eq!(wrong.len(), 1, "{page}");
        assert!(wrong[0].contains("`viewMode` is written to local storage in"), "{wrong:?}");
    }
}

/// `$lib` stands in no `tsconfig.json`: the framework writes one while it builds.
#[test]
fn a_short_name_for_a_folder_is_known_from_the_imports() {
    let store = "export const Store = {\n  get(key) { return localStorage.getItem(key); },\n  set(key, value) { localStorage.setItem(key, value); },\n};";
    let app = |name: &str, key: &str| {
        let load = format!("import {{ Store }} from '{name}/helpers/store';\nimport {{ a }} from '{name}/a';\nexport const mode = () => Store.get('view-mode');");
        let page = format!("<script>\n  import {{ Store }} from '{name}/helpers/store';\n</script>\n<button onclick={{() => Store.set('{key}', '1')}}>a</button>");
        compared(&[
            ("package.json", r#"{"dependencies": {"shop-kit": "1"}}"#),
            ("src/lib/helpers/store.js", store),
            ("src/lib/a.js", "export const a = 1;"),
            ("src/routes/load.ts", &load),
            ("src/routes/page.svelte", &page),
        ])
    };
    for name in ["$lib", "shared", "@", "~"] {
        assert_eq!(app(name, "view-mode").both_ends, 1, "{name}");
        let wrong = differences(&app(name, "viewMode"));
        assert_eq!(wrong.len(), 1, "{name}");
        assert!(
            wrong[0].contains("in src/routes/page.svelte:4"),
            "{wrong:?}"
        );
    }
    // A config with names of its own keeps them.
    let config = r#"{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}}"#;
    let load = "import { get } from '@/keep';\nimport { put } from '$lib/put';\nimport { a } from '$lib/a';\nexport const mode = () => get('view-mode');\nexport const keep = () => put('view-mode', 1);";
    let found = compared(&[
        ("tsconfig.json", config),
        (
            "src/keep.ts",
            "export const get = (key) => localStorage.getItem(key);",
        ),
        (
            "src/lib/put.ts",
            "export const put = (key, v) => localStorage.setItem(key, v);",
        ),
        ("src/lib/a.ts", "export const a = 1;"),
        ("src/load.ts", load),
    ]);
    assert_eq!(found.both_ends, 1, "{:#?}", found.lines());
    // A package, although a folder has the same files.
    assert_eq!(app("shop-kit", "view-mode").both_ends, 0);
}

/// The list of the packages stands in a file that is no code, and it is still needed beside a page.
#[test]
fn a_page_beside_the_packages_of_a_workspace_loses_none_of_them() {
    let hook = "export const useKept = (key) => { const set = (v) => localStorage.setItem(key, v); return [localStorage.getItem(key), set]; };";
    let used =
        "import { useKept } from '@shop/hooks';\nexport const Side = () => useKept('side-width');";
    let found = compared(&[
        (
            "pnpm-workspace.yaml",
            "packages:\n  - apps/*\n  - packages/*\n",
        ),
        ("package.json", "{}"),
        (
            "packages/hooks/package.json",
            r#"{"name": "@shop/hooks", "main": "./dist/index.js"}"#,
        ),
        ("packages/hooks/src/index.ts", hook),
        (
            "apps/web/package.json",
            r#"{"dependencies": {"@shop/hooks": "workspace:*"}}"#,
        ),
        ("apps/web/side.ts", used),
        (
            "apps/web/page.svelte",
            "<script>\n  const a = 1;\n</script>",
        ),
    ]);
    assert_eq!(found.both_ends, 1, "{:#?}", found.lines());
}
