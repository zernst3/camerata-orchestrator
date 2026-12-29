//! A dependency advisory that reaches the project through a parent package is fixed by upgrading
//! the parent, never by installing the transitive package's fixed version (#643). Every surface
//! that states the Fix (the row's own Fix the app's detail shows, the Dependencies sheet and its
//! JSON dataset, the Fix and its worked example in the workbook, and the PDF's data) says so in
//! one sentence from one producer. A direct dependency's text is unchanged. Every test runs the
//! real path: the rows are regrouped by `settle_dependency_upgrades` as a scan and a recheck do.
//!
//! #827: the version ranges on the way from the parent to the package are read from the lockfile.
//! When every one already allows the fixed version, the sentence says a lockfile refresh is enough;
//! otherwise it names every parent whose ranges hold the package back.

use super::*;

/// The sentence a via row's Fix states when a range on the way does not allow the fixed version:
/// the parent, its current version, the transitive package and its minimum fixed version.
const VIA_FIX: &str = "Upgrade web from version 1.0.0 to a version that pulls in qs 6.2.0 or \
                       later. qs is not a direct dependency. It comes in through web, so web is \
                       the package to upgrade.";

/// The per-row Fix the dependency check writes when it finds an advisory (`dep_audit`), before
/// the regroup knows whether the package is direct.
fn detected_fix(package: &str, fixed: &str) -> String {
    format!("Upgrade {package} to >= {fixed} (the patched version).")
}

fn advisory(coord: &str, fixed: &str, severity: &str, id: &str) -> Finding {
    let package = coord.rsplit_once('@').map_or(coord, |(n, _)| n);
    let mut f = Finding {
        repo: "owner/repo".to_string(),
        path: "package-lock.json".to_string(),
        line: 0,
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        fix_specific: Some(detected_fix(package, fixed)),
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), fixed.to_string());
    f
}

/// The Fix's cause when a range on the way does not allow the fixed version (#827).
fn upgrade_cause(fix: &str) -> String {
    format!(
        "{fix} A version range on the way from web to qs, recorded in the lockfile, does not \
         allow qs 6.2.0 or later, so refreshing the lockfile is not enough. This inspection does \
         not look up which web version pulls it in. Check the web releases for one that does, \
         and if none does yet, add an override for qs until one ships."
    )
}

/// The sentence a via row's Fix states when every range on the way already allows the fixed
/// version (#827).
const REFRESH_FIX: &str = "Update the lockfile so it pulls in qs 6.2.0 or later. qs is not a \
                           direct dependency. It comes in through web, and the version ranges \
                           on the way already allow qs 6.2.0 or later, so web does not need an \
                           upgrade.";

/// The Fix's cause when every range on the way already allows the fixed version (#827).
fn refresh_cause() -> String {
    format!(
        "{REFRESH_FIX} The lockfile records the version range every package on the way from web \
         asks for qs, and each of them allows qs 6.2.0 or later, so refreshing the lockfile and \
         committing it is enough."
    )
}

/// A project whose direct dependencies are `web` (which brings `qs` in) and `lodash`.
///
/// web 1.0.0 asks for qs `^6.0.0`, which already allows the fixed 6.2.0: a lockfile refresh fixes
/// the advisory with no web upgrade (#827).
fn project() -> tempfile::TempDir {
    project_asking("^6.0.0")
}

/// [`project`] with web asking for qs at `range`.
fn project_asking(range: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0","lodash":"^4.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0","lodash":"^4.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"RANGE"}},
 "node_modules/qs":{"version":"6.0.1"},
 "node_modules/lodash":{"version":"4.17.0"}}}"#
            .replace("RANGE", range),
    )
    .unwrap();
    dir
}

fn sources(dir: &tempfile::TempDir) -> Vec<(String, std::path::PathBuf)> {
    vec![("owner/repo".to_string(), dir.path().to_path_buf())]
}

/// A via row (`qs` through `web`) and a direct row (`lodash`), regrouped and sealed.
fn settled(rows: Vec<Finding>, sources: &[(String, std::path::PathBuf)]) -> ScanReport {
    let mut report = report_with(rows, vec![]);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, sources);
    report
}

