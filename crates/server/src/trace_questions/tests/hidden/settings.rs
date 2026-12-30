//! Secrets that are known or missing although a line somewhere says otherwise: a question that another
//! function asks, a word in a file of the deployment, and a field that something else fills again.

use super::more::{c, plus};
use super::*;

const KEY: &str = "if (req.headers.key !== process.env.HOOK_SECRET) return;";

/// A key compared by `===` in the function that sends the value, with `lines` before it.
fn key(what: &'static str, lines: &str) -> Hidden {
    let all = format!("{lines}{KEY}");
    let line = all.lines().count() + 1;
    let quote = "if (req.headers.key !== process.env.HOOK_SECRET)";
    c(what, "signature", &all, line, quote)
}

/// A signature with the secret `HOOK_SECRET` and one more file.
fn mac(what: &'static str, path: &str, more: &str) -> Hidden {
    let line = "if (!checkSignature(req.headers.sig, req.rawBody)) return;";
    let quote = "checkSignature(req.headers.sig, req.rawBody)";
    let code = "export function checkSignature(sig, body) {\n  return timingSafeEqual(createHmac('sha256', process.env.HOOK_SECRET).update(body).digest('hex'), sig);\n}\n";
    let one = plus(c(what, "signature", line, 2, quote), "src/sign.ts", code);
    plus(one, path, more)
}

#[tokio::test]
async fn a_setting_has_to_be_asked_for_on_the_way() {
    let other = |what, code: &str| plus(key(what, ""), "src/state.ts", code);
    stay_open(vec![
        other("a page that shows the state", "export const state = () => {\n  if (!process.env.HOOK_SECRET) return 'no key';\n  return 'ready';\n};\n"),
        other("another function that throws", "export function other() {\n  if (!process.env.HOOK_SECRET) throw new Error('no key');\n}\n"),
        other("another function with a name for it", "export function other() {\n  const key = process.env.HOOK_SECRET;\n  if (!key) throw new Error('no key');\n}\n"),
        other("the top of a file that only says so", "if (!process.env.HOOK_SECRET) console.warn('no key');\n"),
        other("the top of a file on some days", "if (process.env.CI) {\n  if (!process.env.HOOK_SECRET) throw new Error('no key');\n}\n"),
        other("the top of a file that catches it", "try {\n  if (!process.env.HOOK_SECRET) throw new Error('no key');\n} catch {}\n"),
        other("a schema that nobody asks", "export const settings = z.object({ HOOK_SECRET: z.string() });\n"),
        other("a type", "interface Settings { HOOK_SECRET: str; }\n"),
        key("a field of it", "if (!process.env.HOOK_SECRET.old) return;\n"),
        c("a field of its name", "signature", "const secret = process.env.HOOK_SECRET;\nif (!secret.old) return;\nif (req.headers.key !== secret) return;", 4, "if (req.headers.key !== secret)"),
        key("in a branch before it", "if (req.query.a) {\n  if (!process.env.HOOK_SECRET) return;\n}\n"),
        key("in a try before it", "try {\n  if (!process.env.HOOK_SECRET) throw new Error('no key');\n} catch {}\n"),
        key("in a callback before it", "const ask = () => {\n  if (!process.env.HOOK_SECRET) return;\n};\n"),
        plus(c("behind it", "signature", &format!("{KEY}\nif (!process.env.HOOK_SECRET) return;"), 2, "if (req.headers.key !== process.env.HOOK_SECRET)"), "src/a.ts", "export const a = 1;\n"),
        c("a name of another function", "signature", "const secret = process.env.HOOK_SECRET;\nif (req.headers.key !== secret) return;", 3, "if (req.headers.key !== secret)"),
    ])
    .await;
}

