use std::fmt::Write;

use super::{line, lines, only, side};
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
fn lists_of_paths_that_multiply_stop_at_the_limit_of_routes() {
    let list = (0..300).fold(String::new(), |mut all, i| {
        let _ = write!(all, "'p{i}',");
        all
    });
    let source = format!(
        "import {{ NestFactory }} from '@nestjs/core'; import {{ Controller, Get }} from '@nestjs/common';
         NestFactory.create(A);
         @Controller([{list}]) class A {{ @Get([{list}]) all() {{}} }}"
    );
    let side = side(&[("main.ts", &source)]);
    assert_eq!(side.services[0].routes.len(), MAX_ROUTES);
    assert_eq!(side.services[0].over_limit, 300 * 300 - MAX_ROUTES);
}

#[test]
fn modules_and_classes_that_name_each_other_end() {
    let side = side(&[(
        "main.ts",
        "import { NestFactory, RouterModule } from '@nestjs/core'; import { Controller, Get, Module, forwardRef } from '@nestjs/common';
         NestFactory.create(A);
         const list = [forwardRef(() => list)];
         const tree = [{ path: 'x', module: M, children: tree }];
         @Module({ imports: [list, RouterModule.register(tree)], controllers: [C] }) class M {}
         class B extends C { @Get('b') b() {} }
         @Controller('c') class C extends B { @Get('c') c() {} }",
    )]);
    let found = lines(&side.services[0]);
    assert!(found.contains(&"open /".to_string()), "{found:?}");
    assert!(found.contains(&"GET /x/c/c".to_string()), "{found:?}");
}

