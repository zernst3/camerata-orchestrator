//! Faulty code whose look once passed for a reason: a word in a name, a folder, the first of
//! several arguments, the innermost of several functions. Each keeps the row as the tool made it.

use super::{FileText, Fit};

/// The fit of the row that `check` makes on the line marked `<-` (line 0 without a mark).
/// `s:` is a Semgrep rule, `f:` a rule of the gateway's text search, `l:` a linter's.
fn ask(path: &str, check: &str, marked: &str) -> Fit {
    let line = marked
        .lines()
        .position(|l| l.contains("<-"))
        .map_or(0, |at| at + 1);
    let source = marked.replace(" // <-", "").replace("  # <-", "");
    let file = FileText::new(path, &source);
    match check.split_at(2) {
        ("s:", id) => file.semgrep_row(&format!("camerata.security.{id}"), line),
        ("f:", id) => file.floor_row(id, line),
        (_, id) => file.lint_row(id, line, ""),
    }
}

fn all_faults(path: &str, check: &str, samples: &[&str]) {
    let missed: Vec<String> = samples
        .iter()
        .map(|s| (s, ask(path, check, s)))
        .filter(|(_, fit)| *fit != Fit::Fault)
        .map(|(s, fit)| format!("{fit:?}\n{s}"))
        .collect();
    assert!(missed.is_empty(), "{}", missed.join("\n\n"));
}

fn all_open(path: &str, check: &str, samples: &[&str]) {
    for s in samples {
        let fit = ask(path, check, s);
        assert!(matches!(fit, Fit::Unclear(_)), "{fit:?}\n{s}");
    }
}

fn all_correct(path: &str, check: &str, samples: &[&str]) {
    for s in samples {
        let fit = ask(path, check, s);
        assert!(matches!(fit, Fit::Correct(_)), "{fit:?}\n{s}");
    }
}

const SQL: &str = "f:SEC-NO-RAW-SQL-CONCAT-1";

#[test]
fn only_a_check_that_stops_counts_as_a_check_against_a_list() {
    all_faults(
        "app/a.py",
        SQL,
        &[
            "def f(request):\n    for col in request.json['cols']:\n        cur.execute(f\"SELECT {col} FROM t\")  # <-",
            "def f(request):\n    c = request.GET['c']\n    if c not in COLS:\n        log.warning('odd column')\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
            "def f(request):\n    c = request.GET['c']\n    if c in SLOW:\n        note(c)\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
            "def f(request):\n    c = request.GET['c']\n    if c not in request.GET['cols']:\n        return\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
            "def f(request):\n    c = 'a'\n    if c not in COLS:\n        return\n    c = request.GET['c']\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
            "def f(request):\n    c = request.GET['c']\n    if strict:\n        if c not in COLS:\n            return\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
            "def f(request):\n    c = request.GET['c']\n    if c not in COLS and strict:\n        return\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
        ],
    );
    all_faults(
        "src/a.ts",
        SQL,
        &[
            "function f(req) {\n  const c = req.query.c;\n  if (LOGGED.includes(c)) console.log(c);\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
            "function f(req, res) {\n  const c = req.query.c;\n  if (!COLS.includes(c)) res.status(400);\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
            "function f(req) {\n  const c = req.query.c;\n  if (!COLS.includes(c) && !req.query.force) throw new Error();\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
            "function f(req) {\n  const c = req.query.c;\n  if (!req.body.cols.includes(c)) throw new Error();\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
        ],
    );
    all_open(
        "src/a.ts",
        SQL,
        &[
            "function f(req) {\n  const c = req.query.c;\n  if (!COLS.includes(c)) throw new Error();\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
            "function f(req, res) {\n  const c = req.query.c;\n  if (!COLS.has(c)) {\n    log(c);\n    return res.status(400).end();\n  }\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
            "function f(req) {\n  const c = req.query.c;\n  if (COLS.includes(c)) {\n    return db.query(`SELECT ${c} FROM t`); // <-\n  }\n}",
        ],
    );
    all_open(
        "app/a.py",
        SQL,
        &[
            "def f(request):\n    c = request.GET['c']\n    if c in COLS:\n        cur.execute(f\"SELECT {c} FROM t\")  # <-",
            "def f(request):\n    c = request.GET['c']\n    if not c or c not in COLS:\n        raise Http404\n    cur.execute(f\"SELECT {c} FROM t\")  # <-",
        ],
    );
}

