use super::{lines, only, side};
use crate::client_server::server::{BasePath, Destination};

const PACKAGE: (&str, &str) = ("package.json", r#"{"dependencies":{"next":"16"}}"#);

pub(super) fn app(files: &[(&str, &str)]) -> Vec<String> {
    let mut all = vec![PACKAGE];
    all.extend(files);
    only(&all)
}

#[test]
fn folders_become_addresses_and_exports_become_methods() {
    assert_eq!(
        app(&[
            (
                "app/api/orders/route.ts",
                "export async function GET() {} export const POST = wrap(f);",
            ),
            (
                "src/app/(shop)/api/orders/[id]/route.ts",
                "async function GET() {} async function DELETE() {} export { GET, DELETE };",
            ),
            (
                "app/api/files/[...path]/route.js",
                "export const { GET, POST } = handlers;",
            ),
            (
                "app/api/any/[[...path]]/route.js",
                "export function PUT() {}"
            ),
            // Twins: none of these is an address.
            ("app/api/_lib/route.ts", "export function GET() {}"),
            ("app/api/orders/page.tsx", "export default function P() {}"),
            ("app/api/orders/helper.ts", "export function PATCH() {}"),
            ("lib/route.ts", "export function GET() {}"),
        ]),
        [
            "DELETE /api/orders/{value}",
            "GET /api/files/{one or more}",
            "GET /api/orders",
            "GET /api/orders/{value}",
            "POST /api/files/{one or more}",
            "POST /api/orders",
            "PUT /api/any/{anything}",
        ]
    );
}

#[test]
fn api_routes_answer_every_method_unless_the_code_refuses_the_rest() {
    assert_eq!(
        app(&[
            (
                "pages/api/index.ts",
                "export default function h(req, res) { res.json({}); }"
            ),
            (
                "pages/api/pay.ts",
                "export default async function h(req, res) {
                 if (req.method !== 'POST') { return res.status(405).end(); } res.json({}); }",
            ),
            (
                "pages/api/cart/[id].ts",
                "export default function h(req, res) { switch (req.method) {
                 case 'GET': return one(); case 'PUT': return two();
                 default: res.status(405).end(); } }",
            ),
            (
                "pages/api/two.ts",
                "export default function h(req, res) {
                 if (req.method === 'GET') return a(); else if (req.method === 'POST') return b();
                 return res.status(405).end(); }",
            ),
            (
                "pages/api/loose.ts",
                "export default function h(req, res) {
                 if (req.method === 'POST') { save(); } res.json({}); }",
            ),
            (
                "pages/api/wrapped.ts",
                "export default withAuth(function h(req, res) {});"
            ),
            ("pages/orders.tsx", "export default function P() {}"),
        ]),
        [
            "? /api/wrapped",
            "ANY /api",
            "ANY /api/loose",
            "GET|POST /api/two",
            "GET|PUT /api/cart/{value}",
            "POST /api/pay",
        ]
    );
}

#[test]
fn a_hono_app_inside_a_catch_all_answers_with_the_exported_methods_only() {
    assert_eq!(
        app(&[(
            "app/api/[[...route]]/route.ts",
            "import { Hono } from 'hono'; import { handle } from 'hono/vercel';
                 const app = new Hono().basePath('/api').get('/a', f).delete('/a', f).all('/b', f);
                 export const GET = handle(app); export const POST = handle(app);",
        )]),
        [" /api/a", "GET /api/a", "GET|POST /api/b"]
    );
}

#[test]
fn an_export_star_hides_the_methods_and_not_the_address() {
    assert_eq!(
        app(&[(
            "app/api/auth/route.ts",
            "export * from 'auth-kit/handlers';"
        )]),
        ["? /api/auth"]
    );
}

#[test]
fn settings_give_the_base_path_and_the_rewrites() {
    let side = side(&[
        PACKAGE,
        (
            "next.config.mjs",
            "import analyzer from '@next/bundle-analyzer';
             const config = { basePath: '/shop', async rewrites() { return [
               { source: '/old/:path*', destination: '/api/:path*' },
               { source: '/ext/:path*', destination: 'https://other.test/:path*' },
               { source: '/env/:path*', destination: `${process.env.API}/:path*` } ]; } };
             export default analyzer({ enabled: false })(config);",
        ),
    ]);
    let service = &side.services[0];
    assert_eq!(service.base_path, BasePath::Known("/shop".to_string()));
    let to: Vec<_> = service.rewrites.iter().map(|r| &r.destination).collect();
    assert_eq!(
        to,
        [
            &Destination::Inside("/api/:path*".to_string()),
            &Destination::Outside,
            &Destination::NotShown
        ]
    );
    assert_eq!(lines(service), [""; 0], "every rewrite is read");
}

