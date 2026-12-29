//! A schema whose value is handed over under another name, and large files that hold no setting.

use super::{compared, lines, SILENT};

const T3: &str = "import { z } from 'zod'; import { createEnv } from '@t3-oss/env-core';\n";

/// What is said of an example with `MAIL_SERVER` and of code that starts with `schema`.
fn of(example: &str, schema: &str) -> Vec<String> {
    let code = format!("{T3}{schema}\ngo(process.env.SHOP_URL);\n");
    lines(&compared(&[
        ("package.json", r#"{"name":"shop","main":"src/index.ts"}"#),
        ("src/index.ts", &code),
        (".env.example", &format!("SHOP_URL=a\n{example}")),
    ]))
}

#[test]
fn a_schema_with_a_value_under_another_name() {
    for schema in [
        "export const env = createEnv({ server: { SMTP_HOST: z.string() }, runtimeEnv: { SMTP_HOST: process.env.MAIL_SERVER } });",
        "export const env = createEnv({ server: { SMTP_HOST: z.string() }, runtimeEnv: { SMTP_HOST: process.env['MAIL_SERVER'] } });",
        "export const env = createEnv({ server: { SMTP_HOST: z.string() }, runtimeEnv: { ...process.env, SMTP_HOST: process.env.MAIL_SERVER } });",
        "export const env = createEnv({ server: { SMTP_HOST: z.string() }, runtimeEnvStrict: { SMTP_HOST: process.env.MAIL_SERVER } });",
        "export const env = z.object({ SMTP_HOST: z.string() }).parse({ ...process.env, SMTP_HOST: process.env.MAIL_SERVER });",
    ] {
        assert_eq!(of("MAIL_SERVER=a\n", schema), SILENT, "{schema}");
        // The name in the environment is the one that is missing, and the one with the wrong letter.
        let without = of("", schema);
        assert!(without.iter().any(|l| l.contains("MAIL_SERVER")), "{schema}: {without:#?}");
        assert!(without.iter().all(|l| !l.contains("SMTP_HOST")), "{schema}: {without:#?}");
        let wrong = of("MAIL_SEVRER=a\n", schema);
        assert!(wrong[0].starts_with("other name: MAIL_SERVER"), "{schema}: {wrong:#?}");
    }
}

#[test]
fn a_schema_with_a_value_the_code_gives() {
    for value in [
        "'localhost'",
        "process.env.SMTP_HOST ?? 'localhost'",
        "config.host",
    ] {
        let schema = format!("export const env = createEnv({{ server: {{ SMTP_HOST: z.string() }}, runtimeEnv: {{ SMTP_HOST: {value} }} }});");
        assert_eq!(of("", &schema), SILENT, "{value}");
    }
}

#[test]
fn a_large_file_that_holds_no_setting() {
    use super::super::may_hold_a_setting as may;
    use crate::ends_files::{LONG_LINE, TOO_LARGE};
    for path in [
        "web/static/js/app.7f3a.js",
        "lib/vendor.mjs",
        "public/worker.cjs",
        "logs/run.log",
        "db/dump.sql",
        "data/feed.xml",
        "notes/first.ipynb",
        "data/linkage.dat",
        "data/cities.json",
        "report.html",
    ] {
        for why in [TOO_LARGE, LONG_LINE] {
            assert!(!may(path, why), "{path}: {why}");
        }
        assert!(may(path, "excluded by agreement"), "{path}");
    }
    // A long line in one of these may stand beside the settings of a program.
    assert!(!may("api/openapi.yaml", TOO_LARGE));
    assert!(may("api/openapi.yaml", LONG_LINE));
    for path in [
        "src/app.ts",
        "src/app.tsx",
        "app/settings.py",
        "main.go",
        "Makefile",
        ".env",
        "a.rb",
        // A program that is only here as it was built.
        "bin/cli.mjs",
    ] {
        assert!(may(path, LONG_LINE), "{path}");
    }
}

/// A class with `config`, whose field `dir` has a name of its own.
fn class(config: &str, field: &str, example: &str) -> Vec<String> {
    let code = format!(
        "from pydantic import Field\nfrom pydantic_settings import BaseSettings, SettingsConfigDict\n\
         class Log(BaseSettings):\n    model_config = SettingsConfigDict({config})\n    \
         url: str = 'a'\n    dir: str = {field}\nlog = Log()\n"
    );
    lines(&compared(&[
        ("app/log.py", &code),
        (".env.example", &format!("LOG_URL=a\n{example}=a\n")),
    ]))
}

#[test]
fn an_env_file_may_put_the_start_of_the_class_before_a_name_of_its_own() {
    let own = "Field(default='a', alias='log_dir')";
    let must = "Field(alias='log_dir')";
    for extra in ["'allow'", "'ignore'", "Extra.allow"] {
        let config = format!("env_prefix='LOG_', env_file='.env', extra={extra}");
        assert_eq!(class(&config, own, "LOG_LOG_DIR"), SILENT, "{extra}");
        assert_eq!(class(&config, must, "LOG_LOG_DIR"), SILENT, "{extra}");
        // The right name, and a wrong letter.
        assert_eq!(class(&config, must, "LOG_DIR"), SILENT, "{extra}");
        let wrong = class(&config, own, "LOG_DRI");
        assert!(wrong[0].starts_with("other name: LOG_DIR"), "{wrong:#?}");
    }
    // Without the file, or when more names are refused, only the own name is read.
    for config in [
        "env_prefix='LOG_', extra='allow'",
        "env_prefix='LOG_', env_file='.env'",
    ] {
        let wrong = class(config, own, "LOG_LOG_DIR");
        assert!(
            wrong[0].starts_with("other name: LOG_DIR"),
            "{config}: {wrong:#?}"
        );
    }
}

#[test]
fn the_end_of_a_name_is_no_name() {
    let of = |code: &str| {
        let code = format!("import os\nos.environ['SHOP_URL']\n{code}\n");
        let mut said = lines(&compared(&[
            ("app/a.py", &code),
            (".env.example", "SHOP_URL=a\nSEARCH_API_KEY=a\n"),
        ]));
        said.retain(|line| line.starts_with("other"));
        said
    };
    assert_eq!(of("if key.endswith('_API_KEY'):\n    pass"), SILENT);
    assert_eq!(of("own = setting('SEARCH_APIKEY')").len(), 1);
}
