//! Tests for the coordinator's Units of Work, the Fixes left to it, absolute paths, the write
//! scope check and the entries an owner carries (#668). Made-up Fixes only.

use std::collections::BTreeMap;

use super::*;

const REPO: &str = "acme/api";
const OTHER_REPO: &str = "acme/web";

fn fix(id: &str, order: u32, repo: &str, files: &[&str]) -> FixInput {
    FixInput {
        id: FixId::new(id),
        package_order: order,
        repository: repo.to_string(),
        files: files.iter().map(|f| f.to_string()).collect(),
        upgrade: None,
    }
}

fn upgrade(id: &str, order: u32, repo: &str, manager: &str, files: &[&str]) -> FixInput {
    FixInput {
        upgrade: Some(PackageManager::new(manager)),
        ..fix(id, order, repo, files)
    }
}

fn unit(cause: &str, fixes: &[&str]) -> ProposedUnit {
    ProposedUnit {
        cause: cause.to_string(),
        fixes: fixes.iter().map(|id| FixId::new(*id)).collect(),
    }
}

fn family_ids(plan: &FamilyPlan) -> Vec<Vec<&str>> {
    plan.families
        .iter()
        .map(|f| f.fixes.iter().map(FixId::as_str).collect())
        .collect()
}

fn why(family: &Family) -> Vec<String> {
    family.why_joined.iter().map(JoinReason::text).collect()
}

fn changelog() -> SharedFiles {
    SharedFiles::new().with(REPO, "CHANGELOG.md")
}

// ---- The coordinator's Units of Work ----

#[test]
fn a_proposed_unit_joins_fixes_that_share_no_file_and_says_why() {
    let fixes = [
        fix("a", 1, REPO, &["src/orders.ts"]),
        fix("b", 2, REPO, &["src/users.ts"]),
        fix("c", 3, REPO, &["src/carts.ts"]),
    ];
    let units = [unit(" no input check on route handlers ", &["b", "a", "b"])];
    let plan = plan_units(&fixes, &SharedFiles::new(), &units).unwrap();

    assert_eq!(family_ids(&plan), vec![vec!["a", "b"], vec!["c"]]);
    assert_eq!(
        why(&plan.families[0]),
        vec!["both fix one cause: no input check on route handlers"]
    );
    assert_eq!(
        plan.families[0].writes,
        vec!["src/orders.ts", "src/users.ts"]
    );
}

#[test]
fn proposed_units_that_touch_one_file_are_joined_underneath() {
    // The coordinator splits by meaning; the file rule still wins.
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts", "src/both.ts"]),
        fix("b", 2, REPO, &["src/b.ts"]),
        fix("c", 3, REPO, &["src/c.ts", "src/both.ts"]),
        fix("d", 4, REPO, &["src/d.ts"]),
    ];
    let units = [
        unit("cause one", &["a", "b"]),
        unit("cause two", &["c", "d"]),
    ];
    let plan = plan_units(&fixes, &SharedFiles::new(), &units).unwrap();

    assert_eq!(family_ids(&plan), vec![vec!["a", "b", "c", "d"]]);
    assert_eq!(
        why(&plan.families[0]),
        vec![
            "both edit src/both.ts",
            "both fix one cause: cause one",
            "both fix one cause: cause two"
        ]
    );
}

#[test]
fn units_that_share_a_fix_are_one_family() {
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts"]),
        fix("b", 2, REPO, &["src/b.ts"]),
        fix("c", 3, REPO, &["src/c.ts"]),
    ];
    let units = [unit("two", &["b", "c"]), unit("one", &["a", "b"])];
    let plan = plan_units(&fixes, &SharedFiles::new(), &units).unwrap();

    assert_eq!(family_ids(&plan), vec![vec!["a", "b", "c"]]);
    let swapped = [units[1].clone(), units[0].clone()];
    assert_eq!(
        plan_units(&fixes, &SharedFiles::new(), &swapped).unwrap(),
        plan,
        "the order of the proposals does not change the plan"
    );
}

