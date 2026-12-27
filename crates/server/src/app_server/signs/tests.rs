//! The ways a server and a call are written, each a line of made-up code.

use super::*;

fn signs(files: &[(&str, &str)]) -> Signs {
    let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    let mut signs = Signs::default();
    signs.add(&files.collect::<Vec<_>>(), false);
    signs
}

#[test]
fn an_app_with_pages_and_no_server_shows_only_its_calls() {
    let app = signs(&[
        (
            "src/App.tsx",
            "import { BrowserRouter, Routes, Route, useNavigate } from 'react-router-dom';\n\
             export const App = () => <Routes><Route path=\"/orders\" element={<Orders />} /></Routes>;\n",
        ),
        (
            "src/router/index.ts",
            "export const router = createRouter({ routes: [{ path: '/orders' }] });\n\
             router.push('/orders');\n",
        ),
        ("src/api.ts", "export const list = () => fetch('/api/orders');\n"),
        ("ios/OrdersViewController.swift", "class OrdersViewController {}\n"),
        ("README.md", "app.get('/orders', (req, res) => res.json([]));\n"),
    ]);
    assert_eq!((app.calls, app.answers), (true, false));
}

#[test]
fn a_server_that_nobody_calls_shows_no_call() {
    for (path, text) in [
        (
            "server.js",
            "const app = express();\napp.get('/a', (req, res) => res.json({}));\n",
        ),
        (
            "main.py",
            "api = FastAPI()\n@api.get(\"/a\")\ndef a(): return {}\n",
        ),
        (
            "supabase/functions/a/index.ts",
            "Deno.serve(() => new Response('ok'));\n",
        ),
    ] {
        let server = signs(&[(path, text)]);
        assert_eq!((server.calls, server.answers), (false, true), "{path}");
    }
}

#[test]
fn servers_are_seen_in_the_ways_they_are_written() {
    for (path, text) in [
        (
            "app/api/orders/route.ts",
            "export async function GET() { return list(); }\n",
        ),
        (
            "pages/api/a.ts",
            "export default function a(req: NextApiRequest, res: NextApiResponse) {}\n",
        ),
        (
            "src/orders.controller.ts",
            "import { Controller, Get } from '@nestjs/common';\n",
        ),
        (
            "routes/orders.js",
            "module.exports = (router) => { router.get('/orders', list); };\n",
        ),
        (
            "config/routes.rb",
            "Rails.application.routes.draw do\nend\n",
        ),
        ("cmd/main.go", "mux.HandleFunc(\"/orders\", list)\n"),
        ("routes/web.php", "Route::get('/orders', 'Orders@index');\n"),
        (
            "Orders.java",
            "@GetMapping(\"/orders\")\nList<Order> all() {}\n",
        ),
        ("Program.cs", "app.MapGet(\"/orders\", () => 1);\n"),
        ("src/main.rs", "#[get(\"/orders\")]\nfn all() {}\n"),
        ("src/Server.kt", "routing { get(\"/orders\") { } }\n"),
        ("openapi.yaml", "openapi: 3.0.0\npaths: {}\n"),
    ] {
        assert!(signs(&[(path, text)]).answers, "{path}");
    }
}

#[test]
fn calls_are_seen_in_the_ways_they_are_written() {
    for (path, text) in [
        ("a.ts", "const r = await fetch(`${BASE}/orders`);\n"),
        ("a.ts", "export const all = () => api.get('/orders');\n"),
        ("a.ts", "callApi<Order[]>('/orders');\n"),
        ("a.ts", "axios.post(url, body);\n"),
        ("a.vue", "const { data } = useFetch('/orders');\n"),
        ("a.html", "<form method=\"post\" action=\"/orders\">\n"),
        ("a.dart", "await http.get(Uri.parse('$base/orders'));\n"),
        ("A.swift", "URLSession.shared.dataTask(with: url)\n"),
        ("a.py", "requests.get(f\"{BASE}/orders\")\n"),
    ] {
        assert!(signs(&[(path, text)]).calls, "{text}");
    }
    assert!(!signs(&[("a.ts", "export const total = (a, b) => a + b;\n")]).calls);
}

/// The two ends may stand in two repositories, whichever is read first.
#[tokio::test]
async fn the_ends_of_all_sources_count_together() {
    let folder = tempfile::tempdir().unwrap();
    let mut sources = Vec::new();
    for (repo, text) in [
        ("acme/api", "app.get('/a', (req, res) => res.json({}));\n"),
        ("acme/web", "export const a = () => fetch('/a');\n"),
    ] {
        let root = folder.path().join(repo);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("index.js"), text).unwrap();
        sources.push((repo.to_string(), root));
    }
    let scope = ScanScope::default();
    assert!(Signs::of_sources(&sources, &scope).await.both());
    assert!(!Signs::of_sources(&sources[..1], &scope).await.both());
    assert!(!Signs::of_sources(&sources[1..], &scope).await.both());
}

