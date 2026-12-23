//! The languages whose own rules are switched off in inspections (#1787), and the one place that
//! decides it.
//!
//! A rule belongs to the language of its library folder: the part of its `domain` before the
//! first `:` (`rust:axum` is `rust`). [`LanguageParking::language_of`] answers from that alone,
//! so a new rule of a listed language is covered with no change here, and a new language is one
//! row of [`SWITCHABLE_LANGUAGES`]. Everything that offers, runs or reports rules asks this type;
//! nothing keeps a list of its own.
//!
//! The rule files are not touched and nothing is removed from the library: only an inspection
//! leaves these rules out. The check of Camerata's own code never asks this type.
//!
//! Switched on by the environment only, each with the exact value `true`:
//! `CAMERATA_FEATURE_PARKED_LANGUAGES` for every language, or
//! `CAMERATA_FEATURE_PARKED_LANGUAGES_<NAME>` for one (`..._GO`).

use crate::features::Feature;

/// A language whose rules can be switched off.
#[derive(Debug, PartialEq, Eq)]
pub struct SwitchableLanguage {
    /// Its folder in the rule library, the top level of its rules' domains.
    pub group: &'static str,
    /// Its name in text people read.
    pub name: &'static str,
}

/// Every language whose rules are off unless they are switched on.
pub const SWITCHABLE_LANGUAGES: &[SwitchableLanguage] = &[
    SwitchableLanguage {
        group: "csharp",
        name: "C# (.NET)",
    },
    SwitchableLanguage {
        group: "go",
        name: "Go",
    },
    SwitchableLanguage {
        group: "java",
        name: "Java",
    },
    SwitchableLanguage {
        group: "ruby",
        name: "Ruby",
    },
    SwitchableLanguage {
        group: "rust",
        name: "Rust",
    },
];

impl SwitchableLanguage {
    /// The environment variable that switches this one language on.
    pub fn env_var(&self) -> String {
        format!(
            "{}_{}",
            Feature::ParkedLanguages.env_var(),
            self.group.to_uppercase()
        )
    }
}

/// Which languages' rules are switched off. The default is none: a rule library that was not
/// loaded for an inspection has every rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LanguageParking {
    off: Vec<&'static SwitchableLanguage>,
}

impl LanguageParking {
    /// Every language's rules are on.
    pub fn none() -> Self {
        Self::default()
    }

    /// Every switchable language is off, except the ones whose folder is in `on`.
    pub fn all_but<S: AsRef<str>>(on: &[S]) -> Self {
        Self::where_off(|l| !on.iter().any(|g| g.as_ref() == l.group))
    }

    /// The languages whose folders are `groups`; a name no language has is left out.
    pub fn of_groups<S: AsRef<str>>(groups: &[S]) -> Self {
        Self::where_off(|l| groups.iter().any(|g| g.as_ref() == l.group))
    }

    fn where_off(off: impl Fn(&SwitchableLanguage) -> bool) -> Self {
        Self {
            off: SWITCHABLE_LANGUAGES.iter().filter(|l| off(l)).collect(),
        }
    }

    /// What the operator's environment says.
    pub fn from_environment() -> Self {
        if Feature::ParkedLanguages.on_in_environment() {
            return Self::none();
        }
        Self::all_but(&Self::switched_on_in_environment())
    }

    /// The folders of the languages the environment switches on one by one.
    pub fn switched_on_in_environment() -> Vec<&'static str> {
        SWITCHABLE_LANGUAGES
            .iter()
            .filter(|l| std::env::var(l.env_var()).is_ok_and(|v| v == "true"))
            .map(|l| l.group)
            .collect()
    }

    /// The language a rule of `domain` belongs to, when that language is switched off.
    pub fn language_of(&self, domain: &str) -> Option<&'static SwitchableLanguage> {
        let group = domain.split(':').next().unwrap_or(domain);
        self.off.iter().copied().find(|l| l.group == group)
    }

    /// The languages that are off, in the table's order.
    pub fn languages(&self) -> &[&'static SwitchableLanguage] {
        &self.off
    }

    /// Their folders, for a record that is saved.
    pub fn groups(&self) -> Vec<String> {
        self.off.iter().map(|l| l.group.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_belongs_to_the_language_of_its_library_folder() {
        let all = LanguageParking::all_but::<&str>(&[]);
        for (domain, name) in [
            ("csharp", "C# (.NET)"),
            ("go:gorm", "Go"),
            ("java:spring", "Java"),
            ("ruby:rails", "Ruby"),
            ("rust:axum", "Rust"),
        ] {
            assert_eq!(
                all.language_of(domain).map(|l| l.name),
                Some(name),
                "{domain}"
            );
        }
        for domain in [
            "universal",
            "typescript",
            "javascript:react",
            "python:django",
            "golang",
            "rusty:x",
            "sql",
            "",
        ] {
            assert_eq!(all.language_of(domain), None, "{domain}");
        }
        assert_eq!(LanguageParking::none().language_of("go"), None);
    }

    #[test]
    fn one_language_is_switched_on_alone() {
        let parking = LanguageParking::all_but(&["go"]);
        assert_eq!(parking.language_of("go:gin"), None);
        assert_eq!(parking.groups(), ["csharp", "java", "ruby", "rust"]);
        assert_eq!(LanguageParking::of_groups(&parking.groups()), parking);
        assert_eq!(
            LanguageParking::of_groups(&["cobol"]),
            LanguageParking::none()
        );
    }

    #[test]
    fn each_language_has_its_own_variable() {
        let vars: Vec<String> = SWITCHABLE_LANGUAGES.iter().map(|l| l.env_var()).collect();
        assert_eq!(vars[1], "CAMERATA_FEATURE_PARKED_LANGUAGES_GO");
        assert_eq!(
            vars.iter().collect::<std::collections::BTreeSet<_>>().len(),
            SWITCHABLE_LANGUAGES.len()
        );
    }
}