#[test]
fn a_unit_of_one_fix_or_none_joins_nothing() {
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts"]),
        fix("b", 2, REPO, &["src/b.ts"]),
    ];
    let units = [unit("alone", &["a", "a"]), unit("empty", &[])];
    let plan = plan_units(&fixes, &SharedFiles::new(), &units).unwrap();

    assert_eq!(plan, plan_families(&fixes, &SharedFiles::new()).unwrap());
    assert_eq!(family_ids(&plan), vec![vec!["a"], vec!["b"]]);
}

#[test]
fn a_unit_naming_a_fix_that_is_not_included_is_refused() {
    let fixes = [fix("a", 1, REPO, &["src/a.ts"])];
    let units = [unit("one", &["a", "z"]), unit("two", &["y"])];
    let forward = plan_units(&fixes, &SharedFiles::new(), &units);
    let swapped = [units[1].clone(), units[0].clone()];

    assert_eq!(forward, Err(PlanError::UnknownFixInUnit(FixId::new("y"))));
    assert_eq!(plan_units(&fixes, &SharedFiles::new(), &swapped), forward);
    assert_eq!(
        forward.unwrap_err().to_string(),
        "The coordinator grouped Fix y, which is not an included Fix"
    );
}

#[test]
fn a_unit_across_repositories_is_refused() {
    let fixes = [
        fix("b", 1, REPO, &["src/a.ts"]),
        fix("a", 2, OTHER_REPO, &["src/a.ts"]),
    ];
    let result = plan_units(&fixes, &SharedFiles::new(), &[unit("one", &["b", "a"])]);

    assert_eq!(
        result,
        Err(PlanError::UnitAcrossRepositories(FixId::new("a")))
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "The coordinator grouped Fix a with a Fix of another repository"
    );
}

#[test]
fn a_unit_with_no_cause_is_refused() {
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts"]),
        fix("b", 2, REPO, &["src/b.ts"]),
    ];
    let result = plan_units(&fixes, &SharedFiles::new(), &[unit("  ", &["b", "a"])]);

    assert_eq!(result, Err(PlanError::UnitWithoutCause(FixId::new("a"))));
    assert_eq!(
        result.unwrap_err().to_string(),
        "The coordinator grouped Fix a without saying why"
    );
}

// ---- Dependency Fixes come grouped by the Fix list (#1609) ----

#[test]
fn the_planner_takes_one_dependency_fix_per_repo_and_upgrade_as_given() {
    // One package advised in two repositories is two Fixes; two upgrades of one repository that
    // edit one lockfile are one pull request, each still its own Fix.
    let fixes = [
        upgrade(
            "lodash-api",
            1,
            REPO,
            "npm",
            &["package.json", "package-lock.json"],
        ),
        upgrade(
            "lodash-web",
            2,
            OTHER_REPO,
            "npm",
            &["package.json", "package-lock.json"],
        ),
        upgrade(
            "axios-api",
            3,
            REPO,
            "npm",
            &["package.json", "package-lock.json"],
        ),
        fix("code", 4, REPO, &["src/a.ts"]),
    ];
    let plan = plan_families(&fixes, &SharedFiles::new()).unwrap();

    assert_eq!(
        family_ids(&plan),
        vec![
            vec!["lodash-api", "axios-api"],
            vec!["lodash-web"],
            vec!["code"]
        ]
    );
}

// ---- Fixes whose files are all shared (PO ruling 2 of 2026-12-07) ----

#[test]
fn a_fix_whose_files_are_all_shared_goes_to_the_coordinator() {
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts", "CHANGELOG.md"]),
        fix("b", 2, REPO, &["src/b.ts"]),
        fix("notes", 3, REPO, &["./CHANGELOG.md"]),
    ];
    let plan = plan_families(&fixes, &changelog()).unwrap();

    // Without the ruling, `notes` comes latest and would own the file with nothing of its own.
    assert_eq!(family_ids(&plan), vec![vec!["b"], vec!["a"]]);
    assert_eq!(plan.families[1].owns, vec!["CHANGELOG.md"]);
    assert_eq!(plan.shared_files[0].touched_by, vec![FixId::new("a")]);
    assert_eq!(
        plan.for_coordinator,
        vec![ForCoordinator {
            repository: REPO.to_string(),
            fixes: vec![FixId::new("notes")],
            shared_files: vec!["CHANGELOG.md".to_string()],
        }]
    );
}

