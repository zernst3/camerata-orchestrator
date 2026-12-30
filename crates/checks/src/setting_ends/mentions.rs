//! Names that stand as a word in files no reader knows. A start script, a compose file or a
//! workflow that names a setting may set it, and any code that writes a name may read it.
//! What JavaScript and TypeScript set, their own reader finds. Other languages also write a name
//! in small letters: `redis_uri`, `redis.uri` and `redis-uri` all read `REDIS_URI`.

use std::collections::{BTreeMap, BTreeSet};

use super::example_file::{is_env_file, is_example};
use super::form::{Ends, Kind, Read, SettingName, Why};
use super::images::lies_in;
use super::odd_words::is_in_list;
use super::parts::{plain, Parts};
use super::prose::Prose;
use crate::client_server::server::packages::Packages;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// Whether the file at `path` is a compose or a deploy file, which names what an app needs.
fn deploys(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or(file);
    matches!(stem, "docker-compose" | "compose" | "Dockerfile")
        || matches!(
            file,
            "fly.toml"
                | "render.yaml"
                | "netlify.toml"
                | "wrangler.toml"
                | "wrangler.json"
                | "wrangler.jsonc"
                | "app.yaml"
                | "serverless.yml"
        )
}

/// Whether the file at `path` is of a kind that can set a setting: data that a tool reads, a
/// script of the shell, or `.env` itself.
fn may_set(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    // `servers.json.example` is a file of the same kind.
    let patterns = [".example", ".sample", ".template", ".dist"];
    let file = patterns
        .iter()
        .find_map(|end| file.strip_suffix(end))
        .unwrap_or(file);
    let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
    deploys(path)
        || file.starts_with(".env")
        || matches!(file, "Procfile" | "Makefile")
        || matches!(
            ending,
            "bat"
                | "bicep"
                | "cmd"
                | "env"
                | "hcl"
                | "json"
                | "jsonc"
                | "ps1"
                | "sh"
                | "tf"
                | "toml"
                | "yaml"
                | "yml"
        )
}

/// Whether the file at `path` is of a language, or of its settings, that reads a setting under a
/// name in small letters. Python has a reader of its own for that.
fn writes_small(path: &str) -> bool {
    matches!(
        ending(path),
        "cs" | "ex"
            | "exs"
            | "go"
            | "java"
            | "kt"
            | "php"
            | "properties"
            | "rb"
            | "rs"
            | "scala"
            | "swift"
            | "toml"
            | "yaml"
            | "yml"
    )
}

fn ending(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ending)| ending)
}

/// Whether a reader of this comparison knows the language of the file at `path`.
fn has_reader(path: &str) -> bool {
    matches!(
        ending(path),
        "cjs" | "cts" | "js" | "jsx" | "mjs" | "mts" | "py" | "ts" | "tsx"
    )
}

/// The names that code gives a variable of its own: `const BOT_TOKEN = ..`.
fn own_variables(files: &[(String, String)]) -> BTreeSet<&str> {
    let code = files.iter().filter(|(path, _)| has_reader(path));
    let mut found = BTreeSet::new();
    for (path, text) in code {
        let mut prose = None;
        for line in text.lines() {
            let mut line = line.trim_start();
            for word in ["export ", "const ", "let ", "var "] {
                line = line.strip_prefix(word).unwrap_or(line);
            }
            let is_part = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
            let end = line.find(|c| !is_part(c)).unwrap_or(line.len());
            let after = line[end..].trim_start();
            if end < 3 || !after.starts_with(['=', ':']) || after.starts_with("==") {
                continue;
            }
            // A line of a file that the code writes is none of the code.
            let start = line.as_ptr() as usize - text.as_ptr() as usize;
            let is_python = path.ends_with(".py");
            let prose = prose.get_or_insert_with(|| Prose::of(text, is_python));
            if !prose.holds(start) {
                found.insert(&line[..end]);
            }
        }
    }
    found
}

/// What one place where a name stands does with it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Sets,
    Uses,
    /// It may do either.
    Both,
    Nothing,
}

