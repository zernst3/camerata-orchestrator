//! Tests for the Fix family planner (#668). Made-up Fixes only.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

const REPO: &str = "acme/shop";
const OTHER_REPO: &str = "acme/admin";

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

fn plan(fixes: &[FixInput]) -> FamilyPlan {
    plan_families(fixes, &SharedFiles::new()).expect("a valid input plans")
}

fn ids(fixes: &[FixId]) -> Vec<&str> {
    fixes.iter().map(FixId::as_str).collect()
}

fn family_ids(plan: &FamilyPlan) -> Vec<Vec<&str>> {
    plan.families.iter().map(|f| ids(&f.fixes)).collect()
}

fn texts(family: &Family) -> Vec<String> {
    family.why_joined.iter().map(JoinReason::text).collect()
}

// ---- Same file joins, no shared file separates ----

#[test]
fn two_fixes_in_the_same_file_are_one_family_with_a_reason() {
    let plan = plan(&[
        fix("a", 1, REPO, &["src/cart.ts", "src/a.ts"]),
        fix("b", 2, REPO, &["src/cart.ts"]),
    ]);

    assert_eq!(family_ids(&plan), vec![vec!["a", "b"]]);
    let family = &plan.families[0];
    assert_eq!(family.id.as_str(), "F-1");
    assert_eq!(family.merge_order, 1);
    assert_eq!(family.repository, REPO);
    assert_eq!(family.writes, vec!["src/a.ts", "src/cart.ts"]);
    assert_eq!(texts(family), vec!["both edit src/cart.ts"]);
    assert_eq!(
        family.why_joined,
        vec![JoinReason::SameFile {
            path: "src/cart.ts".to_string(),
            fixes: vec![FixId::new("a"), FixId::new("b")],
        }]
    );
}

#[test]
fn fixes_with_no_shared_file_are_separate_families_in_package_order() {
    let plan = plan(&[
        fix("late", 2, REPO, &["src/a.ts"]),
        fix("early", 1, REPO, &["src/b.ts"]),
    ]);

    assert_eq!(family_ids(&plan), vec![vec!["early"], vec!["late"]]);
    let order: Vec<(&str, usize)> = plan
        .families
        .iter()
        .map(|f| (f.id.as_str(), f.merge_order))
        .collect();
    assert_eq!(order, vec![("F-1", 1), ("F-2", 2)]);
    assert!(plan.families.iter().all(|f| f.why_joined.is_empty()));
    assert_eq!(plan.families[0].writes, vec!["src/b.ts"]);
}

#[test]
fn three_fixes_in_one_file_read_all_three() {
    let plan = plan(&[
        fix("a", 1, REPO, &["src/cart.ts"]),
        fix("b", 2, REPO, &["src/cart.ts"]),
        fix("c", 3, REPO, &["src/cart.ts"]),
    ]);

    assert_eq!(texts(&plan.families[0]), vec!["all 3 edit src/cart.ts"]);
}

#[test]
fn two_spellings_of_one_file_still_join() {
    let plan = plan(&[
        fix("a", 1, REPO, &["./src/cart.ts"]),
        fix("b", 2, REPO, &["src\\cart.ts"]),
    ]);

    assert_eq!(family_ids(&plan), vec![vec!["a", "b"]]);
    assert_eq!(plan.families[0].writes, vec!["src/cart.ts"]);
}

#[test]
fn a_parent_segment_cannot_hide_an_overlap() {
    let shared = SharedFiles::new().with(REPO, "CHANGELOG.md");
    let plan = plan_families(
        &[
            fix("a", 1, REPO, &["src/../CHANGELOG.md", "src/a.ts"]),
            fix("b", 2, REPO, &["CHANGELOG.md", "src/b.ts"]),
            fix("c", 3, REPO, &["lib/../src/x.ts"]),
            fix("d", 4, REPO, &["src/x.ts"]),
        ],
        &shared,
    )
    .unwrap();

    assert_eq!(
        family_ids(&plan),
        vec![vec!["a"], vec!["c", "d"], vec!["b"]]
    );
    assert_eq!(plan.families[0].writes, vec!["src/a.ts"]);
    assert_eq!(plan.families[2].owns, vec!["CHANGELOG.md"]);
}

