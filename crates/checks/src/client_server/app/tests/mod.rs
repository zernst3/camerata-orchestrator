//! The app side, shape by shape. Every shape has a case that must be read and a twin that must
//! not be: the same words in code that makes no request, or a value the code does not show.

mod bounds;
pub(in crate::client_server) mod cases;
mod clients;
mod escapes;
mod every_step;
mod fields;
mod names;
mod on_the_way;
mod replaced;
mod shapes;
mod undetermined;
mod wrappers;

use crate::arch_checker::RepoView;
use crate::client_server::address::{Address, Base, NotShown};
use crate::client_server::app::AppCall;
use crate::client_server::{app_calls, AppMap};

pub(super) fn map(files: &[(&str, &str)]) -> AppMap {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    app_calls(&RepoView {
        spec: "acme/shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn shown(address: &Address) -> String {
    let path = address.shown_path();
    let slash = if address.trailing_slash { "/" } else { "" };
    match &address.base {
        Base::SameOrigin => format!("{path}{slash}"),
        Base::Local { port, setting } => {
            let port = port.map_or("?".to_string(), |p| p.to_string());
            let setting = setting.as_ref().map_or(String::new(), |s| format!("{s}="));
            format!("[{setting}local:{port}]{path}{slash}")
        }
        Base::Setting(name) => format!("[{name}]{path}{slash}"),
        Base::Host(host) => format!("[//{host}]{path}{slash}"),
        Base::SupabaseFunction => format!("[function]{path}{slash}"),
        Base::NotShown(NotShown::RunTime) => "run time".to_string(),
        Base::NotShown(NotShown::Changed) => "changed".to_string(),
        Base::NotShown(NotShown::Undecodable) => "undecodable".to_string(),
    }
}

/// A call in one line: `orders.ts:3 POST /api/orders`.
pub(super) fn line(call: &AppCall) -> String {
    let methods = call
        .methods
        .as_ref()
        .map_or("?".to_string(), |m| m.join("|"));
    let addresses: Vec<String> = call.addresses.iter().map(shown).collect();
    format!(
        "{}:{} {methods} {}",
        call.place.file,
        call.place.line,
        addresses.join(" or ")
    )
}

pub(super) fn lines(files: &[(&str, &str)]) -> Vec<String> {
    map(files).side.calls.iter().map(line).collect()
}

/// The calls of one file called `a.ts`.
pub(super) fn one(source: &str) -> Vec<String> {
    lines(&[("a.ts", source)])
}

/// The only call of one file.
pub(super) fn call(source: &str) -> AppCall {
    let map = map(&[("a.tsx", source)]);
    assert_eq!(map.side.calls.len(), 1, "{:?}", map.side.calls);
    map.side.calls[0].clone()
}
