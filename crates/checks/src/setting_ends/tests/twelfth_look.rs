//! A wrong letter in the code, when an installed package may read the right name, and in short words.

use super::{compared, read, view};

/// The certain pairs, the ones for a person and the open ones of code that asks for `name`, beside
/// an example with `right` and a list of packages.
fn asked(name: &str, right: &str, packages: &str, more: &str) -> (usize, usize, usize) {
    let import = if packages.is_empty() {
        ""
    } else {
        "import openai\n"
    };
    let code = format!(
        "{import}import os\na = os.environ['SHOP_URL']\nb = os.environ['SHOP_PAGE']\nc = os.getenv('{name}', 'a')\n"
    );
    let example = format!("SHOP_URL=a\nSHOP_PAGE=a\n{right}=a\n");
    let files = [
        ("app/a.py", code.as_str()),
        (".env.example", example.as_str()),
        ("requirements.txt", packages),
        ("app/b.py", more),
    ];
    let found = compared(&files);
    let held = found.other_names.iter().filter(|o| o.is_held()).count();
    let open = found.not_compared.iter().filter(|n| n.similar.is_some());
    (found.other_names.len() - held, held, open.count())
}

#[test]
fn a_package_that_reads_the_right_name_explains_no_wrong_letter() {
    let package = "openai==1.0\n";
    let right = "OPENAI_API_KEY";
    assert_eq!(asked("OPENAI_API_KY", right, package, ""), (1, 0, 0));
    // Glued words are the same mistake.
    assert_eq!(asked("OPENAIAPI_KEY", right, package, ""), (1, 0, 0));
    assert_eq!(asked(right, right, package, ""), (0, 0, 0));
    // Somebody means the word, so there may be two settings: one of the package, one of the app.
    let more = "MAIN_KY_LIST = 1\n";
    assert_eq!(asked("OPENAI_API_KY", right, package, more), (0, 0, 1));
    // The first word may be another thing altogether.
    assert_eq!(asked("OPENNI_API_KEY", right, package, ""), (0, 1, 0));
    // Another word is no wrong letter.
    assert_eq!(asked("OPENAI_API_HOST", right, package, "").0, 0);
}

#[test]
fn a_wrong_letter_in_a_short_word_that_every_app_has() {
    let both = "print('SHOP_HOST and more')\n";
    assert_eq!(asked("SHOP_HST", "SHOP_HOST", "", both), (1, 0, 0));
    assert_eq!(
        asked("SHOP_PRT", "SHOP_PORT", "", "print('SHOP_PORT')\n"),
        (1, 0, 0)
    );
    assert_eq!(asked("SHOP_HOST", "SHOP_HOST", "", both), (0, 0, 0));
    // A variable of two or three letters says nothing, and another name with the word does.
    let more = "print('SHOP_HOST')\nfor hst in all: pass\n";
    assert_eq!(asked("SHOP_HST", "SHOP_HOST", "", more), (1, 0, 0));
    let more = "print('SHOP_HOST')\nMAIN_HST_LIST = 1\n";
    assert_eq!(asked("SHOP_HST", "SHOP_HOST", "", more).0, 0);
    // Short words that are meant.
    for (name, right) in [
        ("SHOP_AI_KIND", "SHOP_API_KIND"),
        ("SHOP_IP", "SHOP_ID"),
        ("SHOP_CC", "SHOP_BCC"),
        ("SHOP_UID", "SHOP_ID"),
        ("SHOP_POST", "SHOP_PORT"),
        ("SHOP_DB", "SHOP_DBS"),
    ] {
        let both = format!("print('{right}')\n");
        assert_eq!(asked(name, right, "", &both).0, 0, "{name}");
    }
}