#[test]
fn a_request_value_from_an_outer_function_is_seen() {
    let inner = "app.get('/x', async (req, res) => {\n  const n = req.query.n;\n  await db.transaction(async (tx) => {\n    await tx.execute(`SELECT * FROM t WHERE n = '${n}'`); // <-\n  });\n});";
    all_faults("src/a.ts", SQL, &[inner]);
    all_faults("src/a.ts", "s:sql-string-concat-js", &[inner]);
    all_faults(
        "app/a.py",
        SQL,
        &["def f(request):\n    n = request.args['n']\n    def go():\n        cur.execute(f\"SELECT * FROM t WHERE n = '{n}'\")  # <-\n    go()"],
    );
    all_faults(
        "app/a.py",
        "s:subprocess-shell-true",
        &["def f(request):\n    d = request.GET['d']\n    def go():\n        subprocess.run(f\"ls {d}\", shell=True)  # <-\n    go()"],
    );
    all_faults(
        "app/a.py",
        "f:SEC-NO-UNSAFE-DESERIALIZATION-1",
        &[
            "def f(request):\n    b = request.data\n    def go():\n        return yaml.load(b, Loader=yaml.Loader)  # <-\n    return go()",
            "def f(request):\n    return yaml.load(request.data, Loader=yaml.SafeLoader), pickle.Unpickler(request.stream).load()  # <-",
            "def f(url):\n    b = requests.get(url).content\n    def go():\n        return pickle.loads(b)  # <-\n    return go()",
        ],
    );
    all_faults(
        "app/a.py",
        "s:path-traversal-python",
        &["def f(request):\n    p = request.GET['p']\n    def go():\n        return open(p).read()  # <-\n    return go()"],
    );
    // Nothing says where these paths come from, so nothing says that they are fine.
    all_open(
        "app/a.py",
        "s:path-traversal-python",
        &[
            "class V(View):\n    def get(self, r, name):\n        return open('/srv/' + name).read()  # <-",
            "def f(path):\n    return open(path).read()  # <-",
        ],
    );
    all_correct(
        "app/a.py",
        "s:path-traversal-python",
        &["CFG = 'a.json'\nopen(CFG)  # <-"],
    );
}

