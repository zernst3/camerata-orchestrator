use super::{one, only, side};

const APP: &str = "import express from 'express'; const app = express();\n";

fn app(source: &str) -> Vec<String> {
    one(&format!("{APP}{source}"))
}

#[test]
fn a_route_is_read_and_a_setting_of_the_same_name_is_not() {
    assert_eq!(
        app(
            "app.get('/orders/:id', show); app.post('/orders', add); app.all('/any', any);
             app.get('env'); app.set('view engine', 'x');"
        ),
        ["ANY /any", "GET /orders/{value}", "POST /orders"]
    );
}

#[test]
fn mounted_routers_carry_their_prefix_across_files() {
    assert_eq!(
        only(&[
            (
                "src/index.ts",
                "import express from 'express'; import orders from './routes/orders';
                 import { shop } from './routes/shop';
                 const app = express(); app.use(express.json());
                 app.use('/api', shop); app.use('/v2/orders', orders);",
            ),
            (
                "src/routes/shop.ts",
                "import { Router } from 'express'; import orders from './orders';
                 export const shop = Router(); shop.use('/orders', orders); shop.get('/', all);",
            ),
            (
                "src/routes/orders.ts",
                "import express from 'express'; const router = express.Router();
                 router.route('/:id').get(show).delete(drop); export default router;",
            ),
        ]),
        [
            "DELETE /api/orders/{value}",
            "DELETE /v2/orders/{value}",
            "GET /api",
            "GET /api/orders/{value}",
            "GET /v2/orders/{value}",
        ]
    );
}

#[test]
fn routes_added_by_a_function_that_takes_the_app_are_read() {
    assert_eq!(
        only(&[
            (
                "index.js",
                "const express = require('express'); const app = express();
                 require('./routes')(app); addMore({ app, log }); function addMore({ app }) {
                 app.get('/more', f); }",
            ),
            (
                "routes.js",
                "module.exports = (app) => { app.put('/things/:id', f); };",
            ),
        ]),
        ["GET /more", "PUT /things/{value}"]
    );
}

#[test]
fn an_app_kept_in_a_field_and_a_router_from_a_builder_are_read() {
    assert_eq!(
        one("import express, { Router } from 'express';
             function orders() { const router = Router(); router.get('/:id', f); return router; }
             class Server { app; constructor() { this.app = express(); this.routes(); }
             routes() { this.app.use('/orders', orders()); this.app.post('/login', f); } }"),
        ["GET /orders/{value}", "POST /login"]
    );
}

#[test]
fn a_path_or_a_mount_that_is_not_shown_opens_the_server_below_the_known_part() {
    assert_eq!(
        app("app.get(`/api/${name()}`, f);"),
        ["open /api"],
        "computed"
    );
    assert_eq!(app("app.use('/x', load());"), ["open /x"], "unknown mount");
    assert_eq!(app("app.get(/ab+/, f);"), ["open /"], "regular expression");
    assert_eq!(app("app.use(loadAll());"), ["open /"], "no path at all");
    assert_eq!(app("addRoutes(app);"), ["open /"], "handed to unshown code");
    assert_eq!(
        app("for (const r of all) app.use(r.path, r.router);"),
        ["open /"],
        "a loop over a list"
    );
}

#[test]
fn middleware_that_passes_on_opens_nothing_and_one_that_answers_is_a_route() {
    let quiet = "import cors from 'cors'; import passport from 'passport';
        app.use(cors()); app.use(express.json(), passport.initialize());
        app.use((req, res, next) => { log(req.path); next(); });
        app.use('/admin', needs('admin')); function needs(role) { return (req, res, next) => {
          if (!req.user) return res.status(401).json({}); next(); }; }
        app.use((req, res) => res.status(404).json({ error: 'no' }));
        app.use((err, req, res, next) => res.status(500).json({}));";
    assert_eq!(app(&format!("{quiet} app.get('/a', f);")), ["GET /a"]);
    assert_eq!(
        app("app.use('/hook', (req, res) => { res.json({ ok: true }); });"),
        ["ANY /hook/{anything}"]
    );
    assert_eq!(
        app(
            "app.use((req, res, next) => { if (req.path === '/x') return res.json({}); next(); });"
        ),
        ["open /"],
        "a route in disguise"
    );
    assert_eq!(
        app(
            "import { createProxyMiddleware } from 'http-proxy-middleware';
             app.use('/api', createProxyMiddleware({ target: 'http://other' }));"
        ),
        ["open /api"],
        "a proxy"
    );
}

#[test]
fn a_router_that_is_never_mounted_opens_its_server() {
    let files = [
        (
            "index.ts",
            "import express from 'express'; const app = express(); app.get('/a', f);",
        ),
        (
            "lost.ts",
            "import { Router } from 'express'; const router = Router(); router.get('/b', f);",
        ),
    ];
    assert_eq!(only(&files), ["GET /a", "open /"]);
}

#[test]
fn calls_that_only_look_like_a_server_make_none() {
    let none = side(&[
        (
            "client.ts",
            "import axios from 'axios'; const cache = new Map();
             axios.get('/orders', () => 1); cache.get('/orders', () => 1);",
        ),
        (
            "mock.ts",
            "import { http } from 'msw'; http.get('/orders', () => 1);",
        ),
    ]);
    assert!(none.services.is_empty(), "{none:#?}");
}

#[test]
fn servers_in_test_files_are_left_out() {
    let none = side(&[("app.test.ts", &format!("{APP}app.get('/a', f);"))]);
    assert!(none.services.is_empty(), "{none:#?}");
}

#[test]
fn names_a_package_gives_its_own_files_are_followed() {
    assert_eq!(
        only(&[
            (
                "package.json",
                r##"{"imports":{"#mw/*":"./src/mw/*.js"},"_moduleAliases":{"~":"."}}"##,
            ),
            (
                "src/index.js",
                "const express = require('express'); const { check } = require('~/src/mw');
                 const { log } = require('#mw/log'); const app = express(); app.use(check, log);
                 app.get('/a', f);",
            ),
            (
                "src/mw/index.js",
                "const passport = require('passport');
                 const check = (req, res, next) => { passport.authenticate('jwt')(req, res, next); };
                 module.exports = { check };",
            ),
            (
                "src/mw/log.js",
                "exports.log = (req, res, next) => { next(); };",
            ),
        ]),
        ["GET /a"]
    );
}

#[test]
fn a_middleware_that_may_be_one_of_two_is_harmless_only_when_both_are() {
    let two = |other: &str| {
        app(&format!(
            "import cors from 'cors'; app.use(open ? cors() : {other}); app.get('/a', f);"
        ))
    };
    assert_eq!(two("express.json()"), ["GET /a"]);
    // What is not read may let a request arrive with another method too.
    assert_eq!(two("load()"), ["? /a", "open /"]);
}

#[test]
fn a_dev_proxy_of_the_app_is_no_server() {
    let none = side(&[
        ("package.json", r#"{"dependencies":{"express":"5"}}"#),
        (
            "src/setupProxy.js",
            "module.exports = function (app) { app.use('/api', proxy()); };",
        ),
    ]);
    assert!(none.services.is_empty(), "{none:#?}");
}