/// What a file of settings does with the name between `before` and `after`.
fn in_data(before: &str, after: &str) -> Does {
    let start = before.trim_start();
    if start.starts_with('#') || start.starts_with("//") {
        return Does::Nothing;
    }
    // The setting has the same name where it comes from: `A: ${{ secrets.A }}`.
    if before.ends_with("secrets.") || before.ends_with("vars.") {
        return Does::Nothing;
    }
    if before.ends_with('$')
        || before.ends_with("${")
        || before.ends_with("env.")
        || before.ends_with("env:")
        || (before.ends_with('%') && after.starts_with('%'))
    {
        return Does::Uses;
    }
    let after = after.trim_start_matches(['"', '\'']).trim_start();
    if after.starts_with([':', '=']) && !after.starts_with("==") {
        return Does::Sets;
    }
    let before = before.trim_end_matches(['"', '\'', ' ']);
    let is_listed = matches!(before.trim_start(), "-" | "ARG");
    let is_named = ["key:", "key\":", "name:", "name\":", "name ="]
        .iter()
        .any(|key| before.ends_with(key));
    match (is_listed && after.is_empty()) || is_named {
        true => Does::Sets,
        false => Does::Both,
    }
}

/// Names that code gives to the value of another setting: `{ QUEUE_HOST: process.env.BROKER_HOST }`.
/// `config.QUEUE_HOST` asks for no setting of that name then.
fn fields<'f>(
    files: &'f [(String, String)],
    ends: &Ends,
    wanted: &BTreeSet<&str>,
) -> BTreeSet<&'f str> {
    let read: BTreeSet<&str> = ends.reads.iter().map(|r| r.name.as_str()).collect();
    let mut found = BTreeSet::new();
    for (path, text) in files.iter().filter(|(path, _)| has_reader(path)) {
        let here = ends.reads.iter().filter(|r| r.place.file == *path);
        let here: BTreeSet<usize> = here.map(|r| r.place.line as usize).collect();
        if here.is_empty() {
            continue;
        }
        for (line, i) in text.lines().zip(1..) {
            // The value may start on the line below.
            if !here.contains(&i) && !here.contains(&(i + 1)) {
                continue;
            }
            let named = words(line).filter(|(word, _, after)| {
                wanted.contains(word) && !read.contains(word) && gets_a_value(after)
            });
            found.extend(named.map(|(word, _, _)| word));
        }
    }
    found
}

/// Whether code gets the value there: `os.environ["A"]`, `getenv("A")`, `env.A`, and
/// `"A" in os.environ`.
fn is_asked_for(before: &str, after: &str) -> bool {
    let start = before.trim_end_matches(['"', '\'', '`', '\\']);
    let is_read = ["environ[", "environ.get(", "getenv(", "env[", "env.", "$"];
    let behind = after.trim_start_matches(['"', '\'', '`']).trim_start();
    let behind = behind.strip_prefix("not ").unwrap_or(behind);
    // `"A" in os.environ`, and no `A in your .env` or `A in the environment`.
    let is_looked_up = behind.strip_prefix("in ").is_some_and(|of| {
        let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.');
        let of = of.split(|c| !is_part(c)).next().unwrap_or(of);
        of.contains("env") && !of.starts_with('.') && of != "environment"
    });
    is_read.iter().any(|sign| start.ends_with(sign)) || is_looked_up
}

/// Whether a text asks for the setting, or sets it, with a command: `echo $QUEUE_HOST`,
/// `docker run -e QUEUE_HOST` and `QUEUE_HOST=a` at the start of a line.
fn is_in_command(before: &str, after: &str, is_python: bool) -> bool {
    let is_asked = ["$", "${", "%", "-e ", "--env ", "export ", "unset ", "env."]
        .iter()
        .any(|sign| before.ends_with(sign));
    let quoted = before;
    // In a text of Python the sign is for the eyes only.
    let is_quote = |c: char| matches!(c, '"' | '\'' | '\\') || (c == '`' && !is_python);
    let before = before.trim_end_matches(is_quote);
    let is_start = before.trim().is_empty() || before.len() < quoted.len();
    is_asked || is_asked_for(before, after) || (is_start && after.starts_with('='))
}

/// Whether what stands behind a name gives it a value: `=`, `:`, `": ` and `"] = `.
fn gets_a_value(after: &str) -> bool {
    let after = after.trim_start_matches(['"', '\'', '`', ']']).trim_start();
    after.starts_with([':', '=']) && !after.starts_with("==")
}

