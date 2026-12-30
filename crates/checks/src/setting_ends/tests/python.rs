//! What Python reads and sets, form by form.

use super::{owned, read, view};
use crate::setting_ends::form::{Kind, Need};

/// The names `code` reads in `app/settings.py`, each with what happens when it is missing.
fn needs(code: &str) -> Vec<(String, Need)> {
    needs_in(&[("app/settings.py", code)])
}

fn needs_in(files: &[(&str, &str)]) -> Vec<(String, Need)> {
    let files = owned(files);
    let ends = read(&view(&files));
    let mut found: Vec<_> = ends
        .reads
        .iter()
        // Whether it stops at once is a test of its own.
        .map(|r| (r.name.as_str().to_string(), r.need.min(Need::Must)))
        .collect();
    found.sort();
    found
}

fn sets(code: &str) -> Vec<String> {
    let files = owned(&[("app/run.py", code)]);
    let ends = read(&view(&files));
    let code = ends.sets.iter().filter(|s| s.kind == Kind::Code);
    code.map(|s| s.name.as_str().to_string()).collect()
}

fn one(name: &str, need: Need) -> Vec<(String, Need)> {
    vec![(name.to_string(), need)]
}

#[test]
fn a_read_says_what_happens_without_the_setting() {
    for (code, need) in [
        ("import os\nk = os.environ['MAIL_KEY']", Need::Must),
        ("from os import environ\nk = environ['MAIL_KEY']", Need::Must),
        ("import os as o\nk = o.environ[\"MAIL_KEY\"]", Need::Must),
        ("import os\nk = os.environ.get('MAIL_KEY')", Need::Needed),
        ("import os\nk = os.getenv('MAIL_KEY')", Need::Needed),
        ("from os import getenv\nk = getenv('MAIL_KEY', '')", Need::Needed),
        ("import os\nk = os.getenv('MAIL_KEY', None)", Need::Needed),
        ("import os\nk = os.getenv('MAIL_KEY', 'x')", Need::CanDoWithout),
        ("import os\nk = os.getenv('MAIL_KEY', default=3)", Need::CanDoWithout),
        ("import os\nk = os.getenv('MAIL_KEY') or 'x'", Need::CanDoWithout),
        ("import os\nk = os.getenv('MAIL_KEY') or ''", Need::Needed),
        ("import os\nif os.getenv('MAIL_KEY'):\n    go()", Need::CanDoWithout),
        ("import os\nk = 'MAIL_KEY' in os.environ", Need::CanDoWithout),
        ("import os\nif not os.getenv('MAIL_KEY'):\n    raise SystemExit('no key')", Need::Must),
        ("import os\nk = os.getenv('MAIL_KEY')\nif not k:\n    raise ValueError('no key')", Need::Must),
        ("import os, sys\nk = os.getenv('MAIL_KEY', '')\nif k is None or k == '':\n    sys.exit(1)", Need::Must),
        ("import os\nk = os.getenv('MAIL_KEY')\nassert k", Need::Must),
        ("import os\ntry:\n    k = os.environ['MAIL_KEY']\nexcept KeyError:\n    k = 'x'", Need::CanDoWithout),
        ("import os\nif 'MAIL_KEY' in os.environ:\n    pass\n", Need::CanDoWithout),
        ("import os\nNAME = 'MAIL_KEY'\nk = os.environ[NAME]", Need::Must),
    ] {
        assert_eq!(needs(code), one("MAIL_KEY", need), "{code}");
    }
}

#[test]
fn a_check_that_only_belongs_to_another_name_says_nothing() {
    let code = "import os\nk = os.getenv('MAIL_KEY')\nother = ask()\nif not other:\n    raise ValueError()";
    assert_eq!(needs(code), one("MAIL_KEY", Need::Needed));
}