#[test]
fn the_coordinator_places_a_fix_whose_files_are_all_shared() {
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts"]),
        fix("b", 2, REPO, &["src/b.ts"]),
        fix("notes", 3, REPO, &["CHANGELOG.md"]),
    ];
    let units = [unit("the notes describe a", &["a", "notes"])];
    let plan = plan_units(&fixes, &changelog(), &units).unwrap();

    assert_eq!(family_ids(&plan), vec![vec!["b"], vec!["a", "notes"]]);
    assert_eq!(plan.families[1].writes, vec!["CHANGELOG.md", "src/a.ts"]);
    assert!(plan.for_coordinator.is_empty());
}

#[test]
fn upgrades_that_touch_only_shared_files_go_to_the_coordinator_together() {
    let shared = SharedFiles::new().with(REPO, "package.json");
    let fixes = [
        upgrade("x", 2, REPO, "npm", &["package.json"]),
        upgrade("y", 1, REPO, "npm", &[]),
    ];
    let plan = plan_families(&fixes, &shared).unwrap();

    assert!(plan.families.is_empty());
    assert!(plan.shared_files.is_empty(), "no Family, so no owner");
    assert_eq!(
        plan.for_coordinator,
        vec![ForCoordinator {
            repository: REPO.to_string(),
            fixes: vec![FixId::new("y"), FixId::new("x")],
            shared_files: vec!["package.json".to_string()],
        }]
    );
}

