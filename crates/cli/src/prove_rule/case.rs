//! A case of one rule: `fault/` and `right/`, each with one folder per repository, and the key
//! beside them.
//!
//! The key is one of [`crate::arch_proof::key`] with `app = "fault"` and `twin = "right"`; each
//! place names its repository first (`acme-parcels/parcels/main.py`).
//!
//! A rule's folder is named after it. It is its one case, or it holds one folder for each case: the
//! same fault once harmless and once serious shows that the severity follows the code.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camerata_server::run_store::report_seal;

use crate::arch_proof::key::{parse_case_key, resolve, Accepted, Expect, Key, ResolvedKey};
use crate::arch_proof::ProofError;

/// The folder with the planted fault, and the name of the case's `app`.
pub const FAULT: &str = "fault";
/// The folder with the same code and the fault fixed, and the name of the case's `twin`.
pub const RIGHT: &str = "right";
/// The key's file, beside the two folders.
pub const KEY_FILE: &str = "key.toml";

/// Where the cases live in this repository: one folder for each rule ([`load`]).
pub fn cases_root() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/prove-rule/cases"
    ))
}

/// One case of a rule.
#[derive(Debug, Clone)]
pub struct Case {
    pub rule: String,
    /// The name of its folder under the rule's; empty when the rule's folder is its one case.
    pub name: String,
    pub folder: PathBuf,
    pub key: Key,
    pub resolved: ResolvedKey,
    /// What the case held when it was read: its files with their paths, and the key.
    pub hash: String,
}

impl Case {
    /// The severities the key accepts for the planted fault.
    pub fn accepted(&self) -> Accepted {
        let mut planted = self
            .key
            .cases
            .iter()
            .filter(|c| c.expect == Expect::Finding);
        planted.next().map(|c| c.accepted).unwrap_or_default()
    }

    /// The rule, with the case's name when it has one.
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.rule.clone()
        } else {
            format!("{}, case {}", self.rule, self.name)
        }
    }
}

/// Every file under `root`, relative to it with `/`, in name order.
pub fn files_under(root: &Path) -> std::io::Result<BTreeMap<String, Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(root, &path, out)?;
            } else {
                let name = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(name, std::fs::read(&path)?);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out)?;
    Ok(out)
}

/// The repositories of one side of a case, by name.
fn repositories(side: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(side)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.path().is_dir() {
            return Err(std::io::Error::other(format!(
                "{name} is a file; each side holds one folder for each repository"
            )));
        }
        names.push(name);
    }
    names.sort();
    Ok(names)
}

/// Read the cases of `rule` under `root`, in name order, at least one.
pub fn load(root: &Path, rule: &str) -> Result<Vec<Case>, ProofError> {
    let folder = root.join(rule);
    let fail = |problem: String| ProofError::Key {
        source: folder.display().to_string(),
        problem,
    };
    let mut inside: Vec<String> = std::fs::read_dir(&folder)
        .map_err(|e| fail(e.to_string()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    inside.sort();
    let is_a_side = |name: &String| name == FAULT || name == RIGHT;
    if folder.join(KEY_FILE).exists() || inside.iter().any(is_a_side) {
        if let Some(other) = inside.iter().find(|name| !is_a_side(name)) {
            return Err(fail(format!(
                "it is a case itself and holds the folder {other} too: give each case a folder"
            )));
        }
        return Ok(vec![load_one(folder, rule, "")?]);
    }
    if inside.is_empty() {
        return Err(fail("it holds no case".to_string()));
    }
    inside
        .iter()
        .map(|name| load_one(folder.join(name), rule, name))
        .collect()
}

/// Read one case and find every place of its key. Everything a judgement depends on is checked
/// here, so a case that cannot be judged is refused before a call is paid.
fn load_one(folder: PathBuf, rule: &str, name: &str) -> Result<Case, ProofError> {
    let file = folder.join(KEY_FILE);
    let source = file.display().to_string();
    let fail = |problem: String| ProofError::Key {
        source: source.clone(),
        problem,
    };
    let text = std::fs::read_to_string(&file).map_err(|e| fail(e.to_string()))?;
    let key = parse_case_key(&text, &source)?;
    if (key.app.as_str(), key.twin.as_str()) != (FAULT, RIGHT) {
        return Err(fail(format!(
            "app must be \"{FAULT}\" and twin \"{RIGHT}\""
        )));
    }
    match key.rules.as_slice() {
        [only] if only.id == rule => {}
        _ => return Err(fail(format!("it must list one rule, {rule}"))),
    }
    let count = |expect: Expect| key.cases.iter().filter(|c| c.expect == expect).count();
    if count(Expect::Finding) != 1 {
        return Err(fail("it must plant exactly one fault".to_string()));
    }
    if count(Expect::NoFinding) == 0 {
        return Err(fail("it has no correct look-alike".to_string()));
    }
    let repos =
        |side: &str| repositories(&folder.join(side)).map_err(|e| fail(format!("{side}: {e}")));
    let (fault, right) = (repos(FAULT)?, repos(RIGHT)?);
    if fault.is_empty() || fault != right {
        return Err(fail(format!(
            "{FAULT} and {RIGHT} must hold the same repositories, at least one: {fault:?} and {right:?}"
        )));
    }
    let resolved = resolve(&key, &folder)?;
    let mut held = text.into_bytes();
    for side in [FAULT, RIGHT] {
        for (name, bytes) in files_under(&folder.join(side)).map_err(|e| fail(e.to_string()))? {
            held.extend(format!("\0{side}/{name}\0{}\0", bytes.len()).into_bytes());
            held.extend(bytes);
        }
    }
    Ok(Case {
        rule: rule.to_string(),
        name: name.to_string(),
        folder,
        key,
        resolved,
        hash: report_seal(&held),
    })
}

/// The rules that have a case folder under `root`, in name order.
pub fn rules_with_a_case(root: &Path) -> Result<Vec<String>, ProofError> {
    let mut out: Vec<String> = std::fs::read_dir(root)
        .map_err(|e| ProofError::Key {
            source: root.display().to_string(),
            problem: e.to_string(),
        })?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    Ok(out)
}
