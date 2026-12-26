//! What must hold in every look: every name, readable text, severities one can tell apart.

use super::*;
use std::collections::BTreeSet;

/// WCAG 2.2 AA for text of any size.
const TEXT: f64 = 4.5;
/// WCAG 2.2 AA for the edge of a control and for a sign.
const EDGE: f64 = 3.0;

const SEVERITIES: [&str; 5] = ["critical", "high", "medium", "low", "info"];

const DECISIONS: [&str; 9] = [
    "decision-undecided",
    "decision-confirmed",
    "decision-ignored",
    "decision-false-positive",
    "decision-debt-now",
    "decision-debt-later",
    "decision-merged",
    "decision-put-back",
    "decision-stale",
];

/// A text or an edge, and the layers it stands on, the lowest first. `faded` names the value that
/// says how much of the text is left.
struct Pair {
    text: String,
    faded: Option<&'static str>,
    on: Vec<&'static str>,
    least: f64,
}

fn pair(text: &str, on: &[&'static str], least: f64) -> Pair {
    Pair {
        text: text.to_string(),
        faded: None,
        on: on.to_vec(),
        least,
    }
}

/// Everything that has to be readable. Each stands on the darkest and on the brightest place of
/// the window, because the 3D background can put either behind it.
fn pairs() -> Vec<Pair> {
    let mut all = Vec::new();
    for window in ["window", "window-brightest", "window-darkest"] {
        let page = [window, "page-tint"];
        let panel = [window, "page-tint", "panel"];
        for text in [
            "text",
            "text-heading",
            "text-soft",
            "text-faint",
            "text-label",
            "action-text",
            "action-text-low",
            "good",
            "good-strong",
            "warn",
            "warn-strong",
            "danger",
            "danger-strong",
            "info",
            "question",
            "selected-ink",
            "key-text",
        ] {
            all.push(pair(text, &page, TEXT));
            all.push(pair(text, &panel, TEXT));
        }
        for (text, ground) in [
            ("good", "good-fill"),
            ("warn", "warn-fill"),
            ("danger", "danger-fill"),
            ("info", "info-fill"),
            ("question", "question-fill"),
            ("text", "action-fill"),
            ("text", "selected-fill"),
            ("selected-text", "selected"),
            ("selected-text", "selected-low"),
            ("text", "control"),
            ("text", "control-low"),
            ("text", "control-quiet"),
            ("hover-text", "hover-fill"),
            ("text", "side-tint"),
            ("text", "well"),
            ("text-faint", "well"),
        ] {
            all.push(pair(text, &[window, "page-tint", ground], TEXT));
        }
        for edge in ["chorale-active-cell-outline", "field-line", "control-line"] {
            all.push(pair(edge, &page, EDGE));
        }
        // The keyboard can be on anything, wherever it stands. The soft ring outside this line
        // has no least contrast of its own: the line says where the keyboard is.
        all.push(pair("focus", &page, EDGE));
        for ground in [
            "panel",
            "side-tint",
            "well",
            "control",
            "row-hover-band",
            "row-selected-band",
        ] {
            all.push(pair("focus", &[window, "page-tint", ground], EDGE));
        }
        // A panel in a panel, and one on an open overlay: the light of both adds up.
        for text in [
            "text",
            "text-heading",
            "text-soft",
            "text-faint",
            "text-label",
            "action-text",
        ] {
            all.push(pair(text, &[window, "page-tint", "panel", "panel"], TEXT));
            all.push(pair(text, &[window, "overlay-tint", "panel"], TEXT));
        }
        // Over an open overlay the screen underneath is tinted, and text stands on the tint.
        all.push(pair("text", &[window, "overlay-tint"], TEXT));
        // Badges, decisions and markers also stand in the details beside the table.
        for ground in ["panel", "side-tint"] {
            all.extend(badge_pairs(&[window, "page-tint", ground]));
        }
        all.extend(table_pairs(window));
    }
    for ground in [
        "action",
        "action-low",
        "hover-action",
        "good-solid",
        "warn-solid",
        "danger-solid",
        "info-solid",
    ] {
        all.push(pair("text-on-solid", &[ground], TEXT));
    }
    for text in ["text", "text-soft", "text-faint"] {
        all.push(pair(text, &["panel-solid"], TEXT));
    }
    all.push(pair("focus", &["panel-solid"], EDGE));
    all.extend(badge_pairs(&["panel-solid"]));
    all.push(pair(
        "marker-escalated-text",
        &["marker-escalated-fill"],
        TEXT,
    ));
    all.push(pair("chorale-accent-contrast", &["chorale-accent"], TEXT));
    all.push(pair("chorale-text", &["chorale-popover-bg"], TEXT));
    all.push(pair("chorale-text", &["chorale-input-bg"], TEXT));
    all.push(pair(
        "table-head-text",
        &["window-brightest", "chorale-header-bg"],
        TEXT,
    ));
    for text in [
        "chorale-text",
        "chorale-text-subtle",
        "marker-held",
        "text-soft",
    ] {
        all.push(pair(
            text,
            &["window-brightest", "chorale-group-header-bg"],
            TEXT,
        ));
    }
    all
}

/// The five severity badges, the decisions and the markers on one ground.
fn badge_pairs(ground: &[&'static str]) -> Vec<Pair> {
    let mut all = Vec::new();
    for text in DECISIONS.iter().chain(&[
        "marker-candidate",
        "marker-held",
        "marker-outlier",
        "marker-new",
        "marker-edited",
        "question",
    ]) {
        all.push(pair(text, ground, TEXT));
    }
    for (severity, fill) in [
        ("critical", "severity-critical-fill"),
        ("high", "severity-high-fill"),
        ("medium", "severity-medium-fill"),
        ("low", "severity-low-fill"),
        ("info", "severity-info-fill"),
    ] {
        let mut badge = ground.to_vec();
        badge.push(fill);
        all.push(pair(&format!("severity-{severity}"), &badge, TEXT));
        all.push(pair(&format!("severity-{severity}-edge"), ground, EDGE));
    }
    all
}

/// A table row at rest, one points at, and selected: the words, badges, decisions and markers.
fn table_pairs(window: &'static str) -> Vec<Pair> {
    let mut all = Vec::new();
    let rest = [window, "page-tint", "table-backdrop", "chorale-surface"];
    for state in ["chorale-row-bg", "row-hover-band", "row-selected-band"] {
        let mut row: Vec<&'static str> = rest.to_vec();
        row.push(state);
        for text in ["chorale-text", "chorale-text-muted", "chorale-text-subtle"] {
            all.push(pair(text, &row, TEXT));
        }
        all.extend(badge_pairs(&row));
        all.push(Pair {
            faded: Some("row-carried-opacity"),
            ..pair("row-carried-text", &row, TEXT)
        });
        // The stripes of a held row lie over whatever light the row has.
        for stripe in ["row-held-stripe", "row-held-stripe-low"] {
            let mut held = row.clone();
            held.push(stripe);
            for text in ["chorale-text", "chorale-text-muted", "marker-held"] {
                all.push(pair(text, &held, TEXT));
            }
            held.push("severity-critical-fill");
            all.push(pair("severity-critical", &held, TEXT));
        }
        for (text, fill) in [
            ("chorale-badge-green-text", "chorale-badge-green-bg"),
            ("chorale-badge-yellow-text", "chorale-badge-yellow-bg"),
            ("chorale-badge-red-text", "chorale-badge-red-bg"),
            ("chorale-badge-gray-text", "chorale-badge-gray-bg"),
            ("chorale-badge-default-text", "chorale-badge-default-bg"),
            ("chorale-badge-orange-text", "chorale-badge-orange-bg"),
            ("chorale-badge-blue-text", "chorale-badge-blue-bg"),
            ("chorale-badge-purple-text", "chorale-badge-purple-bg"),
            ("text-soft", "marker-stale-fill"),
        ] {
            let mut badge = row.clone();
            badge.push(fill);
            all.push(pair(text, &badge, TEXT));
        }
    }
    let mut selected = rest.to_vec();
    selected.push("row-selected-band");
    all.push(pair("row-selected-text", &selected, TEXT));
    selected.push("severity-critical-row");
    all.push(pair("severity-critical", &selected, TEXT));
    all
}

/// The lowest contrast of a pair anywhere on its ground.
fn lowest(look: Look, pair: &Pair) -> f64 {
    let mut color = Color::parse(value_in(look, &pair.text).unwrap()).unwrap();
    if let Some(left) = pair.faded {
        color.alpha *= value_in(look, left).unwrap().parse::<f64>().unwrap();
    }
    let layers: Vec<&str> = pair
        .on
        .iter()
        .map(|name| value_in(look, name).unwrap())
        .collect();
    flatten(&layers)
        .into_iter()
        .map(|ground| contrast(color, ground))
        .fold(f64::INFINITY, f64::min)
}

/// `name: 3.1 of 4.5 on ground + ground`, the worst place of each text on each last ground.
fn too_faint(look: Look) -> BTreeSet<String> {
    let mut worst = std::collections::BTreeMap::new();
    for p in pairs() {
        let found = lowest(look, &p);
        if found < p.least {
            let place = (p.text.clone(), *p.on.last().unwrap());
            let entry = worst.entry(place).or_insert(found);
            *entry = entry.min(found);
        }
    }
    worst
        .into_iter()
        .map(|((text, ground), found)| format!("{text} on {ground}: {found:.1}"))
        .collect()
}

#[test]
fn every_look_has_every_name() {
    let mut seen = BTreeSet::new();
    for v in values() {
        assert!(seen.insert(v.name), "{} is there twice", v.name);
        assert!(!v.what.is_empty(), "{} says nothing about its use", v.name);
        for look in Look::ALL {
            assert!(
                !v.in_look(look).is_empty(),
                "{} is empty in {look:?}",
                v.name
            );
        }
    }
    for n in NEAR {
        assert!(seen.insert(n.name), "{} is there twice", n.name);
        assert!(find(n.of).is_some(), "{} belongs to no named value", n.name);
    }
    for look in Look::ALL {
        let css = css_variables(look, ":root");
        for v in values() {
            let line = format!("  {}: {};\n", v.css_name(), v.in_look(look));
            assert_eq!(css.matches(&line).count(), 1, "{} in {look:?}", v.name);
        }
        assert_eq!(css.matches(": ").count(), 1 + seen.len(), "{look:?}");
    }
}

#[test]
fn every_value_is_of_its_kind() {
    for v in values() {
        for look in Look::ALL {
            let value = v.in_look(look);
            let good = match v.kind {
                Kind::Color => Color::parse(value).is_some(),
                Kind::Paint => !paint_stops(value).is_empty(),
                Kind::TextSize | Kind::Space | Kind::Shift => value
                    .strip_suffix("px")
                    .is_some_and(|n| n.parse::<f64>().is_ok()),
                Kind::Corner => value.trim_end_matches("px").parse::<f64>().is_ok(),
                Kind::Shadow => value == "none" || !paint_stops(value).is_empty(),
                Kind::Time => value
                    .strip_suffix('s')
                    .is_some_and(|n| n.parse::<f64>().is_ok()),
                Kind::Curve => value.starts_with("cubic-bezier("),
                Kind::Number => value.parse::<f64>().is_ok_and(|n| (0.0..=1.0).contains(&n)),
                Kind::Font => value.contains(','),
                Kind::Tracking => value.trim_end_matches("em").parse::<f64>().is_ok(),
                Kind::Case => ["uppercase", "none"].contains(&value),
                Kind::Filter => value == "none" || value.starts_with("blur("),
                Kind::Sign => value.starts_with('"') && value.ends_with('"') && value.len() >= 2,
            };
            assert!(
                good,
                "{} is not a {:?} in {look:?}: {value}",
                v.name, v.kind
            );
            assert!(!value.contains("var("), "{} is not written out", v.name);
        }
    }
}

#[test]
fn text_and_badges_can_be_read_in_the_new_looks() {
    for look in [Look::SciFi, Look::CantusWorks] {
        let faint = too_faint(look);
        assert!(faint.is_empty(), "{look:?} is too faint:\n{faint:#?}");
    }
}

/// Today's look is kept exactly as it is, so what is too faint in it stays. This is the whole
/// list: it may get shorter, never longer.
#[test]
fn what_is_too_faint_today_is_known() {
    let known: BTreeSet<String> = KNOWN_FAINT_TODAY.iter().map(|s| s.to_string()).collect();
    assert_eq!(too_faint(Look::Today), known);
}

const KNOWN_FAINT_TODAY: &[&str] = &[
    "chorale-text-muted on row-held-stripe-low: 3.3",
    "chorale-text-muted on row-held-stripe: 3.3",
    "chorale-text-muted on row-selected-band: 3.2",
    "chorale-text-subtle on chorale-group-header-bg: 3.7",
    "chorale-text-subtle on row-selected-band: 2.5",
    "control-line on page-tint: 1.5",
    "danger-strong on page-tint: 3.7",
    "danger-strong on panel: 3.7",
    "decision-confirmed on row-selected-band: 2.6",
    "decision-debt-later on row-selected-band: 2.6",
    "decision-debt-now on row-selected-band: 2.6",
    "decision-false-positive on row-selected-band: 2.6",
    "decision-ignored on row-selected-band: 2.6",
    "decision-merged on row-selected-band: 2.6",
    "decision-put-back on row-selected-band: 2.6",
    "decision-stale on row-selected-band: 2.4",
    "decision-undecided on row-hover-band: 4.5",
    "decision-undecided on row-selected-band: 2.2",
    "field-line on page-tint: 1.2",
    "focus on row-selected-band: 2.9",
    "hover-text on hover-fill: 4.0",
    "marker-candidate on row-selected-band: 2.9",
    "marker-edited on row-selected-band: 2.6",
    "marker-held on chorale-group-header-bg: 2.7",
    "marker-held on chorale-row-bg: 3.8",
    "marker-held on panel-solid: 3.8",
    "marker-held on panel: 3.7",
    "marker-held on row-held-stripe-low: 1.8",
    "marker-held on row-held-stripe: 1.8",
    "marker-held on row-hover-band: 3.5",
    "marker-held on row-selected-band: 1.8",
    "marker-held on side-tint: 3.9",
    "marker-new on row-selected-band: 2.4",
    "marker-outlier on row-selected-band: 2.4",
    "row-carried-text on row-selected-band: 3.4",
    "selected-text on selected-low: 2.9",
    "selected-text on selected: 2.9",
    "severity-critical on severity-critical-fill: 4.4",
    "severity-critical-edge on row-selected-band: 1.8",
    "severity-high-edge on row-selected-band: 2.4",
    "severity-info on severity-info-fill: 3.8",
    "severity-info-edge on row-selected-band: 2.2",
    "severity-low on severity-low-fill: 3.8",
    "severity-low-edge on row-selected-band: 2.2",
    "severity-medium-edge on row-selected-band: 2.9",
    "text-on-solid on action-low: 3.8",
    "text-on-solid on action: 2.9",
    "text-on-solid on good-solid: 3.3",
    "text-on-solid on hover-action: 3.8",
    "text-on-solid on info-solid: 3.3",
    "text-on-solid on warn-solid: 2.2",
];

#[test]
fn severities_can_be_told_apart_without_colour() {
    let words: BTreeSet<_> = SEVERITIES.map(crate::tree::severity_label).into();
    assert_eq!(words.len(), SEVERITIES.len(), "each has its own word");
    for look in Look::ALL {
        let signs: BTreeSet<_> = SEVERITIES
            .map(|s| value_in(look, &format!("severity-{s}-sign")).unwrap())
            .into();
        // Today a badge has its word and no sign. The new looks add a shape of its own to each.
        let expected = if look == Look::Today {
            1
        } else {
            SEVERITIES.len()
        };
        assert_eq!(signs.len(), expected, "{look:?}");
        assert_eq!(signs.contains("\"\""), look == Look::Today, "{look:?}");
    }
}

#[test]
fn the_severities_that_hold_a_finding_have_their_own_colours() {
    for look in Look::ALL {
        let [critical, high, medium, ..] =
            SEVERITIES.map(|s| value_in(look, &format!("severity-{s}")).unwrap());
        assert!(
            critical != high && high != medium && critical != medium,
            "{look:?}"
        );
    }
}

/// How far two colours are from each other, from 0 to 441. Below 30 one takes them for the same.
fn apart(look: Look, a: &str, b: &str) -> f64 {
    let [a, b] = [a, b].map(|n| Color::parse(value_in(look, n).unwrap()).unwrap());
    let part = |x: f64, y: f64| ((x - y) * 255.0).powi(2);
    (part(a.red, b.red) + part(a.green, b.green) + part(a.blue, b.blue)).sqrt()
}

#[test]
fn a_severity_does_not_look_like_a_graver_one() {
    for look in Look::ALL {
        for (at, graver) in SEVERITIES.iter().enumerate() {
            // Low and info share their colours in every look, and in the light one medium shares
            // its word's colour with them. Their word and their sign tell them apart.
            for milder in SEVERITIES[at + 1..].iter().filter(|_| at < 2) {
                for part in ["", "-edge"] {
                    let [a, b] = [graver, milder].map(|s| format!("severity-{s}{part}"));
                    let found = apart(look, &a, &b);
                    assert!(found >= 30.0, "{look:?}: {a} and {b} are {found:.0} apart");
                }
            }
        }
    }
}

/// Today every decision has the same green. In the new looks each has a colour of its own, but
/// colour alone is not enough: with red-green blindness some of them meet, so step 4 of the build
/// plan gives each a sign.
#[test]
fn decisions_have_their_own_colours_in_the_new_looks() {
    for look in [Look::SciFi, Look::CantusWorks] {
        for (at, a) in DECISIONS.iter().enumerate() {
            for b in &DECISIONS[at + 1..] {
                let found = apart(look, a, b);
                assert!(found >= 20.0, "{look:?}: {a} and {b} are {found:.0} apart");
            }
        }
        let found = apart(look, "decision-confirmed", "decision-false-positive");
        assert!(found >= 60.0, "{look:?}: {found:.0}");
    }
}

/// What answers the pointer, the keyboard and a click has to be there at all.
#[test]
fn what_one_points_at_reaches_or_selects_shows() {
    let light = |look, name| {
        let stops = paint_stops(value_in(look, name).unwrap());
        stops.iter().map(|c| c.alpha).fold(0.0, f64::max)
    };
    for look in Look::ALL {
        for (name, least) in [
            ("hover-outline", 0.5),
            ("hover-fill", 0.1),
            ("row-hover-band", 0.03),
            ("focus-ring", 0.1),
            ("control-line", 0.5),
            ("selected-fill", 0.1),
            ("row-selected-band", 0.2),
            ("row-held-stripe", 0.1),
        ] {
            let found = light(look, name);
            assert!(found >= least, "{look:?}: {name} is {found} strong");
        }
        assert_ne!(
            value_in(look, "row-held-stripe"),
            value_in(look, "row-held-stripe-low")
        );
    }
    for look in [Look::SciFi, Look::CantusWorks] {
        assert!(light(look, "row-hover-edge") >= 0.4, "{look:?}");
        for edge in ["selected-edge", "row-selected-edge"] {
            assert!(light(look, edge) >= 0.9, "{look:?}: {edge}");
            assert!(
                apart(look, edge, "focus") >= 60.0,
                "{look:?}: {edge} is like focus"
            );
        }
    }
}

/// The owner's rule in #1177: in the sci-fi look orange is only on what is selected.
#[test]
fn orange_is_only_on_the_selection_in_the_scifi_look() {
    let orange = |c: &Color| c.alpha > 0.0 && c.hue().is_some_and(|h| (12.0..=42.0).contains(&h));
    let mut selected = 0;
    for v in values() {
        let found = paint_stops(v.scifi).iter().any(orange);
        let on_selection = v.name.contains("selected") || v.name == "chorale-range-bg";
        assert!(!found || on_selection, "{} is orange: {}", v.name, v.scifi);
        selected += usize::from(found);
    }
    assert!(selected >= 6, "the selection itself is orange");
    for name in ["selected-edge", "row-selected-edge"] {
        let edge = value_in(Look::SciFi, name).and_then(Color::parse);
        assert!(edge.as_ref().is_some_and(orange), "{name}");
    }
}

/// No frame around what is not selected, none around what is, and light with a direction.
#[test]
fn the_scifi_look_has_no_boxes() {
    let value = |name| value_in(Look::SciFi, name).unwrap();
    for name in [
        "control-quiet",
        "control-quiet-line",
        "panel-line",
        "table-frame",
        "chorale-row-bg",
        "selected-outline",
    ] {
        assert_eq!(value(name), "transparent", "{name}");
    }
    for name in ["selected-fill", "row-hover-band", "row-selected-band"] {
        let light = paint_stops(value(name));
        assert!(value(name).starts_with("linear-gradient(90deg"), "{name}");
        assert!(light[0].alpha > light[1].alpha, "{name} starts bright");
        assert_eq!(light.last().unwrap().alpha, 0.0, "{name} ends clear");
    }
    // The lines of a panel lie over its light: what is written first is on top.
    let panel = value("panel");
    assert!(panel.starts_with("linear-gradient(rgba(") && panel.matches("no-repeat").count() == 3);
    assert!(panel.rfind("no-repeat") < panel.find("linear-gradient(90deg"));
    assert!(
        value("selected").starts_with("linear-gradient(0deg"),
        "light from below"
    );
}

/// Ruling Q11: a theme changes the look and never where things are.
#[test]
fn sizes_and_spacing_are_the_same_in_every_look() {
    for v in values() {
        if matches!(v.kind, Kind::TextSize | Kind::Space) {
            assert_eq!((v.today, v.today), (v.scifi, v.cantus_works), "{}", v.name);
        }
    }
}

#[test]
fn reduced_motion_stops_everything() {
    let css = reduced_motion_css(":root");
    assert!(css.starts_with("@media (prefers-reduced-motion: reduce) {"));
    for v in values() {
        let stopped = matches!(v.kind, Kind::Time | Kind::Shift) || v.name == "recede-scale";
        assert_eq!(
            css.contains(&format!("{}: ", v.css_name())),
            stopped,
            "{}",
            v.name
        );
        let still = match v.kind {
            Kind::Time => "0s",
            Kind::Shift => "0px",
            _ => "1",
        };
        let line = format!("    {}: {still};\n", v.css_name());
        assert!(!stopped || css.contains(&line), "{} still moves", v.name);
    }
    for n in NEAR
        .iter()
        .filter(|n| find(n.of).unwrap().kind == Kind::Time)
    {
        assert!(
            css.contains(&format!("--cam-{}: 0s;", n.name)),
            "{}",
            n.name
        );
    }
}

/// `scripts/theme-convert.py names --write` writes near.rs with a sum over all of it. A name that
/// was changed, moved or deleted by hand would give a place in style.rs another colour.
#[test]
fn the_near_duplicates_are_as_the_script_wrote_them() {
    let rows = NEAR
        .iter()
        .map(|n| format!("{}|{}|{}\n", n.name, n.of, n.today));
    let sum = rows
        .collect::<String>()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |sum: u64, byte| {
            (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    assert_eq!(
        sum,
        near::CHECKSUM,
        "near.rs was changed by hand, run: python3 scripts/theme-convert.py names --write"
    );
}

#[test]
fn a_near_duplicate_is_exact_today_and_falls_into_place_in_the_new_looks() {
    let colour = Near {
        name: "good-near-1",
        of: "good",
        today: "#2f8f5b",
    };
    assert_eq!(colour.in_look(Look::Today), "#2f8f5b");
    assert_eq!(colour.in_look(Look::SciFi), "var(--cam-good)");
    let space = Near {
        name: "space-4-near-1",
        of: "space-4",
        today: "9px",
    };
    assert_eq!(space.in_look(Look::CantusWorks), "9px");
}

#[test]
fn the_new_looks_bring_no_font_a_machine_does_not_have() {
    for look in Look::ALL {
        let css = css_variables(look, ":root") + &reduced_motion_css(":root");
        assert!(
            !css.contains("url(") && !css.contains("@import"),
            "{look:?}"
        );
    }
}

/// The brand guide is the only source for what is marked as the brand's.
#[test]
fn brand_values_are_in_the_brand_guide() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/design/2026-10-27_pdf-brand-guide.md");
    let guide = std::fs::read_to_string(path).unwrap();
    let mut proposals = 0;
    for v in values() {
        let Light::Brand(token) = v.light else {
            proposals += 1;
            continue;
        };
        let written = match token {
            "line" => "ink at 8% (`#0F1826` 0.08)".to_string(),
            "line-strong" => "ink at 14%".to_string(),
            "Type" if v.kind == Kind::Font => {
                let first = v.cantus_works.split(',').next().unwrap();
                first.trim_matches('"').to_string()
            }
            "Type" => v.cantus_works.to_string(),
            "8 pt spacing scale" => {
                let step = v.cantus_works.trim_end_matches("px");
                assert!(
                    ["4", "8", "12", "16", "24", "32", "48"].contains(&step),
                    "{}",
                    v.name
                );
                "(4, 8, 12, 16, 24, 32, 48)".to_string()
            }
            "Finding card" if v.cantus_works == "4px" => "4 pt radius".to_string(),
            "Finding card" if v.cantus_works == "8px" => "8 pt radius".to_string(),
            "Finding card" => "no heavy shadows".to_string(),
            "Severity chip" => "pill shape".to_string(),
            token => format!("| {token} | `{}` |", v.cantus_works),
        };
        assert!(
            guide.contains(&written),
            "{}: the guide has no {written}",
            v.name
        );
    }
    assert!(proposals > 0);
}

#[test]
fn contrast_is_the_one_of_wcag() {
    let c = |t: &str| Color::parse(t).unwrap();
    assert!((contrast(c("#000"), c("#fff")) - 21.0).abs() < 0.01);
    assert!((contrast(c("#767676"), c("#ffffff")) - 4.54).abs() < 0.01);
    // Half black on white is the grey between them.
    assert!((contrast(c("rgba(0,0,0,0.5)"), c("#fff")) - 3.98).abs() < 0.05);
    for bad in [
        "",
        "#12",
        "#ggg",
        "rgba(1,2)",
        "rgba(300,0,0,1)",
        "rgba(0,0,0,2)",
        "red",
    ] {
        assert_eq!(Color::parse(bad), None, "{bad}");
    }
}

#[test]
fn a_ground_counts_with_its_worst_place() {
    let stops =
        paint_stops("linear-gradient(90deg, #fff 0%, rgba(0, 0, 0, .5) 60%, transparent 100%)");
    assert_eq!(stops.len(), 3);
    assert_eq!(
        flatten(&["#000", "linear-gradient(0deg, #fff, transparent)"]).len(),
        2
    );
    // Of two layers the one written first is on top.
    let two = flatten(&[
        "#000",
        "linear-gradient(#f00, #f00), linear-gradient(#00f, #00f)",
    ]);
    assert!(two.iter().all(|c| (c.red, c.blue) == (1.0, 0.0)));
    let red = Color::parse("#f00").unwrap().hue().unwrap();
    assert!(red.abs() < 0.01 && Color::parse("#777").unwrap().hue().is_none());
}

#[test]
fn the_preview_page_shows_these_values_and_no_others() {
    let page = include_str!("../../../../docs/design/theme-preview/index.html");
    let (_, rest) = page.split_once("/* values: start */\n").unwrap();
    let (values, page) = rest.split_once("/* values: end */").unwrap();
    assert!(
        values == preview_css(),
        "the preview is out of date, run: cargo run -p camerata-ui-core --example theme_values -- \
         preview docs/design/theme-preview/index.html"
    );
    let (style, _) = page.split_once("</style>\n</head>").unwrap();
    assert_eq!(fixed_colours_in(style), Vec::<String>::new());
    for reaching_out in ["http:", "https:", "@import", "url(//", "src="] {
        assert!(
            !page.contains(reaching_out),
            "{reaching_out} in the preview"
        );
    }
    for used in page.split("var(--cam-").skip(1) {
        let name = used.split([')', ',']).next().unwrap();
        assert!(
            find(name).is_some(),
            "the preview uses {name}, which is no value"
        );
    }
}

/// The values the preview has no place for. Everything else has to be on it, so a lost rule of the
/// page is noticed.
const NOT_IN_THE_PREVIEW: &str = "\
    action-line action-text-low badge-fill chorale-accent chorale-accent-contrast \
    chorale-accent-strong chorale-badge-blue-bg chorale-badge-blue-text \
    chorale-badge-default-bg chorale-badge-default-text chorale-badge-gray-bg \
    chorale-badge-gray-text chorale-badge-green-bg chorale-badge-green-text \
    chorale-badge-orange-bg chorale-badge-orange-text chorale-badge-purple-bg \
    chorale-badge-purple-text chorale-badge-red-bg chorale-badge-red-text \
    chorale-badge-yellow-bg chorale-badge-yellow-text chorale-button-bg \
    chorale-button-disabled-bg chorale-error chorale-frozen-divider-shadow \
    chorale-frozen-shadow-color chorale-group-header-bg chorale-group-header-border \
    chorale-input-bg chorale-input-border chorale-popover-bg chorale-popover-shadow \
    chorale-range-bg chorale-row-hover-bg chorale-row-selected-bg chorale-separator-color \
    chorale-surface chorale-text-disabled chorale-text-subtle chorale-toolbar-bg good-solid \
    good-strong hover-edge hover-fill info-solid machine-veil-running marker-candidate \
    marker-escalated-edge marker-outlier selected-fill selected-fill-low selected-ink \
    selected-low severity-critical-edge severity-critical-row severity-high-edge \
    severity-info-edge severity-low-edge severity-medium-edge shade sheen side-tint size-field \
    size-figure size-mark size-title space-1 time-move time-touch warn-solid warn-strong \
    window-brightest window-darkest";

#[test]
fn the_preview_shows_every_value() {
    let page = preview_page();
    let missing: BTreeSet<_> = values()
        .filter(|v| !page.contains(&format!("var({})", v.css_name())))
        .map(|v| v.name)
        .collect();
    let known: BTreeSet<_> = NOT_IN_THE_PREVIEW.split_whitespace().collect();
    assert_eq!(missing, known);
}

/// Every class of the page's parts has a rule, and the states the owner decides about are there.
#[test]
fn the_preview_has_its_rules() {
    let page = preview_page();
    let (style, body) = page.split_once("</style>\n</head>").unwrap();
    for part in body.split("class=\"").skip(1) {
        let names = part.split('"').next().unwrap();
        for name in names
            .split_whitespace()
            .filter(|n| !n.contains(['$', '{', '}', '\'']))
        {
            assert!(style.contains(&format!(".{name}")), "no rule for .{name}");
        }
    }
    for (what, rule) in [
        ("the keyboard", ":focus-visible { outline: 2px solid var(--cam-focus)"),
        ("a line one points at", ".lit-line:hover::before, .lit-line:hover::after"),
        // The light of the selection takes the place of the other light and never adds to it.
        (
            "the selected line",
            ".lit-line[aria-selected=\"true\"]::before { opacity: 1; background: var(--cam-row-selected-band)",
        ),
        ("the bar of the selection", ".lit-line[aria-selected=\"true\"]::after { opacity: 1; background: var(--cam-row-selected-edge)"),
        ("the screen under an overlay", ".app.receded { opacity: var(--cam-recede-opacity)"),
        ("a pressed filter", ".chip[aria-pressed=\"true\"] { background: var(--cam-selected)"),
        ("a held row", ".row.held { background: repeating-linear-gradient(135deg, var(--cam-row-held-stripe) 0 6px, var(--cam-row-held-stripe-low) 6px 12px)"),
        ("a carried row", ".row.carried { color: var(--cam-row-carried-text)"),
        ("less motion", "@media (prefers-reduced-motion: reduce)"),
    ] {
        assert!(style.contains(rule), "the preview lost the rule for {what}: {rule}");
    }
}

/// `data-look` stands on `<html>`, or the old names of `style.rs` keep today's colours.
#[test]
fn a_look_stands_on_the_html_element() {
    let page = preview_page();
    assert!(page.contains("<html lang=\"en\" data-look=\""));
    assert!(page.contains("document.documentElement"));
    for look in Look::ALL {
        let block = format!(":root[data-look=\"{}\"] {{", look.key());
        assert_eq!(preview_css().matches(&block).count(), 1, "{look:?}");
    }
}

fn preview_page() -> String {
    let page = include_str!("../../../../docs/design/theme-preview/index.html");
    let (head, rest) = page.split_once("/* values: start */").unwrap();
    let (_, rest) = rest.split_once("/* values: end */").unwrap();
    format!("{head}{rest}")
}

/// The declarations of the preview's own rules that hold a fixed colour.
fn fixed_colours_in(style: &str) -> Vec<String> {
    let fixed = |d: &&str| d.contains("rgb(") || d.contains("rgba(") || d.contains(": #");
    style
        .split([';', '{'])
        .filter(fixed)
        .map(str::to_owned)
        .collect()
}
