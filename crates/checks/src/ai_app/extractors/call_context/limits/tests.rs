//! The limits extractor (#382), through the production entry point. A call's limits are shown on
//! one line, `answer / time / steps`, each as:
//!
//! - `set:N`: the code sets it at line N (`set:lib/x.ts:N` in another file);
//! - `none`: the code sets none and the library documents that there is none then;
//! - `off:N`: the code turns the library's own limit off at line N;
//! - `library`: the library's documented default holds;
//! - `n/a`: this kind of call has no such limit;
//! - `open`: not determined, with a reason.

mod agent_loops;
mod bounded_work;
mod model_objects;
mod output_cap;
mod plain_http;
mod shared_clients;
mod sources;
mod time_limit;

use crate::ai_app::inventory::{CallSite, Fact, LineRef, Setting, WhenUnset};
use crate::arch_checker::RepoView;
use crate::model_calls::{model_call_inventory, AiAppDomain};

/// The call sites of a repository, in map order.
pub(super) fn sites(files: &[(&str, &str)]) -> Vec<CallSite> {
    let owned: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    let repo = RepoView {
        spec: "acme/acme-shop",
        files: &owned,
    };
    let found = model_call_inventory(&repo, AiAppDomain::Armed).expect("armed gives a map");
    assert!(found.unread.is_empty(), "{:?}", found.unread);
    found.map.call_sites().to_vec()
}

fn place(site: &CallSite, at: &LineRef) -> String {
    if at.file == site.location().file {
        at.line.to_string()
    } else {
        format!("{}:{}", at.file.as_str(), at.line)
    }
}

fn one_limit(site: &CallSite, setting: &Fact<Setting>, unset: &WhenUnset) -> String {
    if *unset == WhenUnset::NotNeeded {
        return "n/a".to_string();
    }
    match (setting, unset) {
        (Fact::NotDetermined { reason }, _) => {
            assert_ne!(
                reason.as_str(),
                crate::ai_app::inventory::NOT_EXTRACTED,
                "a limit was left without looking"
            );
            "open".to_string()
        }
        (
            Fact::Determined {
                value: Setting::Set { at },
            },
            _,
        ) => format!("set:{}", place(site, at)),
        (_, WhenUnset::NoLimit) => "none".to_string(),
        (_, WhenUnset::LibraryLimit { limit }) => {
            assert!(!limit.is_empty());
            "library".to_string()
        }
        (_, WhenUnset::TurnedOff { at }) => format!("off:{}", place(site, at)),
        (_, WhenUnset::NotRead) => "not read".to_string(),
        (_, WhenUnset::NotNeeded) => unreachable!(),
    }
}

/// `answer / time / steps` of one call.
pub(super) fn shown(site: &CallSite) -> String {
    let l = &site.limits;
    format!(
        "{} / {} / {}",
        one_limit(site, &l.output_cap, &l.unset.output_cap),
        one_limit(site, &l.timeout, &l.unset.timeout),
        one_limit(site, &l.step_limit, &l.unset.step_limit)
    )
}

/// The limits of every call of a one-file repository.
pub(super) fn all(path: &str, source: &str) -> Vec<String> {
    sites(&[(path, source)]).iter().map(shown).collect()
}

/// The limits of the only call of a one-file repository.
#[track_caller]
pub(super) fn one(path: &str, source: &str) -> String {
    let found = all(path, source);
    assert_eq!(found.len(), 1, "{found:?}\n{source}");
    found.into_iter().next().unwrap()
}

/// The limits of the only call of a repository of several files.
#[track_caller]
pub(super) fn one_of(files: &[(&str, &str)]) -> String {
    let found = sites(files);
    assert_eq!(found.len(), 1, "{found:#?}");
    shown(&found[0])
}

/// Every case of a table, all failures at once.
#[track_caller]
pub(super) fn table(path: &str, cases: &[(&str, &str, &str)]) {
    let mut wrong = Vec::new();
    for (name, source, want) in cases {
        let got = all(path, source);
        if got != [want.to_string()] {
            wrong.push(format!("{name}: want [{want}], got {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// `source` around a call in a TypeScript handler, with an OpenAI client.
pub(super) fn openai_ts(body: &str) -> String {
    format!(
        "import OpenAI from \"openai\";\nconst openai = new OpenAI();\nexport async function ask(q: string) {{\n{body}\n}}\n"
    )
}

/// `source` around a call in a Python function, with an OpenAI client.
pub(super) fn openai_py(body: &str) -> String {
    format!("from openai import OpenAI\nclient = OpenAI()\ndef ask(q):\n{body}\n")
}
