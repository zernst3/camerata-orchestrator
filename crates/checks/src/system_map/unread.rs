//! Files that hold code of the app and are not read for the map: other languages, component files
//! and files nested too deeply to read safely.

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason};

use super::build::{Builder, Gap};
use super::services::Services;
use crate::extract::{lang_for_path, nesting, SourceLang};
use crate::model_calls::skipped;

/// The language of a file by its ending, for the languages of a later story (Go, Java, C#, Ruby,
/// Rust) and the ones with no reader at all.
const NOT_READ: &[(&str, &str)] = &[
    ("go", "Go"),
    ("java", "Java"),
    ("kt", "Kotlin"),
    ("cs", "C#"),
    ("rb", "Ruby"),
    ("rs", "Rust"),
    ("php", "PHP"),
    ("swift", "Swift"),
    ("dart", "Dart"),
    ("scala", "Scala"),
    ("c", "C"),
    ("cc", "C++"),
    ("cpp", "C++"),
    ("vue", "Vue"),
    ("svelte", "Svelte"),
    ("astro", "Astro"),
];

/// Count what is not read. Gives the language of each file that is.
pub(super) fn read<'f>(
    files: &'f [(String, String)],
    services: &Services,
    map: &mut Builder,
) -> Vec<(&'f str, &'f str, SourceLang)> {
    let mut readable = Vec::new();
    for (path, source) in files {
        map.work.add(1);
        if skipped(path) {
            continue;
        }
        let gap = |reason| Gap {
            service: services.of(path),
            at: Some(CodeSpot::new(path, 1)),
            ..Gap::new(reason)
        };
        match lang_for_path(path) {
            Some(SourceLang::Rust) | None => {
                let ending = path.rsplit_once('.').map_or("", |(_, e)| e);
                if let Some((_, language)) = NOT_READ.iter().find(|(e, _)| *e == ending) {
                    map.gap(Gap {
                        subject: Some(language),
                        ..gap(NotDeterminedReason::LanguageNotRead)
                    });
                }
            }
            Some(lang) if nesting::parseable(lang, source) => {
                readable.push((path.as_str(), source.as_str(), lang));
            }
            Some(_) => map.gap(gap(NotDeterminedReason::FileNotRead)),
        }
    }
    readable
}
