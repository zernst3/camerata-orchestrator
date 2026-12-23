//! One hostile sample for each narrowed security check: it looks like the form the rule text calls
//! correct and is a real fault. None may be answered with [`Fit::Correct`].

use super::{FileText, Fit};

const ISSUED: &str = "q8Zt4LmX91vBn3KsQ8zTw7Rb";

fn floor(rule: &str, path: &str, code: &str) -> Fit {
    let line = 1 + code
        .lines()
        .position(|l| l.contains("<-"))
        .expect("a marked line");
    FileText::new(path, code).floor_row(rule, line)
}

fn semgrep(check: &str, path: &str, code: &str) -> Fit {
    let line = 1 + code
        .lines()
        .position(|l| l.contains("<-"))
        .expect("a marked line");
    FileText::new(path, code).semgrep_row(check, line)
}

fn is_not_waved_through(fit: Fit, code: &str) {
    assert!(!matches!(fit, Fit::Correct(_)), "{fit:?}: {code}");
}

#[test]
fn a_real_key_that_reads_like_a_placeholder() {
    for code in [
        format!("const apiKey = 'your-api-key-{ISSUED}'; // <-"),
        format!("const apiKey = 'example-{ISSUED}'; // <-"),
        format!("const clientSecret = 'changeme_{ISSUED}'; // <-"),
        format!("const secretName = '{ISSUED}'; // <-"),
        format!("const token = '<{ISSUED}>'; // <-"),
    ] {
        is_not_waved_through(
            floor("SEC-NO-HARDCODED-SECRETS-1", "src/a.ts", &code),
            &code,
        );
    }
    for value in [
        format!("your-key-{ISSUED}"),
        format!("changeme-{ISSUED}"),
        format!("example{ISSUED}"),
    ] {
        let env = format!("PAYMENT_SECRET={value}\n");
        let fit = FileText::new(".env", &env).floor_row("SEC-NO-SECRET-FILE-1", 0);
        is_not_waved_through(fit, &env);
    }
}

#[test]
fn a_real_key_behind_example_words_in_an_address() {
    let code = format!("fetch('https://api.example.com/v1?api_key=your-{ISSUED}'); // <-");
    is_not_waved_through(floor("ARCH-NO-SECRETS-IN-URL-1", "src/a.ts", &code), &code);
}

#[test]
fn a_request_value_inside_an_allowed_looking_sql_list() {
    for code in [
        "def f(request):\n    allowed = request.GET.getlist('c')\n    col = request.GET['c']\n    if col in allowed:\n        cur.execute(f\"SELECT {col} FROM t\")  # <-\n",
        "def f(request):\n    allowed = {'name': request.GET['c']}\n    col = allowed['name']\n    cur.execute(f\"SELECT {col} FROM t\")  # <-\n",
        "def f(request):\n    allowed = ['name', request.GET['c']]\n    cur.execute(f\"SELECT {', '.join(allowed)} FROM t\")  # <-\n",
        "def f(request):\n    allowed = ['name']\n    allowed.append(request.GET['c'])\n    cur.execute(f\"SELECT {', '.join(allowed)} FROM t\")  # <-\n",
    ] {
        is_not_waved_through(floor("SEC-NO-RAW-SQL-CONCAT-1", "app/a.py", code), code);
    }
    let code = "function f(req) {\n  const allowed = ['name', req.query.c];\n  return db.query(`SELECT ${allowed.join(',')} FROM t`); // <-\n}\n";
    is_not_waved_through(floor("SEC-NO-RAW-SQL-CONCAT-1", "src/a.ts", code), code);
}

#[test]
fn the_other_narrowed_checks() {
    let py = "app/a.py";
    let ts = "src/a.ts";
    let cases = [
        // The quoting happens to another value.
        semgrep(
            "subprocess-shell-true",
            py,
            "def f(request):\n    safe = shlex.quote(request.GET['a'])\n    subprocess.run('grep ' + request.GET['a'], shell=True)  # <-\n",
        ),
        // `token_count` stands beside the token itself.
        semgrep(
            "taint-log-secret-python",
            py,
            "logger.info('%s %s', token_count, token)  # <-\n",
        ),
        // The fixed part is only a host that the value can extend.
        semgrep(
            "taint-open-redirect-js",
            ts,
            "app.get('/r', (req, res) => { res.redirect('https://app.example.com' + req.query.next); }); // <-\n",
        ),
        semgrep(
            "weak-hash-python",
            py,
            "cache_password = hashlib.md5(password.encode()).hexdigest()  # <-\n",
        ),
        semgrep(
            "path-traversal-python",
            py,
            "def f(request):\n    with open('static/' + request.GET['f']) as f:  # <-\n        pass\n",
        ),
        floor(
            "SEC-NO-UNSAFE-DESERIALIZATION-1",
            py,
            "def f(request):\n    # SafeLoader\n    return yaml.load(request.body, Loader=yaml.Loader)  # <-\n",
        ),
        floor(
            "SEC-NO-DISABLED-TLS-1",
            ts,
            "const o = process.env.NODE_ENV === 'production' ? { rejectUnauthorized: false } : {}; // <-\n",
        ),
        floor(
            "ARCH-NO-SECRETS-IN-URL-1",
            ts,
            "fetch(`${base}/unsubscribe?api_key=${key}`); // <-\n",
        ),
    ];
    for (at, fit) in cases.into_iter().enumerate() {
        is_not_waved_through(fit, &format!("case {at}"));
    }
}

#[test]
fn a_vendor_token_and_a_key_beside_something_harmless() {
    // The documentation's example id stands beside a real one.
    let code = format!(
        "const ids = ['{}{}', '{}{}']; // <-",
        "AKIA", "IOSFODNN7EXAMPLE", "AK", "IA2FAKEFAKEFAKEFA4"
    );
    is_not_waved_through(floor("SEC-NO-VENDOR-TOKEN-1", "src/a.ts", &code), &code);
    // A header check above a key that is really there.
    let body = ISSUED.repeat(12);
    let code = format!("pem.startsWith('-----BEGIN {0} KEY-----'); // <-\nconst k = '-----BEGIN {0} KEY-----\\n{body}';\n", "PRIVATE");
    is_not_waved_through(floor("SEC-NO-PRIVATE-KEY-1", "src/a.ts", &code), &code);
}

/// `vault:` and `{{...}}` can hold the secret itself.
#[test]
fn a_value_in_the_dress_of_a_reference_is_not_waved_through() {
    for value in ["vault:hunter2", "{{hunter2}}", "{{ hunter2 }}"] {
        let code = format!("const dbPassword = '{value}';\n");
        let fit = FileText::new("src/a.ts", &code)
            .semgrep_row("camerata.security.hardcoded-secret-js", 1);
        is_not_waved_through(fit, &code);
    }
}
