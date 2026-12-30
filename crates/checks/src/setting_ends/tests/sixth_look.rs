//! What the sixth look of the review showed, and what random changes in 230 new apps did.

use super::{compared, lines};

/// The lines about pairs, for code that reads `one` with a default, and an example with `other`.
fn pair(one: &str, other: &str, reads_both: bool) -> Vec<String> {
    let more = format!("d = os.environ['{other}']\n");
    let more = if reads_both {
        more
    } else {
        format!("KEPT = ['{other}']\n")
    };
    let code = format!(
        "import os\na = os.environ['SHOP_URL']\nc = os.environ.get('{one}', 'a')\n\n\n\n{more}"
    );
    let example = format!("SHOP_URL=a\n{other}=a\n");
    let all = compared(&[("app/a.py", &code), (".env.example", &example)]);
    let held = all.other_names.iter().map(|o| (o.is_held(), o.words()));
    held.map(|(is_held, words)| format!("{} {words}", if is_held { "held" } else { "certain" }))
        .collect()
}

#[test]
fn two_settings_that_differ_in_a_letter() {
    for (one, other) in [("SMTP_BCC", "SMTP_CC"), ("TIMEOUT_S", "TIMEOUT_MS")] {
        for reads_both in [true, false] {
            assert_eq!(pair(one, other, reads_both), [""; 0], "{one}");
        }
    }
    let both = "held the example file names another spelling, and nothing we read sets this one; the code reads both names, and they may be two settings";
    for (one, other) in [
        ("MAIL_MODE", "MAIL_MODEL"),
        ("MAIL_TOKN", "MAIL_TOKEN"),
        ("MAIL_KY", "MAIL_KEY"),
    ] {
        assert_eq!(pair(one, other, true), [both], "{one}");
        let said = pair(one, other, false);
        assert!(said[0].starts_with("certain "), "{one}: {said:#?}");
    }
}

#[test]
fn a_name_with_the_word_of_a_tool_that_the_app_reads() {
    for (read, wrong) in [
        ("HF_TOKEN", "HF_TOKN"),
        ("PLAYWRIGHT_BROWSER", "PLAYWRIGHT_BROWSR"),
        ("POETRY_HOME_DIR", "POETRY_HOME_DRI"),
        ("NODE_ENV", "NODE_NV"),
    ] {
        let code = format!("import os\na = os.environ['SHOP_URL'], os.environ['{read}']\n");
        let compose = |name: &str| {
            format!("services:\n  web:\n    build: .\n    environment:\n      SHOP_URL: a\n      {name}: a\n")
        };
        let (first, second) = (compose(read), compose(wrong));
        let files = [
            ("app/a.py", code.as_str()),
            ("compose.yml", &first),
            ("compose.dev.yml", &second),
        ];
        let said = lines(&compared(&files));
        let wanted = format!("other name: {read} @ app/a.py:2 and {wrong} @ compose.dev.yml:6");
        assert!(said.contains(&wanted), "{said:#?}");
    }
}

#[test]
fn a_batch_file_that_asks_for_a_setting_sets_none() {
    let code = "import os\na = os.environ['SHOP_URL']\nb = os.environ['QUEUE_URL']\n";
    let of = |text: &str| {
        let files = [
            ("app/a.py", code),
            ("start.bat", text),
            (".env.example", "SHOP_URL=a\n"),
        ];
        lines(&compared(&files))
    };
    let missing = ["missing: QUEUE_URL @ app/a.py:3, to start"];
    assert_eq!(of("IF \"%QUEUE_URL%\" == \"\" EXIT 1\n"), missing);
    assert_eq!(of("echo %QUEUE_URL%\n"), missing);
    assert_ne!(of("set QUEUE_URL=a\n"), missing);
}

#[test]
fn an_arm_of_a_choice_in_a_folder() {
    let main = |load: &str| {
        format!("const a = process.env.SHOP_URL;\nconst kind = process.argv[2];\n{load}\n")
    };
    let of = |load: &str| {
        let part = "const k = process.env.AWS_KEY;\nif (!k) throw new Error('no key');\nmodule.exports = k;\n";
        let files = [
            (".env.example", "SHOP_URL=a\n"),
            ("src/index.js", &main(load)),
            ("src/stores/aws.js", part),
            ("src/stores/local.js", "module.exports = 1;"),
        ];
        lines(&compared(&files))
    };
    let open = "not compared: AWS_KEY: a part of the code stops without it, and the example file doesn't name it";
    for load in [
        "const s = kind === 'aws' ? require('./stores/aws') : require('./stores/local');",
        "const s = kind === 'local' ? require('./stores/local') : require('./stores/aws');",
        "async function go() { return import('./stores/aws'); }",
    ] {
        assert_eq!(of(load), [open], "{load}");
    }
    assert_eq!(
        of("const s = require('./stores/aws');"),
        ["missing: AWS_KEY @ src/stores/aws.js:1, to start"]
    );
}

