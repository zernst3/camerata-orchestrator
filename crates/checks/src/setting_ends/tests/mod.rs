//! Each planted fault has a correct twin, and each doubt ends as "not compared" with its reason.

mod code_shapes;
mod differences;
mod eighth_look;
mod eleventh_look;
mod example_files;
mod fifth_look;
mod final_run;
mod fourteenth_look;
mod fresh_apps;
mod handed_over;
mod last_look;
mod missing;
mod ninth_look;
mod on_demand;
mod places;
mod probes;
mod python;
mod review;
mod second_review;
mod seventh_look;
mod silent;
mod sixth_look;
mod slips;
mod started;
mod tenth_look;
mod third_look;
mod third_review;
mod thirteenth_look;
mod twelfth_look;
mod values;
mod values_elsewhere;

use super::form::Comparison;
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
    assert_eq!(
        found.names,
        found.agree
            + found.given
            + found.not_needed
            + found.other_names.len()
            + found.missing.len()
            + found.not_compared.len()
            + found.left_out.len()
            + found.not_stated,
        "every name of a package is counted once: {found:#?}"
    );
    found
}

/// The result in short lines.
pub(super) fn lines(found: &Comparison) -> Vec<String> {
    use crate::ends_shared::spot;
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
    let missing = found.missing.iter().map(|m| {
        let how = if m.to_start { "to start" } else { "somewhere" };
        format!("missing: {} @ {}, {how}", m.name.as_str(), spot(&m.at[0]))
    });
    let left_out = found.left_out.iter();
    let left_out = left_out.map(|n| format!("left out: {}: {}", n.name.as_str(), n.why.words()));
    let all = other.chain(missing).chain(open).chain(left_out);
    all.collect()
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

/// How often `src/app.ts` reads `MAIL_API_KEY`.
pub(super) fn reads(code: &str) -> usize {
    let files = owned(&[("src/app.ts", code)]);
    let ends = read(&view(&files));
    let is_it = |r: &&super::form::Read| r.name.as_str() == "MAIL_API_KEY";
    ends.reads.iter().filter(is_it).count()
}

pub(super) const SILENT: [&str; 0] = [];
pub(super) const SEND: &str = "export const send = () => mail(process.env.MAIL_API_KEY!);";