/// Whether the code only gives the name a value there, or takes it away: `env["A"] = b`,
/// `monkeypatch.setenv("A", b)`, `setVar("A", b)`, `delete process.env.A`.
pub(super) fn is_set_there(before: &str, after: &str) -> bool {
    let behind = after.trim_start_matches(['"', '\'', '`']);
    let is_quoted = behind.len() < after.len();
    let is_given = |text: &str| {
        let text = text.trim_start();
        text.starts_with('=') && !text.starts_with("==") && !text.starts_with("=>")
    };
    if before.ends_with("env.") {
        return is_given(after) || before.trim_end_matches(|c| c != ' ').ends_with("delete ");
    }
    if !is_quoted {
        return false;
    }
    if behind.strip_prefix(']').is_some_and(is_given) {
        return true;
    }
    // The function whose arguments these are.
    let Some((callee, arguments)) = open_call(before) else {
        return false;
    };
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let name = callee.rsplit(|c| !is_part(c)).next().unwrap_or(callee);
    let owner = callee.strip_suffix(name).unwrap_or(callee);
    let name = name.to_ascii_lowercase();
    let sets = ["del", "put", "remove", "save", "set", "unset"];
    let sets = sets.iter().any(|start| name.starts_with(start)) && !name.starts_with("setting");
    // `a = env.pop("A")` asks for it as well.
    let is_dropped = name == "pop" && !owner.contains('=') && !owner.contains("return ");
    // `missing.append("A")` is for the message.
    let owner = owner.to_ascii_lowercase();
    let is_told = matches!(name.as_str(), "add" | "append" | "push")
        && ["error", "issue", "missing", "problem", "warning"]
            .iter()
            .any(|word| owner.trim_end_matches('.').contains(word));
    let is_only_name = arguments.trim_matches(['"', '\'', '`']).is_empty();
    // `set_key(str(path), "A", b)` writes a file, and `set_of(a, "A")` may be anything.
    let is_written = arguments.contains(',') && name.starts_with("set_key");
    (is_only_name || is_written || !arguments.contains(')')) && (sets || is_dropped || is_told)
}

/// The text before the last `(` that is still open, and what stands behind it.
fn open_call(before: &str) -> Option<(&str, &str)> {
    let mut closed = 0;
    let at = before.rfind(|c| {
        match c {
            ')' => closed += 1,
            '(' if closed > 0 => closed -= 1,
            '(' => return true,
            _ => {}
        }
        false
    })?;
    Some((&before[..at], &before[at + 1..]))
}

/// Whether a name in quotes only says what the value beside it is called: `{"A": str(b)}` for
/// another program, and `("A", self.token)` in a list of what is missing. `{"A": "a"}` and
/// `{"A": str}` say what the setting `A` is read into.
fn is_a_label(before: &str, after: &str) -> bool {
    let Some(behind) = after.strip_prefix(['"', '\'']) else {
        return false;
    };
    let before = before.trim_end_matches(['"', '\'']);
    let is_first = before.ends_with('(') && {
        // `lookup("A", b.c)` may read it.
        let owner = before.trim_end_matches('(').trim_end();
        before.ends_with("((") || owner.is_empty() || owner.ends_with(['[', ',', '='])
    };
    let value = match (behind.strip_prefix(':'), behind.strip_prefix(',')) {
        (Some(value), _) if before.trim_end().ends_with(['{', ',']) || before.trim().is_empty() => {
            value
        }
        (_, Some(value)) if is_first => value,
        _ => return false,
    };
    let value = value.trim_start();
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.');
    let end = value.find(|c| !is_part(c)).unwrap_or(value.len());
    let (word, rest) = value.split_at(end);
    // `Optional[str]`, `Field(..)` and `str` are types.
    let last = word.rsplit('.').next().unwrap_or(word);
    let is_small = last.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
    is_small && (rest.starts_with('(') || (word.contains('.') && !rest.starts_with('[')))
}

/// Whether a line tells a person something: `raise ValueError("A is missing")`.
fn tells(line: &str) -> bool {
    let line = line.trim_start();
    let starts = [
        "raise ",
        "throw ",
        "logger.",
        "logging.",
        "log.",
        "console.",
        "warnings.",
    ];
    starts.iter().any(|start| line.starts_with(start))
}

/// Whether a name is a field of something that the code made itself: `config.A`, `config["A"]`,
/// `config.get("A")`, or gets its value there.
fn is_of_a_field(before: &str, after: &str) -> bool {
    let owner = before.trim_end_matches(['"', '\'', '`']);
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | ')' | ']');
    let of_get = owner.strip_suffix(".get(").is_some_and(|of| {
        let of = of.to_ascii_lowercase();
        ["config", "settings", "conf", "cfg", "options"]
            .iter()
            .any(|name| of.ends_with(name))
    });
    let is_indexed = owner
        .strip_suffix('[')
        .is_some_and(|of| of.ends_with(is_part));
    of_get || is_indexed || before.ends_with('.') || gets_a_value(after)
}

