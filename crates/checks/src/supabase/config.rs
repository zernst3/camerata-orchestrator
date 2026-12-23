//! The Supabase project settings file: which file is in force, and the `[api].schemas` list in it
//! (the exposed-schema set every RLS finding in this module scopes against, see the design memo
//! §3, step 1).
//!
//! # Which file
//!
//! The Supabase command line reads one of three files in the `supabase` directory, with the same
//! keys in each. Its own page on the formats
//! (<https://supabase.com/docs/guides/local-development/cli/config-formats>, opened 2026-12-22)
//! says that a `config.json` or `config.jsonc` takes precedence over `config.toml`, and that having
//! both `config.json` and `config.jsonc` is an error. [`read_settings`] follows it.
//!
//! # A file that cannot be read is said, never guessed
//!
//! Settings that do not parse come back as [`Unreadable`]. The caller must not treat them as "the
//! default schemas": it reports that the settings could not be read, and why.

use std::collections::BTreeSet;

use crate::firebase::json_lite::{self, Json};

/// The TOML settings file, which `supabase init` wrote before command line version 3.4.0.
pub const CONFIG_TOML: &str = "supabase/config.toml";
/// The JSON settings file with comments and trailing commas, the default since version 3.4.0.
pub const CONFIG_JSONC: &str = "supabase/config.jsonc";
/// The plain JSON settings file.
pub const CONFIG_JSON: &str = "supabase/config.json";

/// Why the settings in force could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The settings file the reason is about.
    pub file: String,
    /// 1-based line of the problem, `0` when it is about the file as a whole.
    pub line: usize,
    /// The reason, in the words Coverage prints.
    pub reason: String,
}

/// The settings a project's files give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The schemas the API exposes. The default when no file says otherwise, and also when
    /// [`Settings::unreadable`] is set: `public` is served by default, and for every other schema
    /// the caller has to say that it does not know.
    pub exposed_schemas: BTreeSet<String>,
    /// The Data API is switched off (`api.enabled = false`), so no schema is served at all.
    pub api_off: bool,
    /// The settings file lists the schemas itself.
    pub lists_schemas: bool,
    /// The settings file in force, if the project has one.
    pub file: Option<String>,
    /// Set when the settings in force could not be read.
    pub unreadable: Option<Unreadable>,
}

/// Read the settings in force from the Supabase directory at the repo root (`supabase/`).
pub fn read_settings(files: &[(String, String)]) -> Settings {
    read_settings_in(files, "supabase/")
}

/// Read the settings in force from the Supabase directory `dir` (a repo-relative path ending in
/// `supabase/`, e.g. `supabase/` at the root or `apps/web/supabase/` for a project in a
/// subfolder). The returned [`Settings::file`] is the full repo-relative path, so a coverage row
/// points at the real file.
pub fn read_settings_in(files: &[(String, String)], dir: &str) -> Settings {
    let path_of = |name: &str| format!("{dir}{name}");
    let find = |name: &str| {
        let wanted = path_of(name);
        files
            .iter()
            .find(|(path, _)| *path == wanted)
            .map(|(_, content)| content.as_str())
    };
    let (jsonc, json) = (find("config.jsonc"), find("config.json"));
    let (file, parsed) = match (jsonc, json, find("config.toml")) {
        (Some(_), Some(_), _) => (
            path_of("config.jsonc"),
            Err((
                0,
                format!(
                    "both `{}` and `{}` are present, which the Supabase command line refuses",
                    path_of("config.jsonc"),
                    path_of("config.json")
                ),
            )),
        ),
        (Some(text), None, _) => (path_of("config.jsonc"), exposed_schemas_in_json(text)),
        (None, Some(text), _) => (path_of("config.json"), exposed_schemas_in_json(text)),
        (None, None, Some(text)) => (path_of("config.toml"), exposed_schemas_in_toml(text)),
        (None, None, None) => {
            return Settings {
                exposed_schemas: default_schemas(),
                api_off: false,
                lists_schemas: false,
                file: None,
                unreadable: None,
            }
        }
    };
    let (api, unreadable) = match parsed {
        Ok(api) => (api, None),
        Err((line, reason)) => (
            Api {
                schemas: default_schemas(),
                listed: false,
                off: false,
            },
            Some(Unreadable {
                file: file.clone(),
                line,
                reason,
            }),
        ),
    };
    // The database can hold a list of its own, which goes before the file.
    let mut sql = files.iter().filter(|(path, _)| path.ends_with(".sql"));
    let set_in_sql = sql.any(|(_, text)| text.contains("pgrst.db_schema"));
    Settings {
        exposed_schemas: api.schemas,
        api_off: api.off && !set_in_sql,
        lists_schemas: api.listed,
        file: Some(file),
        unreadable,
    }
}

/// What the `api` section of a settings file says.
struct Api {
    schemas: BTreeSet<String>,
    /// The file lists them itself.
    listed: bool,
    off: bool,
}