#[test]
fn settings_that_are_not_shown_open_the_app() {
    let route = ("app/api/a/route.ts", "export function GET() {}");
    for config in [
        "export default load();",
        "export default { rewrites };",
        "export default { rewrites: async () => [...more()] };",
        "export default { rewrites() { return [{ source: path(), destination: '/x' }]; } };",
    ] {
        assert_eq!(
            app(&[route, ("next.config.ts", config)]),
            ["GET /api/a", "open /"],
            "{config}"
        );
    }
    assert_eq!(
        app(&[
            route,
            (
                "next.config.ts",
                "export default { ...(demo ? { basePath } : {}), images: {} };"
            )
        ]),
        ["GET /api/a"]
    );
}

#[test]
fn a_middleware_that_checks_the_sign_in_opens_nothing_and_a_rewrite_does() {
    let route = ("app/api/a/route.ts", "export function GET() {}");
    let read = |source| app(&[route, ("middleware.ts", source)]);
    assert_eq!(
        read(
            "export function middleware(req) { if (!req.cookies.get('s'))
             return NextResponse.json({}, { status: 401 }); return NextResponse.next(); }"
        ),
        ["GET /api/a"]
    );
    assert_eq!(
        read("export { default } from 'next-auth/middleware';"),
        ["GET /api/a"]
    );
    assert_eq!(
        read(
            "export default function middleware(req) { return NextResponse.rewrite(to(req)); }
             export const config = { matcher: ['/api/v1/:path*'] };"
        ),
        ["GET /api/a", "open /api/v1"]
    );
    assert_eq!(
        read("import { x } from 'unknown-kit'; export default x();"),
        ["GET /api/a", "open /"]
    );
}

#[test]
fn what_stands_in_front_opens_only_the_addresses_it_answers() {
    let route = ("app/api/a/route.ts", "export function GET() {}");
    let read = |source| app(&[route, ("proxy.ts", source)]);
    assert_eq!(
        read(
            "export async function proxy(request) { const { pathname } = request.nextUrl;
             if (pathname.startsWith('/ping')) { return new Response('pong', { status: 200 }); }
             let answer = NextResponse.next(); if (x) {
             answer = NextResponse.redirect(new URL('/login', request.url)); }
             return answer; }"
        ),
        ["GET /api/a", "open /ping"]
    );
    assert_eq!(
        read(
            "export function proxy(request) { const { pathname } = request.nextUrl;
             if (!pathname.startsWith('/ping')) { return new Response('pong'); }
             return NextResponse.next(); }"
        ),
        ["GET /api/a", "open /"],
        "a condition turned round"
    );
}

#[test]
fn a_rewrite_in_a_helper_of_the_repository_is_found() {
    let route = ("app/api/a/route.ts", "export function GET() {}");
    let front = (
        "middleware.ts",
        "import { update } from './lib/update';
         export async function middleware(request) { return await update(request); }",
    );
    let helper = |answer| {
        app(&[
            route,
            front,
            (
                "lib/update.ts",
                &format!("export function update(request) {{ return NextResponse.{answer}; }}"),
            ),
        ])
    };
    assert_eq!(helper("next({ request })"), ["GET /api/a"]);
    assert_eq!(helper("rewrite(other)"), ["GET /api/a", "open /"]);
}

#[test]
fn a_matcher_that_leaves_the_api_out_says_so() {
    let side = side(&[
        PACKAGE,
        (
            "middleware.ts",
            "import intl from 'unknown-kit'; export default intl({});
             export const config = { matcher: ['/((?!api|_next/static|.*\\\\..*).*)'] };",
        ),
    ]);
    let open = &side.services[0].opens;
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].except, ["api"]);
}

#[test]
fn a_file_called_middleware_somewhere_else_is_a_helper() {
    assert_eq!(
        app(&[
            ("app/api/a/route.ts", "export function GET() {}"),
            (
                "lib/kit/middleware.ts",
                "export function middleware() { return NextResponse.rewrite(x); }"
            ),
        ]),
        ["GET /api/a"]
    );
}

#[test]
fn a_damaged_route_file_keeps_its_address_and_hides_its_methods() {
    assert_eq!(
        app(&[(
            "app/api/a/route.ts",
            "export function GET() {} const = = (((",
        )]),
        ["? /api/a"]
    );
    assert_eq!(
        app(&[
            ("app/api/a/route.ts", "export function GET() {}"),
            ("components/list.tsx", "const router = = ((("),
        ]),
        ["GET /api/a"],
        "a damaged component hides no address of Next.js"
    );
}