/// What code does with the name between `before` and `after`. A variable of the code itself says
/// nothing about a setting with the same name.
fn in_code(before: &str, after: &str, is_own: bool, is_field: bool) -> Does {
    if (is_field && is_of_a_field(before, after)) || is_set_there(before, after) {
        return Does::Nothing;
    }
    let is_quoted = before.ends_with(['"', '\'', '`']) && after.starts_with(['"', '\'', '`']);
    match is_quoted || before.ends_with("env.") || !is_own {
        true => Does::Uses,
        false => Does::Nothing,
    }
}

/// Whether a line of a language that nobody reads here is only for a person.
pub(super) fn is_remark(line: &str) -> bool {
    let line = line.trim_start();
    ["#", "//", "--", "<!--"]
        .iter()
        .any(|sign| line.starts_with(sign))
}

/// Whether `word`, a part of `text`, stands in `import { A, B } from "$env/static/private"`. A module
/// that is made while the app is built gives the settings so.
fn is_imported(text: &str, word: &str) -> bool {
    let before = &text[..word.as_ptr() as usize - text.as_ptr() as usize];
    let is_open = before
        .rfind(['{', '}'])
        .filter(|at| before[*at..].starts_with('{'));
    is_open.is_some_and(|at| before[..at].trim_end().ends_with("import"))
}

/// Whether the file names other files and nothing else: `.gitignore`.
fn is_list_of_files(path: &str) -> bool {
    path.ends_with("ignore") || path.ends_with(".lock")
}

/// Whether the file is a page or a report with marks: `<td>A</td>`.
fn is_markup(path: &str) -> bool {
    let ends = [".htm", ".html", ".xml", ".svg"];
    ends.iter().any(|end| path.ends_with(end))
}

/// Whether a text in a file of data has more words around the name, and is no command.
fn is_in_sentence(before: &str, after: &str) -> bool {
    let start = before.rsplit('"').next().unwrap_or(before);
    let end = after.split('"').next().unwrap_or(after);
    let is_word = |c: char| c.is_alphabetic() || c == ' ';
    let is_text = start.ends_with(' ') || end.starts_with([' ', '.', ',']);
    is_text
        && !start.ends_with("-e ")
        && (start
            .chars()
            .chain(end.chars())
            .filter(|c| is_word(*c))
            .count()
            >= 12)
}

/// Whether `line` gives the setting `word` its own value from outside.
fn hands_on(line: &str, word: &str) -> bool {
    let line = line.trim_start().trim_start_matches(['-', ' ', '"', '\'']);
    let rest = line.strip_prefix(word);
    rest.is_some_and(|rest| rest.starts_with([':', '=', '"', '\'']))
}

/// Whether what stands before `word` gives it to the setting of the same name: `"A": "${`.
fn is_given_itself(before: &str, word: &str) -> bool {
    let key = before.strip_suffix("${").or(before.strip_suffix('$'));
    let key = key.map(|key| key.trim_end_matches(['"', '\'', ' ']));
    let key = key.and_then(|key| key.strip_suffix([':', '=']));
    let key = key.map(|key| key.trim_end_matches(['"', '\'', ' ']));
    // `SHOP_KEY=${KEY}` gives the setting `KEY` to another one.
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    key.and_then(|key| key.strip_suffix(word))
        .is_some_and(|before| !before.ends_with(is_part))
}

