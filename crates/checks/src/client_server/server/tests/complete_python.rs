//! FastAPI: a list of fields that is called complete is complete. How a request is refused and an
//! answer filtered was asked of the real FastAPI 0.168.4 with Pydantic 2.14.4 on 2026-12-22.

use super::fields::shown;
use super::{only, route};

const HEAD: &str = "from typing import Annotated, Any, Dict, List, Literal, Optional, Union\nfrom fastapi import FastAPI, APIRouter, Body, Depends, File, Form, Header, HTTPException, Query, Request, Response, UploadFile\nfrom fastapi.responses import JSONResponse, PlainTextResponse, RedirectResponse\nfrom fastapi.security import OAuth2PasswordBearer\nfrom pydantic import BaseModel\nfrom enum import Enum\napp = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)\nclass Item(BaseModel):\n    title: str\n    price: float\n    note: str = ''\nclass User(BaseModel):\n    name: str\nclass Kind(str, Enum):\n    a = 'a'\n";

fn needs(code: &str) -> String {
    shown(&route(&[("main.py", &format!("{HEAD}{code}"))]).needs)
}

fn gives(code: &str) -> String {
    shown(&route(&[("main.py", &format!("{HEAD}{code}"))]).gives)
}

/// What a handler with these parameters needs.
fn takes(parameters: &str) -> String {
    needs(&format!("@app.post('/a')\ndef f({parameters}): ...\n"))
}

#[test]
fn two_parameters_for_the_body_stand_under_their_own_names() {
    for (parameters, expected) in [
        ("item: Item, importance: int = Body(1)", "item"),
        ("user: User, item: Optional[Item] = None", "user"),
        ("user: User, item: Item | None = None", "user"),
        ("user: User, tags: List[str] = []", "user"),
        ("user: User, meta: dict", "meta user"),
        ("user: User, items: List[Item]", "items user"),
        ("user: User, file: UploadFile", "file user"),
        ("user: User, note: str = Form('')", "user"),
        ("user: User = Body(embed=True)", "user"),
        ("user: Annotated[User, Body(embed=True)]", "user"),
        ("name: str = Body(embed=True)", "name"),
        // One alone gives the names of its class.
        ("user: User", "name"),
        ("user: User = Body(embed=False)", "name"),
        ("user: User = Body(...)", "name"),
        // Plain values come from the query and leave the body alone.
        ("user: User, page: int = 1", "name"),
        ("user: User, kind: Kind = Kind.a", "name"),
        ("user: User, kind: Literal['a'] = 'a'", "name"),
        ("user: User, page: Optional[str] = None", "name"),
        ("user: User, page: Union[str, int] = 1", "name"),
        ("user: User, page: Any = None", "name"),
        ("user: User, page = None", "name"),
        ("user: User, tags: List[str] = Query([])", "name"),
        ("user: User, x_token: str = Header('')", "name"),
    ] {
        assert_eq!(takes(parameters), expected, "{parameters}");
    }
}

#[test]
fn a_body_that_is_not_shown_to_be_flat_names_no_field() {
    for parameters in [
        "user: User = Body(embed=EMBED)",
        "user: User = Body(**options)",
        "user: User, more: Unknown",
        "user: User, more = Depends(unknown)",
        "user: User, more: Item = Depends()",
        // The value itself is the body, and a list has no names.
        "name: str = Body()",
        "name: Annotated[str, Body()]",
        "meta: dict",
        "items: List[Item]",
        // Without a body it is fine, and with one it needs `name`.
        "user: User = None",
        "user: Optional[User] = None",
        // `args` and `kwargs` are fields of the query.
        "*args, **kwargs",
    ] {
        assert_eq!(takes(parameters), " and more", "{parameters}");
    }
    assert_eq!(
        needs("PAGE = Query(...)\n@app.get('/a')\ndef f(page: int = PAGE): ...\n"),
        "page"
    );
}

