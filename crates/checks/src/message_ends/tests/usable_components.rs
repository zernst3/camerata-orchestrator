//! Events of the components of Vue and Svelte.

use super::{repo, Seen};

const DIALOG: &str = "<template>\n  <div><button @click=\"$emit('closed')\">x</button></div>\n</template>\n<script setup>\nconst emit = defineEmits([\"saved\", \"closed\"]);\nfunction save() {\n  emit(\"saved\", 1);\n}\n</script>\n";
const PAGE: &str = "<script setup>\nimport Dialog from \"./Dialog.vue\";\n</script>\n<template>\n  <main>\n    <Dialog\n      :open=\"a > b\"\n      @saved=\"load\"\n      @click=\"focus\"\n    />\n    <Dialog v-on:closed.once=\"load\" />\n  </main>\n</template>\n";

const S_DIALOG: &str = "<script>\nimport { createEventDispatcher } from \"svelte\";\nconst dispatch = createEventDispatcher();\nconst save = () => dispatch(\"saved\", { id: 1 });\n</script>\n<button on:click>x</button>\n<button on:click={save}>y</button>\n";
const S_PAGE: &str = "<script>\nimport Dialog from \"./Dialog.svelte\";\n</script>\n<Dialog title=\"a\" on:saved={(e) => load(e.detail)} on:click={focus} />\n";

fn vue(dialog: &str, page: &str) -> Seen {
    repo(&[("web/Dialog.vue", dialog), ("web/Page.vue", page)])
}

fn svelte(dialog: &str, page: &str) -> Seen {
    repo(&[("web/Dialog.svelte", dialog), ("web/Page.svelte", page)])
}

#[track_caller]
fn right(seen: &Seen) {
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert_eq!(seen.notes(), Vec::<String>::new());
}

#[track_caller]
fn wrong(seen: &Seen, words: &[&str]) {
    let lines = seen.found.lines(&seen.lists);
    assert_eq!(seen.differences().len(), 1, "{lines:#?}");
    for word in words {
        assert!(lines[1].contains(word), "{word}: {lines:#?}");
    }
}

#[test]
fn a_listener_for_an_event_that_the_component_never_sends() {
    right(&vue(DIALOG, PAGE));
    right(&svelte(S_DIALOG, S_PAGE));
    let seen = vue(&DIALOG.replace("emit(\"saved\"", "emit(\"stored\""), PAGE);
    wrong(&seen, &["`saved`", "web/Dialog.vue", "web/Page.vue:8"]);
    wrong(
        &vue(DIALOG, &PAGE.replace("@saved", "@stored")),
        &["`stored`"],
    );
    wrong(
        &vue(DIALOG, &PAGE.replace("closed.once", "close")),
        &["web/Page.vue:11"],
    );
    let seen = svelte(&S_DIALOG.replace("\"saved\"", "\"stored\""), S_PAGE);
    wrong(
        &seen,
        &["`saved`", "web/Dialog.svelte", "web/Page.svelte:4"],
    );
    // Svelte hands no click on by itself.
    let seen = svelte(&S_DIALOG.replace("on:click>", ">"), S_PAGE);
    wrong(&seen, &["`click`"]);
}

#[test]
fn both_ends_with_the_new_name() {
    right(&vue(
        &DIALOG.replace("saved", "stored"),
        &PAGE.replace("@saved", "@stored"),
    ));
    // `own-event` and `ownEvent` are one name in Vue.
    right(&vue(
        &DIALOG.replace("saved", "allSaved"),
        &PAGE.replace("@saved", "@all-saved"),
    ));
    right(&svelte(
        &S_DIALOG.replace("saved", "stored"),
        &S_PAGE.replace("on:saved", "on:stored"),
    ));
}

