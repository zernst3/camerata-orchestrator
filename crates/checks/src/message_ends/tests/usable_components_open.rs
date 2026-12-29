//! Components of which one file doesn't say all that they send. None of these apps has a fault.

use super::{repo, Seen};

const OTHER: &str = "<template><p>a</p></template>\n<script setup>\nconst emit = defineEmits([\"picked\"]);\nemit(\"picked\");\n</script>\n";

fn page(import: &str) -> String {
    format!("<script setup>\n{import}\nimport Other from \"./Other.vue\";\n</script>\n<template>\n  <main>\n    <Box @uploaded=\"load\" />\n    <Other @picked=\"load\" />\n  </main>\n</template>\n")
}

fn vue_with(component: &str, more: &[(&str, &str)]) -> Seen {
    let page = page("import Box from \"./Box.vue\";");
    let mut files = vec![
        ("web/Box.vue", component),
        ("web/Other.vue", OTHER),
        ("web/Page.vue", page.as_str()),
    ];
    files.extend(more);
    repo(&files)
}

#[track_caller]
fn no_fault(seen: &Seen) {
    assert_eq!(seen.differences(), Vec::<String>::new());
}

/// It is read, and says what it sends: a wrong name would be found.
#[track_caller]
fn is_read(component: &str, name: &str) {
    println!("{component}");
    let seen = vue_with(component, &[]);
    no_fault(&seen);
    assert_eq!(seen.notes(), Vec::<String>::new());
    assert!(component.contains(name));
    let seen = vue_with(&component.replace(name, "renamed"), &[]);
    assert_eq!(seen.differences().len(), 1, "{:?}", seen.notes());
}

#[track_caller]
fn is_open(component: &str, more: &[(&str, &str)]) {
    println!("{component}");
    let seen = vue_with(component, more);
    no_fault(&seen);
    assert_eq!(seen.notes().len(), 1, "{:?}", seen.notes());
}

fn setup(code: &str) -> String {
    format!("<template>\n  <div />\n</template>\n<script setup>\n{code}\n</script>\n")
}

fn options(code: &str) -> String {
    format!("<template>\n  <div />\n</template>\n<script>\n{code}\n</script>\n")
}

#[test]
fn a_comment_begins_only_where_code_has_one() {
    for text in [
        "const accept = 'image/*';",
        "const all = ['src/**', \"b/*\"];",
        "const all = `a/*${b}`;",
        "const quote = /['\"/*]/;",
        "const link = 'https://a.example//b'; // emit",
        "/* it's */ const a = 1; // don't",
        "const half = a / b; const c = 'x' /* y */;",
    ] {
        let code =
            format!("{text}\nconst emit = defineEmits([\"uploaded\"]);\nemit(\"uploaded\");");
        is_read(&setup(&code), "uploaded");
    }
    let svelte = "<script>\nimport { createEventDispatcher } from \"svelte\";\nconst accept = \"image/*\";\nconst dispatch = createEventDispatcher();\ndispatch(\"uploaded\");\n</script>\n<p />\n";
    let page =
        "<script>\nimport Box from \"./Box.svelte\";\n</script>\n<Box on:uploaded={load} />\n";
    no_fault(&repo(&[
        ("web/Box.svelte", svelte),
        ("web/Page.svelte", page),
    ]));
}

#[test]
fn classes() {
    is_read(&options("@Component\nexport default class Box extends Vue {\n  @Emit()\n  uploaded() { return 1; }\n}"), "uploaded");
    is_read(
        &options(
            "@Component\nexport default class Box extends Vue {\n  @Emit('uploaded') go() {}\n}",
        ),
        "uploaded",
    );
    is_open(
        &options("@Component\nexport default class Box extends Base {\n  go() {}\n}"),
        &[],
    );
    is_open(
        &options("@Component\nexport default class Box extends mixins(A) {\n  go() {}\n}"),
        &[],
    );
}

