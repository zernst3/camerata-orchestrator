//! Files that read settings in a form no reader knows yet. Which names they read is not known, so
//! each is named as not read: `redis.uri` of `viper` in Go reads `REDIS_URI`.
//! A new form is one line here, until it has a reader. Forms that only the tree shows, such as
//! `c.env` of Hono, are in [`super::code`].

use super::form::{Ends, NotRead, Why};
use crate::client_server::syntax::is_ecma;
use crate::client_server::Place;
use crate::model_calls::skipped;

/// What a file of this kind holds when it reads settings.
fn signs(path: &str) -> &'static [&'static str] {
    if is_ecma(path) {
        // NestJS and SvelteKit.
        return &["@nestjs/config", "getOrThrow", "$env/"];
    }
    match path.rsplit('.').next().unwrap_or_default() {
        "py" => &["dynaconf", "from_prefixed_env"],
        "go" => &[
            "os.Getenv",
            "os.LookupEnv",
            "os.Environ",
            "envconfig",
            "viper",
        ],
        "vue" | "svelte" | "astro" => &["process.env", "import.meta.env", "$env/"],
        _ => &[],
    }
}

/// Forms that put a start of their own in front of every name, so no search for the word finds it.
const WITH_A_START: [&str; 4] = ["dynaconf", "envconfig", "from_prefixed_env", "viper"];

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    for (path, text) in files {
        if signs(path).iter().any(|sign| text.contains(sign)) && !skipped(path) {
            ends.any_name |= WITH_A_START.iter().any(|sign| text.contains(sign));
            ends.not_read.push(NotRead {
                place: Place::top(path),
                why: Why::FormNotRead,
            });
        }
    }
}