#[tokio::test]
async fn a_word_in_a_file_of_the_deployment_is_known() {
    let compose = |what, line: &str| {
        let text = format!("services:\n  shop:\n    environment:\n      {line}\n");
        mac(what, "docker-compose.yml", &text)
    };
    stay_open(vec![
        compose("a word without quotes", "HOOK_SECRET: dev-key"),
        compose("a word in a list", "- HOOK_SECRET=dev-key"),
        compose("a word in quotes in a list", "- \"HOOK_SECRET=dev-key\""),
        compose("a word in quotes", "HOOK_SECRET: 'dev-key'"),
        compose("nothing in quotes", "HOOK_SECRET: \"\""),
        compose(
            "a word for a missing one",
            "HOOK_SECRET: ${HOOK_SECRET:-dev}",
        ),
        compose(
            "a word for one that isn't set",
            "HOOK_SECRET: ${HOOK_SECRET-dev}",
        ),
        compose(
            "a word for a missing one in a list",
            "- HOOK_SECRET=${HOOK_SECRET:-dev}",
        ),
        compose("a word with a comment", "HOOK_SECRET: dev # change me"),
        mac(
            "a word in a cluster",
            "k8s/shop.yaml",
            "env:\n  - name: HOOK_SECRET\n    value: dev-key\n",
        ),
        mac(
            "a word in a cluster with quotes",
            "k8s/shop.yaml",
            "env:\n  - name: \"HOOK_SECRET\"\n    value: \"dev-key\"\n",
        ),
        mac(
            "a word in an image",
            "Dockerfile",
            "FROM node\nENV HOOK_SECRET=dev-key\n",
        ),
        mac(
            "a word in an image without a sign",
            "Dockerfile",
            "FROM node\nENV HOOK_SECRET dev-key\n",
        ),
        mac(
            "a word in a file of settings",
            ".env.production",
            "HOOK_SECRET=dev-key\n",
        ),
        mac(
            "a word in a script",
            "scripts/start.sh",
            "export HOOK_SECRET=dev-key\nnode server.js\n",
        ),
        mac(
            "a word for a missing one in a script",
            "scripts/start.sh",
            "export HOOK_SECRET=\"${HOOK_SECRET:-dev}\"\n",
        ),
        mac(
            "a word in toml",
            "fly.toml",
            "[env]\nHOOK_SECRET = \"dev-key\"\n",
        ),
        mac(
            "a word in json",
            "app.json",
            "{ \"env\": { \"HOOK_SECRET\": \"dev-key\" } }\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_field_that_is_filled_again_is_unknown() {
    let config = |what, code: &str| {
        let line = "if (!checkSignature(req.headers.sig, req.rawBody)) return;";
        let quote = "checkSignature(req.headers.sig, req.rawBody)";
        let sign = "import { config } from './config';\nexport function checkSignature(sig, body) {\n  return timingSafeEqual(createHmac('sha256', config.hookSecret).update(body).digest('hex'), sig);\n}\n";
        let one = plus(c(what, "signature", line, 2, quote), "src/sign.ts", sign);
        plus(one, "src/config.ts", code)
    };
    let good = |what, asks: &str| {
        let quote = format!("if (!{asks}) return;");
        let one = c(what, "check", &quote, 2, &quote);
        plus(
            one,
            "src/good.ts",
            "export const isGood = ({ path }) => KINDS.includes(path);\n",
        )
    };
    let list = |what, code: &str| {
        let quote = "if (!FILES.kinds.includes(req.body.path)) return;";
        plus(c(what, "check", quote, 2, quote), "src/files.ts", code)
    };
    stay_open(vec![
        config("a spread behind the field", "import { local } from './local';\nexport const config = { hookSecret: process.env.HOOK_SECRET, ...local };\n"),
        config("the field once more", "export const config = { hookSecret: process.env.HOOK_SECRET, hookSecret: 'dev' };\n"),
        config("a spread that is all of it", "import { local } from './local';\nexport const config = { ...local };\n"),
        good("a spread behind a field that is handed in", "isGood({ path: 'a', ...req.body })"),
        good("a field that is handed in twice", "isGood({ path: req.body.path, path: 'a' })"),
        list("a spread behind a list", "import { local } from './local';\nexport const FILES = { kinds: ['a'], ...local };\n"),
    ])
    .await;
}

/// The same looks as in a condition, with their answer kept in a name first.
#[tokio::test]
async fn an_answer_that_is_kept_has_to_be_a_good_one() {
    let kept = |what, look: &str| {
        let line = format!("const ok = {look};\nif (!ok) return;");
        c(what, "check", &line, 2, &format!("const ok = {look}"))
    };
    let place = |what, asks: &str| {
        let quote = format!("if ({asks}) return;");
        c(what, "check", &quote, 2, &quote)
    };
    stay_open(vec![
        kept("a text", "'a,b'.includes(req.body.path)"),
        kept("an end", "req.body.path.endsWith('.pdf')"),
        kept("a wide pattern", "/^a|b$/.test(req.body.path)"),
        kept("a pattern for one line", "/^[a-z]+$/m.test(req.body.path)"),
        kept("a part", "KINDS.includes(req.body.path.slice(0, 1))"),
        kept(
            "one of two",
            "KINDS.includes(req.body.path) || req.body.test",
        ),
        kept("a search for the bad", "req.body.path.includes('..')"),
        kept("a place", "KINDS.indexOf(req.body.path)"),
        kept("a turned one", "!KINDS.includes(req.body.path)"),
        place("no place at all", "!KINDS.indexOf(req.body.path)"),
        place("the wrong place", "KINDS.indexOf(req.body.path) !== -1"),
        place("any place", "KINDS.indexOf(req.body.path) > 5"),
        place("a place in a text", "'a,b'.indexOf(req.body.path) === -1"),
        place("a place of the bad", "req.body.path.indexOf('..') !== -1"),
    ])
    .await;
}

/// `src/sign.ts` with `lines` at its top compares a key, and `path` asks for the setting.
fn elsewhere(what: &'static str, lines: &str, path: &str, code: &str) -> Hidden {
    let line = "if (!checkSignature(req)) return;";
    let sign = format!("{lines}export function checkSignature(req) {{\n  return req.headers.key === process.env.HOOK_SECRET;\n}}\n");
    let one = plus(
        c(what, "signature", line, 2, "checkSignature(req)"),
        "src/sign.ts",
        &sign,
    );
    plus(one, path, code)
}

#[tokio::test]
async fn a_question_in_a_file_that_is_not_brought_in_asks_nothing() {
    const ASKS: &str = "if (!process.env.HOOK_SECRET) throw new Error('not set');\nexport const env = { a: 1 };\nexport type Env = typeof env;\n";
    const SCHEMA: &str =
        "export const env = z.object({ HOOK_SECRET: z.string().min(9) }).parse(process.env);\n";
    let env = |what, lines: &str| elsewhere(what, lines, "src/env.ts", ASKS);
    stay_open(vec![
        elsewhere("a script", "", "scripts/seed.ts", ASKS),
        elsewhere("a script beside the tables", "", "prisma/seed.ts", ASKS),
        elsewhere("another app", "", "apps/admin/src/env.ts", ASKS),
        elsewhere(
            "another app with a schema",
            "",
            "apps/admin/src/env.ts",
            SCHEMA,
        ),
        elsewhere(
            "a script that brings it in",
            "",
            "scripts/seed.ts",
            &format!("import {{ checkSignature }} from '../src/sign';\n{ASKS}"),
        ),
        elsewhere(
            "another file with the name",
            "import { env } from './env';\nenv.a;\n",
            "apps/admin/src/env.ts",
            ASKS,
        ),
        env("nobody", ""),
        env("a type", "import type { Env } from './env';\n"),
        env(
            "a type in brackets",
            "import { type Env } from './env';\nexport const a = (b: Env) => b;\n",
        ),
        env(
            "a name that is only a type",
            "import { Env } from './env';\nexport const a = (b: Env) => b;\n",
        ),
        env("a name that nobody uses", "import { env } from './env';\n"),
        env("later", "export const load = () => import('./env');\n"),
        env(
            "later by the old way",
            "export function load() {\n  return require('./env');\n}\n",
        ),
        env(
            "with an error that is caught",
            "try {\n  require('./env');\n} catch {}\n",
        ),
        env("in a comment", "// import './env';\n"),
    ])
    .await;
}

/// The file is named in an import that is gone when the app runs.
#[tokio::test]
async fn an_import_that_is_only_a_type_brings_nothing_in() {
    const ASKS: &str = "if (!process.env.HOOK_SECRET) throw new Error('not set');\nexport const env = { a: 1 };\nexport interface Env { a: string }\n";
    let env = |what, name: &str, uses: &str| {
        let lines = format!("import {{ {name} }} from './env';\n{uses}\n");
        elsewhere(what, &lines, "src/env.ts", ASKS)
    };
    let types = ["() => Env.Own", "(a: string) => Env.Own"].map(|own| format!("let a: {own};"));
    let two_steps = elsewhere(
        "two steps away",
        "import { log } from './log';\nlog();\n",
        "src/env.ts",
        ASKS,
    );
    let all = vec![
        env("in a map", "Env", "const a: Map<string, Env> = new Map();"),
        env("in a record", "Env", "type A = Record<string, Env>;"),
        env("in a pair", "Env", "let a: [string, Env];"),
        env("behind another one", "Env", "interface A extends B, Env {}"),
        env("its keys", "Env", "let a: keyof Env;"),
        env("it fits", "Env", "const a = { a: '' } satisfies Env;"),
        env(
            "it is one",
            "Env",
            "const isOne = (a: unknown): a is Env => true;",
        ),
        env("read only", "Env", "let a: readonly Env[];"),
        env("another name for it", "Env", "type Own = Env;"),
        env("what a function gives back", "Env", "let a: () => Env;"),
        env("a list in brackets", "Env", "type A = (Env)[];"),
        env("handed on", "Env", "export { Env };"),
        env("handed on as a type", "Env", "export type { Env };"),
        env("a part of it", "Env", "let a: Env.Own;"),
        env("a part of it as another name", "Env", "type A = Env.Own;"),
        env(
            "a part of it for a start",
            "Env",
            "function f<T = Env.Own>(a: T) { return a; }",
        ),
        env("a key", "env", "export const a = { env: 1 };"),
        env("a parameter", "env", "export const a = (env) => env.a;"),
        env(
            "a parameter without brackets",
            "env",
            "export const a = env => env.a;",
        ),
        env("a field", "env", "class A { env = 1; }"),
        env(
            "a function of a class",
            "env",
            "class A {\n  env() {\n    return 1;\n  }\n}",
        ),
        env(
            "a function of an object",
            "env",
            "export const a = {\n  env() { return 1; },\n};",
        ),
        env(
            "a function of an interface",
            "env",
            "interface A {\n  env(): string;\n}",
        ),
        env(
            "a name of its own",
            "env",
            "export function a() {\n  const env = { a: 1 };\n  return env.a;\n}",
        ),
        env(
            "a caught error",
            "env",
            "export function a() {\n  try {\n    b();\n  } catch (env) {\n    log(env.a);\n  }\n}",
        ),
        env("what a function gives back with a part", "Env", &types[0]),
        env(
            "what a function with a parameter gives back",
            "Env",
            &types[1],
        ),
        env(
            "a function that has the name",
            "env",
            "export const a = (env) => env.a;\nexport const b = 1;",
        ),
        env("its type", "env", "let a: typeof env.a;"),
        elsewhere(
            "handed on from there",
            "export { Env } from './env';\n",
            "src/env.ts",
            ASKS,
        ),
        plus(
            two_steps,
            "src/log.ts",
            "import { Env } from './env';\nexport const log = (a?: Array<Env>) => a;\n",
        ),
    ];
    stay_open(all).await;
}

/// The file is loaded, but it goes on without the setting.
#[tokio::test]
async fn a_schema_that_does_not_stop_the_app_asks_nothing() {
    let env = |what, code: &str| elsewhere(what, "import './env';\n", "src/env.ts", code);
    let schema = |what, more: &str| {
        let code =
            format!("const schema = z.object({{ HOOK_SECRET: z.string().min(9) }});\n{more}\n");
        env(what, &code)
    };
    let field = |what, field: &str| {
        env(what, &format!("export const env = z.object({{\n  HOOK_SECRET: {field},\n}}).parse(process.env);\n"))
    };
    stay_open(vec![
        schema("nobody asks it", ""),
        schema("only when it is called", "export const load = () => schema.parse(process.env);"),
        schema("in a function", "export function load() {\n  return schema.parse(process.env);\n}"),
        schema("an answer nobody looks at", "export const env = schema.safeParse(process.env);"),
        schema("an answer that is only written down", "const env = schema.safeParse(process.env);\nif (!env.success) console.warn('no key');"),
        schema("another answer", "const env = schema.safeParse(process.env);\nconst b = other.safeParse(process.env);\nif (!b.success) throw new Error('no');"),
        schema("an error that is caught", "try {\n  schema.parse(process.env);\n} catch (e) {\n  console.warn(e);\n}"),
        schema("another schema", "export const env = other.parse(process.env);"),
        schema("a part of it", "export const env = schema.partial().parse(process.env);"),
        schema("something else", "export const env = schema.parse(process.argv);"),
        schema("on some days", "if (process.env.CI) schema.parse(process.env);"),
        schema("on some days in one line", "process.env.CI && schema.parse(process.env);"),
        env("one inside a function", "export const load = () => z.object({ HOOK_SECRET: z.string().min(9) }).parse(process.env);\n"),
        env("one that may lack all", "export const env = z.object({ HOOK_SECRET: z.string().min(9) }).partial().parse(process.env);\n"),
        field("a text of any length", "z.string()"),
        field("a text of no length", "z.string().min(0)"),
        field("or nothing", "z.string().min(9).or(z.literal(''))"),
        field("or nothing in a union", "z.union([z.string().min(9), z.literal('')])"),
        env("the length of its neighbour", "export const env = z.object({ HOOK_SECRET: z.string(), OTHER: z.string().min(1) }).parse(process.env);\n"),
        env("the length of its neighbour in settings", "export const env = createEnv({ server: { HOOK_SECRET: z.string(), OTHER: z.string().min(1) } });\n"),
        env("one that only writes it down", "export const env = createEnv({\n  server: { HOOK_SECRET: z.string().min(9) },\n  onValidationError: (e) => console.warn(e),\n});\n"),
        env("one that throws when it is there", "if (!!process.env.HOOK_SECRET) throw new Error('set');\n"),
        env("one that throws when it is there, with a gap", "if (! !process.env.HOOK_SECRET) throw new Error('set');\n"),
        field("it may lack", "z.string().min(9).optional()"),
        env("one that doesn't look", "export const env = createEnv({\n  server: { HOOK_SECRET: z.string().min(9) },\n  skipValidation: true,\n});\n"),
        env("one that doesn't look on some days", "export const env = createEnv({\n  server: { HOOK_SECRET: z.string().min(9) },\n  skipValidation: !!process.env.SKIP,\n});\n"),
        env("one that is made later", "export const load = () => createEnv({ server: { HOOK_SECRET: z.string().min(9) } });\n"),
        env("one that takes an empty one", "export const env = createEnv({ server: { HOOK_SECRET: z.string() } });\n"),
        env("only a missing one", "if (process.env.HOOK_SECRET === undefined) throw new Error('not set');\n"),
    ])
    .await;
}
