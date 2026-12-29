//! The version facts of an upgrade group (#1609): every kind of group in the issue's table.

use super::*;
use crate::dep_upgrade_groups::{CHAIN_CAPTURE, PARENT_VERSION_CAPTURE, UPGRADE_CAPTURE};
use VersionChange::{Major, Unknown, WithinMajor};

fn finding(coord: &str, fixed: &str, id: &str, captures: &[(&str, &str)]) -> Finding {
    let mut f = Finding {
        repo: "acme/api".to_string(),
        path: "package-lock.json".to_string(),
        rule_id: DEP_AUDIT_RULE_ID.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        ..Finding::default()
    };
    f.captures
        .insert(ADVISORY_CAPTURE.to_string(), id.to_string());
    if !fixed.is_empty() {
        f.captures
            .insert("osv_fixed_version".to_string(), fixed.to_string());
    }
    for (k, v) in captures {
        f.captures.insert((*k).to_string(), (*v).to_string());
    }
    f
}

fn upgrade(rows: &[Finding]) -> Upgrade {
    let rows: Vec<UpgradeRow> = rows.iter().filter_map(UpgradeRow::of).collect();
    Upgrade::of(&rows, []).expect("the group has rows")
}

/// `(current, target, change, closed)` of a group.
fn facts(rows: &[Finding]) -> (Option<String>, Option<String>, Option<VersionChange>, usize) {
    let j = upgrade(rows).json();
    (
        j.current_version,
        j.target_version,
        j.version_change,
        j.advisories_closed,
    )
}

fn some(s: &str) -> Option<String> {
    Some(s.to_string())
}

#[test]
fn the_change_between_two_versions_is_read_from_plain_numbers_only() {
    for (from, to, want) in [
        ("1.4.0", "2.0.0", Major),
        ("1.4.0", "1.5.0", WithinMajor),
        ("1.4.0", "1.4.1", WithinMajor),
        // A missing part is 0.
        ("1", "1.4", WithinMajor),
        ("0", "0.0.3", WithinMajor),
        ("0", "0.1", Major),
        // 0.x: the minor number is the breaking one.
        ("0.3.1", "0.4.0", Major),
        ("0.3.1", "0.3.9", WithinMajor),
        ("0.9.0", "1.0.0", Major),
        // A leading v and anything after - or + are dropped.
        ("v1.2.0", "1.3.0", WithinMajor),
        ("v1.2.0", "v2.0.0", Major),
        ("1.2.0-beta.1", "1.2.0", WithinMajor),
        ("1.2.0+build.7", "2.0.0-rc.1", Major),
        // The number goes down across a major version: it still changes.
        ("3.0.0", "2.9.1", Major),
        // Not a plain number in the part that decides: unknown, on either side.
        ("next", "1.0.0", Unknown),
        ("1.0.0", "latest", Unknown),
        ("", "1.0.0", Unknown),
        ("1.0.0", "", Unknown),
        ("vv1.0.0", "1.0.0", Unknown),
        ("1!2.0", "1.0.0", Unknown),
        ("0.x", "0.3.0", Unknown),
        ("0.3rc1", "0.3.0", Unknown),
        ("0..2", "0.0.3", Unknown),
        ("99999999999999999999999.0.0", "1.0.0", Unknown),
        // A part after the one that decides does not matter.
        ("1.x", "1.4.0", WithinMajor),
        ("2.0rc1", "2.1.0", WithinMajor),
    ] {
        assert_eq!(change_between(from, to), want, "{from:?} to {to:?}");
    }
}

#[test]
fn a_direct_upgrade_compares_the_packages_own_versions() {
    let row = |from: &str, to: &str| {
        vec![finding(
            &format!("lodash@{from}"),
            to,
            "GHSA-1",
            &[(UPGRADE_CAPTURE, "direct:lodash")],
        )]
    };
    assert_eq!(
        facts(&row("1.1.0", "2.0.1")),
        (some("1.1.0"), some("2.0.1"), Some(Major), 1)
    );
    assert_eq!(
        facts(&row("0.3.1", "0.4.0")),
        (some("0.3.1"), some("0.4.0"), Some(Major), 1)
    );
    assert_eq!(
        facts(&row("1.1.0", "1.3.0")),
        (some("1.1.0"), some("1.3.0"), Some(WithinMajor), 1)
    );
    assert_eq!(
        facts(&row("v1.1.0", "1.3.0")),
        (some("v1.1.0"), some("1.3.0"), Some(WithinMajor), 1)
    );
    // No action stored (the tree was not read): the same.
    assert_eq!(
        facts(&[finding("lodash@1.1.0", "2.0.1", "GHSA-1", &[])]),
        (some("1.1.0"), some("2.0.1"), Some(Major), 1)
    );
}

