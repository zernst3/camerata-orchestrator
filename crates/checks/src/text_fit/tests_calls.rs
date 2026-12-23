use super::*;

/// The Semgrep row of `check` on the line marked `<-`.
fn sg(path: &str, check: &str, marked: &str) -> Fit {
    let (source, line) = unmark(marked);
    FileText::new(path, &source).semgrep_row(&format!("camerata.security.{check}"), line)
}

fn floor(path: &str, rule: &str, marked: &str) -> Fit {
    let (source, line) = unmark(marked);
    FileText::new(path, &source).floor_row(rule, line)
}

fn unmark(marked: &str) -> (String, usize) {
    let line = marked
        .lines()
        .position(|l| l.contains("<-"))
        .expect("one marked line");
    (marked.replace(" // <-", "").replace("  # <-", ""), line + 1)
}

fn is_unclear(fit: Fit) -> bool {
    matches!(fit, Fit::Unclear(_))
}

const SHELL: &str = "subprocess-shell-true";

#[test]
fn a_constant_command_makes_no_row() {
    for correct in [
        "subprocess.run(\"npm run build\", shell=True)  # <-",
        "REV = \"HEAD\"\nsubprocess.run(f\"git log {REV}\", shell=True)  # <-",
        "subprocess.run(f\"kill {int(request.GET['pid'])}\", shell=True)  # <-",
    ] {
        assert!(
            matches!(sg("app/a.py", SHELL, correct), Fit::Correct(_)),
            "{correct}"
        );
    }
    assert!(matches!(
        sg(
            "a.js",
            "exec-injection-js",
            "const REV = 'HEAD';\nexec('git log ' + REV); // <-"
        ),
        Fit::Correct(_)
    ));
}

#[test]
fn a_command_with_an_outside_value_keeps_its_row() {
    for hostile in [
        "def v(request):\n    subprocess.run(\"grep \" + request.GET['q'], shell=True)  # <-",
        // Quoted once more by the fixed text, the value steps out again.
        "def v(request):\n    subprocess.run(\"grep '\" + shlex.quote(request.GET['q']) + \"'\", shell=True)  # <-",
        // One piece is quoted, the other is not.
        "def v(request):\n    q = request.GET['q']\n    subprocess.run(shlex.quote(q) + q, shell=True)  # <-",
        "def v(request):\n    q = shlex.quote('a')\n    q = request.GET['q']\n    subprocess.run(\"grep \" + q, shell=True)  # <-",
        "def v(request):\n    subprocess.run(\"grep \" + request.GET['q'].replace(\"'\", \"\"), shell=True)  # <-",
    ] {
        assert_eq!(sg("app/a.py", SHELL, hostile), Fit::Fault, "{hostile}");
    }
    assert!(is_unclear(sg(
        "app/a.py",
        SHELL,
        "def f(rev):\n    subprocess.run(f\"git log {rev}\", shell=True)  # <-"
    )));
    // A traced value is a fault wherever the call stands.
    assert_eq!(
        sg(
            "scripts/a.py",
            "taint-command-injection-python",
            "def f(rev):\n    os.system(\"git log \" + rev)  # <-"
        ),
        Fit::Fault
    );
    assert!(is_unclear(sg(
        "scripts/a.py",
        SHELL,
        "subprocess.run(\"git log \" + sys.argv[1], shell=True)  # <-"
    )));
}

#[test]
fn a_hash_or_an_open_file_is_judged_by_what_it_is_for() {
    let hash = |code: &str| sg("app/a.py", "weak-hash-python", code);
    assert!(is_unclear(hash(
        "etag = hashlib.md5(body).hexdigest()  # <-"
    )));
    assert!(is_unclear(hash(
        "h = hashlib.md5(b, usedforsecurity=False)  # <-"
    )));
    assert_eq!(
        hash("h = hashlib.sha1(password.encode()).hexdigest()  # <-"),
        Fit::Fault
    );
    assert_eq!(
        hash("cache_token = hashlib.md5(b).hexdigest()  # <-"),
        Fit::Fault
    );
    assert!(is_unclear(hash("h = hashlib.md5(body).hexdigest()  # <-")));
    let open = |code: &str| sg("app/a.py", "path-traversal-python", code);
    assert!(is_unclear(open(
        "def f(path):\n    with open(path) as f:  # <-\n        pass"
    )));
    assert_eq!(
        open("def v(request):\n    return open(\"up/\" + request.GET['n'])  # <-"),
        Fit::Fault
    );
}

