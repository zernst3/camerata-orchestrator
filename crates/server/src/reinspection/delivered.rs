//! What was delivered, frozen at release (#417).
//!
//! A decision or an edit made after a package went out changes the review, not the package the
//! client holds. [`freeze`] keeps the rows of the package itself: it reads them from the released
//! zip, so a row here is the row of `json/inspection.json` (or of the dependency and ruled-out
//! files beside it), with its delivered severity. The inspection after the fixes gives its
//! statuses to these rows and to nothing else.
//!
//! The copy is tied to the package by its hash ([`DeliveredRows::package`]) and never changed. A
//! second export adds a second copy beside the first
//! ([`crate::inspections::InspectionEntry::delivered`]). An internal export freezes nothing: no
//! client holds it. An inspection exported before this existed has no copy, and can't be the
//! earlier inspection of another one until its package is exported again.
//!
//! The code quoted here is the code the package quotes. It went through the release gate's secret
//! check, and nothing is added from the inspected files.

use std::collections::HashMap;

use camerata_api_types::package_paths::{DEPENDENCIES_JSON, FALSE_POSITIVES_JSON, INSPECTION_JSON};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::earlier::PackageHash;
use crate::onboard::Finding;
use crate::release_gate::{read_zip_entries, ReleasedZip};
use crate::report_export::{finding_key, how_checked, site_id, ReviewedReport};
use crate::review_tree::{place_subject_of, places_of, PlaceRow};

/// The id the package prints for a row (`site_id` of its site key).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RowId(pub String);

/// A severity as delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

impl Severity {
    fn read(word: &str) -> Option<Self> {
        Some(match word {
            "critical" => Self::Critical,
            "high" => Self::High,
            "medium" => Self::Medium,
            "low" => Self::Low,
            "info" => Self::Info,
            _ => return None,
        })
    }

    /// The tier the report counts it under: a problem marked info counts as low
    /// ([`crate::report_export::counts`]).
    #[must_use]
    pub fn counted(self) -> Self {
        if self == Self::Info {
            Self::Low
        } else {
            self
        }
    }

    /// The severities whose status the owner confirms.
    #[must_use]
    pub fn is_major(self) -> bool {
        matches!(self, Self::Critical | Self::High)
    }

    /// The word the reports print.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Info => "info",
        }
    }
}

/// Which list of the package a row came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveredList {
    /// `findings` of `json/inspection.json`.
    Findings,
    /// The dependency file: a vulnerable package.
    Dependencies,
    /// The ruled-out file. Gets no status and is in no count.
    RuledOut,
}

/// Who found a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Producer {
    /// A check that calls no model: it finds the same on the same code every time.
    TokenFree,
    /// The AI review.
    Model,
    /// The reviewer added it.
    Reviewer,
}

/// Why a row stands for a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceRole {
    /// The row's own place.
    Own,
    /// A place a merge put on the row.
    Absorbed,
    /// The place of another source that found the same.
    Collapsed,
}

/// One place a row stands for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveredPlace {
    pub role: PlaceRole,
    pub repo: String,
    pub path: String,
    /// 1-based; 0 for a place with no line.
    pub line: usize,
    pub rule_id: String,
    /// The code the package quotes there; empty when it quotes none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
}

/// What the owner had decided when the package went out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveredDecision {
    /// The decision's name in the package (`Confirmed`, `Ignored`, `TechDebtLater`).
    pub kind: String,
    /// The words the package prints for it.
    pub label: String,
}

impl DeliveredDecision {
    /// The client accepted the risk or planned the fix for later: not fixing it was agreed.
    #[must_use]
    pub fn agreed_not_to_fix(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "Ignored" | "TechDebtLater" | "BaselineAccepted" | "WaivedInline"
        )
    }
}

/// One delivered row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveredRow {
    pub id: RowId,
    /// The row's stable name across runs ([`camerata_api_types::site_key`]).
    pub site_key: String,
    pub list: DeliveredList,
    pub severity: Severity,
    /// `defect`, `deviation`, `convention_observed` and so on, or `unspecified`.
    pub kind: String,
    /// The headline the client read. For showing only, never for matching: the AI writes it.
    pub headline: String,
    pub producer: Producer,
    /// The rules the row also names, beside the rule of each place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_rules: Vec<String>,
    /// Every place the row stands for, its own first.
    pub places: Vec<DeliveredPlace>,
    /// The row that heads this row's place in the package's counts, when another one does. The
    /// package counts the two as one problem, also where it prints no `carried_by`: a row the
    /// client accepted carries nothing on the page, and its place is still counted once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_by: Option<RowId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<DeliveredDecision>,
    /// The engine's own mark on the row when it is not `active` (a baseline, a waiver).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_status: Option<String>,
}