#[test]
fn several_installed_versions_show_the_lowest_and_any_that_crosses_a_major_decides() {
    let rows = [
        finding("lodash@10.2.0", "10.3.0", "GHSA-1", &[]),
        finding("lodash@9.10.0", "10.1.0", "GHSA-2", &[]),
        finding("lodash@9.9.0", "10.1.0", "GHSA-2", &[]),
    ];
    // 9.9.0 is below 9.10.0, and only the 9.x ones cross a major version.
    assert_eq!(
        facts(&rows),
        (some("9.9.0"), some("10.3.0"), Some(Major), 2)
    );
    assert_eq!(
        facts(&rows[..1]),
        (some("10.2.0"), some("10.3.0"), Some(WithinMajor), 1)
    );
}

#[test]
fn an_unreadable_version_is_unknown_and_never_the_lowest_or_a_real_one() {
    // Alone: its own text is shown and nothing is compared.
    assert_eq!(
        facts(&[finding("lodash@workspace", "1.3.0", "GHSA-1", &[])]),
        (some("workspace"), some("1.3.0"), Some(Unknown), 1)
    );
    // Beside a readable one: the lowest READABLE version is shown, and the group stays unknown
    // because the other may cross a major version.
    let mixed = [
        finding("lodash@workspace", "1.3.0", "GHSA-1", &[]),
        finding("lodash@1.2.0", "1.3.0", "GHSA-1", &[]),
    ];
    assert_eq!(
        facts(&mixed),
        (some("1.2.0"), some("1.3.0"), Some(Unknown), 1)
    );
    // One that is known to cross a major version decides.
    let crossing = [
        finding("lodash@workspace", "2.0.0", "GHSA-1", &[]),
        finding("lodash@1.2.0", "2.0.0", "GHSA-1", &[]),
    ];
    assert_eq!(facts(&crossing).2, Some(Major));
    // No version on the row.
    assert_eq!(
        facts(&[finding("lodash@", "1.3.0", "GHSA-1", &[])]),
        (None, some("1.3.0"), Some(Unknown), 1)
    );
    // An unreadable fixed version may ask for more than the readable one says.
    let fixed = [
        finding("lodash@1.2.0", "1.3.0", "GHSA-1", &[]),
        finding("lodash@1.2.0", "nightly", "GHSA-2", &[]),
    ];
    assert_eq!(facts(&fixed).2, Some(Unknown));
}

#[test]
fn a_fixed_version_with_a_leading_v_is_still_the_highest() {
    let rows = [
        finding("lib@v1.0.0", "v2.1.0", "GHSA-1", &[]),
        finding("lib@v1.0.0", "1.4.0", "GHSA-2", &[]),
    ];
    assert_eq!(
        facts(&rows),
        (some("v1.0.0"), some("v2.1.0"), Some(Major), 2)
    );
}

#[test]
fn a_parent_upgrade_shows_the_parent_with_no_target_and_is_always_unknown() {
    let row = |chain: &str| {
        finding(
            "qs@6.0.1",
            "6.2.0",
            "GHSA-1",
            &[
                (UPGRADE_CAPTURE, "via:web"),
                (PARENT_VERSION_CAPTURE, "1.10.0,1.9.0"),
                (CHAIN_CAPTURE, chain),
            ],
        )
    };
    for chain in ["upgrade:web", "unknown"] {
        assert_eq!(
            facts(&[row(chain)]),
            (some("1.9.0"), None, Some(Unknown), 1),
            "{chain}"
        );
    }
    // Two parents, of which one holds the package back: only that one moves.
    let two = |chain: &str| {
        finding(
            "qs@6.0.1",
            "6.2.0",
            "GHSA-1",
            &[
                (UPGRADE_CAPTURE, "via:api,web"),
                (PARENT_VERSION_CAPTURE, "api=2.0.0;web=1.0.0"),
                (CHAIN_CAPTURE, chain),
            ],
        )
    };
    assert_eq!(facts(&[two("upgrade:api")]).0, some("2.0.0"));
    assert_eq!(
        facts(&[two("upgrade:api,web")]),
        (some("api 2.0.0, web 1.0.0"), None, Some(Unknown), 1)
    );
    // The parent's version was never stored: nothing is made up.
    let mut bare = row("upgrade:web");
    bare.captures.remove(PARENT_VERSION_CAPTURE);
    assert_eq!(facts(&[bare]), (None, None, Some(Unknown), 1));
}