#[test]
fn code_that_stands_elsewhere() {
    is_open(
        "<template>\n  <div />\n</template>\n<script src=\"./box.js\"></script>\n",
        &[(
            "web/box.js",
            "export default { methods: { go() { this.$emit(\"uploaded\"); } } };\n",
        )],
    );
    for code in [
        "import { shared } from \"./shared\";\nexport default { ...shared, data: () => ({}) };",
        "import { go } from \"./shared\";\nexport default { methods: { ...go } };",
        "import { methods } from \"./shared\";\nexport default { methods };",
        "import { all } from \"./shared\";\nexport default { methods: all };",
        "import { setup } from \"./shared\";\nexport default { setup };",
        "import { box } from \"./shared\";\nexport default box;",
        "import { box } from \"./shared\";\nexport default box({ data: () => ({}) });",
        "import { shared } from \"./shared\";\nexport default { mixins: [shared] };",
        "import { go } from \"./shared\";\nexport default { methods: { save() { go(this); } } };",
        "export default { render(h) { return h(Upload, { on: this.all }); } };",
    ] {
        is_open(&options(code), &[]);
    }
    // These bring no events.
    is_read(&options("export default { computed: { ...mapState([\"a\"]) }, methods: { ...mapActions([\"b\"]), go() { const a = { ...this.b }; this.$emit(\"uploaded\", a); } } };"), "uploaded");
    // A function that finds the component by itself.
    let shared = "import { getCurrentInstance } from \"vue\";\nexport const useUpload = () => getCurrentInstance().emit(\"uploaded\");\n";
    is_open(
        &setup("import { useUpload } from \"./shared\";\nuseUpload();"),
        &[("web/shared.js", shared)],
    );
}

#[test]
fn an_import_that_leads_to_another_file() {
    let run = |import: &str, more: &[(&str, &str)]| {
        println!("{import}");
        let page = page(import);
        let mut files = vec![
            ("web/old/Box.vue", "<template><p /></template>\n"),
            ("web/Other.vue", OTHER),
            ("web/Page.vue", page.as_str()),
        ];
        files.extend(more);
        no_fault(&repo(&files));
    };
    run(
        "import Box from \"./Box\";",
        &[("web/Box.tsx", "export default 1;\n")],
    );
    run("import Box from \"@company/ui/Box\";", &[]);
    run("import { Box } from \"@company/ui\";", &[]);
    run("import Box from \"@/new/Box.vue\";", &[]);
    run("import Box from \"./new/Box.vue\";", &[]);
    run(
        "import { Box } from \"./all\";",
        &[("web/all.js", "export { Box } from \"some-package\";\n")],
    );
    // A library may have given it to the whole app.
    run("", &[]);
}

#[test]
fn an_import_that_leads_to_this_file() {
    let run = |import: &str, more: &[(&str, &str)]| {
        println!("{import}");
        let page = page(import);
        let mut files = vec![
            ("src/web/ui/Box.vue", "<template><p /></template>\n"),
            ("src/web/Other.vue", OTHER),
            ("src/web/Page.vue", page.as_str()),
        ];
        files.extend(more);
        let seen = repo(&files);
        assert_eq!(seen.differences().len(), 1, "{:?}", seen.notes());
    };
    run("import Box from \"./ui/Box.vue\";", &[]);
    run("import Box from \"./ui/Box\";", &[]);
    let two = "import { box as _box } from \"some-package\";\nimport Box from \"./ui/Box.vue\";";
    run(two, &[]);
    run("import Box from \"@/web/ui/Box.vue\";", &[]);
    run(
        "import { Box } from \"./ui\";",
        &[(
            "src/web/ui/index.ts",
            "export { default as Box } from \"./Box.vue\";\n",
        )],
    );
    run(
        "import { Box } from \"@/web/ui\";",
        &[(
            "src/web/ui/index.ts",
            "import Box from \"./Box.vue\";\nexport { Box };\n",
        )],
    );
    run("", &[("src/main.js", "app.component(\"Box\", Box);\n")]);
}