fn rows() -> Vec<Finding> {
    vec![
        advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1"),
        advisory("lodash@4.17.0", "4.17.21", "medium", "GHSA-2"),
    ]
}

fn row<'a>(report: &'a ScanReport, package: &str) -> &'a Finding {
    report
        .findings
        .iter()
        .find(|f| f.snippet.starts_with(&format!("{package}@")))
        .expect("the row")
}

/// The What to do cell of `package` on the Dependencies sheet.
fn sheet_action(deps: &[DepRow], package: &str) -> String {
    let sorted = sheets::sorted_deps(deps);
    let table = sheets::dependencies_table(&sorted, String::new(), None);
    let col = table
        .cols
        .iter()
        .position(|c| c.header == vocabulary::H_WHAT_TO_DO)
        .expect("the What to do column");
    let at = sorted
        .iter()
        .position(|d| d.package.starts_with(&format!("{package}@")))
        .expect("the package's row");
    match &table.rows[at][col] {
        super::tables::Cell::Text(s) | super::tables::Cell::Wrap(s) => s.clone(),
        other => panic!("the What to do cell is not text: {other:?}"),
    }
}

/// The dependency Fix whose rows are `package`'s.
fn fix_of<'a>(fixes: &'a [subgroups::FixFacts], package: &str) -> &'a subgroups::FixFacts {
    fixes
        .iter()
        .find(|f| {
            f.to_do
                .iter()
                .any(|s| s.headline.starts_with(&format!("{package}@")))
        })
        .expect("the package's Fix")
}

/// What a Fix of one advisory says after its action (#1609): a refresh within one major version, and
/// a parent upgrade, whose target is not looked up.
const REFRESH_NOTE: &str = "This upgrade closes 1 advisory.";
const PARENT_NOTE: &str = "This upgrade closes 1 advisory. Version change unknown: check the \
                           release notes before upgrading.";

/// What one via Fix states on every surface, read from `report`'s rows of `package`.
struct Expected<'a> {
    /// The row's own Fix, the Fix's worked example and the sheet's What to do. The Fix's fix and
    /// summary are this sentence and then `note`.
    fix: &'a str,
    note: &'a str,
    label: &'a str,
    cause: &'a str,
}

/// Every surface that states `package`'s Fix says `want`: the row's own Fix (the app's detail),
/// the Dependencies sheet and `dependencies.json`, the workbook Fix (fix, name, summary, cause
/// and worked example) and the PDF's data. None tells the client to install `package` itself.
fn assert_every_surface(report: ScanReport, package: &str, want: &Expected<'_>) {
    let found = row(&report, package);
    assert_eq!(
        found.fix_specific.as_deref(),
        Some(want.fix),
        "the row's Fix"
    );
    assert_eq!(
        crate::report_export::overlay::current_value(
            found,
            camerata_api_types::edits::EditField::Fix
        ),
        want.fix,
        "the app's detail"
    );
    let coord = found.snippet.clone();

    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);

    // The Dependencies sheet and its JSON dataset.
    assert_eq!(
        sheet_action(&deps, package),
        want.fix,
        "the Dependencies sheet"
    );
    let json = serde_json::to_value(&deps).unwrap();
    let in_json = json
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["package"] == coord.as_str())
        .expect("the row in dependencies.json");
    assert_eq!(in_json["action"], want.fix, "dependencies.json");

    // The workbook's Fix: its fix, its worked example and its texts.
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fix_of(&fixes, package);
    assert_eq!(fix.worked_example, want.fix, "the worked example");
    let with_note = format!("{} {}", want.fix, want.note);
    assert_eq!(fix.fix, with_note, "the Fix's fix");
    assert_eq!(fix.label, want.label, "the Fix's name");
    assert_eq!(fix.summary, with_note, "the Fix's summary");
    assert_eq!(fix.cause, want.cause, "the Fix's cause");
    let install = format!("Upgrade {package}");
    for text in [
        &fix.label,
        &fix.cause,
        &fix.summary,
        &fix.fix,
        &fix.worked_example,
    ] {
        assert!(!text.contains(&install), "{text:?}");
    }
    for text in [&fix.label, &fix.summary, &fix.fix, &fix.worked_example] {
        assert!(!text.contains("override"), "{text:?}");
    }

    // The PDF's data.
    let pdf = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    let pdf = serde_json::to_string(&pdf).unwrap();
    assert!(pdf.contains(want.fix), "the PDF's data states the Fix");
    assert!(!pdf.contains(&install), "the PDF's data");
}

