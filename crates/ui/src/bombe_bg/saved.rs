//! The Bombe's settings as the web view keeps them (`localStorage`), read once at the start and
//! written when one is changed.

use dioxus::prelude::*;

/// "false" keeps the Bombe off; anything else, and nothing, is on.
pub(crate) const ENABLED: &str = "camerata.bombe.enabled";
/// "true" lets the camera drift; off otherwise.
pub(crate) const DRIFT: &str = "camerata.bombe.drift";
/// The most frames drawn per second.
pub(crate) const MAX_FPS: &str = "camerata.bombe.max_fps";
/// The time per frame, in milliseconds, above which the light effects go off.
pub(crate) const EFFECTS_OFF_ABOVE_MS: &str = "camerata.bombe.effects_off_above_ms";

const KEYS: [&str; 4] = [ENABLED, DRIFT, MAX_FPS, EFFECTS_OFF_ABOVE_MS];

/// What a running Bombe may cost. The defaults are the numbers the trial was accepted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameBudget {
    pub max_fps: u32,
    pub effects_off_above_ms: u32,
}

impl FrameBudget {
    pub(crate) const DEFAULT: Self = Self {
        max_fps: 30,
        effects_off_above_ms: 40,
    };
    /// The choices Settings offers. Any other saved number counts as the default.
    pub(crate) const MAX_FPS_CHOICES: [u32; 4] = [15, 24, 30, 60];
    pub(crate) const EFFECTS_CHOICES: [u32; 4] = [25, 40, 60, 100];
}

/// Every saved setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    pub enabled: bool,
    pub drift: bool,
    pub budget: FrameBudget,
}

impl Saved {
    /// The settings in the order of [`KEYS`]; `None` is a key that was never saved.
    fn from_storage([enabled, drift, max_fps, effects]: [Option<String>; 4]) -> Self {
        let one_of = |value: Option<String>, choices: &[u32], default: u32| {
            value
                .and_then(|v| v.trim().parse().ok())
                .filter(|n| choices.contains(n))
                .unwrap_or(default)
        };
        let default = FrameBudget::DEFAULT;
        Self {
            enabled: enabled.is_none_or(|v| v.trim() != "false"),
            drift: drift.is_some_and(|v| v.trim() == "true"),
            budget: FrameBudget {
                max_fps: one_of(max_fps, &FrameBudget::MAX_FPS_CHOICES, default.max_fps),
                effects_off_above_ms: one_of(
                    effects,
                    &FrameBudget::EFFECTS_CHOICES,
                    default.effects_off_above_ms,
                ),
            },
        }
    }

    /// Ask the web view for them. `None` when there is no page to ask.
    pub(crate) async fn read() -> Option<Self> {
        let mut answer = document::eval(&format!(
            "let read = (key) => {{ try {{ return localStorage.getItem(key); }} catch (e) {{ return null; }} }};
             dioxus.send({KEYS:?}.map(read));"
        ));
        answer.recv().await.ok().map(Self::from_storage)
    }
}

/// Keep `value` under `key`, one of the constants above.
pub(crate) fn write(key: &str, value: impl std::fmt::Display) {
    let _ = document::eval(&format!(
        "try {{ localStorage.setItem('{key}', '{value}'); }} catch (e) {{}}"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(values: [Option<&str>; 4]) -> Saved {
        Saved::from_storage(values.map(|v| v.map(str::to_string)))
    }

    #[test]
    fn nothing_saved_is_on_without_drift_at_the_trials_numbers() {
        assert_eq!(
            saved([None; 4]),
            Saved {
                enabled: true,
                drift: false,
                budget: FrameBudget {
                    max_fps: 30,
                    effects_off_above_ms: 40
                },
            }
        );
    }

    #[test]
    fn the_switch_keeps_its_name_and_its_values() {
        assert_eq!(ENABLED, "camerata.bombe.enabled");
        assert!(!saved([Some("false"), None, None, None]).enabled);
        assert!(!saved([Some(" false\n"), None, None, None]).enabled);
        assert!(saved([Some("true"), None, None, None]).enabled);
    }

    #[test]
    fn saved_choices_come_back_and_anything_else_is_the_default() {
        let own = saved([None, Some("true"), Some("60"), Some("100")]);
        assert!(own.drift);
        assert_eq!(
            (own.budget.max_fps, own.budget.effects_off_above_ms),
            (60, 100)
        );
        for bad in ["", "0", "-30", "31", "30.5", "fast", "99999999999"] {
            let read = saved([None, Some(bad), Some(bad), Some(bad)]);
            assert!(!read.drift, "{bad:?}");
            assert_eq!(read.budget, FrameBudget::DEFAULT, "{bad:?}");
        }
    }

    #[test]
    fn the_defaults_are_among_the_choices() {
        let budget = FrameBudget::DEFAULT;
        assert!(FrameBudget::MAX_FPS_CHOICES.contains(&budget.max_fps));
        assert!(FrameBudget::EFFECTS_CHOICES.contains(&budget.effects_off_above_ms));
    }
}
