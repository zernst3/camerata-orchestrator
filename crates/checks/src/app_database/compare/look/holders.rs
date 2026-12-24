//! Which databases a name that differs only in its spelling is about.

use camerata_api_types::app_database::{DatabaseOf, Name, Schema, What};

use super::{Database, Look};

impl Look<'_> {
    /// The database of the query, or, when the code does not show it, each one that has the thing as
    /// `spelled`.
    pub(in crate::app_database::compare) fn holders(
        &self,
        database: Database<'_>,
        (what, of): (What, &Name),
        spelled: &str,
    ) -> Vec<DatabaseOf> {
        let one = |repo: &str, database: &str| DatabaseOf {
            repo: repo.to_string(),
            database: database.to_string(),
        };
        if let Some((repo, database)) = database {
            return vec![one(repo, database)];
        }
        let holds = self
            .schemas
            .iter()
            .filter(|(_, s)| has(s, what, of, spelled));
        let mut all: Vec<DatabaseOf> = holds.map(|(repo, s)| one(repo, &s.database)).collect();
        all.sort();
        all.dedup();
        all
    }
}

fn has(schema: &Schema, what: What, of: &Name, spelled: &str) -> bool {
    let mut functions = schema.functions.iter();
    match what {
        What::Table => {
            let tables = schema.tables.iter().map(|t| &t.name);
            let mut all = tables.chain(schema.views.iter().map(|v| &v.name));
            all.any(|name| name.name == spelled)
        }
        What::Column | What::ColumnLeftOut => {
            let mut tables = schema.tables.iter().filter(|t| t.name == *of);
            tables.any(|t| t.columns.iter().any(|c| c.name == spelled))
        }
        What::Function => functions.any(|f| f.name.name == spelled),
        What::Argument | What::ArgumentLeftOut => functions.any(|f| {
            let mut names = f.arguments.iter().filter_map(|a| a.name.as_deref());
            f.name == *of && names.any(|name| name == spelled)
        }),
    }
}
