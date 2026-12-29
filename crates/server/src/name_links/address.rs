//! Addresses: whether a call and a route may meet, and the routes that a file's own path names.

use camerata_checks::message_ends::{Pattern, Piece};

use super::{Kind, NamedEnd, Side};

/// Whether a text is an address on a server of this project: a path, or a host and a path.
pub(super) fn is_one(name: &Pattern) -> bool {
    segments(name).iter().any(|s| s.is_some())
        && match name.pieces().first() {
            Some(Piece::Text(text)) => {
                text.starts_with('/') || text.contains("://") || !text.contains([' ', '.', ':'])
            }
            // `${BASE}/orders`
            Some(Piece::Open) => name.pieces().len() > 1,
            _ => false,
        }
}

/// A function of Supabase is called by its name alone. Its whole address is always the same.
pub(super) fn whole(name: Pattern) -> Pattern {
    match name.plain() {
        Some(text) if !text.contains('/') => Pattern::text(&format!("{FUNCTIONS}{text}")),
        _ => name,
    }
}

const FUNCTIONS: &str = "/functions/v1/";

/// The words of the path. `None` is a part that is only known at run time (`:id`, `{id}`, `${id}`).
fn segments(name: &Pattern) -> Vec<Option<String>> {
    let mut text = String::new();
    for (at, piece) in name.pieces().iter().enumerate() {
        match piece {
            Piece::Text(t) => text.push_str(t),
            // The base address says nothing about the path.
            _ if at == 0 => {}
            _ => text.push('\0'),
        }
    }
    let path = match text.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map_or("", |(_, path)| path),
        None => &text,
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            let open = s.contains('\0')
                || s.starts_with([':', '{', '[', '*', '$', '<'])
                || s.ends_with('}');
            (!open).then(|| s.to_ascii_lowercase())
        })
        .collect()
}

/// Whether a call and a route may meet. Either may lack the start of the path (a base address, a
/// mounted router), so the shorter one has to be the end of the longer one. One word that everybody
/// uses (`list`) links nothing.
pub(super) fn may_meet(a: &Pattern, b: &Pattern) -> bool {
    let (a, b) = (segments(a), segments(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let same = short
        .iter()
        .rev()
        .zip(long.iter().rev())
        .all(|(x, y)| match (x, y) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        });
    let words = short.iter().rev().zip(long.iter().rev());
    let shared = words.filter(|(x, y)| x.is_some() && x == y).count();
    same && (shared >= 2 || (shared == 1 && (short.len() == long.len() || short.len() >= 2)))
}

/// The address that a file answers because of where it stands.
pub(super) fn of_path(path: &str) -> Option<NamedEnd> {
    let route = next_route(path).or_else(|| supabase_function(path))?;
    Some(NamedEnd {
        kind: Kind::Address,
        side: Side::Receives,
        name: Pattern::text(&route),
        path: path.to_string(),
        line: 1,
    })
}

fn is_script(name: &str) -> bool {
    [".ts", ".tsx", ".js", ".jsx", ".mjs"]
        .iter()
        .any(|e| name.ends_with(e))
}

fn next_route(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let (file, folders) = parts.split_last()?;
    let shown = |folders: &[&str]| -> String {
        let kept = folders.iter().filter(|f| !f.starts_with(['(', '@']));
        kept.map(|f| format!("/{f}")).collect()
    };
    if is_script(file) && file.starts_with("route.") {
        let app = folders.iter().position(|f| *f == "app")?;
        return Some(shown(&folders[app + 1..])).filter(|r| !r.is_empty());
    }
    if is_script(file) && file.starts_with("+server.") {
        let routes = folders.iter().position(|f| *f == "routes")?;
        return Some(shown(&folders[routes + 1..])).filter(|r| !r.is_empty());
    }
    let pages = folders.iter().position(|f| *f == "pages")?;
    let is_api = is_script(file) && folders.get(pages + 1) == Some(&"api");
    is_api.then(|| {
        let name = file.split('.').next().unwrap_or(file);
        let folder = shown(&folders[pages + 1..]);
        if name == "index" {
            folder
        } else {
            format!("{folder}/{name}")
        }
    })
}

/// `supabase/functions/<name>/index.ts` answers `/functions/v1/<name>`, and `invoke("<name>")`.
fn supabase_function(path: &str) -> Option<String> {
    let (_, behind) = path.split_once("supabase/functions/")?;
    let (name, file) = behind.split_once('/')?;
    (file == "index.ts" && !name.starts_with('_')).then(|| format!("{FUNCTIONS}{name}"))
}