#[test]
fn a_name_goes_through_the_helper_that_reads_it() {
    let helper = "import os\ndef flag(name, default=False):\n    raw = os.environ.get(name)\n    return default if raw is None else raw == '1'\n";
    for (code, need) in [
        ("k = flag('MAIL_ON')", Need::Needed),
        ("k = flag('MAIL_ON', True)", Need::CanDoWithout),
        ("k = flag(name='MAIL_ON', default=True)", Need::CanDoWithout),
    ] {
        assert_eq!(
            needs(&format!("{helper}{code}")),
            one("MAIL_ON", need),
            "{code}"
        );
    }
    let strict = "import os\ndef need(name, *args):\n    value = os.environ.get(name)\n    if value is None:\n        if args:\n            return args[0]\n        raise RuntimeError(name)\n    return value\n";
    assert_eq!(
        needs(&format!("{strict}k = need('MAIL_KEY')")),
        one("MAIL_KEY", Need::Must)
    );
    assert_eq!(
        needs(&format!("{strict}k = need('MAIL_KEY', 'x')")),
        one("MAIL_KEY", Need::CanDoWithout)
    );
    // In another file, and through a second helper.
    let found = needs_in(&[
        ("app/env.py", strict),
        (
            "app/more.py",
            "from app.env import need\ndef number(key):\n    return int(need(key))\n",
        ),
        (
            "app/settings.py",
            "from app.more import number\nPORT = number('MAIL_PORT')\n",
        ),
    ]);
    assert_eq!(found, one("MAIL_PORT", Need::Must));
}

#[test]
fn settings_that_come_in_as_a_value_are_followed() {
    for code in [
        "import os\ndef load(env=None):\n    env = os.environ if env is None else env\n    return env['MAIL_KEY']",
        "import os\ndef load(env=os.environ):\n    return env['MAIL_KEY']",
        "import os\ndef load(env):\n    return env['MAIL_KEY']\nload(os.environ)",
        "import os\nenv = dict(os.environ)\nk = env['MAIL_KEY']",
    ] {
        assert_eq!(needs(code), one("MAIL_KEY", Need::Must), "{code}");
    }
    assert_eq!(needs("env = load()\nk = env['MAIL_KEY']"), []);
}

#[test]
fn packages_that_read_settings_are_known() {
    let django = "import environ\nenv = environ.Env(MAIL_ON=(bool, False))\n";
    let environs = "from environs import Env\nenv = Env()\n";
    let decouple = "from decouple import config, Csv\n";
    for (base, code, name, need) in [
        (django, "k = env('MAIL_KEY')", "MAIL_KEY", Need::Must),
        (django, "k = env('MAIL_ON')", "MAIL_ON", Need::CanDoWithout),
        (
            django,
            "k = env.bool('MAIL_ON')",
            "MAIL_ON",
            Need::CanDoWithout,
        ),
        (django, "k = env.str('MAIL_KEY')", "MAIL_KEY", Need::Must),
        (
            django,
            "k = env('MAIL_KEY', cast=str)",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            django,
            "k = env('MAIL_KEY', default='x')",
            "MAIL_KEY",
            Need::CanDoWithout,
        ),
        (
            django,
            "k = env.int('MAIL_PORT', 25)",
            "MAIL_PORT",
            Need::CanDoWithout,
        ),
        (django, "k = env.db()", "DATABASE_URL", Need::Must),
        (
            django,
            "k = env.db('MAIL_DB_URL')",
            "MAIL_DB_URL",
            Need::Must,
        ),
        (environs, "k = env.str('MAIL_KEY')", "MAIL_KEY", Need::Must),
        (
            environs,
            "k = env.str('MAIL_KEY', 'x')",
            "MAIL_KEY",
            Need::CanDoWithout,
        ),
        (
            environs,
            "with env.prefixed('MAIL_'):\n    k = env('KEY')",
            "MAIL_KEY",
            Need::Must,
        ),
        (decouple, "k = config('MAIL_KEY')", "MAIL_KEY", Need::Must),
        (
            decouple,
            "k = config('MAIL_KEY', default='', cast=Csv())",
            "MAIL_KEY",
            Need::Needed,
        ),
        (
            decouple,
            "k = config('MAIL_KEY', default='x')",
            "MAIL_KEY",
            Need::CanDoWithout,
        ),
        (
            "import dj_database_url\n",
            "k = dj_database_url.config()",
            "DATABASE_URL",
            Need::Needed,
        ),
        (
            "import dj_database_url\n",
            "k = dj_database_url.config(default='x')",
            "DATABASE_URL",
            Need::CanDoWithout,
        ),
        (
            "from starlette.config import Config\nconfig = Config('.env')\n",
            "k = config('MAIL_KEY')",
            "MAIL_KEY",
            Need::Must,
        ),
    ] {
        assert_eq!(needs(&format!("{base}{code}")), one(name, need), "{code}");
    }
    // The settings of another tool are none of the app.
    assert_eq!(
        needs("from flask import current_app\nk = current_app.config['MAIL_KEY']"),
        []
    );
}

