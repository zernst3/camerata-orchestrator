//! The system map that an inspection draws up (#1674).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use camerata_api_types::system_map::{NotDeterminedReason, PartKind, SystemMap};

use super::{audit_repos, ScanReport};

/// An inspection of `sources` that calls no model.
async fn inspect(sources: &[(String, PathBuf)]) -> ScanReport {
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let (report, _manifest) = audit_repos(
        &crate::credentials::MemoryCredentialStore::new(),
        sources,
        &[],
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        true,
        None,
        crate::llm::BackendResolution::Api,
        None,
        &HashMap::new(),
    )
    .await;
    report
}

fn write(root: &Path, files: &[(&str, &str)]) {
    std::fs::create_dir_all(root.join(".git")).unwrap();
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn name_of<'m>(map: &'m SystemMap, id: &camerata_api_types::system_map::PartId) -> &'m str {
    &map.parts.iter().find(|p| p.id == *id).unwrap().name
}

const CHECKOUT: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{ "dependencies": { "next": "15", "stripe": "17" } }"#,
    ),
    (
        "app/api/checkout/route.ts",
        "import Stripe from 'stripe';\nconst stripe = new Stripe('k');\n\
         export async function POST() {\n  await stripe.paymentIntents.create({});\n}\n",
    ),
    ("prisma/schema.prisma", "model Order {\n  id Int @id\n}\n"),
];

#[tokio::test]
async fn an_inspection_links_the_payment_service_to_the_checkout_address() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), CHECKOUT);
    let sources = vec![("acme/shop".to_string(), dir.path().to_path_buf())];
    let report = inspect(&sources).await;
    let map = report.system_map.as_ref().expect("an inspection has a map");
    let link = map
        .links
        .iter()
        .find(|l| name_of(map, &l.to) == "Stripe")
        .expect("the payment service is linked");
    assert_eq!(name_of(map, &link.from), "POST /api/checkout");
    let place = (link.at.path.as_str(), link.at.line);
    assert_eq!(place, ("app/api/checkout/route.ts", 4));
    // It is data: it adds no finding.
    assert!(report.findings.iter().all(|f| !f.rule_id.contains("MAP")));
    // A schema that the inspection does not read is said, not left out.
    let schema = map.not_determined.iter().find(|n| {
        let path = n.at.as_ref().map(|at| at.path.as_str());
        n.reason == NotDeterminedReason::FileNotRead && path == Some("prisma/schema.prisma")
    });
    assert!(schema.is_some(), "{:?}", map.not_determined);
    // The next run saves the same bytes.
    let again = inspect(&sources).await;
    assert_eq!(
        serde_json::to_string(&again.system_map).unwrap(),
        serde_json::to_string(&report.system_map).unwrap()
    );
}

#[tokio::test]
async fn a_map_of_two_repositories_names_the_one_that_could_not_be_read() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), CHECKOUT);
    let report = inspect(&[
        ("acme/shop".to_string(), dir.path().to_path_buf()),
        ("acme/mail".to_string(), dir.path().join("not-there")),
    ])
    .await;
    let map = report.system_map.expect("an inspection has a map");
    let of = |repo: &str| map.parts.iter().filter(|p| p.repository == repo).count();
    assert!(of("acme/shop") > 0);
    assert_eq!(of("acme/mail"), 0);
    let said = |n: &&_| {
        let n: &camerata_api_types::system_map::NotDetermined = n;
        n.repository == "acme/mail" && n.reason == NotDeterminedReason::FileNotRead
    };
    assert_eq!(map.not_determined.iter().filter(said).count(), 1);
}

#[tokio::test]
async fn an_empty_repository_has_an_empty_map_and_not_none() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("README.md", "# Acme\n")]);
    let report = inspect(&[("acme/shop".to_string(), dir.path().to_path_buf())]).await;
    let map = report.system_map.expect("an inspection has a map");
    assert!(map.parts.is_empty() && map.links.is_empty());
    assert!(!map.parts.iter().any(|p| p.kind == PartKind::Screen));
}
