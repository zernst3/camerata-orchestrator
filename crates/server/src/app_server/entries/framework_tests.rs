//! The common ways a server of the inspected languages writes its addresses: each is kept, and
//! gives the address it answers.

use std::collections::BTreeMap;

use camerata_api_types::app_server::{RepoLists, Saved};
use serde_json::{json, Value};

use super::{read, Code};
use crate::app_server::servers::servers;

fn route(method: &str, address: &str, on: &str, path: &str, line: usize) -> Value {
    json!({
        "kind": "route", "method": method, "address": address, "on": on, "path": path,
        "line": line, "end_line": line, "needs": { "names": [], "all": true },
        "gives": { "names": [], "all": true },
    })
}

fn mount(address: &str, file: &str, on: &str, path: &str, line: usize) -> Value {
    json!({
        "kind": "mount", "address": address, "file": file, "on": on, "path": path, "line": line,
        "end_line": line,
    })
}

/// The addresses a server with these files and lists answers. Its list must be whole.
fn answers(files: &[(&str, &str)], entries: &[Value]) -> Vec<String> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let code = Code::new(&files, files.iter().map(|(path, _)| path.as_str()));
    let text = json!(entries).to_string();
    let lists = read(&[("app-server-1.json".to_string(), text)].into(), &code);
    assert_eq!(lists.thrown_out, [], "{:?}", lists.to_repair);
    let repo = RepoLists {
        entries: lists.entries,
        ..RepoLists::default()
    };
    let repos = BTreeMap::from([("acme/api".to_string(), Saved::Read(repo))]);
    let servers = servers(&repos);
    assert_eq!(servers[0].gap, None);
    let mut all: Vec<String> = servers[0]
        .answers
        .iter()
        .map(|a| a.address.clone())
        .collect();
    all.sort();
    all
}

#[test]
fn next_js_writes_an_address_as_the_path_of_a_file() {
    let own = |method: &str, address: &str, path: &str| route(method, address, "server", path, 1);
    let got = answers(
        &[
            (
                "app/api/orders/[id]/route.ts",
                "export async function GET(request, { params }) {\n",
            ),
            (
                "app/api/auth/[...all]/route.ts",
                "export { GET, POST } from '@/auth';\n",
            ),
            (
                "pages/api/plans.ts",
                "export default function handler(req, res) {\n",
            ),
        ],
        &[
            own("GET", "/api/orders/[id]", "app/api/orders/[id]/route.ts"),
            own(
                "POST",
                "/api/auth/[...all]",
                "app/api/auth/[...all]/route.ts",
            ),
            own("*", "/api/plans", "pages/api/plans.ts"),
        ],
    );
    assert_eq!(got, ["/api/auth/{*}", "/api/orders/{}", "/api/plans"]);
}

#[test]
fn express_puts_a_router_under_a_prefix() {
    let file = "src/routes/orders.js";
    let got = answers(
        &[
            (
                file,
                "const router = express.Router();\nrouter.get('/', list);\nrouter.route('/:id').patch(change);\n",
            ),
            (
                "src/app.js",
                "const api = express.Router();\napi.use('/orders', require('./routes/orders'));\napp.use('/api', api);\n",
            ),
        ],
        &[
            route("GET", "/", "router", file, 2),
            route("PATCH", "/:id", "router", file, 3),
            mount("/orders", file, "router", "src/app.js", 2),
            mount("/api", "src/app.js", "server", "src/app.js", 3),
        ],
    );
    assert_eq!(got, ["/api/orders", "/api/orders/{}"]);
}

#[test]
fn nest_js_names_the_first_word_at_the_class() {
    let file = "src/orders/orders.controller.ts";
    let code = "@Controller('orders')\nexport class OrdersController {\n  @Get()\n  list() {}\n  @Patch(':id')\n  change() {}\n}\n";
    let main = "app.setGlobalPrefix('api');\napp.enableVersioning();\n";
    let got = answers(
        &[(file, code), ("src/main.ts", main)],
        &[
            route("GET", "/orders", "server", file, 3),
            route("PATCH", "/orders/:id", "server", file, 5),
        ],
    );
    assert_eq!(got, ["/orders", "/orders/{}"]);
    // With what the framework puts in front of every address.
    let got = answers(
        &[(file, code), ("src/main.ts", main)],
        &[
            route("GET", "/api/v1/orders", "server", file, 3),
            route("PATCH", "/api/v1/orders/:id", "server", file, 5),
        ],
    );
    assert_eq!(got, ["/api/v1/orders", "/api/v1/orders/{}"]);
}

#[test]
fn fastapi_gives_a_router_a_prefix_of_its_own() {
    let file = "app/routers/orders.py";
    let got = answers(
        &[
            (
                file,
                "router = APIRouter(prefix=\"/orders\")\n\n@router.get(\"/{order_id}\")\ndef show(order_id: int): ...\n",
            ),
            ("app/main.py", "app.include_router(orders.router, prefix=\"/api\")\n"),
        ],
        &[
            route("GET", "/orders/{order_id}", "router", file, 3),
            mount("/api", file, "server", "app/main.py", 1),
        ],
    );
    assert_eq!(got, ["/api/orders/{}"]);
}

#[test]
fn django_includes_the_addresses_of_an_app() {
    let file = "shop/urls.py";
    let got = answers(
        &[
            (
                file,
                "urlpatterns = [\n    path(\"orders/<int:pk>/\", views.OrderView.as_view()),\n]\n",
            ),
            (
                "project/urls.py",
                "urlpatterns = [\n    path(\"api/\", include(\"shop.urls\")),\n]\n",
            ),
        ],
        &[
            route("*", "orders/<int:pk>/", "router", file, 2),
            mount("api/", file, "server", "project/urls.py", 2),
        ],
    );
    assert_eq!(got, ["/api/orders/{}"]);
}

#[test]
fn flask_registers_a_blueprint() {
    let file = "shop/orders.py";
    let got = answers(
        &[
            (
                file,
                "bp = Blueprint(\"orders\", __name__, url_prefix=\"/orders\")\n\n@bp.route(\"/<int:order_id>\", methods=[\"GET\", \"DELETE\"])\ndef show(order_id): ...\n",
            ),
            ("shop/__init__.py", "app.register_blueprint(bp)\n"),
        ],
        &[
            route("DELETE", "/orders/<int:order_id>", "router", file, 3),
            mount("", file, "server", "shop/__init__.py", 1),
        ],
    );
    assert_eq!(got, ["/orders/{}"]);
}

#[test]
fn a_supabase_function_is_named_by_its_folder() {
    let file = "supabase/functions/send-invoice/index.ts";
    let got = answers(
        &[(
            file,
            "Deno.serve(async (request) => {\n  return reply(request);\n});\n",
        )],
        &[route(
            "POST",
            "/functions/v1/send-invoice",
            "server",
            file,
            1,
        )],
    );
    assert_eq!(got, ["/functions/v1/send-invoice"]);
}