#[test]
fn normalize_path_resolves_parent_segments_inside_the_repository_only() {
    assert_eq!(
        normalize_path("lib/../src/./a.ts"),
        Ok(Some("src/a.ts".to_string()))
    );
    assert_eq!(
        normalize_path("../a.ts"),
        Err(OutsideRepository("../a.ts".to_string()))
    );
    assert_eq!(
        normalize_path("src/../../a.ts"),
        Err(OutsideRepository("../a.ts".to_string()))
    );
    assert_eq!(
        normalize_path(".."),
        Err(OutsideRepository("..".to_string()))
    );
    assert_eq!(normalize_path("src/.."), Ok(None));
    assert_eq!(normalize_path(" ./ "), Ok(None));
    // A name that only starts with dots stays inside.
    assert_eq!(normalize_path("..a/b.ts"), Ok(Some("..a/b.ts".to_string())));
}

#[test]
fn a_fix_with_no_predicted_file_is_a_family_of_its_own() {
    let plan = plan(&[fix("a", 1, REPO, &[]), fix("b", 2, REPO, &[])]);

    assert_eq!(family_ids(&plan), vec![vec!["a"], vec!["b"]]);
    assert!(plan.families[0].writes.is_empty());
}

// ---- Chains ----

#[test]
fn a_chain_of_shared_files_joins_all_three_in_package_order() {
    let plan = plan(&[
        fix("a", 2, REPO, &["src/a.ts"]),
        fix("b", 3, REPO, &["src/a.ts", "src/b.ts"]),
        fix("c", 1, REPO, &["src/b.ts"]),
        fix("d", 4, REPO, &["src/d.ts"]),
    ]);

    assert_eq!(family_ids(&plan), vec![vec!["c", "a", "b"], vec!["d"]]);
    assert_eq!(
        texts(&plan.families[0]),
        vec!["both edit src/a.ts", "both edit src/b.ts"]
    );
    assert_eq!(
        ids(plan.families[0].why_joined[0].fixes()),
        vec!["a", "b"],
        "a reason lists only the Fixes that touch its file, in package order"
    );
}

// ---- Repositories ----

#[test]
fn the_same_path_in_two_repositories_does_not_join() {
    let plan = plan(&[
        fix("shop", 1, REPO, &["src/cart.ts"]),
        fix("admin", 2, OTHER_REPO, &["src/cart.ts"]),
    ]);

    assert_eq!(family_ids(&plan), vec![vec!["shop"], vec!["admin"]]);
    assert_eq!(plan.families[0].repository, REPO);
    assert_eq!(plan.families[1].repository, OTHER_REPO);
}

// ---- Shared files ----

#[test]
fn a_shared_file_has_one_owner_last_in_merge_order_and_joins_nothing() {
    let shared = SharedFiles::new().with(REPO, "CHANGELOG.md");
    let plan = plan_families(
        &[
            fix("a", 1, REPO, &["src/a.ts", "CHANGELOG.md"]),
            fix("b", 2, REPO, &["src/b.ts", "CHANGELOG.md"]),
            fix("c", 3, REPO, &["src/c.ts", "CHANGELOG.md"]),
            fix("d", 4, REPO, &["src/d.ts"]),
        ],
        &shared,
    )
    .unwrap();

    // Not a join reason: four Families.
    assert_eq!(
        family_ids(&plan),
        vec![vec!["a"], vec!["b"], vec!["d"], vec!["c"]],
        "the owner (the latest in package order) comes last"
    );
    let owners: Vec<&Family> = plan.families.iter().filter(|f| f.is_owner()).collect();
    assert_eq!(owners.len(), 1);
    let owner = owners[0];
    assert_eq!(owner.id.as_str(), "F-4");
    assert_eq!(owner.owns, vec!["CHANGELOG.md"]);
    assert_eq!(owner.writes, vec!["CHANGELOG.md", "src/c.ts"]);
    for other in plan.families.iter().filter(|f| !f.is_owner()) {
        assert!(!other.writes.contains(&"CHANGELOG.md".to_string()));
        assert!(other.why_joined.is_empty());
    }
    assert_eq!(
        plan.shared_files,
        vec![SharedFileOwner {
            repository: REPO.to_string(),
            path: "CHANGELOG.md".to_string(),
            owner: FamilyId::at(4),
            touched_by: vec![FixId::new("a"), FixId::new("b"), FixId::new("c")],
        }]
    );
}

