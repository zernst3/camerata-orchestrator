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
use camerata_checks::client_server::app_calls;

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
    let map = app_calls(&RepoView {
        spec: "local/folder",
        files: &files,
    });
    if list {
        for call in &map.side.calls {
            println!("{call:?}");
        }
        for written in &map.side.written {
            println!("{written:?}");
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
