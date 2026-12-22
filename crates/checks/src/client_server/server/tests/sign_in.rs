//! The two sign-ins that stand in front of most apps: Clerk on Express and NextAuth in Next.js.

use super::next::app;
use super::{one, only};

const ROUTE: (&str, &str) = ("app/api/a/route.ts", "export function GET() {}");

#[test]
fn clerk_on_express_hands_on() {
    let with = |given: &str| {
        one(&format!("import express from 'express'; import {{ clerkMiddleware, createThing }} from '@clerk/express'; const app = express(); app.use({given}); app.get('/a', (req, res) => {{ res.json({{}}); }});"))
    };
    for known in [
        "clerkMiddleware()",
        "clerkMiddleware({ publishableKey: key })",
    ] {
        assert_eq!(with(known), ["GET /a"], "{known}");
    }
    for other in [
        "clerkMiddleware({ frontendApiProxy: { enabled: true, path: '/x' } })",
        "clerkMiddleware(options)",
        "clerkMiddleware((req) => settings(req))",
        "createThing()",
    ] {
        assert_eq!(with(other), ["? /a", "open /"], "{other}");
    }
}

#[test]
fn next_auth_in_front_opens_only_what_it_answers() {
    let with = |front: &str, auth: &str| {
        app(&[
            ROUTE,
            ("proxy.ts", front),
            ("auth.ts", &format!("import NextAuth from 'next-auth'; import {{ NextResponse }} from 'next/server'; {auth}")),
        ])
    };
    let plain = "export const { auth, handlers } = NextAuth({ providers: [] });";
    let authorized = |body: &str| {
        format!("const config = {{ callbacks: {{ authorized({{ auth, request }}) {{ {body} }} }} }}; export const {{ auth }} = NextAuth({{ ...config, providers: [] }});")
    };
    for front in [
        "export { auth as proxy } from './auth';",
        "export { auth as default } from './auth';",
        "import { auth } from './auth'; export default auth;",
        "import { auth } from './auth'; export const proxy = auth;",
        "import { auth } from './auth'; export default auth((req) => { if (!req.auth) return Response.redirect(new URL('/login', req.url)); });",
        "import NextAuth from 'next-auth'; import { config } from './config'; export default NextAuth({ providers: [] }).auth;",
    ] {
        assert_eq!(with(front, plain), ["GET /api/a"], "{front}");
    }
    let front = "export { auth as proxy } from './auth';";
    for harmless in [
        "return !!auth?.user;",
        "const isIn = !!auth; if (isIn) return true; return false;",
        "if (!auth) return NextResponse.json({}, { status: 401 }); return true;",
        "if (!auth) return Response.redirect(new URL('/login', request.nextUrl)); return true;",
    ] {
        assert_eq!(
            with(front, &authorized(harmless)),
            ["GET /api/a"],
            "{harmless}"
        );
    }
    for answers in [
        "return NextResponse.rewrite(to(request));",
        "return NextResponse.json({ a: 1 });",
        "return decide(request);",
    ] {
        assert_eq!(
            with(front, &authorized(answers)),
            ["GET /api/a", "open /"],
            "{answers}"
        );
    }
    for auth in [
        "import { settings } from 'some-kit'; export const { auth } = NextAuth(settings);",
        "export const { handlers: auth } = NextAuth({});",
        "const config = { callbacks: {} }; config.callbacks = other(); export const { auth } = NextAuth({ ...config });",
        "export const { auth } = NextAuth({ callbacks: {}, ...other() });",
        "import Other from 'other-auth'; export const { auth } = Other({});",
        "export let auth; auth = wrap(NextAuth({}).auth);",
    ] {
        assert_eq!(with(front, auth), ["GET /api/a", "open /"], "{auth}");
    }
    let rewrites = "import { auth } from './auth'; export default auth((req) => NextResponse.rewrite(to(req)));";
    assert_eq!(with(rewrites, plain), ["GET /api/a", "open /"]);
}

#[test]
fn a_socket_adapter_of_nest_takes_the_app_and_adds_no_address() {
    let with = |adapter: &str| {
        only(&[
            ("package.json", r#"{"dependencies":{"@nestjs/core":"11"}}"#),
            ("main.ts", &format!("import {{ NestFactory }} from '@nestjs/core'; import {{ WsAdapter }} from '@nestjs/platform-ws'; import {{ Own }} from './own'; import {{ Controller, Get, Module }} from '@nestjs/common'; @Controller('a') class A {{ @Get() all() {{ return []; }} }} @Module({{ controllers: [A] }}) class M {{}} async function start() {{ const app = await NestFactory.create(M); app.useWebSocketAdapter({adapter}); await app.listen(3000); }}")),
        ])
    };
    assert_eq!(with("new WsAdapter(app)"), ["GET /a"]);
    assert_eq!(with("new Own(app)"), ["? /a", "open /"]);
}