#[test]
fn every_owner_comes_after_every_other_family() {
    let shared = SharedFiles::new()
        .with(REPO, "CHANGELOG.md")
        .with(REPO, "src/index.ts");
    let plan = plan_families(
        &[
            fix("a", 1, REPO, &["src/a.ts", "CHANGELOG.md"]),
            fix("b", 2, REPO, &["src/b.ts", "CHANGELOG.md"]),
            fix("c", 3, REPO, &["src/c.ts", "src/index.ts"]),
            fix("d", 4, REPO, &["src/d.ts", "src/index.ts"]),
            fix("e", 5, REPO, &["src/e.ts"]),
        ],
        &shared,
    )
    .unwrap();

    assert_eq!(
        family_ids(&plan),
        vec![vec!["a"], vec!["c"], vec!["e"], vec!["b"], vec!["d"]]
    );
    let flags: Vec<bool> = plan.families.iter().map(Family::is_owner).collect();
    assert_eq!(flags, vec![false, false, false, true, true]);
    let owners: Vec<(&str, &str)> = plan
        .shared_files
        .iter()
        .map(|s| (s.path.as_str(), s.owner.as_str()))
        .collect();
    assert_eq!(
        owners,
        vec![("CHANGELOG.md", "F-4"), ("src/index.ts", "F-5")]
    );
}

#[test]
fn a_joined_family_owns_a_shared_file_any_of_its_fixes_touch() {
    let shared = SharedFiles::new().with(REPO, "CHANGELOG.md");
    let plan = plan_families(
        &[
            fix("a", 1, REPO, &["src/cart.ts", "CHANGELOG.md"]),
            fix("b", 2, REPO, &["src/cart.ts"]),
            fix("c", 3, REPO, &["src/c.ts"]),
        ],
        &shared,
    )
    .unwrap();

    assert_eq!(family_ids(&plan), vec![vec!["c"], vec!["a", "b"]]);
    assert_eq!(plan.families[1].owns, vec!["CHANGELOG.md"]);
    assert_eq!(
        texts(&plan.families[1]),
        vec!["both edit src/cart.ts"],
        "the shared file is not a reason"
    );
}

#[test]
fn a_shared_file_of_one_repository_is_an_ordinary_file_in_another() {
    let shared = SharedFiles::new().with(REPO, "CHANGELOG.md");
    let plan = plan_families(
        &[
            fix("x", 1, OTHER_REPO, &["CHANGELOG.md"]),
            fix("y", 2, OTHER_REPO, &["CHANGELOG.md"]),
        ],
        &shared,
    )
    .unwrap();

    assert_eq!(family_ids(&plan), vec![vec!["x", "y"]]);
    assert!(plan.shared_files.is_empty());
    assert_eq!(texts(&plan.families[0]), vec!["both edit CHANGELOG.md"]);
}

#[test]
fn a_shared_file_no_fix_touches_has_no_owner() {
    let shared = SharedFiles::new().with(REPO, "CHANGELOG.md");
    let plan = plan_families(&[fix("a", 1, REPO, &["src/a.ts"])], &shared).unwrap();

    assert!(plan.shared_files.is_empty());
    assert!(!plan.families[0].is_owner());
}

// ---- Dependency upgrades ----

#[test]
fn upgrades_of_one_package_manager_in_one_repository_join() {
    let plan = plan(&[
        upgrade("lodash", 1, REPO, "npm", &["package.json"]),
        upgrade("react", 2, REPO, "NPM", &["web/package.json"]),
        fix("other", 3, REPO, &["src/a.ts"]),
    ]);

    assert_eq!(
        family_ids(&plan),
        vec![vec!["lodash", "react"], vec!["other"]]
    );
    assert_eq!(
        texts(&plan.families[0]),
        vec!["both upgrade npm dependencies (one lockfile)"]
    );
}