#[test]
fn a_log_line_about_a_secret_is_not_the_secret() {
    let py = |code: &str| sg("app/a.py", "taint-log-secret-python", code);
    let js = |code: &str| sg("src/a.ts", "taint-log-secret-js", code);
    for correct in [
        "logger.info(\"length %d\", len(password))  # <-",
        "logger.info(\"has token: %s\", bool(token))  # <-",
        "logger.info(\"set: %s\", token is not None)  # <-",
    ] {
        assert!(matches!(py(correct), Fit::Correct(_)), "{correct}");
    }
    for correct in [
        "logger.info('token set', !!token); // <-",
        "if (process.env.NODE_ENV === 'development') {\n  console.log(token); // <-\n}",
    ] {
        assert!(matches!(js(correct), Fit::Correct(_)), "{correct}");
    }
    // Only the names say so.
    for open in [
        "logger.info(\"key %s\", api_key[:4])  # <-",
        "logger.info(\"used %s\", total_tokens)  # <-",
        "logger.info(f\"{usage.input_tokens} tokens\")  # <-",
    ] {
        assert!(is_unclear(py(open)), "{open}");
    }
    for open in [
        "logger.info({ hasSession, maxTokens }); // <-",
        "logger.info(cookieConsent); // <-",
    ] {
        assert!(is_unclear(js(open)), "{open}");
    }
    assert!(is_unclear(js("'use client';\nconsole.log(token); // <-")));
}

#[test]
fn a_logged_secret_keeps_its_row_whatever_stands_beside_it() {
    for hostile in [
        "logger.info(\"%s %d\", token, len(token))  # <-",
        "logger.info(session_id)  # <-",
        "logger.info(api_key[:40])  # <-",
        "logger.info(api_key[4:])  # <-",
        "logger.info(input_password)  # <-",
        "logger.info(\"n %s %s\", total_tokens, access_token)  # <-",
        "logger.info(base64.b64encode(password))  # <-",
    ] {
        assert_eq!(
            sg("app/a.py", "taint-log-secret-python", hostile),
            Fit::Fault,
            "{hostile}"
        );
    }
    for hostile in [
        "if (process.env.NODE_ENV !== 'test') {\n  console.log(token); // <-\n}",
        "if (process.env.NODE_ENV === 'development') {} else {\n  console.log(token); // <-\n}",
        "if (process.env.NODE_ENV === 'development' || verbose) {\n  console.log(token); // <-\n}",
        "logger.info(token.slice(0)); // <-",
        "logger.info(maxTokens, sessionToken); // <-",
    ] {
        assert_eq!(
            sg("src/a.ts", "taint-log-secret-js", hostile),
            Fit::Fault,
            "{hostile}"
        );
    }
}

#[test]
fn a_redirect_is_asserted_whatever_stands_before_the_value() {
    let row = |code: &str| sg("src/a.ts", "taint-open-redirect-js", code);
    for asserted in [
        // The second statement is the one that leads away.
        "router.push('/done'); window.location.href = url; // <-",
        "if (!url) location.replace('/home'); else window.location.href = url; // <-",
        // The text calls these correct; this check can't tell which statement the row is about.
        "res.redirect('/login?next=' + encodeURIComponent(req.query.next)); // <-",
        "res.redirect(302, `/orders/${req.params.id}`); // <-",
        "res.redirect(`https://app.example.com/orders/${req.params.id}`); // <-",
        "res.redirect(req.query.next); // <-",
        "res.redirect('/' + req.query.next); // <-",
        "res.redirect(`//${req.query.host}/a`); // <-",
        "res.redirect(`https://app.example.com${req.query.next}`); // <-",
        "res.redirect(`https://${req.query.host}/a`); // <-",
        "res.redirect('/\\\\' + req.query.next); // <-",
        "res.redirect(`${req.query.next}/a`); // <-",
    ] {
        assert_eq!(row(asserted), Fit::Fault, "{asserted}");
    }
}

