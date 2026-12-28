//! The path of every file in the client package (the export ZIP), spelled once.
//!
//! The package has a fixed layout that outside tools read, so each path is a public contract:
//! `manifest.json` and `README.txt` at the top level (the manifest describes the whole ZIP, so
//! it cannot sit inside a folder of it), the PDF and the workbook beside them, every JSON file
//! under `json/` and every CSV file under `csv/`.
//!
//! Every crate that names a package file, whether to write it, find it in an archive, check it
//! or mention it in text for a client, names it through this module and never spells the path
//! as a literal (ARCH-SHARED-CONSTANT-1). Two forms exist because prose is written in
//! `concat!`/`format!` string literals, which cannot take a `const`: a `pkg_*!` macro that
//! expands to the literal (usable inside `concat!`), and a `const` of the same value for code.
//! The `const` is always built from the macro, so the two cannot differ. A source-grep test in
//! the server crate (`package_paths_guard`) fails the build if a path is spelled any other way.

/// What the package says of sharing it, in one place for the PDF's first page, the README and the
/// app's help. The client may share it with anybody; who may rely on it is limited.
pub struct Sharing {
    /// Who it was made for, on one line.
    client: String,
    /// Who made it and answers for it to the client alone, on one line.
    made_by: String,
}

impl Sharing {
    /// `client`: the client's name, or an empty text when none is known. `made_by`: the brand, else
    /// the preparer. A name is printed on one line whatever it holds.
    pub fn new(client: &str, made_by: &str) -> Self {
        let one_line = |name: &str| name.split_whitespace().collect::<Vec<_>>().join(" ");
        Self {
            client: one_line(client),
            made_by: one_line(made_by),
        }
    }

    /// On the first page of the PDF, which has said who the report was prepared for.
    pub fn first_page(&self) -> String {
        let whose = if self.client.is_empty() {
            "The company it was made for"
        } else {
            &self.client
        };
        format!("{whose} may share it as it sees fit. {}", self.terms())
    }

    /// In the README, which speaks to the client.
    pub fn readme(&self) -> String {
        format!(
            "You may share this package as you see fit. {}",
            self.terms()
        )
    }

    /// What both say word for word.
    pub fn terms(&self) -> String {
        let client = if self.client.is_empty() {
            "the company it was made for"
        } else {
            &self.client
        };
        format!(
            "It names the exact places of weaknesses, so we suggest sharing it only with people \
             you trust until they are fixed. It was written for {client} alone: {} accepts no \
             responsibility to anybody else who relies on it.",
            self.made_by
        )
    }
}

/// The same for the operator, in the app's help.
pub const SHARING_FOR_THE_OPERATOR: &str =
    "The client may share the package as it sees fit. The package names the exact places of \
     weaknesses, so it suggests sharing it only with people the client trusts until they are \
     fixed. It was written for the client alone: the brand, or else the preparer, accepts no \
     responsibility to anybody else who relies on it.";

/// The name of the top level of the client package (#690): one thing a developer needs to do,
/// covering one or more Fixes, and one ticket in the tickets file. THE ONE PLACE the word is
/// written: the server's vocabulary builds every header, sheet name, sentence and Glossary entry
/// from this macro and [`pkg_tasks_word`], and the export panel names the PDF section from it, so
/// a rename is these two macros and a search of the docs.
#[macro_export]
macro_rules! pkg_task_word {
    () => {
        "Task"
    };
}

/// The plural of [`pkg_task_word`]: also the name of the sheet and of the PDF section.
#[macro_export]
macro_rules! pkg_tasks_word {
    () => {
        "Tasks"
    };
}

/// The folder every JSON file of the package sits in, with its trailing slash.
#[macro_export]
macro_rules! pkg_json_dir {
    () => {
        "json/"
    };
}

/// The folder every CSV file of the package sits in, with its trailing slash.
#[macro_export]
macro_rules! pkg_csv_dir {
    () => {
        "csv/"
    };
}