#[test]
fn upgrades_of_different_package_managers_or_repositories_do_not_join() {
    let plan = plan(&[
        upgrade("lodash", 1, REPO, "npm", &["package.json"]),
        upgrade("serde", 2, REPO, "cargo", &["Cargo.toml"]),
        upgrade("left-pad", 3, OTHER_REPO, "npm", &["package.json"]),
    ]);

    assert_eq!(
        family_ids(&plan),
        vec![vec!["lodash"], vec!["serde"], vec!["left-pad"]]
    );
}

#[test]
fn an_upgrade_and_a_code_fix_in_one_file_join_on_the_file() {
    let plan = plan(&[
        upgrade("lodash", 1, REPO, "npm", &["package.json"]),
        fix("scripts", 2, REPO, &["package.json"]),
    ]);

    assert_eq!(family_ids(&plan), vec![vec!["lodash", "scripts"]]);
    assert_eq!(texts(&plan.families[0]), vec!["both edit package.json"]);
}

#[test]
fn input_read_from_json_is_cleaned_up_like_input_built_in_code() {
    let fixes: Vec<FixInput> = serde_json::from_str(
        r#"[
            {"id": "a", "package_order": 1, "repository": "acme/shop",
             "files": ["src/a.ts", "CHANGELOG.md"], "upgrade": " NPM"},
            {"id": "b", "package_order": 2, "repository": "acme/shop",
             "files": ["src/b.ts", "CHANGELOG.md"], "upgrade": "npm"},
            {"id": "c", "package_order": 3, "repository": "acme/shop",
             "files": ["src/c.ts", "CHANGELOG.md"], "upgrade": null}
        ]"#,
    )
    .unwrap();
    let shared: SharedFiles =
        serde_json::from_str(r#"{"by_repository": {"acme/shop": ["./CHANGELOG.md"]}}"#).unwrap();

    assert_eq!(shared, SharedFiles::new().with(REPO, "CHANGELOG.md"));
    let plan = plan_families(&fixes, &shared).unwrap();
    assert_eq!(family_ids(&plan), vec![vec!["a", "b"], vec!["c"]]);
    assert_eq!(
        texts(&plan.families[0]),
        vec!["both upgrade npm dependencies (one lockfile)"]
    );
    assert_eq!(plan.families[1].owns, vec!["CHANGELOG.md"]);
    assert_eq!(
        serde_json::to_value(PackageManager::new(" NPM")).unwrap(),
        serde_json::json!("npm")
    );
}

// ---- Errors ----

#[test]
fn a_fix_given_twice_is_refused() {
    let result = plan_families(
        &[
            fix("a", 1, REPO, &["src/a.ts"]),
            fix("a", 2, REPO, &["src/b.ts"]),
        ],
        &SharedFiles::new(),
    );

    assert_eq!(result, Err(PlanError::DuplicateFix(FixId::new("a"))));
}

#[test]
fn the_duplicate_named_does_not_depend_on_the_input_order() {
    let a = fix("a", 1, REPO, &[]);
    let b = fix("b", 2, REPO, &[]);
    let shared = SharedFiles::new();
    let forward = plan_families(&[a.clone(), b.clone(), a.clone(), b.clone()], &shared);
    let backward = plan_families(&[b.clone(), a.clone(), b, a], &shared);

    assert_eq!(forward, Err(PlanError::DuplicateFix(FixId::new("a"))));
    assert_eq!(backward, forward);
}

#[test]
fn an_upgrade_with_a_blank_package_manager_is_refused() {
    let result = plan_families(
        &[
            upgrade("b", 1, REPO, "  ", &["package.json"]),
            upgrade("a", 2, REPO, "", &["Cargo.toml"]),
        ],
        &SharedFiles::new(),
    );

    assert_eq!(result, Err(PlanError::BlankPackageManager(FixId::new("a"))));
}

