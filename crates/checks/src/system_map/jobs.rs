//! The jobs a file of settings or a migration declares: Vercel cron jobs, Cloudflare cron triggers
//! and `cron.schedule` of Postgres.

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind};

use super::build::{Builder, Does, Found, Gap, Schedule};
use super::services::Services;
use crate::extract::resolver::without_jsonc;

pub(super) fn read(files: &[(String, String)], services: &Services, map: &mut Builder) {
    for (path, text) in files {
        map.work.add(1);
        if crate::model_calls::skipped(path) {
            continue;
        }
        match path.rsplit('/').next() {
            Some("vercel.json") => vercel(path, text, services, map),
            Some("wrangler.toml") => {
                let table = crate::extract::nesting::toml_guard::parse_table(text).ok();
                let settings = table.and_then(|t| serde_json::to_value(t).ok());
                cloudflare(settings, path, text, services, map);
            }
            Some("wrangler.json" | "wrangler.jsonc") => {
                let settings = serde_json::from_str(&without_jsonc(text)).ok();
                cloudflare(settings, path, text, services, map);
            }
            _ if is_workflow(path) => workflow(path, text, services, map),
            _ => {}
        }
    }
}

fn is_workflow(path: &str) -> bool {
    path.starts_with(".github/workflows/") && (path.ends_with(".yml") || path.ends_with(".yaml"))
}

/// `on: schedule: - cron: "0 3 * * *"` of GitHub Actions. The workflow is the job, whatever the
/// number of its times.
fn workflow(path: &str, text: &str, services: &Services, map: &mut Builder) {
    let lines: Vec<&str> = text.lines().map(without_comment).collect();
    let is_key = |line: &str, key: &str| {
        let rest = line.trim_start_matches([' ', '\t', '-', '[', '{', '"', '\'']);
        let rest = rest
            .strip_prefix(key)
            .map(|r| r.trim_start_matches(['"', '\'', ' ']));
        rest.is_some_and(|r| r.starts_with(':'))
    };
    let time = lines.iter().position(|l| is_key(l, "cron"));
    let time = time.or_else(|| lines.iter().position(|l| l.contains("cron:")));
    let line = time.map_or(1, |i| u32::try_from(i + 1).unwrap_or(u32::MAX));
    // `on: { schedule: [{ cron: "0 3 * * *" }] }` stands on one line.
    let is_schedule =
        |l: &&str| is_key(l, "schedule") || (is_key(l, "on") && l.contains("schedule"));
    if !lines.iter().any(is_schedule) {
        if time.is_some() {
            map.gap(Gap {
                service: services.of(path),
                part_kind: Some(PartKind::Job),
                at: Some(CodeSpot::new(path, line)),
                ..Gap::new(NotDeterminedReason::FileNotRead)
            });
        }
        return;
    }
    let named = lines.iter().find_map(|l| l.strip_prefix("name:"));
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let name = named.map(|n| n.trim().trim_matches(['"', '\'']));
    let name = name.filter(|n| !n.is_empty()).unwrap_or(stem);
    job(
        name,
        "GitHub Actions",
        path,
        line,
        Does::Steps,
        services,
        map,
    );
}

/// A line of YAML up to its comment. A `#` in quotes or inside a word is none.
fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') if before.is_whitespace() => return &line[..at],
            (None, '"' | '\'') if !before.is_alphanumeric() => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        before = c;
    }
    line
}

/// `{ "crons": [{ "path": "/api/cron/remind", "schedule": "0 9 * * *" }] }`
fn vercel(path: &str, text: &str, services: &Services, map: &mut Builder) {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return not_read(path, services, map);
    };
    let crons = json.get("crons").and_then(|c| c.as_array());
    for cron in crons.into_iter().flatten() {
        if let Some(address) = cron.get("path").and_then(|p| p.as_str()) {
            let line = line_with(text, &format!("\"{address}\""));
            let does = Does::Address(address.to_string());
            job(address, "Vercel Cron", path, line, does, services, map);
        } else {
            map.gap(Gap {
                service: services.of(path),
                part_kind: Some(PartKind::Job),
                subject: Some("Vercel Cron".into()),
                at: Some(CodeSpot::new(path, 1)),
                ..Gap::new(NotDeterminedReason::NameBuiltAtRunTime)
            });
        }
    }
}

/// `[triggers]` with `crons = ["0 * * * *"]`: the worker itself runs, so the time is the name.
fn cloudflare(
    settings: Option<serde_json::Value>,
    path: &str,
    text: &str,
    services: &Services,
    map: &mut Builder,
) {
    let Some(settings) = settings else {
        return not_read(path, services, map);
    };
    let environments = settings.get("env").and_then(|e| e.as_object());
    let all = std::iter::once(&settings).chain(environments.into_iter().flat_map(|e| e.values()));
    // `main` is a path from the settings file on.
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let main_of = |s: &serde_json::Value| {
        let main = s.get("main")?.as_str()?;
        let path = format!("{folder}/{main}");
        Some(CodeSpot::new(path.trim_start_matches('/'), 1).path)
    };
    let crons = all.flat_map(|s| {
        let times = s.get("triggers").and_then(|t| t.get("crons")?.as_array());
        let main = main_of(s).or_else(|| main_of(&settings));
        let times = times.into_iter().flatten().filter_map(|c| c.as_str());
        times.map(move |time| (time, main.clone()))
    });
    for (time, main) in crons {
        let line = line_with(text, time);
        let does = Does::Worker(main);
        job(
            time,
            "Cloudflare Cron Triggers",
            path,
            line,
            does,
            services,
            map,
        );
    }
}

/// `select cron.schedule('nightly', '0 3 * * *', $$ ... $$)`, or with a name that is not shown.
/// `runs` is empty when what it runs is put together while the migration runs.
pub(super) fn postgres(
    name: Option<&str>,
    runs: &str,
    path: &str,
    line: u32,
    services: &Services,
    map: &mut Builder,
) {
    match name {
        Some(name) => {
            let does = Does::Sql(runs.to_string());
            job(name, "Postgres cron", path, line, does, services, map);
        }
        None => map.gap(Gap {
            service: services.of(path),
            part_kind: Some(PartKind::Job),
            subject: Some("Postgres cron".into()),
            at: Some(CodeSpot::new(path, line)),
            ..Gap::new(NotDeterminedReason::NameBuiltAtRunTime)
        }),
    }
}

fn job(
    name: &str,
    system: &str,
    path: &str,
    line: u32,
    does: Does,
    services: &Services,
    map: &mut Builder,
) {
    let at = CodeSpot::new(path, line);
    let part = map.part(Found {
        kind: PartKind::Job,
        name,
        home: services.folder_of(path),
        system: Some(system),
        apart: Some(system),
        at: at.clone(),
        made: true,
        told_apart: None,
        seen_in: services.of(path),
    });
    map.schedules
        .extend(part.map(|job| Schedule { job, at, does }));
}

/// A settings file that is damaged may have named jobs.
fn not_read(path: &str, services: &Services, map: &mut Builder) {
    map.gap(Gap {
        service: services.of(path),
        part_kind: Some(PartKind::Job),
        at: Some(CodeSpot::new(path, 1)),
        ..Gap::new(NotDeterminedReason::FileNotRead)
    });
}

/// The first line that holds `text`, or 1.
fn line_with(source: &str, text: &str) -> u32 {
    source
        .lines()
        .position(|l| l.contains(text))
        .map_or(1, |i| u32::try_from(i + 1).unwrap_or(u32::MAX))
}
