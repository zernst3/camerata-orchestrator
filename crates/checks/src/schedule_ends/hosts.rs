//! The commands that a host starts by the clock, from its own files: `type: cron` in a blueprint of
//! Render, a `CronJob` of Kubernetes, `cron` in `app.json`, and `cronSchedule` of Railway. The times
//! in them come from [`super::times`], those of `app.json` from here.

use serde_json::Value;

use super::crontab::Server;
use super::form::Ends;
use super::times::{self, Form};
use super::workflow::Tree;
use crate::extract::nesting::toml_guard;
use crate::model_calls::skipped;

/// One command, the folder it starts in, and its line.
struct Command {
    text: String,
    folder: Option<String>,
    line: usize,
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let tree = Tree::of(files);
    for (path, text) in files.iter().filter(|(path, _)| !skipped(path)) {
        let file = path.rsplit('/').next().unwrap_or(path);
        let is_yaml = file.ends_with(".yaml") || file.ends_with(".yml");
        let found = match file {
            "app.json" => of_app(path, text, ends),
            "railway.json" => of_railway(serde_json::from_str(text).ok(), text),
            "railway.toml" => {
                let table = toml_guard::parse_table(text).ok();
                of_railway(table.and_then(|t| serde_json::to_value(t).ok()), text)
            }
            _ if is_yaml && text.contains("type: cron") => of_render(text),
            _ if is_yaml && text.contains("kind: CronJob") => of_kubernetes(text),
            _ => continue,
        };
        let server = Server {
            tree: &tree,
            path,
            text,
        };
        // A template fills in what stands between the braces.
        for command in found.iter().filter(|c| !c.text.contains("{{")) {
            server.run(&command.text, command.folder.as_deref(), command.line, ends);
        }
    }
}

/// The line that holds `part` as JSON and TOML write it.
fn line_of(text: &str, part: &str) -> usize {
    let part = part.split(['"', '\\']).next().unwrap_or(part);
    1 + text.lines().position(|l| l.contains(part)).unwrap_or(0)
}

fn of_app(path: &str, text: &str, ends: &mut Ends) -> Vec<Command> {
    let json: Option<Value> = serde_json::from_str(text).ok();
    let all = json.as_ref().and_then(|j| j.get("cron")?.as_array());
    let mut found = Vec::new();
    for entry in all.into_iter().flatten() {
        let part = |key: &str| entry.get(key).and_then(Value::as_str);
        let Some(command) = part("command") else {
            continue;
        };
        let line = line_of(text, command);
        let time = part("schedule").and_then(|time| times::time(time, Form::Five, path, line));
        ends.times.extend(time);
        found.push(Command {
            text: command.to_string(),
            folder: None,
            line,
        });
    }
    found
}

fn of_railway(settings: Option<Value>, text: &str) -> Vec<Command> {
    let command = settings.as_ref().and_then(|settings| {
        let deploy = settings.get("deploy")?;
        deploy.get("cronSchedule")?;
        deploy.get("startCommand")?.as_str()
    });
    let command = command.map(|command| Command {
        text: command.to_string(),
        folder: None,
        line: line_of(text, command),
    });
    command.into_iter().collect()
}

/// A line of YAML: how deep it stands, whether an item of a list starts there, its key and value.
struct Line<'t> {
    number: usize,
    /// Of the key, behind the dash.
    depth: usize,
    is_item: bool,
    key: &'t str,
    value: &'t str,
}

fn yaml(text: &str) -> Vec<Line<'_>> {
    let lines = text.lines().zip(1..).filter_map(|(line, number)| {
        let inner = line.trim_start();
        if inner.is_empty() || inner.starts_with('#') {
            return None;
        }
        let bare = inner.strip_prefix("- ").map(str::trim_start);
        let content = bare.unwrap_or(inner);
        let (key, value) = content.split_once(':').unwrap_or((content, ""));
        Some(Line {
            number,
            depth: line.len() - content.len(),
            is_item: bare.is_some(),
            key: key.trim(),
            value: plain(value),
        })
    });
    lines.collect()
}

/// A value without its quotes and the comment behind it.
fn plain(value: &str) -> &str {
    let value = value.trim();
    match value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        Some(quote) => value[1..].rsplit_once(quote).map_or(value, |(v, _)| v),
        None => value.split(" #").next().unwrap_or(value).trim_end(),
    }
}

fn of_render(text: &str) -> Vec<Command> {
    let lines = yaml(text);
    let mut found = Vec::new();
    for (i, kind) in lines.iter().enumerate() {
        if (kind.key, kind.value) != ("type", "cron") {
            continue;
        }
        // The keys of the same item, before and behind this one.
        let start = lines[..=i]
            .iter()
            .rposition(|l| l.is_item && l.depth == kind.depth);
        let start = start.unwrap_or(i);
        let is_end = |l: &Line<'_>| l.depth < kind.depth || (l.depth == kind.depth && l.is_item);
        let end = lines[start + 1..].iter().position(is_end);
        let end = end.map_or(lines.len(), |n| start + 1 + n);
        let own = || lines[start..end].iter().filter(|l| l.depth == kind.depth);
        let folder = own().find(|l| l.key == "rootDir").map(|l| l.value);
        let commands = own().filter(|l| matches!(l.key, "startCommand" | "dockerCommand"));
        found.extend(commands.map(|l| Command {
            text: l.value.to_string(),
            folder: folder.map(str::to_string),
            line: l.number,
        }));
    }
    found
}

fn of_kubernetes(text: &str) -> Vec<Command> {
    let lines = yaml(text);
    let written: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    // One file may hold several things, each behind `---`.
    for part in lines.split(|l| l.key.starts_with("---")) {
        if !part.iter().any(|l| (l.key, l.value) == ("kind", "CronJob")) {
            continue;
        }
        for (i, command) in part.iter().enumerate().filter(|(_, l)| l.key == "command") {
            let mut words = list(&part[i..], &written);
            // Up to the next container, or to the end of this one.
            let is_end =
                |l: &Line<'_>| l.depth < command.depth || (l.depth == command.depth && l.is_item);
            let own = part.iter().enumerate().skip(i + 1);
            let args = own
                .take_while(|(_, l)| !is_end(l))
                .find(|(_, l)| l.key == "args" && l.depth == command.depth);
            if let Some((args, _)) = args {
                words.extend(list(&part[args..], &written));
            }
            // `sh -c "python a.py"` holds the whole command in one word.
            let of_shell = words.iter().position(|w| w == "-c" || w == "-lc");
            let text = of_shell.and_then(|i| words.get(i + 1).cloned());
            found.push(Command {
                text: text.unwrap_or_else(|| words.join(" ")),
                folder: None,
                line: command.number,
            });
        }
    }
    found
}

/// The words behind a key: `["a", "b"]`, or an item for each on the lines below.
fn list(lines: &[Line<'_>], written: &[&str]) -> Vec<String> {
    let Some((key, below)) = lines.split_first() else {
        return Vec::new();
    };
    if key.value.starts_with('[') {
        let words = key.value.trim_matches(['[', ']']).split(',');
        let words = words.map(|w| plain(w).to_string());
        return words.filter(|w| !w.is_empty()).collect();
    }
    let items = below
        .iter()
        .take_while(|l| l.is_item && l.depth > key.depth);
    let whole = items.filter_map(|l| written.get(l.number - 1)?.trim().strip_prefix('-'));
    whole.map(|item| plain(item).to_string()).collect()
}
