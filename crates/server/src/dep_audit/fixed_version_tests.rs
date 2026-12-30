//! The version that fixes an advisory, for the version installed.

use serde_json::json;

use super::*;
use crate::ownership::{ownership_of, Ownership};

/// One `affected` entry with one range.
fn entry(name: &str, ecosystem: &str, events: serde_json::Value) -> serde_json::Value {
    json!({
        "package": { "name": name, "ecosystem": ecosystem },
        "ranges": [{ "type": "SEMVER", "events": events }],
    })
}

fn fixed(affected: serde_json::Value, name: &str, ecosystem: &str, at: &str) -> FixedVersion {
    of_advisory(&json!({ "affected": affected }), name, ecosystem, at).0
}

fn within(v: &str) -> FixedVersion {
    FixedVersion::In(v.to_string())
}

/// Three release lines, each patched on its own, as vite's advisories are.
fn three_lines(name: &str) -> serde_json::Value {
    json!([
        entry(
            name,
            "npm",
            json!([{"introduced": "0"}, {"fixed": "5.4.21"}])
        ),
        entry(
            name,
            "npm",
            json!([{"introduced": "6.0.0"}, {"fixed": "6.4.1"}])
        ),
        entry(
            name,
            "npm",
            json!([{"introduced": "7.0.0"}, {"fixed": "7.0.8"}])
        ),
    ])
}

#[test]
fn the_fixed_version_is_the_one_of_the_range_that_holds_the_installed_version() {
    for (at, want) in [
        ("5.4.19", within("5.4.21")),
        ("6.1.0", within("6.4.1")),
        ("7.0.7", within("7.0.8")),
        // A pre-release of a release line is in it.
        ("7.0.0-beta.1", within("7.0.8")),
        ("6.0.0", within("6.4.1")),
    ] {
        assert_eq!(fixed(three_lines("vite"), "vite", "npm", at), want, "{at}");
    }
}

