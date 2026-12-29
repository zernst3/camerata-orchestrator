//! Workers of Cloudflare with `crons` in `wrangler.toml` or `wrangler.json`: the times, and whether the
//! code has the function that the clock calls (`scheduled`).

use serde_json::Value;

use super::form::{Ends, Why};
use super::starts::{at, End, Start, Thing};
use super::times::{self, Form};
use crate::ends_shared::holds_word;
use crate::extract::nesting::toml_guard;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let settings: Option<Value> = match path.rsplit('/').next().unwrap_or(path) {
            "wrangler.toml" => toml_guard::parse_table(text)
                .ok()
                .and_then(|t| serde_json::to_value(t).ok()),
            "wrangler.json" | "wrangler.jsonc" => serde_json::from_str(text).ok(),
            _ => continue,
        };
        let Some(settings) = settings else { continue };
        let of_env = settings.get("env").and_then(Value::as_object);
        let of_env = of_env.into_iter().flat_map(|envs| envs.values());
        let crons: Vec<&str> = std::iter::once(&settings)
            .chain(of_env)
            .filter_map(|s| s.get("triggers")?.get("crons")?.as_array())
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let Some(first) = crons.first() else { continue };
        let line = |time: &str| 1 + text.lines().position(|l| l.contains(time)).unwrap_or(0);
        for time in &crons {
            ends.times
                .extend(times::time(time, Form::Five, path, line(time)));
        }
        let folder = directory_of(path);
        let main = settings.get("main").and_then(Value::as_str);
        let main = main.map(|m| match folder {
            "" => m.trim_start_matches("./").to_string(),
            _ => format!("{folder}/{}", m.trim_start_matches("./")),
        });
        let main = main.filter(|m| files.iter().any(|(path, _)| path == m));
        let is_inside = |p: &str| folder.is_empty() || p.starts_with(&format!("{folder}/"));
        let mut code = files.iter().filter(|(p, _)| {
            let is_code = crate::client_server::syntax::is_ecma(p) || p.ends_with(".py");
            is_code && is_inside(p) && !skipped(p)
        });
        let answers =
            |text: &str| holds_word(text, "scheduled", &[]) || text.contains("on_scheduled");
        let end = match main {
            // A build makes the file, or a package brings it.
            None => End::NotShown(Why::MadeWhileItRuns),
            Some(_) if code.any(|(_, text)| answers(text)) => End::Found,
            Some(main) => End::Missing(Some(at(&main, 1))),
        };
        ends.starts.push(Start {
            thing: Thing::Handler,
            name: "scheduled".to_string(),
            end,
            place: at(path, line(first)),
        });
    }
}