#[test]
fn a_part_that_only_looks_fixed_is_none() {
    all_faults(
        "src/a.ts",
        SQL,
        &[
            "import { sql } from 'kysely';\nexport async function f(req) {\n  await sql`SELECT * FROM t WHERE n = ${sql.lit(req.query.n)}`.execute(db); // <-\n}",
            "import { sql } from 'kysely';\nexport async function f(req) {\n  const o = sql.raw(req.query.o);\n  await sql`SELECT * FROM t ORDER BY ${o}`.execute(db); // <-\n}",
            "import { sql } from './raw-sql';\nfunction f(req) {\n  return db.query(sql`SELECT * FROM t WHERE n = '${req.query.n}'`); // <-\n}",
            "const sql = String.raw;\nfunction f(req) {\n  return db.query(sql`SELECT * FROM t WHERE n = ${req.query.n}`); // <-\n}",
            "const sql = (s, ...v) => s.reduce((a, p, i) => a + p + (v[i] ?? ''), '');\nfunction f(req) {\n  return db.query(sql`SELECT * FROM t WHERE n = ${req.query.n}`); // <-\n}",
            "const COLS = { a: 'a' };\nfunction f(req) {\n  Object.assign(COLS, req.body);\n  return db.query(`SELECT ${COLS[req.query.c]} FROM t`); // <-\n}",
            "const COLS = { a: 'a' };\nfunction f(req) {\n  COLS.b = req.query.b;\n  return db.query(`SELECT ${COLS[req.query.c]} FROM t`); // <-\n}",
            "const COLS = { a: ['a'] };\nfunction f(req) {\n  COLS.a.push(req.query.b);\n  return db.query(`SELECT ${COLS.a.join(', ')} FROM t`); // <-\n}",
            "const COLS = ['a'];\nfunction f(req) {\n  merge(COLS, req.body.cols);\n  return db.query(`SELECT ${COLS.join(', ')} FROM t`); // <-\n}",
            "const COLS = ['a'];\nfunction f(req) {\n  const all = COLS;\n  all.push(req.body.col);\n  return db.query(`SELECT ${COLS.join(', ')} FROM t`); // <-\n}",
            "class A { f(req, ids) {\n  this.filter = req.query.f;\n  return this.db.query(`SELECT * FROM t WHERE ${ids.map((_, i) => `${this.filter}`).join(' ')}`); // <-\n} }",
            "function f(req) {\n  return db.query('SELECT * FROM t WHERE n = :n'.replace(':n', req.query.n)); // <-\n}",
        ],
    );
    all_faults(
        "app/a.py",
        SQL,
        &[
            "TABLE = 'a'\ndef f(request):\n    match request.args:\n        case {'t': TABLE}:\n            cur.execute(f\"SELECT * FROM {TABLE}\")  # <-",
            "COLS = ['a']\ndef f(request):\n    add_columns(COLS, request.json)\n    cur.execute(f\"SELECT {', '.join(COLS)} FROM t\")  # <-",
            "from psycopg import sql\ndef f(request):\n    cur.execute(sql.SQL(\"SELECT * FROM t WHERE {}\").format(sql.SQL(request.GET['w'])))  # <-",
            "from psycopg import sql\ndef f(request):\n    w = sql.SQL(request.GET['w'])\n    cur.execute(sql.SQL(\"SELECT * FROM t WHERE {}\").format(w))  # <-",
            "def f(request):\n    cur.execute(f\"SELECT * FROM t ORDER BY {connection.ops.quote_name(request.GET['o'])}\")  # <-",
            "def f(request):\n    cur.execute(f\"SELECT * FROM t WHERE ip = '{ipaddress.ip_address(request.GET['ip'])}'\")  # <-",
            "def f(request):\n    q = Template(\"SELECT * FROM $t\").substitute(t=request.GET['t'])  # <-\n    cur.execute(q)",
        ],
    );
    all_open(
        "src/a.ts",
        SQL,
        &[
            "import { sql } from './tags';\nconst r = db.query(sql`SELECT * FROM t WHERE n = ${n}`); // <-",
            "const sql = (s, ...v) => ({ text: s.reduce((a, p, i) => `${a}$${i}${p}`), values: v });\nfunction f(req) {\n  return db.query(sql`SELECT * FROM t WHERE n = ${req.query.n}`); // <-\n}",
        ],
    );
    all_correct(
        "src/a.ts",
        SQL,
        &[
            "import { sql } from 'drizzle-orm';\nfunction f(req) {\n  return db.execute(sql`SELECT * FROM t WHERE n = ${req.query.n}`); // <-\n}",
            "import postgres from 'postgres';\nconst sql = postgres(process.env.DATABASE_URL);\nfunction f(req) {\n  return sql`SELECT * FROM t WHERE n = ${req.query.n}`; // <-\n}",
            "const { neon } = require('@neondatabase/serverless');\nconst sql = neon(url);\nfunction f(req) {\n  return sql`SELECT * FROM t WHERE n = ${req.query.n}`; // <-\n}",
        ],
    );
    all_correct(
        "app/a.py",
        SQL,
        &[
            "from psycopg import sql\ndef f(request):\n    names = [request.GET['a']]\n    cur.execute(sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(', ').join(map(sql.Identifier, names))))  # <-",
            "from psycopg import sql\ndef f(request):\n    cur.execute(sql.SQL(\"SELECT {} FROM t\").format(sql.SQL(', ').join(sql.Identifier(n) for n in request.json)))  # <-",
        ],
    );
}

