//! One estimate for a Fix, the same words and numbers wherever the package states it, and the
//! hours of all critical work and of everything marked First with what they leave out.

use super::*;

fn sized(effort: &str, f: Finding) -> Finding {
    Finding {
        effort: Some(effort.to_string()),
        ..f
    }
}

/// One Fix of three places of medium size, one critical Fix of low size and a critical one that
/// nobody estimated.
fn sizes() -> ScanReport {
    let same = |path: &str| {
        let mut f = row(
            "SYN-D-1",
            path,
            4,
            "high",
            "The total is taken from the browser",
        );
        f.snippet = "const total = req.body.total;".to_string();
        f.captures.insert("object".to_string(), "total".to_string());
        sized("medium", f)
    };
    report_of(vec![
        same("src/cart.ts"),
        same("src/order.ts"),
        same("src/refund.ts"),
        sized(
            "low",
            row(
                "SYN-A-1",
                "src/db.ts",
                9,
                "critical",
                "The export has no owner check",
            ),
        ),
        row(
            "SYN-E-1",
            "src/pay.ts",
            3,
            "critical",
            "The payment is trusted",
        ),
    ])
}

const MEDIUM: &str = "1 to 2 days (about 8 to 16 hours)";

#[test]
fn a_fix_of_three_places_has_one_estimate_everywhere() {
    let report = sizes();
    let confirmed = decided(&report, |_| true, &wire("Confirmed", "read it in person"));
    let (entries, json) = written(report, &confirmed);

    let all = tickets(&entries);
    let shared = all
        .iter()
        .find(|t| t["Places"] == "3")
        .unwrap_or_else(|| panic!("one Fix of three places: {all:?}"));
    assert_eq!(shared["Estimate"], MEDIUM);
    for (name, bytes) in &entries {
        if name.ends_with(".csv") || name.ends_with(".json") {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains("per place"), "{name}");
        }
    }

    // The Fix plan, the three things and every problem of the Fix say the same.
    let plan = sheet(&entries, v::FIX_PLAN);
    let hours = column(&plan, v::H_ESTIMATED_HOURS);
    let ids = column(&plan, v::H_FIX_ID);
    let hours_of = |id: &str| hours[ids.iter().position(|i| i == id).unwrap()].clone();
    let fix_id = shared["Fix ids"].as_str();
    assert_eq!(hours_of(fix_id), MEDIUM);
    for item in &json.three_things.items {
        assert_eq!(
            item.hours_label,
            hours_of(&item.fix_id),
            "{}",
            item.headline
        );
    }
    let inspected = inspection(&entries);
    for r in inspected["findings"].as_array().unwrap() {
        assert_eq!(
            r["est_hours"].as_str().unwrap(),
            hours_of(r["fix_id"].as_str().unwrap()),
            "{r}"
        );
    }
    agrees(&entries, &json);
}

#[test]
fn the_totals_name_the_work_that_has_no_estimate() {
    let report = sizes();
    let confirmed = decided(&report, |_| true, &wire("Confirmed", "read it in person"));
    let (entries, json) = written(report, &confirmed);
    let lines = &json.three_things.work_lines;
    assert_eq!(
        lines[0],
        "All critical work: roughly 2 to 4 hours for 1 fix. Not in this total, because it has \
         no estimate yet: Syn e.",
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("Everything marked First: "),
        "{lines:?}"
    );
    let start = sheet(&entries, v::START_HERE);
    for line in lines {
        assert!(start.iter().any(|r| r[0] == *line), "{line}");
    }
    let summary = &inspection(&entries)["summary"]["work_estimate"];
    assert_eq!(summary["critical"]["hours_max"], 4);
    assert_eq!(
        summary["critical"]["not_estimated"][0], "Syn e",
        "the name the Fix plan gives the Fix"
    );
}

#[test]
fn the_gate_refuses_another_estimate_for_the_same_fix() {
    let report = sizes();
    let confirmed = decided(&report, |_| true, &wire("Confirmed", "read it in person"));
    let (entries, mut json) = written(report, &confirmed);
    json.three_things.items[0].hours_label = "3 to 5 days (about 24 to 40 hours)".to_string();
    let said = messages(&counts_problems(&entries, &json));
    assert!(said.contains("the Fix plan says"), "{said}");
}