#[test]
fn a_fix_with_a_path_that_leaves_the_repository_is_refused() {
    // `../other/src/a.ts` could name a file of another repository of the same engagement, the
    // one way a Family would reach across repositories, so it never enters a write scope.
    for path in [
        "../other/src/a.ts",
        "src/../../a.ts",
        "..",
        "./../a.ts",
        "..\\a.ts",
    ] {
        let result = plan_families(
            &[
                fix("a", 1, REPO, &["src/a.ts", path]),
                fix("b", 2, REPO, &["src/b.ts"]),
            ],
            &SharedFiles::new(),
        );
        assert_eq!(
            result,
            Err(PlanError::PathOutsideRepository(FixId::new("a"))),
            "{path}"
        );
    }
    assert_eq!(
        PlanError::PathOutsideRepository(FixId::new("a")).to_string(),
        "Fix a names a file outside its repository"
    );
}

#[test]
fn the_fix_named_for_a_path_outside_does_not_depend_on_the_input_order() {
    let a = fix("a", 2, REPO, &["../a.ts"]);
    let b = fix("b", 1, REPO, &["../b.ts"]);
    let c = fix("c", 3, REPO, &["src/c.ts"]);
    let shared = SharedFiles::new();
    let forward = plan_families(&[a.clone(), b.clone(), c.clone()], &shared);
    let backward = plan_families(&[c.clone(), b.clone(), a.clone()], &shared);
    let middle = plan_families(&[b, c, a], &shared);

    assert_eq!(
        forward,
        Err(PlanError::PathOutsideRepository(FixId::new("a")))
    );
    assert_eq!(backward, forward);
    assert_eq!(middle, forward);
}

#[test]
fn a_shared_file_that_leaves_the_repository_is_refused() {
    let shared = SharedFiles::new()
        .with(REPO, "CHANGELOG.md")
        .with(REPO, "../CHANGELOG.md");
    let result = plan_families(&[fix("a", 1, REPO, &["src/a.ts"])], &shared);

    assert_eq!(
        result,
        Err(PlanError::SharedFileOutsideRepository {
            repository: REPO.to_string(),
            path: "../CHANGELOG.md".to_string(),
        })
    );
    assert_eq!(
        result.unwrap_err().to_string(),
        "The shared file ../CHANGELOG.md of acme/shop is outside its repository"
    );
}

