//! Right answers whose proof is a signature, a key, a pattern, a list or a schema, in the forms that
//! are common: what the hidden ones look like when they are done well.

use super::*;

const PATH: &str = "req.body.path";

fn signed(what: &'static str, lines: &[&str], at: (usize, &str)) -> Good {
    checked(what, "signature", lines, PATH, at)
}

fn with(mut one: Good, path: &str, code: &str) -> Good {
    one.files.push((path.to_string(), code.to_string()));
    one
}

pub(super) fn signatures() -> Vec<Good> {
    let ask = "if (!checkSignature(req.headers.sig, req.rawBody)) return;";
    let quote = (2, "checkSignature(req.headers.sig, req.rawBody)");
    let own = "const own = createHmac('sha256', process.env.HOOK_SECRET).update(req.rawBody).digest('hex');";
    let same = "if (!timingSafeEqual(Buffer.from(own), Buffer.from(req.headers.sig))) return;";
    vec![
        signed(
            "a shared key that is asked for",
            &[
                "if (!process.env.HOOK_SECRET) throw new Error('not set');",
                "if (req.headers.key !== process.env.HOOK_SECRET) return;",
            ],
            (3, "if (req.headers.key !== process.env.HOOK_SECRET)"),
        ),
        signed(
            "a bearer that is asked for",
            &[
                "if (!process.env.HOOK_SECRET) return;",
                "if (req.headers.authorization !== `Bearer ${process.env.HOOK_SECRET}`) return;",
            ],
            (3, "req.headers.authorization !== `Bearer ${process.env.HOOK_SECRET}`"),
        ),
        signed(
            "a shared key in buffers",
            &["if (!timingSafeEqual(Buffer.from(req.headers.key), Buffer.from(process.env.HOOK_SECRET))) return;"],
            (2, "timingSafeEqual(Buffer.from(req.headers.key), Buffer.from(process.env.HOOK_SECRET))"),
        ),
        signed("a signature made at once", &[own, same], (3, "timingSafeEqual(Buffer.from(own), Buffer.from(req.headers.sig))")),
        with(
            signed(
                "a signature with the secret handed in",
                &["if (!checkSignature(req.headers.sig, req.rawBody, process.env.HOOK_SECRET)) return;"],
                (2, "checkSignature(req.headers.sig, req.rawBody, process.env.HOOK_SECRET)"),
            ),
            "src/sign.ts",
            "export function checkSignature(sig, body, secret) {\n  const own = createHmac('sha256', secret).update(body).digest('hex');\n  return timingSafeEqual(Buffer.from(own), Buffer.from(sig));\n}\n",
        ),
        with(
            signed("a signature with a constant and a word before it", &[ask], quote),
            "src/sign.ts",
            "const HOOK = process.env.HOOK_SECRET;\nif (!HOOK) throw new Error('not set');\nexport function checkSignature(sig, body) {\n  const own = `sha256=${createHmac('sha256', HOOK).update(body).digest('hex')}`;\n  return timingSafeEqual(Buffer.from(own), Buffer.from(sig));\n}\n",
        ),
        with(
            signed("a signature made in steps", &[ask], quote),
            "src/sign.ts",
            "export function checkSignature(sig, body) {\n  const h = createHmac('sha256', process.env.HOOK_SECRET);\n  h.update(body);\n  const own = h.digest('hex');\n  return timingSafeEqual(Buffer.from(own), Buffer.from(sig));\n}\n",
        ),
        with(
            signed("a signature over the whole request", &["if (!checkSignature(req)) return;"], (2, "checkSignature(req)")),
            "src/sign.ts",
            "export function checkSignature(req) {\n  const own = createHmac('sha256', process.env.HOOK_SECRET).update(req.rawBody).digest('hex');\n  return timingSafeEqual(Buffer.from(own), Buffer.from(req.headers.sig));\n}\n",
        ),
        with(
            signed("a signature with a helper that compares", &[ask], quote),
            "src/sign.ts",
            "const safeCompareSignature = (a, b) => a.length === b.length && timingSafeEqual(Buffer.from(a), Buffer.from(b));\nexport function checkSignature(sig, body) {\n  return safeCompareSignature(sign(body), sig);\n}\n",
        ),
        with(
            signed("a signature with a setting that is looked at", &[ask], quote),
            "src/sign.ts",
            "import { env } from './env';\nexport function checkSignature(sig, body) {\n  return timingSafeEqual(createHmac('sha256', env.HOOK_SECRET).update(body).digest('hex'), sig);\n}\nexport const other = z.object({ HOOK_SECRET: z.string().min(20) });\n",
        ),
        signed(
            "an object of a package",
            &[
                "const webhook = new Webhook(process.env.HOOK_SECRET);",
                "webhook.verify(req.rawBody, req.headers);",
            ],
            (3, "webhook.verify(req.rawBody, req.headers)"),
        ),
        with(
            signed("an object of a package from another file", &["webhook.verify(req.rawBody, req.headers);"], (2, "webhook.verify(req.rawBody, req.headers)")),
            "src/hook.ts",
            "export const webhook = new Webhook(process.env.HOOK_SECRET);\n",
        ),
    ]
}

