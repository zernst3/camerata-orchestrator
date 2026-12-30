//! Each planted fault has a correct twin, and each doubt ends as "not compared" with its reason.

mod base_path;
mod called_workflows;
mod calls_with_parts;
mod checkouts;
mod crontab;
mod differences;
mod doubt;
mod final_run;
mod hidden_starts;
mod hosts;
mod last_look;
mod named_tests;
pub(crate) mod proof_apps;
mod review;
mod second_review;
mod starts;
mod third_review;

use super::form::{Again, Comparison, Kind};
use super::in_repo;
use crate::arch_checker::RepoView;
use crate::client_server::Place;
use crate::ends_shared::spot;

pub(super) const NEXT: (&str, &str) = ("package.json", r#"{"dependencies":{"next":"16"}}"#);
pub(super) const GET: &str = "export async function GET() { return Response.json({}); }";
pub(super) const POST: &str = "export async function POST() { return Response.json({}); }";

pub(super) fn cron(path: &str) -> String {
    format!(
        "{{\n  \"crons\": [\n    {{ \"path\": \"{path}\", \"schedule\": \"0 3 * * *\" }}\n  ]\n}}"
    )
}

pub(crate) fn compared(files: &[(&str, &str)]) -> Comparison {
    compared_in(files, true)
}

pub(super) fn compared_in(files: &[(&str, &str)], files_whole: bool) -> Comparison {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    let repo = RepoView {
        spec: "acme/shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    };
    let found = in_repo(&repo, files_whole, true).expect("it is switched on");
    assert_eq!(
        found.calls,
        found.agree + found.differences.len() + found.not_compared.len(),
        "every call is counted once: {found:#?}"
    );
    found
}

/// The result in short lines.
pub(crate) fn lines(found: &Comparison) -> Vec<String> {
    let or = |p: &Option<Place>| p.as_ref().map_or("-".to_string(), spot);
    let differences = found.differences.iter().map(|d| {
        let kind = match &d.kind {
            Kind::NoRoute => "no route".to_string(),
            Kind::Method { taken } => format!("takes only {}", taken.join("|")),
            Kind::Redirected(Again::SlashMissing) => "redirected to the slash".to_string(),
            Kind::Redirected(Again::SlashTooMany) => "redirected without the slash".to_string(),
            Kind::Redirected(Again::Rule) => "redirected by a rule".to_string(),
            Kind::OnlyPage => "only a page".to_string(),
            Kind::PrefixLeftOut { prefix } => format!("without {prefix}"),
        };
        format!(
            "{kind}: {} @ {} and {}",
            d.address,
            spot(&d.at),
            or(&d.other)
        )
    });
    let open = found.not_compared.iter().map(|n| {
        let address = n.address.as_deref().unwrap_or("(not shown)");
        format!("not compared: {address}: {}", n.why.words())
    });
    let beside = found.beside.iter().map(|n| {
        let address = n.address.as_deref().unwrap_or("(not shown)");
        format!("agrees: {address}: {}", n.why.words())
    });
    differences.chain(open).chain(beside).collect()
}

/// A Next.js app with `entry` as its one entry of the newer key.
pub(super) fn scheduled(entry: &str, more: &[(&str, &str)]) -> Vec<String> {
    let json = format!("{{\n  \"schedules\": {{\n    \"carts\": {entry}\n  }}\n}}");
    let mut files = vec![NEXT, ("vercel.json", json.as_str())];
    files.extend_from_slice(more);
    let found = compared(&files);
    assert_eq!(found.calls, 1, "the schedule was read");
    lines(&found)
}

/// A Next.js app with one schedule: `path`, and the files beside it.
pub(super) fn next(path: &str, more: &[(&str, &str)]) -> Vec<String> {
    let cron = cron(path);
    let mut files = vec![NEXT, ("vercel.json", cron.as_str())];
    files.extend_from_slice(more);
    let found = compared(&files);
    // So "nothing found" always means "compared and right".
    assert_eq!(found.calls, 1, "the schedule was read");
    lines(&found)
}

const SILENT: [&str; 0] = [];