#[test]
fn several_ranges_in_one_entry_and_several_runs_in_one_range_are_read_alike() {
    let ranges = json!([{
        "package": { "name": "cross-spawn", "ecosystem": "npm" },
        "ranges": [
            { "type": "SEMVER", "events": [{"introduced": "7.0.0"}, {"fixed": "7.0.5"}] },
            { "type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "6.0.6"}] },
        ],
    }]);
    let runs = json!([entry(
        "cross-spawn",
        "npm",
        // Not in version order: the order of the events says nothing.
        json!([{"fixed": "7.0.5"}, {"introduced": "7.0.0"}, {"introduced": "0"}, {"fixed": "6.0.6"}]),
    )]);
    for affected in [ranges, runs] {
        assert_eq!(
            fixed(affected.clone(), "cross-spawn", "npm", "7.0.3"),
            within("7.0.5")
        );
        assert_eq!(
            fixed(affected, "cross-spawn", "npm", "5.1.0"),
            within("6.0.6")
        );
    }
}

#[test]
fn another_package_or_ecosystem_of_the_advisory_is_never_read() {
    let affected = json!([
        entry(
            "vite-plus",
            "npm",
            json!([{"introduced": "0"}, {"fixed": "5.4.20"}])
        ),
        entry(
            "vite",
            "crates.io",
            json!([{"introduced": "0"}, {"fixed": "5.4.20"}])
        ),
        entry(
            "vite",
            "npm",
            json!([{"introduced": "5.0.0"}, {"fixed": "5.4.21"}])
        ),
    ]);
    assert_eq!(fixed(affected, "vite", "npm", "5.4.19"), within("5.4.21"));
}

/// Read as the package's own, the other entry would hold every version up to 9.0.0 and push the
/// answer there.
#[test]
fn the_range_of_another_package_never_moves_the_fixed_version() {
    let own = || {
        entry(
            "a",
            "npm",
            json!([{"introduced": "5.0.0"}, {"fixed": "5.4.21"}]),
        )
    };
    for (name, ecosystem) in [("a-plus", "npm"), ("a", "crates.io"), ("A", "npm")] {
        let other = entry(
            name,
            ecosystem,
            json!([{"introduced": "0"}, {"fixed": "9.0.0"}]),
        );
        assert_eq!(
            fixed(json!([other, own()]), "a", "npm", "5.4.19"),
            within("5.4.21"),
            "{name} {ecosystem}"
        );
    }
    // These registries take both spellings for one package.
    for (name, asked, ecosystem) in [
        ("Newtonsoft.Json", "newtonsoft.json", "NuGet"),
        ("Acme/Tool", "acme/tool", "Packagist"),
        ("a", "a", "npm:registry"),
    ] {
        let events = json!([{"introduced": "0"}, {"fixed": "9.0.1"}]);
        let affected = json!([entry(name, ecosystem, events)]);
        assert_eq!(
            fixed(affected, asked, ecosystem, "9.0.0"),
            within("9.0.1"),
            "{ecosystem}"
        );
    }
}

#[test]
fn a_range_that_names_no_start_affects_every_version_before_its_end() {
    let affected = || json!([entry("a", "npm", json!([{"fixed": "1.2.0"}]))]);
    assert_eq!(fixed(affected(), "a", "npm", "1.1.0"), within("1.2.0"));
    assert_eq!(
        fixed(affected(), "a", "npm", "1.2.0"),
        FixedVersion::NoneYet
    );
}

/// The fixed version of one range is inside another that has no end: no version is free of the
/// problem, and the client is not sent to one that still has it.
#[test]
fn a_fixed_version_inside_a_range_without_an_end_is_never_named() {
    let affected = json!([
        entry("a", "npm", json!([{"introduced": "0"}, {"fixed": "2.0.0"}])),
        entry("a", "npm", json!([{"introduced": "1.5.0"}])),
    ]);
    assert_eq!(fixed(affected, "a", "npm", "1.0.0"), FixedVersion::NoneYet);
}

#[test]
fn a_version_outside_every_range_gets_the_smallest_fixed_version_above_it() {
    let affected = json!([
        entry(
            "a",
            "npm",
            json!([{"introduced": "1.0.0"}, {"fixed": "1.5.1"}])
        ),
        entry(
            "a",
            "npm",
            json!([{"introduced": "3.0.0"}, {"fixed": "3.2.0"}])
        ),
        entry(
            "a",
            "npm",
            json!([{"introduced": "4.0.0"}, {"fixed": "4.0.9"}])
        ),
    ]);
    assert_eq!(fixed(affected, "a", "npm", "2.0.0"), within("3.2.0"));
}

#[test]
fn a_version_at_or_below_the_installed_one_is_never_named() {
    // Each advisory has a fixed version, and none is an update from the installed one.
    for (affected, at) in [
        (
            json!([entry(
                "a",
                "npm",
                json!([{"introduced": "0"}, {"fixed": "1.5.1"}])
            )]),
            "5.4.19",
        ),
        (
            json!([entry(
                "a",
                "npm",
                json!([{"introduced": "0"}, {"fixed": "1.5.1"}])
            )]),
            "1.5.1",
        ),
        // The line installed has no patch and no later one is free of the problem.
        (
            json!([
                entry("a", "npm", json!([{"introduced": "0"}, {"fixed": "1.5.1"}])),
                entry("a", "npm", json!([{"introduced": "2.0.0"}])),
            ]),
            "2.3.0",
        ),
    ] {
        assert_eq!(
            fixed(affected, "a", "npm", at),
            FixedVersion::NoneYet,
            "{at}"
        );
    }
}

#[test]
fn a_last_affected_version_is_no_fixed_version() {
    let only = json!([entry(
        "a",
        "npm",
        json!([{"introduced": "0"}, {"last_affected": "2.4.0"}])
    )]);
    assert_eq!(fixed(only, "a", "npm", "2.4.0"), FixedVersion::NoneYet);
    // The next line's patch is one the client can move to.
    let next = json!([
        entry(
            "a",
            "npm",
            json!([{"introduced": "0"}, {"last_affected": "2.4.0"}])
        ),
        entry(
            "a",
            "npm",
            json!([{"introduced": "3.0.0"}, {"fixed": "3.1.2"}])
        ),
    ]);
    assert_eq!(fixed(next, "a", "npm", "2.4.0"), within("3.1.2"));
}

#[test]
fn a_fixed_version_another_range_still_affects_is_passed_over() {
    let affected = json!([
        entry("a", "npm", json!([{"introduced": "0"}, {"fixed": "2.0.0"}])),
        entry(
            "a",
            "npm",
            json!([{"introduced": "2.0.0"}, {"fixed": "2.1.0"}])
        ),
    ]);
    assert_eq!(fixed(affected, "a", "npm", "1.0.0"), within("2.1.0"));
}

#[test]
fn pre_releases_are_ordered_before_their_release() {
    let affected = || {
        json!([entry(
            "next",
            "npm",
            json!([{"introduced": "15.0.0-rc.0"}, {"fixed": "15.0.0"}])
        )])
    };
    assert_eq!(
        fixed(affected(), "next", "npm", "15.0.0-rc.1"),
        within("15.0.0")
    );
    assert_eq!(
        fixed(affected(), "next", "npm", "15.0.0"),
        FixedVersion::NoneYet
    );
}

#[test]
fn ecosystems_whose_versions_are_not_semver_keep_their_own_order() {
    for (name, ecosystem, events, at, want) in [
        // As semver 4.2rc1 cannot be read, and 4.2.10 sorts by text before 4.2.9.
        (
            "Django",
            "PyPI",
            json!([{"introduced": "4.2a1"}, {"fixed": "4.2.10"}]),
            "4.2rc1",
            "4.2.10",
        ),
        (
            "django",
            "PyPI",
            json!([{"introduced": "4.2"}, {"fixed": "4.2.10"}]),
            "4.2.9",
            "4.2.10",
        ),
        (
            "rack",
            "RubyGems",
            json!([{"introduced": "0"}, {"fixed": "2.2.6.4"}]),
            "2.2.6.3",
            "2.2.6.4",
        ),
        (
            "nokogiri",
            "RubyGems",
            json!([{"introduced": "0"}, {"fixed": "1.13.4"}]),
            "1.13.3-x86_64-linux",
            "1.13.4",
        ),
        (
            "g:a",
            "Maven",
            json!([{"introduced": "0"}, {"fixed": "2.9.10.8"}]),
            "2.9.10.7",
            "2.9.10.8",
        ),
        (
            "g:a",
            "Maven",
            json!([{"introduced": "0"}, {"fixed": "32.0.0-jre"}]),
            "31.1-jre",
            "32.0.0-jre",
        ),
        (
            "a/b",
            "Packagist",
            json!([{"introduced": "0"}, {"fixed": "2.0.0-p1"}]),
            "v2.0.0",
            "2.0.0-p1",
        ),
        (
            "golang.org/x/net",
            "Go",
            json!([{"introduced": "0"}, {"fixed": "0.0.0-20220906165146-f3363e06e74c"}]),
            "0.0.0-20210921155107-089bfa567519",
            "0.0.0-20220906165146-f3363e06e74c",
        ),
    ] {
        let affected = json!([entry(name, ecosystem, events)]);
        assert_eq!(
            fixed(affected, name, ecosystem, at),
            within(want),
            "{ecosystem} {at}"
        );
    }
}

#[test]
fn a_package_name_is_compared_as_its_registry_does() {
    let affected = json!([entry(
        "zope-interface",
        "PyPI",
        json!([{"introduced": "0"}, {"fixed": "5.0.1"}])
    )]);
    assert_eq!(
        fixed(affected, "Zope.Interface", "PyPI", "5.0.0"),
        within("5.0.1")
    );
}

#[test]
fn commit_hashes_are_never_taken_for_versions() {
    let affected = json!([{
        "package": { "name": "a", "ecosystem": "npm" },
        "ranges": [
            { "type": "GIT", "events": [{"introduced": "0"}, {"fixed": "089bfa567519"}] },
            { "type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "1.2.0"}] },
        ],
    }]);
    assert_eq!(fixed(affected, "a", "npm", "1.1.0"), within("1.2.0"));
}

#[test]
fn a_version_that_cannot_be_read_is_not_known_and_never_a_claim() {
    let affected = json!([entry(
        "a",
        "npm",
        json!([{"introduced": "0"}, {"fixed": "1.2.0"}])
    )]);
    assert_eq!(
        fixed(affected, "a", "npm", "github:a/a"),
        FixedVersion::Unknown
    );
    let odd = json!([entry(
        "a",
        "npm",
        json!([{"introduced": "0"}, {"fixed": "next"}])
    )]);
    assert_eq!(fixed(odd, "a", "npm", "1.0.0"), FixedVersion::Unknown);
}

/// The row of one advisory, as the check writes it.
fn row(affected: serde_json::Value, coord: (&str, &str), id: &str) -> Finding {
    let output = json!({"results": [{
        "source": {"path": "/w/package-lock.json", "type": "lockfile"},
        "packages": [{
            "package": {"name": coord.0, "version": coord.1, "ecosystem": "npm"},
            "vulnerabilities": [{
                "id": id, "summary": "x",
                "database_specific": {"severity": "HIGH"},
                "affected": affected,
            }],
        }],
    }]});
    super::super::parse_osv_json("acme/web", std::path::Path::new("/w"), &output.to_string())
        .unwrap()
        .remove(0)
}

#[test]
fn the_row_states_the_version_in_its_text_its_fix_and_its_owner() {
    let f = row(three_lines("vite"), ("vite", "5.4.19"), "GHSA-1");
    assert_eq!(stated(&f), within("5.4.21"));
    assert!(f.detail.contains("fixed in 5.4.21"), "{}", f.detail);
    assert_eq!(
        f.fix_specific.as_deref(),
        Some("Upgrade vite to >= 5.4.21 (the patched version).")
    );
    assert_eq!(
        ownership_of(&f.rule_id, &f.captures),
        Ownership::ClientOwned
    );
    // What the row stores is what the advisory says.
    assert_eq!(
        f.captures[AFFECTED_CAPTURE],
        "npm;0..5.4.21;6.0.0..6.4.1;7.0.0..7.0.8"
    );
    assert_eq!(Affected::of(&f).encode(), f.captures[AFFECTED_CAPTURE]);

    let none = row(
        json!([entry(
            "a",
            "npm",
            json!([{"introduced": "0"}, {"last_affected": "2.0.0"}])
        )]),
        ("a", "2.0.0"),
        "GHSA-2",
    );
    assert_eq!(stated(&none), FixedVersion::NoneYet);
    assert!(
        none.detail.contains("no patched version available yet"),
        "{}",
        none.detail
    );
    assert_eq!(none.fix_specific, None);
    assert_eq!(
        ownership_of(&none.rule_id, &none.captures),
        Ownership::ExternalDependency
    );
    assert_eq!(none.captures[AFFECTED_CAPTURE], "npm;0..=2.0.0");
}

/// A patch exists and its version cannot be read. The row must not say that there is none.
#[test]
fn a_row_whose_fixed_version_cannot_be_read_never_says_that_no_patch_exists() {
    let odd = json!([entry(
        "a",
        "npm",
        json!([{"introduced": "0"}, {"fixed": "next"}])
    )]);
    let f = row(odd, ("a", "1.0.0"), "GHSA-3");
    assert_eq!(stated(&f), FixedVersion::Unknown);
    assert!(f.detail.contains(UNKNOWN_CLAUSE), "{}", f.detail);
    assert!(!f.detail.contains("no patched version"), "{}", f.detail);
    assert_eq!(
        ownership_of(&f.rule_id, &f.captures),
        Ownership::ClientOwned
    );
}

#[test]
fn several_advisories_lead_to_the_one_version_that_none_of_them_affects() {
    let need = |affected: serde_json::Value| {
        let f = row(affected, ("vite", "5.4.19"), "GHSA-1");
        Need {
            installed: "5.4.19".to_string(),
            fixed: stated_version(&f).unwrap(),
            affected: Affected::of(&f),
        }
    };
    let a = need(three_lines("vite"));
    let b = need(json!([entry(
        "vite",
        "npm",
        json!([{"introduced": "0"}, {"fixed": "6.1.0"}])
    )]));
    assert_eq!((a.fixed.as_str(), b.fixed.as_str()), ("5.4.21", "6.1.0"));
    // 6.1.0 is the highest of the two and the first advisory still affects it.
    assert!(!a.is_met_by("6.1.0"));
    assert_eq!(one_version([&a, &b]).as_deref(), Some("6.4.1"));
    assert_eq!(one_version([&b, &a]).as_deref(), Some("6.4.1"));

    // The usual case: the highest fixed version.
    let c = need(json!([entry(
        "vite",
        "npm",
        json!([{"introduced": "0"}, {"fixed": "5.4.20"}])
    )]));
    assert_eq!(one_version([&a, &c]).as_deref(), Some("5.4.21"));
    assert_eq!(one_version(std::iter::empty()), None);
}

/// A row as an earlier build saved it: the smallest fixed version of the whole advisory.
fn saved(coord: &str, fixed: &str, path: &str) -> Finding {
    let mut f = Finding {
        rule_id: DEP_AUDIT_RULE_ID.to_string(),
        path: path.to_string(),
        snippet: coord.to_string(),
        detail: format!("GHSA-1: x (affects {coord}), fixed in {fixed}"),
        fix_specific: Some(format!("Upgrade x to >= {fixed} (the patched version).")),
        ..Finding::default()
    };
    f.captures
        .insert(FIXED_VERSION_CAPTURE.to_string(), fixed.to_string());
    f
}

#[test]
fn a_saved_version_that_is_no_update_is_taken_away_and_nothing_false_is_said() {
    for (coord, fixed, path) in [
        ("cross-spawn@7.0.6", "6.0.7", "package-lock.json"),
        ("vite@5.4.19", "1.5.1", "web/yarn.lock"),
        ("vite@5.4.19", "5.4.19", "package-lock.json"),
        ("django@4.2.9", "3.2.24", "requirements.txt"),
        ("rack@2.2.6.4", "2.0.9", "Gemfile.lock"),
    ] {
        let mut f = saved(coord, fixed, path);
        f.detail.push_str(". A note after it.");
        assert!(correct_saved(&mut f), "{coord}");
        assert_eq!(stated(&f), FixedVersion::Unknown, "{coord}");
        let package = coord.split('@').next().unwrap();
        assert_eq!(f.fix_specific, Some(unknown_action(package)));
        assert!(unknown_action(package).contains(package));
        let text = format!("{} {}", f.detail, f.fix_specific.clone().unwrap());
        assert!(!text.contains(&format!("fixed in {fixed}")), "{text}");
        assert!(!text.contains("no patched version"), "{text}");
        assert!(f
            .detail
            .ends_with(", see the advisory for the patched version. A note after it."));
        // A patch exists, so the upgrade stays the client's.
        assert_eq!(
            ownership_of(&f.rule_id, &f.captures),
            Ownership::ClientOwned
        );
        assert!(!correct_saved(&mut f), "once is enough");
    }
}

#[test]
fn a_saved_version_above_the_installed_one_stays() {
    for (coord, fixed) in [
        ("qs@6.0.1", "6.2.0"),
        ("vite@5.4.9", "5.4.10"),
        ("qs@", "6.2.0"),
    ] {
        let mut f = saved(coord, fixed, "package-lock.json");
        let before = f.clone();
        assert!(!correct_saved(&mut f), "{coord}");
        assert_eq!(f, before);
    }
}
