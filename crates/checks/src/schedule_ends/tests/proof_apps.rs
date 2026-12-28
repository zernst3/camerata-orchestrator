//! The two proof apps plant no fault of this kind, so every schedule must agree with its route. Their
//! `middleware.ts` gets the addresses under `/api/` too, and that is said beside each agreement.

use std::path::Path;

use super::{compared, lines};

/// Every text file of a proof app, with its path in the app.
pub(crate) fn proof_app(name: &str) -> Vec<(String, String)> {
    let apps = "../cli/tests/fixtures/arch-proof/apps";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(apps).join(name);
    let mut files = Vec::new();
    let mut open = vec![root.clone()];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let inside = path.strip_prefix(&root).unwrap();
                files.push((inside.to_string_lossy().replace('\\', "/"), text));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn every_schedule_of_the_shop_and_its_twin_agrees() {
    for (name, calls) in [("acme-arch-shop", 4), ("acme-arch-shop-right", 5)] {
        let files = proof_app(name);
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let found = compared(&files);
        let said = lines(&found);
        assert_eq!(said.len(), calls, "{name}: {said:?}");
        for line in &said {
            let is_remark = line.starts_with("agrees: /api/cron/")
                && line.ends_with(": code in front of the routes may answer the address first");
            assert!(is_remark, "{name}: {line}");
        }
        assert_eq!((found.calls, found.agree), (calls, calls), "{name}");
    }
}
