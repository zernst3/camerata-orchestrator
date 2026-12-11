//! What the lockfile's ranges may and may not claim about a refresh (#827, EM ruling round 1).
//!
//! A lockfile refresh is claimed only when the ranges on the way allow the fixed version AND
//! nothing else holds the package where it is: a root `package.json` that pins it (npm
//! `overrides`, Yarn `resolutions`, `pnpm.overrides`), a range the lockfile records as something
//! other than text, a range whose bound has no next number, or a package bundled inside its
//! parent. Each of those makes the row "not known", never "refresh".

use super::*;
use std::path::Path;

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// An npm v3 lockfile: web 1.0.0 asks for qs at `range` (raw JSON, so a test can write a value
/// that is not a string), and qs 6.0.1 is installed.
fn npm_lock(range_json: &str) -> String {
    r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":RANGE}},
 "node_modules/qs":{"version":"6.0.1"}}}"#
        .replace("RANGE", range_json)
}

/// The chain the npm project with `manifest` and `lock` reads for qs 6.0.1, fixed in 6.2.0.
fn npm_chain(manifest: &str, lock: &str) -> Chain {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", manifest);
    write(dir.path(), "package-lock.json", lock);
    let reach = read_reach(dir.path(), "package-lock.json").expect("the tree");
    reach.chain(&["web".to_string()], "qs", "6.0.1", "6.2.0")
}

/// The chain the classic Yarn project with `manifest` reads for qs 6.0.1, fixed in 6.2.0, with
/// web asking for qs `^6.0.0`.
fn yarn_chain(manifest: &str) -> Chain {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package.json", manifest);
    write(
        dir.path(),
        "yarn.lock",
        "# yarn lockfile v1\n\n\nqs@^6.0.0:\n  version \"6.0.1\"\n\nweb@^1.0.0:\n  \
         version \"1.0.0\"\n  dependencies:\n    qs \"^6.0.0\"\n",
    );
    let reach = read_reach(dir.path(), "yarn.lock").expect("the tree");
    reach.chain(&["web".to_string()], "qs", "6.0.1", "6.2.0")
}

const DEPS: &str = r#""dependencies":{"web":"^1.0.0"}"#;