/// The package index with a checksum for each file. Top level on purpose.
#[macro_export]
macro_rules! pkg_manifest_json {
    () => {
        "manifest.json"
    };
}

/// The plain-text guide to the files. Top level.
#[macro_export]
macro_rules! pkg_readme_txt {
    () => {
        "README.txt"
    };
}

/// The whole inspection in one file: the full nested export (rows, provenance, counts, the
/// grouping tree and the fixes).
#[macro_export]
macro_rules! pkg_inspection_json {
    () => {
        concat!($crate::pkg_json_dir!(), "inspection.json")
    };
}

/// Every decision record the report was reviewed with.
#[macro_export]
macro_rules! pkg_decisions_json {
    () => {
        concat!($crate::pkg_json_dir!(), "decisions.json")
    };
}

/// The name of each workbook table that ships as a CSV and a JSON file. Each is spelled once,
/// here, and every file path and list of tables is built from it.
#[macro_export]
macro_rules! pkg_dataset_all_findings {
    () => {
        "all-findings"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_deviations {
    () => {
        "deviations"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_conventions {
    () => {
        "conventions"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_not_assessed {
    () => {
        "not-assessed"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_dependencies {
    () => {
        "dependencies"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_false_positives {
    () => {
        "false-positives"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_coverage {
    () => {
        "coverage"
    };
}

/// See [`pkg_dataset_all_findings!`].
#[macro_export]
macro_rules! pkg_dataset_rules_applied {
    () => {
        "rules-applied"
    };
}

/// The flat table of every row that was not ruled out, as JSON.
#[macro_export]
macro_rules! pkg_all_findings_json {
    () => {
        concat!(
            $crate::pkg_json_dir!(),
            $crate::pkg_dataset_all_findings!(),
            ".json"
        )
    };
}

/// The same flat table as CSV.
#[macro_export]
macro_rules! pkg_all_findings_csv {
    () => {
        concat!(
            $crate::pkg_csv_dir!(),
            $crate::pkg_dataset_all_findings!(),
            ".csv"
        )
    };
}

/// One ticket for each Task (one thing to do that addresses one or more Fixes), for an
/// issue-tracker importer.
#[macro_export]
macro_rules! pkg_tickets_csv {
    () => {
        concat!($crate::pkg_csv_dir!(), "tickets.csv")
    };
}

/// The file name of the operator's triage log, which is also the last part of its download route.
#[macro_export]
macro_rules! pkg_triage_log_file {
    () => {
        "triage-log.csv"
    };
}

/// The operator's triage log (internal package only).
#[macro_export]
macro_rules! pkg_triage_log_csv {
    () => {
        concat!($crate::pkg_csv_dir!(), $crate::pkg_triage_log_file!())
    };
}

/// See [`pkg_json_dir!`].
pub const JSON_DIR: &str = pkg_json_dir!();
/// See [`pkg_csv_dir!`].
pub const CSV_DIR: &str = pkg_csv_dir!();
/// See [`pkg_manifest_json!`].
pub const MANIFEST_JSON: &str = pkg_manifest_json!();
/// See [`pkg_readme_txt!`].
pub const README_TXT: &str = pkg_readme_txt!();
/// See [`pkg_inspection_json!`].
pub const INSPECTION_JSON: &str = pkg_inspection_json!();
/// See [`pkg_decisions_json!`].
pub const DECISIONS_JSON: &str = pkg_decisions_json!();
/// See [`pkg_all_findings_json!`].
pub const ALL_FINDINGS_JSON: &str = pkg_all_findings_json!();
/// See [`pkg_all_findings_csv!`].
pub const ALL_FINDINGS_CSV: &str = pkg_all_findings_csv!();
/// See [`pkg_tickets_csv!`].
pub const TICKETS_CSV: &str = pkg_tickets_csv!();
/// See [`pkg_triage_log_csv!`].
pub const TRIAGE_LOG_CSV: &str = pkg_triage_log_csv!();

/// The table names, each spelled once (see [`pkg_dataset_all_findings!`]).
pub const DS_ALL_FINDINGS: &str = pkg_dataset_all_findings!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_DEVIATIONS: &str = pkg_dataset_deviations!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_CONVENTIONS: &str = pkg_dataset_conventions!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_NOT_ASSESSED: &str = pkg_dataset_not_assessed!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_DEPENDENCIES: &str = pkg_dataset_dependencies!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_FALSE_POSITIVES: &str = pkg_dataset_false_positives!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_COVERAGE: &str = pkg_dataset_coverage!();
/// See [`DS_ALL_FINDINGS`].
pub const DS_RULES_APPLIED: &str = pkg_dataset_rules_applied!();

/// The eight machine-readable datasets every product package ships, as `csv/{name}.csv` and
/// `json/{name}.json`. The ONE definition: the release gate's dataset-set check and the export
/// tests both read it, so a dataset added here is demanded of every package.
pub const DATASETS: [&str; 8] = [
    DS_ALL_FINDINGS,
    DS_DEVIATIONS,
    DS_CONVENTIONS,
    DS_NOT_ASSESSED,
    DS_DEPENDENCIES,
    DS_FALSE_POSITIVES,
    DS_COVERAGE,
    DS_RULES_APPLIED,
];

/// The file name of the triage log, also the end of its download route.
pub const TRIAGE_LOG_FILE: &str = pkg_triage_log_file!();

/// The JSON file of a table that code names on its own.
pub const DEVIATIONS_JSON: &str = concat!(pkg_json_dir!(), pkg_dataset_deviations!(), ".json");
/// See [`DEVIATIONS_JSON`].
pub const FALSE_POSITIVES_JSON: &str =
    concat!(pkg_json_dir!(), pkg_dataset_false_positives!(), ".json");
/// See [`DEVIATIONS_JSON`].
pub const DEPENDENCIES_JSON: &str = concat!(pkg_json_dir!(), pkg_dataset_dependencies!(), ".json");

/// The name of the PDF report in the package, from the package stem.
pub fn pdf_name(stem: &str) -> String {
    format!("{stem}.pdf")
}

/// The name of the workbook in the package, from the package stem.
pub fn workbook_name(stem: &str) -> String {
    format!("{stem}-findings.xlsx")
}

/// The path of the JSON file for a workbook table (`dataset` is the table's name, such as
/// `deviations`).
pub fn json_path(dataset: &str) -> String {
    format!("{JSON_DIR}{dataset}.json")
}

/// The path of the CSV file for a workbook table.
pub fn csv_path(dataset: &str) -> String {
    format!("{CSV_DIR}{dataset}.csv")
}

/// Every file a package can hold besides the PDF, the workbook and the per-table machine files
/// (`json_path`, `csv_path`), by path, for code that must name them all.
pub const NAMED_FILES: [&str; 5] = [
    INSPECTION_JSON,
    DECISIONS_JSON,
    TICKETS_CSV,
    MANIFEST_JSON,
    README_TXT,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_is_every_json_file_under_json_and_only_the_manifest_and_readme_at_the_top() {
        assert_eq!(INSPECTION_JSON, "json/inspection.json");
        assert_eq!(DECISIONS_JSON, "json/decisions.json");
        assert_eq!(ALL_FINDINGS_JSON, "json/all-findings.json");
        assert_eq!(MANIFEST_JSON, "manifest.json");
        assert_eq!(README_TXT, "README.txt");
        assert_eq!(json_path(DS_COVERAGE), "json/coverage.json");
        assert_eq!(pdf_name("s"), "s.pdf");
        assert_eq!(workbook_name("s"), "s-findings.xlsx");
        assert_eq!(DATASETS.len(), 8);
        assert_eq!(csv_path(DS_COVERAGE), "csv/coverage.csv");
        for file in NAMED_FILES {
            let top_level = !file.contains('/');
            assert_eq!(
                top_level,
                file == MANIFEST_JSON || file == README_TXT,
                "{file}"
            );
        }
    }
}