#[test]
fn python_routers_that_add_each_other_end_and_open_the_server() {
    let side = side(&[
        ("main.py", "from fastapi import FastAPI, APIRouter\nfrom a import a\napp = FastAPI()\napp.include_router(a, prefix='/x')\n"),
        ("a.py", "from fastapi import APIRouter\nfrom b import b\na = APIRouter()\na.include_router(b, prefix='/a')\n@a.get('/end')\ndef end(): ...\n"),
        ("b.py", "from fastapi import APIRouter\nfrom a import a\nb = APIRouter()\nb.include_router(a, prefix='/b')\nb.include_router(a, prefix='/c')\nx = y\ny = x\nb.include_router(x)\n"),
    ]);
    let found = lines(&side.services[0]);
    assert!(found.contains(&"GET /x/end".to_string()), "{found:?}");
    assert!(
        found.iter().any(|l| l.starts_with("open /x/a/b")),
        "{found:?}"
    );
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
fn an_app_that_changes_more_paths_than_the_limit_may_change_all_of_them() {
    let with = |count: usize| {
        let mut source = "from fastapi import APIRouter, Depends, FastAPI\nfrom checks import who\napp = FastAPI()\n@app.post('/last')\ndef last(a: str): return {'b': 1}\n".to_string();
        for i in 0..count {
            let _ = writeln!(source, "r{i} = APIRouter(prefix='/p{i}', dependencies=[Depends(who)])\napp.include_router(r{i})");
        }
        let side = side(&[("main.py", &source)]);
        let service = &side.services[0];
        let last = service.routes.iter().find(|r| line(r).contains("/last"));
        (last.map(line), last.map(|r| r.needs.complete))
    };
    assert_eq!(with(3), (Some("POST /last".to_string()), Some(true)));
    let over = crate::client_server::limits::MAX_CHANGED_PATHS + 1;
    assert_eq!(with(over), (Some("? /last".to_string()), Some(false)));
}

#[test]
fn the_work_on_a_nest_app_grows_with_the_uses_of_it() {
    let steps = |count: usize| {
        let mut source = "import { NestFactory } from '@nestjs/core'; import { Controller, Get, Module, UseGuards } from '@nestjs/common';\nclass Own { canActivate(context) { const request = context.switchToHttp().getRequest(); return !!request.user; } }\n".to_string();
        let mut names = String::new();
        for i in 0..count {
            let _ = writeln!(source, "@UseGuards(Own) @Controller('c{i}') class C{i} {{ @Get() all() {{ return []; }} }}");
            let _ = write!(names, "C{i}, ");
        }
        let _ = writeln!(source, "@Module({{ controllers: [{names}] }}) class M {{}}\nasync function start() {{ const app = await NestFactory.create(M);");
        for i in 0..count {
            let _ = writeln!(source, "app.set('k{i}', 1);");
        }
        source.push_str("await app.listen(3000); }\n");
        let files = [("main.ts".to_string(), source)];
        let (program, unread) = Program::read(&files, |_| true);
        assert!(unread.is_empty(), "{unread:?}");
        let before = program.work.total();
        let found = crate::client_server::server::read(&program, &files, &unread, |_| false);
        assert_eq!(found.services[0].routes.len(), count);
        program.work.total() - before
    };
    let (short, long) = (steps(20), steps(80));
    assert!(long <= short * 5, "{short} steps for 20, {long} for 80");
}

#[test]
fn a_handler_that_hands_its_fields_on_without_end_is_not_called_complete() {
    let with = |count: usize| {
        let mut source = "from fastapi import FastAPI, HTTPException\napp = FastAPI()\n@app.post('/a')\ndef f(q: str, r: str = ''):\n    a0 = q\n".to_string();
        for i in 0..count {
            let _ = writeln!(source, "    a{} = a{i}", i + 1);
        }
        source.push_str("    if not a0:\n        raise HTTPException(400)\n");
        side(&[("main.py", &source)]).services[0].routes[0]
            .needs
            .complete
    };
    // In the order they are written one round is enough.
    assert!(with(4));
    assert!(with(400));
    // Written the other way round every round moves it by one name.
    let back = |count: usize| {
        let mut source = "from fastapi import FastAPI, HTTPException\napp = FastAPI()\n@app.post('/a')\ndef f(q: str, r: str = ''):\n".to_string();
        for i in (0..count).rev() {
            let _ = writeln!(source, "    a{} = a{i}", i + 1);
        }
        source.push_str("    a0 = q\n    if not a0:\n        raise HTTPException(400)\n");
        side(&[("main.py", &source)]).services[0].routes[0]
            .needs
            .complete
    };
    assert!(back(4));
    assert!(!back(20));
}

/// One `try` in the other, each with a refusal of its own: what decides over the outermost holds
/// all the others.
#[test]
fn refusals_inside_each_other_stop_at_a_fixed_number_of_steps() {
    let with = |depth: usize| {
        let mut source = "from fastapi import FastAPI, HTTPException\napp = FastAPI()\n@app.post('/a')\ndef f(q: str):\n".to_string();
        for i in 0..depth {
            let _ = writeln!(source, "{}try:", " ".repeat(4 + i));
        }
        let _ = writeln!(source, "{}log(q)", " ".repeat(4 + depth));
        for i in (0..depth).rev() {
            let space = " ".repeat(4 + i);
            let _ = writeln!(
                source,
                "{space}except A{i}:\n{space} raise HTTPException(400)"
            );
        }
        side(&[("main.py", &source)]).services[0].routes[0]
            .needs
            .complete
    };
    assert!(with(10));
    assert!(!with(300));
}

/// From each change of a name the way up to the function is looked at for conditions.
#[test]
fn changes_inside_each_other_stop_at_a_fixed_number_of_steps() {
    let with = |depth: usize| {
        let mut source = "from fastapi import FastAPI, HTTPException\napp = FastAPI()\n@app.post('/a')\ndef f(q: str):\n".to_string();
        for i in 0..depth {
            let space = " ".repeat(4 + i);
            for name in 0..10 {
                let _ = writeln!(source, "{space}a{i}_{name} = 1");
            }
            let _ = writeln!(source, "{space}with lock:");
        }
        let _ = writeln!(source, "{}pass", " ".repeat(4 + depth));
        source.push_str("    if a0_0:\n        raise HTTPException(400)\n");
        side(&[("main.py", &source)]).services[0].routes[0]
            .needs
            .complete
    };
    assert!(with(10));
    assert!(!with(190));
}

#[test]
fn dependencies_and_modules_past_the_limit_keep_the_safe_reading() {
    let names = |count: usize| {
        let mut source = "from fastapi import FastAPI, Depends\nfrom pydantic import BaseModel\napp = FastAPI()\nclass User(BaseModel):\n    name: str\ndef d0(): ...\n".to_string();
        for i in 0..count {
            let _ = writeln!(source, "def d{}(a = Depends(d{i})): ...", i + 1);
        }
        let _ = writeln!(
            source,
            "@app.post('/a')\ndef f(user: User, a = Depends(d{count})): ..."
        );
        side(&[("main.py", &source)]).services[0].routes[0]
            .needs
            .names
            .len()
    };
    assert_eq!((names(10), names(100)), (1, 0));
    let found = |count: usize| {
        let mut source = "import { NestFactory } from '@nestjs/core'; import { Controller, Get, Module } from '@nestjs/common';\nNestFactory.create(M0);\n@Controller('gone') class G { @Get() all() {} }\n".to_string();
        let list = "null,".repeat(count);
        let _ = writeln!(source, "@Module({{ imports: [{list}] }}) class M0 {{}}");
        lines(&side(&[("main.ts", &source)]).services[0])
    };
    assert_eq!(found(10), ["open /gone"]);
    assert_eq!(found(100_001), ["GET /gone", "open /"]);
}
