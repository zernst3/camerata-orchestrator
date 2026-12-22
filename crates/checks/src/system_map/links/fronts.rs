//! `middleware.ts` and `proxy.ts` of Next.js: their code runs before every page and every address
//! that their `matcher` lets through, so what it reaches is reached from each of them.

use super::Sources;
use crate::client_server::server::in_front;
use crate::client_server::server::next::stands_in_front;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::Program;

/// One such file.
struct Front {
    path: String,
    /// The folder of the app.
    folder: String,
    /// The addresses it runs for, each with the first segments that it leaves out.
    matched: Vec<(Pattern, Vec<String>)>,
}

pub(super) struct Fronts(Vec<Front>);

pub(super) fn read(program: &Program<'_>, sources: &Sources<'_>) -> Fronts {
    let mut out = Vec::new();
    for (path, _) in sources.files {
        let Some(file) = program.file_at(path).filter(|_| stands_in_front(path)) else {
            continue;
        };
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let folder = folder.strip_suffix("src").unwrap_or(folder);
        let folder = folder.trim_end_matches('/');
        // A file of this name deeper in the code is one like any other.
        let is_app = |s: &super::Screen| router_of(&s.path) == Some(folder);
        let of_package = sources.services.folder_of(path) == folder;
        if of_package || sources.screens.iter().any(is_app) {
            out.push(Front {
                path: path.clone(),
                folder: folder.to_string(),
                matched: in_front::matched(program, file),
            });
        }
    }
    Fronts(out)
}

/// The folder above the `app` or `pages` folder that `path` is in.
fn router_of(path: &str) -> Option<&str> {
    let mut at = 0;
    for segment in path.split('/') {
        if matches!(segment, "app" | "pages") {
            let folder = path[..at].trim_end_matches('/');
            let folder = folder.strip_suffix("src").unwrap_or(folder);
            return Some(folder.trim_end_matches('/'));
        }
        at += segment.len() + 1;
    }
    None
}

impl Fronts {
    /// The files whose code runs before the page or the address in the file `path`.
    pub(super) fn before<'f>(
        &'f self,
        path: &'f str,
        pattern: &'f Pattern,
    ) -> impl Iterator<Item = &'f str> {
        let of_app = move |f: &&Front| router_of(path) == Some(&f.folder) && f.runs_for(pattern);
        self.0.iter().filter(of_app).map(|f| f.path.as_str())
    }
}

impl Front {
    fn runs_for(&self, pattern: &Pattern) -> bool {
        let first = pattern.0.first();
        self.matched.iter().any(|(below, except)| {
            let is_left_out = |name: &String| first == Some(&Part::Text(name.clone()));
            pattern.may_lie_below(below) && !except.iter().any(is_left_out)
        })
    }
}

/// `/orders/[id]`
pub(super) fn pattern_of(name: &str) -> Pattern {
    let segments = name.split('/').filter(|s| !s.is_empty());
    let part = |segment: &str| match segment {
        s if s.starts_with("[[...") => Part::ManyOrNone,
        s if s.starts_with("[...") => Part::Many,
        s if s.starts_with('[') => Part::One,
        s => Part::Text(s.to_string()),
    };
    Pattern(segments.map(part).collect())
}