#[test]
fn a_chain_whose_ranges_allow_the_fix_says_a_lockfile_refresh_on_every_surface() {
    // web 1.0.0 asks for qs ^6.0.0, which allows the fixed 6.2.0: refreshing the lockfile is the
    // whole Fix and no surface says to upgrade web (#827).
    let dir = project();
    let cause = refresh_cause();
    assert_every_surface(
        settled(rows(), &sources(&dir)),
        "qs",
        &Expected {
            fix: REFRESH_FIX,
            note: REFRESH_NOTE,
            label: "Update the lockfile to move qs from 6.0.1 to >= 6.2.0",
            cause: &cause,
        },
    );
    assert!(!REFRESH_FIX.contains("Upgrade web"));
}

#[test]
fn a_chain_whose_ranges_do_not_allow_the_fix_names_the_parent_upgrade_on_every_surface() {
    // web 1.0.0 asks for qs ~6.0.0, which does not allow 6.2.0: web must be upgraded, and every
    // surface says so with no "if the ranges allow it" hedge (#827).
    let dir = project_asking("~6.0.0");
    let cause = upgrade_cause(VIA_FIX);
    assert_every_surface(
        settled(rows(), &sources(&dir)),
        "qs",
        &Expected {
            fix: VIA_FIX,
            note: PARENT_NOTE,
            label: "Upgrade web from 1.0.0 to pull in qs 6.2.0 or later",
            cause: &cause,
        },
    );
    assert!(!cause.contains("If the version ranges"), "{cause}");
}

/// A project whose direct dependencies `api` 2.0.0 and `web` 1.0.0 both bring in qs 6.0.1, each
/// asking for it at its own range.
fn two_parent_project(api_range: &str, web_range: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0","api":"^2.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0","api":"^2.0.0"}},
 "node_modules/api":{"version":"2.0.0","dependencies":{"qs":"API"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"WEB"}},
 "node_modules/qs":{"version":"6.0.1"}}}"#
            .replace("API", api_range)
            .replace("WEB", web_range),
    )
    .unwrap();
    dir
}

