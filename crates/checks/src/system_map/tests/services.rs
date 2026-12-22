//! Which folders are services and which service a part belongs to.

use camerata_api_types::system_map::{PartKind, SystemMap};

use super::super::services::Services;
use super::{gaps, map_of, owned, REPO};

fn services(files: &[(&str, &str)]) -> Vec<String> {
    let map = map_of(files);
    let shown = map.services.iter().map(|s| {
        let at = s.at.as_ref().map_or("-", |a| a.path.as_str());
        format!("{} in '{}' by {at}", s.name, s.root)
    });
    shown.collect()
}

fn owner_of(map: &SystemMap, kind: PartKind, name: &str) -> Option<String> {
    let part = map.parts.iter().find(|p| p.kind == kind && p.name == name);
    let id = part.expect("the part is in the map").service.clone()?;
    let service = map.services.iter().find(|s| s.id == id);
    Some(service.expect("its service is in the map").name.clone())
}

const WORKSPACE: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{ "name": "acme", "workspaces": ["apps/*", "packages/*"], "scripts": { "start": "turbo start" } }"#,
    ),
    (
        "apps/web/package.json",
        r#"{ "name": "web", "dependencies": { "next": "15" } }"#,
    ),
    ("apps/web/app/page.tsx", "import Stripe from 'stripe';"),
    (
        "apps/api/package.json",
        r#"{ "dependencies": { "express": "5" } }"#,
    ),
    (
        "apps/api/src/index.ts",
        "import Stripe from 'stripe';\nimport { Resend } from 'resend';",
    ),
    (
        "apps/api/migrations/001.sql",
        "create table orders (id int);",
    ),
    (
        "packages/db/package.json",
        r#"{ "name": "db", "main": "index.ts" }"#,
    ),
    (
        "packages/db/migrations/001.sql",
        "create table orders (id int);",
    ),
    (
        "worker/requirements.txt",
        "# jobs\nCelery[redis]>=5\nboto3\n",
    ),
    ("worker/tasks.py", "import boto3"),
];

#[test]
fn a_repository_with_several_services_names_the_folders_that_run() {
    assert_eq!(
        services(WORKSPACE),
        [
            "api in 'apps/api' by apps/api/package.json",
            "web in 'apps/web' by apps/web/package.json",
            "worker in 'worker' by worker/requirements.txt",
        ]
    );
}

#[test]
fn a_part_belongs_to_the_service_that_makes_or_alone_uses_it() {
    let map = map_of(WORKSPACE);
    let owner = |kind, name| owner_of(&map, kind, name);
    assert_eq!(owner(PartKind::Screen, "/").as_deref(), Some("web"));
    // Used by the site and the server.
    assert_eq!(owner(PartKind::OutsideService, "Stripe"), None);
    assert_eq!(
        owner(PartKind::OutsideService, "Resend").as_deref(),
        Some("api")
    );
    let aws = owner(PartKind::OutsideService, "Amazon Web Services");
    assert_eq!(aws.as_deref(), Some("worker"));
}

#[test]
fn a_shared_folder_below_a_service_at_the_top_belongs_to_no_service() {
    let map = map_of(&[
        ("package.json", r#"{ "dependencies": { "next": "15" } }"#),
        (
            "api/package.json",
            r#"{ "dependencies": { "express": "5" } }"#,
        ),
        ("shared/package.json", r#"{ "name": "shared" }"#),
        ("shared/pay.ts", "import Stripe from 'stripe';"),
        ("lib/mail.ts", "import { Resend } from 'resend';"),
    ]);
    let owner = |name| owner_of(&map, PartKind::OutsideService, name);
    assert_eq!(owner("Stripe"), None);
    assert_eq!(owner("Resend").as_deref(), Some("shop"));
}

#[test]
fn two_databases_with_a_table_of_one_name_are_two_tables() {
    let map = map_of(WORKSPACE);
    let orders: Vec<_> = map.parts.iter().filter(|p| p.name == "orders").collect();
    assert_eq!(orders.len(), 2);
    // The one in the shared package belongs to no single service.
    assert_eq!(orders.iter().filter(|p| p.service.is_none()).count(), 1);
}

#[test]
fn one_program_owns_every_file_of_the_repository() {
    let map = map_of(&[
        (
            "web/package.json",
            r#"{ "name": "web", "dependencies": { "next": "15" } }"#,
        ),
        (
            "supabase/migrations/001.sql",
            "create table orders (id int);",
        ),
        ("shared/package.json", r#"{ "name": "shared" }"#),
        ("shared/pay.ts", "import Stripe from 'stripe';"),
    ]);
    assert_eq!(map.services.len(), 1);
    assert_eq!(
        owner_of(&map, PartKind::Store, "orders").as_deref(),
        Some("web")
    );
    let stripe = owner_of(&map, PartKind::OutsideService, "Stripe");
    assert_eq!(stripe.as_deref(), Some("web"));
}

#[test]
fn a_repository_that_names_no_program_is_one_service() {
    let library = [("package.json", r#"{ "name": "lib" }"#), ("a.ts", "")];
    assert_eq!(services(&library), ["shop in '' by -"]);
    assert_eq!(services(&[("a.ts", "")]), ["shop in '' by -"]);
    assert_eq!(services(&[]), Vec::<String>::new());
}

#[test]
fn a_dockerfile_or_a_start_script_makes_a_folder_a_program() {
    let found = services(&[
        (
            "bot/package.json",
            r#"{ "scripts": { "start": "node ." } }"#,
        ),
        (
            "etl/pyproject.toml",
            "[project]\nname = \"loader\"\ndependencies = [\"pandas\"]\n",
        ),
        ("etl/Dockerfile", "FROM python"),
        ("docs/Dockerfile", "FROM nginx"),
        (
            "node_modules/x/package.json",
            r#"{ "dependencies": { "express": "4" } }"#,
        ),
    ]);
    assert_eq!(
        found,
        [
            "bot in 'bot' by bot/package.json",
            "loader in 'etl' by etl/pyproject.toml",
        ]
    );
}

#[test]
fn a_package_file_that_cannot_be_read_makes_no_service_and_stops_nothing() {
    let broken = [
        ("a/package.json", "{ \"dependencies\": { \"express\": "),
        ("b/pyproject.toml", "[project"),
        (
            "c/package.json",
            r#"{ "dependencies": ["express"], "name": 7 }"#,
        ),
    ];
    assert_eq!(services(&broken), ["shop in '' by -"]);
    // It may have named services, so it is said.
    assert_eq!(
        gaps(&map_of(&broken)),
        ["file_not_read - - @ a/package.json:1 x2"]
    );
}

#[test]
fn the_line_of_a_package_is_the_line_that_names_it() {
    let files = owned(&[(
        "pyproject.toml",
        "[project]\nname = \"api\"\ndependencies = [\n  \"uvicorn\",\n  \"FastAPI>=0.1\",\n]\n",
    )]);
    let read = Services::read(REPO, &files);
    let manifest = read.manifests().next().expect("it is a package file");
    assert_eq!(manifest.depends_on.get("fastapi"), Some(&5));
}
