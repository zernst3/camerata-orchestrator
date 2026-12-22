//! The saved inspections one project owns, newest first and bounded (#1557).

use super::*;

/// What decides which project owns a saved run ([`ownership`]), read without the rest of
/// `run.json` (#1557): a listing reads this much of every run in the store and the whole record
/// only of the runs it shows.
#[derive(Deserialize)]
struct OwnerHead {
    schema: u32,
    run_id: String,
    #[serde(default)]
    origin: RunOrigin,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    repos: Vec<RepoHead>,
}

/// The name and folder of one repository a run inspected, from the head of its record.
#[derive(Deserialize)]
struct RepoHead {
    name: String,
    dir: String,
}

impl OwnerHead {
    /// The facts [`ownership::RunOwnership::owner_of`] decides on.
    fn facts(&self) -> ownership::RunFacts<'_> {
        ownership::RunFacts {
            run_id: &self.run_id,
            origin: self.origin,
            project_id: self.project_id.as_deref(),
            repos: self
                .repos
                .iter()
                .map(|r| ownership::RunRepo {
                    name: &r.name,
                    dir: &r.dir,
                })
                .collect(),
        }
    }
}

/// One project's saved inspections, as `GET /api/inspections` lists them (#1557).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProjectInspections {
    /// The newest `limit` of them, newest first.
    pub inspections: Vec<InspectionSummary>,
    /// How many the project owns in all.
    pub total: usize,
}

/// The saved inspections under `root` that the project `project_id` owns, newest first, by the
/// one ownership rule ([`ownership::RunOwnership::owner_of`]): the runs that record its id AND
/// inspected only its repositories, and the runs its inspections imported. A run that records no
/// project and was never imported, a run that records the project's id over a repository the
/// project does not hold (a leftover test run: project ids repeat across data folders, the run
/// store does not) and a repeatability pass (#907) belong to no project: they are listed with
/// the runs outside every project, never here.
///
/// Every run's ownership is read from the head of its record ([`OwnerHead`]); only the newest
/// `limit` owned runs are read whole and summed up, so the cost of the store's other runs is one
/// small read each. Runs that cannot be read (another layout version) are left out and not
/// counted.
pub fn list_project_inspections_in(
    root: &Path,
    owners: &ownership::RunOwnership,
    project_id: &str,
    limit: usize,
) -> ProjectInspections {
    let Ok(entries) = std::fs::read_dir(root) else {
        return ProjectInspections::default();
    };
    let mut owned: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let dir = e.path();
            let bytes = std::fs::read(dir.join("run.json")).ok()?;
            let head: OwnerHead = serde_json::from_slice(&bytes).ok()?;
            let owns = head.schema == STORE_SCHEMA_VERSION
                && owners
                    .owner_of(&head.facts())
                    .is_some_and(|owner| owner.project_id() == project_id);
            owns.then_some((head.run_id, dir))
        })
        .collect();
    owned.sort_by(|a, b| b.0.cmp(&a.0));
    let total = owned.len();
    let now = engine_pin::BuildId::current();
    let inspections = owned
        .into_iter()
        .take(limit)
        .filter_map(|(_, dir)| {
            let record = load_record(&dir).ok()?;
            Some(inspection_summary(&dir, &record, &now))
        })
        .collect();
    ProjectInspections { inspections, total }
}
