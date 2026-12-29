//! Packages that keep a value under a key: the key counts as written and read, so the other places
//! of the app are held against it.

use super::{compared, differences, uses};

#[track_caller]
fn says(source: &str, expected: &[&str]) {
    assert_eq!(uses(&[("a.tsx", source)]), expected, "{source}");
}

#[test]
fn hooks_that_keep_a_value_are_read() {
    says(
        r#"
import { useLocalStorage, useReadLocalStorage, useDebounce } from "usehooks-ts";
import useSession from "react-use/lib/useSessionStorage";
import { useSessionStorage } from "@uidotdev/usehooks";
import { useStorage } from "@vueuse/core";
import { atomWithStorage, createJSONStorage } from "jotai/utils";
const KEY = "a";
useLocalStorage(KEY, 1);
useReadLocalStorage("b");
useDebounce("no");
useSessionStorage("c", 1);
useStorage("d", 1, sessionStorage);
export const e = atomWithStorage("e", 1);
const kept = createJSONStorage(() => sessionStorage);
export const f = atomWithStorage("f", 1, kept);
"#,
        &[
            "write local a",
            "read local a",
            "read local b",
            "write session c",
            "read session c",
            "write session d",
            "read session d",
            "write local e",
            "read local e",
            "write session f",
            "read session f",
        ],
    );
}

#[test]
fn a_store_that_is_kept_is_read_by_its_name() {
    says(
        r#"
import { create } from "zustand";
import { persist, createJSONStorage } from "zustand/middleware";
export const useCart = create<Cart>()(persist((set) => ({ items: [] }), { name: "cart" }));
export const useStep = create(persist(make, { name: "step", storage: createJSONStorage(() => sessionStorage) }));
"#,
        &[
            "write local cart",
            "read local cart",
            "write session step",
            "read session step",
        ],
    );
}

#[test]
fn the_theme_of_next_themes_is_a_key() {
    says(
        r#"
import { ThemeProvider, useTheme } from "next-themes";
export const A = () => <ThemeProvider attribute="class"><p /></ThemeProvider>;
export const B = () => <ThemeProvider storageKey="look" />;
"#,
        &[
            "write local theme",
            "read local theme",
            "write local look",
            "read local look",
        ],
    );
}

#[test]
fn packages_for_cookies_are_read() {
    says(
        r#"
import { getCookie, setCookie, deleteCookie } from "cookies-next";
import { parseCookies, setCookie as put, destroyCookie } from "nookies";
import { useCookies } from "react-cookie";
import Universal from "universal-cookie";
getCookie("a"); setCookie("b", 1); deleteCookie("c");
const { d } = parseCookies(ctx); put(ctx, "e", "1"); destroyCookie(ctx, "f");
const all = parseCookies(); show(all.g);
const jar = new Universal(); jar.set("h", 1); jar.get("i");
export function C() { const [cookies, setOne, dropOne] = useCookies(["j"]); setOne("k", 1); dropOne("l"); return cookies.j; }
"#,
        &[
            "read cookie a",
            "write cookie b",
            "remove cookie c",
            "read cookie d",
            "write cookie e",
            "remove cookie f",
            "read cookie g",
            "write cookie h",
            "read cookie i",
            "read cookie j",
            "write cookie k",
            "remove cookie l",
        ],
    );
    says(
        r#"
import { getCookie, setCookie } from "hono/cookie";
app.get("/", (c) => { setCookie(c, "a", "1"); return c.text(getCookie(c, "b")); });
"#,
        &["write cookie a", "read cookie b"],
    );
}

#[test]
fn the_cookies_of_the_page_are_read_by_the_text_before_the_sign() {
    says(
        r#"
const a = document.cookie.split("; ").find((row) => row.startsWith("a="))?.split("=")[1];
const b = document.cookie.match(/(?:^|; )b_b=([^;]*)/);
function read(name) { const all = `; ${document.cookie}`.split(`; ${name}=`); return all.pop(); }
read("c");
const every = document.cookie.split(";");
"#,
        &[
            "read cookie a",
            "read cookie b_b",
            "read cookie c",
            "? `document.cookie` is read as a whole",
        ],
    );
}

#[test]
fn a_key_of_a_package_and_one_of_the_app_are_held_against_each_other() {
    let app = |read: &str| {
        let keep = "import { atomWithStorage } from 'jotai/utils';\nexport const open = atomWithStorage('sidebar-open', true);";
        let read = format!("export const first = () => localStorage.getItem('{read}');");
        let found = compared(&[("a.ts", keep), ("b.ts", &read)]);
        differences(&found).len()
    };
    assert_eq!((app("sidebar-open"), app("sidebarOpen")), (0, 1));
}