/// Whether the place that sets `word` in a file of settings has a value for it. `next` is the line
/// below, where a list has the value of the name above.
fn has_value(word: &str, before: &str, after: &str, next: &str) -> bool {
    let behind = after.trim_start_matches(['"', '\'']).trim_start();
    let Some(value) = behind.strip_prefix([':', '=']) else {
        let named = before.trim_end_matches(['"', '\'', ' ']);
        if named.ends_with(':') || named.ends_with("name =") {
            let near = [after, next].map(str::to_ascii_lowercase);
            let mut near = near.iter();
            return near.any(|t| t.contains("value") || t.contains("from"));
        }
        return matches!(named.trim(), "ENV" | "setenv");
    };
    let value = value.trim().trim_matches(['"', '\'', ',']);
    let hands_on = value
        .strip_prefix('$')
        .map(|v| v.trim_start_matches(['{', '(']))
        .and_then(|v| v.strip_prefix(word))
        .is_some_and(|v| !v.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
    let small = value.to_ascii_lowercase();
    // `${config:key}` and `config.key` hand on what a person fills in somewhere, `<your key>` is
    // for a person too, and `{` starts what a list says about the name.
    let is_filled_in = ["config.", "${config", "${user", "your", "<", "{"];
    let is_filled_in = is_filled_in.iter().any(|start| small.starts_with(start));
    !(value.is_empty() || hands_on || is_filled_in)
}

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let described = files.iter();
    let described = described.filter(|(path, _)| deploys(path) && !skipped(path));
    ends.described
        .extend(described.map(|(path, _)| packages.folder_of(path).to_string()));
    let wanted: BTreeSet<&str> = ends
        .reads
        .iter()
        .map(|r| r.name.as_str())
        .chain(ends.sets.iter().map(|s| s.name.as_str()))
        .chain(ends.given.iter().map(|s| s.name.as_str()))
        .collect();
    // Where code sets a name it doesn't use it.
    let written: BTreeSet<(&str, u32, &str)> = ends
        .sets
        .iter()
        .filter(|s| s.kind == Kind::Code)
        .map(|s| (s.place.file.as_str(), s.place.line, s.name.as_str()))
        .collect();
    let of_others: BTreeSet<(&str, u32)> = ends
        .of_others
        .iter()
        .map(|(file, line)| (file.as_str(), *line))
        .collect();
    let own = own_variables(files);
    let fields = fields(files, ends, &wanted);
    let mut given_in: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (path, line) in &ends.handed {
        let lines = given_in.entry(path.as_str()).or_default();
        lines.insert(*line as usize);
    }
    let (mut elsewhere, mut valued) = (BTreeSet::new(), BTreeSet::new());
    let mut set_in: BTreeMap<&str, (&str, u32)> = BTreeMap::new();
    let (mut used, mut used_by_tests) = (BTreeSet::new(), BTreeSet::new());
    let mut used_beside: BTreeSet<&str> = BTreeSet::new();
    // Code that asks for settings by names it doesn't show may go through a table of them, which may
    // stand in another file: `{k: os.environ.get(k, v) for k, v in DEFAULTS.items()}`.
    let is_gone_through = ends.not_read.iter().any(|n| n.why == Why::NameNotShown);
    // Names with a place that may take the value, and not only the word.
    let mut asked: BTreeSet<&str> = BTreeSet::new();
    let (mut asked_by_tests, mut set_by_tests) = (BTreeSet::new(), BTreeSet::new());
    let mut parts = Parts::default();
    for (path, text) in files {
        crate::ends_stop::look_now();
        let is_installed = directory_of(path).split('/').any(|f| f == "node_modules");
        if is_example(path) || is_env_file(path) {
            // `QUEUE_URL=queue://${QUEUE_HOST}` uses the other setting.
            let all = text.lines().filter(|l| !l.trim_start().starts_with('#'));
            let made_of = all.flat_map(words).filter(|(word, before, _)| {
                wanted.contains(word) && (before.ends_with('$') || before.ends_with("${"))
            });
            let made_of: Vec<&str> = made_of.map(|(word, _, _)| word).collect();
            used.extend(made_of.iter().copied());
            asked.extend(made_of);
        }
        if is_page(path) || is_installed || is_example(path) {
            continue;
        }
        // A committed `.env` sets names and reads none, and a file of types only declares them.
        let (sets, uses) = (
            may_set(path),
            !is_env_file(path) && !path.ends_with(".d.ts"),
        );
        if uses && !skipped(path) && !super::compare::is_folder_beside(directory_of(path)) {
            parts.read(text);
        }
        if uses && writes_small(path) {
            let is_sign = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
            for whole in text.split(|c| !is_sign(c)) {
                // `redis.uri`, and `config.redis_uri`.
                for word in std::iter::once(whole).chain(whole.split('.')) {
                    // What stands in capitals is looked at below.
                    if word.bytes().any(|b| b.is_ascii_lowercase()) {
                        let word = word.to_ascii_uppercase().replace(['.', '-'], "_");
                        let wanted = wanted.get(word.as_str()).copied();
                        used.extend(wanted);
                        asked.extend(wanted);
                    }
                }
            }
        }
        // What a workflow sets is for its own steps, and no host of the app.
        let (is_workflow, is_code) = (path.starts_with(".github/"), has_reader(path));
        let is_try = is_for_a_try(path);
        // A script of the shell in such a folder may start the app.
        let is_apart = is_workflow || (is_code && super::compare::is_file_beside(path));
        let handed: BTreeSet<usize> = given_in.get(path.as_str()).cloned().unwrap_or_default();
        let is_handed = |line: u32| handed.contains(&(line as usize));
        let next = text.lines().skip(1).chain(std::iter::once(""));
        let mut prose = None;
        let is_test = skipped(path);
        let is_of_a_host = text.contains("mcpServers");
        for ((line, at), next) in text.lines().zip(1..).zip(next) {
            for (word, before, after) in words(line).filter(|(w, _, _)| wanted.contains(w)) {
                if is_test && (is_set_there(before, after) || gets_a_value(after)) {
                    set_by_tests.insert(word);
                } else if is_test && (is_asked_for(before, after) || !is_code) {
                    asked_by_tests.insert(word);
                }
                let does = match (is_code, sets || path.ends_with(".ini")) {
                    (true, _) if written.contains(&(path.as_str(), at, word)) => Does::Nothing,
                    // A test gives the app `{"A": "a"}`.
                    (true, _) if is_test && line.contains("environ") && gets_a_value(after) => {
                        Does::Nothing
                    }
                    (true, _) => {
                        let does =
                            in_code(before, after, own.contains(word), fields.contains(word));
                        let start = word.as_ptr() as usize - text.as_ptr() as usize;
                        let is_python = path.ends_with(".py");
                        let is_told = does == Does::Uses && {
                            let is_a_label = !is_gone_through && is_a_label(before, after);
                            let prose = prose.get_or_insert_with(|| Prose::of(text, is_python));
                            is_a_label
                                || prose.is_never_run(start)
                                || (prose.holds(start)
                                    && (tells(line) || !is_in_command(before, after, is_python)))
                        };
                        match is_told {
                            true => Does::Nothing,
                            false => does,
                        }
                    }
                    // `A: ${A:?set A}` in what starts the app hands the name on, and nothing reads
                    // it there.
                    (_, true)
                        if before.contains('$')
                            && is_handed(at)
                            && (hands_on(line, word) || is_given_itself(before, word)) =>
                    {
                        Does::Nothing
                    }
                    // The host of an AI tool starts this program so, and hands the name on.
                    (_, true) if is_of_a_host && is_given_itself(before, word) => Does::Nothing,
                    (_, true) if path.ends_with(".json") && is_in_sentence(before, after) => {
                        Does::Nothing
                    }
                    (_, true) => in_data(before, after),
                    _ if is_remark(line) || is_list_of_files(path) => Does::Nothing,
                    _ if is_markup(path) && !before.ends_with(['$', '{']) => Does::Nothing,
                    _ => Does::Uses,
                };
                let is_foreign = || {
                    of_others.contains(&(path.as_str(), at))
                        || is_for_a_sister(ends, path, at, word)
                };
                if sets && !is_workflow && matches!(does, Does::Sets | Does::Both) && !is_foreign()
                {
                    elsewhere.insert(word);
                    set_in.entry(word).or_insert((path, at));
                    let is_env = is_env_file(path);
                    let gets_one = !is_try && (is_env || has_value(word, before, after, next));
                    if gets_one && valued.insert(word) {
                        set_in.insert(word, (path, at));
                    }
                }
                if uses && matches!(does, Does::Uses | Does::Both) {
                    let may_take = !is_code
                        || is_asked_for(before, after)
                        || before.ends_with("${")
                        || is_in_list(line, word)
                        || is_imported(text, word);
                    if may_take && !is_test {
                        asked.insert(word);
                    }
                    match (is_test, is_apart) {
                        (true, _) => used_by_tests.insert(word),
                        (_, true) => used_beside.insert(word),
                        _ => used.insert(word),
                    };
                }
            }
        }
    }
    let kept = |names: BTreeSet<&str>| names.into_iter().filter_map(SettingName::read).collect();
    let beside: BTreeMap<&str, Vec<String>> = wanted
        .iter()
        .map(|name| (*name, parts.beside(name)))
        .filter(|(_, beside)| !beside.is_empty())
        .collect();
    ends.any_name |= parts.of_words;
    ends.put_together = kept(beside.keys().copied().collect());
    ends.from_outside = kept(from_outside(files, beside));
    ends.elsewhere = kept(elsewhere);
    let places = set_in.into_iter().filter_map(|(name, (path, at))| {
        Some((
            SettingName::read(name)?,
            super::example_file::at(path, at as usize),
        ))
    });
    ends.set_in = places.collect();
    ends.valued = kept(valued);
    // A setting for tests may well stand in the example.
    let is_for_tests = |name: &&str| name.split('_').any(|w| matches!(w, "CI" | "E2E" | "TEST"));
    let of_tests = used_by_tests
        .into_iter()
        .filter(|name| !used.contains(name));
    let (for_tests, of_tests) = of_tests.partition::<BTreeSet<_>, _>(is_for_tests);
    used.extend(for_tests);
    asked_by_tests.retain(|name| of_tests.contains(name) && !set_by_tests.contains(name));
    ends.asked_by_tests = kept(asked_by_tests);
    ends.used_by_tests = kept(of_tests);
    let only_written = used.iter().copied().filter(|name| !asked.contains(name));
    ends.only_written = kept(only_written.collect());
    used_beside.retain(|name| !used.contains(name));
    ends.used_beside = kept(used_beside);
    ends.used = kept(used);
}

