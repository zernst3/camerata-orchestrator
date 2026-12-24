//! How the code reads a setting, and whether it can do without.

use super::{app, lines, need, owned, view};
use crate::setting_ends::form::Need::{Needed, NotShown, Optional};
use crate::setting_ends::read;

#[test]
fn code_that_stops_without_a_setting_or_uses_it_as_it_is_needs_it() {
    for code in [
        "send(process.env.MAIL_API_KEY!);",
        "send(process.env.MAIL_API_KEY);",
        "send(process.env['MAIL_API_KEY'] as string);",
        "send(import.meta.env.MAIL_API_KEY);",
        "send(Bun.env.MAIL_API_KEY);",
        "send(Deno.env.get('MAIL_API_KEY'));",
        "import { env } from 'node:process'; send(env.MAIL_API_KEY);",
        "const env = process.env; send(env.MAIL_API_KEY);",
        "const h = `Bearer ${process.env.MAIL_API_KEY}`;",
        "const parts = process.env.MAIL_API_KEY.split(',');",
        "const client = new Mail({ apiKey: process.env.MAIL_API_KEY });",
        "const key = process.env.MAIL_API_KEY; if (!key) throw new Error('missing');",
        "const key = process.env.MAIL_API_KEY; if (!key || !other) { process.exit(1); }",
        "if (process.env.MAIL_API_KEY === undefined) { throw new Error('missing'); }",
        "const key = process.env.MAIL_API_KEY; send(key);",
        "const { MAIL_API_KEY } = process.env; send(MAIL_API_KEY);",
        "const { MAIL_API_KEY: key } = process.env; send({ key });",
    ] {
        assert_eq!(need(code), [Needed], "{code}");
    }
}

#[test]
fn a_default_a_test_or_a_comparison_makes_it_optional() {
    for code in [
        "send(process.env.MAIL_API_KEY ?? 'x');",
        "send(process.env.MAIL_API_KEY || '');",
        "send(Number(process.env.MAIL_API_KEY) || 5);",
        "send(process.env.OTHER ?? process.env.MAIL_API_KEY);",
        "if (process.env.MAIL_API_KEY) start();",
        "const on = process.env.MAIL_API_KEY === 'true';",
        "const on = !!process.env.MAIL_API_KEY;",
        "const on = Boolean(process.env.MAIL_API_KEY);",
        "const list = process.env.MAIL_API_KEY?.split(',');",
        "const x = process.env.MAIL_API_KEY ? a : b;",
        "process.env.MAIL_API_KEY && start();",
        "const { MAIL_API_KEY = 'x' } = process.env;",
        "const { MAIL_API_KEY: key = 'x' } = process.env;",
        "const key = process.env.MAIL_API_KEY; if (key) start(key);",
        "const key = process.env.MAIL_API_KEY; if (!key) return new Response('off');",
        "process.env.MAIL_API_KEY = 'x';",
        "if ('MAIL_API_KEY' in process.env) start();",
    ] {
        assert_eq!(need(code), [Optional], "{code}");
    }
}

#[test]
fn what_the_code_does_not_show_is_said() {
    for code in [
        "export const key = process.env.MAIL_API_KEY;",
        "export const config = { key: process.env.MAIL_API_KEY };",
        "const read = () => process.env.MAIL_API_KEY;",
        // The library can do without these.
        "Sentry.init({ dsn: process.env.MAIL_API_KEY });",
        "new OpenAI({ baseURL: process.env.MAIL_API_KEY });",
        "function send(key) { return key ?? 1; } send(process.env.MAIL_API_KEY);",
        "console.log(process.env.MAIL_API_KEY);",
        "logger.info({ key: process.env.MAIL_API_KEY });",
    ] {
        assert_eq!(need(code), [NotShown], "{code}");
    }
    let found = app("export const key = process.env.MAIL_API_KEY;", &[]);
    assert_eq!(
        lines(&found),
        ["not compared: MAIL_API_KEY: the code doesn't show whether it can do without the setting"]
    );
}

#[test]
fn a_helper_that_takes_the_name_is_followed_to_its_calls() {
    let strict = "function must(name: string) {
        const value = process.env[name];
        if (!value) throw new Error(name);
        return value;
    }";
    assert_eq!(
        need(&format!("{strict}\nsend(must('MAIL_API_KEY'));")),
        [Needed]
    );
    let with_default = "const get = (name, other) => {
        const value = process.env[name] ?? other;
        if (!value) throw new Error(name);
        return value;
    };";
    let calls = "send(get('MAIL_API_KEY', 'x'));";
    assert_eq!(need(&format!("{with_default}\n{calls}")), [Optional]);
    let lax = "const get = (name) => process.env[name];\nsend(get('MAIL_API_KEY'));";
    assert_eq!(need(lax), [NotShown]);
    let across = owned(&[
        ("src/env.ts", &format!("export {strict}")),
        (
            "src/a.ts",
            "import { must } from './env';\nsend(must('MAIL_API_KEY'));",
        ),
    ]);
    let ends = read(&view(&across));
    assert_eq!(ends.reads.len(), 1);
    assert_eq!(
        (ends.reads[0].place.file.as_str(), ends.reads[0].place.line),
        ("src/a.ts", 2)
    );
    assert!(ends.not_read.is_empty(), "{:?}", ends.not_read);
}

