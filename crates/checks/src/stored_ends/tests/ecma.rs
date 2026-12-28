//! Cookies and browser storage in JavaScript and TypeScript.

use super::uses;

#[track_caller]
fn says(source: &str, expected: &[&str]) {
    assert_eq!(uses(&[("a.ts", source)]), expected, "{source}");
}

#[test]
fn the_two_stores_of_the_browser_are_read() {
    says(
        r#"
const KEY = "a";
localStorage.setItem(KEY, "1");
window.localStorage.getItem("b");
globalThis.sessionStorage?.removeItem("c");
localStorage.d = "1";
localStorage["e"] = "1";
const f = sessionStorage.f ?? localStorage["g"];
delete localStorage.h;
const store = window.sessionStorage;
store.setItem("i", "1");
localStorage.clear();
if (typeof localStorage !== "undefined" && localStorage.length) go();
"#,
        &[
            "write local a",
            "read local b",
            "remove session c",
            "write local d",
            "write local e",
            "read session f",
            "read local g",
            "remove local h",
            "write session i",
        ],
    );
}

#[test]
fn a_key_is_followed_through_the_functions_of_the_app() {
    says(
        r#"
const key = (id) => `cart:${id}`;
const save = (name, value, prefix = "app") => localStorage.setItem(`${prefix}.${name}`, JSON.stringify(value));
save("theme", 1);
save("size", 2, "page");
localStorage.getItem(key(shop.id));
"#,
        &[
            "write local app.theme",
            "write local page.size",
            "read local cart:{}",
        ],
    );
}

#[test]
fn a_key_that_is_not_shown_is_named() {
    says(
        "export const load = (name) => localStorage.getItem(name);",
        &["? a key of local storage that the code does not show"],
    );
    says(
        "const storage = createJSONStorage(() => sessionStorage);",
        &["? session storage goes to code that is not read"],
    );
    says(
        "for (const key of Object.keys(localStorage)) show(key);",
        &["? local storage goes to code that is not read"],
    );
}

#[test]
fn a_package_that_keeps_keys_itself_is_named() {
    says(
        "import { persist } from \"zustand/middleware\";\nimport { ThemeProvider } from \"next-themes\";\nimport { useState } from \"react\";",
        &[
            "? keys that the package `zustand/middleware` keeps",
            "? keys that the package `next-themes` keeps",
        ],
    );
}

#[test]
fn a_cookie_of_the_page_is_read_from_its_text() {
    says(
        r#"
document.cookie = `theme=${mode}; path=/`;
document.cookie = "cart_" + shop + "=1; max-age=60";
document.cookie = "old=; Max-Age=0";
document.cookie = "older=; expires=Thu, 01 Jan 1970 00:00:00 GMT";
document.cookie = text;
const all = document.cookie.split("; ");
"#,
        &[
            "write cookie theme",
            "write cookie cart_{}",
            "remove cookie old",
            "remove cookie older",
            "? a key of a cookie that the code does not show",
            "? `document.cookie` is read as a whole",
        ],
    );
}

#[test]
fn the_cookies_of_next_are_read() {
    says(
        r#"
import { cookies } from "next/headers";
export async function f(req, res) {
  const jar = await cookies();
  jar.set("a", "1", { httpOnly: true });
  (await cookies()).get("b")?.value;
  cookies().has("c");
  jar.delete("d");
  jar.set({ name: "e", value: "1" });
  req.cookies.get("f");
  res.cookies.set("g", "1");
  jar.getAll();
}
"#,
        &[
            "write cookie a",
            "read cookie b",
            "read cookie c",
            "remove cookie d",
            "write cookie e",
            "read cookie f",
            "write cookie g",
            "? all cookies are read at once",
        ],
    );
}

#[test]
fn the_cookies_of_express_are_read() {
    says(
        r#"
app.post("/login", (req, res) => {
  res.cookie("sid", id, { httpOnly: true });
  res.status(200).clearCookie("old");
  const { theme, lang: language } = req.cookies;
  use(req.cookies.a, req.signedCookies["b"], req.cookies?.[name]);
  res.setHeader("Set-Cookie", "c=1; Path=/");
  res.setHeader("Set-Cookie", ["d=1", `e=${id}; HttpOnly`]);
  res.setHeader("Content-Type", "text/plain; charset=utf-8");
});
"#,
        &[
            "write cookie sid",
            "remove cookie old",
            "read cookie theme",
            "read cookie lang",
            "read cookie a",
            "read cookie b",
            "write cookie c",
            "write cookie d",
            "write cookie e",
            "? a key of a cookie that the code does not show",
        ],
    );
}

#[test]
fn js_cookie_is_read() {
    says(
        r#"
import Cookies from "js-cookie";
Cookies.set("a", "1", { expires: 7 });
Cookies.get("b");
Cookies.remove("c");
Cookies.get();
"#,
        &[
            "write cookie a",
            "read cookie b",
            "remove cookie c",
            "? all cookies are read at once",
        ],
    );
}

#[test]
fn what_only_looks_like_a_store_is_none() {
    says(
        r#"
const map = new Map(); map.set("a", 1); map.get("a");
function f(localStorage) { localStorage.setItem("a", 1); }
form.setHeader("a", "b=c");
recipe.cookies.length;
"#,
        &[],
    );
}

#[test]
fn a_function_that_gets_the_store_is_followed() {
    says(
        r#"
const load = (store, key) => JSON.parse(store.getItem(key) ?? "null");
load(window.localStorage, "a");
load(sessionStorage, "b");
"#,
        &["read local a", "read session b"],
    );
    // What it does with the store besides that is not known.
    says(
        r#"
const load = (store, key) => { sync(store); return store.getItem(key); };
load(localStorage, "a");
"#,
        &[
            "read local a",
            "? local storage goes to code that is not read",
        ],
    );
}

#[test]
fn a_package_that_sets_a_session_cookie_itself_is_named() {
    says(
        "import session from \"express-session\";",
        &["? keys that the package `express-session` keeps"],
    );
}