#[test]
fn every_argument_of_a_command_is_read() {
    all_faults(
        "app/a.py",
        "s:subprocess-shell-true",
        &[
            "def f(request):\n    subprocess.run(shell=True, args='ls ' + request.GET['d'])  # <-",
            "def f(request):\n    subprocess.Popen(cwd='/srv', args='ls ' + request.GET['d'], shell=True)  # <-",
            "def f(request):\n    subprocess.run(**request.json, shell=True)  # <-",
            "def f(request):\n    subprocess.run('sh -c ' + shlex.quote(request.GET['d']), shell=True)  # <-",
            "def f(request):\n    subprocess.run('ls', executable=request.GET['d'], shell=True)  # <-",
        ],
    );
    // A folder's name does not make a request handler a script.
    all_faults(
        "src/tools/handler.py",
        "s:subprocess-shell-true",
        &["def f(request):\n    subprocess.run('ls ' + request.GET['d'], shell=True)  # <-"],
    );
    all_faults(
        "src/tools/handler.py",
        "s:exec-injection",
        &["def f(request):\n    eval(request.GET['d'])  # <-"],
    );
    all_faults(
        "src/a.js",
        "s:exec-injection-js",
        &[
            "app.get('/x', (req, res) => {\n  spawn('sh', ['-c', `ls ${req.query.dir}`]); // <-\n});",
            "app.get('/x', (req, res) => {\n  spawn('/bin/bash', ['-c', req.query.dir]); // <-\n});",
            "app.get('/x', (req, res) => {\n  spawn('ls', [req.query.dir], { shell: true }); // <-\n});",
            "app.get('/x', (req, res) => {\n  spawn('node', ['-e', req.query.code]); // <-\n});",
            "app.get('/x', (req, res) => {\n  new Function('a', req.body.code)(1); // <-\n});",
            "app.get('/x', (req, res) => {\n  spawn(req.query.program, []); // <-\n});",
        ],
    );
    all_correct(
        "src/a.js",
        "s:exec-injection-js",
        &[
            "app.get('/x', (req, res) => {\n  spawn('convert', [req.query.file, 'out.png']); // <-\n});",
            "spawn('sh', ['-c', 'npm run build']); // <-",
            "exec('git rev-parse HEAD', { cwd: dir }, (err, out) => done(out)); // <-",
        ],
    );
    // Who runs the script is not shown.
    all_open(
        "scripts/a.py",
        "s:subprocess-shell-true",
        &["subprocess.run('git log ' + sys.argv[1], shell=True)  # <-"],
    );
}

#[test]
fn one_harmless_value_in_a_log_line_says_nothing_of_the_others() {
    all_faults(
        "app/a.py",
        "s:taint-log-py",
        &[
            "def f(request):\n    logger.info('%s %s', usage.total_tokens, request.headers['Authorization'])  # <-",
            "logger.info('%s %s', len(password), request.body)  # <-",
            "logger.info(f'{total_tokens} {auth_header}')  # <-",
            "logger.info('%s', get_token())  # <-",
            "logger.info('%s %s', len(password), cfg['db_password'])  # <-",
            "logger.info('%s', redact_token(token))  # <-",
            "logger.info('%s', len(password)); logger.info(password)  # <-",
        ],
    );
    all_faults(
        "src/a.ts",
        "s:taint-log-js",
        &[
            "function f(req) {\n  console.log(usage.totalTokens, req.headers['authorization']); // <-\n}",
            "function f(req) {\n  console.log('session status', sessionStatus, req.body); // <-\n}",
            "function f(req) {\n  console.log(!!token, { ...req.headers }); // <-\n}",
        ],
    );
    // A name says what a value should be, not what it is.
    all_open(
        "src/a.ts",
        "s:taint-log-js",
        &[
            "console.log(usage.totalTokens); // <-",
            "console.log('used', maxTokens, model); // <-",
        ],
    );
    all_correct(
        "src/a.ts",
        "s:taint-log-js",
        &["console.log('set', !!token, apiKey.slice(-4)); // <-"],
    );
}

#[test]
fn a_redirect_is_read_to_its_last_argument() {
    all_faults(
        "src/a.js",
        "s:taint-open-redirect-js",
        &[
            "app.get('/x', (req, res) => {\n  res.redirect(req.secure ? 301 : 302, req.query.next); // <-\n});",
            "const FOUND = 302;\napp.get('/x', (req, res) => {\n  res.redirect(FOUND, req.query.next); // <-\n});",
            "app.get('/x', (req, res) => {\n  res.redirect('/home' && req.query.next); // <-\n});",
        ],
    );
}

const TLS: &str = "f:SEC-NO-DISABLED-TLS-1";