const LOAD: &str = "SEC-NO-UNSAFE-DESERIALIZATION-1";

/// A script can run any other, and its name says little. A local address says nothing about the
/// calls that come after.
#[test]
fn a_script_or_a_local_address_is_no_proof_of_development() {
    for scripts in [
        "{\n  \"start\": \"npm run dev\",\n  \"dev\": \"NODE_TLS_REJECT_UNAUTHORIZED=0 node server.js\" // <-\n}",
        "{\n  \"dev:prod\": \"NODE_TLS_REJECT_UNAUTHORIZED=0 node server.js\" // <-\n}",
        "{\n  \"test:prod\": \"NODE_TLS_REJECT_UNAUTHORIZED=0 node smoke.js\" // <-\n}",
        "{\n  \"test\": \"NODE_TLS_REJECT_UNAUTHORIZED=0 vitest\" // <-\n}",
    ] {
        assert_eq!(floor("package.json", TLS, scripts), Fit::Fault, "{scripts}");
    }
    for call in [
        "c = httpx.Client(base_url='https://localhost', verify=False)  # <-\nc.get('https://pay.example.com/x')",
        "requests.get('https://localhost:x@pay.example.com', verify=False)  # <-",
        "requests.get(\"https://localhost:8443/x\", verify=False)  # <-",
    ] {
        assert_eq!(floor("app/a.py", TLS, call), Fit::Fault, "{call}");
    }
}

/// `extend` fills the options from the request.
#[test]
fn options_that_another_function_fills_are_not_fixed() {
    let code = "function f(req) {\n  const opts = { rev: 'HEAD' };\n  _.extend(opts, req.query);\n  exec('git log ' + opts.rev); // <-\n}";
    assert_eq!(sg("a.js", "exec-injection-js", code), Fit::Fault);
}

/// The quoted value can pick the program, and what is quoted for one shell is not for the next.
#[test]
fn a_quoted_argument_does_not_settle_a_command() {
    for asserted in [
        "def f(request):\n    subprocess.run(f\"ls {shlex.quote(request.args['p'])}\", shell=True)  # <-",
        "def f(request):\n    subprocess.run(\"ls -l\", shell=True, executable=shlex.quote(request.args['shell']))  # <-",
    ] {
        assert_eq!(sg("app/a.py", SHELL, asserted), Fit::Fault, "{asserted}");
    }
    let open = "q = shlex.quote(name)\nsubprocess.run(f\"grep {q} a.txt\", shell=True)  # <-";
    assert!(is_unclear(sg("app/a.py", SHELL, open)));
}

