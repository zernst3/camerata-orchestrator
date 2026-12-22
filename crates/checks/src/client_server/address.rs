//! The address of a call: where it starts from, its path and the names in its query.

use super::fields::Fields;
use super::text::Piece;

/// What an address starts from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Base {
    /// `/api/orders`: the server the page itself came from.
    SameOrigin,
    /// A server on the developer's own machine, with the port the code names. With `setting`
    /// when it is only what a setting falls back to.
    Local {
        port: Option<u16>,
        setting: Option<String>,
    },
    /// A base address set outside the code, known by the name of its setting.
    Setting(String),
    /// Another host.
    Host(String),
    /// A Supabase function. The path starts with the function's name.
    SupabaseFunction,
    /// The code does not show where the address starts.
    NotShown(NotShown),
}

/// Why the start of an address is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotShown {
    /// It is put together while the app runs.
    RunTime,
    /// A wrapper or an interceptor changes the address.
    Changed,
    /// The address holds a `%` sign that is no encoded character.
    Undecodable,
}

/// One segment of a path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Segment {
    Text(String),
    /// A segment with a part that is only known while the app runs, and the text before it.
    Hole {
        before: String,
    },
}

/// An address the app calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub base: Base,
    pub path: Vec<Segment>,
    /// Whether the path ends with `/`.
    pub trailing_slash: bool,
    /// The names in the query.
    pub query: Fields,
}

impl Address {
    /// The path as a reader sees it: `/orders/{value}`.
    pub fn shown_path(&self) -> String {
        if self.path.is_empty() {
            return "/".to_string();
        }
        self.path
            .iter()
            .map(|s| match s {
                Segment::Text(text) => format!("/{text}"),
                Segment::Hole { before } => format!("/{before}{{value}}"),
            })
            .collect()
    }

    /// Whether both name the same place, whatever their queries.
    pub(crate) fn same_place(&self, other: &Address) -> bool {
        self.base == other.base
            && self.path == other.path
            && self.trailing_slash == other.trailing_slash
    }

    fn not_shown(why: NotShown) -> Self {
        Address {
            base: Base::NotShown(why),
            path: Vec::new(),
            trailing_slash: false,
            query: Fields::not_shown(),
        }
    }

    /// Read a text as an address.
    pub(crate) fn read(pieces: &[Piece<'_>]) -> Self {
        // An address that names its own host replaces the base in front of it.
        let start = pieces
            .iter()
            .rposition(|p| matches!(p, Piece::Text(t) if is_absolute(t)))
            .unwrap_or(0);
        let pieces = &pieces[start..];
        let Some(first) = pieces.first() else {
            return Address::not_shown(NotShown::RunTime);
        };
        let rest = &pieces[1..];
        // `${HOST}:${PORT}/x`: the port is no part of the path.
        let behind;
        let rest = match (first, rest.first()) {
            (Piece::Setting { .. }, Some(Piece::Text(t))) if t.starts_with([':', '.']) => {
                behind = after_host(rest);
                &behind[..]
            }
            _ => rest,
        };
        match first {
            Piece::Origin => Path::read(rest).at(Base::SameOrigin),
            Piece::Functions => Path::read(rest).at(Base::SupabaseFunction),
            Piece::Setting { name, default } => match default.as_deref() {
                Some(default) => {
                    let (base, prefix) = match local(default) {
                        Some((port, prefix)) => (
                            Base::Local {
                                port,
                                setting: Some(name.clone()),
                            },
                            prefix,
                        ),
                        None => (
                            Base::Setting(name.clone()),
                            if default.starts_with('/') {
                                default
                            } else {
                                ""
                            },
                        ),
                    };
                    Path::read_after(prefix, rest).at(base)
                }
                None => Path::read(rest).at(Base::Setting(name.clone())),
            },
            Piece::Text(text) if is_absolute(text) || text.starts_with("//") => {
                Address::on_host(text, rest)
            }
            Piece::Text(text) if text.starts_with('/') => {
                // A base of its own may follow: `/` and then a hole is `/${path}`.
                Path::read(pieces).at(Base::SameOrigin)
            }
            Piece::Changed => Address::not_shown(NotShown::Changed),
            Piece::Text(_) | Piece::Param(_) | Piece::Open | Piece::Nothing | Piece::Query(..) => {
                Address::not_shown(if pieces.contains(&Piece::Changed) {
                    NotShown::Changed
                } else {
                    NotShown::RunTime
                })
            }
        }
    }

    fn on_host(text: &str, rest: &[Piece<'_>]) -> Self {
        let after = text.find("//").map_or(text, |i| &text[i + 2..]);
        let (host, path) = match after.find(['/', '?', '#']) {
            Some(i) => after.split_at(i),
            None => (after, ""),
        };
        if path.is_empty() && !rest.is_empty() {
            // The hole is part of the host: `https://${HOST}/x`, `http://localhost:${PORT}/x`.
            let name = host.trim_end_matches(':');
            let base = if is_local(name) {
                Base::Local {
                    port: None,
                    setting: None,
                }
            } else {
                match &rest[0] {
                    Piece::Setting { name, .. } => Base::Setting(name.clone()),
                    Piece::Text(_) => Base::Host(host.to_string()),
                    _ => return Address::not_shown(NotShown::RunTime),
                }
            };
            return Path::read(&after_host(rest)).at(base);
        }
        let base = match local(text) {
            Some((port, _)) => Base::Local {
                port,
                setting: None,
            },
            None => Base::Host(host.to_string()),
        };
        Path::read_after(path, rest).at(base)
    }
}

/// What is left of an address once the rest of its host is taken off: everything from the first
/// slash on.
fn after_host<'s>(pieces: &[Piece<'s>]) -> Vec<Piece<'s>> {
    let slash = pieces.iter().enumerate().find_map(|(i, p)| match p {
        Piece::Text(t) => t.find('/').map(|at| (i, t[at..].to_string())),
        _ => None,
    });
    match slash {
        Some((i, path)) => std::iter::once(Piece::Text(path))
            .chain(pieces[i + 1..].iter().cloned())
            .collect(),
        None => Vec::new(),
    }
}

