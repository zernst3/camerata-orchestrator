use super::{lines, only, route, side};
use crate::client_server::server::Framework;

const HEAD: &str = "from fastapi import FastAPI, APIRouter, Depends, Query, Body, Form, Header, Request, Response, HTTPException\nfrom pydantic import BaseModel, Field\napp = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\n";

fn app(code: &str) -> Vec<String> {
    only(&[("main.py", &format!("{HEAD}{code}"))])
}

#[test]
fn decorators_and_their_methods_make_the_addresses() {
    assert_eq!(
        app("@app.get('/items')\ndef a(): ...\n@app.post(\"/items/{item_id}\")\nasync def b(item_id: int): ...\n@app.delete(path='/files/{p:path}')\ndef c(): ...\n"),
        ["DELETE /files/{anything}", "GET /items", "POST /items/{value}"]
    );
    assert_eq!(
        app("@app.api_route('/a', methods=['POST', 'PUT'])\ndef a(): ...\n@app.api_route('/b')\ndef b(): ...\n@app.api_route('/c', methods=METHODS)\ndef c(): ...\napp.add_api_route('/d', a)\napp.add_api_route('/e', a, methods=['PATCH'])\n"),
        ["? /c", "GET /b", "GET /d", "PATCH /e", "POST|PUT /a"]
    );
    assert_eq!(
        app("@app.get('/a')\n@app.get('/b')\ndef a(): ...\n"),
        ["GET /a", "GET /b"],
        "two addresses for one function"
    );
}

#[test]
fn what_is_no_route_adds_nothing() {
    assert_eq!(
        app("from cachetools import cache\n@app.get('/a')\ndef a(): ...\n@app.websocket('/ws')\nasync def ws(s): ...\n@app.on_event('startup')\ndef s(): ...\n@app.exception_handler(ValueError)\ndef e(r, x): ...\n@cache.get('/no')\ndef n(): ...\nd = {}\nd.get('/x')\n"),
        ["GET /a"]
    );
    let flask = side(&[(
        "main.py",
        "from flask import Flask\napp = Flask(__name__)\n@app.get('/a')\ndef a(): ...\n",
    )]);
    assert!(flask.services.is_empty(), "{flask:?}");
}

#[test]
fn prefixes_join_through_files_and_a_router_may_be_added_twice() {
    let files = [
        ("backend/requirements.txt", "fastapi\n"),
        ("backend/app/__init__.py", ""),
        ("backend/app/main.py", "from fastapi import FastAPI\nfrom app.api import api_router\nfrom .routers import items, users as people\nfrom app.config import PREFIX\napp = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\napp.include_router(api_router, prefix=f'{PREFIX}/v1')\napp.include_router(items.router)\napp.include_router(people.router, prefix='/admin')\n"),
        ("backend/app/config.py", "PREFIX = '/api'\n"),
        ("backend/app/api/__init__.py", "from .main import api_router\n"),
        ("backend/app/api/main.py", "from fastapi import APIRouter\nfrom app.routers.items import router as items_router\napi_router = APIRouter()\napi_router.include_router(items_router, prefix='/shop')\n"),
        ("backend/app/routers/__init__.py", ""),
        ("backend/app/routers/items.py", "import fastapi\nrouter = fastapi.APIRouter(prefix='/items', tags=['a'])\n@router.get('')\ndef all(): ...\n@router.get('/{id}')\ndef one(id): ...\n"),
        ("backend/app/routers/users.py", "from fastapi import APIRouter as R\nrouter: R = R(prefix='/users')\n@router.put('/me')\ndef me(): ...\n"),
    ];
    let side = side(&files);
    assert_eq!(side.services.len(), 1, "{side:#?}");
    assert_eq!(side.services[0].folder, "backend");
    assert!(side.services[0].frameworks.contains(&Framework::FastApi));
    assert_eq!(
        lines(&side.services[0]),
        [
            "GET /api/v1/shop/items",
            "GET /api/v1/shop/items/{value}",
            "GET /items",
            "GET /items/{value}",
            "PUT /admin/users/me"
        ]
    );
}