#[test]
fn a_wrong_name_that_the_code_sets_as_well() {
    let set = "import os\ndef keep(value):\n    os.environ['SHOP_PROVDER'] = value\n";
    let known = "print('SHOP_PROVIDER')\n";
    let both = format!("{set}{known}");
    assert_eq!(asked("SHOP_PROVDER", "SHOP_PROVIDER", "", &both), (1, 0, 0));
    assert_eq!(asked("SHOP_PROVDER", "SHOP_PROVIDER", "", set), (1, 0, 0));
    // The word stands elsewhere, so it may be meant: both names have their line.
    let more = format!("{both}provder = 1\n");
    assert_eq!(asked("SHOP_PROVDER", "SHOP_PROVIDER", "", &more), (0, 0, 1));
    // A name that is like no other needs no line.
    let other = "import os\nos.environ['SHOP_COLOR'] = 'a'\nprint('SHOP_PROVIDER')\n";
    assert_eq!(asked("SHOP_COLOR", "SHOP_PROVIDER", "", other), (0, 0, 0));
    // The code hands the value of the right one on.
    let handed = "import os\nos.environ['SHOP_PROVDER'] = os.environ['SHOP_PROVIDER']\n";
    assert_eq!(asked("SHOP_PROVDER", "SHOP_PROVIDER", "", handed).0, 0);
    // Both words are meant.
    let mode = "import os\nos.environ['SHOP_MODE'] = 'a'\nmode = 1\nprint('SHOP_MODEL')\n";
    assert_eq!(asked("SHOP_MODE", "SHOP_MODEL", "", mode).0, 0);
    // The right name is set too.
    let right = set.replace("PROVDER", "PROVIDER");
    assert_eq!(
        asked("SHOP_PROVIDER", "SHOP_PROVIDER", "", &right),
        (0, 0, 0)
    );
}

/// The names a class of settings reads, with `import` and `config` above the field.
fn of_class(import: &str, config: &str, field: &str) -> Vec<String> {
    let code = format!(
        "{import}\nclass Settings(BaseSettings):\n    {config}\n    keep_open: bool = {field}\nsettings = Settings()\n"
    );
    let files = [("app/a.py".to_string(), code)];
    let ends = read(&view(&files));
    let mut names: Vec<String> = ends
        .reads
        .iter()
        .map(|r| r.name.as_str().to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn a_name_in_env_counts_only_in_the_old_form_of_the_settings_class() {
    let new = "from pydantic_settings import BaseSettings, SettingsConfigDict";
    let old = "from pydantic import BaseSettings";
    let prefix = "model_config = SettingsConfigDict(env_prefix='SHOP_')";
    let in_env = "Field(False, env='KEEP')";
    assert_eq!(of_class(new, prefix, in_env), ["SHOP_KEEP_OPEN"]);
    assert_eq!(of_class(new, "x = 1", in_env), ["KEEP_OPEN"]);
    // An alias counts in both, without the prefix.
    let alias = "Field(False, validation_alias='KEEP')";
    assert_eq!(of_class(new, prefix, alias), ["KEEP"]);
    assert_eq!(
        of_class(new, prefix, "Field(False, alias='KEEP')"),
        ["KEEP"]
    );
    // The old form.
    assert_eq!(of_class(old, "x = 1", in_env), ["KEEP"]);
    let class = "class Config:\n        env_prefix = 'SHOP_'";
    assert_eq!(of_class(old, class, in_env), ["KEEP"]);
}

/// The certain pairs, the ones for a person and the open ones, with `page` as the README.
fn told(name: &str, right: &str, page: &str) -> (usize, usize, usize) {
    let code = format!("import os\na = os.environ['SHOP_PAGE']\nb = os.environ['{name}']\n");
    let example = format!("SHOP_PAGE=a\n{right}=a\n");
    let files = [
        ("app/a.py", code.as_str()),
        (".env.example", example.as_str()),
        ("README.md", page),
    ];
    let found = compared(&files);
    let held = found.other_names.iter().filter(|o| o.is_held()).count();
    let open = found.not_compared.iter().filter(|n| n.similar.is_some());
    (found.other_names.len() - held, held, open.count())
}

#[test]
fn a_page_that_tells_what_to_set_is_on_the_side_of_the_example() {
    let (name, right) = ("SHOP_KEY", "SHOP_API_KEY");
    let page = "Put the key of your account in `SHOP_API_KEY` before you start.\n";
    assert_eq!(told(name, right, page), (1, 0, 0));
    assert_eq!(told(right, right, page), (0, 0, 0));
    // Something else reads it, says the page.
    for page in [
        "The client library reads `SHOP_API_KEY` by itself.\n",
        "`SHOP_API_KEY` is used by the worker of another team.\n",
        "The SDK takes the key from `SHOP_API_KEY`.\n",
        "Put the key in `SHOP_API_KEY` first.\n\nThe agent picks up `SHOP_API_KEY` automatically.\n",
    ] {
        assert_eq!(told(name, right, page), (0, 1, 0), "{page}");
    }
    // A page names both, so there may be two settings.
    let both = "Put the key in `SHOP_API_KEY` first. The till has a `SHOP_KEY` of its own.\n";
    assert_eq!(told(name, right, both).0, 0);
}
