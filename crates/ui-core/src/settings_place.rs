//! Where in the settings of an inspection a link leads, and which setting a refusal names.

/// A setting that a refusal can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsField {
    ClientName,
    /// The list "Excluded by agreement".
    ExcludedFiles,
    /// The backend and the client engagement, which stand together under "Where it runs".
    WhereItRuns,
    SpendLimit,
}

impl SettingsField {
    /// The setting `refusal` tells the person to change, or none when it names no setting of an
    /// inspection. The first one of the sentence counts.
    pub fn named_in(refusal: &str) -> Option<Self> {
        const WORDS: [(&str, SettingsField); 4] = [
            ("client name", SettingsField::ClientName),
            ("excluded by agreement", SettingsField::ExcludedFiles),
            ("client engagement runs on", SettingsField::WhereItRuns),
            ("spend limit", SettingsField::SpendLimit),
        ];
        let refusal = refusal.to_lowercase();
        WORDS
            .iter()
            .filter_map(|(words, field)| Some((refusal.find(words)?, *field)))
            .min_by_key(|(at, _)| *at)
            .map(|(_, field)| field)
    }

    /// The words of the link beside the refusal.
    pub fn link(self) -> &'static str {
        match self {
            Self::ClientName => "Change the client name",
            Self::ExcludedFiles => "Change the excluded files",
            Self::WhereItRuns => "Change where it runs",
            Self::SpendLimit => "Change the spend limit",
        }
    }
}

/// What the settings show first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPlace {
    #[default]
    Top,
    /// The choices of the next inspection.
    ThisRun,
    /// The settings of the review: the escalation formula and the Engine Check sample.
    Review,
    Field(SettingsField),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_setting_to_change() {
        let named = [
            (
                "Enter the client name in the inspection setup before exporting. It fills the confidentiality line.",
                Some(SettingsField::ClientName),
            ),
            (
                "Cannot start: Excluded by agreement in the inspection settings cannot be used: app/x matches no file.",
                Some(SettingsField::ExcludedFiles),
            ),
            (
                "The gate stage ran through the Claude CLI; a client engagement runs on the API only.",
                Some(SettingsField::WhereItRuns),
            ),
            (
                "The spend limit cannot be enforced: a model has no price in the model registry.",
                Some(SettingsField::SpendLimit),
            ),
            ("The rule file did not load.", None),
            ("", None),
        ];
        for (refusal, field) in named {
            assert_eq!(SettingsField::named_in(refusal), field, "{refusal}");
        }
    }

    #[test]
    fn of_two_settings_the_first_one_counts() {
        let both = "The spend limit is under the projection. Then enter the client name.";
        assert_eq!(
            SettingsField::named_in(both),
            Some(SettingsField::SpendLimit)
        );
    }
}
