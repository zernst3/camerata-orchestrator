//! Each planted fault has a correct twin, and each doubt ends as "not compared" with its reason.

mod code_shapes;
mod differences;
mod example_files;
mod silent;
mod values;

use super::form::{Comparison, Need, Quiet};
use super::{in_repo, read};
use crate::arch_checker::RepoView;

pub(super) fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect()
}

pub(super) fn view(files: &[(String, String)]) -> RepoView<'_> {
    RepoView {
        spec: "acme/shop",
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    }
}

pub(super) fn compared(files: &[(&str, &str)]) -> Comparison {
    compared_in(files, true)
}

pub(super) fn compared_in(files: &[(&str, &str)], files_whole: bool) -> Comparison {
    let files = owned(files);
    let found = in_repo(&view(&files), files_whole, true).expect("it is switched on");
    let quiet: usize = found.quiet.values().sum();
    assert_eq!(
        found.names,
        found.agree
            + quiet
            + found.missing.len()
            + found.other_names.len()
            + found.not_compared.len(),
        "every name is counted once: {found:#?}"
    );
    found
}

/// The result in short lines.
pub(super) fn lines(found: &Comparison) -> Vec<String> {
    let spot = |p: &crate::client_server::Place| format!("{}:{}", p.file, p.line);
    let missing = found.missing.iter().map(|m| {
        format!(
            "missing: {} @ {} and {}",
            m.name.as_str(),
            spot(&m.at[0]),
            spot(&m.example)
        )
    });
    let other = found.other_names.iter().map(|o| {
        format!(
            "other name: {} @ {} and {} @ {}",
            o.read.as_str(),
            spot(&o.at[0]),
            o.set.as_str(),
            spot(&o.set_at)
        )
    });
    let open = found
        .not_compared
        .iter()
        .map(|n| format!("not compared: {}: {}", n.name.as_str(), n.why.words()));
    missing.chain(other).chain(open).collect()
}

/// An app that reads `code` beside two settings the example names, with `more` files.
pub(super) fn app(code: &str, more: &[(&str, &str)]) -> Comparison {
    let mut files = vec![
        (".env.example", "SHOP_URL=\nSHOP_KEY=\n"),
        (
            "src/base.ts",
            "export const a = new Shop(process.env.SHOP_URL!, process.env.SHOP_KEY!);",
        ),
        ("src/app.ts", code),
    ];
    files.extend_from_slice(more);
    compared(&files)
}

/// How `src/app.ts` reads `MAIL_API_KEY`, or nothing when it does not.
pub(super) fn need(code: &str) -> Vec<Need> {
    let files = owned(&[("src/app.ts", code)]);
    let ends = read(&view(&files));
    ends.reads
        .iter()
        .filter(|r| r.name.as_str() == "MAIL_API_KEY")
        .map(|r| r.need)
        .collect()
}

pub(super) fn quiet(found: &Comparison, why: Quiet) -> usize {
    found.quiet.get(&why).copied().unwrap_or_default()
}

pub(super) const SILENT: [&str; 0] = [];
pub(super) const SEND: &str = "export const send = () => mail(process.env.MAIL_API_KEY!);";
