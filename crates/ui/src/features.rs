//! Which switched-off parts the server has switched on, for the screens.
//!
//! The shell reads `GET /api/feature-flags` once it can and keeps the answer in a context. Until
//! then, and whenever it cannot be read, every part is off and its controls are not drawn.

use std::collections::BTreeSet;

pub(crate) use camerata_api_types::features::Feature;
pub(crate) use camerata_api_types::parked_languages::LanguageParking;
use dioxus::prelude::*;

/// The parts that are on.
#[derive(Clone, Copy)]
pub(crate) struct Features(pub(crate) Signal<BTreeSet<Feature>>);

/// Whether `feature` is on. A component mounted on its own, with no shell above it, happens only
/// in this crate's tests (and the gallery): there every part counts as on in a test and off
/// otherwise.
pub(crate) fn on(feature: Feature) -> bool {
    match try_consume_context::<Features>() {
        Some(features) => features.0.read().contains(&feature),
        None => cfg!(test),
    }
}

/// The languages whose own rules are off in inspections (#1787).
#[derive(Clone, Copy)]
struct RuleLanguages(Signal<LanguageParking>);

/// Which languages' rules are off. Without a shell above, the same as [`on`]: none in a test.
pub(crate) fn language_parking() -> LanguageParking {
    match try_consume_context::<RuleLanguages>() {
        Some(languages) => languages.0.read().clone(),
        None if on(Feature::ParkedLanguages) => LanguageParking::none(),
        None => LanguageParking::all_but::<&str>(&[]),
    }
}

/// The languages an answer of `GET /api/feature-flags` leaves off.
pub(crate) fn parse_languages(answer: &serde_json::Value) -> LanguageParking {
    if parse(answer).contains(&Feature::ParkedLanguages) {
        return LanguageParking::none();
    }
    let on: Vec<&str> = answer
        .get("rule_languages_on")
        .and_then(|v| v.as_array())
        .map(|list| list.iter().filter_map(|l| l.as_str()).collect())
        .unwrap_or_default();
    LanguageParking::all_but(&on)
}

/// The parts an answer of `GET /api/feature-flags` switches on: a name with the value `true`.
pub(crate) fn parse(answer: &serde_json::Value) -> BTreeSet<Feature> {
    Feature::ALL
        .into_iter()
        .filter(|f| answer.get(f.name()) == Some(&serde_json::Value::Bool(true)))
        .collect()
}

/// Read the flags, or `None` when the server cannot be read.
async fn fetch() -> Option<(BTreeSet<Feature>, LanguageParking)> {
    let response = reqwest::get(format!("{}/api/feature-flags", crate::bff_base()))
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let answer = response.json::<serde_json::Value>().await.ok()?;
    Some((parse(&answer), parse_languages(&answer)))
}

/// Provide the flags to everything below and read them, trying again until the server answers.
/// An existing provider (a test's) is kept.
pub(crate) fn provide() {
    let own = use_signal(BTreeSet::new);
    let mut features = use_hook(|| match try_consume_context::<Features>() {
        Some(existing) => existing,
        None => provide_context(Features(own)),
    })
    .0;
    let own_languages = use_signal(|| LanguageParking::all_but::<&str>(&[]));
    let mut languages = use_hook(|| match try_consume_context::<RuleLanguages>() {
        Some(existing) => existing,
        None => provide_context(RuleLanguages(own_languages)),
    })
    .0;
    use_future(move || async move {
        loop {
            if let Some((read, read_languages)) = fetch().await {
                if *features.peek() != read {
                    features.set(read);
                }
                if *languages.peek() != read_languages {
                    languages.set(read_languages);
                }
                return;
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
}

/// A provider with exactly `parts` on, for a test.
#[cfg(test)]
pub(crate) fn provide_only(parts: &[Feature]) {
    let parts: BTreeSet<Feature> = parts.iter().copied().collect();
    let signal = use_signal(|| parts);
    use_context_provider(|| Features(signal));
}

/// A provider with exactly the languages of `parking` off, for a test.
#[cfg(test)]
pub(crate) fn provide_parking(parking: LanguageParking) {
    let signal = use_signal(|| parking);
    use_context_provider(|| RuleLanguages(signal));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_true_under_a_known_name_switches_a_part_on() {
        let answer = serde_json::json!({
            "routines": true, "create_app": "true", "design_canvas": 1, "soc2": true, "nope": true,
        });
        assert_eq!(parse(&answer), BTreeSet::from([Feature::Routines]));
        assert!(parse(&serde_json::json!(null)).is_empty());
    }

    #[test]
    fn the_languages_are_off_until_the_answer_switches_one_on() {
        let off = |answer: serde_json::Value| parse_languages(&answer).groups();
        let all = ["csharp", "go", "java", "ruby", "rust"];
        assert_eq!(off(serde_json::json!(null)), all);
        assert_eq!(off(serde_json::json!({ "parked_languages": false })), all);
        assert_eq!(
            off(serde_json::json!({ "parked_languages": false, "rule_languages_on": ["go", 7] })),
            ["csharp", "java", "ruby", "rust"]
        );
        assert!(off(serde_json::json!({ "parked_languages": true })).is_empty());
    }
}
