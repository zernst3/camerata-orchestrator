use super::{line, lines, only, route, side};
use crate::client_server::server::Framework;

const FUNCTION: &str = "Deno.serve(async (req) => { return Response.json({ ok: 1 }); });";

#[test]
fn each_folder_is_an_address_and_a_private_one_is_none() {
    assert_eq!(
        only(&[
            ("supabase/functions/pay/index.ts", FUNCTION),
            ("supabase/functions/pay/helper.ts", "export const a = 1;"),
            ("supabase/functions/mail/index.ts", FUNCTION),
            ("supabase/functions/_shared/index.ts", FUNCTION),
            ("supabase/functions/empty/notes.ts", "export const a = 1;"),
            ("supabase/functions/loose.ts", FUNCTION),
        ]),
        ["ANY /mail/{anything}", "ANY /pay/{anything}"]
    );
}

#[test]
fn a_guard_shows_the_methods_and_options_is_always_fine() {
    let with = |guard: &str| {
        only(&[(
            "supabase/functions/pay/index.ts",
            &format!(
                "Deno.serve(async (req) => {{ {guard} return Response.json({{ ok: 1 }}); }});"
            ),
        )])
    };
    assert_eq!(
        with("if (req.method !== 'POST') return new Response('no', { status: 405 });"),
        ["OPTIONS|POST /pay/{anything}"]
    );
    assert_eq!(
        with("if (req.method === 'OPTIONS') return new Response('ok', { headers });"),
        ["ANY /pay/{anything}"]
    );
}

#[test]
fn the_handler_is_found_as_serve_as_a_default_export_and_by_its_name() {
    let body = "{ const { id } = await req.json(); if (!id) { return new Response('no', { status: 400 }); } return Response.json({ link: 1 }); }";
    for source in [
        format!("import {{ serve }} from 'https://deno.land/std@0.168.0/http/server.ts';\nserve(async (req) => {body});"),
        format!("Deno.serve(async (req: Request) => {body});"),
        format!("Deno.serve({{ port: 1 }}, async (req) => {body});"),
        format!("const handle = async (req) => {body};\nDeno.serve(handle);"),
        format!("export default {{ fetch: async (req) => {body} }};"),
    ] {
        let route = route(&[("supabase/functions/pay/index.ts", &source)]);
        assert!(route.needs.names.contains("id"), "{source}: {route:?}");
        assert!(route.gives.names.contains("link"), "{source}: {route:?}");
    }
    let unknown = route(&[("supabase/functions/pay/index.ts", "Deno.serve(make());")]);
    assert!(!unknown.needs.complete && !unknown.gives.complete);
}

#[test]
fn the_wrapper_of_supabase_itself_refuses_no_method_and_another_one_may() {
    let body = "async (req, ctx) => { if (req.method !== 'POST') { return new Response('', { status: 405 }); } return Response.json({ link: 1 }); }";
    let with = |import: &str, handler: &str| {
        route(&[(
            "supabase/functions/pay/index.ts",
            &format!("{import}\nexport default {{ fetch: wrap({{ auth: 'user' }}, {handler}) }};"),
        )])
    };
    let own = with(
        "import { withSupabase as wrap } from 'npm:@supabase/server@^1';",
        body,
    );
    assert_eq!(line(&own), "OPTIONS|POST /pay/{anything}");
    assert!(own.gives.names.contains("link"), "{own:?}");
    let other = with("import { wrap } from 'npm:other@1';", body);
    assert_eq!(line(&other), "? /pay/{anything}");
}

#[test]
fn routes_inside_a_function_start_with_its_name() {
    for start in [
        "import { Hono } from 'npm:hono@4';",
        "import { Hono } from 'jsr:@hono/hono';",
        "import { Hono } from 'https://deno.land/x/hono@v4.3.11/mod.ts';",
        "import { Hono } from 'hono';",
    ] {
        assert_eq!(
            only(&[(
                "supabase/functions/shop/index.ts",
                &format!("{start}\nconst app = new Hono().basePath('/shop');\napp.get('/orders/:id', (c) => c.json({{ a: 1 }}));\nDeno.serve(app.fetch);"),
            )]),
            ["GET /shop/orders/{value}"],
            "{start}"
        );
    }
    assert_eq!(
        only(&[(
            "supabase/functions/shop/index.ts",
            "import express from 'npm:express@4.18.2';\nconst app = express();\napp.post('/shop/orders', (req, res) => { res.json({}); });\napp.use(unknown());\napp.listen(3000);",
        )]),
        ["POST /shop/orders", "open /shop"],
        "what is not read opens this function and no other"
    );
}

#[test]
fn the_settings_name_the_file_of_a_function() {
    assert_eq!(
        only(&[
            ("supabase/config.toml", "[functions.pay]\nentrypoint = './functions/money/main.ts'\n[functions.gone]\nverify_jwt = false\n[db]\nport = 1\n"),
            ("supabase/functions/money/main.ts", "Deno.serve((req) => { if (req.method !== 'POST') return new Response('', { status: 405 }); return new Response(''); });"),
        ]),
        ["? /gone/{anything}", "OPTIONS|POST /pay/{anything}"],
        "a function that is only named exists all the same"
    );
}

#[test]
fn functions_are_a_service_of_their_own_beside_another_server() {
    let side = side(&[
        ("package.json", r#"{"dependencies":{"next":"16","hono":"4"}}"#),
        ("app/api/a/route.ts", "export function GET() {}"),
        ("supabase/functions/pay/index.ts", FUNCTION),
        (
            "supabase/functions/shop/index.ts",
            "import { Hono } from 'hono';\nconst app = new Hono();\napp.get('/shop', (c) => c.text('a'));\nDeno.serve(app.fetch);",
        ),
        ("apps/b/supabase/functions/other/index.ts", FUNCTION),
    ]);
    let shown: Vec<(String, Vec<String>)> = side
        .services
        .iter()
        .map(|s| (s.folder.clone(), lines(s)))
        .collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    let of = |folder: &str| &shown.iter().find(|(f, _)| f == folder).unwrap().1;
    assert_eq!(of(""), &["GET /api/a"]);
    assert_eq!(of("supabase"), &["ANY /pay/{anything}", "GET /shop"]);
    assert_eq!(of("apps/b/supabase"), &["ANY /other/{anything}"]);
    let functions = side
        .services
        .iter()
        .find(|s| s.folder == "supabase")
        .unwrap();
    assert!(functions.frameworks.contains(&Framework::Supabase));
}

#[test]
fn a_function_that_is_not_read_keeps_its_address() {
    let deep = format!("const a = {}1{};", "[".repeat(600), "]".repeat(600));
    let route = route(&[("supabase/functions/pay/index.ts", &deep)]);
    assert_eq!(line(&route), "? /pay/{anything}");
}