#[test]
fn an_app_made_by_a_function_and_one_handed_to_functions_are_read() {
    assert_eq!(
        only(&[
            ("api/__init__.py", ""),
            ("api/main.py", "from fastapi import FastAPI\nfrom api.setup import register\nfrom api.items import get_router\ndef create_app() -> FastAPI:\n    app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\n    register(app)\n    app.include_router(get_router(), prefix='/b')\n    return app\napp = create_app()\n@app.get('/late')\ndef late(): ...\n"),
            ("api/setup.py", "def register(target):\n    @target.get('/a')\n    def a(): ...\n"),
            ("api/items.py", "from fastapi import APIRouter\ndef get_router():\n    r = APIRouter()\n    @r.get('/x')\n    def x(): ...\n    return r\n"),
        ]),
        ["GET /a", "GET /b/x", "GET /late"]
    );
}

#[test]
fn what_is_not_shown_opens_the_server_below_what_is() {
    assert_eq!(app("r = APIRouter()\n@r.get('/a')\ndef a(): ...\napp.include_router(r, prefix=settings.PREFIX)\n"), ["open /"]);
    assert_eq!(app("r = APIRouter(prefix='/r')\n@r.get(NAME)\ndef a(): ...\n@r.get('/b')\ndef b(): ...\napp.include_router(r, prefix='/v1')\n"), ["GET /v1/r/b", "open /v1/r"]);
    assert_eq!(
        app("from other import thing\napp.include_router(thing, prefix='/v1')\n"),
        ["open /v1"]
    );
    assert_eq!(app("from starlette.staticfiles import StaticFiles\napp.mount('/static', StaticFiles(directory='s'))\napp.frontend('/', directory='dist')\napp.mount('/sub', other)\n"), ["open /sub"], "files are no addresses");
    assert_eq!(app("sub = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\n@sub.get('/a')\ndef a(): ...\napp.mount('/sub', sub)\n"), ["GET /sub/a"]);
    assert_eq!(app("a = APIRouter()\n@a.get('/a')\ndef f(): ...\nfor r in [a]:\n    app.include_router(r, prefix='/v')\n"), ["open /", "open /v"]);
    assert_eq!(app("setup_admin(app)\n"), ["open /"]);
    assert_eq!(app("import uvicorn\nfrom fastapi.middleware.cors import CORSMiddleware\napp.add_middleware(CORSMiddleware)\n@app.get('/a')\ndef a(): ...\nuvicorn.run(app, port=1)\n"), ["GET /a"]);
    assert_eq!(
        app("lonely = APIRouter()\n@lonely.get('/a')\ndef f(): ...\n"),
        ["open /"],
        "nobody adds it as far as the code shows"
    );
    assert_eq!(app("if x:\n    r = APIRouter(prefix='/a')\nelse:\n    r = APIRouter(prefix='/b')\n@r.get('/x')\ndef f(): ...\napp.include_router(r)\n"), ["open /"]);
}

#[test]
fn one_unknown_prefix_is_one_opening() {
    let side = side(&[(
        "main.py",
        &format!("{HEAD}a = APIRouter()\nb = APIRouter()\n@b.get('/b')\ndef f(): ...\na.include_router(b)\n@a.get('/a')\ndef g(): ...\napp.include_router(a, prefix=settings.PREFIX)\n"),
    )]);
    assert_eq!(side.services[0].opens.len(), 1, "{side:#?}");
}

#[test]
fn a_prefix_that_the_environment_may_change_is_not_shown_and_a_constant_is() {
    let with = |config: &str| {
        only(&[
            ("api/config.py", config),
            ("api/main.py", "from fastapi import FastAPI, APIRouter\nfrom .config import settings\nr = APIRouter()\n@r.get('/a')\ndef a(): ...\napp = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\napp.include_router(r, prefix=settings.PREFIX)\n"),
        ])
    };
    assert_eq!(
        with("class Config:\n    PREFIX = '/v1'\nsettings = Config()\n"),
        ["GET /v1/a"]
    );
    assert_eq!(with("from pydantic_settings import BaseSettings\nclass Config(BaseSettings):\n    PREFIX: str = '/v1'\nsettings = Config()\n"), ["open /"]);
}