#[test]
fn other_ways_to_write_it() {
    let setup = "<template><div /></template>\n<script>\nexport default {\n  emits: [\"saved\"],\n  setup(props, { emit }) {\n    // emit(\"gone\")\n    return { save: () => emit(ok ? \"saved\" : \"closed\") };\n  },\n};\n</script>\n";
    right(&vue(setup, PAGE));
    wrong(
        &vue(&setup.replace("\"closed\"", "\"gone\""), PAGE),
        &["`closed`"],
    );
    let old = "<template><div /></template>\n<script>\nexport default {\n  methods: { save() { this.$emit(\"saved\"); this.$emit(\"closed\"); } },\n};\n</script>\n";
    right(&vue(old, PAGE));
    wrong(
        &vue(&old.replace("$emit(\"closed\"", "$emit(\"gone\""), PAGE),
        &["`closed`"],
    );
    // Another name on the way: `components: { \"own-box\": Dialog }`
    let page = "<script>\nimport Dialog from \"./Dialog.vue\";\nexport default { components: { \"own-box\": Dialog } };\n</script>\n<template>\n  <own-box @saved=\"load\"></own-box>\n</template>\n";
    right(&vue(old, page));
    wrong(&vue(old, &page.replace("@saved", "@stored")), &["`stored`"]);
    let pug = "<script setup>\nimport Dialog from \"./Dialog.vue\";\n</script>\n<template lang=\"pug\">\nmain\n  Dialog(:open=\"f(a)\", @saved=\"load\")\n</template>\n";
    right(&vue(old, pug));
    wrong(&vue(old, &pug.replace("@saved", "@stored")), &["`stored`"]);
}

#[test]
fn what_the_code_does_not_show_is_no_fault() {
    let is_open = |seen: Seen| {
        assert_eq!(seen.differences(), Vec::<String>::new());
        assert_eq!(seen.notes().len(), 1, "{:?}", seen.notes());
    };
    let page = PAGE.replace("@saved", "@stored");
    is_open(vue(
        &DIALOG.replace("emit(\"saved\", 1)", "emit(kind)"),
        &page,
    ));
    is_open(vue(
        &DIALOG.replace("emit(\"saved\", 1)", "useSaving(emit)"),
        &page,
    ));
    is_open(vue(
        &DIALOG.replace("<div>", "<div v-bind=\"$attrs\">"),
        &page,
    ));
    // The outermost tag is a component of a package. It gets what the dialog doesn't take.
    is_open(vue(
        &DIALOG
            .replace("<div>", "<v-dialog>")
            .replace("</div>", "</v-dialog>"),
        &page,
    ));
    // One of the repository says itself what it sends.
    let outer = "<template>\n  <Dialog title=\"a\" />\n</template>\n<script setup>\nimport Dialog from \"./Dialog.vue\";\n</script>\n";
    let page = PAGE.replace("./Dialog.vue", "./Outer.vue");
    let of = |page: &str| {
        repo(&[
            ("web/Dialog.vue", DIALOG),
            ("web/Outer.vue", outer),
            ("web/Page.vue", page),
        ])
    };
    let page = page.replace("Dialog", "Outer");
    right(&of(&page));
    wrong(&of(&page.replace("@saved", "@stored")), &["`stored`"]);
    // A component of a package.
    right(&vue(
        DIALOG,
        &page
            .replace("./Outer.vue", "some-package")
            .replace("@saved", "@stored"),
    ));
}

#[test]
fn the_right_one_of_two_with_the_same_name() {
    let other = DIALOG.replace("saved", "stored");
    let page = PAGE.replace("./Dialog.vue", "../b/Dialog.vue");
    let of = |page: &str| {
        repo(&[
            ("web/a/Dialog.vue", &other),
            ("web/b/Dialog.vue", DIALOG),
            ("web/c/Page.vue", page),
        ])
    };
    right(&of(&page));
    wrong(&of(&page.replace("../b/", "../a/")), &["web/a/Dialog.vue"]);
    let waits = "<main>\n{#await import('../b/Dialog.svelte') then { default: Dialog }}\n  <Dialog on:saved={load} />\n{/await}\n</main>\n";
    let of_svelte = |page: &str| {
        let other = S_DIALOG.replace("saved", "stored");
        repo(&[
            ("web/a/Dialog.svelte", &other),
            ("web/b/Dialog.svelte", S_DIALOG),
            ("web/c/Page.svelte", page),
        ])
    };
    right(&of_svelte(waits));
    wrong(
        &of_svelte(&waits.replace("on:saved", "on:stored")),
        &["`stored`"],
    );
    // No import says which one.
    let seen = of(&page.replace("import Dialog from \"../b/Dialog.vue\";", ""));
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert!(!seen.notes().is_empty());
}