/// A call in an app, to put beside a server.
const APP: (&str, &str) = (
    "web/src/orders.ts",
    "export const o = () => fetch('/orders');\n",
);

/// Each of these is a server, and an app beside it is compared with it.
#[test]
fn a_server_of_any_framework_is_seen() {
    for (path, text) in [
        (
            "main.go",
            "r := gin.Default()\nr.GET(\"/orders/:id\", one)\n",
        ),
        ("main.go", "e := echo.New()\ne.GET(\"/orders\", all)\n"),
        ("main.go", "app := fiber.New()\napp.Get(\"/orders\", all)\n"),
        (
            "src/main/java/acme/Orders.java",
            "@Path(\"/orders\")\nclass Orders { @GET Order all() {} }\n",
        ),
        (
            "src/main/java/acme/Orders.java",
            "@Controller(\"/orders\")\nclass Orders { @Get Order all() {} }\n",
        ),
        (
            "src/main/java/acme/App.java",
            "var app = Javalin.create();\napp.get(\"/orders\", App::all);\n",
        ),
        (
            "src/main/kotlin/Orders.kt",
            "import jakarta.ws.rs.GET\n@Path(\"/orders\")\nclass Orders\n",
        ),
        (
            "src/main/kotlin/Orders.kt",
            "import io.micronaut.http.annotation.Get\nclass Orders\n",
        ),
        (
            "src/main/kotlin/App.kt",
            "import io.javalin.Javalin\nfun main() {}\n",
        ),
        (
            "app.py",
            "from bottle import get\n@get('/orders')\ndef all(): return {}\n",
        ),
        (
            "orders.py",
            "def lambda_handler(event, context):\n    return {}\n",
        ),
        (
            "public/index.php",
            "<?php\n$app = Slim\\Factory\\AppFactory::create();\n$app->get('/orders', f);\n",
        ),
        ("orders.php", "<?php\necho json_encode(all_orders());\n"),
        (
            "plugin.php",
            "<?php\nadd_action('wp_ajax_orders', 'all_orders');\n",
        ),
        (
            "api.rb",
            "class API < Grape::API\n  resource(:orders) { get { all } }\nend\n",
        ),
        (
            "src/main.rs",
            "let all = warp::path(\"orders\").map(list);\n",
        ),
        (
            "src/main.rs",
            "#[handler]\nfn all() -> String { poem::Server::new(l); }\n",
        ),
        (
            "Orders.cs",
            "class All : Endpoint<Ask, Order> { void Configure() { Get(\"/orders\"); } }\n",
        ),
        (
            "Sources/App/main.swift",
            "import Hummingbird\nlet router = Router()\n",
        ),
        (
            "routes/orders.dart",
            "import 'package:dart_frog/dart_frog.dart';\n",
        ),
        (
            "src/orders.js",
            "export async function handler(event) { return {}; }\n",
        ),
        (
            "src/orders.js",
            "module.exports.orders = async (event) => ({ statusCode: 200 });\n",
        ),
        (
            "serverless.yml",
            "service: orders\nfunctions:\n  all:\n    handler: src/orders.all\n",
        ),
        (
            "src/orders.ts",
            "import { JsonController } from 'routing-controllers';\n",
        ),
        ("src/orders.ts", "import { Controller, Get } from 'tsoa';\n"),
        (
            "start/routes.ts",
            "import Route from '@ioc:Adonis/Core/Route';\n",
        ),
        (
            "src/api/order/order.js",
            "module.exports = createCoreController('api::order.order');\n",
        ),
        (
            "src/routes.js",
            "module.exports = [{ method: 'GET', path: '/orders', handler: all }];\n",
        ),
        (
            "app/routes/orders.jsx",
            "export async function loader() { return list(); }\n",
        ),
        (
            "app/Orders.scala",
            "class Orders extends BaseController { def all = Action { Ok } }\n",
        ),
        (
            "src/graph.js",
            "export const resolvers = { Query: { orders: () => all() } };\n",
        ),
        (
            "src/routes/orders/+server.ts",
            "export const fallback = () => list();\n",
        ),
        (
            "package.json",
            "{ \"dependencies\": { \"fastify\": \"5.0.0\" } }\n",
        ),
    ] {
        assert!(signs(&[APP, (path, text)]).both(), "{path}: {text}");
    }
}

