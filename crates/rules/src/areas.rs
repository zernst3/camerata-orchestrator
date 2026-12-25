//! Which area a rule is in ([`Area`], #1789). The rule file says it: its domain, which is the
//! folder it lies in, and its `security` mark. The words of the rule's id decide nothing.
//!
//! A new rule in a folder that stands here needs no change to any code. A new folder (a new
//! language or framework) needs one line in [`DOMAINS`], and
//! `tests/areas.rs` fails when it is forgotten.

pub use camerata_api_types::areas::Area;

use crate::Rule;

/// What a folder of the library says about the area of its rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    /// Every rule of the folder is in this area.
    Always(Area),
    /// A rule that is marked `security = true` is in Security, every other one in this area.
    UnlessSecurity(Area),
}

use Of::{Always, UnlessSecurity};

/// Each domain of the library and its area. The rules on AI features and on who may do what keep
/// their area also when they are about security, because that is where a person looks for them.
const DOMAINS: &[(&str, Of)] = &[
    ("agentic", UnlessSecurity(Area::Build)),
    ("ai-app", Always(Area::Ai)),
    ("api-layer", UnlessSecurity(Area::ApiServer)),
    ("ci-cd", UnlessSecurity(Area::Build)),
    ("concurrency", UnlessSecurity(Area::Build)),
    ("csharp", UnlessSecurity(Area::Architecture)),
    ("csharp:aspnetcore", UnlessSecurity(Area::ApiServer)),
    ("csharp:efcore", UnlessSecurity(Area::Database)),
    ("firebase", Always(Area::SignIn)),
    ("fullstack", UnlessSecurity(Area::Architecture)),
    ("go", UnlessSecurity(Area::Architecture)),
    ("go:gorm", UnlessSecurity(Area::Database)),
    ("go:grpc", UnlessSecurity(Area::ApiServer)),
    ("go:web", UnlessSecurity(Area::ApiServer)),
    ("iac", UnlessSecurity(Area::Build)),
    ("iac:terraform", UnlessSecurity(Area::Build)),
    ("java", UnlessSecurity(Area::Architecture)),
    ("java:spring", UnlessSecurity(Area::ApiServer)),
    ("javascript", UnlessSecurity(Area::Architecture)),
    ("javascript:angular", UnlessSecurity(Area::Interface)),
    ("javascript:express", UnlessSecurity(Area::ApiServer)),
    ("javascript:nest", UnlessSecurity(Area::ApiServer)),
    ("javascript:next", UnlessSecurity(Area::Interface)),
    ("javascript:react", UnlessSecurity(Area::Interface)),
    ("javascript:redux", UnlessSecurity(Area::Interface)),
    ("javascript:typescript", UnlessSecurity(Area::Architecture)),
    ("javascript:vue", UnlessSecurity(Area::Interface)),
    ("permissions", Always(Area::SignIn)),
    ("process", UnlessSecurity(Area::Build)),
    ("python", UnlessSecurity(Area::Architecture)),
    ("python:django", UnlessSecurity(Area::ApiServer)),
    ("python:fastapi", UnlessSecurity(Area::ApiServer)),
    ("python:flask", UnlessSecurity(Area::ApiServer)),
    ("ruby", UnlessSecurity(Area::Architecture)),
    ("ruby:rails", UnlessSecurity(Area::ApiServer)),
    ("rust", UnlessSecurity(Area::Architecture)),
    ("rust:axum", UnlessSecurity(Area::ApiServer)),
    ("rust:dioxus", UnlessSecurity(Area::Interface)),
    ("rust:seaorm", UnlessSecurity(Area::Database)),
    ("rust:sqlx", UnlessSecurity(Area::Database)),
    ("rust:tokio", UnlessSecurity(Area::ApiServer)),
    ("sql", UnlessSecurity(Area::Database)),
    ("supabase:auth", Always(Area::SignIn)),
    (
        "supabase:database-functions",
        UnlessSecurity(Area::Database),
    ),
    ("supabase:exposure", UnlessSecurity(Area::Database)),
    ("supabase:realtime", UnlessSecurity(Area::ApiServer)),
    ("supabase:rls", Always(Area::SignIn)),
    ("supabase:secrets", UnlessSecurity(Area::Database)),
    ("supabase:storage", UnlessSecurity(Area::Database)),
    ("testing", UnlessSecurity(Area::Tests)),
    ("ui", UnlessSecurity(Area::Interface)),
    ("universal", UnlessSecurity(Area::Architecture)),
];

/// The folder of each language that holds its rules on tests (`python:testing`).
const TESTING_FOLDER: &str = "testing";

/// The area of a rule with this domain and this `security` mark. `None` for a domain that stands
/// nowhere in the list.
pub fn area_of(domain: &str, security: bool) -> Option<Area> {
    let of = match domain.split_once(':') {
        Some((_, TESTING_FOLDER)) => UnlessSecurity(Area::Tests),
        _ => DOMAINS.iter().find(|(d, _)| *d == domain)?.1,
    };
    Some(match of {
        UnlessSecurity(_) if security => Area::Security,
        Always(area) | UnlessSecurity(area) => area,
    })
}

impl Rule {
    /// The area this rule is in, read from its file ([`area_of`]).
    pub fn area(&self) -> Option<Area> {
        area_of(&self.domain, self.security)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_and_the_security_mark_say_the_area() {
        for (domain, security, area) in [
            ("ai-app", true, Area::Ai),
            ("ai-app", false, Area::Ai),
            ("permissions", true, Area::SignIn),
            ("api-layer", false, Area::ApiServer),
            ("api-layer", true, Area::Security),
            ("sql", false, Area::Database),
            ("ui", false, Area::Interface),
            ("python:testing", false, Area::Tests),
            ("testing", false, Area::Tests),
            ("ci-cd", false, Area::Build),
            ("universal", true, Area::Security),
            ("universal", false, Area::Architecture),
        ] {
            assert_eq!(area_of(domain, security), Some(area), "{domain} {security}");
        }
        assert_eq!(area_of("a-folder-nobody-listed", true), None);
        assert_eq!(area_of("python:a-new-framework", false), None);
    }

    #[test]
    fn each_folder_stands_in_the_list_once_and_in_order() {
        assert!(DOMAINS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    /// Two rules whose ids say the opposite of their folders: the folder decides.
    #[test]
    fn the_words_of_an_id_decide_nothing() {
        let named_after_ai = crate::bare_rule("AI-DATABASE-SECRET-1", "ui");
        assert_eq!(named_after_ai.area(), Some(Area::Interface));
        let named_after_ui = crate::bare_rule("UI-TESTING-1", "ai-app");
        assert_eq!(named_after_ui.area(), Some(Area::Ai));
    }
}