impl DeliveredRow {
    /// Whether the client's list has the row as something to fix. Ruled-out rows, conventions and
    /// rules that could not be completed are not on it.
    #[must_use]
    pub fn is_problem(&self) -> bool {
        self.list != DeliveredList::RuledOut
            && !matches!(
                self.kind.as_str(),
                "convention_observed" | "no_convention" | "not_assessed"
            )
    }

    /// Whether the row holds two ends of an app against each other: its call and its server, or its
    /// code and its database. Either end can change without the other, so what is seen at the
    /// row's own place says nothing about the other one. Known by the rules it names, whoever
    /// wrote it.
    #[must_use]
    pub fn is_about_two_ends(&self) -> bool {
        const RULES: [&str; 2] = [crate::app_server::stage::RULE, crate::app_database::RULE];
        let of_places = self.places.iter().map(|place| &place.rule_id);
        of_places
            .chain(&self.also_rules)
            .any(|named| RULES.iter().any(|rule| named.eq_ignore_ascii_case(rule)))
    }

    /// The row's own place.
    #[must_use]
    pub fn own_place(&self) -> Option<&DeliveredPlace> {
        self.places.first()
    }
}

/// The rows of one delivered package. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveredRows {
    pub package: PackageHash,
    /// When the package was generated (RFC 3339, UTC).
    pub released_at: String,
    /// In the package's order: findings, dependencies, ruled out.
    pub rows: Vec<DeliveredRow>,
}

impl DeliveredRows {
    /// The rows that are one problem each in the package's counts, each with the rows it carries.
    #[must_use]
    pub fn problems(&self) -> Vec<(&DeliveredRow, Vec<&DeliveredRow>)> {
        let rows: Vec<&DeliveredRow> = self.rows.iter().filter(|r| r.is_problem()).collect();
        let mut carried: HashMap<&RowId, Vec<&DeliveredRow>> = HashMap::new();
        for row in &rows {
            if let Some(head) = &row.carried_by {
                carried.entry(head).or_default().push(row);
            }
        }
        let heads: std::collections::HashSet<&RowId> = rows.iter().map(|r| &r.id).collect();
        rows.iter()
            // A row whose head is not among them stands alone, so that it is never lost.
            .filter(|r| r.carried_by.as_ref().is_none_or(|h| !heads.contains(h)))
            .map(|r| (*r, carried.remove(&r.id).unwrap_or_default()))
            .collect()
    }
}

/// Why the rows of a released package could not be kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FreezeError {
    #[error("the released package could not be read: {0}")]
    Package(String),
    #[error("{file} of the released package could not be read: {why}")]
    File { file: &'static str, why: String },
    #[error("row {id} of the released package is not a row of the report")]
    UnknownRow { id: String },
    #[error("the released package is not the one on record")]
    OtherPackage,
    #[error("the released package counts {counted} {what}, and its rows are {kept}")]
    Counts {
        what: &'static str,
        counted: usize,
        kept: usize,
    },
}

