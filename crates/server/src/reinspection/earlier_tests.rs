use super::*;
use crate::inspections::{InspectionStore, PackageRecord};
use crate::onboard::{AuditedRef, ScanReport};
use crate::reinspection::delivered::DeliveredRows;

const FROM: &str = "1111111111111111111111111111111111111111";
const TO: &str = "2222222222222222222222222222222222222222";

fn entry(id: &str, delivered: bool) -> InspectionEntry {
    let mut report = ScanReport::gated(&["acme/web".to_string()]);
    report.gated = false;
    report.provenance.started_at = "2026-11-02T09:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.rules_fingerprint = "rules-1".to_string();
    report.provenance.audited_refs = vec![AuditedRef {
        repo: "acme/web".to_string(),
        sha: Some(FROM.to_string()),
        ..AuditedRef::default()
    }];
    let mut entry = InspectionEntry::from_report("p", report, InspectionKind::Full);
    entry.id = id.to_string();
    entry.rule_digest = Some("sha256:rules".to_string());
    if delivered {
        entry.package = Some(package("aa"));
        entry.delivered = vec![kept("aa", "2026-11-05T12:00:00Z")];
    }
    entry
}

fn package(hash: &str) -> PackageRecord {
    PackageRecord {
        generated_at: "2026-11-05T12:00:00Z".to_string(),
        zip_sha256: hash.repeat(32),
        manifest_json: serde_json::Value::Null,
    }
}

fn kept(hash: &str, released_at: &str) -> DeliveredRows {
    DeliveredRows {
        package: PackageHash(hash.repeat(32)),
        released_at: released_at.to_string(),
        rows: Vec::new(),
    }
}

fn commits(sha: &str) -> Vec<(String, String)> {
    vec![("Acme/Web".to_string(), sha.to_string())]
}

#[test]
fn the_link_names_the_inspection_the_package_and_both_commits() {
    let link = link(
        &entry("insp-1", true),
        &commits(TO),
        LinkPurpose::AfterFixes,
    )
    .expect("linked");
    assert_eq!(link.inspection, InspectionId("insp-1".to_string()));
    assert_eq!(link.package, PackageHash("aa".repeat(32)));
    assert_eq!(link.inspected_at, "2026-11-02T10:00:00Z");
    assert_eq!(link.released_at, "2026-11-05T12:00:00Z");
    let pair = link.pair("acme/web").expect("a pair");
    assert_eq!((pair.from.as_str(), pair.to.as_str()), (FROM, TO));
    assert_eq!(pair.to.short(), "222222222222");
    assert_eq!(link.rule_digest.as_deref(), Some("sha256:rules"));
    let saved = serde_json::to_string(&link).expect("saves");
    let read: EarlierInspection = serde_json::from_str(&saved).expect("reads back");
    assert_eq!(read, link);
}

#[test]
fn an_inspection_that_cannot_carry_the_link_is_refused_in_one_sentence() {
    let refused = |entry: &InspectionEntry, commits: &[(String, String)], purpose| {
        link(entry, commits, purpose).expect_err("refused")
    };
    let after = LinkPurpose::AfterFixes;
    let not_delivered = refused(&entry("a", false), &commits(TO), after);
    assert_eq!(not_delivered, LinkRefusal::NothingDelivered);
    assert_eq!(
        not_delivered.to_string(),
        "The earlier inspection has no kept copy of what was delivered. Export its package \
         again, then start from it."
    );

    let mut no_rules = entry("a", true);
    no_rules.rule_digest = None;
    assert_eq!(
        refused(&no_rules, &commits(TO), after),
        LinkRefusal::RulesNotKept
    );
    // The monthly inspection runs with today's rules, so it needs no kept ones.
    assert!(link(&no_rules, &commits(TO), LinkPurpose::ChangedCode).is_ok());

    let mut dirty = entry("a", true);
    dirty.repos[0].dirty = true;
    let repo = "acme/web".to_string();
    assert_eq!(
        refused(&dirty, &commits(TO), after),
        LinkRefusal::UncommittedChanges { repo: repo.clone() }
    );
    let mut no_commit = entry("a", true);
    no_commit.repos[0].sha = Some("1111111".to_string());
    assert_eq!(
        refused(&no_commit, &commits(TO), after),
        LinkRefusal::NoCommit { repo: repo.clone() }
    );
    let whole = entry("a", true);
    assert_eq!(
        refused(&whole, &[], after),
        LinkRefusal::RepoMissing { repo }
    );
    assert_eq!(
        refused(&whole, &commits("main"), after),
        LinkRefusal::NotACommit {
            given: "main".to_string()
        }
    );
    let mut more = commits(TO);
    more.push(("acme/new".to_string(), TO.to_string()));
    assert_eq!(
        refused(&whole, &more, after),
        LinkRefusal::RepoAdded {
            repo: "acme/new".to_string()
        }
    );
    let mut undated = entry("a", true);
    undated.report.provenance.started_at.clear();
    undated.report.provenance.finished_at.clear();
    assert_eq!(refused(&undated, &commits(TO), after), LinkRefusal::NoDate);
}