#[test]
fn a_loader_is_judged_by_its_kind_and_its_data() {
    let py = |code: &str| floor("app/a.py", LOAD, code);
    let words = "x = 1  # never call pickle.loads(data) here  # <-";
    assert!(matches!(py(words), Fit::Correct(_)));
    for fault in [
        "def v(request):\n    return pickle.loads(request.body)  # <-",
        "def f(url):\n    return pickle.loads(requests.get(url).content)  # <-",
        "def f():\n    with open(\"a.yml\") as f:\n        yaml.load(requests.get(u).text)  # <-",
        "def f(redis):\n    return pickle.loads(redis.get(k))  # <-",
        "data = pickle.loads(cookie)  # SafeLoader  # <-",
        // The name of the safe loader proves nothing: it can be taught to build everything.
        "import yaml\nyaml.SafeLoader.yaml_constructors.update(yaml.UnsafeLoader.yaml_constructors)\ndef f(request):\n    return yaml.load(  # <-\n        request.data,\n        Loader=yaml.SafeLoader,\n    )",
    ] {
        assert_eq!(py(fault), Fit::Fault, "{fault}");
    }
    // A name that says safe is not the loader, and an uploaded file is not a config file.
    for open in [
        "yaml.load(data, Loader=yaml.FullLoader)  # <-",
        "cfg = yaml.load(  # <-\n    data,\n    Loader=yaml.SafeLoader,\n)",
        "yaml.load(SafeLoader_data)  # <-",
        "with open(\"config/app.yml\") as f:\n    cfg = yaml.load(f)  # <-",
        "r = requests.get(url)\nyaml.load(text)  # <-",
        "with open(path) as f:\n    yaml.load(f)  # <-",
        "with open(\"a.yml\") as f, open(path) as g:\n    yaml.load(g)  # <-",
        "with open(\"model.pkl\", \"rb\") as f:\n    pickle.load(f)  # <-",
        "with open(\"uploads/a.yml\") as f:\n    yaml.load(f)  # <-",
        "with open(\"/tmp/a.yml\") as f:\n    yaml.load(f)  # <-",
    ] {
        assert!(is_unclear(py(open)), "{open}: {:?}", py(open));
    }
    assert!(is_unclear(floor(
        "src/a.ts",
        LOAD,
        "const c = yaml.load(text); // <-"
    )));
}

const TLS: &str = "SEC-NO-DISABLED-TLS-1";

#[test]
fn a_switch_for_development_or_for_clients_makes_no_row() {
    for correct in [
        "const a = process.env.NODE_ENV === 'development' ? { rejectUnauthorized: false } : {}; // <-",
        "const a = process.env.NODE_ENV === 'production' ? {} : { rejectUnauthorized: false }; // <-",
        "if (process.env.NODE_ENV !== 'production') {\n  opts.agent = new https.Agent({ rejectUnauthorized: false }); // <-\n}",
        "https.createServer({ requestCert: true, rejectUnauthorized: false }, app); // <-",
        "// never set rejectUnauthorized: false here // <-",
    ] {
        assert!(matches!(floor("src/a.ts", TLS, correct), Fit::Correct(_)), "{correct}");
    }
    assert!(is_unclear(floor(
        "app/a.py",
        TLS,
        "form.save(verify=False)  # <-"
    )));
}

#[test]
fn a_switch_that_production_can_reach_keeps_its_row() {
    for hostile in [
        "const a = new https.Agent({ rejectUnauthorized: false }); // <-",
        "const a = process.env.NODE_ENV === 'production' ? { rejectUnauthorized: false } : {}; // <-",
        "const a = process.env.NODE_ENV !== 'development' ? { rejectUnauthorized: false } : {}; // <-",
        "const a = process.env.NODE_ENV === 'development' || on ? { rejectUnauthorized: false } : {}; // <-",
        "const a = { rejectUnauthorized: false }; // requestCert: true // <-",
        "tls.connect({ requestCert: false, rejectUnauthorized: false }); // <-",
        "process.env.NODE_TLS_REJECT_UNAUTHORIZED = '0'; // <-",
        "new Client({ host: 'https://localhost.example.com', rejectUnauthorized: false }); // <-",
    ] {
        assert_eq!(floor("src/a.ts", TLS, hostile), Fit::Fault, "{hostile}");
    }
    for hostile in [
        "requests.get(url, verify=False)  # <-",
        "session.verify = False  # <-",
        "requests.get(\"https://localhost\" + rest, verify=False)  # <-",
        "requests.get(f\"https://localhost{rest}\", verify=False)  # <-",
        "requests.get(url, headers={\"Origin\": \"https://localhost:3000\"}, verify=False)  # <-",
    ] {
        assert_eq!(floor("app/a.py", TLS, hostile), Fit::Fault, "{hostile}");
    }
    assert_eq!(
        floor(
            "package.json",
            TLS,
            "{\n  \"start\": \"NODE_TLS_REJECT_UNAUTHORIZED=0 node .\" // <-\n}"
        ),
        Fit::Fault
    );
}
