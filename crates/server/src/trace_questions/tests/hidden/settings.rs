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