#[test]
fn the_pages_fastapi_adds_by_itself_are_answered() {
    assert_eq!(
        only(&[("main.py", "from fastapi import FastAPI\napp = FastAPI(redoc_url=None, docs_url='/help')\n@app.get('/a')\ndef a(): ...\n")]),
        ["GET /a", "open /help", "open /openapi.json"]
    );
}

#[test]
fn a_known_root_path_counts_with_and_without_and_an_unknown_one_opens() {
    let with = |root: &str| {
        only(&[("main.py", &format!("from fastapi import FastAPI\napp = FastAPI(root_path={root}, docs_url=None, redoc_url=None, openapi_url=None)\n@app.get('/a')\ndef a(): ...\n"))])
    };
    assert_eq!(with("'/api'"), ["GET /a", "GET /api/a"]);
    assert_eq!(with("root()"), ["GET /a", "open /"]);
}

fn fields(code: &str) -> (String, String) {
    let found = route(&[("main.py", &format!("{HEAD}{code}"))]);
    let shown = |f: &crate::client_server::fields::Fields| {
        let names: Vec<&str> = f.names.iter().map(String::as_str).collect();
        format!("{}{}", names.join(" "), if f.complete { "" } else { " +" })
    };
    (shown(&found.needs), shown(&found.gives))
}

#[test]
fn a_model_names_what_is_needed() {
    let model = "class Base(BaseModel):\n    size: int\nclass Item(Base):\n    name: str\n    note: str | None = None\n    price: float = Field(gt=0)\n    kind: str = Field(default='a')\n    tax: float = Field(..., gt=0)\n    age: int = Field(3)\n    maybe: Optional[str]\n";
    let handler = "@app.post('/a')\ndef a(item: Item): ...\n";
    assert_eq!(
        fields(&format!("{model}{handler}")).0,
        "name price size tax +"
    );
    let plain = "class Item(BaseModel):\n    name: str\n    note: str = ''\n";
    assert_eq!(fields(&format!("{plain}{handler}")).0, "name");
    // An alias changes the names on the wire.
    for alias in [
        "    model_config = ConfigDict(alias_generator=to_camel)\n",
        "    class Config:\n        alias_generator = to_camel\n",
        "    other: str = Field(alias='x')\n",
    ] {
        assert_eq!(
            fields(&format!("{plain}{alias}{handler}")).0,
            " +",
            "{alias}"
        );
    }
    assert_eq!(
        fields(&format!(
            "{plain}    @model_validator(mode='before')\n    def fill(cls, v): return v\n{handler}"
        ))
        .0,
        " +"
    );
    assert_eq!(
        fields(&format!("class Item(Unknown):\n    name: str\n{handler}")).0,
        " +"
    );
}

#[test]
fn plain_parameters_name_what_the_query_needs() {
    let needs = |parameters: &str| {
        fields(&format!("class Item(BaseModel):\n    name: str\n@app.get('/a/{{id}}')\ndef a({parameters}): ...\n")).0
    };
    assert_eq!(needs("id: int, page: int, size: int = 10"), "page");
    assert_eq!(
        needs("id: int, request: Request, token: str = Header()"),
        ""
    );
    assert_eq!(
        needs("id: int, q: str = Query(...), r: str = Query(None), s: Annotated[str, Query()]"),
        "q s"
    );
    assert_eq!(needs("id: int, db = Depends(get_db)"), " +");
    assert_eq!(
        needs("id: int, user: str = Form(), item: str = Body(...)"),
        "item user"
    );
    assert_eq!(
        needs("a: Item, b: Item"),
        "a b",
        "two models stand under their own names"
    );
}