#[test]
fn a_lockfile_refresh_and_an_override_compare_the_transitive_packages_own_versions() {
    let refresh = [
        (UPGRADE_CAPTURE, "via:web"),
        (PARENT_VERSION_CAPTURE, "1.0.0"),
        (CHAIN_CAPTURE, "refresh"),
    ];
    assert_eq!(
        facts(&[finding("qs@6.0.1", "6.2.0", "GHSA-1", &refresh)]),
        (some("6.0.1"), some("6.2.0"), Some(WithinMajor), 1)
    );
    // Several packages: each is named, and one that crosses a major version makes the group major.
    let rows = [
        finding("qs@6.0.1", "6.2.0", "GHSA-1", &refresh),
        finding("minimist@0.2.0", "1.2.6", "GHSA-2", &refresh),
    ];
    assert_eq!(
        facts(&rows),
        (
            some("minimist 0.2.0, qs 6.0.1"),
            some("minimist 1.2.6, qs 6.2.0"),
            Some(Major),
            2
        )
    );
    // None is major and one is unknown: unknown.
    let rows = [
        finding("qs@6.0.1", "6.2.0", "GHSA-1", &refresh),
        finding("minimist@main", "1.2.6", "GHSA-2", &refresh),
    ];
    assert_eq!(facts(&rows).2, Some(Unknown));
    let over = [(UPGRADE_CAPTURE, "override:orphan")];
    assert_eq!(
        facts(&[finding("orphan@1.0.0", "2.1.0", "GHSA-1", &over)]),
        (some("1.0.0"), some("2.1.0"), Some(Major), 1)
    );
}

#[test]
fn a_package_with_no_fixed_version_has_no_target_no_change_and_closes_nothing() {
    let rows = [
        finding("oldcrypt@1.0.0", "", "GHSA-1", &[]),
        finding("oldcrypt@1.0.0", " ", "GHSA-2", &[]),
    ];
    assert_eq!(facts(&rows), (some("1.0.0"), None, None, 0));
    let text = upgrade(&rows).note();
    assert_eq!(text, "No upgrade closes its 2 advisories yet.");
    let json = serde_json::to_value(upgrade(&rows).json()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "current_version": "1.0.0", "advisories_closed": 0 }),
        "a key with nothing to state is absent"
    );
}

#[test]
fn an_advisory_in_two_rows_counts_once() {
    let mut in_web = finding("lodash@4.17.0", "4.17.21", "GHSA-1", &[]);
    in_web.path = "web/package-lock.json".to_string();
    let rows = [
        finding("lodash@4.17.0", "4.17.21", "GHSA-1", &[]),
        in_web,
        finding("lodash@4.17.0", "4.17.5", "GHSA-2", &[]),
    ];
    assert_eq!(facts(&rows).3, 2);
    assert_eq!(upgrade(&rows).note(), "This upgrade closes 2 advisories.");
}

#[test]
fn a_carried_advisory_is_not_counted_unless_every_row_is_carried() {
    let carried = |mut f: Finding| {
        f.status = "carried-baseline".to_string();
        f
    };
    let one = finding("lodash@4.17.0", "4.17.21", "GHSA-1", &[]);
    let two = finding("lodash@4.17.0", "4.17.5", "GHSA-2", &[]);
    let rows = [carried(one.clone()), two.clone()];
    // The upgrade still goes to the highest fixed version of all of them.
    assert_eq!(facts(&rows).1.as_deref(), Some("4.17.21"));
    assert_eq!(upgrade(&rows).note(), "This upgrade closes 1 advisory.");
    let rows = [carried(one), carried(two)];
    assert_eq!(upgrade(&rows).note(), "This upgrade closes 2 advisories.");
}

#[test]
fn what_an_upgrade_closes_and_leaves_open_is_every_advisory_once() {
    let mut in_web = finding("lodash@4.17.0", "", "GHSA-1", &[]);
    in_web.path = "web/package-lock.json".to_string();
    let rows = [
        finding("lodash@4.17.0", "4.17.21", "GHSA-1", &[]),
        in_web,
        finding("lodash@4.17.0", "", "GHSA-2", &[]),
    ];
    let u = upgrade(&rows);
    assert_eq!((u.closes, u.open), (1, 1));
}

#[test]
fn the_note_says_how_many_advisories_and_then_the_label_sentence() {
    for (to, want) in [
        ("1.3.0", "This upgrade closes 1 advisory."),
        (
            "2.0.0",
            "This upgrade closes 1 advisory. Major version: check the release notes before \
             upgrading.",
        ),
        (
            "nightly",
            "This upgrade closes 1 advisory. Version change unknown: check the release notes \
             before upgrading.",
        ),
    ] {
        assert_eq!(
            upgrade(&[finding("lodash@1.1.0", to, "GHSA-1", &[])]).note(),
            want
        );
    }
    let json =
        serde_json::to_value(upgrade(&[finding("lodash@1.1.0", "2.0.0", "GHSA-1", &[])]).json())
            .unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "current_version": "1.1.0",
            "target_version": "2.0.0",
            "version_change": "major",
            "advisories_closed": 1,
        })
    );
}

#[test]
fn a_row_that_is_no_advisory_or_names_no_package_has_no_upgrade() {
    let mut other = finding("lodash@1.1.0", "2.0.0", "GHSA-1", &[]);
    other.rule_id = "SEC-1".to_string();
    assert_eq!(UpgradeRow::of(&other), None);
    assert_eq!(UpgradeRow::of(&finding("", "2.0.0", "GHSA-1", &[])), None);
    assert_eq!(Upgrade::of(&[], []), None);
}
