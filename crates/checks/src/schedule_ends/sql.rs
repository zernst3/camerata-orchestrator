//! Schedules inside a Postgres database: `cron.schedule('name', '0 3 * * *', $$ ... $$)` in the SQL
//! files of the repository. A later file may replace or stop a schedule of the same name, so the
//! files are read in the order of their paths, which is the order migrations run in.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Address, Call, Ends, NotRead, Target, Why};
use super::starts::{at, is_near, shown, End, Start, Thing};
use super::times::{self, Form};
use crate::client_server::Place;

/// Where the functions that are deployed by themselves stand.
const FUNCTIONS: &str = "supabase/functions/";

/// One schedule as the last file leaves it.
struct Job<'t> {
    time: &'t str,
    command: &'t str,
    place: Place,
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let mut of_sql: Vec<&(String, String)> = files
        .iter()
        .filter(|(path, _)| path.ends_with(".sql"))
        .collect();
    if !of_sql
        .iter()
        .any(|(_, text)| text.contains("cron.schedule"))
    {
        return;
    }
    of_sql.sort_by_key(|(path, _)| path);
    let mut jobs: BTreeMap<String, Job<'_>> = BTreeMap::new();
    for (path, text) in &of_sql {
        for (i, sign) in calls(text) {
            let line = 1 + text[..i].matches('\n').count();
            let said = texts(&text[i + sign.len()..]);
            match (sign, said.as_slice()) {
                ("cron.unschedule(", [name, ..]) => {
                    jobs.remove(*name);
                }
                ("cron.schedule(", [.., time, command]) => {
                    // One without a name of its own stands for itself.
                    let own = format!("{path}:{line}");
                    let name = said.get(said.len().wrapping_sub(3));
                    let name = name.map_or(own, |n| (*n).to_string());
                    let place = at(path, line);
                    jobs.insert(
                        name,
                        Job {
                            time,
                            command,
                            place,
                        },
                    );
                }
                ("cron.schedule(", _) => ends.not_read.push(NotRead {
                    place: at(path, line),
                    why: Why::FormNotRead,
                }),
                _ => {}
            }
        }
    }
    let made: BTreeMap<String, Place> = of_sql
        .iter()
        .flat_map(|(p, text)| made_in(p, text))
        .collect();
    let deployed: BTreeSet<&str> = files
        .iter()
        .filter_map(|(path, _)| {
            path.split_once(FUNCTIONS)?
                .1
                .split_once('/')
                .map(|(name, _)| name)
        })
        .collect();
    for job in jobs.values() {
        let line = usize::try_from(job.place.line).unwrap_or(1);
        ends.times
            .extend(times::time(job.time, Form::Five, &job.place.file, line));
        if job.command.contains("http") {
            asks(job, files, &deployed, ends);
        } else if let Some(name) = function_of(job.command) {
            let end = if name.starts_with("pg_") {
                End::Elsewhere
            } else if made.contains_key(&name) {
                End::Found
            } else if made.is_empty() {
                End::NotShown(Why::TargetNotProven)
            } else {
                let near = made.iter().find(|(other, _)| is_near(other, &name));
                End::Missing(near.map(|(_, place)| place.clone()))
            };
            ends.starts.extend(shown(&name).map(|name| Start {
                thing: Thing::Function,
                name,
                end,
                place: job.place.clone(),
            }));
        }
    }
}

/// The calls that make and stop a schedule, outside comments.
fn calls(text: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for sign in ["cron.schedule(", "cron.unschedule("] {
        found.extend(text.match_indices(sign).map(|(i, _)| (i, sign)));
    }
    found.retain(|(i, _)| {
        let start = text[..*i].rfind('\n').map_or(0, |n| n + 1);
        !text[start..*i].contains("--")
    });
    found.sort_unstable();
    found
}