#[test]
fn a_client_without_a_certificate_check_is_no_server() {
    all_faults(
        "src/a.js",
        TLS,
        &[
            "tls.connect({ requestCert: true, rejectUnauthorized: false }); // <-",
            "const opts = { requestCert: true, rejectUnauthorized: false }; // <-\ntls.connect(opts);",
            "const opts = { requestCert: true, rejectUnauthorized: false }; // <-\nhttps.createServer(opts, app);\ntls.connect(opts);",
            "const a = new https.Agent({ rejectUnauthorized: false, checkServerIdentity: () => undefined }); // <-",
            "function f(deviceFingerprint) {\n  return new https.Agent({ rejectUnauthorized: false }); // <-\n}",
            "https.createServer(o, (req, res) => {\n  https.get(url, { rejectUnauthorized: false }); // <-\n});",
        ],
    );
    all_faults(
        "src/scripts/pay.js",
        TLS,
        &["process.env.NODE_TLS_REJECT_UNAUTHORIZED = '0'; // <-"],
    );
    all_faults(
        "src/tools/http.ts",
        TLS,
        &["export const agent = new https.Agent({ rejectUnauthorized: false }); // <-"],
    );
    all_correct(
        "src/a.js",
        TLS,
        &[
            "const opts = { requestCert: true, rejectUnauthorized: false }; // <-\nhttps.createServer(opts, app);",
        ],
    );
}

#[test]
fn a_comment_beside_code_does_not_hide_the_code() {
    all_faults(
        "app/a.py",
        "f:SEC-NO-UNSAFE-DESERIALIZATION-1",
        &["db = shelve.open(request.GET['f'])  # loads the shelf  # <-"],
    );
    all_faults(
        "app/a.py",
        TLS,
        &["ctx.check_hostname = False  # verify later  # <-"],
    );
    // The project's own file by its path; who writes it is not shown.
    all_open(
        "app/a.py",
        "f:SEC-NO-UNSAFE-DESERIALIZATION-1",
        &[
            "yaml.load(open('data/user_import.yml'), Loader=yaml.UnsafeLoader)  # <-",
            "class SafeLoader(yaml.Loader):\n    pass\nyaml.load(data, Loader=SafeLoader)  # <-",
        ],
    );
}

#[test]
fn a_word_beside_a_hash_does_not_say_what_it_protects() {
    let check = "s:weak-hash-python";
    all_faults(
        "app/a.py",
        check,
        &[
            "def f(pin):\n    cached = hashlib.md5(pin.encode()).hexdigest()  # <-\n    users.update(pin=cached)",
            "def store(pw):\n    digest = hashlib.md5(pw.encode()).hexdigest()  # <-\n    save('password', digest)",
            "h = hashlib.md5(password.encode(), usedforsecurity=False)  # <-",
            "def check(user, code):\n    checksum = hashlib.sha1(code.encode()).hexdigest()  # <-\n    return checksum == user.otp",
        ],
    );
    all_open(
        "app/a.py",
        check,
        &["etag = hashlib.md5(body).hexdigest()  # <-"],
    );
}

fn env(content: &str) -> Fit {
    FileText::new(".env", content).floor_row("SEC-NO-SECRET-FILE-1", 0)
}

/// An unsigned token for tests with this payload: `{"role":"anon"}` or `{"role":"service_role"}`.
fn jwt(role: &str) -> String {
    let payload = match role {
        "anon" => "eyJyb2xlIjoiYW5vbiJ9",
        _ => "eyJyb2xlIjoic2VydmljZV9yb2xlIn0",
    };
    format!("{}.{payload}.sig", "eyJhbGciOiJIUzI1NiJ9")
}