impl Api {
    fn new(names: Option<BTreeSet<String>>, off: bool) -> Self {
        let named = names.filter(|names| !names.is_empty());
        Self {
            listed: named.is_some(),
            schemas: named.unwrap_or_else(default_schemas),
            off,
        }
    }
}

impl Settings {
    /// The schemas these settings say the API serves: none when it is switched off, `None` when
    /// nothing is known from them.
    pub(super) fn named_schemas(self) -> Option<BTreeSet<String>> {
        if self.api_off {
            Some(BTreeSet::new())
        } else {
            self.lists_schemas.then_some(self.exposed_schemas)
        }
    }
}

/// The `[api]` section of a `supabase/config.toml`, or the line and reason it cannot be read.
///
/// **Default divergence, documented deliberately:** falls back to the single-schema default
/// `{"public"}` per this executor build's spec (memo §3: "parse config.toml `[api].schemas`
/// (default `{"public"}`)"). This is narrower than Supabase's OWN CLI default of
/// `["public", "storage", "graphql_public"]`, which `SUPABASE-EXPOSURE-SCHEMAS-1`'s corpus
/// entry documents as the real-world default. The narrower default is a deliberate
/// simplification carried over from the build spec, not a correction of the corpus rule:
/// `storage`/`graphql_public` tables are covered by the dedicated storage-policy rules, not
/// this RLS checker, so scoping this checker's default to `public` alone avoids it silently
/// producing findings for schemas the storage-specific rules already own. Revisit if a future
/// pass wants this checker to also read `SUPABASE-EXPOSURE-SCHEMAS-1`'s parse directly.
///
/// A missing `[api]` table and an empty or absent `schemas` array give the default set. Never
/// panics.
fn exposed_schemas_in_toml(text: &str) -> Result<Api, (usize, String)> {
    // Behind the depth check (#990): a config nested too deep to parse safely is refused unread
    // (the scan's file walk lists it as not read, so it never reaches here there).
    let table = camerata_ai_detect::toml_guard::parse_table(text).map_err(|e| {
        if e.is_too_deep() {
            (0, e.to_string())
        } else {
            (0, "it is not valid TOML".to_string())
        }
    })?;
    let api = table.get("api");
    let names = api.and_then(|api| api.get("schemas")?.as_array().cloned());
    let names = names.map(|names| {
        names
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    });
    // `[remotes.production.api]` may switch it on again for the hosted project.
    let off = api.and_then(|api| api.get("enabled")?.as_bool()) == Some(false)
        && !table.contains_key("remotes");
    Ok(Api::new(names, off))
}

/// The `api.schemas` list of a `supabase/config.jsonc` or `config.json`: the same keys as the TOML
/// file. Comments and trailing commas are read in both. The reader caps the nesting.
fn exposed_schemas_in_json(text: &str) -> Result<Api, (usize, String)> {
    // An editor may leave a byte order mark, which is not part of the JSON.
    let (value, errors) = json_lite::parse(text.strip_prefix('\u{feff}').unwrap_or(text));
    if let Some(first) = errors.first() {
        return Err((
            first.line,
            format!("it is not valid JSON (line {}: {})", first.line, first.what),
        ));
    }
    let Some(root @ Json::Object(_)) = value else {
        return Err((0, "it holds no JSON object".to_string()));
    };
    let api = last(&root, "api");
    let names = match api.and_then(|api| last(api, "schemas")) {
        Some(Json::Array(items)) => Some(
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
        ),
        _ => None,
    };
    let enabled = api.and_then(|api| last(api, "enabled"));
    let off = matches!(enabled, Some(Json::Bool(false))) && last(&root, "remotes").is_none();
    Ok(Api::new(names, off))
}

/// The value of the last member named `key`: a repeated key keeps its last value in JSON.
fn last<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    match value {
        Json::Object(members) => members
            .iter()
            .rev()
            .find(|m| m.key == key)
            .map(|m| &m.value),
        _ => None,
    }
}