/// The texts in the arguments of a call, up to its end.
fn texts(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(['\'', '$', ')', '(']) {
        let from = &rest[i..];
        if from.starts_with(')') {
            break;
        }
        // `$$ ... $$` and `$job$ ... $job$`.
        let sign = match from.strip_prefix('$').and_then(|f| f.find('$')) {
            Some(end) if from.starts_with('$') => &from[..end + 2],
            _ => &from[..1],
        };
        if sign == "(" || sign == "$" {
            // A call inside the arguments: what it gives is not shown.
            return Vec::new();
        }
        let Some((inner, after)) = from[sign.len()..].split_once(sign) else {
            break;
        };
        found.push(inner);
        rest = after;
    }
    found
}

/// The function in `select refresh_totals()` and `call refresh_totals()`.
fn function_of(command: &str) -> Option<String> {
    let lower = command.trim().to_ascii_lowercase();
    let call = ["select ", "call ", "perform "]
        .iter()
        .find_map(|s| lower.strip_prefix(s))?;
    let (name, _) = call.trim_start().split_once('(')?;
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '"');
    let name = name.trim_end();
    let (schema, own) = name.rsplit_once('.').unwrap_or(("public", name));
    let is_of_app = !matches!(
        schema,
        "net" | "cron" | "pgmq" | "vault" | "extensions" | "pg_catalog"
    );
    (is_of_app && !own.is_empty() && name.chars().all(is_name)).then(|| own.replace('"', ""))
}

/// The functions a file makes.
fn made_in(path: &str, text: &str) -> Vec<(String, Place)> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    for sign in ["function ", "procedure "] {
        for (i, _) in lower.match_indices(sign) {
            let start = lower[..i].rfind([';', '\n']).map_or(0, |n| n + 1);
            if !lower[start..i].trim_start().starts_with("create") {
                continue;
            }
            let name = lower[i + sign.len()..]
                .split('(')
                .next()
                .unwrap_or_default()
                .trim();
            let name = name.rsplit('.').next().unwrap_or(name).replace('"', "");
            found.push((name, at(path, 1 + lower[..i].matches('\n').count())));
        }
    }
    found
}

/// A schedule that asks an address: a function that is deployed by itself, or a route of the app.
fn asks(job: &Job<'_>, files: &[(String, String)], deployed: &BTreeSet<&str>, ends: &mut Ends) {
    let command = job.command;
    if let Some((_, rest)) = command.split_once("/functions/v1/") {
        let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        let name: String = rest.chars().take_while(|c| is_name(*c)).collect();
        let end = if name.is_empty() {
            End::NotShown(Why::NameNotShown)
        } else if deployed.contains(name.as_str()) {
            End::Found
        } else if deployed.is_empty() {
            End::NotShown(Why::TargetNotProven)
        } else {
            let near = deployed.iter().find(|other| is_near(other, &name));
            let entry = near.and_then(|near| {
                let folder = format!("{FUNCTIONS}{near}/");
                files.iter().find(|(path, _)| path.contains(&folder))
            });
            End::Missing(entry.map(|(path, _)| at(path, 1)))
        };
        ends.starts.push(Start {
            thing: Thing::Function,
            name: shown(&name).unwrap_or_else(|| "(not shown)".to_string()),
            end,
            place: job.place.clone(),
        });
        return;
    }
    let url = command
        .split_once("https://")
        .or_else(|| command.split_once("http://"));
    let path = url.and_then(|(_, rest)| {
        let end = rest.find(['\'', '"', ' ', ')']).unwrap_or(rest.len());
        rest[..end].find('/').map(|i| &rest[i..end])
    });
    let Some(path) = path.filter(|p| p.len() > 1) else {
        ends.not_read.push(NotRead {
            place: job.place.clone(),
            why: Why::FormNotRead,
        });
        return;
    };
    let is_post = command.contains("http_post");
    ends.calls.push(Call {
        method: Some(if is_post { "POST" } else { "GET" }.to_string()),
        address: Address::read(path),
        target: Target::Perhaps { is_written: true },
        when: Some(job.time.to_string()),
        follows_redirects: None,
        place: job.place.clone(),
    });
}
