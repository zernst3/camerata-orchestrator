//! Which files of the repository run in one program. Code that changes something every file
//! shares (`axios.defaults`, the page's `fetch`) changes it for the programs it is part of, and
//! not for the server next door or for the tool beside a library.
//!
//! A program is a package (the folder of a `package.json`) that no other package imports, with
//! every file it loads. All files of that package itself count as loaded, because a framework
//! loads files that no file imports. Of a package it imports only the files its imports lead to.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{FileId, Program};

/// Steps taken to find the programs. Past it the repository is taken to be one program.
const MAX_STEPS: usize = 5_000_000;

#[derive(Debug, Default)]
pub(crate) struct Programs {
    /// The programs each file is part of. `None` when the repository is taken as one.
    of_file: Option<Vec<BTreeSet<usize>>>,
}

impl Programs {
    /// Read the programs from the imports and from every `package.json` of the repository.
    pub(super) fn read(program: &Program<'_>, manifests: &[(&str, &str)]) -> Self {
        let mut folders: HashMap<&str, usize> = HashMap::from([("", 0)]);
        let mut names: HashMap<String, usize> = HashMap::new();
        for (path, text) in manifests {
            let next = folders.len();
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            let id = *folders.entry(folder).or_insert(next);
            let manifest = serde_json::from_str::<serde_json::Value>(text).ok();
            let name = manifest.as_ref().and_then(|m| m.get("name")?.as_str());
            names.extend(name.map(|n| (n.to_string(), id)));
        }
        let packages: Vec<usize> = program
            .paths
            .iter()
            .map(|path| nearest(path, &folders))
            .collect();
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); folders.len()];
        for (file, package) in packages.iter().enumerate() {
            members[*package].push(file);
        }
        // What each file loads: files, and packages whose entry is a built file as a whole.
        let mut loads: Vec<Vec<usize>> = vec![Vec::new(); packages.len()];
        let mut imports: Vec<HashSet<usize>> = vec![HashSet::new(); folders.len()];
        for (file, module) in program.files() {
            let from = file.0 as usize;
            for specifier in module.specifiers() {
                if let Some(found) = program.import(file, specifier) {
                    loads[from].push(found.0 as usize);
                    imports[packages[from]].insert(packages[found.0 as usize]);
                } else if let Some(package) = named(specifier, &names) {
                    loads[from].extend(&members[package]);
                    imports[packages[from]].insert(package);
                }
            }
        }
        let mut left = MAX_STEPS;
        let tops = tops(&imports, &mut left);
        let mut of_file: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); packages.len()];
        for top in tops {
            let mut open = members[top].clone();
            while let Some(file) = open.pop() {
                if left == 0 {
                    return Self::default();
                }
                left -= 1;
                if of_file[file].insert(top) {
                    open.extend(&loads[file]);
                }
            }
        }
        for (file, programs) in of_file.iter_mut().enumerate() {
            if programs.is_empty() {
                // No program loads it: a tool or a test beside a library.
                programs.insert(packages[file]);
            }
        }
        program.work.add((MAX_STEPS - left) as u64);
        Self {
            of_file: Some(of_file),
        }
    }

    /// Whether both files can run in one program.
    pub(crate) fn meet(&self, one: FileId, other: FileId) -> bool {
        let Some(of_file) = &self.of_file else {
            return true;
        };
        let programs = |file: FileId| of_file.get(file.0 as usize);
        match (programs(one), programs(other)) {
            (Some(one), Some(other)) => !one.is_disjoint(other),
            _ => true,
        }
    }
}

/// The packages that no other package imports. Of packages that import each other in a circle and
/// that nothing outside the circle imports, each is one.
fn tops(imports: &[HashSet<usize>], left: &mut usize) -> Vec<usize> {
    let reach = |start: usize, left: &mut usize| {
        let mut reached = HashSet::from([start]);
        let mut open = vec![start];
        while let Some(one) = open.pop() {
            for next in &imports[one] {
                *left = left.saturating_sub(1);
                if *left > 0 && reached.insert(*next) {
                    open.push(*next);
                }
            }
        }
        reached
    };
    let reached: Vec<HashSet<usize>> = (0..imports.len()).map(|p| reach(p, left)).collect();
    (0..imports.len())
        .filter(|package| {
            let from_above = |other: usize| {
                reached[other].contains(package) && !reached[*package].contains(&other)
            };
            !(0..imports.len()).any(from_above)
        })
        .collect()
}

/// The package a file belongs to: the nearest folder with a `package.json`.
fn nearest(path: &str, folders: &HashMap<&str, usize>) -> usize {
    let mut folder = path;
    while let Some((outer, _)) = folder.rsplit_once('/') {
        if let Some(id) = folders.get(outer) {
            return *id;
        }
        folder = outer;
    }
    0
}

/// The package `@acme/api/rates` or `money` names.
fn named(specifier: &str, names: &HashMap<String, usize>) -> Option<usize> {
    let mut name = specifier;
    loop {
        if let Some(id) = names.get(name) {
            return Some(*id);
        }
        name = name.rsplit_once('/')?.0;
    }
}
