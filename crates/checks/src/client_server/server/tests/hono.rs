use super::{one, only, side};

#[test]
fn chains_mounts_and_base_paths_are_read() {
    assert_eq!(
        only(&[
            (
                "index.ts",
                "import { Hono } from 'hono'; import { book } from './book';
                 const app = new Hono().basePath('/api');
                 const routes = app.route('/book', book).get('/me', f).on(['PUT', 'DELETE'], '/two', f);
                 export default app; export type AppType = typeof routes;",
            ),
            (
                "book.ts",
                "import { Hono } from 'hono';
                 export const book = new Hono().get('/', f).post(f).get('/:id', f);",
            ),
        ]),
        [
            "DELETE|PUT /api/two",
            "GET /api/book",
            "GET /api/book/{value}",
            "GET /api/me",
            "POST /api/book",
        ]
    );
}

#[test]
fn described_routes_use_braces() {
    assert_eq!(
        one("import { OpenAPIHono, createRoute, z } from '@hono/zod-openapi';
             const app = new OpenAPIHono(); const show = createRoute({ method: 'get', path: '/users/{id}' });
             app.openapi(show, f); app.openapi(other, f); serve({ fetch: app.fetch, port: 8787 });"),
        ["GET /users/{value}", "open /"]
    );
}

#[test]
fn middleware_of_hono_adds_nothing_and_a_mounted_app_opens_its_folder() {
    assert_eq!(
        one("import { Hono } from 'hono'; import { cors } from 'hono/cors';
             const app = new Hono(); app.use('*', cors()); app.use('/api/*', async (c, next) => { await next(); });
             app.get('/a', f); app.mount('/old', other); export default app;"),
        ["GET /a", "open /old"]
    );
}

#[test]
fn an_app_nobody_serves_opens_a_server_that_exists_and_makes_no_routes() {
    let side = side(&[(
        "a.ts",
        "import { Hono } from 'hono'; const app = new Hono(); app.get('/a', f);",
    )]);
    assert_eq!(super::lines(&side.services[0]), ["open /"]);
}

#[test]
fn a_long_chain_is_read_to_its_end() {
    let mut source = "import { Hono } from 'hono'; const app = new Hono()".to_string();
    for i in 0..60 {
        source.push_str(&format!(".get('/r{i}', f)"));
    }
    source.push_str("; export default app;");
    assert_eq!(one(&source).len(), 60);
}
