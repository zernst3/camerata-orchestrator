//! What shows which server a call goes to (section 3.2 of the design).

use super::super::Proof;
use super::{outcomes, proof};

const WEB: (&str, &str) = (
    "web/package.json",
    r#"{"name":"web","dependencies":{"react":"19","vite":"7"}}"#,
);
const SERVER: (&str, &str) = (
    "server/package.json",
    r#"{"name":"server","dependencies":{"express":"5"}}"#,
);
const START: (&str, &str) = ("web/src/start.ts", "import './page';");

fn express(port: u16, path: &str) -> String {
    format!("import express from 'express'; const app = express(); app.get('{path}', (req, res) => {{ res.json([]); }}); app.listen({port});")
}

fn with(page: &str, more: &[(&str, &str)]) -> (Vec<String>, Option<Proof>) {
    let server = express(3001, "/api/orders");
    let mut files = vec![
        WEB,
        SERVER,
        START,
        ("web/src/page.ts", page),
        ("server/index.ts", &server),
    ];
    files.extend(more);
    (outcomes(&files), proof(&files))
}

#[test]
fn the_proxy_of_the_development_server_shows_the_server() {
    let page = "fetch('/api/orders'); fetch('/api/order');";
    let vite = |settings: &str| {
        let text = format!("import {{ defineConfig }} from 'vite'; export default defineConfig({{ server: {{ proxy: {settings} }} }});");
        with(page, &[("web/vite.config.ts", &text)])
    };
    for known in [
        "{ '/api': 'http://localhost:3001' }",
        "{ '/api': { target: 'http://localhost:3001', changeOrigin: true } }",
        "{ '/other': 'http://localhost:9', '/api': 'http://127.0.0.1:3001' }",
    ] {
        assert_eq!(
            vite(known),
            (vec!["fits".into(), "missing".into()], Some(Proof::DevProxy)),
            "{known}"
        );
    }
    for unknown in [
        "{ '/api': { target: 'http://localhost:3001', rewrite: (p) => change(p) } }",
        "{ '/api': { target: 'http://localhost:3001', bypass: f } }",
        "{ '^/api/.*': 'http://localhost:3001' }",
        "{ ...rules }",
        "rules()",
    ] {
        let (found, _) = vite(unknown);
        assert_eq!(
            found[1], "the base address is not shown and could not be proven",
            "{unknown}"
        );
    }
    // It takes the prefix off.
    let page = "fetch('/server/api/orders'); fetch('/server/api/order');";
    let text = "export default { server: { proxy: { '/server': { target: 'http://localhost:3001', rewrite: (path) => path.replace(/^\\/server/, '') } } } };";
    assert_eq!(
        with(page, &[("web/vite.config.ts", text)]).0,
        ["fits", "missing"]
    );
    // Another host is outside the app.
    let away = "export default { server: { proxy: { '/api': 'https://api.example.com' } } };";
    assert_eq!(
        with("fetch('/api/order');", &[("web/vite.config.ts", away)]).0,
        ["outside"]
    );
}

#[test]
fn the_proxy_of_create_react_app_shows_the_server() {
    let web =
        r#"{"name":"web","proxy":"http://localhost:3001","dependencies":{"react-scripts":"5"}}"#;
    let page = "fetch('/api/orders'); fetch('/api/order');";
    let server = express(3001, "/api/orders");
    let files = [
        ("web/package.json", web),
        SERVER,
        START,
        ("web/src/page.ts", page),
        ("server/index.ts", server.as_str()),
    ];
    assert_eq!(outcomes(&files), ["fits", "missing"]);
    let mut own = files.to_vec();
    own.push((
        "web/src/setupProxy.js",
        "module.exports = (app) => { app.use('/api', proxy()); };",
    ));
    assert_eq!(
        outcomes(&own)[1],
        "the base address is not shown and could not be proven"
    );
}

#[test]
fn a_port_leads_to_its_server_and_to_no_other() {
    let one = express(3001, "/api/orders");
    let two = express(4000, "/api/users");
    let run = |page: &str| {
        outcomes(&[
            WEB,
            START,
            ("web/src/page.ts", page),
            SERVER,
            ("server/index.ts", &one),
            (
                "users/package.json",
                r#"{"name":"users","dependencies":{"express":"5"}}"#,
            ),
            ("users/index.ts", &two),
        ])
    };
    assert_eq!(run("fetch('http://localhost:3001/api/orders');"), ["fits"]);
    assert_eq!(
        run("fetch('http://localhost:3001/api/users');"),
        ["missing"]
    );
    assert_eq!(run("fetch('http://localhost:4000/api/users');"), ["fits"]);
    assert_eq!(
        run("fetch('http://localhost:4000/api/orders');"),
        ["missing"]
    );
    // Neither server listens there: only the whole address can fit one of them.
    assert_eq!(run("fetch('http://localhost:9000/api/users');"), ["fits"]);
    assert_eq!(
        run("fetch('http://localhost:9000/api/user');"),
        ["the base address is not shown and could not be proven"]
    );
}

#[test]
fn each_app_is_held_against_its_own_server() {
    let shop = r#"{"name":"shop","dependencies":{"next":"16","kit":"*"}}"#;
    let desk = r#"{"name":"desk","dependencies":{"next":"16"}}"#;
    let files = [
        ("apps/shop/package.json", shop),
        (
            "apps/shop/app/page.tsx",
            "import 'kit'; fetch('/api/orders'); fetch('/api/users');",
        ),
        (
            "apps/shop/app/api/orders/route.ts",
            "export function GET() {}",
        ),
        ("apps/desk/package.json", desk),
        (
            "apps/desk/app/page.tsx",
            "fetch('/api/orders'); fetch('/api/users');",
        ),
        (
            "apps/desk/app/api/users/route.ts",
            "export function GET() {}",
        ),
        (
            "packages/kit/package.json",
            r#"{"name":"kit","main":"index.ts"}"#,
        ),
        ("packages/kit/index.ts", "fetch('/api/orders');"),
    ];
    assert_eq!(
        outcomes(&files),
        ["missing", "fits", "fits", "missing", "fits"]
    );
    // Both apps use the kit: which one it runs in is not shown.
    let mut both = files.to_vec();
    both[3].1 = r#"{"name":"desk","dependencies":{"next":"16","kit":"*"}}"#;
    assert_eq!(
        outcomes(&both).last().map(String::as_str),
        Some("the code does not show which server is called")
    );
}