#[test]
fn a_dependency_with_a_body_of_its_own_changes_where_the_model_stands() {
    let with = |dependency: &str, parameters: &str| {
        needs(&format!(
            "{dependency}\n@app.post('/a')\ndef f({parameters}): ...\n"
        ))
    };
    let user = "user: User, more = Depends(own)";
    // It asks for nothing in the body, and it may ask for more.
    for plain in [
        "def own(): ...",
        "def own(page: str = '', token: str = Header()): ...",
        "def inner(): ...\ndef own(more = Depends(inner)): ...",
        "own = OAuth2PasswordBearer(tokenUrl='token')",
        "class Own:\n    def __call__(self, page: int = 1): ...\nown = Own()",
    ] {
        assert_eq!(with(plain, user), "name and more", "{plain}");
    }
    for body in [
        "def own(token: str = Body()): ...",
        "def own(item: Item): ...",
        "def inner(token: str = Body()): ...\ndef own(more = Depends(inner)): ...",
        "def own(more = Depends(own)): ...\ndef own(token: str = Body()): ...",
        "own = make()",
    ] {
        assert_eq!(with(body, user), " and more", "{body}");
    }
    // The usual way to write one: a name for the whole.
    let short = "def own(): ...\nOwn = Annotated[Any, Depends(own)]";
    assert_eq!(with(short, "user: User, more: Own"), "name and more");
    // In the settings of the address, of its router and of the app.
    let set = |dependency: &str| {
        let own = format!("def own({dependency}): ...\n");
        [
            format!("{own}@app.post('/a', dependencies=[Depends(own)])\ndef f(user: User): ...\n"),
            format!("{own}r = APIRouter(dependencies=[Depends(own)])\n@r.post('/a')\ndef f(user: User): ...\napp.include_router(r)\n"),
            format!("{own}r = APIRouter()\n@r.post('/a')\ndef f(user: User): ...\napp.include_router(r, dependencies=[Depends(own)])\n"),
        ]
        .map(|code| needs(&code))
    };
    assert_eq!(set(""), ["name and more"; 3]);
    assert_eq!(set("token: str = Body()"), [" and more"; 3]);
}

#[test]
fn a_handler_that_reads_the_request_by_hand_may_need_more() {
    let with = |parameters: &str, body: &str| {
        needs(&format!(
            "@app.post('/a')\nasync def f({parameters}):\n{body}"
        ))
    };
    for body in [
        "    d = await request.json()\n    if 'name' not in d:\n        raise HTTPException(400)\n",
        "    form = await request.form()\n    return {}\n",
        "    item = Item(**await request.json())\n    return {}\n",
        "    return await handle(request)\n",
        "    r = request\n    return await r.json()\n",
        "    return request.query_params['q']\n",
        "    return request.url.query\n",
        "    return getattr(request, 'json')\n",
    ] {
        assert_eq!(with("request: Request", body), " and more", "{body}");
        assert_eq!(
            with("request: Request, user: User", body),
            "name and more",
            "{body}"
        );
    }
    for body in [
        "    return {}\n",
        "    log(request.headers['x'], request.client.host, request.method)\n    return {}\n",
        "    return {'to': str(request.url_for('b')), 'who': request.state.user}\n",
    ] {
        assert_eq!(with("request: Request", body), "", "{body}");
    }
    let other = "from starlette.requests import HTTPConnection as Connection\n@app.get('/a')\ndef f(c: Connection):\n    return read(c)\n";
    assert_eq!(needs(other), " and more");
}

#[test]
fn a_response_of_the_handler_itself_is_not_the_declared_answer() {
    let all = "note price title";
    let more = "note price title and more";
    for (code, expected) in [
        ("response_model=Item)\ndef f():\n    return load()\n", all),
        ("response_model=Item)\ndef f():\n    return JSONResponse({'other': 1})\n", more),
        (")\ndef f() -> Item:\n    if x:\n        return JSONResponse(content={'other': 1})\n    return load()\n", more),
        // A refusal is no answer to read fields of.
        (")\ndef f() -> Item:\n    if x:\n        return JSONResponse({'other': 1}, status_code=404)\n    return load()\n", all),
        ("response_model=Item)\ndef f():\n    r = JSONResponse({'other': 1})\n    r.set_cookie('a', 'b')\n    return r\n", more),
        ("response_model=Item)\ndef f():\n    if x:\n        r = load()\n    else:\n        r = RedirectResponse('/b')\n    return r\n", more),
        ("response_model=Item)\ndef f():\n    return load() if x else JSONResponse({})\n", more),
        ("response_model=Item)\ndef f():\n    return answer()\ndef answer():\n    if x:\n        return PlainTextResponse('a')\n    return load()\n", more),
        ("response_model=Item)\ndef f(response: Response):\n    return response\n", more),
        ("response_model=Item)\ndef f():\n    return Own({})\nclass Own(JSONResponse):\n    pass\n", more),
        // A class of the repository with such a name is a model.
        ("response_model=Item)\ndef f():\n    return ItemResponse(title='a')\nclass ItemResponse(BaseModel):\n    title: str\n", all),
    ] {
        assert_eq!(gives(&format!("@app.get('/a', {code}").replace(", )", ")")), expected, "{code}");
    }
}