#[test]
fn what_the_outermost_tags_send() {
    let send = "<script setup>\nimport Upload from \"some-package\";\n</script>\n";
    for markup in [
        "<p v-if=\"a\" />\n  <Upload v-else />",
        "<p v-if=\"a\">a <b>c</b><br><img src=\"a\"></p>\n  <Upload v-else />",
        "<component :is=\"kind\" />",
        "<template v-if=\"a\">\n    <Upload />\n  </template>",
        "<transition name=\"a\">\n    <Upload />\n  </transition>",
    ] {
        is_open(&format!("<template>\n  {markup}\n</template>\n{send}"), &[]);
    }
    // One further in keeps its events.
    let inner = "<template>\n  <div>\n    <Upload />\n  </div>\n</template>\n<script setup>\nimport Upload from \"some-package\";\nconst emit = defineEmits([\"uploaded\"]);\nemit(\"uploaded\");\n</script>\n";
    is_read(inner, "uploaded");
}

#[test]
fn a_listener_that_is_a_value() {
    no_fault(&vue_with(
        &setup("const props = defineProps([\"onUploaded\"]);\nprops.onUploaded?.();"),
        &[],
    ));
    let types = "export interface Props { onUploaded?: () => void }\n";
    no_fault(&vue_with(
        &setup("import type { Props } from \"./types\";\nconst props = defineProps<Props>();"),
        &[("web/types.ts", types)],
    ));
}

#[test]
fn other_names_for_the_sender() {
    is_read(
        &options("export default { setup(props, c) { c.emit(\"uploaded\"); } };"),
        "uploaded",
    );
    is_read(&options("export default defineComponent({ setup(_, context) { return { go: () => context.emit(\"uploaded\") }; } });"), "uploaded");
    is_open(
        &options("export default { setup(props, { emit: tell }) { tell(\"uploaded\"); } };"),
        &[],
    );
    is_open(
        &options("export default { setup(props, c) { return useUpload(props, c); } };"),
        &[],
    );
    is_open(
        &options(
            "export default { setup(props, c) { const { emit: tell } = c; tell(\"uploaded\"); } };",
        ),
        &[],
    );
    // The socket of the app is no sender of the component.
    let seen = vue_with(
        &setup("import { socket } from \"./live\";\nsocket.emit(\"stored\");"),
        &[],
    );
    assert_eq!(seen.differences().len(), 1);
    let page = "<script>\nimport Box from \"./Box.svelte\";\nimport Other from \"./Other.svelte\";\n</script>\n<Box on:uploaded={load} />\n<Other on:picked={load} />\n";
    let other = "<script>\nimport { createEventDispatcher } from \"svelte\";\nconst dispatch = createEventDispatcher();\ndispatch(\"picked\");\n</script>\n<p />\n";
    let run = |code: &str| {
        println!("{code}");
        repo(&[
            ("web/Box.svelte", code),
            ("web/Other.svelte", other),
            ("web/Page.svelte", page),
            ("web/tell.js", "import { createEventDispatcher } from \"svelte\";\nexport const teller = () => createEventDispatcher();\n"),
        ])
    };
    for code in [
        "<script>\nimport { teller } from \"./tell\";\nconst tell = teller();\ntell(\"uploaded\");\n</script>\n<p />\n",
        "<script>\nimport { forward } from \"some-package\";\nconst all = forward();\n</script>\n<p use:all />\n",
    ] {
        let seen = run(code);
        no_fault(&seen);
        assert_eq!(seen.notes().len(), 1, "{:?}", seen.notes());
    }
    assert_eq!(
        run("<script>\nlet a = 1;\n</script>\n<p />\n")
            .differences()
            .len(),
        1
    );
}