/// The rows of `released`, the client package of `reviewed`.
///
/// # Errors
/// [`FreezeError`] when the package can't be read back row by row: nothing is kept then, never a
/// part.
pub fn freeze(
    released: &ReleasedZip,
    package: &crate::inspections::PackageRecord,
    reviewed: &ReviewedReport,
) -> Result<DeliveredRows, FreezeError> {
    if released.package_record().zip_sha256 != package.zip_sha256 {
        return Err(FreezeError::OtherPackage);
    }
    let files = read_zip_entries(&released.bytes).map_err(FreezeError::Package)?;
    let of_id: HashMap<String, &Finding> = reviewed
        .report()
        .findings
        .iter()
        .map(|f| (site_id(&finding_key(f)), f))
        .collect();
    let mut rows = Vec::new();
    let (mut problems, mut advisories) = (0, 0);
    for (file, list) in [
        (INSPECTION_JSON, DeliveredList::Findings),
        (DEPENDENCIES_JSON, DeliveredList::Dependencies),
        (FALSE_POSITIVES_JSON, DeliveredList::RuledOut),
    ] {
        let printed = rows_of(&files, file, list)?;
        let mut kept = Vec::with_capacity(printed.len());
        for row in &printed {
            let id = text(row, "site_id");
            let finding = of_id
                .get(&id)
                .copied()
                .ok_or(FreezeError::UnknownRow { id: id.clone() })?;
            kept.push(delivered_row(row, RowId(id), list, finding, file)?);
        }
        match list {
            DeliveredList::Findings => problems = name_heads(&mut kept, &printed),
            // The package counts each advisory, also two of one package.
            DeliveredList::Dependencies => advisories = kept.len(),
            DeliveredList::RuledOut => {}
        }
        rows.extend(kept);
    }
    same_counts(&files, rows.len(), problems, advisories)?;
    Ok(DeliveredRows {
        package: PackageHash(package.zip_sha256.clone()),
        released_at: package.generated_at.clone(),
        rows,
    })
}

/// Name on each problem row of one file the row that heads its place, by the rule the package
/// counts with ([`places_of`]). How many places there are.
fn name_heads(kept: &mut [DeliveredRow], printed: &[Value]) -> usize {
    struct Placed<'a> {
        row: &'a DeliveredRow,
        place: &'a DeliveredPlace,
        bucket: &'a str,
    }
    impl PlaceRow for Placed<'_> {
        fn place_repo(&self) -> &str {
            &self.place.repo
        }
        fn place_path(&self) -> &str {
            &self.place.path
        }
        fn place_line(&self) -> usize {
            self.place.line
        }
        fn place_rule_id(&self) -> &str {
            &self.place.rule_id
        }
        fn place_subject(&self) -> &str {
            place_subject_of(&self.place.rule_id, self.place.line, &self.place.code)
        }
        fn place_severity(&self) -> &str {
            self.row.severity.word()
        }
        fn place_bucket(&self) -> &str {
            self.bucket
        }
    }
    let heads: HashMap<RowId, RowId>;
    let count;
    {
        let placed: Vec<Placed> = kept
            .iter()
            .zip(printed)
            .filter(|(row, _)| row.is_problem())
            .filter_map(|(row, printed)| {
                Some(Placed {
                    row,
                    place: row.own_place()?,
                    bucket: printed["bucket"].as_str().unwrap_or_default(),
                })
            })
            .collect();
        let places = places_of(&placed);
        count = places.len();
        heads = places
            .iter()
            .flat_map(|place| {
                let head = &place.head.row.id;
                place
                    .members
                    .iter()
                    .filter(move |m| m.row.id != *head)
                    .map(move |m| (m.row.id.clone(), head.clone()))
            })
            .collect();
    }
    for row in kept {
        row.carried_by = heads.get(&row.id).cloned();
    }
    count
}

/// Hold the kept rows to the counts the package prints, so that a package with rows missing is
/// refused and the report after the fixes starts from the client's own numbers: of problems, and
/// apart from them of dependency advisories.
fn same_counts(
    files: &std::collections::BTreeMap<String, Vec<u8>>,
    rows: usize,
    problems: usize,
    advisories: usize,
) -> Result<(), FreezeError> {
    let bad = |why: String| FreezeError::File {
        file: INSPECTION_JSON,
        why,
    };
    let bytes = files.get(INSPECTION_JSON).map_or(&[][..], Vec::as_slice);
    let json: Value = serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))?;
    let number = |at: &str| {
        json.pointer(at)
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| bad(format!("it has no {at}")))
    };
    // A problem beside a ruled-out row has no row of its own, so none can be kept for it.
    let counted = number("/counts/problems/total")?
        .saturating_sub(number("/counts/problems/beside_ruled_out")?);
    for (what, counted, kept) in [
        ("rows", number("/counts/rows/total")?, rows),
        ("problems", counted, problems),
        (
            "dependency advisories",
            number("/counts/rows/dependency")?,
            advisories,
        ),
    ] {
        if counted != kept {
            return Err(FreezeError::Counts {
                what,
                counted,
                kept,
            });
        }
    }
    Ok(())
}

