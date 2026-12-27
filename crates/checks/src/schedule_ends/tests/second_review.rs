//! What the second review found (#1808): answers under another name, addresses Next.js serves from
//! files, and schedules nobody spoke of.

use super::{compared, lines, next, GET, NEXT, SILENT};

const CART: &str = "app/api/cron/carts/route.ts";
const OPEN: [&str; 1] =
    ["agrees: /api/cron/carts: code in front of the routes may answer the address first"];

#[test]
fn an_answer_counts_by_where_it_comes_from_and_not_by_its_name() {
    for code in [
        "import { NextResponse as Answer } from 'next/server';
         export function proxy(r) { if (!r.x) return Answer.redirect(r.url); return Answer.next(); }",
        "import { NextResponse } from 'next/server'; const Answer = NextResponse;
         export function proxy(r) { if (!r.x) return Answer.redirect(r.url); return Answer.next(); }",
        "import { NextResponse } from 'next/server'; const { redirect } = NextResponse;
         export function proxy(r) { return redirect(r.url); }",
        "import * as server from 'next/server';
         export function proxy(r) { return server.NextResponse.redirect(r.url); }",
        "import { NextResponse } from 'next/server';
         export function proxy(r) { return NextResponse[r.how](r.url); }",
        "import { NextResponse } from 'next/server'; let Answer = NextResponse; Answer = other;
         export function proxy(r) { return Answer.redirect(r.url); }",
        "import { redirect } from 'next/navigation'; export function proxy(r) { redirect('/login'); }",
        "const { NextResponse: A } = require('next/server');
         module.exports = { proxy: (r) => A.redirect(r.url) };",
        "export const proxy = () => globalThis.Response.json({});",
    ] {
        assert_eq!(next("/api/cron/carts", &[(CART, GET), ("proxy.ts", code)]), OPEN, "{code}");
    }
}

#[test]
fn code_that_only_hands_on_agrees_under_every_name() {
    for code in [
        "import { NextResponse as Answer } from 'next/server';
         export function proxy(r) { return Answer.next(); }",
        "import { NextResponse } from 'next/server'; const Answer = NextResponse;
         export function proxy(r) { return Answer.next(); }",
        "import { NextResponse, type NextRequest } from 'next/server'; import type { User } from './user';
         export function proxy(r: NextRequest): NextResponse { return NextResponse.next({ request: r }); }",
        // Another thing with the same name.
        "import { NextResponse } from 'next/server'; const log = { redirect() {} };
         export function proxy(r) { log.redirect(); return NextResponse.next(); }",
    ] {
        assert_eq!(next("/api/cron/carts", &[(CART, GET), ("proxy.ts", code)]), SILENT, "{code}");
    }
}

#[test]
fn files_in_public_are_routes() {
    let beside = ("app/api/a/route.ts", GET);
    assert_eq!(next("/warm", &[("public/warm", "ok"), beside]), SILENT);
    assert_eq!(
        next("/a/feed.xml", &[("public/a/feed.xml", "ok"), beside]),
        SILENT
    );
    assert_eq!(
        next("/cold", &[("public/warm", "ok"), beside]),
        ["no route: /cold @ vercel.json:3 and -"]
    );
    // A host may serve the page without its ending.
    assert_eq!(
        next("/warm", &[("public/warm.html", "ok"), beside]),
        ["not compared: /warm: the address may name a file"]
    );
    // Other frameworks leave the folder to the host.
    let json = r#"{ "crons": [{ "path": "/warm" }] }"#;
    let found = compared(&[
        ("package.json", r#"{"dependencies":{"express":"5"}}"#),
        ("vercel.json", json),
        ("public/warm", "ok"),
        ("src/index.ts", "import express from 'express'; const app = express(); app.get('/a', (q, r) => r.end()); export default app;"),
    ]);
    assert_eq!(
        lines(&found),
        ["not compared: /warm: the address may name a file"]
    );
}

#[test]
fn files_that_describe_a_page_are_routes() {
    let beside = ("app/api/a/route.ts", GET);
    let image = "export default function Image() { return new ImageResponse(); }";
    for (address, path) in [
        ("/opengraph-image", "app/opengraph-image.tsx"),
        ("/shop/twitter-image", "src/app/shop/twitter-image.tsx"),
        ("/icon", "app/icon.tsx"),
        ("/icon2", "app/icon2.tsx"),
        ("/apple-icon", "app/(site)/apple-icon.js"),
        ("/sitemap.xml", "app/sitemap.ts"),
        ("/robots.txt", "app/robots.ts"),
        ("/manifest.webmanifest", "app/manifest.ts"),
        ("/manifest.json", "app/manifest.json"),
        ("/favicon.ico", "app/favicon.ico"),
        ("/shop/opengraph-image.png", "app/shop/opengraph-image.png"),
        ("/sitemap.xml", "app/sitemap.xml"),
    ] {
        assert_eq!(next(address, &[(path, image), beside]), SILENT, "{path}");
    }
    // Several pictures of one file have addresses that only the running app knows.
    let many = format!("export function generateImageMetadata() {{}} {image}");
    let files = [("app/opengraph-image.tsx", many.as_str()), beside];
    for address in ["/opengraph-image", "/opengraph-image/2"] {
        assert_eq!(
            next(address, &files),
            [format!("not compared: {address}: a part of the server that may answer the address is not read")]
        );
    }
    // A part of the page with such a name is no picture.
    assert_eq!(
        next("/iconic", &[("app/iconic.tsx", image), beside]),
        ["no route: /iconic @ vercel.json:3 and -"]
    );
}

#[test]
fn one_address_at_one_time_under_two_entries_is_said() {
    let with = |second: &str| {
        let json = format!(
            "{{ \"crons\": [{{ \"path\": \"/api/cron/carts\", \"schedule\": \"0 3 * * *\" }}],\n\"schedules\": {{ \"a\": {{ \"path\": \"/api/cron/carts\", \"requestMethod\": \"GET\", \"schedule\": \"{second}\" }} }} }}"
        );
        lines(&compared(&[NEXT, ("vercel.json", &json), (CART, GET)]))
    };
    assert_eq!(
        with("0 3 * * *"),
        ["not compared: /api/cron/carts: another schedule calls the same address at the same time"]
    );
    assert_eq!(with("0 15 * * *"), SILENT);
}

#[test]
fn schedules_in_a_form_that_is_not_read_are_named() {
    for (path, text) in [
        (
            ".github/workflows/clean.yml",
            "on: { schedule: [{ cron: '0 3 * * *' }] }\njobs: { a: { steps: [{ run: 'curl https://shop.example/api/clean' }] } }",
        ),
        (
            "supabase/migrations/1.sql",
            "select cron.schedule('x','0 3 * * *', $$ select net.http_post('https://x.example/functions/v1/clean') $$);",
        ),
    ] {
        let found = compared(&[NEXT, (path, text), (CART, GET)]);
        assert_eq!((found.calls, found.not_read.len()), (0, 1), "{path}");
        assert_eq!(found.not_read[0].place.file, path);
    }
    for (path, text) in [
        // It calls no address, or not by the clock.
        (
            ".github/workflows/a.yml",
            "on: { schedule: [{ cron: '0 3 * * *' }] }\nrun: npm test",
        ),
        (
            ".github/workflows/a.yml",
            "on: push\nrun: curl https://shop.example/api/clean",
        ),
        (
            "supabase/migrations/1.sql",
            "select cron.schedule('x','0 3 * * *', $$ delete from a $$);",
        ),
    ] {
        assert_eq!(compared(&[NEXT, (path, text)]).not_read.len(), 0, "{text}");
    }
}
