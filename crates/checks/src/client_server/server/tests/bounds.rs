use std::fmt::Write;

use super::{lines, only, side};
use crate::client_server::limits::MAX_ROUTES;
use crate::client_server::server::routers::Routers;
use crate::client_server::syntax::Program;

const HEAD: &str = "import express from 'express'; const app = express();\n";

#[test]
fn routes_past_the_limit_are_counted_and_not_lost() {
    let mut source = HEAD.to_string();
    for i in 0..MAX_ROUTES + 7 {
        let _ = writeln!(source, "app.get('/r{i}', f);");
    }
    let side = side(&[("a.ts", &source)]);
    assert_eq!(side.services[0].routes.len(), MAX_ROUTES);
    assert_eq!(side.services[0].over_limit, 7);
}

#[test]
fn routers_that_mount_each_other_end_and_open_the_server() {
    let side = side(&[(
        "a.ts",
        "import express, { Router } from 'express'; const app = express();
         const a = Router(); const b = Router(); app.use('/x', a); a.use('/a', b); b.use('/b', a);
         a.get('/end', f);",
    )]);
    let lines = lines(&side.services[0]);
    assert!(lines.contains(&"GET /x/end".to_string()), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.starts_with("open /x/a/b")),
        "{lines:?}"
    );
}

#[test]
fn a_router_that_mounts_the_next_one_twice_stops_at_a_fixed_number_of_visits() {
    let mut source =
        "import express, { Router } from 'express'; const app = express();\n".to_string();
    for i in 0..8 {
        let _ = writeln!(source, "const r{i} = Router();");
    }
    source.push_str("app.use(r0);\n");
    for i in 0..7 {
        for copy in 0..6 {
            let _ = writeln!(source, "r{i}.use('/{copy}', r{});", i + 1);
        }
    }
    source.push_str("r7.get('/end', f);\n");
    let side = side(&[("a.ts", &source)]);
    let service = &side.services[0];
    assert!(service.routes.len() <= MAX_ROUTES);
    assert!(!service.opens.is_empty(), "what was left out is said");
}

#[test]
fn a_file_too_deep_to_read_opens_its_server_and_keeps_its_address() {
    let deep = format!("router.use({}1{});", "(".repeat(500), ")".repeat(500));
    let express = "import express from 'express'; const app = express(); app.get('/a', f);";
    assert_eq!(
        only(&[("a.ts", express), ("b.ts", &deep)]),
        ["GET /a", "open /"]
    );
    assert_eq!(
        only(&[
            ("package.json", r#"{"dependencies":{"next":"16"}}"#),
            ("app/api/a/route.ts", &deep),
            ("pages/api/b.ts", &deep),
        ]),
        ["? /api/a", "? /api/b"]
    );
}

#[test]
fn the_work_grows_with_the_length_of_a_chain_and_not_faster() {
    let steps = |links: usize| {
        let mut source = "import { Hono } from 'hono'; const app = new Hono()".to_string();
        for i in 0..links {
            let _ = write!(source, ".get('/r{i}', f)");
        }
        source.push(';');
        let files = [("a.ts".to_string(), source)];
        let (program, unread) = Program::read(&files, |_| true);
        assert!(unread.is_empty(), "{unread:?}");
        let before = program.work.total();
        let _ = Routers::read(&program);
        program.work.total() - before
    };
    let (short, long) = (steps(30), steps(120));
    assert!(long <= short * 5, "{short} steps for 30, {long} for 120");
}

#[test]
fn the_work_of_a_long_handler_and_a_long_middleware_grows_with_their_length() {
    let steps = |lines: usize| {
        let mut source = HEAD.to_string();
        source.push_str("app.use((req, res, next) => {\n");
        for i in 0..lines {
            let _ = writeln!(
                source,
                "if (is{i}(req.user)) return res.redirect('/login');"
            );
        }
        source.push_str("next(); });\napp.post('/a', (req, res) => {\n");
        for i in 0..lines {
            let _ = writeln!(source, "if (!req.body.f{i}) return res.status(400).end();");
        }
        source.push_str("res.json({ b: 1 }); });\n");
        let files = [("a.ts".to_string(), source)];
        let (program, unread) = Program::read(&files, |_| true);
        assert!(unread.is_empty(), "{unread:?}");
        let before = program.work.total();
        let _ = crate::client_server::server::read(&program, &files, &unread, |_| false);
        program.work.total() - before
    };
    let (short, long) = (steps(20), steps(80));
    assert!(long <= short * 5, "{short} steps for 20, {long} for 80");
}

#[test]
fn the_search_for_the_port_looks_at_a_function_once_for_each_step_it_has_left() {
    // Each function calls every other one.
    let steps = |size: usize| {
        let mut source = HEAD.to_string();
        for i in 0..size {
            let calls: String = (0..size).map(|j| format!("f{j}(req);")).collect();
            let _ = writeln!(source, "function f{i}(req) {{ {calls} }}");
        }
        source.push_str("import http from 'http'; http.createServer(f0).listen(4000);\n");
        let files = [("a.ts".to_string(), source)];
        let (program, unread) = Program::read(&files, |_| true);
        assert!(unread.is_empty(), "{unread:?}");
        let before = program.work.total();
        let side = crate::client_server::server::read(&program, &files, &unread, |_| false);
        assert!(side.services[0].ports.is_empty());
        program.work.total() - before
    };
    let (short, long) = (steps(5), steps(10));
    // Four times the code, and never the power of the steps.
    assert!(long <= short * 5, "{short} steps for 5, {long} for 10");
}

#[test]
fn a_server_that_goes_round_between_functions_is_followed_once() {
    let steps = |size: usize| {
        let mut source = HEAD.to_string();
        for i in 0..size {
            let calls: String = (0..size).map(|j| format!("f{j}(server);")).collect();
            let _ = writeln!(
                source,
                "function f{i}(server) {{ {calls} server.listen(4000); }}"
            );
        }
        source.push_str("function start(server) { f0(server); }\n");
        source.push_str("start(other);\n");
        let files = [("a.ts".to_string(), source)];
        let (program, unread) = Program::read(&files, |_| true);
        assert!(unread.is_empty(), "{unread:?}");
        let before = program.work.total();
        let side = crate::client_server::server::read(&program, &files, &unread, |_| false);
        assert!(side.services[0].ports.is_empty());
        program.work.total() - before
    };
    let (short, long) = (steps(5), steps(10));
    // Twice as many servers listen, each looked up in four times as many calls.
    assert!(long <= short * 9, "{short} steps for 5, {long} for 10");
}
