//! `vercel.json`: the schedules, and the rules the host applies in front of the app beside it.
//!
//! The host asks with `GET` at the path as it is written ("Vercel makes an HTTP GET request to
//! your project's production deployment URL, using the path provided in your project's vercel.json
//! file", <https://vercel.com/docs/cron-jobs>) and does not follow a redirect ("Cron jobs do not
//! follow redirects", <https://vercel.com/docs/cron-jobs/manage-cron-jobs>), both read 2026-12-24.
//!
//! `crons` is the older key. An entry of the newer one, `schedules`, has a name, asks with `POST`
//! unless `requestMethod` says `GET`, and may start a function or a queue instead of a path
//! (<https://vercel.com/docs/schedules/configuration>, 2026-12-24, by search only). Whether it
//! follows a redirect was not found there.

use serde_json::Value;

use super::form::{Address, Call, Does, Ending, Ends, NotRead, Rule, Target, Why};
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::Place;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

pub(super) fn read(files: &[(String, String)]) -> Ends {
    let mut ends = Ends::default();
    for (path, text) in files.iter().filter(|(p, _)| !skipped(p)) {
        match path.rsplit('/').next().unwrap_or(path) {
            "vercel.json" => settings(path, text, &mut ends),
            // The same settings, written as code.
            "vercel.ts" | "vercel.js" | "vercel.mjs" | "vercel.cjs" | "vercel.mts" => {
                ends.not_read.push(NotRead {
                    place: Place::top(path),
                    why: Why::WrittenInCode,
                });
            }
            _ if schedules_unread(path, text) => ends.not_read.push(NotRead {
                place: Place::top(path),
                why: Why::FormNotRead,
            }),
            _ => {}
        }
    }
    ends
}

/// Whether the file calls addresses by the clock in a form no reader knows yet: a workflow of
/// GitHub, or `pg_cron` in SQL.
fn schedules_unread(path: &str, text: &str) -> bool {
    let holds = |signs: &[&str]| signs.iter().all(|s| text.contains(s));
    if path.contains(".github/workflows/") {
        return holds(&["cron:", "http"]);
    }
    path.ends_with(".sql") && holds(&["cron.schedule", "http"])
}

fn settings(path: &str, text: &str, ends: &mut Ends) {
    // The parser's own message is never handed on: it may quote the file.
    let Ok(json) = serde_json::from_str::<Value>(text) else {
        ends.not_read.push(NotRead {
            place: Place::top(path),
            why: Why::FileDamaged,
        });
        return;
    };
    let folder = directory_of(path).to_string();
    let mut lines = Lines::new(path, text, "\"crons\"");
    match json.get("crons") {
        None => {}
        Some(Value::Array(crons)) => {
            for cron in crons {
                let written = cron.get("path").and_then(Value::as_str);
                ends.calls.push(Call {
                    method: Some("GET".to_string()),
                    address: written.and_then(Address::read),
                    target: Target::App(folder.clone()),
                    when: when(cron),
                    follows_redirects: Some(false),
                    place: lines.next(written),
                });
            }
        }
        Some(_) => ends.not_read.push(NotRead {
            place: lines.next(None),
            why: Why::AnotherForm,
        }),
    }
    let mut lines = Lines::new(path, text, "\"schedules\"");
    match json.get("schedules") {
        None => {}
        Some(Value::Object(schedules)) => {
            for (name, schedule) in schedules {
                let written = schedule.get("path").and_then(Value::as_str);
                ends.calls.push(Call {
                    method: match schedule.get("requestMethod") {
                        None => Some("POST".to_string()),
                        Some(method) => method.as_str().map(str::to_string),
                    },
                    address: written.and_then(Address::read),
                    target: Target::App(folder.clone()),
                    when: when(schedule),
                    follows_redirects: None,
                    place: lines.below(name).next(written),
                });
            }
        }
        Some(_) => ends.not_read.push(NotRead {
            place: lines.next(None),
            why: Why::AnotherForm,
        }),
    }
    for (key, does) in [("redirects", Does::Redirect), ("rewrites", Does::HandOn)] {
        let Some(rules) = json.get(key) else { continue };
        let mut lines = Lines::new(path, text, &format!("\"{key}\""));
        let Some(rules) = rules.as_array() else {
            ends.host_rules
                .push((folder.clone(), anything(does, lines.next(None))));
            continue;
        };
        for rule in rules {
            let source = rule.get("source").and_then(Value::as_str);
            let place = lines.next(source);
            let (from, exact) = source.map_or((everything(), false), source_pattern);
            ends.host_rules.push((
                folder.clone(),
                Rule {
                    from,
                    exact,
                    conditional: rule.get("has").is_some() || rule.get("missing").is_some(),
                    does,
                    place,
                },
            ));
        }
    }
    // The older form, with regular expressions.
    if json.get("routes").is_some() {
        let place = Lines::new(path, text, "\"routes\"").next(None);
        ends.host_rules
            .push((folder.clone(), anything(Does::NotShown, place)));
    }
    if let Some(slash) = json.get("trailingSlash") {
        let place = Some(Lines::new(path, text, "\"trailingSlash\"").next(None));
        let ending = match slash.as_bool() {
            Some(true) => Ending::WithSlash(place),
            Some(false) => Ending::WithoutSlash(place),
            None => Ending::NotShown,
        };
        ends.host_endings.push((folder, ending));
    }
}

