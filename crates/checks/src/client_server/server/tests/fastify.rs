use super::{one, only};

const APP: &str = "import Fastify from 'fastify'; const app = Fastify({ logger: true });\n";

fn app(source: &str) -> Vec<String> {
    one(&format!("{APP}{source}"))
}

#[test]
fn short_and_long_routes_are_read() {
    assert_eq!(
        app(
            "app.get('/a/:id', async () => ({})); app.post('/b', { schema: {} }, f);
             app.route({ method: ['PUT', 'PATCH'], url: '/c', handler: f });"
        ),
        ["GET /a/{value}", "PATCH|PUT /c", "POST /b"]
    );
}

#[test]
fn a_plugin_carries_its_prefix_and_fastify_plugin_drops_it() {
    assert_eq!(
        only(&[
            (
                "app.ts",
                "import fastify from 'fastify'; import orders from './orders';
                 import plain from './plain'; const app = fastify();
                 app.register(orders, { prefix: '/orders' });
                 app.register(plain, { prefix: '/ignored' });
                 app.register(import('./lazy'), { prefix: '/lazy' });",
            ),
            (
                "orders.ts",
                "export default async function (fastify) { fastify.get('/', f); fastify.get('/:id', f); }",
            ),
            (
                "plain.ts",
                "import fp from 'fastify-plugin';
                 export default fp(async (server) => { server.get('/plain', f); });",
            ),
            (
                "lazy.ts",
                "export default async (app) => { app.delete('/x', f); };",
            ),
        ]),
        [
            "DELETE /lazy/x",
            "GET /orders",
            "GET /orders/{value}",
            "GET /plain",
        ]
    );
}

#[test]
fn plugins_that_are_not_read_open_the_server_and_known_ones_do_not() {
    assert_eq!(
        app("import cors from '@fastify/cors'; app.register(cors); app.get('/a', f);"),
        ["GET /a"]
    );
    assert_eq!(
        app("import autoLoad from '@fastify/autoload';
             app.register(autoLoad, { dir: 'routes', options: { prefix: '/api' } });"),
        ["open /"]
    );
    assert_eq!(
        app("import other from 'other-plugin'; app.register(other, { prefix: '/other' });"),
        ["open /other"]
    );
    assert_eq!(
        app("import fp from 'fastify-plugin';
             app.register(fp(async (s) => { s.get('/x', f); }, { encapsulate: true }), { prefix: '/p' });"),
        ["open /p"],
        "a prefix that may or may not hold"
    );
    assert_eq!(
        app("app.route({ method: 'GET', url: path(), handler: f });"),
        ["open /"]
    );
}

#[test]
fn a_method_of_something_kept_on_the_server_is_no_route() {
    assert_eq!(
        app(
            "app.get('/a', f); async function drop(app: FastifyInstance, id) {
             await app.prisma.token.delete({ where: { id } }); }"
        ),
        ["GET /a"]
    );
}

#[test]
fn plugins_that_add_one_known_address_open_only_that_one() {
    assert_eq!(
        app(
            "import ui from '@fastify/swagger-ui'; import oauth from '@fastify/oauth2';
             app.register(ui); app.register(oauth, { name: 'x' });
             app.register(oauth, { startRedirectPath: '/login/x' });"
        ),
        ["open /documentation", "open /login/x"]
    );
}
