//! Column widths a reviewer dragged, kept per view (#1137), as pure data and pure checks.
//!
//! Every Camerata table lets a reviewer drag a column wider (chorale's `resize_enabled`). The
//! widths are lost on a reload unless something keeps them, so the host writes them to the
//! browser's own storage under one key per VIEW (the Queue, a rules table), never one shared key:
//! a width that suits the Queue's headline column would crush another table's.
//!
//! What comes back from storage is untrusted text (an older build wrote it, or someone edited
//! it), so [`decode`] fails closed: bad text, a column the table no longer has, a width that is
//! not a finite number or that is off-screen small or large each read as "no saved width", and the
//! column keeps its default. Nothing here draws or stores; the Dioxus layer does both.

use serde_json::{Map, Value};

/// The browser-storage key prefix; the view's name follows it.
pub const STORAGE_PREFIX: &str = "camerata.table-widths.";

/// The narrowest a dragged column may be kept at. Below this a column is a sliver the header's
/// own label cannot fit in, so a saved sliver is dropped, never restored.
pub const MIN_WIDTH_PX: f64 = 24.0;

/// The widest a dragged column may be kept at: wider than any screen is a corrupt value.
pub const MAX_WIDTH_PX: f64 = 4000.0;

/// The label of the control that clears the saved widths.
pub const RESET_LABEL: &str = "Reset widths";

/// The storage key of one view's widths.
pub fn storage_key(view: &str) -> String {
    format!("{STORAGE_PREFIX}{view}")
}

/// Whether `width` is a width worth keeping.
pub fn is_keepable(width: f64) -> bool {
    width.is_finite() && (MIN_WIDTH_PX..=MAX_WIDTH_PX).contains(&width)
}

/// The text to store for `widths` (column id, pixels). Unkeepable widths are left out, and the
/// columns come out sorted, so the same widths are always the same text (no write for a no-op).
pub fn encode(widths: &[(String, f64)]) -> String {
    let mut kept: Vec<&(String, f64)> = widths.iter().filter(|(_, w)| is_keepable(*w)).collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    let mut map = Map::new();
    for (id, w) in kept {
        if let Some(n) = serde_json::Number::from_f64(w.round()) {
            map.insert(id.clone(), Value::Number(n));
        }
    }
    Value::Object(map).to_string()
}

/// The saved widths in `text`, for the columns in `known` only. Anything unreadable is dropped.
pub fn decode(text: &str, known: &[String]) -> Vec<(String, f64)> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out: Vec<(String, f64)> = map
        .into_iter()
        .filter(|(id, _)| known.contains(id))
        .filter_map(|(id, v)| v.as_f64().filter(|w| is_keepable(*w)).map(|w| (id, w)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<String> {
        ["headline", "file", "severity"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn the_key_is_per_view_never_shared() {
        assert_eq!(storage_key("queue"), "camerata.table-widths.queue");
        assert_ne!(storage_key("queue"), storage_key("rules"));
    }

    #[test]
    fn widths_round_trip_and_the_same_widths_are_the_same_text() {
        let a = vec![("headline".to_string(), 412.0), ("file".to_string(), 180.0)];
        let b = vec![("file".to_string(), 180.0), ("headline".to_string(), 412.0)];
        assert_eq!(encode(&a), encode(&b));
        let back = decode(&encode(&a), &known());
        assert_eq!(
            back,
            vec![("file".to_string(), 180.0), ("headline".to_string(), 412.0)]
        );
    }

    #[test]
    fn a_fractional_drag_is_kept_as_whole_pixels() {
        let text = encode(&[("headline".to_string(), 412.6)]);
        assert_eq!(
            decode(&text, &known()),
            vec![("headline".to_string(), 413.0)]
        );
    }

    #[test]
    fn unreadable_text_is_no_saved_width() {
        for bad in [
            "",
            "not json",
            "[1,2]",
            "null",
            "12",
            "{\"headline\": \"wide\"}",
        ] {
            assert!(decode(bad, &known()).is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn a_column_the_table_no_longer_has_is_dropped() {
        let text = "{\"headline\": 300, \"gone\": 300}";
        assert_eq!(
            decode(text, &known()),
            vec![("headline".to_string(), 300.0)]
        );
    }

    #[test]
    fn a_sliver_or_an_absurd_width_is_never_restored() {
        for w in ["0", "-5", "3", "23.9", "4000.1", "1e9"] {
            let text = format!("{{\"headline\": {w}}}");
            assert!(decode(&text, &known()).is_empty(), "{w}");
        }
        for w in [f64::NAN, f64::INFINITY, -1.0, 0.0, 5000.0] {
            assert!(!is_keepable(w), "{w}");
            assert_eq!(encode(&[("headline".to_string(), w)]), "{}", "{w}");
        }
        assert!(is_keepable(MIN_WIDTH_PX) && is_keepable(MAX_WIDTH_PX));
    }
}
