//! Files that read settings in a language no reader knows yet: Python, and the components of
//! Vue, Svelte and Astro. Which names they read is not known, so a name of the example file that
//! no code seems to read may be read there: `mail_key` of a settings class reads `MAIL_KEY`.

use super::form::{Ends, Hides, NotRead, Why};
use crate::client_server::Place;
use crate::model_calls::skipped;

/// What a file of this kind holds when it reads settings.
fn signs(path: &str) -> &'static [&'static str] {
    match path.rsplit('.').next().unwrap_or_default() {
        "py" => &["environ", "getenv", "BaseSettings"],
        "vue" | "svelte" | "astro" => &["process.env", "import.meta.env", "$env/"],
        _ => &[],
    }
}

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    for (path, text) in files {
        if signs(path).iter().any(|sign| text.contains(sign)) && !skipped(path) {
            ends.not_read.push(NotRead {
                place: Place::top(path),
                why: Why::OtherLanguage,
                hides: Hides::Read,
            });
        }
    }
}
