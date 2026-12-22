//! The jobs a file of settings or a migration declares: Vercel cron jobs, Cloudflare cron triggers
//! and `cron.schedule` of Postgres.

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind};

use super::build::{Builder, Does, Found, Gap, Schedule};
use super::services::Services;
use super::sql::Argument;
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
            _ => {}
        }
    }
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
    let crons = settings
        .get("triggers")
        .and_then(|t| t.get("crons"))
        .and_then(|c| c.as_array());
    // `main` is a path from the settings file on.
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let main = settings.get("main").and_then(|m| m.as_str());
    let main = main.map(|m| CodeSpot::new(format!("{folder}/{m}").trim_start_matches('/'), 1).path);
    for time in crons.into_iter().flatten().filter_map(|c| c.as_str()) {
        let line = line_with(text, time);
        let does = Does::Worker(main.clone());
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

/// `select cron.schedule('nightly', '0 3 * * *', $$ ... $$)`, or with no name.
pub(super) fn postgres(
    arguments: &[Argument],
    path: &str,
    line: u32,
    services: &Services,
    map: &mut Builder,
) {
    match arguments {
        [Argument::Text(name), .., Argument::Text(runs)] => {
            let does = Does::Sql(runs.clone());
            job(name, "Postgres cron", path, line, does, services, map);
        }
        [Argument::Text(name), ..] => {
            // What it runs is put together while the migration runs.
            let does = Does::Sql(String::new());
            job(name, "Postgres cron", path, line, does, services, map);
        }
        _ => map.gap(Gap {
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
