//! Which switched-off parts the server has switched on, for the screens.
//!
//! The shell reads `GET /api/feature-flags` once it can and keeps the answer in a context. Until
//! then, and whenever it cannot be read, every part is off and its controls are not drawn.

use std::collections::BTreeSet;

pub(crate) use camerata_api_types::features::Feature;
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

/// The parts an answer of `GET /api/feature-flags` switches on: a name with the value `true`.
pub(crate) fn parse(answer: &serde_json::Value) -> BTreeSet<Feature> {
    Feature::ALL
        .into_iter()
        .filter(|f| answer.get(f.name()) == Some(&serde_json::Value::Bool(true)))
        .collect()
}

/// Read the flags, or `None` when the server cannot be read.
async fn fetch() -> Option<BTreeSet<Feature>> {
    let response = reqwest::get(format!("{}/api/feature-flags", crate::bff_base()))
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    Some(parse(&response.json::<serde_json::Value>().await.ok()?))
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
    use_future(move || async move {
        loop {
            if let Some(read) = fetch().await {
                if *features.peek() != read {
                    features.set(read);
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
}
