//! Copies that the clone rules call correct although the code is the same: copies in programs
//! that cannot import from each other (a Supabase edge function and the web app, two apps with no
//! shared package), copies in examples, and a hint in the browser next to the server that decides.
//!
//! ARCH-NAMING-ONE-CONCEPT-1 is about upkeep, so such a copy is dropped. In
//! ARCH-SINGLE-SOURCE-LOGIC-1 the decision may be a price or a permission, so there the candidate
//! stays and carries the reason, and its findings are held for a person instead of asserted.

use crate::dead_code_checker::exclusions::is_copied_component;
use crate::dead_code_checker::manifests::Packages;
use crate::extract::clone::{CloneFamily, CodeSpan};
use crate::extract::lang_for_path;
use crate::extract::SourceLang;
use crate::ui_dates::place::{self, Place};

use super::context::Ctx;

const EXAMPLE_FOLDERS: &[&str] = &["examples", "example", "samples"];

/// The folder of the example that holds `path`.
fn example_folder(path: &str) -> Option<&str> {
    let mut end = 0;
    for segment in path.split('/') {
        end += segment.len();
        if end < path.len() && EXAMPLE_FOLDERS.contains(&segment) {
            return Some(&path[..end]);
        }
        end += 1;
    }
    None
}

/// The folder that holds the edge functions `path` belongs to: they share code with each other
/// and with nothing else.
fn edge_functions(path: &str) -> Option<&str> {
    const FOLDER: &str = "supabase/functions";
    path.find(&format!("{FOLDER}/"))
        .filter(|at| *at == 0 || path.as_bytes()[at - 1] == b'/')
        .map(|at| &path[..at + FOLDER.len()])
}

/// Whether a module could be written once and imported by both files.
fn can_share(packages: &Packages, a: &str, b: &str) -> bool {
    if example_folder(a).is_some() || example_folder(b).is_some() {
        return false;
    }
    if edge_functions(a) != edge_functions(b) {
        return false;
    }
    let is_ecma = |path: &str| {
        matches!(
            lang_for_path(path),
            Some(SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript)
        )
    };
    // Python and Rust packages of one repository can depend on each other by path.
    if edge_functions(a).is_some() || !is_ecma(a) || !is_ecma(b) {
        return true;
    }
    packages.share_code(a, b)
}

/// The members that have another copy, in another file, they could share code with.
fn shareable_members(packages: &Packages, members: &[CodeSpan]) -> Vec<CodeSpan> {
    members
        .iter()
        .filter(|m| {
            members
                .iter()
                .any(|o| o.file != m.file && can_share(packages, &m.file, &o.file))
        })
        .cloned()
        .collect()
}

/// The family with only `members`, or `None` when they are not in two files any more.
fn with_members(family: &CloneFamily, members: Vec<CodeSpan>) -> Option<CloneFamily> {
    let mut paths: Vec<&str> = members.iter().map(|m| m.file.as_str()).collect();
    paths.dedup();
    let distinct_files = u32::try_from(paths.len()).unwrap_or(u32::MAX);
    (distinct_files >= 2).then(|| CloneFamily {
        distinct_files,
        members,
        ..family.clone()
    })
}

/// The family without the copies that no other copy could share code with.
pub(super) fn within_reach(packages: &Packages, family: &CloneFamily) -> Option<CloneFamily> {
    with_members(family, shareable_members(packages, &family.members))
}

/// The family without the components that a tool copied into the project (`components/ui`, where
/// shadcn/ui writes them): UI-SHARED-PRIMITIVE-1 calls those copies correct.
pub(super) fn without_copied_components(family: &CloneFamily) -> Option<CloneFamily> {
    let own = family
        .members
        .iter()
        .filter(|m| !is_copied_component(&m.file))
        .cloned()
        .collect();
    with_members(family, own)
}

/// Why the rule on decisions calls these copies correct, as the end of "correct because ..".
pub(super) fn correct_reason(
    ctx: &mut Ctx<'_>,
    packages: &Packages,
    members: &[CodeSpan],
) -> Option<&'static str> {
    if members.iter().any(|m| example_folder(&m.file).is_some())
        && shareable_members(packages, members).is_empty()
    {
        return Some("a copy in an example is not part of the program");
    }
    if shareable_members(packages, members).is_empty() {
        return Some("the copies are in programs that can't import from each other");
    }
    let mut files: Vec<&str> = members.iter().map(|m| m.file.as_str()).collect();
    files.dedup();
    let [a, b] = files[..] else {
        return None;
    };
    let mut side = |path: &str| -> Option<Place> {
        let tree = ctx.tree(path)?;
        let source = ctx.source(path)?;
        if place::is_client_component(source) {
            return Some(Place::Browser);
        }
        Some(place::of_file(path, source, &tree, packages))
    };
    matches!(
        (side(a)?, side(b)?),
        (Place::Browser, Place::Server) | (Place::Server, Place::Browser)
    )
    .then_some("one copy may be a hint in the browser, next to the server that decides")
}
