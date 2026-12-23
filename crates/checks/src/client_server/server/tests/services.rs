use super::{lines, side};
use crate::client_server::server::Framework;

#[test]
fn two_servers_of_one_repository_stay_two_services_with_ports_of_their_own() {
    let side = side(&[
        (
            "apps/web/package.json",
            r#"{"dependencies":{"next":"16"},"scripts":{"dev":"next dev -p 3005"}}"#,
        ),
        ("apps/web/app/api/a/route.ts", "export function GET() {}"),
        (
            "apps/api/package.json",
            r#"{"dependencies":{"express":"5"}}"#,
        ),
        (
            "apps/api/index.ts",
            "import express from 'express'; const app = express(); app.get('/b', f);
             const port = Number(process.env.PORT) || 4001; app.listen(process.env.PORT || 4000);",
        ),
    ]);
    let shown: Vec<_> = side
        .services
        .iter()
        .map(|s| {
            let frameworks: Vec<Framework> = s.frameworks.iter().copied().collect();
            let ports: Vec<u16> = s.ports.iter().copied().collect();
            (s.folder.as_str(), frameworks, ports, lines(s))
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "apps/web",
                vec![Framework::NextJs],
                vec![3005],
                vec!["GET /api/a".to_string()]
            ),
            (
                "apps/api",
                vec![Framework::Express],
                vec![4000],
                vec!["GET /b".to_string()]
            ),
        ]
    );
}

#[test]
fn a_damaged_server_file_opens_its_own_service_only() {
    let express = "import express from 'express'; const app = express(); app.get('/b', f);";
    let side = side(&[
        ("a/package.json", "{}"),
        ("a/index.ts", express),
        ("b/package.json", "{}"),
        ("b/index.ts", express),
        ("b/broken.ts", "router.use(= = ((("),
    ]);
    assert_eq!(lines(&side.services[0]), ["GET /b"]);
    assert_eq!(lines(&side.services[1]), ["GET /b", "open /"]);
}

#[test]
fn servers_that_are_not_read_are_named_and_words_in_other_files_are_not() {
    let named = side(&[
        ("package.json", r#"{"dependencies":{"koa":"2"}}"#),
        ("cmd/main.go", "import \"net/http\""),
        ("api/urls.py", "from django.urls import path"),
        ("src/routes/a/+server.ts", "export function GET() {}"),
        ("wrangler.toml", "name = 'x'"),
    ]);
    let names: Vec<_> = named.others.iter().map(|o| o.name).collect();
    assert_eq!(
        names,
        [
            "Cloudflare Workers",
            "Django",
            "Koa",
            "SvelteKit",
            "a server in Go"
        ]
    );
    let none = side(&[
        ("package.json", r#"{"dependencies":{"react":"19"}}"#),
        ("cmd/main.go", "package main"),
        ("notes.md", "axum:: and Route:: and from flask import"),
    ]);
    assert!(none.others.is_empty(), "{:?}", none.others);
}