#[test]
fn with_no_pin_the_ranges_decide() {
    // The baseline the tests below change one thing of: web asks for qs ^6.0.0, which allows
    // 6.2.0, and nothing pins qs.
    assert_eq!(
        npm_chain(&format!("{{{DEPS}}}"), &npm_lock(r#""^6.0.0""#)),
        Chain::Refresh
    );
    assert_eq!(yarn_chain(&format!("{{{DEPS}}}")), Chain::Refresh);
    // A pin of another package leaves qs to its ranges.
    assert_eq!(
        npm_chain(
            &format!(r#"{{{DEPS},"overrides":{{"lodash":"4.17.21"}}}}"#),
            &npm_lock(r#""^6.0.0""#)
        ),
        Chain::Refresh
    );
    assert_eq!(
        yarn_chain(&format!(
            r#"{{{DEPS},"resolutions":{{"**/lodash":"4.17.21"}}}}"#
        )),
        Chain::Refresh
    );
}

#[test]
fn an_npm_override_of_the_package_claims_no_refresh() {
    // The lockfile still records web's own range for qs (^6.0.0, which allows 6.2.0), but the
    // root override keeps qs at 6.0.1 on every refresh: the row is not known.
    for overrides in [
        r#"{"qs":"6.0.1"}"#,
        r#"{"qs@^6":"6.0.1"}"#,
        r#"{"web":{"qs":"6.0.1"}}"#,
        r#"{"web@1.0.0":{".":"1.0.0","qs":"6.0.1"}}"#,
        // An `overrides` field that is not an object is not read: not known either.
        r#""qs@6.0.1""#,
        r#"["qs"]"#,
    ] {
        assert_eq!(
            npm_chain(
                &format!(r#"{{{DEPS},"overrides":{overrides}}}"#),
                &npm_lock(r#""^6.0.0""#)
            ),
            Chain::Unknown,
            "{overrides}"
        );
    }
}

#[test]
fn a_yarn_resolution_of_the_package_claims_no_refresh() {
    for resolutions in [
        r#"{"qs":"6.0.1"}"#,
        r#"{"**/qs":"6.0.1"}"#,
        r#"{"web/qs":"6.0.1"}"#,
        r#"{"web/**/qs":"6.0.1"}"#,
        r#"{"qs@^6.0.0":"6.0.1"}"#,
        r#""qs""#,
    ] {
        assert_eq!(
            yarn_chain(&format!(r#"{{{DEPS},"resolutions":{resolutions}}}"#)),
            Chain::Unknown,
            "{resolutions}"
        );
    }
}

#[test]
fn a_pnpm_override_of_the_package_claims_no_refresh() {
    for overrides in [
        r#"{"qs":"6.0.1"}"#,
        r#"{"qs@<6.2.0":"6.0.1"}"#,
        r#"{"web>qs":"6.0.1"}"#,
        r#"{"web@1>qs":"6.0.1"}"#,
    ] {
        let manifest = format!(r#"{{{DEPS},"pnpm":{{"overrides":{overrides}}}}}"#);
        assert_eq!(
            npm_chain(&manifest, &npm_lock(r#""^6.0.0""#)),
            Chain::Unknown,
            "{overrides}"
        );
        assert_eq!(yarn_chain(&manifest), Chain::Unknown, "{overrides}");
    }
}

#[test]
fn a_scoped_package_is_matched_whole() {
    let lock = r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"@acme/qs":"^6.0.0"}},
 "node_modules/@acme/qs":{"version":"6.0.1"}}}"#;
    let chain = |manifest: &str| {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "package.json", manifest);
        write(dir.path(), "package-lock.json", lock);
        read_reach(dir.path(), "package-lock.json")
            .expect("the tree")
            .chain(&["web".to_string()], "@acme/qs", "6.0.1", "6.2.0")
    };
    for pinned in [
        r#""overrides":{"@acme/qs":"6.0.1"}"#,
        r#""overrides":{"@acme/qs@^6":"6.0.1"}"#,
        r#""resolutions":{"web/@acme/qs":"6.0.1"}"#,
        r#""pnpm":{"overrides":{"web>@acme/qs":"6.0.1"}}"#,
    ] {
        assert_eq!(
            chain(&format!("{{{DEPS},{pinned}}}")),
            Chain::Unknown,
            "{pinned}"
        );
    }
    // `qs` alone, or another scope's `qs`, does not pin `@acme/qs`.
    for other in [
        r#""overrides":{"qs":"6.0.1"}"#,
        r#""overrides":{"@other/qs":"6.0.1"}"#,
    ] {
        assert_eq!(
            chain(&format!("{{{DEPS},{other}}}")),
            Chain::Refresh,
            "{other}"
        );
    }
}

#[test]
fn a_root_manifest_that_cannot_be_read_claims_no_refresh() {
    // No `package.json`, or one that does not parse: an override cannot be ruled out.
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "package-lock.json", &npm_lock(r#""^6.0.0""#));
    let reach = read_reach(dir.path(), "package-lock.json").expect("the tree");
    assert_eq!(
        reach.chain(&["web".to_string()], "qs", "6.0.1", "6.2.0"),
        Chain::Unknown
    );
    assert_eq!(
        npm_chain("{not json", &npm_lock(r#""^6.0.0""#)),
        Chain::Unknown
    );
}

#[test]
fn a_range_that_is_not_text_claims_no_refresh() {
    // A malformed v3 lockfile: web's range for qs is a number, an object, null or a list. It is
    // not a range read here, so it is never taken for `*` (which would allow every version).
    for range in [
        "6",
        r#"{"version":"^6.0.0"}"#,
        "null",
        r#"["^6.0.0"]"#,
        "true",
    ] {
        assert_eq!(
            npm_chain(&format!("{{{DEPS}}}"), &npm_lock(range)),
            Chain::Unknown,
            "{range}"
        );
    }
}

#[test]
fn a_range_bound_at_the_largest_number_claims_no_refresh() {
    assert_eq!(
        npm_chain(
            &format!("{{{DEPS}}}"),
            &npm_lock(r#""^6.0.0 || ^18446744073709551615""#)
        ),
        Chain::Unknown
    );
}

#[test]
fn a_bundled_package_claims_no_refresh() {
    // A package bundled inside its parent ships in the parent's tarball: a lockfile refresh does
    // not change it, whatever the parent's range says.
    let lock = r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0"},"bundleDependencies":["qs"]},
 "node_modules/web/node_modules/qs":{"version":"6.0.1","inBundle":true}}}"#;
    assert_eq!(npm_chain(&format!("{{{DEPS}}}"), lock), Chain::Unknown);
}