#[test]
fn a_return_type_that_is_not_read_filters_the_answer() {
    let with = |kind: &str| {
        gives(&format!(
            "@app.get('/a')\ndef f() -> {kind}:\n    return {{'name': 1, 'other': 2}}\n"
        ))
    };
    for whole in ["dict", "Dict[str, int]", "dict[str, Any]", "Any"] {
        assert_eq!(with(whole), "name other", "{whole}");
    }
    for filter in ["Union[User, Item]", "Optional[User]", "Row", "User | None"] {
        assert_eq!(with(filter), "name other and more", "{filter}");
    }
}

#[test]
fn a_refusal_in_the_handler_that_names_another_field_may_ask_for_more() {
    let with = |parameters: &str, body: &str| {
        needs(&format!(
            "@app.post('/a/{{id}}')\ndef f({parameters}):\n{body}    return {{}}\n"
        ))
    };
    let refuse = |condition: &str| {
        format!("    if {condition}:\n        raise HTTPException(status_code=400, detail='q')\n")
    };
    let q = "id: int, q: Optional[str] = None";
    let item = "id: int, item: Item";
    for (parameters, body, expected) in [
        (q, refuse("not q"), " and more"),
        (q, refuse("not (q or '').strip()"), " and more"),
        (q, "    if q:\n        return {'a': 1}\n    raise HTTPException(400)\n".into(), " and more"),
        (q, "    if q is None:\n        return JSONResponse({}, status_code=400)\n".into(), " and more"),
        (q, "    assert q\n".into(), " and more"),
        (q, "    word = q\n    if not word:\n        raise HTTPException(400)\n".into(), " and more"),
        (q, "    try:\n        n = int(q)\n    except ValueError:\n        raise HTTPException(400)\n".into(), " and more"),
        (item, refuse("item.note is None"), "price title and more"),
        (item, refuse("is_bad(item)"), "price title and more"),
        (item, "    data = item.model_dump()\n    if not data['note']:\n        raise HTTPException(400)\n".into(), "price title and more"),
        // What it asks for is in the list, or it is no field of the body or the query.
        (item, refuse("item.price < 0"), "price title"),
        (item, "    found = load(item.title)\n    if not found:\n        raise HTTPException(404)\n".into(), "price title"),
        (item, refuse("id not in items"), "price title"),
        ("id: int, q: str", refuse("not q"), "q"),
        // It refuses nothing.
        (q, "    if q:\n        log(q)\n".into(), ""),
    ] {
        assert_eq!(with(parameters, &body), expected, "{parameters}\n{body}");
    }
}

#[test]
fn the_addresses_stay_as_they_are() {
    let found = only(&[(
        "main.py",
        &format!(
            "{HEAD}@app.post('/a')\ndef f(user: User, r: Request, d: dict = Body(None)): ...\n"
        ),
    )]);
    assert_eq!(found, ["POST /a"]);
}

#[test]
fn errors_that_are_collected_first_and_refused_afterwards_are_seen() {
    let with = |start: &str, condition: &str, change: &str, last: &str| {
        needs(&format!("@app.post('/a')\ndef f(item: Item):\n    {start}\n    if {condition}:\n        {change}\n    if {last}:\n        raise HTTPException(400, 'no')\n    return {{}}\n"))
    };
    for (start, change, last) in [
        ("errors = []", "errors.append('note')", "errors"),
        ("errors = []", "errors += ['note']", "len(errors) > 0"),
        ("errors = {}", "errors['note'] = 'x'", "errors"),
        ("errors = Errors()", "errors.note = 'x'", "errors.note"),
        ("ok = True", "ok = False", "not ok"),
        ("error = None", "error = 'note missing'", "error"),
    ] {
        assert_eq!(
            with(start, "item.note is None", change, last),
            "price title and more",
            "{change}"
        );
        // What it asks for is in the list.
        assert_eq!(
            with(start, "item.price < 0", change, last),
            "price title",
            "{change}"
        );
        // Nothing is refused because of the name that changes.
        assert_eq!(
            with(start, "item.note is None", change, "other"),
            "price title",
            "{change}"
        );
    }
}