fn is_absolute(text: &str) -> bool {
    let scheme = text.get(..8).unwrap_or(text).to_ascii_lowercase();
    scheme.starts_with("http://") || scheme.starts_with("https://")
}

fn is_local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]")
}

/// The port and the path of an address on the developer's own machine.
fn local(text: &str) -> Option<(Option<u16>, &str)> {
    let after = &text[text.find("//")? + 2..];
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    let (host, path) = after.split_at(end);
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !port.ends_with(']') => (name, port.parse().ok()),
        _ => (host, None),
    };
    is_local(name).then_some((port, path))
}

/// The path and query behind a base.
struct Path {
    segments: Vec<Segment>,
    trailing_slash: bool,
    query: Fields,
    decodes: bool,
    /// A part of it is a parameter that a wrapper changes.
    changed: bool,
}

/// A path is read as text in which this sign stands for a hole.
const HOLE: char = '\u{0}';

impl Path {
    fn read(pieces: &[Piece<'_>]) -> Self {
        Self::read_after("", pieces)
    }

    fn read_after(prefix: &str, pieces: &[Piece<'_>]) -> Self {
        let mut written = String::from(prefix);
        let mut query = Fields::none();
        for piece in pieces {
            match piece {
                Piece::Text(text) => written.push_str(&text.replace(HOLE, "")),
                Piece::Query(names, all) => {
                    for name in names {
                        query.add(name);
                    }
                    query.complete &= *all;
                    // What follows is no longer part of the path.
                    if !written.contains('?') {
                        written.push('?');
                    }
                }
                Piece::Nothing => {}
                _ => written.push(HOLE),
            }
        }
        let cut = written.find(['?', '#']).unwrap_or(written.len());
        let (path, tail) = written.split_at(cut);
        read_query(tail, &mut query);
        // A hole that ends a word may be a query as well: its names are not shown.
        if path.ends_with(HOLE) && !path.ends_with("/\u{0}") {
            query.complete = false;
        }
        let mut segments: Vec<Segment> = Vec::new();
        let mut decodes = true;
        for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
            if part == ".." {
                segments.pop();
                continue;
            }
            let (before, hole) = match part.find(HOLE) {
                Some(i) => (&part[..i], true),
                None => (part, false),
            };
            let Some(text) = decoded(before) else {
                decodes = false;
                break;
            };
            segments.push(if hole {
                Segment::Hole { before: text }
            } else {
                Segment::Text(text)
            });
        }
        Path {
            changed: pieces.contains(&Piece::Changed),
            trailing_slash: path.ends_with('/') && !segments.is_empty(),
            segments,
            query,
            decodes,
        }
    }

    fn at(self, base: Base) -> Address {
        if !self.decodes {
            return Address::not_shown(NotShown::Undecodable);
        }
        // `${API_URL}${path}`: a path with no text of its own names no address.
        let blank = |s: &Segment| matches!(s, Segment::Hole { before } if before.is_empty());
        // `fetch(API_URL)`: the path is part of the setting.
        let hidden = matches!(base, Base::Setting(_)) && self.segments.is_empty();
        if hidden || (!self.segments.is_empty() && self.segments.iter().all(blank)) {
            return Address::not_shown(if self.changed {
                NotShown::Changed
            } else {
                NotShown::RunTime
            });
        }
        Address {
            base,
            path: self.segments,
            trailing_slash: self.trailing_slash,
            query: self.query,
        }
    }
}

/// The names in `?status=open&page=2`.
fn read_query(tail: &str, query: &mut Fields) {
    let tail = tail.split('#').next().unwrap_or_default();
    for pair in tail.trim_start_matches('?').split('&') {
        let name = pair.split('=').next().unwrap_or_default();
        if name.contains(HOLE) {
            query.complete = false;
        } else if !name.is_empty() {
            query.add(name);
        }
    }
}

/// Percent-decoded text, or `None` when a `%` stands for no character.
pub(crate) fn decoded(text: &str) -> Option<String> {
    if !text.contains('%') {
        return Some(text.to_string());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
