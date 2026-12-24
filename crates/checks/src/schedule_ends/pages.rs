//! The pages of a Next.js app. A schedule may call one to keep it warm, and `client_server` lists
//! only what gives data, so without this a page would look like a missing route. The same holds for
//! the files in `public` and for those that describe a page, such as `app/opengraph-image.tsx`
//! (<https://nextjs.org/docs/app/api-reference/file-conventions/metadata>).

use super::form::{Open, Route, Why};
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
        .filter_map(|(path, text)| {
            let inner = below(path, folder)?;
            let in_app = inner.strip_prefix("src/").unwrap_or(inner);
            let pattern = address(in_app)
                .or_else(|| describing(in_app).filter(|_| !makes_many(text)))
                .or_else(|| inner.strip_prefix("public/").map(written))?;
            Some(Route {
                methods: Methods::of(["GET"]),
                pattern,
                place: Place::top(path),
                only_html: false,
            })
        })
        .collect()
}

/// What the files of an app may answer without a route saying so: a page in `public` that a host
/// may serve without its ending, the whole folder where the framework leaves it to the host, and
/// the many pictures or maps one file may make.
pub(super) fn opens(files: &[(String, String)], folder: &str, is_next: bool) -> Vec<Open> {
    let open = |below, why, path: &str| Open {
        below,
        except: Vec::new(),
        why,
        place: Some(Place::top(path)),
    };
    files
        .iter()
        .filter_map(|(path, text)| {
            let inner = below(path, folder)?;
            if let Some(file) = inner.strip_prefix("public/") {
                let page = file.strip_suffix(".html");
                return match page {
                    Some(page) => Some(open(written(page), Why::MayBeAFile, path)),
                    None => (!is_next).then(|| open(written(file), Why::MayBeAFile, path)),
                };
            }
            if !is_next || !makes_many(text) {
                return None;
            }
            let mut below = describing(inner.strip_prefix("src/").unwrap_or(inner))?;
            // `/sitemap/3.xml`.
            if let Some(Part::Text(last)) = below.0.last_mut() {
                *last = last.trim_end_matches(".xml").to_string();
            }
            Some(open(below, Why::PartNotRead, path))
        })
        .collect()
}

/// Whether a file makes several pictures or maps, with addresses that only the running app knows.
fn makes_many(text: &str) -> bool {
    text.contains("generateImageMetadata") || text.contains("generateSitemaps")
}

/// The address of a file that is served as it is.
fn written(path: &str) -> Pattern {
    Pattern(path.split('/').map(|s| Part::Text(s.to_string())).collect())
}

/// The address of a file in `app` that describes a page: a picture or a list for robots. A picture
/// as code has no ending in its address.
fn describing(path: &str) -> Option<Pattern> {
    let inner = path.strip_prefix("app/")?;
    let (stem, ending) = inner.rsplit_once('.')?;
    let name = stem.rsplit('/').next().unwrap_or(stem);
    let is_code = matches!(ending, "ts" | "tsx" | "js" | "jsx");
    let kind = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let file = match kind {
        "icon" | "apple-icon" | "opengraph-image" | "twitter-image" if is_code => name.to_string(),
        "icon" | "apple-icon" | "opengraph-image" | "twitter-image" | "favicon" => {
            format!("{name}.{ending}")
        }
        "sitemap" => "sitemap.xml".to_string(),
        "robots" => "robots.txt".to_string(),
        "manifest" if ending == "json" => "manifest.json".to_string(),
        "manifest" => "manifest.webmanifest".to_string(),
        _ => return None,
    };
    let mut found = pattern(directory_of(inner));
    found.0.push(Part::Text(file));
    Some(found)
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