/// The rows of one file of the package.
fn rows_of(
    files: &std::collections::BTreeMap<String, Vec<u8>>,
    file: &'static str,
    list: DeliveredList,
) -> Result<Vec<Value>, FreezeError> {
    let bad = |why: &str| FreezeError::File {
        file,
        why: why.to_string(),
    };
    let bytes = files.get(file).ok_or_else(|| bad("it is missing"))?;
    let mut json: Value = serde_json::from_slice(bytes).map_err(|e| bad(&e.to_string()))?;
    let rows = match list {
        DeliveredList::Findings => json["findings"].take(),
        DeliveredList::Dependencies | DeliveredList::RuledOut => json,
    };
    match rows {
        Value::Array(rows) => Ok(rows),
        _ => Err(bad("it holds no list of rows")),
    }
}

fn text(row: &Value, key: &str) -> String {
    row[key].as_str().unwrap_or_default().to_string()
}

fn some_text(row: &Value, key: &str) -> Option<String> {
    Some(text(row, key)).filter(|t| !t.is_empty())
}

fn delivered_row(
    row: &Value,
    id: RowId,
    list: DeliveredList,
    finding: &Finding,
    file: &'static str,
) -> Result<DeliveredRow, FreezeError> {
    let severity = text(row, "severity");
    let severity = Severity::read(&severity).ok_or_else(|| FreezeError::File {
        file,
        why: format!("row {} has the severity {severity:?}", id.0),
    })?;
    // An empty value says something, an absent one says that the file is damaged. The dependency
    // file has no kind, and leaves out a decision nobody made.
    let needed: &[&str] = match list {
        DeliveredList::Dependencies => &["carried_by"],
        DeliveredList::Findings | DeliveredList::RuledOut => {
            &["carried_by", "kind", "disposition_kind"]
        }
    };
    if let Some(missing) = needed.iter().find(|key| row.get(**key).is_none()) {
        return Err(FreezeError::File {
            file,
            why: format!("row {} has no {missing}", id.0),
        });
    }
    // A dependency row names its package and prints the advisory as its text.
    let (code, headline) = if list == DeliveredList::Dependencies {
        (text(row, "package"), text(row, "advisory"))
    } else {
        (text(row, "snippet"), text(row, "headline"))
    };
    let mut places = vec![DeliveredPlace {
        role: PlaceRole::Own,
        repo: finding.repo.clone(),
        path: finding.path.clone(),
        line: finding.line,
        rule_id: finding.rule_id.clone(),
        code,
    }];
    places.extend(finding.also_locations.iter().map(|at| DeliveredPlace {
        role: PlaceRole::Absorbed,
        repo: at.repo.clone(),
        path: at.path.clone(),
        line: at.line,
        rule_id: at.rule_id.clone(),
        code: at.snippet.clone(),
    }));
    places.extend(finding.flagged_by.iter().map(|by| DeliveredPlace {
        role: PlaceRole::Collapsed,
        repo: finding.repo.clone(),
        path: by.path.clone(),
        line: by.line,
        rule_id: by.rule_id.clone(),
        code: String::new(),
    }));
    let decision = some_text(row, "disposition_kind").map(|kind| DeliveredDecision {
        kind,
        label: text(row, "disposition_label"),
    });
    Ok(DeliveredRow {
        id,
        site_key: finding_key(finding),
        list,
        severity,
        kind: some_text(row, "kind").unwrap_or_else(|| "defect".to_string()),
        headline,
        producer: producer(list, &text(row, "provenance")),
        also_rules: finding.also_matches.clone(),
        places,
        carried_by: None,
        decision: decision.filter(|d| d.kind != "Unresolved"),
        engine_status: some_text(row, "status").filter(|s| s != "active"),
    })
}

/// Who found the row, from the words the package prints (`report_export::how_checked`). Anything
/// not named token-free or added by the reviewer counts as the model's, which asks for more
/// evidence later, never less.
fn producer(list: DeliveredList, printed: &str) -> Producer {
    if list == DeliveredList::Dependencies
        || printed == how_checked::DETERMINISTIC
        || printed.starts_with(how_checked::TOOL_PREFIX)
    {
        Producer::TokenFree
    } else if printed == how_checked::REVIEWER {
        Producer::Reviewer
    } else {
        Producer::Model
    }
}

#[cfg(test)]
#[path = "delivered_tests.rs"]
mod tests;
