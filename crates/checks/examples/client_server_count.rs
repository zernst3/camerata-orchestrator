//! Count what the map of an app and its server reads in a folder (#1640, step 4 of the design in
//! `docs/design/2026-12-22_client-server-contract.md`):
//!
//! ```text
//! cargo run -p camerata-checks --example client_server_count -- <folder>
//! ```
//!
//! Prints counts only. With `--list` it prints every call, for a check by hand on this machine.
//! It reads files and runs nothing.

use std::collections::BTreeMap;
use std::path::Path;

use camerata_checks::arch_checker::RepoView;
use camerata_checks::client_server::address::Base;
use camerata_checks::client_server::compare;
use camerata_checks::client_server::matching::Outcome;

/// Files past this size are data or built code, as in the inspection.
const MAX_BYTES: u64 = 1_000_000;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let list = arguments.iter().any(|a| a == "--list");
    let Some(folder) = arguments.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("usage: client_server_count <folder> [--list]");
        return;
    };
    let mut files = Vec::new();
    read_folder(Path::new(folder), "", &mut files);
    files.sort();
    let repo = RepoView {
        spec: "local/folder",
        files: &files,
    };
    let held = compare(&repo, true);
    let (map, servers) = (&held.app, &held.servers);
    if list {
        for call in &map.side.calls {
            println!("{call:?}");
        }
        for result in &held.results {
            let place = &map.side.calls[result.call].place;
            let outcome = match &result.outcome {
                Outcome::NotCompared(why) => format!("not compared: {why}"),
                outcome => format!("{outcome:?}"),
            };
            println!("result {}:{} {outcome}", place.file, place.line);
        }
        for written in &map.side.written {
            println!("{written:?}");
        }
        for service in &servers.services {
            println!("service {:?} {:?}", service.folder, service.frameworks);
            for route in &service.routes {
                println!(
                    "  {:?} {} {}:{} needs {:?} gives {:?}",
                    route.methods,
                    route.pattern.shown(),
                    route.place.file,
                    route.place.line,
                    route.needs,
                    route.gives
                );
            }
            for open in &service.opens {
                println!(
                    "  open {} {:?} {:?}",
                    open.below.shown(),
                    open.why,
                    open.place
                );
            }
            println!(
                "  ports {:?}, rewrites {:?}",
                service.ports, service.rewrites
            );
        }
    }
    let mut bases: BTreeMap<&str, usize> = BTreeMap::new();
    for address in map.side.calls.iter().flat_map(|c| &c.addresses) {
        let kind = match &address.base {
            Base::SameOrigin => "same origin",
            Base::Local { .. } => "local",
            Base::Setting(_) => "setting",
            Base::Host(_) => "another host",
            Base::SupabaseFunction => "supabase function",
            Base::NotShown(_) => "not shown",
        };
        *bases.entry(kind).or_default() += 1;
    }
    println!("files: {}", files.len());
    println!("calls: {}", map.side.calls.len());
    println!("addresses: {bases:?}");
    println!("checked by the compiler: {:?}", map.side.typed);
    println!("written and not read as a call: {}", map.side.written.len());
    println!("files not read or only in part: {}", map.unread.len());
    for (number, service) in servers.services.iter().enumerate() {
        let names: Vec<&str> = service.frameworks.iter().map(|f| f.name()).collect();
        println!(
            "server {}: {}, addresses {}, parts not read {}, over the limit {}",
            number + 1,
            names.join(" and "),
            service.routes.len(),
            service.opens.len(),
            service.over_limit
        );
    }
    let others: Vec<&str> = servers.others.iter().map(|o| o.name).collect();
    println!("servers known and not read: {others:?}");
    let counts = &held.counts;
    println!(
        "found {} = compared {} + not compared {} + outside {} + checked by the compiler {}",
        counts.found,
        counts.compared,
        counts.not_compared.values().sum::<usize>(),
        counts.outside,
        counts.typed
    );
    println!(
        "of the compared: missing address {}, wrong method {}",
        counts.missing, counts.wrong_method
    );
    for (why, count) in &counts.not_compared {
        println!("  not compared, {why}: {count}");
    }
    for (why, count) in &counts.address_only {
        println!("  only the address compared, {why}: {count}");
    }
}

fn read_folder(folder: &Path, prefix: &str, files: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A link may lead out of the folder: `file_type` does not follow it.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = format!("{prefix}{name}");
        if kind.is_dir() {
            if !matches!(name.as_str(), ".git" | "node_modules") {
                read_folder(&entry.path(), &format!("{path}/"), files);
            }
        } else if kind.is_file() && entry.metadata().is_ok_and(|m| m.len() <= MAX_BYTES) {
            if let Ok(text) = std::fs::read_to_string(entry.path()) {
                files.push((path, text));
            }
        }
    }
}
