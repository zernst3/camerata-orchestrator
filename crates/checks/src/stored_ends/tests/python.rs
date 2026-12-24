//! Cookies in Python.

use super::uses;

#[track_caller]
fn says(source: &str, expected: &[&str]) {
    assert_eq!(uses(&[("a.py", source)]), expected, "{source}");
}

#[test]
fn cookies_that_a_response_sets_are_written() {
    says(
        r#"
SESSION = "sid"
def login(response, shop):
    response.set_cookie(SESSION, make(), httponly=True)
    response.set_cookie(key="a", value="1")
    response.set_cookie(name="b", value="1")
    response.set_cookie(f"cart_{shop}", "1")
    response.set_cookie("c_" + shop, "1")
    response.set_signed_cookie("d", "1", salt="s")
    response.delete_cookie("e")
    response.del_cookie("f")
    response.headers["Set-Cookie"] = "g=1; Path=/"
    response.set_cookie(shop.key, "1")
"#,
        &[
            "write cookie sid",
            "write cookie a",
            "write cookie b",
            "write cookie cart_{}",
            "write cookie c_{}",
            "write cookie d",
            "remove cookie e",
            "remove cookie f",
            "write cookie g",
            "? a key of a cookie that the code does not show",
        ],
    );
}

#[test]
fn cookies_of_a_request_are_read() {
    says(
        r#"
from typing import Annotated
from fastapi import Cookie, FastAPI
def f(request):
    request.cookies.get("a")
    request.COOKIES["b"]
    self.request.cookies.get("c", "x")
    if "d" in request.cookies: go()
    request.get_signed_cookie("e", salt="s")
    dict(request.cookies)
def g(theme: str | None = Cookie(default=None), other: str = Cookie(alias="x-other")): pass
def h(lang: Annotated[str | None, Cookie()] = None): pass
"#,
        &[
            "read cookie a",
            "read cookie b",
            "read cookie c",
            "read cookie d",
            "read cookie e",
            "read cookie theme",
            "read cookie x-other",
            "read cookie lang",
            "? all cookies are read at once",
        ],
    );
}

#[test]
fn a_key_is_followed_through_the_functions_of_the_app() {
    says(
        r#"
def key(shop): return f"cart:{shop}"
def put(response, name, value): response.set_cookie("app." + name, value)
def f(request, response):
    put(response, "theme", 1)
    put(response, name="size", value=2)
    request.cookies.get(key(1))
"#,
        &[
            "write cookie app.theme",
            "write cookie app.size",
            "read cookie cart:{}",
        ],
    );
}

#[test]
fn a_package_that_keeps_keys_itself_is_named() {
    says(
        "import redis\nfrom django.core.cache import cache\nfrom starlette.middleware.sessions import SessionMiddleware",
        &[
            "? keys that the package `redis` keeps",
            "? keys that the package `django.core.cache` keeps",
            "? keys that the package `starlette.middleware.sessions` keeps",
        ],
    );
}

#[test]
fn the_cookies_of_a_client_and_other_things_are_none() {
    says(
        r#"
def f(session, answer, recipe):
    session.cookies.get("a")
    answer.cookies["b"]
    recipe.get("c")
    jar.set_cookie(cookie)
"#,
        &[],
    );
}