#[test]
fn a_plan_saved_before_the_coordinator_list_still_reads() {
    let plan: FamilyPlan = serde_json::from_str(r#"{"families":[],"shared_files":[]}"#).unwrap();
    assert_eq!(plan, FamilyPlan::default());
}

// ---- Absolute paths ----

#[test]
fn an_absolute_path_is_refused_not_re_rooted() {
    for path in [
        "/etc/x",
        "\\etc\\x",
        "C:\\x",
        "c:/x",
        "C:x",
        " /src/a.ts",
        "\\\\host\\x",
    ] {
        let result = plan_families(
            &[
                fix("b", 1, REPO, &["src/b.ts"]),
                fix("a", 2, REPO, &["src/a.ts", path]),
            ],
            &SharedFiles::new(),
        );
        assert_eq!(
            result,
            Err(PlanError::PathOutsideRepository(FixId::new("a"))),
            "{path}"
        );
        let shared = SharedFiles::new().with(REPO, path);
        assert!(
            matches!(
                plan_families(&[fix("b", 1, REPO, &["src/b.ts"])], &shared),
                Err(PlanError::SharedFileOutsideRepository { .. })
            ),
            "{path}"
        );
    }
}

#[test]
fn a_colon_later_in_a_name_is_not_a_drive() {
    assert_eq!(
        normalize_path("src/a:b.ts"),
        Ok(Some("src/a:b.ts".to_string()))
    );
    assert_eq!(normalize_path("ab:c"), Ok(Some("ab:c".to_string())));
    assert_eq!(normalize_path("1:c"), Ok(Some("1:c".to_string())));
}

// ---- The write scope ----

#[test]
fn a_family_writes_its_own_files_and_nothing_else() {
    let fixes = [
        fix("a", 1, REPO, &["src/a.ts", "CHANGELOG.md"]),
        fix("b", 2, REPO, &["src/b.ts", "CHANGELOG.md"]),
    ];
    let plan = plan_families(&fixes, &changelog()).unwrap();
    let (first, owner) = (&plan.families[0], &plan.families[1]);

    assert_eq!(first.check_write("./src/a.ts"), Ok("src/a.ts".to_string()));
    assert_eq!(
        owner.check_write("CHANGELOG.md"),
        Ok("CHANGELOG.md".to_string())
    );
    for path in [
        "src/b.ts",
        "CHANGELOG.md",
        "src/A.ts",
        "src",
        "src/a.ts/x",
        "",
    ] {
        assert_eq!(
            first.check_write(path),
            Err(WriteRefused {
                family: FamilyId::at(1),
                path: path.to_string(),
            }),
            "{path}"
        );
    }
}

#[test]
fn a_write_that_leaves_the_repository_is_refused() {
    let plan = plan_families(&[fix("a", 1, REPO, &["src/a.ts"])], &SharedFiles::new()).unwrap();
    for path in ["../src/a.ts", "/src/a.ts", "C:/src/a.ts"] {
        assert!(plan.families[0].check_write(path).is_err(), "{path}");
    }
}

#[test]
fn a_refused_write_reads_as_the_family_row_shows_it() {
    let plan = plan_families(&[fix("a", 1, REPO, &["src/a.ts"])], &SharedFiles::new()).unwrap();
    assert_eq!(
        plan.families[0]
            .check_write("lib/../src/b.ts")
            .unwrap_err()
            .to_string(),
        "Write refused outside this Family's files: src/b.ts. Sent back to the coordinator to \
         re-plan."
    );
}

// ---- What an owner carries (PO rulings 1 and 3 of 2026-12-07) ----

/// F-1 (`d`) touches no shared file; F-2 (`a`) and F-3 (`b`) have entries in F-4's changelog.
fn carrying_plan() -> FamilyPlan {
    let plan = plan_families(
        &[
            fix("a", 2, REPO, &["src/a.ts", "CHANGELOG.md"]),
            fix("b", 3, REPO, &["src/b.ts", "CHANGELOG.md"]),
            fix("c", 4, REPO, &["src/c.ts", "CHANGELOG.md"]),
            fix("d", 1, REPO, &["src/d.ts"]),
        ],
        &changelog(),
    )
    .unwrap();
    assert_eq!(
        family_ids(&plan),
        vec![vec!["d"], vec!["a"], vec!["b"], vec!["c"]]
    );
    plan
}

#[test]
fn an_owner_names_the_families_it_carries() {
    let plan = carrying_plan();

    assert_eq!(
        plan.carried_by(&FamilyId::at(4)),
        vec![FamilyId::at(2), FamilyId::at(3)]
    );
    assert_eq!(
        plan.carries_line(&FamilyId::at(4)).as_deref(),
        Some("Carries shared files for: F-2, F-3")
    );
    for other in 1..=3 {
        assert_eq!(plan.carries_line(&FamilyId::at(other)), None);
    }
}

#[test]
fn an_owner_of_only_its_own_entries_carries_nothing() {
    let plan = plan_families(
        &[fix("a", 1, REPO, &["src/a.ts", "CHANGELOG.md"])],
        &changelog(),
    )
    .unwrap();
    assert!(plan.families[0].is_owner());
    assert_eq!(plan.carries_line(&FamilyId::at(1)), None);
}

#[test]
fn an_owner_is_not_delivered_while_a_family_it_carries_stays_behind() {
    let plan = carrying_plan();
    let owner = FamilyId::at(4);
    let mut standing: BTreeMap<FamilyId, DeliveryStanding> = (1..=4)
        .map(|n| (FamilyId::at(n), DeliveryStanding::Approved))
        .collect();
    assert_eq!(plan.carried_refusals(&owner, &standing), vec![]);

    // A Family it does not carry never stops it, nor does its own standing.
    standing.insert(FamilyId::at(1), DeliveryStanding::HeldBack);
    standing.insert(owner.clone(), DeliveryStanding::NotApproved);
    assert_eq!(plan.carried_refusals(&owner, &standing), vec![]);

    standing.insert(FamilyId::at(2), DeliveryStanding::HeldBack);
    standing.insert(FamilyId::at(3), DeliveryStanding::NotApproved);
    let refusals = plan.carried_refusals(&owner, &standing);
    assert_eq!(
        refusals.iter().map(ToString::to_string).collect::<Vec<_>>(),
        vec![
            "Not delivered: this pull request carries changes for F-2, which is held back.",
            "Not delivered: this pull request carries changes for F-3, which is not approved yet.",
        ]
    );
    assert_eq!(refusals[0].carried, FamilyId::at(2), "Show jumps to it");

    // The carried Families themselves may go out without their owner.
    assert_eq!(plan.carried_refusals(&FamilyId::at(2), &standing), vec![]);
}

#[test]
fn a_family_with_no_known_standing_counts_as_not_approved() {
    let plan = carrying_plan();
    let refusals = plan.carried_refusals(&FamilyId::at(4), &BTreeMap::new());
    assert_eq!(refusals.len(), 2);
    assert!(refusals.iter().all(|r| !r.held_back));
}