#[test]
fn a_class_of_settings_reads_its_fields() {
    let base = "from pydantic import Field, AliasChoices\nfrom pydantic_settings import BaseSettings, SettingsConfigDict\n";
    for (fields, name, need) in [
        ("    mail_key: str", "MAIL_KEY", Need::Must),
        ("    mail_key: str = 'x'", "MAIL_KEY", Need::CanDoWithout),
        ("    mail_key: str = ''", "MAIL_KEY", Need::Needed),
        ("    mail_key: str | None = None", "MAIL_KEY", Need::Needed),
        ("    mail_key: str = Field(...)", "MAIL_KEY", Need::Must),
        (
            "    mail_key: str = Field(min_length=3)",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            "    mail_key: str = Field(default='x')",
            "MAIL_KEY",
            Need::CanDoWithout,
        ),
        (
            "    mail_key: list = Field(default_factory=list)",
            "MAIL_KEY",
            Need::CanDoWithout,
        ),
        (
            "    key: str = Field(alias='MAIL_KEY')",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            "    key: str = Field(validation_alias=AliasChoices('MAIL_KEY'))",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            // Only the class of `pydantic` before version 2 takes this name.
            "    mail_key: str = Field('x', env='KEY')",
            "MAIL_KEY",
            Need::CanDoWithout,
        ),
        (
            "    model_config = SettingsConfigDict(env_prefix='MAIL_')\n    key: str",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            "    model_config = {'env_prefix': 'mail_'}\n    key: str",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            "    key: str\n    class Config:\n        env_prefix = 'MAIL_'",
            "MAIL_KEY",
            Need::Must,
        ),
        (
            "    _private: str = 'x'\n    LIST: ClassVar[list] = []\n    mail_key: str",
            "MAIL_KEY",
            Need::Must,
        ),
    ] {
        let code = format!("{base}class Settings(BaseSettings):\n{fields}\n");
        assert_eq!(needs(&code), one(name, need), "{fields}");
    }
    // The fields of the classes it is made from, also from another file.
    let found = needs_in(&[
        ("app/parts.py", "from pydantic import BaseModel\nclass Mail(BaseModel):\n    mail_key: str\n"),
        ("app/settings.py", "from pydantic_settings import BaseSettings\nfrom app.parts import Mail\nclass Settings(Mail, BaseSettings):\n    pass\n"),
    ]);
    assert_eq!(found, one("MAIL_KEY", Need::Must));
    // A class that reads no settings.
    assert_eq!(
        needs("from pydantic import BaseModel\nclass Mail(BaseModel):\n    mail_key: str\n"),
        []
    );
}

#[test]
fn names_that_the_code_sets() {
    for code in [
        "import os\nos.environ['MAIL_KEY'] = 'x'",
        "import os\nos.environ.setdefault('MAIL_KEY', 'x')",
        "import os\nos.putenv('MAIL_KEY', 'x')",
        "import os\nos.environ.update({'MAIL_KEY': 'x'})",
        "import os\nos.environ.update(MAIL_KEY='x')",
        "import os\nenv = {**os.environ, 'MAIL_KEY': 'x'}",
        "import os\nenv = dict(os.environ, MAIL_KEY='x')",
        "import os\nenv = os.environ.copy()\nenv['MAIL_KEY'] = 'x'",
    ] {
        assert_eq!(sets(code), ["MAIL_KEY"], "{code}");
        assert_eq!(needs(code), [], "{code}");
    }
}