/// Whether a line gives the setting to a program of the app that has none of the code that reads it,
/// and reads settings of its own.
fn is_for_a_sister(ends: &Ends, path: &str, line: u32, name: &str) -> bool {
    let Some(parts) = ends.own_starts.get(&(path.to_string(), line)) else {
        return false;
    };
    let mut reads = ends.reads.iter().filter(|r| r.name.as_str() == name);
    let is_there = |r: &Read| parts.iter().any(|part| lies_in(&r.place.file, part));
    !parts.is_empty() && !reads.any(is_there)
}

/// The names of which no file holds the other part. `beside` has those parts of each name.
fn from_outside<'n>(
    files: &[(String, String)],
    mut beside: BTreeMap<&'n str, Vec<String>>,
) -> BTreeSet<&'n str> {
    for (path, text) in files {
        if beside.is_empty() {
            break;
        }
        crate::ends_stop::look_now();
        if is_page(path) || is_example(path) {
            continue;
        }
        let wanted: BTreeSet<&str> = beside.values().flatten().map(String::as_str).collect();
        let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        let longest = wanted.iter().map(|w| w.len()).max().unwrap_or(0);
        let words = text.split(|c| !is_part(c));
        let words = words.filter(|w| !w.is_empty() && w.len() <= 2 * longest);
        // The name itself, where the app is started, is no part of one.
        let words = words.filter(|w| !beside.contains_key(w));
        let here: BTreeSet<String> = words
            .map(plain)
            .filter(|word| wanted.contains(word.as_str()))
            .collect();
        beside.retain(|_, parts| !parts.iter().any(|part| here.contains(part)));
    }
    beside.into_keys().collect()
}

