//! Addresses the app or its host sends elsewhere: `rewrites()` and `redirects()` of
//! `next.config`, `vercel.json`, `netlify.toml` and `_redirects`.

use crate::client_server::address::Segment;
use crate::client_server::limits::MAX_HOST_RULES;
use crate::client_server::server::{Destination, Rewrite};
use crate::extract::resolver::directory_of;

/// Where a request goes that no route of the app answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Sent {
    /// To another host.
    Outside,
    /// To this address of the same app.
    To(Vec<Segment>),
    NotShown,
}

/// A rule of the host.
#[derive(Debug)]
struct Rule {
    source: String,
    to: String,
    conditional: bool,
}

/// The rules of the hosts, by the folder their file is in.
#[derive(Debug, Default)]
pub(super) struct Hosts(Vec<(String, Vec<Rule>)>);

impl Hosts {
    pub(super) fn read(files: &[(String, String)]) -> Self {
        let mut all = Vec::new();
        for (path, text) in files {
            let name = path.rsplit('/').next().unwrap_or(path);
            let rules = match name {
                "vercel.json" => of_vercel(text),
                "netlify.toml" => of_netlify(text),
                "_redirects" => of_lines(text),
                _ => continue,
            };
            let rules = match rules.len() {
                0..=MAX_HOST_RULES => rules,
                _ => vec![unknown()],
            };
            // `public/_redirects` belongs to the package around it.
            let folder = directory_of(path);
            let folder = match folder.rsplit_once('/') {
                Some((above, "public" | "static")) => above,
                None if matches!(folder, "public" | "static") => "",
                _ => folder,
            };
            all.push((folder.to_string(), rules));
        }
        Hosts(all)
    }

    pub(super) fn sends(&self, folder: &str, path: &[Segment]) -> Option<Sent> {
        self.0
            .iter()
            .filter(|(f, _)| f == folder)
            .flat_map(|(_, rules)| rules)
            .find_map(|rule| {
                let caught = catch(&rule.source, path)?;
                Some(if rule.conditional || rule.to.is_empty() {
                    Sent::NotShown
                } else if rule.to.starts_with("http") {
                    Sent::Outside
                } else {
                    fill(&rule.to, &caught)
                })
            })
    }
}

/// A rule that is not known catches everything and leads nowhere that is shown.
fn unknown() -> Rule {
    Rule {
        source: "/:path*".to_string(),
        to: String::new(),
        conditional: true,
    }
}

fn of_vercel(text: &str) -> Vec<Rule> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return vec![unknown()];
    };
    let mut rules = Vec::new();
    if json.get("routes").is_some() {
        rules.push(unknown());
    }
    for key in ["redirects", "rewrites"] {
        for one in json
            .get(key)
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let text = |key| one.get(key).and_then(|v| v.as_str()).map(str::to_string);
            rules.push(match (text("source"), text("destination")) {
                (Some(source), Some(to)) => Rule {
                    source,
                    to,
                    conditional: one.get("has").is_some() || one.get("missing").is_some(),
                },
                _ => unknown(),
            });
        }
    }
    rules
}

fn of_netlify(text: &str) -> Vec<Rule> {
    let Ok(table) = camerata_ai_detect::toml_guard::parse_table(text) else {
        return vec![unknown()];
    };
    let all = table.get("redirects").and_then(|v| v.as_array());
    all.into_iter()
        .flatten()
        .map(|one| {
            let text = |key| one.get(key).and_then(|v| v.as_str()).map(str::to_string);
            match (text("from"), text("to")) {
                (Some(source), Some(to)) => Rule {
                    source,
                    to,
                    conditional: one.get("conditions").is_some() || one.get("query").is_some(),
                },
                _ => unknown(),
            }
        })
        .collect()
}

fn of_lines(text: &str) -> Vec<Rule> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or(line))
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some(Rule {
                source: words.next()?.to_string(),
                to: words.next().unwrap_or_default().to_string(),
                conditional: words.any(|w| w.contains('=')),
            })
        })
        .collect()
}

/// What `next.config` does with a path no route answers.
pub(super) fn of_next(rewrites: &[Rewrite], path: &[Segment]) -> Option<Sent> {
    rewrites.iter().find_map(|rewrite| {
        let caught = catch(&rewrite.source, path)?;
        Some(match &rewrite.destination {
            _ if rewrite.conditional => Sent::NotShown,
            Destination::Outside => Sent::Outside,
            Destination::Inside(to) => fill(to, &caught),
            Destination::NotShown => Sent::NotShown,
        })
    })
}

/// The named parts of `source` with what they stand for. `None` when the path cannot match.
/// A part in signs that are not read matches everything from there on, with nothing caught.
fn catch(source: &str, path: &[Segment]) -> Option<Vec<(String, Vec<Segment>)>> {
    let mut caught = Vec::new();
    let mut rest = path.iter();
    let parts: Vec<&str> = source.split('/').filter(|p| !p.is_empty()).collect();
    for part in &parts {
        let name = part.trim_start_matches(':');
        let takes_all = *part == "*" || *part == "(.*)";
        if takes_all || part.starts_with(':') && name.ends_with(['*', '+']) {
            let all: Vec<Segment> = rest.cloned().collect();
            if name.ends_with('+') && all.is_empty() {
                return None;
            }
            let name = name.trim_end_matches(['*', '+']);
            let name = if takes_all { "splat" } else { name };
            caught.push((name.to_string(), all));
            return Some(caught);
        }
        let is_name =
            part.starts_with(':') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !is_name && part.contains([':', '(', '*', '[', '{']) {
            return Some(vec![("?".to_string(), Vec::new())]);
        }
        match rest.next()? {
            Segment::Text(text) if !is_name && !text.eq_ignore_ascii_case(part) => return None,
            Segment::Text(_) if !is_name => {}
            // The hole may be this word and may be several segments.
            Segment::Hole { .. } => return Some(vec![("?".to_string(), Vec::new())]),
            segment => caught.push((name.to_string(), vec![segment.clone()])),
        }
    }
    rest.next().is_none().then_some(caught)
}

fn fill(to: &str, caught: &[(String, Vec<Segment>)]) -> Sent {
    let path = to.split(['?', '#']).next().unwrap_or(to);
    let mut out = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        let name = part
            .strip_prefix(':')
            .map(|n| n.trim_end_matches(['*', '+']))
            .or((part == "$1").then_some("splat"));
        match name {
            Some(name) => match caught.iter().find(|(n, _)| n == name) {
                Some((_, segments)) => out.extend(segments.iter().cloned()),
                None => return Sent::NotShown,
            },
            None if part.contains([':', '$']) => return Sent::NotShown,
            None => out.push(Segment::Text(part.to_string())),
        }
    }
    if caught.iter().any(|(n, _)| n == "?") {
        return Sent::NotShown;
    }
    Sent::To(out)
}

/// Whether a server of its own stands in front of the app: nginx, Caddy and their likes may send
/// `/api` anywhere.
pub(super) fn has_front(files: &[(String, String)]) -> bool {
    files.iter().any(|(path, text)| {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ending = name.rsplit('.').next().unwrap_or(name);
        let is_nginx =
            matches!(ending, "conf" | "nginx" | "template") && text.contains("proxy_pass");
        let is_caddy = (name == "Caddyfile" || ending == "caddy") && text.contains("reverse_proxy");
        is_nginx || is_caddy
    })
}