#[test]
fn an_entry_saved_by_the_delta_retest_reads_as_linked_to_its_base() {
    let mut old = entry("insp-2", false);
    old.kind = InspectionKind::DeltaRetest {
        base_inspection_id: "insp-1".to_string(),
        from_sha: FROM.to_string(),
        to_sha: TO.to_string(),
    };
    let saved = serde_json::to_value(&old).expect("saves");
    let read: InspectionEntry = serde_json::from_value(saved).expect("reads back");
    assert_eq!(linked_to(&read), Some(InspectionId("insp-1".to_string())));
    assert_eq!(linked_to(&entry("insp-1", true)), None);

    let mut linked = entry("insp-3", false);
    linked.earlier = Some(
        link(
            &entry("insp-9", true),
            &commits(TO),
            LinkPurpose::ChangedCode,
        )
        .expect("linked"),
    );
    assert_eq!(linked_to(&linked), Some(InspectionId("insp-9".to_string())));
}

#[test]
fn a_first_inspection_is_saved_without_a_word_about_either_record() {
    let saved = serde_json::to_value(entry("insp-1", false)).expect("saves");
    let keys = saved.as_object().expect("an object");
    assert!(!keys.contains_key("earlier"), "{keys:?}");
    assert!(!keys.contains_key("delivered"), "{keys:?}");
    // A file saved before either existed is the same file, so it still opens.
    let read: InspectionEntry = serde_json::from_value(saved).expect("reads back");
    assert!(read.earlier.is_none() && read.delivered.is_empty());
}

#[test]
fn the_default_is_the_newest_inspection_with_a_delivered_package() {
    let entries = [
        entry("insp-1", true),
        entry("insp-2", true),
        entry("insp-3", false),
    ];
    assert_eq!(
        default_earlier(&entries).map(|e| e.id.as_str()),
        Some("insp-2")
    );
    assert!(default_earlier(&entries[2..]).is_none());
}

#[test]
fn the_link_names_the_package_released_last_or_none() {
    let mut entry = entry("insp-1", true);
    // Another package went out, and its rows were not kept.
    entry.earlier_packages = entry.package.replace(package("bb")).into_iter().collect();
    let refused = link(&entry, &commits(TO), LinkPurpose::AfterFixes);
    assert_eq!(refused, Err(LinkRefusal::NothingDelivered));
    assert!(default_earlier(std::slice::from_ref(&entry)).is_none());
    // Kept, and then those of the older one again: the order they were kept in says nothing.
    let older = entry.delivered.remove(0);
    entry.delivered = vec![kept("bb", "2026-11-09T12:00:00Z"), older];
    let named = link(&entry, &commits(TO), LinkPurpose::AfterFixes).expect("linked");
    assert_eq!(named.package, PackageHash("bb".repeat(32)));
    assert_eq!(named.released_at, "2026-11-09T12:00:00Z");
    assert!(default_earlier(std::slice::from_ref(&entry)).is_some());
}

#[test]
fn both_records_outlive_a_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = InspectionStore::at(dir.path().to_path_buf());
    let mut later = entry("", true);
    later.earlier = Some(
        link(
            &entry("insp-0", true),
            &commits(TO),
            LinkPurpose::AfterFixes,
        )
        .expect("linked"),
    );
    let kept = store.append(later).expect("saved");
    let reopened = InspectionStore::at(dir.path().to_path_buf());
    let read = reopened.get("p", &kept.id).expect("the entry");
    assert_eq!(read.earlier, kept.earlier);
    assert_eq!(read.delivered, kept.delivered);
}