#[test]
fn a_shared_file_that_leaves_the_repository_is_refused_when_read_from_json() {
    let shared: SharedFiles =
        serde_json::from_str(r#"{"by_repository":{"acme/shop":["src/../../x.md"]}}"#).unwrap();
    let result = plan_families(&[fix("a", 1, REPO, &["src/a.ts"])], &shared);

    assert_eq!(
        result,
        Err(PlanError::SharedFileOutsideRepository {
            repository: REPO.to_string(),
            path: "../x.md".to_string(),
        })
    );
}

// ---- Determinism and the sweep ----

/// A small deterministic generator, so the sweep needs no new dependency.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

const REPOS: [&str; 2] = [REPO, OTHER_REPO];
const FILES: [&str; 8] = [
    "src/a.ts",
    "src/b.ts",
    "src/c.ts",
    "src/d.ts",
    "src/e.ts",
    "CHANGELOG.md",
    "src/index.ts",
    "package.json",
];
const MANAGERS: [&str; 2] = ["npm", "cargo"];

fn shared_set() -> SharedFiles {
    SharedFiles::new()
        .with(REPO, "CHANGELOG.md")
        .with(REPO, "src/index.ts")
        .with(OTHER_REPO, "CHANGELOG.md")
}

fn generate(rng: &mut Lcg) -> Vec<FixInput> {
    let count = 1 + rng.below(12);
    (0..count)
        .map(|i| {
            let repo = REPOS[rng.below(REPOS.len())];
            let files: Vec<&str> = (0..rng.below(4))
                .map(|_| FILES[rng.below(FILES.len())])
                .collect();
            let order = rng.below(20) as u32;
            let id = format!("fix-{i:02}");
            if rng.below(4) == 0 {
                upgrade(
                    &id,
                    order,
                    repo,
                    MANAGERS[rng.below(MANAGERS.len())],
                    &files,
                )
            } else {
                fix(&id, order, repo, &files)
            }
        })
        .collect()
}

#[test]
fn the_order_of_the_input_does_not_change_the_plan() {
    let fixes = vec![
        fix("a", 1, REPO, &["src/a.ts", "CHANGELOG.md"]),
        fix("b", 2, REPO, &["src/a.ts", "src/b.ts"]),
        fix("c", 3, REPO, &["src/b.ts"]),
        fix("d", 3, OTHER_REPO, &["src/b.ts", "CHANGELOG.md"]),
        upgrade("e", 4, REPO, "npm", &["package.json"]),
        upgrade("f", 5, REPO, "npm", &[]),
        fix("g", 6, REPO, &["src/g.ts", "CHANGELOG.md"]),
        fix("h", 7, REPO, &["src/h.ts"]),
    ];
    let shared = shared_set();
    let expected = plan_families(&fixes, &shared).unwrap();
    assert_eq!(
        family_ids(&expected),
        vec![
            vec!["a", "b", "c"],
            vec!["e", "f"],
            vec!["h"],
            vec!["d"],
            vec!["g"]
        ],
        "a plan worth comparing: joins, a lockfile, two repositories and two owners"
    );

    let mut rng = Lcg(668);
    for _ in 0..50 {
        let mut shuffled = fixes.clone();
        rng.shuffle(&mut shuffled);
        for input in &mut shuffled {
            input.files.reverse();
        }
        assert_eq!(plan_families(&shuffled, &shared).unwrap(), expected);
    }
}

/// Whether the reasons of a Family connect all of its Fixes, so it is joined only through them.
fn joined_only_through_reasons(family: &Family) -> bool {
    let mut reached: BTreeSet<&FixId> = family.fixes.iter().take(1).collect();
    loop {
        let before = reached.len();
        for reason in &family.why_joined {
            if reason.fixes().iter().any(|id| reached.contains(id)) {
                reached.extend(reason.fixes());
            }
        }
        if reached.len() == before {
            return reached.len() == family.fixes.len();
        }
    }
}

/// Checks every invariant of a plan against its input.
fn assert_plan_holds(fixes: &[FixInput], shared: &SharedFiles, plan: &FamilyPlan) {
    let context = format!("input: {fixes:?}\nplan: {plan:?}");

    // Every included Fix is in exactly one Family, and only included Fixes are.
    let mut seen: BTreeMap<&FixId, usize> = BTreeMap::new();
    for family in &plan.families {
        for id in &family.fixes {
            *seen.entry(id).or_default() += 1;
        }
    }
    assert_eq!(seen.len(), fixes.len(), "{context}");
    for input in fixes {
        assert_eq!(seen.get(&input.id), Some(&1), "{}: {context}", input.id);
    }

    let by_id: BTreeMap<&FixId, &FixInput> = fixes.iter().map(|f| (&f.id, f)).collect();
    let family_of = |id: &FixId| plan.family_of(id).expect("planned").id.clone();

    for (index, family) in plan.families.iter().enumerate() {
        // Ids and merge order are consecutive.
        assert_eq!(family.merge_order, index + 1, "{context}");
        assert_eq!(family.id, FamilyId::at(index + 1), "{context}");
        // Never crosses repositories, Fixes in package order.
        let orders: Vec<(u32, &FixId)> = family
            .fixes
            .iter()
            .map(|id| {
                let input = by_id[id];
                assert_eq!(input.repository, family.repository, "{context}");
                (input.package_order, id)
            })
            .collect();
        let mut sorted = orders.clone();
        sorted.sort();
        assert_eq!(orders, sorted, "{context}");
        // A Family of one Fix has no reason; a joined one has at least one.
        assert_eq!(
            family.fixes.len() > 1,
            !family.why_joined.is_empty(),
            "{context}"
        );
    }

    // Owners come after every non-owner; within each part, by the first Fix.
    let first_key = |family: &Family| {
        let input = by_id[&family.fixes[0]];
        (
            input.package_order,
            input.repository.clone(),
            input.id.clone(),
        )
    };
    let parts: Vec<_> = plan
        .families
        .iter()
        .map(|family| (family.is_owner(), first_key(family)))
        .collect();
    let mut sorted_parts = parts.clone();
    sorted_parts.sort();
    assert_eq!(parts, sorted_parts, "{context}");

    let own_files = |input: &FixInput| -> BTreeSet<String> {
        input
            .files
            .iter()
            .filter_map(|f| normalize_path(f).ok().flatten())
            .filter(|f| !shared.contains(&input.repository, f))
            .collect()
    };
    for family in &plan.families {
        // The write scope is exactly its Fixes' own files plus the shared files it owns.
        let mut expected: BTreeSet<String> = family.owns.iter().cloned().collect();
        for id in &family.fixes {
            expected.extend(own_files(by_id[id]));
        }
        assert_eq!(
            family.writes,
            expected.into_iter().collect::<Vec<_>>(),
            "{context}"
        );

        // Each reason names two or more of its own Fixes, which really share the ground named.
        for reason in &family.why_joined {
            assert!(reason.fixes().len() >= 2, "{context}");
            for id in reason.fixes() {
                assert!(family.fixes.contains(id), "{context}");
                match reason {
                    JoinReason::SameFile { path, .. } => {
                        assert!(own_files(by_id[id]).contains(path), "{context}");
                        assert!(family.writes.contains(path), "{context}");
                    }
                    JoinReason::SameLockfile {
                        package_manager, ..
                    } => {
                        assert_eq!(
                            by_id[id].upgrade.as_ref(),
                            Some(package_manager),
                            "{context}"
                        );
                    }
                }
            }
        }
        assert!(joined_only_through_reasons(family), "{context}");
    }

    // Fixes that touch one non-shared file, or upgrade one package manager, of one repository
    // are in one Family.
    for a in fixes {
        for b in fixes {
            if a.repository != b.repository {
                continue;
            }
            let files_a: BTreeSet<String> = a
                .files
                .iter()
                .filter_map(|f| normalize_path(f).ok().flatten())
                .collect();
            let shares = b
                .files
                .iter()
                .filter_map(|f| normalize_path(f).ok().flatten())
                .any(|f| files_a.contains(&f) && !shared.contains(&a.repository, &f));
            let same_lock = a.upgrade.is_some() && a.upgrade == b.upgrade;
            if shares || same_lock {
                assert_eq!(family_of(&a.id), family_of(&b.id), "{context}");
            }
        }
    }

    // Write scopes of two Families of one repository never overlap.
    for (i, a) in plan.families.iter().enumerate() {
        for b in &plan.families[i + 1..] {
            if a.repository == b.repository {
                assert!(a.writes.iter().all(|w| !b.writes.contains(w)), "{context}");
            }
        }
    }

    // Every touched shared file has exactly one owner, which writes it.
    let mut touched: BTreeSet<(String, String)> = BTreeSet::new();
    for input in fixes {
        for file in input
            .files
            .iter()
            .filter_map(|f| normalize_path(f).ok().flatten())
        {
            if shared.contains(&input.repository, &file) {
                touched.insert((input.repository.clone(), file));
            }
        }
    }
    let listed: Vec<(String, String)> = plan
        .shared_files
        .iter()
        .map(|s| (s.repository.clone(), s.path.clone()))
        .collect();
    assert_eq!(listed, touched.into_iter().collect::<Vec<_>>(), "{context}");
    for owned in &plan.shared_files {
        let holders: Vec<&Family> = plan
            .families
            .iter()
            .filter(|f| f.repository == owned.repository && f.owns.contains(&owned.path))
            .collect();
        assert_eq!(holders.len(), 1, "{context}");
        assert_eq!(holders[0].id, owned.owner, "{context}");
        assert!(holders[0].writes.contains(&owned.path), "{context}");
        // The owner is the touching Family whose first Fix comes latest.
        let latest = owned
            .touched_by
            .iter()
            .map(|id| plan.family_of(id).expect("planned"))
            .max_by_key(|family| first_key(family))
            .expect("touched");
        assert_eq!(latest.id, owned.owner, "{context}");
    }
}

#[test]
fn every_fix_lands_in_exactly_one_family_over_generated_inputs() {
    let shared = shared_set();
    let mut rng = Lcg(409);
    for _ in 0..500 {
        let fixes = generate(&mut rng);
        let plan = plan_families(&fixes, &shared).expect("generated ids are distinct");
        assert_plan_holds(&fixes, &shared, &plan);

        let mut shuffled = fixes.clone();
        rng.shuffle(&mut shuffled);
        assert_eq!(plan_families(&shuffled, &shared).unwrap(), plan);
    }
}