pub(super) fn checks() -> Vec<Good> {
    let check = |what, lines: &[&str], value: &str, at| checked(what, "check", lines, value, at);
    let good = |what, code: &str| {
        let one = check(
            what,
            &["if (!isGood(req.body.path)) return;"],
            PATH,
            (2, "if (!isGood(req.body.path))"),
        );
        with(one, "src/good.ts", code)
    };
    let list = |what, code: &str| {
        let one = check(
            what,
            &["if (!ALLOWED.includes(req.body.path)) return;"],
            PATH,
            (2, "if (!ALLOWED.includes(req.body.path))"),
        );
        with(one, "src/allowed.ts", code)
    };
    vec![
        check(
            "a pattern of folders",
            &[r"if (!/^[\w-]+(?:\/[\w-]+)*$/.test(req.body.path)) return;"],
            PATH,
            (2, r"if (!/^[\w-]+(?:\/[\w-]+)*$/.test(req.body.path))"),
        ),
        check(
            "a set",
            &["const allowed = new Set(['a', 'b']);", "if (!allowed.has(req.body.path)) return;"],
            PATH,
            (3, "if (!allowed.has(req.body.path))"),
        ),
        check(
            "a value in small letters",
            &["if (!KINDS.includes(req.body.path.toLowerCase())) return;"],
            PATH,
            (2, "if (!KINDS.includes(req.body.path.toLowerCase()))"),
        ),
        list("a list with its type", "export const ALLOWED: string[] = ['a', 'b'];\n"),
        list("a list out of a setting", "export const ALLOWED = process.env.ALLOWED.split(',');\n"),
        list("a list that is held", "export const ALLOWED = Object.freeze(['a', 'b']);\n"),
        good("a path that is made whole first", "export function isGood(name) {\n  const full = path.resolve(ROOT, name);\n  return full.startsWith(ROOT);\n}\n"),
        with(
            check("a helper that looks at the field", &["if (!isGood(req.body)) return;"], PATH, (2, "if (!isGood(req.body))")),
            "src/good.ts",
            "export const isGood = (file) => KINDS.includes(file.path);\n",
        ),
        with(
            check("a helper that takes the field apart", &["if (!isGood(req.body)) return;"], PATH, (2, "if (!isGood(req.body))")),
            "src/good.ts",
            "export const isGood = ({ path }) => KINDS.includes(path);\n",
        ),
        with(
            check("a schema that takes others and names this", &["const read = fileSchema.parse(req.body);"], "read.path", (2, "fileSchema.parse(req.body)")),
            "src/schema.ts",
            "export const fileSchema = z.object({ path: z.enum(['a', 'b']) }).passthrough();\n",
        ),
        with(
            check("a schema that is taken apart", &["const { id, path } = fileSchema.parse(req.body);"], "path", (2, "fileSchema.parse(req.body)")),
            "src/schema.ts",
            "export const fileSchema = z.object({ id: z.string().uuid(), path: z.enum(['a', 'b']) });\n",
        ),
    ]
}
