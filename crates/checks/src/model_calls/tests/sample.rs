//! The planted cases of #458 in the keyed sample app (`acme-ai-sample`), and the no-AI sample
//! app (`acme-no-ai-sample`) for the absent case. Both apps are read whole, the way an
//! inspection reads a repository, and the `ai-app` domain is armed (or not) by the same
//! detection stack detection runs.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::*;

/// One key file of the sample app (`planted/<id>.toml`); the format is in `planted/README.md`.
#[derive(Debug, Deserialize)]
struct Planted {
    id: String,
    issue: u32,
    file: String,
    marker: String,
    expect: String,
    #[serde(default)]
    #[allow(dead_code)]
    rule_id: Option<String>,
    /// For a case that expects "not determined": words the reason must contain.
    #[serde(default)]
    reason: Option<String>,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Every file of a sample app except its key and its READMEs, as (path from the app root,
/// text), sorted.
fn app_files(root: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if rel != "planted" {
                    walk(root, &path, out);
                }
            } else if !rel.ends_with(".md") {
                out.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// Whether stack detection arms the `ai-app` domain on these files: any AI signal in any file
/// (`camerata_server::onboard::detect_stack` sets the `AI app` label the same way).
fn domain_for(files: &[(String, String)]) -> AiAppDomain {
    let armed = files.iter().any(|(path, content)| {
        let base = path.rsplit('/').next().unwrap_or(path);
        let lc = content.to_lowercase();
        !camerata_ai_detect::ai_signals(path, base, content, &lc).is_empty()
    });
    if armed {
        AiAppDomain::Armed
    } else {
        AiAppDomain::NotArmed
    }
}

fn inventory_of(app: &str) -> Option<ModelCallInventory> {
    let files = app_files(&fixtures().join(app));
    let repo = RepoView {
        spec: "acme/sample",
        files: &files,
    };
    model_call_inventory(&repo, domain_for(&files))
}

fn planted_458() -> Vec<Planted> {
    planted_of(458)
}

fn planted_of(issue: u32) -> Vec<Planted> {
    let dir = fixtures().join("acme-ai-sample/planted");
    let mut cases: Vec<Planted> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap())
        .filter(|c: &Planted| c.issue == issue)
        .collect();
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    cases
}

fn marker_line(case: &Planted) -> u32 {
    let source =
        std::fs::read_to_string(fixtures().join("acme-ai-sample").join(&case.file)).unwrap();
    let line = source
        .lines()
        .position(|l| l.contains(&case.marker))
        .unwrap_or_else(|| panic!("{}: marker not found", case.id));
    u32::try_from(line + 1).unwrap()
}

/// Every #458 case in the key holds: an entry at the planted line, with its model id
/// determined or not as the key says.
#[test]
fn every_planted_458_case_holds_in_the_sample_app() {
    let inv = inventory_of("acme-ai-sample").expect("the sample app arms ai-app");
    let cases = planted_458();
    assert_eq!(cases.len(), 11, "{cases:#?}");
    for case in &cases {
        let line = marker_line(case);
        let at: Vec<&CallSite> = inv
            .map
            .call_sites()
            .iter()
            .filter(|s| s.location().file.as_str() == case.file && s.location().line == line)
            .collect();
        assert_eq!(at.len(), 1, "{}: entries at {}:{line}", case.id, case.file);
        let determined = at[0].model.value().is_some();
        match case.expect.as_str() {
            "entry" => assert!(determined, "{}: {:?}", case.id, at[0].model),
            "not determined" => assert!(!determined, "{}: {:?}", case.id, at[0].model),
            other => panic!("{}: a #458 case expects an entry, not {other}", case.id),
        }
    }
}

/// The exact facts of the planted cases: the model ids, how each is stated, and the provider.
#[test]
fn the_planted_cases_carry_the_documented_facts() {
    let inv = inventory_of("acme-ai-sample").unwrap();
    let at = |file: &str, marker: &str| -> CallSite {
        let case = Planted {
            id: marker.into(),
            issue: 458,
            file: file.into(),
            marker: format!("planted: {marker}"),
            expect: String::new(),
            rule_id: None,
            reason: None,
        };
        let line = marker_line(&case);
        inv.map
            .call_sites()
            .iter()
            .find(|s| s.location().file.as_str() == file && s.location().line == line)
            .cloned()
            .unwrap_or_else(|| panic!("{marker}"))
    };
    let lit = at("js-service/src/literal.js", "literal-model-id");
    assert_eq!(lit.model, literal("acme-chat-large-2"));
    let cons = at("js-service/src/constant.ts", "constant-model-id");
    assert_eq!(
        cons.model,
        ModelId::FromConstant {
            name: "SUMMARY_MODEL".into(),
            value: "acme-summary-medium-1".into()
        }
    );
    let env = at("js-service/src/env-default.js", "env-default-model-id");
    assert_eq!(
        env.model,
        ModelId::EnvironmentDefault {
            variable: "ACME_TITLE_MODEL".into(),
            default: "acme-chat-small-3".into()
        }
    );
    assert_eq!(provider(&env), Some("openai"));
    let param = at(
        "js-service/src/unresolved.js",
        "unresolved-model-id-parameter",
    );
    assert!(model_reason(&param).contains("parameter `model`"));
    let import = at(
        "js-service/src/imported-model.ts",
        "unresolved-model-id-import",
    );
    assert!(model_reason(&import).contains("./settings"));
    let py_env = at("py-service/app/env_default.py", "py-env-default-model-id");
    assert_eq!(
        py_env.model,
        ModelId::EnvironmentDefault {
            variable: "ACME_CLASSIFY_MODEL".into(),
            default: "acme-flash-lite-1".into()
        }
    );
    let mistral = at("py-service/app/two_sdks.py", "two-sdks-mistral");
    let openai = at("py-service/app/two_sdks.py", "two-sdks-openai");
    assert_eq!(provider(&mistral), Some("mistral"));
    assert_eq!(provider(&openai), Some("openai"));
}

/// The negative twins in the sample app: a file that names SDKs only in comments and strings,
/// and a model call in test code, give no entry.
#[test]
fn the_sample_apps_twins_give_no_entry() {
    let inv = inventory_of("acme-ai-sample").unwrap();
    for file in [
        "js-service/src/mentions-only.js",
        "js-service/src/settings.ts",
        "py-service/app/settings.py",
        "py-service/tests/test_reply.py",
    ] {
        assert!(
            !inv.map
                .call_sites()
                .iter()
                .any(|s| s.location().file.as_str() == file),
            "{file}"
        );
    }
    crate::ai_app::sample_tests::only_planted_is_unread(&inv.unread);
}

/// AC6 on a whole app: no AI library, so the domain is not armed and there is no inventory.
/// The look-alikes in the app would give no entry even if it were.
#[test]
fn an_app_with_no_ai_library_has_no_inventory() {
    let files = app_files(&fixtures().join("acme-no-ai-sample"));
    assert_eq!(domain_for(&files), AiAppDomain::NotArmed);
    assert_eq!(inventory_of("acme-no-ai-sample"), None);
    let repo = RepoView {
        spec: "acme/sample",
        files: &files,
    };
    let forced = model_call_inventory(&repo, AiAppDomain::Armed).unwrap();
    assert!(
        forced.map.call_sites().is_empty(),
        "{:#?}",
        forced.map.call_sites()
    );
}

/// Keys in the sample app that expect an entry this extractor does not give yet, each with the
/// story that owns it. A key is never filtered out silently: the test below fails when a gap
/// closes (so the entry leaves this list) or when the key changes.
/// Empty since #723 mapped plain HTTP calls (`edge-function-provider-fetch` was the last gap).
const KNOWN_GAPS: &[(&str, &str)] = &[];

#[test]
fn the_keys_this_extractor_does_not_map_yet_are_named_known_gaps() {
    let inv = inventory_of("acme-ai-sample").unwrap();
    let dir = fixtures().join("acme-ai-sample/planted");
    for (id, why) in KNOWN_GAPS {
        let case: Planted =
            toml::from_str(&std::fs::read_to_string(dir.join(format!("{id}.toml"))).unwrap())
                .unwrap();
        assert_eq!(case.expect, "entry", "{id} still expects an entry ({why})");
        let line = marker_line(&case);
        let at = inv
            .map
            .call_sites()
            .iter()
            .filter(|s| s.location().file.as_str() == case.file && s.location().line == line)
            .count();
        assert_eq!(
            at, 0,
            "{id} now has an entry: the gap ({why}) is closed, so take it off KNOWN_GAPS"
        );
    }
}

/// Every #723 case in the key holds (plain HTTP calls and Deno imports): one entry at the planted
/// line, or for a `not checked` case none and a line in what was not checked; an `entry` case names its provider and its model id, a `not determined` case leaves the
/// kind and the model id not determined with a reason holding the key's words.
#[test]
fn every_planted_723_case_holds_in_the_sample_app() {
    let inv = inventory_of("acme-ai-sample").expect("the sample app arms ai-app");
    let cases = planted_of(723);
    assert_eq!(cases.len(), 8, "{cases:#?}");
    for case in &cases {
        let line = marker_line(case);
        let at: Vec<&CallSite> = inv
            .map
            .call_sites()
            .iter()
            .filter(|s| s.location().file.as_str() == case.file && s.location().line == line)
            .collect();
        // A service the table does not know is no entry: it is named as not checked, at its line.
        if case.expect == "not checked" {
            assert!(at.is_empty(), "{}: {at:#?}", case.id);
            let named: Vec<&UnreadFile> =
                inv.unread.iter().filter(|u| u.file == case.file).collect();
            assert_eq!(named.len(), 1, "{}: {named:?}", case.id);
            assert_eq!(
                named[0].reason.as_str(),
                format!(
                    "{} (line {line})",
                    crate::model_calls::unknown_service::UNKNOWN_SERVICE
                )
            );
            continue;
        }
        assert_eq!(at.len(), 1, "{}: entries at {}:{line}", case.id, case.file);
        let site = at[0];
        match case.expect.as_str() {
            "entry" => {
                assert!(
                    site.provider.is_determined(),
                    "{}: {:?}",
                    case.id,
                    site.provider
                );
                assert!(
                    site.model.value().is_some(),
                    "{}: {:?}",
                    case.id,
                    site.model
                );
            }
            "not determined" => {
                let words = case
                    .reason
                    .as_deref()
                    .expect("a not determined case names words");
                let reason = site.operation.reason().map(|r| r.as_str().to_string());
                assert!(
                    reason.as_deref().is_some_and(|r| r.contains(words)),
                    "{}: {reason:?}",
                    case.id
                );
                assert!(
                    site.model.value().is_none(),
                    "{}: {:?}",
                    case.id,
                    site.model
                );
            }
            other => panic!("{}: a #723 case expects an entry, not {other}", case.id),
        }
    }
}
