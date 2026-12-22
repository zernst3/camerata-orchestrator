//! Nest, FastAPI and Supabase functions: what stands between the call and the handler. Each step
//! is known, or the server is open there, the method is not shown or the fields may be others.

use super::fields::shown;
use super::{lines, only, route, side};

const NEST: &str = "import { Controller, Get, Post, Body, Res, Param, Module, Injectable, UseGuards, UseInterceptors, UsePipes, SetMetadata, HttpCode, applyDecorators, ValidationPipe } from '@nestjs/common'; import { NestFactory, HttpAdapterHost, APP_GUARD, APP_INTERCEPTOR, APP_PIPE } from '@nestjs/core'; import { AuthGuard } from '@nestjs/passport'; import { IsString, IsOptional, ValidateNested, IsEmpty } from 'class-validator';\n";

fn nest(setup: &str, class: &str, method: &str, more: &str) -> Vec<(String, String)> {
    let start = format!("{NEST}async function start() {{ const app = await NestFactory.create(M); app.useGlobalPipes(new ValidationPipe()); {setup} await app.listen(3000); }}\nstart();");
    let code = format!("{NEST}{more}\nclass Dto {{ @IsString() a: string; }}\n{class} @Controller('x') class A {{ {method} @Post() add(@Body() dto: Dto) {{ return {{ b: 1 }}; }} }}");
    [
        ("package.json", r#"{"dependencies":{"@nestjs/core":"11"}}"#),
        ("main.ts", &start),
        ("x.ts", &code),
    ]
    .map(|(path, text)| (path.to_string(), text.to_string()))
    .to_vec()
}

/// The addresses, the needed fields and the fields of the answer.
fn seen(files: &[(String, String)]) -> String {
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let found = route(&files);
    format!(
        "{} | {} | {}",
        only(&files).join(", "),
        shown(&found.needs),
        shown(&found.gives)
    )
}

const PLAIN: &str = "POST /x | a | b";

#[test]
fn a_nest_step_that_is_known_changes_nothing() {
    for (setup, class, method, more) in [
        ("", "", "", ""),
        ("", "@UseGuards(AuthGuard('jwt'))", "", ""),
        ("", "", "@HttpCode(200)", ""),
        ("", "@UseGuards(Own)", "", "class Own extends AuthGuard('jwt') {}"),
        ("", "@UseGuards(Own)", "", "class Own { canActivate(context) { const roles = this.reflector.get('roles', context.getHandler()); const request = context.switchToHttp().getRequest(); request.user = find(request.headers.authorization); return roles.includes(request.user.role); } }"),
        ("", "@Roles('a')", "", "const Roles = (...all) => SetMetadata('roles', all);"),
        ("", "", "@Auth()", "const Auth = () => applyDecorators(SetMetadata('a', 1), HttpCode(200));"),
        ("", "", "", "import { ThrottlerGuard } from '@nestjs/throttler'; const guard = { provide: APP_GUARD, useClass: ThrottlerGuard };"),
        ("app.useGlobalGuards(new AuthGuard('jwt'));", "", "", ""),
        ("app.useGlobalFilters(new Errors(app.get(HttpAdapterHost)));", "", "", ""),
        ("const port = app.get(Config).port; app.useLogger(app.get(Logger));", "", "", ""),
    ] {
        assert_eq!(seen(&nest(setup, class, method, more)), PLAIN, "{setup} {class} {method} {more}");
    }
}

#[test]
fn a_nest_guard_or_interceptor_that_is_not_read_may_change_the_fields() {
    let guard = "@Injectable() class Fill { canActivate(context) { context.switchToHttp().getRequest().body.a = 'x'; return true; } }";
    for (setup, class, method, more) in [
        ("", "@UseGuards(Fill)", "", guard),
        ("", "", "@UseGuards(Fill)", guard),
        ("", "@UseGuards(Own)", "", "class Own { canActivate(context) { fill(context); return true; } }"),
        ("", "@UseGuards(Own)", "", "class Own { canActivate(context) { return check(context.getArgs()); } }"),
        ("", "@UseGuards(Own)", "", "import { Kit } from 'some-package'; class Own extends Kit { canActivate(context) { return true; } }"),
        ("app.useGlobalGuards(new Fill());", "", "", ""),
        ("", "", "", "const own = { provide: APP_GUARD, useClass: Fill };"),
        ("", "@UseInterceptors(Fill)", "", ""),
        ("app.useGlobalInterceptors(new Fill());", "", "", ""),
        ("", "", "", "const own = { provide: APP_INTERCEPTOR, useClass: Fill };"),
        ("", "", "@Wrapped()", "const Wrapped = () => applyDecorators(UseInterceptors(Fill));"),
        ("", "", "@Wrapped()", "const Wrapped = () => (target, key, descriptor) => { descriptor.value = async () => ({ c: 1 }); };"),
        ("", "", "@Checked()", "import { Checked } from 'some-package';"),
        ("", "", "", "const own = { provide: APP_PIPE, useClass: Fill };"),
    ] {
        let found = seen(&nest(setup, class, method, more));
        assert!(found.contains("|  and more |"), "{setup} {class} {method} {more}: {found}");
    }
}

#[test]
fn a_nest_step_that_may_add_an_address_opens_the_server() {
    for (setup, class, method, more) in [
        ("", "", "@Extra()", "import { Extra } from 'some-package';"),
        ("", "", "@Named('y')", "const Named = (path) => (target, key, descriptor) => { Reflect.defineMetadata('path', path, descriptor.value); };"),
        ("", "", "@applyDecorators(...all)", ""),
        ("addRoutes(app);", "", "", ""),
        ("const kept = { app }; more(kept);", "", "", ""),
        ("const [a] = [app]; a.use(proxy);", "", "", ""),
        ("app.getHttpServer().on('request', f);", "", "", ""),
        ("app.getHttpAdapter().getInstance().addHook('onRequest', f);", "", "", ""),
        ("new Admin(app.getHttpAdapter());", "", "", ""),
        ("import('./x').then((m) => m.add(app));", "", "", ""),
        ("app.register(require('some-plugin'));", "", "", ""),
        ("bull.setup(app);", "", "", "import * as bull from '@nestjs/other';"),
    ] {
        let found = seen(&nest(setup, class, method, more));
        assert!(found.contains("open /"), "{setup} {class} {method} {more}: {found}");
    }
}

#[test]
fn a_nest_middleware_changes_what_it_changes_on_express() {
    for (body, expected) in [
        ("req.user = 1; next();", "POST /x | a | b"),
        ("req.body.a = 1; next();", "POST /x |  and more | b"),
        ("req.method = 'PUT'; next();", "? /x | a | b"),
        (
            "const send = res.json.bind(res); res.json = (all) => send({ data: all }); next();",
            "POST /x | a | b and more",
        ),
    ] {
        let files = nest(
            &format!("app.use((req, res, next) => {{ {body} }});"),
            "",
            "",
            "",
        );
        assert_eq!(seen(&files), expected, "{body}");
    }
}

#[test]
fn a_nest_property_is_needed_only_when_its_check_refuses_a_missing_one() {
    let needs = |rules: &str| {
        let code = format!("{NEST}class Dto {{ {rules} a: string; }}\n@Controller('x') class A {{ @Post() add(@Body() dto: Dto) {{}} }}");
        let start = format!("{NEST}const app = await NestFactory.create(M); app.useGlobalPipes(new ValidationPipe({{ whitelist: true, transform: true }})); await app.listen(3000);");
        let found = route(&[("main.ts", &start), ("x.ts", &code)]);
        shown(&found.needs)
    };
    assert_eq!(needs("@IsString()"), "a");
    assert_eq!(needs("@IsString({ message: 'no' })"), "a");
    assert_eq!(needs("@IsOptional() @IsString()"), "");
    for rules in [
        "@ValidateNested()",
        "@IsEmpty()",
        "@IsString({ groups: ['a'] })",
        "@IsString(options)",
    ] {
        assert!(!needs(rules).starts_with('a'), "{rules}: {}", needs(rules));
    }
}

#[test]
fn a_nest_class_or_a_response_taken_by_the_method_does_not_name_the_whole_answer() {
    let gives = |method: &str| {
        let code = format!(
            "{NEST}class Cat {{ b: number; }}\n@Controller('x') class A {{ @Get() all{method} }}"
        );
        let start =
            format!("{NEST}const app = await NestFactory.create(M); await app.listen(3000);");
        shown(&route(&[("main.ts", &start), ("x.ts", &code)]).gives)
    };
    assert_eq!(gives("() { return { b: 1 }; }"), "b");
    assert_eq!(
        gives("(): Cat { return { b: 1, ...this.more() }; }"),
        "b and more"
    );
    assert_eq!(
        gives("(@Param('id') id, @Res() res) { res.json({ c: 1 }); }"),
        " and more"
    );
}

const FAST: &str = "from fastapi import FastAPI, APIRouter, Depends, Request, Response, Body\nfrom fastapi.responses import JSONResponse, RedirectResponse\nfrom pydantic import BaseModel, Field, field_validator, ConfigDict\n";

/// A FastAPI server with one address that needs `a` and gives `b`.
fn fast(before: &str, after: &str) -> String {
    let files = [(
        "main.py".to_string(),
        format!("{FAST}app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\n{before}\nclass Item(BaseModel):\n    a: str\n\n@app.post('/x')\ndef add(item: Item):\n    return {{'b': 1}}\n{after}\n"),
    )];
    seen(&files)
}

#[test]
fn a_fastapi_middleware_is_harmless_only_when_it_hands_on() {
    let own = |body: &str| {
        fast(
            &format!(
                "@app.middleware('http')\nasync def m(request: Request, call_next):\n    {body}\n"
            ),
            "",
        )
    };
    for harmless in [
        "return await call_next(request)",
        "response = await call_next(request)\n    response.headers['x'] = '1'\n    return response",
        "if not request.headers.get('x'):\n        return JSONResponse({'e': 1}, status_code=401)\n    return await call_next(request)",
        "request.state.user = 1\n    print(request.url)\n    response = await call_next(request)\n    return response",
    ] {
        assert_eq!(own(harmless), PLAIN, "{harmless}");
    }
    for moves in [
        "if request.url.path == '/ping':\n        return JSONResponse({})\n    return await call_next(request)",
        "return await proxy(request)",
        "if request.headers.get('x'): return JSONResponse({}, status_code=200)\n    return await call_next(request)",
        "if request.headers.get('x'): return Response(status_code=status.HTTP_302_FOUND)\n    return await call_next(request)",
        "answer = find(request)\n    if answer:\n        return answer\n    return await call_next(request)",
        "request.scope['path'] = '/v1' + request.url.path\n    return await call_next(request)",
        "return await call_next(change(request))",
        "return RedirectResponse('/x')",
    ] {
        assert!(own(moves).contains("open /"), "{moves}: {}", own(moves));
    }
    let wraps = own("response = await call_next(request)\n    return wrap(response)");
    assert!(
        wraps.contains("open /") || wraps.ends_with("and more"),
        "{wraps}"
    );
}

#[test]
fn a_fastapi_middleware_class_is_known_by_its_package() {
    for harmless in [
        "from fastapi.middleware.cors import CORSMiddleware\napp.add_middleware(CORSMiddleware, allow_origins=['*'])",
        "from starlette.middleware.gzip import GZipMiddleware\napp.add_middleware(GZipMiddleware)",
        "from starlette.middleware.base import BaseHTTPMiddleware\nclass M(BaseHTTPMiddleware):\n    async def dispatch(self, request, call_next):\n        return await call_next(request)\napp.add_middleware(M)",
    ] {
        assert_eq!(fast(harmless, ""), PLAIN, "{harmless}");
    }
    for not_read in [
        "from some_package import ProxyMiddleware\napp.add_middleware(ProxyMiddleware)",
        "class M:\n    def __init__(self, app): self.app = app\n    async def __call__(self, scope, receive, send):\n        await self.app(scope, receive, send)\napp.add_middleware(M)",
        "from starlette.middleware.wsgi import WSGIMiddleware\napp.add_middleware(WSGIMiddleware)",
    ] {
        let found = fast(not_read, "");
        assert!(found.contains("open /") && found.contains("? /x") && found.contains("|  and more |"), "{not_read}: {found}");
    }
}

#[test]
fn a_fastapi_app_is_known_only_where_every_use_is() {
    for harmless in [
        "import uvicorn\nuvicorn.run(app, port=8000)",
        "from fastapi.testclient import TestClient\nclient = TestClient(app)",
        "from mangum import Mangum\nhandler = Mangum(app)",
        "app.state.x = 1\napp.dependency_overrides[a] = b\nprint(app.title)",
    ] {
        assert_eq!(fast("", harmless), PLAIN, "{harmless}");
    }
    for not_read in [
        "from admin import init\ninit(app)",
        "from gateway import run\nrun(app)",
        "app.router.routes.append(more)",
        "app.routes.extend(more)",
        "kept = {'app': app}\nadd(kept)",
        "apps = [app]\nadd(apps)",
        "app.router.route_class = Own",
        "setattr(app, 'x', 1)",
        "app.middleware_stack = proxy",
    ] {
        let found = fast("", not_read);
        assert!(found.contains("open /"), "{not_read}: {found}");
    }
}

#[test]
fn a_setting_of_fastapi_that_is_not_known_counts() {
    let with = |settings: &str| {
        let text = format!("{FAST}class Item(BaseModel):\n    a: str\n\ndef f(): ...\napp = FastAPI(docs_url=None, redoc_url=None, openapi_url=None{settings})\n@app.post('/x')\ndef add(item: Item):\n    return {{'b': 1}}\n");
        seen(&[("main.py".to_string(), text)])
    };
    for harmless in [
        "",
        ", title='x', lifespan=run",
        ", description=d(), version='1'",
    ] {
        assert_eq!(with(harmless), PLAIN, "{harmless}");
    }
    for not_read in [
        ", middleware=[Middleware(Proxy)]",
        ", routes=more",
        ", **settings",
    ] {
        assert!(
            with(not_read).contains("open /"),
            "{not_read}: {}",
            with(not_read)
        );
    }
    assert_eq!(
        with(", default_response_class=Wrapped"),
        "POST /x | a | b and more"
    );
    assert_eq!(
        with(", dependencies=[Depends(f)]"),
        "POST /x | a and more | b"
    );
}

#[test]
fn a_decorator_or_a_model_of_python_that_is_not_known_leaves_the_fields_open() {
    let with = |model: &str, route: &str, below: &str| {
        let text = format!("{FAST}app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\nclass Item(BaseModel):\n    {model}\n\n@app.post('/x'{route})\n{below}def add(item: Item):\n    return {{'b': 1}}\n");
        seen(&[("main.py".to_string(), text)])
    };
    for (model, route, below) in [
        ("a: str", "", ""),
        (
            "a: str = Field(..., min_length=1)",
            ", status_code=201, tags=['a']",
            "",
        ),
        (
            "\"\"\"An item.\"\"\"\n    a: str\n    model_config = ConfigDict(from_attributes=True)",
            "",
            "",
        ),
        (
            "a: str\n    @field_validator('a')\n    @classmethod\n    def check(cls, v): return v",
            "",
            "",
        ),
        ("a: str\n    def label(self): return self.a", "", ""),
    ] {
        assert_eq!(with(model, route, below), PLAIN, "{model} {route} {below}");
    }
    for (model, route, below) in [
        (
            "a: str\n    @field_validator('a', mode=mode)\n    def fill(cls, v): return v",
            "",
            "",
        ),
        (
            "a: str\n    @own_validator\n    def fill(cls, v): return v",
            "",
            "",
        ),
        ("a: str\n    model_config = settings", "", ""),
        (
            "a: str\n    model_config = ConfigDict(alias_generator=camel)",
            "",
            "",
        ),
        ("a: str\n    model_config = ConfigDict(**settings)", "", ""),
        ("a: str = Field(..., exclude=True)", "", ""),
        ("a: str = Field(..., **more)", "", ""),
        ("a: str", "", "@fill_in\n"),
    ] {
        let found = with(model, route, below);
        assert!(
            found.contains("|  and more |"),
            "{model} {route} {below}: {found}"
        );
    }
    for (route, below) in [
        ("", "@wrapped\n"),
        (", response_class=Own", ""),
        (", **settings", ""),
        (", response_model_by_alias=False", ""),
    ] {
        let found = with("a: str", route, below);
        assert!(found.ends_with(" and more"), "{route} {below}: {found}");
    }
}

#[test]
fn a_router_that_a_function_gets_and_nobody_shows_who_calls_it_opens_the_server() {
    let with = |code: &str| {
        only(&[(
            "main.py",
            &format!(
                "{FAST}app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\n{code}\n"
            ),
        )])
    };
    assert_eq!(
        with("def add(target):\n    @target.get('/y')\n    def y(): ...\nadd(app)"),
        ["GET /y"]
    );
    assert_eq!(
        with("def add(target):\n    @target.get('/y')\n    def y(): ...\nPLUGINS = [add]"),
        ["open /"]
    );
    assert_eq!(
        with("def add(target):\n    target.include_router(more)\nPLUGINS = [add]"),
        ["open /"]
    );
    // Reading a dictionary registers nothing.
    assert!(
        !with("@app.get('/a')\ndef a(): ...\ndef read(data):\n    return data.get('/x')")
            .contains(&"open /".to_string())
    );
}

#[test]
fn a_supabase_function_with_an_app_and_another_handler_is_open() {
    let with = |code: &str| {
        let side = side(&[("supabase/functions/shop/index.ts", code)]);
        side.services.iter().flat_map(lines).collect::<Vec<_>>()
    };
    assert_eq!(
        with("import { Hono } from 'hono'; const app = new Hono(); app.get('/shop/a', f); Deno.serve(app.fetch);"),
        ["GET /shop/a"]
    );
    for code in [
        "import { Hono } from 'hono'; const app = new Hono(); app.get('/shop/a', f); Deno.serve((req) => { if (is(req)) return own(req); return app.fetch(req); });",
        "import express from 'npm:express'; const app = express(); app.get('/shop/a', f); Deno.serve((req) => handle(req));",
        "import { Hono } from 'hono'; const app = new Hono(); app.get('/shop/a', f); Deno.serve(app.fetch); Deno.serve({ port: 2 }, other);",
    ] {
        let found = with(code);
        assert!(found.iter().any(|l| l.starts_with("open /shop") || l.ends_with("/shop/{anything}")), "{code}: {found:?}");
    }
}

#[test]
fn what_is_done_to_one_fastapi_app_does_not_change_the_one_beside_it() {
    let side = side(&[
        ("main.py", "from fastapi import FastAPI\nfrom plugin import plugins\napp = FastAPI()\n@app.post('/a')\ndef a(name: str): return {'b': 1}\nfor path, one in plugins.items():\n    app.mount(path='/plugins' + path, app=one)\n"),
        ("plugin.py", "from fastapi import FastAPI\nextra = FastAPI()\n@extra.get('/c')\ndef c(): return {'d': 1}\nplugins = {'/one': extra}\n"),
    ]);
    let found: Vec<String> = side.services.iter().flat_map(lines).collect();
    assert!(found.contains(&"POST /a".to_string()), "{found:?}");
    // The app in the dictionary goes to code that is not read.
    assert!(found.contains(&"? /c".to_string()), "{found:?}");
    assert!(found.contains(&"open /".to_string()), "{found:?}");
}
