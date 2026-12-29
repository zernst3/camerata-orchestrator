//! The questions about an app and its database. What code read is left out of them, so the reviewer
//! has to read for itself.

use std::ops::RangeInclusive;

use camerata_api_types::app_database::{Difference, What};

use super::super::model_rules;
use super::{in_few_words, name_of};
use crate::two_ends::sheet::Reported;
use crate::two_ends::spelling::{lines_of, signs, Spelling};
use crate::two_ends::RepoCode;

pub type Sheet = crate::two_ends::sheet::Sheet<Question>;

/// One difference as a question.
#[derive(Debug, Clone)]
pub struct Question {
    pub n: u32,
    /// Its place among the differences.
    pub difference: usize,
    /// The name it is about: a table, a column, a function or an argument.
    pub name: String,
    /// The lines of the query in the room.
    pub query: (String, RangeInclusive<usize>),
    /// The lines of the schema file that say something about it.
    pub schema: Option<(String, RangeInclusive<usize>)>,
    /// Set when the schema has the name in another spelling.
    pub spelling: Option<Spelling>,
    /// The reported problems it was offered.
    pub offered: Vec<u32>,
}

impl Sheet {
    /// The questions for the differences at `these` places. `schema_files` are the files
    /// of the room that describe the databases.
    pub fn about(
        these: &[usize],
        differences: &[Difference],
        code: &[RepoCode],
        schema_files: &[String],
        known: &[Reported],
    ) -> Self {
        let mut sheet = Sheet::default();
        sheet.line("# Where an app and its database may not agree");
        sheet.line("");
        sheet.line("The schema files:");
        for files in in_few_words(schema_files) {
            sheet.line(&format!("- {files}"));
        }
        for (n, at) in (1u32..).zip(these) {
            let d = &differences[*at];
            if let Some(app) = code.iter().find(|c| c.repo == d.repo) {
                sheet.question(n, *at, d, app, code, known);
            }
        }
        sheet
    }

    fn question(
        &mut self,
        n: u32,
        at: usize,
        d: &Difference,
        app: &RepoCode,
        code: &[RepoCode],
        known: &[Reported],
    ) {
        let name = name_of(d);
        let of = &d.of;
        self.line("");
        self.line(&format!("## Question {n}"));
        self.line("");
        let rule = model_rules::rule(d).map(|rule| (rule, of.to_string()));
        self.line(&match d.what {
            _ if rule.is_some() => rule.map_or(String::new(), |(rule, of)| {
                model_rules::question(rule, &of, name)
            }),
            What::Table | What::Column if d.by_model => {
                let part = d
                    .name
                    .as_ref()
                    .map_or(String::new(), |c| format!("the column `{c}` of "));
                format!(
                    "Does the database have {part}`{of}`, which this model of the app describes?"
                )
            }
            What::Table => format!("Does the database have the table or view `{of}`?"),
            What::Function => format!("Does the database have the function `{of}`?"),
            What::Column => format!("Does `{of}` have the column `{name}` that this query names?"),
            What::Argument => {
                format!("Does the function `{of}` have the argument `{name}` that this call gives?")
            }
            What::ArgumentLeftOut => format!(
                "The function `{of}` has an argument `{name}`. Does this call give it, or can the \
                 function do without it?"
            ),
            What::ColumnLeftOut => format!(
                "`{of}` has a column `{name}`. Does this new row give it, or can the row do \
                 without it?"
            ),
        });
        if d.not_in_types {
            self.line(
                "The types that a tool wrote from the live database do not have the name either.",
            );
        }
        self.line("");
        self.line(match d.by_model {
            true => "The model:",
            false => "The query:",
        });
        let query = self.code(app, &d.place);
        self.line("");
        let there = d.schema.as_ref().and_then(|there| {
            let side = code.iter().find(|c| c.repo == there.repo)?;
            self.line("A place in the schema files that is about it:");
            Some(self.code(side, &there.place))
        });
        if there.is_none() {
            self.line("Search the schema files for it: no place is known.");
        }
        let maybe = known.iter().filter(|r| may_be(r, d));
        let offered = self.offer(maybe.collect());
        let spelling = d.other_spelling.as_deref().map(|other| {
            let spelling = Spelling::new(lines_of(app, signs::certain), None);
            self.spelling(&[(name, other)], &spelling);
            spelling
        });
        self.questions.push(Question {
            n,
            difference: at,
            name: name.to_string(),
            query,
            schema: there,
            spelling,
            offered,
        });
    }
}

/// Whether the reviewer is asked if `row` is this difference. This only offers a row.
fn may_be(row: &Reported, d: &Difference) -> bool {
    super::super::rows::is_at_its_place(row, d)
        || (d.repo == row.repo && super::super::rows::names_it(row, d))
}