#[test]
fn two_parents_that_hold_the_package_back_are_both_named_on_every_surface() {
    // Before #827 only the first parent by name (api) was named, and upgrading api alone leaves
    // the advisory open through web.
    let dir = two_parent_project("~6.0.0", "6.0.x");
    let fix = "Upgrade api from version 2.0.0 and web from version 1.0.0 to versions that pull \
               in qs 6.2.0 or later. qs is not a direct dependency. It comes in through api and \
               web, so api and web are the packages to upgrade.";
    let cause = format!(
        "{fix} A version range on the way from api and web to qs, recorded in the lockfile, does \
         not allow qs 6.2.0 or later, so refreshing the lockfile is not enough. This inspection \
         does not look up which versions of api and web pull it in. Check the releases of api \
         and web for ones that do, and if none does yet, add an override for qs until one ships."
    );
    assert_every_surface(
        settled(
            vec![advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1")],
            &sources(&dir),
        ),
        "qs",
        &Expected {
            fix,
            note: PARENT_NOTE,
            label: "Upgrade api from 2.0.0 and web from 1.0.0 to pull in qs 6.2.0 or later",
            cause: &cause,
        },
    );
}

#[test]
fn of_two_parents_only_the_one_whose_ranges_hold_the_package_back_is_upgraded() {
    // web's range allows the fix and api's does not: api is the upgrade, and web is still named as
    // a way the package comes in, with its ranges already allowing the fix.
    let dir = two_parent_project("~6.0.0", "^6.0.0");
    let fix = "Upgrade api from version 2.0.0 to a version that pulls in qs 6.2.0 or later. qs \
               is not a direct dependency. It comes in through api and web. The version ranges \
               through web already allow qs 6.2.0 or later, so api is the package to upgrade.";
    let report = settled(
        vec![advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1")],
        &sources(&dir),
    );
    assert_eq!(row(&report, "qs").fix_specific.as_deref(), Some(fix));

    // Both allow it: a lockfile refresh, naming both parents.
    let dir = two_parent_project("^6.0.0", "*");
    let report = settled(
        vec![advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1")],
        &sources(&dir),
    );
    assert_eq!(
        row(&report, "qs").fix_specific.as_deref(),
        Some(
            "Update the lockfile so it pulls in qs 6.2.0 or later. qs is not a direct dependency. \
             It comes in through api and web, and the version ranges on the way already allow qs \
             6.2.0 or later, so api and web do not need an upgrade."
        )
    );
}

#[test]
fn a_range_the_check_cannot_read_claims_neither_a_refresh_nor_a_required_upgrade() {
    // An npm alias is not a range read here: the Fix keeps the sentence that names the parent and
    // the cause that says a refresh is enough only if the ranges allow it.
    let dir = project_asking("npm:qs-fork@^6.0.0");
    let report = settled(rows(), &sources(&dir));
    assert_eq!(row(&report, "qs").fix_specific.as_deref(), Some(VIA_FIX));
    let tree = report.tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.label == "Upgrade web from 1.0.0 to pull in qs 6.2.0 or later")
        .expect("the Fix");
    assert!(
        node.cause
            .as_deref()
            .unwrap()
            .contains("If the version ranges inside web's dependency tree already allow"),
        "{:?}",
        node.cause
    );
}

#[test]
fn a_root_override_of_the_package_claims_no_lockfile_refresh() {
    // web asks for qs ^6.0.0, which allows 6.2.0, but the root manifest pins qs (an npm override,
    // a Yarn resolution or a pnpm override). A refresh keeps the pinned version, so no surface
    // says a refresh is enough: the Fix keeps the sentence that names the parent (EM ruling on
    // #827, round 1).
    for pin in [
        r#""overrides":{"qs":"6.0.1"}"#,
        r#""resolutions":{"**/qs":"6.0.1"}"#,
        r#""pnpm":{"overrides":{"qs":"6.0.1"}}"#,
    ] {
        let dir = project();
        std::fs::write(
            dir.path().join("package.json"),
            format!(r#"{{"dependencies":{{"web":"^1.0.0","lodash":"^4.0.0"}},{pin}}}"#),
        )
        .unwrap();
        let report = settled(rows(), &sources(&dir));
        let found = row(&report, "qs");
        assert_eq!(found.fix_specific.as_deref(), Some(VIA_FIX), "{pin}");
        assert_eq!(
            found
                .captures
                .get(crate::dep_upgrade_groups::CHAIN_CAPTURE)
                .map(String::as_str),
            Some("unknown"),
            "{pin}"
        );
        let tree = report.tree.as_ref().unwrap();
        assert!(
            !tree
                .nodes
                .iter()
                .any(|n| n.label.starts_with("Update the lockfile")),
            "{pin}"
        );
    }
}

#[test]
fn a_direct_dependency_fix_names_its_versions_and_its_rows_are_unchanged() {
    let dir = project();
    let report = settled(rows(), &sources(&dir));
    let lodash = row(&report, "lodash");
    assert_eq!(
        lodash.fix_specific.as_deref(),
        Some(detected_fix("lodash", "4.17.21").as_str())
    );
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    assert_eq!(sheet_action(&deps, "lodash"), "Upgrade to >= 4.17.21.");
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fix_of(&fixes, "lodash");
    assert_eq!(fix.label, "Upgrade lodash from 4.17.0 to >= 4.17.21");
    // One version, from the name of the Fix, and what the upgrade closes beside it.
    assert_eq!(
        fix.worked_example,
        "Upgrade lodash@4.17.0 to >= 4.17.21. This upgrade closes 1 advisory."
    );
    assert!(
        fix.fix
            .starts_with("Upgrade each package to the patched version"),
        "{:?}",
        fix.fix
    );
    assert!(!fix.fix.contains("This upgrade closes"), "{:?}", fix.fix);
}

#[test]
fn a_saved_via_row_states_the_parent_upgrade_with_no_folder() {
    // The first regroup stores the parents, their versions and what the ranges say on the row; a
    // later recheck of the saved run has no folder and still states the same Fix.
    let dir = project_asking("~6.0.0");
    let first = settled(rows(), &sources(&dir));
    let mut saved = first.findings.clone();
    // The saved row as the recheck finds it, with the detected text back on it, so only the stored
    // captures can make the regroup state the parent upgrade again.
    for f in &mut saved {
        if f.snippet.starts_with("qs@") {
            f.fix_specific = Some(detected_fix("qs", "6.2.0"));
            assert!(f
                .captures
                .contains_key(crate::dep_upgrade_groups::PARENT_VERSION_CAPTURE));
        }
    }
    let again = settled(saved, &[]);
    assert_eq!(row(&again, "qs").fix_specific.as_deref(), Some(VIA_FIX));
    // A recheck matches the fresh run: the same captures and the same Fix texts.
    assert_eq!(row(&again, "qs").captures, row(&first, "qs").captures);
    let texts = |r: &ScanReport| -> Vec<(String, Option<String>, Option<String>)> {
        r.tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .filter(|n| n.id.starts_with("sub:DEP-AUDIT-1/"))
            .map(|n| (n.label.clone(), n.cause.clone(), n.summary.clone()))
            .collect()
    };
    assert_eq!(texts(&again), texts(&first));
}

#[test]
fn a_run_saved_before_the_parent_version_was_stored_reads_it_when_the_folder_is_there() {
    let dir = project_asking("~6.0.0");
    let mut qs = advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1");
    qs.captures
        .insert("dep_upgrade".to_string(), "via:web".to_string());
    let report = settled(vec![qs], &sources(&dir));
    let qs = row(&report, "qs");
    assert_eq!(qs.fix_specific.as_deref(), Some(VIA_FIX));
    assert_eq!(
        qs.captures
            .get(crate::dep_upgrade_groups::PARENT_VERSION_CAPTURE)
            .map(String::as_str),
        Some("1.0.0")
    );
}

#[test]
fn a_row_regrouped_before_the_ranges_were_read_reads_them_and_every_parent_when_the_folder_is_there(
) {
    // An earlier build stored the first parent by name and nothing about the ranges. With the
    // folder there, the regroup reads both: api and web both reach qs and both allow the fix.
    let dir = two_parent_project("^6.0.0", "^6.0.0");
    let mut qs = advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1");
    qs.captures
        .insert("dep_upgrade".to_string(), "via:api".to_string());
    qs.captures.insert(
        crate::dep_upgrade_groups::PARENT_VERSION_CAPTURE.to_string(),
        "2.0.0".to_string(),
    );
    let report = settled(vec![qs], &sources(&dir));
    assert!(
        row(&report, "qs")
            .fix_specific
            .as_deref()
            .unwrap()
            .starts_with(
                "Update the lockfile so it pulls in qs 6.2.0 or later. qs is not a direct \
                          dependency. It comes in through api and web,"
            ),
        "{:?}",
        row(&report, "qs").fix_specific
    );
}

#[test]
fn a_parent_in_two_workspace_members_names_only_the_versions_that_bring_the_package_in() {
    // Member a has web 1.0.0, which pulls in the vulnerable qs; member b has web 2.0.0, which does
    // not. The Fix names web 1.0.0 only.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"workspaces":["a","b"]}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"workspaces":["a","b"]},
 "a":{"dependencies":{"web":"^1.0.0"}},
 "b":{"dependencies":{"web":"^2.0.0"}},
 "a/node_modules/web":{"version":"1.0.0","dependencies":{"qs":"~6.0.0"}},
 "b/node_modules/web":{"version":"2.0.0","dependencies":{"qs":"^6.2.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "b/node_modules/qs":{"version":"6.2.0"}}}"#,
    )
    .unwrap();
    let report = settled(
        vec![advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1")],
        &sources(&dir),
    );
    assert_eq!(row(&report, "qs").fix_specific.as_deref(), Some(VIA_FIX));

    // Both versions do bring it in: both are named, with no serial comma.
    let mut both = advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1");
    both.captures
        .insert("dep_upgrade".to_string(), "via:web".to_string());
    both.captures.insert(
        crate::dep_upgrade_groups::PARENT_VERSION_CAPTURE.to_string(),
        "1.0.0,1.2.0,1.10.0".to_string(),
    );
    let report = settled(vec![both], &[]);
    assert!(
        row(&report, "qs")
            .fix_specific
            .as_deref()
            .unwrap()
            .starts_with("Upgrade web from version 1.0.0, 1.2.0 or 1.10.0 to a version"),
        "{:?}",
        row(&report, "qs").fix_specific
    );
}

#[test]
fn a_via_row_with_a_blank_fixed_version_has_no_fixed_version() {
    // A blank fixed version is no fixed version, as the ownership split reads it: the row is in
    // the no fixed version group and never states an upgrade.
    let dir = project();
    let mut qs = advisory("qs@6.0.1", " ", "high", "GHSA-1");
    qs.fix_specific = None;
    let report = settled(vec![qs], &sources(&dir));
    assert_eq!(row(&report, "qs").fix_specific, None);
    let tree = report.tree.as_ref().unwrap();
    assert!(tree
        .nodes
        .iter()
        .any(|n| n.label == "No fixed version of qs yet, installed at 6.0.1"));
}

#[test]
fn a_run_saved_before_the_parent_version_was_stored_still_names_the_parent_upgrade() {
    // A row an earlier build regrouped: the parent is stored, its version is not, and the
    // recheck has no folder to read it from. The Fix names the parent and leaves the version out.
    let mut qs = advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1");
    qs.captures
        .insert("dep_upgrade".to_string(), "via:web".to_string());
    let report = settled(vec![qs], &[]);
    assert_eq!(
        row(&report, "qs").fix_specific.as_deref(),
        Some(
            "Upgrade web to a version that pulls in qs 6.2.0 or later. qs is not a direct \
             dependency. It comes in through web, so web is the package to upgrade."
        )
    );
}

#[test]
fn a_fix_with_several_transitive_packages_names_each_minimum_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"qs":"^6.0.0","minimist":"^1.0.0"}},
 "node_modules/qs":{"version":"6.0.1"},
 "node_modules/minimist":{"version":"1.2.0"}}}"#,
    )
    .unwrap();
    let report = settled(
        vec![
            advisory("qs@6.0.1", "6.0.4", "high", "GHSA-1"),
            advisory("qs@6.0.1", "6.2.0", "high", "GHSA-2"),
            advisory("minimist@1.2.0", "1.2.6", "medium", "GHSA-3"),
        ],
        &sources(&dir),
    );
    // Each row names its own advisory's minimum, as a direct row does; the Fix names every
    // package once, with the highest minimum of each.
    let row_fix = |id: &str| -> Option<String> {
        report
            .findings
            .iter()
            .find(|f| f.captures.get("advisory").map(String::as_str) == Some(id))
            .and_then(|f| f.fix_specific.clone())
    };
    for (id, needs) in [
        ("GHSA-1", "qs 6.0.4 or later"),
        ("GHSA-2", "qs 6.2.0 or later"),
        ("GHSA-3", "minimist 1.2.6 or later"),
    ] {
        let text = row_fix(id).expect("the row's Fix");
        assert!(
            text.starts_with(&format!("Update the lockfile so it pulls in {needs}.")),
            "{id}: {text:?}"
        );
    }

    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let (rows, deps) = partition_rows_for(&reviewed, None, &HashMap::new(), false);
    let fixes = subgroups::fix_facts(&reviewed, &rows, &deps, None, true);
    let fix = fix_of(&fixes, "qs");
    assert_eq!(
        fix.fix,
        "Update the lockfile so it pulls in minimist 1.2.6 or later and qs 6.2.0 or later. These \
         packages are not direct dependencies. They come in through web, and the version ranges \
         on the way already allow these versions, so web does not need an upgrade. This upgrade closes 3 \
         advisories."
    );
}