#[test]
fn a_schema_names_its_settings() {
    let parsed = |fields: &str| {
        need(&format!(
            "import {{ z }} from 'zod';\nconst Env = z.object({{ {fields} }});\nexport const env = Env.parse(process.env);"
        ))
    };
    for field in [
        "z.string()",
        "z.string().min(1)",
        "z.coerce.number()",
        "z.enum(['a'])",
    ] {
        assert_eq!(
            parsed(&format!("MAIL_API_KEY: {field}")),
            [Needed],
            "{field}"
        );
    }
    for field in [
        "z.string().optional()",
        "z.string().default('x')",
        "z.string().min(1).nullish()",
        "z.optional(z.string())",
        "z.coerce.boolean()",
        "z.string().optional().transform((v) => v)",
    ] {
        assert_eq!(
            parsed(&format!("MAIL_API_KEY: {field}")),
            [Optional],
            "{field}"
        );
    }
    assert_eq!(parsed("MAIL_API_KEY: custom()"), [NotShown]);
    for code in [
        "import { z } from 'zod'; z.object({ MAIL_API_KEY: z.string() }).strict().safeParse(process.env);",
        "import { z } from 'zod'; const A = z.object({}); A.extend({ MAIL_API_KEY: z.string() }).parse(process.env);",
        "import { z } from 'zod'; const A = z.object({ MAIL_API_KEY: z.string() }); z.object({}).merge(A).parse({ ...process.env });",
        "import { createEnv } from '@t3-oss/env-nextjs'; import { z } from 'zod';
         createEnv({ server: { MAIL_API_KEY: z.string() }, client: {}, runtimeEnv: process.env });",
    ] {
        assert_eq!(need(code), [Needed], "{code}");
    }
    let partial = "import { z } from 'zod'; z.object({ MAIL_API_KEY: z.string() }).partial().parse(process.env);";
    assert_eq!(need(partial), [Optional]);
}

#[test]
fn a_read_without_a_name_is_said() {
    for (code, count) in [
        ("export const get = (k) => process.env[`X_${k}`];", 1),
        ("spawn('x', { env: { ...process.env } });", 1),
        ("load(process.env);", 1),
        ("const { A_KEY, ...rest } = process.env;", 1),
        ("Schema.parse(process.env);", 1),
        ("const all = Deno.env.toObject();", 1),
        ("const env = process.env; send(env.MAIL_API_KEY);", 0),
        (
            "import { z } from 'zod'; z.object({}).parse(process.env);",
            0,
        ),
    ] {
        let files = owned(&[("src/app.ts", code)]);
        let ends = read(&view(&files));
        assert_eq!(ends.not_read.len(), count, "{code}: {:?}", ends.not_read);
    }
}

#[test]
fn a_file_type_that_is_not_read_is_said_when_it_reads_settings() {
    for (path, code) in [
        ("jobs/a.py", "import os\nkey = os.environ['X']"),
        ("jobs/a.py", "key = os.getenv('X')"),
        (
            "jobs/a.py",
            "class Settings(BaseSettings):\n    mail_key: str",
        ),
        ("src/a.vue", "<script>send(import.meta.env.VITE_X)</script>"),
        (
            "src/a.svelte",
            "<script>import { X } from '$env/static/public'</script>",
        ),
    ] {
        let files = owned(&[(path, code)]);
        let ends = read(&view(&files));
        assert_eq!(ends.not_read.len(), 1, "{path}: {code}");
    }
    for path in ["jobs/a.py", "src/a.vue", "tests/a.py"] {
        let code = if path == "tests/a.py" {
            "os.environ['X']"
        } else {
            "x = 1"
        };
        let files = owned(&[(path, code)]);
        assert!(read(&view(&files)).not_read.is_empty(), "{path}");
    }
    // `mail_key` of a settings class reads `MAIL_KEY`, which no search for the word shows.
    let more = [
        ("config/.env.example", "MAIL_KEY=\n"),
        (
            "jobs/a.py",
            "class Settings(BaseSettings):\n    mail_key: str",
        ),
    ];
    assert_eq!(
        lines(&app(super::SEND, &more)),
        ["not compared: MAIL_API_KEY: a part that is not read may hold the name"]
    );
}
