//! The coverage statement (#1132): the map names the file kinds it does not read, so "no calls
//! found" is never read as those files having been checked. Every test goes through the entry
//! point, [`model_call_inventory`].

use super::*;

const SDK_CALL: &str = "import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport async function ask(q) {\n  return client.chat.completions.create({ model: \"gpt-4o\", messages: [{ role: \"user\", content: q }] });\n}\n";

fn stated(inv: &ModelCallInventory) -> &MapCoverage {
    inv.map
        .coverage()
        .stated()
        .expect("the entry point states coverage")
}

fn kinds(inv: &ModelCallInventory) -> Vec<(String, usize)> {
    stated(inv)
        .not_read
        .iter()
        .map(|k| (k.kind.clone(), k.files))
        .collect()
}

#[test]
fn an_app_whose_only_model_call_is_in_a_vue_file_names_vue_as_not_read() {
    let inv = inventory(&[
        ("package.json", "{\"dependencies\":{\"openai\":\"4.0.0\"}}"),
        (
            "src/Chat.vue",
            &format!("<template><div/></template>\n<script>\n{SDK_CALL}</script>\n"),
        ),
    ]);
    assert!(
        inv.map.call_sites().is_empty(),
        "the map does not read .vue"
    );
    let k = kinds(&inv);
    assert!(k.contains(&(".vue".to_string(), 1)), "{k:?}");
    let said = inv.map.coverage().statement();
    assert!(said.contains(".vue"), "{said}");
    assert!(said.contains("not read"), "{said}");
}

#[test]
fn every_kind_the_map_does_not_read_is_named_with_its_file_count() {
    let inv = inventory(&[
        ("src/a.svelte", "<script>let x = 1;</script>"),
        ("src/b.svelte", "<script>let y = 2;</script>"),
        ("src/c.astro", "---\nconst z = 3;\n---\n"),
        ("notebooks/n.ipynb", "{\"cells\": []}"),
        ("src/ok.ts", SDK_CALL),
    ]);
    let k = kinds(&inv);
    for want in [
        (".vue".to_string(), 0),
        (".svelte".to_string(), 2),
        (".astro".to_string(), 1),
        (".ipynb".to_string(), 1),
    ] {
        assert!(k.contains(&want), "{want:?} missing from {k:?}");
    }
    let said = inv.map.coverage().statement();
    for kind in [".vue", ".svelte", ".astro", ".ipynb"] {
        assert!(said.contains(kind), "{kind} missing from: {said}");
    }
}

#[test]
fn files_the_walk_skipped_are_named_in_the_statement() {
    let inv = inventory(&[("src/ok.ts", SDK_CALL)]);
    assert_eq!(stated(&inv).walk_skipped_files, 0);
    assert!(!inv.map.coverage().statement().contains("skipped"));
    let inv = inv.with_walk_skipped(7);
    assert_eq!(stated(&inv).walk_skipped_files, 7);
    let said = inv.map.coverage().statement();
    assert!(said.contains("7 files"), "{said}");
    assert!(said.contains("skipped"), "{said}");
}

#[test]
fn a_map_with_a_call_still_lists_it_and_states_what_it_does_not_read() {
    let inv = inventory(&[("src/ok.ts", SDK_CALL)]);
    assert_eq!(inv.map.call_sites().len(), 1);
    assert!(inv.map.coverage().stated().is_some());
    assert!(!inv.map.coverage().statement().is_empty());
}

#[test]
fn a_refused_map_still_states_what_it_does_not_read() {
    // The refused-map path builds a map with no call site; its statement is the same one.
    use crate::ai_app::registry::AiExtractor;
    struct Breaks;
    impl AiExtractor for Breaks {
        fn enrich(&self, _: &RepoView<'_>, map: &mut crate::ai_app::inventory::AiInventory) {
            *map = crate::ai_app::inventory::AiInventory::build(Default::default());
        }
    }
    let files = vec![("src/ok.ts".to_string(), SDK_CALL.to_string())];
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let refused = inventory_with(&repo, &[Box::new(ModelCallExtractor), Box::new(Breaks)]);
    assert!(!refused.unread.is_empty(), "the refusal names the file");
    assert!(refused.map.coverage().statement().contains(".vue"));
}

#[test]
fn the_statement_travels_with_the_map_through_json() {
    let inv = inventory(&[("src/Chat.vue", "<script>let a = 1;</script>")]);
    let json = inv.map.to_json().unwrap();
    assert!(json.contains("\"coverage\""), "{json}");
    let back = crate::ai_app::inventory::AiInventory::from_json(&json).unwrap();
    assert_eq!(back.coverage(), inv.map.coverage());
    assert!(back.coverage().statement().contains(".vue (1 file)"));
}

#[test]
fn a_map_that_states_no_coverage_never_reads_as_complete() {
    let hand_built = crate::ai_app::inventory::AiInventory::build(Default::default());
    assert_eq!(hand_built.coverage(), &Coverage::NotStated);
    let said = hand_built.coverage().statement();
    assert!(
        said.contains("does not say which files it did not read"),
        "{said}"
    );
    assert!(said.contains("does not mean no call was made"), "{said}");
}

#[test]
fn a_go_app_names_go_as_not_read_and_says_which_languages_the_map_reads() {
    // PR 1156 review: with a call in `main.go` the map was empty and named Go nowhere.
    let inv = inventory(&[
        (
            "go.mod",
            "module acme/api\nrequire github.com/sashabaranov/go-openai v1.0.0\n",
        ),
        ("main.go", "package main\nfunc main() {}\n"),
        ("cmd/tool.go", "package main\n"),
        ("src/Main.java", "class Main {}\n"),
        ("README.md", "# acme\n"),
    ]);
    assert!(inv.map.call_sites().is_empty(), "the map does not read Go");
    let k = kinds(&inv);
    assert!(k.contains(&(".go".to_string(), 2)), "{k:?}");
    assert!(k.contains(&(".java".to_string(), 1)), "{k:?}");
    assert!(
        !k.iter().any(|(kind, _)| kind == ".md" || kind == ".mod"),
        "only source files are listed: {k:?}"
    );
    let said = inv.map.coverage().statement();
    assert!(said.contains(".go (2 files)"), "{said}");
    assert!(
        said.contains("reads JavaScript, TypeScript and Python only"),
        "{said}"
    );
}

#[test]
fn a_repo_with_only_languages_the_map_reads_lists_no_other_language() {
    let inv = inventory(&[("src/ok.ts", SDK_CALL), ("tools/a.py", "x = 1\n")]);
    let k: Vec<String> = kinds(&inv).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(
        k,
        [
            ".vue",
            ".svelte",
            ".astro",
            ".ipynb",
            "test, vendored and built code"
        ]
    );
}
