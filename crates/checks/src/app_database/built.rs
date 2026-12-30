//! Files that a tool built out of others: `public/assets/index-DkQ3x9aB.js`. The files they were
//! built from say the same, so they are not read, and the coverage line says so.

use camerata_api_types::app_database::{Place, RepoDatabase};

const BUILT: &str = "files that a tool built out of others,";

/// Files shorter than this cost little.
const LONG: usize = 20_000;

/// So many signs in a line, on average, are written by no hand.
const LONG_LINES: usize = 1_000;

fn is_built(path: &str, text: &str) -> bool {
    let ends = [".js", ".mjs", ".cjs"];
    let is_script = ends.iter().any(|end| path.ends_with(end));
    is_script && text.len() > LONG && text.len() / text.lines().count().max(1) > LONG_LINES
}

/// The files without the built ones, or `None` when there are none.
pub(super) fn without(files: &[(String, String)]) -> Option<Vec<(String, String)>> {
    let has_some = files.iter().any(|(path, text)| is_built(path, text));
    let kept = files.iter().filter(|(path, text)| !is_built(path, text));
    has_some.then(|| kept.cloned().collect())
}

/// Say in the coverage line which files are left out.
pub(super) fn say(files: &[(String, String)], found: &mut RepoDatabase) {
    for (path, _) in files.iter().filter(|(path, text)| is_built(path, text)) {
        let place = Place {
            path: path.clone(),
            line: 1,
            end_line: 1,
        };
        found.leave_out(BUILT, &place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_file_is_told_by_its_lines() {
        let built = "a=function(){return 1};".repeat(2_000);
        assert!(is_built("public/assets/index-DkQ3x9aB.js", &built));
        assert!(!is_built("src/list.ts", &built));
        let by_hand = "export const a = 1;\n".repeat(2_000);
        assert!(!is_built("src/list.js", &by_hand));
    }
}