#[test]
fn a_fix_with_more_than_five_transitive_packages_names_five_and_counts_the_rest() {
    use crate::dep_upgrade_groups::ParentUpgrade;
    let ups: Vec<ParentUpgrade> = ["a", "b", "c", "d", "e", "f", "g"]
        .iter()
        .map(|p| ParentUpgrade {
            parents: vec!["web".to_string()],
            parent_versions: [("web".to_string(), vec!["1.0.0".to_string()])]
                .into_iter()
                .collect(),
            chain: crate::dep_upgrade_groups::Chain::Upgrade(vec!["web".to_string()]),
            package: p.to_string(),
            need: crate::dep_audit::fixed_version::Need {
                fixed: "2.0.0".to_string(),
                ..Default::default()
            },
        })
        .collect();
    let refs: Vec<&ParentUpgrade> = ups.iter().collect();
    assert_eq!(
        crate::dep_upgrade_groups::parent_upgrade_fix(&refs).as_deref(),
        Some(
            "Upgrade web from version 1.0.0 to a version that pulls in a 2.0.0 or later, b 2.0.0 \
             or later, c 2.0.0 or later, d 2.0.0 or later, e 2.0.0 or later and 2 more packages. \
             These packages are not direct dependencies. They come in through web, so web is the \
             package to upgrade."
        )
    );
}