#[test]
fn a_secret_in_an_env_file_is_known_by_its_value() {
    let google = format!("{}{}", "AI", "zaSyFakeFakeFakeFakeFakeFakeFakeFake123");
    let hook = format!(
        "https://hooks.slack.com/services/{}",
        "T0/B0/fakeFake1fake2"
    );
    for secret in [
        format!("NEXT_PUBLIC_SUPABASE_ANON_KEY={}\n", jwt("service_role")),
        "NEXT_PUBLIC_SUPABASE_ANON_KEY=eyJfake.fake.fake\n".to_string(),
        "DB_PASSWORD=$ecretP4ssw0rd\n".to_string(),
        "DB_PASSWORD=${DB_PASSWORD:-hunter2pass}\n".to_string(),
        "BASIC_AUTH=admin:hunter2pass\n".to_string(),
        "SMTP_AUTH=Sup3rS3cretPw99\n".to_string(),
        "FIREBASE_SERVICE_ACCOUNT={\"type\":\"service_account\",\"private_key\":\"abc\"}\n"
            .to_string(),
        "GOOGLE_JSON='{\"private_key\": \"abc\"}'\n".to_string(),
        "DATABASE_URL=postgres://db.example.com/app?user=app&password=Sup3rS3cretPw99\n"
            .to_string(),
        "DATABASE_URL=postgres://app:pa/ssW0rd99@db.example.com/app\n".to_string(),
        "REPO=https://ghp_fake1fake2@github.com/a/b\n".to_string(),
        format!("SLACK_WEBHOOK_URL={hook}\n"),
        format!("ALERTS={hook}\n"),
        format!("VITE_GEMINI_API_KEY={google}\n"),
        "CERT=\"-----BEGIN RSA PRIVATE KEY-----\nMIIfake\n\"\n".to_string(),
        "API_SECRET=yourmom1999\n".to_string(),
        "SESSION_SALT=k3Jh2Lq9\n".to_string(),
        "STORE=DefaultEndpointsProtocol=https;AccountName=a;AccountKey=abc123\n".to_string(),
        "CONN=\"Server=db.example.com;User Id=sa;Password=hunter2;\"\n".to_string(),
        "MNEMONIC=\"apple river stone cloud\"\n".to_string(),
        "ADMIN_PIN=4711\n".to_string(),
        "DB_PW=hunter\n".to_string(),
    ] {
        assert_eq!(env(&secret), Fit::Fault, "{secret}");
    }
    for open in [
        // The name says public, the value does not.
        "NEXT_PUBLIC_API_KEY=abc123\n".to_string(),
        "RECAPTCHA_SITE_KEY=6Lfake1fake2\n".to_string(),
        "LOGIN_LINE=admin:hunter2pass\n".to_string(),
        "STATUS_URL=https://a.example.com/hook/q8Zt4LmX91vBn3KsQ8zT\n".to_string(),
        "ADMIN_PASSWORD=changeme\n".to_string(),
        "PORT=3000\nsome text that is no setting\n".to_string(),
        format!("VITE_FIREBASE_API_KEY={google}\n"),
    ] {
        assert!(
            matches!(env(&open), Fit::Unclear(_)),
            "{:?} {open}",
            env(&open)
        );
    }
    for correct in [
        format!("NEXT_PUBLIC_SUPABASE_ANON_KEY={}\n", jwt("anon")),
        "STRIPE_KEY=pk_live_fake\nPOSTHOG_KEY=phc_fake\n".to_string(),
        "DB_PASSWORD=${DB_PASSWORD}\nTOKEN=$CI_TOKEN\n".to_string(),
        "SENTRY_DSN=https://abc123@o1.ingest.sentry.io/1\n".to_string(),
        "NODE_ENV=production\nDEBUG=false\nTIMEOUT=30\nHOST=db.example.com\nAUTH_ENABLED=true\nAPP_NAME=My App\n".to_string(),
        "NEXTAUTH_URL=https://app.example.com\nSMTP_PORT=587\n".to_string(),
    ] {
        assert!(matches!(env(&correct), Fit::Correct(_)), "{:?} {correct}", env(&correct));
    }
}