fn default_schemas() -> BTreeSet<String> {
    ["public".to_string()].into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn settings(files: &[(&str, &str)]) -> Settings {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect();
        read_settings(&files)
    }

    /// The same settings once per format: the TOML text and its JSON twin give one answer.
    fn both(toml: &str, json: &str) -> BTreeSet<String> {
        let from_toml = settings(&[(CONFIG_TOML, toml)]);
        assert_eq!(from_toml.unreadable, None, "{toml}");
        assert_eq!(from_toml.file.as_deref(), Some(CONFIG_TOML));
        for path in [CONFIG_JSONC, CONFIG_JSON] {
            let from_json = settings(&[(path, json)]);
            assert_eq!(from_json.unreadable, None, "{path}: {json}");
            assert_eq!(from_json.file.as_deref(), Some(path));
            assert_eq!(
                from_json.exposed_schemas, from_toml.exposed_schemas,
                "{path} must read like the TOML file: {json}"
            );
        }
        from_toml.exposed_schemas
    }

    #[test]
    fn missing_config_falls_back_to_public_only() {
        let got = settings(&[]);
        assert_eq!(got.exposed_schemas, default_schemas());
        assert_eq!((got.file, got.unreadable), (None, None));
        assert_eq!(both("", "{}"), default_schemas());
    }

    #[test]
    fn parses_single_schema() {
        assert_eq!(
            both(
                "[api]\nschemas = [\"public\"]\n",
                "{\"api\": {\"schemas\": [\"public\"]}}"
            ),
            default_schemas()
        );
    }

    #[test]
    fn parses_multiple_schemas() {
        assert_eq!(
            both(
                "[api]\nschemas = [\"public\", \"app\", \"billing\"]\n",
                "{\"api\": {\"schemas\": [\"public\", \"app\", \"billing\"]}}"
            ),
            set(&["public", "app", "billing"])
        );
    }

    #[test]
    fn missing_api_table_falls_back_to_default() {
        assert_eq!(
            both("[db]\nport = 5432\n", "{\"db\": {\"port\": 5432}}"),
            default_schemas()
        );
    }

    #[test]
    fn empty_schemas_array_falls_back_to_default() {
        assert_eq!(
            both("[api]\nschemas = []\n", "{\"api\": {\"schemas\": []}}"),
            default_schemas()
        );
    }

    #[test]
    fn jsonc_comments_and_trailing_commas_are_read() {
        let text = "\u{feff}{\n  // the project\n  \"$schema\": \"https://supabase.com/schemas/config/v1.json\",\n  \"api\": {\n    /* \"schemas\": [\"old\"], */\n    \"schemas\": [\n      \"public\",\n      \"app\", // served too\n    ],\n  },\n}\n";
        let got = settings(&[(CONFIG_JSONC, text)]);
        assert_eq!(got.unreadable, None);
        assert_eq!(got.exposed_schemas, set(&["public", "app"]));
    }

    #[test]
    fn a_json_file_wins_over_the_toml_file_as_the_command_line_reads_them() {
        for path in [CONFIG_JSONC, CONFIG_JSON] {
            let got = settings(&[
                (CONFIG_TOML, "[api]\nschemas = [\"public\", \"old\"]\n"),
                (path, "{\"api\": {\"schemas\": [\"public\", \"app\"]}}"),
            ]);
            assert_eq!(got.exposed_schemas, set(&["public", "app"]), "{path}");
            assert_eq!(got.file.as_deref(), Some(path));
        }
    }

    #[test]
    fn two_json_files_are_an_error_for_the_command_line_and_are_said() {
        let got = settings(&[(CONFIG_JSON, "{}"), (CONFIG_JSONC, "{}")]);
        let why = got.unreadable.expect("both JSON files cannot be in force");
        assert!(why.reason.contains(CONFIG_JSON) && why.reason.contains(CONFIG_JSONC));
    }

    #[test]
    fn a_file_that_does_not_parse_is_unreadable_never_the_default_in_silence() {
        for (path, text, reason) in [
            (CONFIG_TOML, "not valid [[[ toml", "not valid TOML"),
            (CONFIG_JSONC, "{\n  \"api\": {\n", "line 3"),
            (CONFIG_JSON, "{\"api\" \"schemas\"}", "not valid JSON"),
            (CONFIG_JSONC, "[]", "no JSON object"),
            (CONFIG_JSONC, "", "no JSON object"),
        ] {
            let got = settings(&[(path, text)]);
            let why = got.unreadable.unwrap_or_else(|| panic!("{path}: {text}"));
            assert_eq!(why.file, path);
            assert!(why.reason.contains(reason), "{}", why.reason);
        }
    }

    #[test]
    fn a_broken_json_file_does_not_fall_back_to_the_toml_the_command_line_ignores() {
        let got = settings(&[
            (CONFIG_TOML, "[api]\nschemas = [\"public\", \"old\"]\n"),
            (CONFIG_JSONC, "{ broken"),
        ]);
        assert!(got.unreadable.is_some());
        assert!(!got.exposed_schemas.contains("old"));
    }

    #[test]
    fn nesting_past_the_limit_is_unreadable_in_both_formats() {
        let deep = |open: &str, close: &str| open.repeat(200) + &close.repeat(200);
        for (path, text) in [
            (CONFIG_TOML, format!("x = {}", deep("[", "]"))),
            (CONFIG_JSONC, format!("{{\"x\": {}}}", deep("[", "]"))),
        ] {
            let why = settings(&[(path, text.as_str())]).unreadable;
            assert!(why.is_some_and(|w| w.reason.contains("deep")), "{path}");
        }
    }

    #[test]
    fn a_repeated_key_keeps_its_last_value() {
        let got = settings(&[(
            CONFIG_JSONC,
            "{\"api\": {\"schemas\": [\"public\"]}, \"api\": {\"schemas\": [\"public\", \"app\"]}}",
        )]);
        assert_eq!(got.exposed_schemas, set(&["public", "app"]));
    }
}