fn when(entry: &Value) -> Option<String> {
    entry.get("schedule")?.as_str().map(str::to_string)
}

fn everything() -> Pattern {
    Pattern(vec![Part::ManyOrNone])
}

/// A rule that may take any address.
fn anything(does: Does, place: Place) -> Rule {
    Rule {
        from: everything(),
        exact: false,
        conditional: false,
        does,
        place,
    }
}

/// What the `source` of a rule takes, and whether that is exact. The signs are those of
/// path-to-regexp, the same in the host's file and in the settings of Next.js. A sign that is not
/// read ends the known start: the rule then only may take what lies below.
pub(super) fn source_pattern(source: &str) -> (Pattern, bool) {
    let mut parts = Vec::new();
    for segment in source.split('/').filter(|s| !s.is_empty()) {
        let name = segment.strip_prefix(':');
        let is_name = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_');
        let ends_with = |sign| name.and_then(|n| n.strip_suffix(sign)).is_some_and(is_name);
        let part = if segment == "(.*)" || ends_with('*') {
            Some(Part::ManyOrNone)
        } else if ends_with('+') {
            Some(Part::Many)
        } else if ends_with('?') {
            Some(Part::Optional)
        } else if name.is_some_and(is_name) {
            Some(Part::One)
        } else if segment.contains([':', '(', '*', '{', '\\', '?', '+']) {
            // `:id(\\d+)` takes less than any value, so it is no exact `One`.
            None
        } else {
            match Pattern::parse(segment, Dialect::Express) {
                Some(Pattern(one)) if one.len() == 1 => one.into_iter().next(),
                _ => None,
            }
        };
        let Some(part) = part else {
            parts.push(Part::ManyOrNone);
            return (Pattern(parts), false);
        };
        parts.push(part);
    }
    (Pattern(parts), source.starts_with('/'))
}

/// Finds the lines of the entries of one list, in their order.
struct Lines<'a> {
    path: &'a str,
    text: &'a str,
    /// Where the next entry is looked for.
    from: usize,
}

impl<'a> Lines<'a> {
    fn new(path: &'a str, text: &'a str, key: &str) -> Self {
        Lines {
            path,
            text,
            from: text.find(key).unwrap_or(0),
        }
    }

    /// The lines of the entry called `name`. The parser gives the entries in another order than
    /// the file.
    fn below(&self, name: &str) -> Lines<'a> {
        let rest = self.text.get(self.from..).unwrap_or_default();
        let key = format!("\"{name}\"");
        let at = rest
            .match_indices(&key)
            .find(|(i, _)| rest[i + key.len()..].trim_start().starts_with(':'))
            .map_or(0, |(i, _)| i);
        Lines {
            from: self.from + at,
            ..*self
        }
    }

    /// The line of the next `value`, or of the last thing found when the file writes it another
    /// way (`\u002f`).
    fn next(&mut self, value: Option<&str>) -> Place {
        let rest = self.text.get(self.from..).unwrap_or_default();
        let at = value
            .and_then(|v| rest.find(&format!("\"{v}\"")))
            .map_or(self.from, |i| self.from + i);
        let line = self.text.as_bytes()[..at]
            .iter()
            .filter(|b| **b == b'\n')
            .count();
        let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
        // One byte further, so that the same text in the next entry is another line.
        if value.is_some() && at < self.text.len() {
            self.from = at + 1;
        }
        Place {
            file: self.path.to_string(),
            line,
            end_line: line,
        }
    }
}
