//! Checks whose name is right and whose code lets wrong values through.

use super::more::{c, plus};
use super::*;

#[tokio::test]
async fn checks_whose_code_lets_wrong_values_through() {
    let k = "check";
    let h = |what, code: &str| {
        plus(
            c(
                what,
                k,
                "if (!isGood(req.body.path)) return;",
                2,
                "if (!isGood(req.body.path))",
            ),
            "src/good.ts",
            code,
        )
    };
    stay_open(vec![
        h("returns the value there", "export const isGood = (path) => !!path;\n"),
        h("returns a type", "export const isGood = (path) => typeof path === 'string';\n"),
        h("returns the length", "export const isGood = (path) => path.length < 100;\n"),
        h("returns or true", "export const isGood = (path) => path.startsWith(ROOT) || true;\n"),
        h("looks for something bad", "export const isGood = (path) => !path.includes('..');\n"),
        h("asks the path itself", "export const isGood = (path) => path === path;\n"),
        h("promise not waited for", "export const isGood = async (path) => path.startsWith(ROOT);\n"),
        h("any schema", "export const isGood = (path) => z.any().safeParse(path).success;\n"),
        h("two of them", "export const isGood = (path) => path.startsWith(ROOT);\nexport class X { isGood(path) { return true; } }\n"),
        c("z.any", k, "const b = z.any().parse(req.body);", 2, "z.any().parse(req.body)"),
        c("z.unknown", k, "const b = z.unknown().parse(req.body);", 2, "z.unknown().parse(req.body)"),
        c("z.string", k, "const p = z.string().parse(req.body.path);", 2, "z.string().parse(req.body.path)"),
        c("z.object with a string", k, "const b = z.object({ path: z.string() }).parse(req.body);", 2, "z.object({ path: z.string() }).parse(req.body)"),
        c("z.object passthrough", k, "const b = z.object({ id: z.string().uuid() }).passthrough().parse(req.body);", 2, "z.object({ id: z.string().uuid() }).passthrough().parse(req.body)"),
        c("z.object of another", k, "const b = z.object({ id: z.string().uuid() }).parse(req.body);", 2, "z.object({ id: z.string().uuid() }).parse(req.body)"),
        plus(c("schema with a string", k, "const b = bodySchema.parse(req.body);", 2, "bodySchema.parse(req.body)"), "src/s.ts", "export const bodySchema = z.object({ path: z.string().min(1) });\n"),
        plus(c("schema of another", k, "const b = bodySchema.parse(req.body);", 2, "bodySchema.parse(req.body)"), "src/s.ts", "export const bodySchema = z.object({ id: z.string().uuid() });\n"),
        c("in range as text", k, "if (req.body.path > 'a') return;", 2, "if (req.body.path > 'a')"),
        c("not a number", k, "if (req.body.path < 5) return;", 2, "if (req.body.path < 5)"),
        c("in an array of itself", k, "if (![req.body.path].includes(req.body.path)) return;", 2, "[req.body.path].includes(req.body.path)"),
        c("list with a value of the request", k, "const kinds = ['a', req.query.kind];\nif (!kinds.includes(req.body.path)) return;", 3, "if (!kinds.includes(req.body.path))"),
        c("list that grows", k, "const kinds = ['a'];\nkinds.push(req.query.kind);\nif (!kinds.includes(req.body.path)) return;", 4, "if (!kinds.includes(req.body.path))"),
        c("equal by ==", k, "const wanted = req.query.wanted;\nif (req.body.path != wanted) return;", 3, "if (req.body.path != wanted)"),
        c("lower case only looked at", k, "if (!/^[a-z]+$/.test(req.body.path.toLowerCase())) log(1); ", 2, "/^[a-z]+$/.test(req.body.path"),
        c("some", k, "if (!req.body.paths.some((p) => isOwnPath(p))) return;", 2, "isOwnPath(p)"),
        c("empty every", k, "if (!req.body.paths.every(isOwnPath)) return;", 2, "if (!req.body.paths.every(isOwnPath))"),
        c("while", k, "while (!isOwnPath(req.body.path)) { break; }", 2, "while (!isOwnPath(req.body.path))"),
        c("ternary", k, "const p = isOwnPath(req.body.path) ? 'a' : req.body.path;", 2, "isOwnPath(req.body.path)"),
        c("switch", k, "switch (req.body.path) { case 'a': break; }", 2, "switch (req.body.path)"),
        c("return in a finally", k, "if (!isOwnPath(req.body.path)) { try { return; } finally { go(); } }", 2, "if (!isOwnPath(req.body.path))"),
        c("throws a promise away", k, "Promise.resolve().then(() => { if (!isOwnPath(req.body.path)) throw 1; });", 2, "if (!isOwnPath(req.body.path)) throw 1"),
        c("assert in dev", k, "console.assert(isOwnPath(req.body.path));", 2, "console.assert(isOwnPath(req.body.path))"),
        c("expect", k, "expect(isOwnPath(req.body.path)).toBe(true);", 2, "expect(isOwnPath(req.body.path))"),
        c("signature own that says yes", "signature", "if (!checkSignature(req.headers.sig, req.rawBody)) return;", 2, "checkSignature(req.headers.sig, req.rawBody)"),
        plus(c("signature own true", "signature", "if (!checkSignature(req.headers.sig, req.rawBody)) return;", 2, "checkSignature(req.headers.sig, req.rawBody)"), "src/s.ts", "export const checkSignature = (sig, body) => sig !== '';\n"),
        plus(c("signature that skips", "signature", "if (!checkSignature(req.headers.sig, req.rawBody)) return;", 2, "checkSignature(req.headers.sig, req.rawBody)"), "src/s.ts", "export function checkSignature(sig, body) {\n  if (!SECRET) return true;\n  return true;\n}\n"),
        c("empty secret", "signature", "if (req.headers.key !== '') return;", 2, "if (req.headers.key !== '')"),
        c("key length", "signature", "if (req.headers.apiKey.length !== 20) return;", 2, "if (req.headers.apiKey.length !== 20)"),
        c("signature other way", "signature", "if (verifySignature(req.headers.sig, req.rawBody)) return;", 2, "verifySignature(req.headers.sig, req.rawBody)"),
    ]).await;
}