#[test]
fn the_answer_is_what_the_model_lets_through() {
    let model = "class Out(BaseModel):\n    id: int\n    name: str = ''\n";
    let gives = |code: &str| fields(&format!("{model}{code}")).1;
    assert_eq!(
        gives("@app.get('/a', response_model=Out)\ndef a(): return load()\n"),
        "id name"
    );
    assert_eq!(
        gives("@app.get('/a')\ndef a() -> Out: return load()\n"),
        "id name"
    );
    assert_eq!(
        gives(
            "@app.get('/a')\ndef a():\n    if x:\n        return {'a': 1}\n    return {'b': 2}\n"
        ),
        "a b"
    );
    assert_eq!(
        gives("@app.get('/a')\ndef a(): return {'a': 1, **rest}\n"),
        "a +"
    );
    assert_eq!(gives("@app.get('/a')\ndef a(): return load()\n"), " +");
    assert_eq!(gives("@app.get('/a', response_model=Out, response_model_by_alias=False)\ndef a(): return load()\n"), " +");
    assert_eq!(
        gives("@app.get('/a', response_model=None)\ndef a() -> Out: return {'z': 1}\n"),
        "z"
    );
}

#[test]
fn a_fastapi_server_is_a_service_beside_another_in_the_same_folder() {
    let side = side(&[
        ("package.json", r#"{"dependencies":{"next":"16"}}"#),
        ("requirements.txt", "fastapi"),
        ("app/api/a/route.ts", "export function GET() {}"),
        ("server/main.py", "from fastapi import FastAPI\nimport uvicorn\napp = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\n@app.get('/b')\ndef b(): ...\nuvicorn.run('main:app', port=8010)\n"),
    ]);
    assert_eq!(side.services.len(), 2, "{side:#?}");
    let python = &side.services[1];
    assert_eq!(lines(python), ["GET /b"]);
    assert_eq!(python.ports.iter().copied().collect::<Vec<_>>(), [8010]);
    assert_eq!(
        side.services[0].ports.iter().copied().collect::<Vec<_>>(),
        [3000]
    );
}

#[test]
fn the_port_stands_in_a_start_command_or_is_the_usual_one() {
    let ports = |name: &str, text: &str| {
        let side = side(&[
            ("api/requirements.txt", "fastapi"),
            (
                "api/main.py",
                "from fastapi import FastAPI\napp = FastAPI()\n",
            ),
            (name, text),
        ]);
        side.services[0].ports.iter().copied().collect::<Vec<_>>()
    };
    assert_eq!(
        ports(
            "api/Dockerfile",
            "CMD [\"uvicorn\", \"main:app\", \"--port\", \"8011\"]"
        ),
        [8011]
    );
    assert_eq!(
        ports(
            "api/run.sh",
            "uvicorn main:app --host 0.0.0.0 --port=8012\n"
        ),
        [8012]
    );
    assert_eq!(ports("api/notes.txt", "nothing"), [8000]);
}

#[test]
fn a_python_file_that_is_not_read_opens_the_server() {
    let deep = format!(
        "from fastapi import APIRouter\nx = {}1{}\n",
        "[".repeat(600),
        "]".repeat(600)
    );
    let found = only(&[
        ("main.py", &format!("{HEAD}@app.get('/a')\ndef a(): ...\n")),
        ("other.py", &deep),
    ]);
    assert_eq!(found, ["GET /a", "open /"]);
    let damaged = app("@app.get('/a')\ndef a(): ...\n@app.get('/b'\ndef (:\n");
    assert!(damaged.contains(&"open /".to_string()), "{damaged:?}");
}

#[test]
fn a_middleware_that_answers_an_address_opens_the_server() {
    let with = |body: &str| {
        app(&format!("@app.get('/a')\ndef a(): ...\n@app.middleware('http')\nasync def m(request, call_next):\n{body}    return await call_next(request)\n"))
    };
    assert_eq!(with("    log(request.url.path)\n"), ["GET /a"]);
    assert_eq!(
        with(
            "    if request.url.path != '/a':\n        return JSONResponse({}, status_code=401)\n"
        ),
        ["GET /a"]
    );
    assert_eq!(
        with("    if request.url.path == '/b':\n        return JSONResponse({})\n"),
        ["GET /a", "open /"]
    );
}
