//! The wire-up (#835): the AI map's registry builds the call sites through its `call_sites` slot,
//! the entry point [`model_call_inventory`] is that registry run behind the domain gate, and a
//! file the extractor could not read travels through the shared result type ([`Found`] and the
//! map's `unread` list) instead of being dropped.

use super::*;
use crate::ai_app::inventory::{EntryId, UnreadFile};
use crate::ai_app::registry::{build_map, registered_extractors};

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

const ONE_CALL: &str = "import OpenAI from 'openai';\nconst c = new OpenAI();\nc.chat.completions.create({ model: 'acme-1' });\n";

/// A JavaScript and a Python file nested deeper than the walkers accept.
fn too_deep() -> (String, String) {
    (
        format!(
            "import OpenAI from 'openai';\nconst x = {}1{};\n",
            "[".repeat(5000),
            "]".repeat(5000)
        ),
        format!(
            "import openai\nx = {}1{}\n",
            "[".repeat(5000),
            "]".repeat(5000)
        ),
    )
}

/// The registry's own extractor list now holds the call-site extractor: the map it builds has
/// the call sites, with the runtime the call context extractor (#786) fills after them.
#[test]
fn the_registry_builds_the_call_sites_through_its_slot() {
    let files = owned(&[("pages/api/chat.ts", ONE_CALL)]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = build_map(&repo, &registered_extractors()).unwrap();
    assert_eq!(map.call_sites().len(), 1, "{:#?}", map.call_sites());
    let site = &map.call_sites()[0];
    assert_eq!(site.library, "openai");
    assert!(
        site.context.runtime.is_determined(),
        "the call context slot runs after the call sites: {:?}",
        site.context.runtime
    );
}

/// The fail-open path #835 closes: a file too deeply nested to read used to disappear when the
/// map was built through the registry. It is now in the map's unread list, with the reason.
#[test]
fn the_registry_keeps_a_file_it_could_not_read() {
    let (deep_ts, deep_py) = too_deep();
    let files = owned(&[
        ("src/deep.ts", deep_ts.as_str()),
        ("app/deep.py", deep_py.as_str()),
        ("src/ok.ts", ONE_CALL),
    ]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = build_map(&repo, &registered_extractors()).unwrap();
    let unread: Vec<&str> = map.unread().iter().map(|u| u.file.as_str()).collect();
    assert_eq!(unread, vec!["app/deep.py", "src/deep.ts"]);
    assert!(
        map.unread()
            .iter()
            .all(|u| u.reason.as_str().contains("nested")),
        "{:?}",
        map.unread()
    );
    assert_eq!(map.call_sites().len(), 1, "the readable file is still read");
}

/// One path: the entry point is the registry run behind the gate, so the two give the same map
/// and the same unread files, on the whole sample app and on an unreadable file.
#[test]
fn the_entry_point_and_the_registry_give_the_same_map_and_unread_files() {
    let (deep_ts, _) = too_deep();
    let mut files = crate::ai_app::sample_tests::sample_files();
    files.push(("js-service/src/deep.ts".to_string(), deep_ts));
    let repo = RepoView {
        spec: "acme/acme-ai-sample",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let via_registry = build_map(&repo, &registered_extractors()).unwrap();
    let via_entry = model_call_inventory(&repo, AiAppDomain::Armed).unwrap();
    // The entry point also states what the map does not read (#1132); the registry alone does not.
    assert_eq!(
        via_registry.coverage(),
        &crate::ai_app::inventory::Coverage::NotStated
    );
    let stated = via_registry.with_coverage(crate::model_calls::coverage::coverage_of(&repo));
    assert_eq!(via_entry.map, stated);
    assert_eq!(via_entry.unread, via_entry.map.unread().to_vec());
    assert_eq!(via_entry.unread.len(), 1, "{:?}", via_entry.unread);
    assert!(via_entry.map.call_sites().len() > 20);
}

/// The gate still holds on the wired path: a repository the domain is not armed on has no map.
#[test]
fn a_repository_the_domain_is_not_armed_on_still_has_no_map() {
    let files = owned(&[("src/a.ts", ONE_CALL)]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    assert_eq!(model_call_inventory(&repo, AiAppDomain::NotArmed), None);
}

/// An extractor that replaces an entry while enriching (the registry refuses such a map).
struct Replacing;

impl AiExtractor for Replacing {
    fn enrich(&self, _repo: &RepoView<'_>, map: &mut crate::ai_app::inventory::AiInventory) {
        if let Some(site) = map.call_sites_mut().first_mut() {
            *site = CallSite::new(site.location().clone(), site.language, site.library.clone());
        }
    }
}

/// Fail closed: when the registry refuses the map (an extractor broke the ids), the entry point
/// does not return a map that looks complete. It has no call site, and every file the extractor
/// would have read is unread with a reason that says the map was refused. Files it never reads
/// (a stylesheet, test code) are not named. The reason is client text (the client package shows
/// it), so it is the plain sentence, not the developer text of the build error; that goes to
/// the log.
#[test]
fn a_refused_map_names_every_source_file_unread() {
    let files = owned(&[
        ("src/a.ts", ONE_CALL),
        ("app/b.py", "import openai\n"),
        ("src/style.css", "body {}\n"),
        ("src/a.test.ts", ONE_CALL),
    ]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let extractors: Vec<Box<dyn AiExtractor>> =
        vec![Box::new(ModelCallExtractor), Box::new(Replacing)];
    let inv = inventory_with(&repo, &extractors);
    assert!(
        inv.map.call_sites().is_empty(),
        "{:#?}",
        inv.map.call_sites()
    );
    let unread: Vec<&str> = inv.unread.iter().map(|u| u.file.as_str()).collect();
    assert_eq!(unread, vec!["app/b.py", "src/a.ts"]);
    for u in &inv.unread {
        assert_eq!(
            u.reason.as_str(),
            "the AI map could not be built safely, so this file's model calls are not listed"
        );
        assert!(!u.reason.as_str().contains("extractor"), "{}", u.reason);
    }
    assert_eq!(inv.unread, inv.map.unread().to_vec());
}

/// The channel is one sorted, de-duplicated list: two extractors naming the same file with the
/// same reason give one row, and the order they found files in never reaches the output.
#[test]
fn unread_files_from_several_extractors_are_sorted_and_counted_once() {
    struct Names(&'static [&'static str]);
    impl AiExtractor for Names {
        fn locate(&self, _repo: &RepoView<'_>, found: &mut Found) {
            for file in self.0 {
                found.unread.push(UnreadFile {
                    file: (*file).to_string(),
                    reason: resolve::because("acme test reason"),
                });
            }
        }
    }
    let files = owned(&[]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let one: Vec<Box<dyn AiExtractor>> = vec![
        Box::new(Names(&["b.ts", "a.ts"])),
        Box::new(Names(&["a.ts"])),
    ];
    let other: Vec<Box<dyn AiExtractor>> = vec![
        Box::new(Names(&["a.ts"])),
        Box::new(Names(&["a.ts", "b.ts"])),
    ];
    let first = build_map(&repo, &one).unwrap();
    let second = build_map(&repo, &other).unwrap();
    let names: Vec<&str> = first.unread().iter().map(|u| u.file.as_str()).collect();
    assert_eq!(names, vec!["a.ts", "b.ts"]);
    assert_eq!(first.to_json().unwrap(), second.to_json().unwrap());
}

/// The unread list is part of the written map, so the coverage statement can read it from a
/// stored map (#725), and it reads back the same.
#[test]
fn the_unread_list_is_written_with_the_map_and_reads_back() {
    let (deep_ts, _) = too_deep();
    let files = owned(&[("src/deep.ts", deep_ts.as_str()), ("src/a.ts", ONE_CALL)]);
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let map = model_call_inventory(&repo, AiAppDomain::Armed).unwrap().map;
    let json = map.to_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["unread"][0]["file"], "src/deep.ts", "{json}");
    assert!(value["unread"][0]["reason"]
        .as_str()
        .is_some_and(|r| r.contains("nested")));
    let back = crate::ai_app::inventory::AiInventory::from_json(&json).unwrap();
    assert_eq!(back, map);
    let ids: Vec<&EntryId> = back.call_sites().iter().map(|s| s.id()).collect();
    assert_eq!(ids.len(), 1);
}
