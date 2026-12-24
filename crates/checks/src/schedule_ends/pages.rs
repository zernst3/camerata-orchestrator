//! The pages of a Next.js app. A schedule may call one to keep it warm, and `client_server` lists
//! only what gives data, so without this a page would look like a missing route.

use super::form::Route;
use crate::client_server::server::packages::below;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::Methods;
use crate::client_server::Place;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

pub(super) fn read(files: &[(String, String)], folder: &str) -> Vec<Route> {
    files
        .iter()
        .filter(|(path, _)| !skipped(path))
        .filter_map(|(path, _)| {
            let inner = below(path, folder)?;
            let pattern = address(inner.strip_prefix("src/").unwrap_or(inner))?;
            Some(Route {
                methods: Methods::of(["GET"]),
                pattern,
                place: Place::top(path),
            })
        })
        .collect()
}

fn address(path: &str) -> Option<Pattern> {
    let (stem, ending) = path.rsplit_once('.')?;
    if !matches!(ending, "tsx" | "jsx" | "ts" | "js" | "mdx" | "md") {
        return None;
    }
    if let Some(inner) = stem.strip_prefix("app/") {
        let is_page = inner == "page" || inner.ends_with("/page");
        return is_page.then(|| pattern(directory_of(inner)));
    }
    let inner = stem.strip_prefix("pages/")?;
    // `pages/api` holds routes, and `_app` and `_document` are no pages.
    if inner == "api" || inner.starts_with("api/") || inner.starts_with('_') {
        return None;
    }
    let inner = match inner.strip_suffix("index") {
        Some(folder) if folder.is_empty() || folder.ends_with('/') => folder,
        _ => inner,
    };
    Some(pattern(inner))
}

fn pattern(folder: &str) -> Pattern {
    let parts = folder
        .split('/')
        .filter(|s| !s.is_empty() && !s.starts_with('@'))
        .filter(|s| !(s.starts_with('(') && s.ends_with(')')))
        .map(|segment| {
            if segment.starts_with("[[...") {
                Part::ManyOrNone
            } else if segment.starts_with("[...") {
                Part::Many
            } else if segment.starts_with('[') {
                Part::One
            } else {
                Part::Text(segment.to_string())
            }
        })
        .collect();
    Pattern(parts)
}
