//! How the code reads a setting.

use super::{app, lines, owned, reads, view};
use crate::setting_ends::read;

#[test]
fn every_form_of_a_read_is_found_once() {
    for code in [
        "send(process.env.MAIL_API_KEY!);",
        "send(process.env['MAIL_API_KEY'] as string);",
        "send(process.env.MAIL_API_KEY ?? 'x');",
        "send(import.meta.env.MAIL_API_KEY);",
        "send(Bun.env.MAIL_API_KEY);",
        "send(Deno.env.get('MAIL_API_KEY'));",
        "import { env } from 'node:process'; send(env.MAIL_API_KEY);",
        "const env = process.env; send(env.MAIL_API_KEY);",
        "const { MAIL_API_KEY } = process.env; send(MAIL_API_KEY);",
        "const { MAIL_API_KEY: key } = process.env; send({ key });",
        "const { MAIL_API_KEY = 'x' } = process.env;",
        "const { MAIL_API_KEY: key = 'x' } = process.env;",
        "if ('MAIL_API_KEY' in process.env) start();",
    ] {
        assert_eq!(reads(code), 1, "{code}");
    }
    // What is only written is not read.
    assert_eq!(reads("process.env.MAIL_API_KEY = 'x';"), 0);
}

#[test]
fn a_helper_that_takes_the_name_is_followed_to_its_calls() {
    let strict = "function must(name: string) {
        const value = process.env[name];
        if (!value) throw new Error(name);
        return value;
    }";
    assert_eq!(reads(&format!("{strict}\nsend(must('MAIL_API_KEY'));")), 1);
    let lax = "const get = (name, other) => process.env[name] ?? other;";
    assert_eq!(reads(&format!("{lax}\nsend(get('MAIL_API_KEY', 'x'));")), 1);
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
    for code in [
        "import { z } from 'zod'; const Env = z.object({ MAIL_API_KEY: custom() }); export const env = Env.parse(process.env);",
        "import { z } from 'zod'; z.object({ MAIL_API_KEY: z.string() }).strict().safeParse(process.env);",
        "import { z } from 'zod'; z.object({ MAIL_API_KEY: z.string() }).partial().parse(process.env);",
        "import { z } from 'zod'; const A = z.object({}); A.extend({ MAIL_API_KEY: z.string() }).parse(process.env);",
        "import { z } from 'zod'; const A = z.object({ MAIL_API_KEY: z.string() }); z.object({}).merge(A).parse({ ...process.env });",
        "import { createEnv } from '@t3-oss/env-nextjs'; import { z } from 'zod';
         createEnv({ server: { MAIL_API_KEY: z.string() }, client: {}, runtimeEnv: process.env });",
    ] {
        assert_eq!(reads(code), 1, "{code}");
    }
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
    // `api_mail_key` of a settings class reads `API_MAIL_KEY`, which no search for the word shows.
    let more = [
        ("config/.env.example", "API_MAIL_KEY=\n"),
        (
            "jobs/a.py",
            "class Settings(BaseSettings):\n    mail_key: str",
        ),
    ];
    assert_eq!(
        lines(&app(super::SEND, &more)),
        ["not compared: MAIL_API_KEY: a part that is not read may use or set the name"]
    );
}