/// A project whose direct dependency `web` asks for no `qs` range at all: `qs` comes in two levels
/// down, through `body-parser`, and the range that decides its version is body-parser's, here
/// `range`.
fn two_level_project(range: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"web":"^1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{"lockfileVersion":3,"packages":{
 "":{"dependencies":{"web":"^1.0.0"}},
 "node_modules/web":{"version":"1.0.0","dependencies":{"body-parser":"^1.0.0"}},
 "node_modules/body-parser":{"version":"1.19.0","dependencies":{"qs":"RANGE"}},
 "node_modules/qs":{"version":"6.0.1"}}}"#
            .replace("RANGE", range),
    )
    .unwrap();
    dir
}

#[test]
fn a_two_level_chain_whose_ranges_allow_the_fix_says_a_lockfile_refresh_on_every_surface() {
    // web -> body-parser -> qs, and body-parser asks for qs ^6.0.0, which allows 6.2.0 (#827).
    let dir = two_level_project("^6.0.0");
    let cause = refresh_cause();
    assert_every_surface(
        settled(
            vec![advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1")],
            &sources(&dir),
        ),
        "qs",
        &Expected {
            fix: REFRESH_FIX,
            note: REFRESH_NOTE,
            label: "Update the lockfile to move qs from 6.0.1 to >= 6.2.0",
            cause: &cause,
        },
    );
}

#[test]
fn a_package_two_levels_down_names_the_direct_parent_and_the_cause_reads_for_any_depth() {
    // web -> body-parser -> qs, and body-parser asks for qs ~6.0.0, which does not allow 6.2.0.
    // The direct dependency web is the package to upgrade, and the cause must not send the client
    // to web's own range for qs: web asks for none. It speaks of a range on the way from web to
    // qs, which is true at any depth.
    let dir = two_level_project("~6.0.0");
    let cause = upgrade_cause(VIA_FIX);
    assert!(!VIA_FIX.contains("body-parser"));
    assert!(!cause.contains("range web asks for"), "{cause}");
    assert_every_surface(
        settled(
            vec![advisory("qs@6.0.1", "6.2.0", "high", "GHSA-1")],
            &sources(&dir),
        ),
        "qs",
        &Expected {
            fix: VIA_FIX,
            note: PARENT_NOTE,
            label: "Upgrade web from 1.0.0 to pull in qs 6.2.0 or later",
            cause: &cause,
        },
    );
}