#[test]
fn a_key_file_is_known_by_what_stands_in_it() {
    let row = |path: &str, s: &str| FileText::new(path, s).floor_row("SEC-NO-SECRET-FILE-1", 0);
    let pgp = format!("-----BEGIN PGP {} KEY BLOCK-----\nfake\n", "PRIVATE");
    assert_eq!(row("release.key", &pgp), Fit::Fault);
    let both = format!("-----BEGIN CERTIFICATE-----\nMIIfake\n{pgp}");
    assert_eq!(row("server.pem", &both), Fit::Fault);
    assert!(matches!(
        row("a.pem", "-----BEGIN SOMETHING ELSE-----\nfake\n"),
        Fit::Unclear(_)
    ));
    // Key text in short lines.
    let short = format!(
        "const k = `-----BEGIN {0} KEY-----\nMC4CAQAw\nBQYDK2Vw\nBCIEIJ1H\nsZ3v/Q9x\nYw3kq2ab\n-----END {0} KEY-----`;",
        "PRIVATE"
    );
    let fit = FileText::new("src/a.js", &short).floor_row("SEC-NO-PRIVATE-KEY-1", 1);
    assert_eq!(fit, Fit::Fault);
}

#[test]
fn a_google_key_for_a_server_is_not_made_for_the_browser() {
    let google = format!("{}{}", "AI", "zaSyFakeFakeFakeFakeFakeFakeFakeFake123");
    let row =
        |s: &str, line| FileText::new("server.js", s).floor_row("SEC-NO-VENDOR-TOKEN-1", line);
    for (line, fault) in [
        (2, format!("const cfg = {{ projectId: 'x', appId: 'y' }};\nconst client = new TranslateClient({{ key: '{google}' }});")),
        (1, format!("fetch('https://translation.googleapis.com/v2?key={google}');\n// maps.googleapis.com/maps/api/js")),
        (1, format!("const u = 'https://maps.googleapis.com/maps/api/geocode/json?key={google}';")),
        (1, format!("const c = {{ apiKey: '{google}' }};\nconst d = {{ authDomain: 'a', projectId: 'b' }};")),
    ] {
        let fit = row(&fault, line);
        assert!(!matches!(fit, Fit::Correct(_)), "{fit:?} {fault}");
    }
    let geocode =
        format!("const u = 'https://maps.googleapis.com/maps/api/geocode/json?key={google}';");
    assert_eq!(row(&geocode, 1), Fit::Fault);
    let translate = format!("const client = new TranslateClient({{ key: '{google}' }});");
    assert_eq!(row(&translate, 1), Fit::Fault);
    // An access key id with its secret in two halves.
    let split = format!(
        "const id = '{}{}';\nconst secret = 'aB3dE6gH9jK2mN5pQ8sT' + '1vW4yZ7bC0eF3hI6kL9o';",
        "AK", "IA2FAKEFAKEFAKE4"
    );
    assert_eq!(row(&split, 1), Fit::Fault);

    const URL: &str = "f:ARCH-NO-SECRETS-IN-URL-1";
    all_faults(
        "src/a.js",
        URL,
        &[
            "const u = `https://maps.googleapis.com/maps/api/geocode/json?address=${a}&key=${KEY}`; // <-",
            "const u = `https://x.example.com/unsubscribe?u=1&next=/reset?token=${t}`; // <-",
            "const u = `https://api.example.com/v1?token=your_${t}`; // <-",
            "const u = `wss://api.example.com/v1?api_key=${KEY}`; // <-",
            "const u = `wss://api.example.com/v1?password=${pw}`; // <-",
        ],
    );
    all_correct(
        "src/a.js",
        URL,
        &["const u = `${base}/unsubscribe?u=${id}&token=${t}`; // <-"],
    );
}

#[test]
fn a_name_with_a_public_word_does_not_make_a_secret_public() {
    let check = "f:SEC-NO-HARDCODED-SECRETS-1";
    all_faults(
        "src/a.js",
        check,
        &[
            "const clientSecretPublicKey = 'Zx81Qw92Er73Ty64Ui55Op46'; // <-",
            "const jwtSecret = 'super-secret-token-for-production'; // <-",
            "const jwtSecret = process.env.JWT_SECRET || 'my-super-secret-key'; // <-",
            "const adminPasswordText = 'correcthorsebatterystaple'; // <-",
            "const adminPassword = '!@#$%^&*'; // <-",
        ],
    );
    all_faults(
        "app/a.py",
        "l:S105",
        &[
            "password = '/etc/P4ssw0rd!'  # <-",
            "db_password = 'app-password'  # <-",
        ],
    );
    all_open(
        "src/a.test.js",
        "s:hardcoded-secret",
        &["const password = 'Winter2026Berlin'; // <-"],
    );
}