#[test]
fn a_name_that_stands_in_a_message_or_a_text() {
    let code = "import os\na = os.environ.get('QUEUE_MAIN_HOST', 'a')\n";
    let of = |path: &str, text: &str| {
        let files = [
            ("app/a.py", code),
            (path, text),
            (".env.example", "QUEUE_HOST=a\n"),
        ];
        lines(&compared(&files))
    };
    for (path, text) in [
        ("app/b.py", "missing = []\nmissing.append('QUEUE_HOST')\n"),
        ("app/b.ts", "errors.push(\"QUEUE_HOST\");"),
        (
            "audit.json",
            "{\"text\": \"Take the key from QUEUE_HOST and go on\"}",
        ),
        ("a.xml", "<a>Set QUEUE_HOST first.</a>"),
        ("docs/a.html", "<td><code>QUEUE_HOST</code></td>"),
    ] {
        let said = of(path, text);
        assert!(said[0].starts_with("other name: "), "{path}: {said:#?}");
    }
    for (path, text) in [
        ("app/b.py", "names.append('QUEUE_HOST')\n"),
        ("a.json", "{\"variable\": \"QUEUE_HOST\"}"),
        ("a.xml", "<a>${QUEUE_HOST}</a>"),
    ] {
        let said = of(path, text);
        assert!(
            !said.iter().any(|l| l.starts_with("other name")),
            "{path}: {said:#?}"
        );
    }
}

#[test]
fn a_sentence_on_a_page_reads_no_wrong_letter() {
    let of = |name: &str, page: &str| {
        let code = format!("import os\na = os.environ.get('{name}', 'a')\n");
        let all = compared(&[
            ("app/a.py", &code),
            ("docs/a.md", page),
            (".env.example", "QUEUE_HOST=a\n"),
        ]);
        all.other_names
            .iter()
            .map(|o| o.is_held())
            .collect::<Vec<_>>()
    };
    let page = "The setting QUEUE_HOST tells where the queue is.\n";
    for name in ["QUEUE_HOTS", "QUEU_HOST", "HOST_QUEUE", "QUEUE_MAIN_HOST"] {
        assert_eq!(of(name, page), [false], "{name}");
    }
    let page = "The client of the queue reads QUEUE_HOST.\n";
    assert_eq!(of("QUEUE_MAIN_HOST", page), [true]);
}

/// Whether the wrong `name` is certain, for `code` beside an example with `QUEUE_HOST`.
fn is_certain(name: &str, code: &str) -> bool {
    let code = format!(
        "import os\n{}\n\n\n\nLOOKED_AT = {{'QUEUE_HOST': 1}}\n",
        code.replace("$NAME", name)
    );
    let found = compared(&[("app/a.py", &code), (".env.example", "QUEUE_HOST=a\n")]);
    let others: Vec<bool> = found.other_names.iter().map(|o| !o.is_held()).collect();
    match others.as_slice() {
        [] => {
            assert_eq!(found.not_compared.len(), 1, "{found:#?}");
            false
        }
        all => all == [true],
    }
}

#[test]
fn the_right_name_beside_a_wrong_one_in_a_text() {
    for name in ["QUEU_HOST", "QUEUEHOST", "HOST_QUEUE"] {
        for code in [
            "QUEUE_HOST = os.environ.get('$NAME', 'a')",
            "a = os.environ.get('$NAME', 'a')\nsource = 'QUEUE_HOST'",
            "a = os.environ.get('$NAME', 'a')\nif not a:\n    missing.append('QUEUE_HOST')",
            "a = os.environ.get('$NAME', 'a')\nif not a: raise ValueError('QUEUE_HOST')",
        ] {
            assert!(is_certain(name, code), "{name}: {code}");
        }
        for code in [
            "a = first_of('QUEUE_HOST', '$NAME') or os.environ.get('$NAME', 'a')",
            "a = take('QUEUE_HOST', os.environ.get('$NAME', 'a'))",
            "a = os.environ.get('$NAME', 'a')\nNAMES = [\n    'QUEUE_HOST',\n]",
        ] {
            assert!(!is_certain(name, code), "{name}: {code}");
        }
    }
}

#[test]
fn another_order_that_somebody_means() {
    // The name stands in a second place, so somebody writes it on purpose.
    for name in ["QUEUEHOST", "HOST_QUEUE"] {
        let code = "a = os.environ.get('$NAME', 'a')\n\n\n\nOLD = {'$NAME': 'QUEUE_HOSTS'}";
        assert!(!is_certain(name, code), "{name}");
        // A variable in the code is no setting.
        let code = "queueHost = os.environ.get('$NAME', 'a')";
        assert!(is_certain(name, code), "{name}");
    }
}