#[test]
fn a_call_beside_a_server_is_seen_whatever_makes_it() {
    let server = (
        "server.js",
        "app.get('/orders', (req, res) => res.json([]));\n",
    );
    for (path, text) in [
        ("a.js", "jQuery.ajax({ url: '/orders' });\n"),
        ("a.js", "$('#list').load('/orders');\n"),
        ("a.ts", "return this.api.get('/orders');\n"),
        ("a.ts", "import { ofetch } from 'ofetch';\nofetch(url);\n"),
        ("a.ts", "wretch(url).get().json();\n"),
        ("a.ts", "const alova = createAlova({ baseURL });\n"),
        ("a.js", "needle('get', url);\n"),
        ("a.jsx", "const fetcher = useFetcher();\n"),
        ("A.java", "HttpURLConnection c = open(url);\n"),
        ("A.java", "Volley.newRequestQueue(this).add(r);\n"),
        (
            "Api.kt",
            "interface Api { @GET(\"orders\") suspend fun all(): List<Order> }\n",
        ),
        (
            "new.html.erb.rb",
            "form_with(model: order) { |f| f.submit }\n",
        ),
        ("a.py", "session.get(url)\n"),
        ("a.go", "res, err := client.Do(req)\n"),
    ] {
        assert!(signs(&[server, (path, text)]).both(), "{text}");
    }
}

/// Only these prove that code in a server's language is none.
#[test]
fn what_cannot_answer_in_a_language_of_servers_is_no_server() {
    let none = |files: &[(&str, &str)]| {
        let with_app: Vec<_> = [APP].into_iter().chain(files.iter().copied()).collect();
        let seen = signs(&with_app);
        assert_eq!((seen.calls, seen.answers), (true, false), "{files:?}");
    };
    none(&[("scripts/release.py", "print('done')\n")]);
    none(&[(
        "tests/test_orders.py",
        "def test_total(): assert total() == 1\n",
    )]);
    none(&[(
        "pkg/__init__.py",
        "# The package.\nfrom .orders import all\n",
    )]);
    none(&[("ios/fastlane/actions.rb", "lane(:beta) { build }\n")]);
    none(&[("src-tauri/src/main.rs", "fn main() { tauri::run() }\n")]);
    none(&[(
        "Player.cs",
        "using UnityEngine;\nclass Player : MonoBehaviour {}\n",
    )]);
    none(&[(
        "MainActivity.java",
        "import android.os.Bundle;\nclass MainActivity {}\n",
    )]);
    none(&[
        ("android/app/src/main/AndroidManifest.xml", "<manifest/>\n"),
        (
            "android/app/src/main/java/acme/Total.java",
            "class Total { int of() { return 1; } }\n",
        ),
    ]);
    // The same code beside no manifest may be a server, and so may a tool that answers.
    let plain = (
        "core/Total.java",
        "class Total { int of() { return 1; } }\n",
    );
    assert!(signs(&[APP, plain]).both());
    let tool = (
        "tools/mock.py",
        "http.server.HTTPServer(a, h).serve_forever()\n",
    );
    assert!(signs(&[APP, tool]).both());
}

/// A server in a file that no agent reads keeps the comparison on.
#[tokio::test]
async fn a_server_in_a_file_that_is_left_out_counts() {
    let server = "app.get('/orders', (req, res) => res.json([]));\n";
    let generated = format!("// Code generated by a tool. DO NOT EDIT.\n{server}");
    let long = format!("{server}// {}\n", "x".repeat(200_000));
    let with = |path: &str, text: &str, scope: ScanScope| {
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in [APP, (path, text)] {
            let file = folder.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        async move {
            let sources = [("acme/app".to_string(), folder.path().to_path_buf())];
            Signs::of_sources(&sources, &scope).await.both()
        }
    };
    for (path, text) in [
        ("server.js", generated.as_str()),
        ("server.js", long.as_str()),
        (
            "lib/shop_web/router.ex",
            "get \"/orders\", OrderController, :index\n",
        ),
        ("conf/routes", "GET /orders controllers.Orders.all\n"),
    ] {
        assert!(with(path, text, ScanScope::default()).await, "{path}");
    }
    let agreed = ScanScope::from_patterns(&["server.js".to_string()]).unwrap();
    assert!(
        with("server.js", server, agreed).await,
        "excluded by agreement"
    );
    // What holds no server stays out of it.
    let page = "// Code generated by a tool. DO NOT EDIT.\nexport const total = 1;\n";
    assert!(!with("src/total.js", page, ScanScope::default()).await);
    assert!(
        !with(
            "contracts/Token.sol",
            "contract Token {}\n",
            ScanScope::default()
        )
        .await
    );
}