/// Whether the file at `path` belongs to a test, a run that only checks the code, or an example. What
/// it sets says nothing about the app that somebody sets up.
pub(super) fn is_for_a_try(path: &str) -> bool {
    let is_sign = |word: &str| {
        matches!(
            word,
            "ci" | "e2e" | "example" | "examples" | "sample" | "samples" | "test" | "tests"
        )
    };
    skipped(path)
        || path
            .split(['/', '.', '-', '_'])
            .any(|word| is_sign(&word.to_ascii_lowercase()))
}

/// A page tells a person about a setting, and does nothing with it.
pub(super) fn is_page(path: &str) -> bool {
    [".md", ".mdx", ".rst", ".txt", "PKG-INFO"]
        .iter()
        .any(|end| path.ends_with(end))
}

/// Whether `code` reads a file with settings: `load(".env")`, `dotenv.parse(..)`.
pub(super) fn loads_env_file(code: &str) -> bool {
    [
        "\".env", "'.env", "`.env", "/.env", "dotenv", "env_file", "envFile",
    ]
    .iter()
    .any(|sign| code.contains(sign))
}

/// The words of a line, each with what stands before and behind it.
fn words(line: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + line[from..].find(is_part)?;
        let end = line[start..].find(|c| !is_part(c));
        let end = end.map_or(line.len(), |i| start + i);
        from = end;
        Some((&line[start..end], &line[..start], &line[end..]))
    })
}
