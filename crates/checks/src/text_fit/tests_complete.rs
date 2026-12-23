//! "Correct" is given to a few complete shapes only: every part of them is read and known. Each
//! sample here has one part that is not (a helper, a second name, an option, a word), and falls
//! back to the row as the tool made it, or to an open question where the file can't answer it.

use super::tests_no_guess::{all_correct, all_faults, all_open, ask, SQL, TLS};
use super::{FileText, Fit};

const SHELL: &str = "s:subprocess-shell-true";
const EXEC: &str = "s:exec-injection-js";
const LOAD: &str = "f:SEC-NO-UNSAFE-DESERIALIZATION-1";
const LOG_JS: &str = "s:taint-log-js";
const LOG_PY: &str = "s:taint-log-py";
const URL: &str = "f:ARCH-NO-SECRETS-IN-URL-1";

/// No row of these may be called correct; the open ones say what is not shown.
fn none_correct(path: &str, check: &str, samples: &[&str]) {
    for s in samples {
        let fit = ask(path, check, s);
        assert!(!matches!(fit, Fit::Correct(_)), "{fit:?}\n{s}");
    }
}

#[test]
fn raw_text_in_a_binding_tag_is_found_behind_every_name() {
    all_faults(
        "src/a.ts",
        SQL,
        &[
            // Around the tag.
            "import { sql } from 'kysely';\nexport const f = (req) => db.query(sql`SELECT * FROM t ORDER BY ${req.query.a}`.sql.replace('?', req.query.a)); // <-",
            // At the place itself, and under the name of the tag.
            "import { sql } from 'kysely';\nexport const list = (order) => sql`SELECT * FROM t ORDER BY ${sql.raw(order)}`.execute(db); // <-",
            "import { raw as sql } from 'drizzle-orm';\nexport const f = (req) => db.execute(sql`SELECT * FROM t WHERE n = '${req.query.n}'`); // <-",
            // A helper of the file.
            "import { sql } from 'kysely';\nconst orderBy = (c) => sql.raw(c);\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${orderBy(req.query.c)}`.execute(db); // <-",
            "import { sql } from 'kysely';\nfunction orderBy(c) {\n  return sql.raw(c);\n}\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${orderBy(req.query.c)}`.execute(db); // <-",
            // A second name for the function.
            "import { sql } from 'kysely';\nconst { raw: plain } = sql;\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${plain(req.query.c)}`.execute(db); // <-",
            "import { sql } from 'kysely';\nconst plain = sql['raw'];\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${plain(req.query.c)}`.execute(db); // <-",
            // The raw piece taken out of an object, a class or a list.
            "import { sql } from 'kysely';\nexport const f = (req) => {\n  const { order } = { order: sql.raw(req.query.c) };\n  return sql`SELECT * FROM t ORDER BY ${order}`.execute(db); // <-\n};",
            "import { sql } from 'kysely';\nexport const f = (req) => {\n  const parts = [];\n  parts.push(sql.raw(req.query.c));\n  return sql`SELECT * FROM t ORDER BY ${sql.join(parts)}`.execute(db); // <-\n};",
            "import { sql } from 'kysely';\nexport const f = (req) => {\n  req.order = sql.raw(req.query.c);\n  return sql`SELECT * FROM t ORDER BY ${req.order}`.execute(db); // <-\n};",
            "import { sql } from 'kysely';\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${sql<string>`lower(${sql.raw(req.query.c)})`}`.execute(db); // <-",
            "import { sql } from 'kysely';\nexport const f = (req) => {\n  opts.order = sql.raw(req.query.c);\n  return sql`SELECT * FROM t ORDER BY ${opts.order}`.execute(db); // <-\n};",
        ],
    );
    // What another file's helper returns, or what a caller hands over, is not shown.
    all_open(
        "src/a.ts",
        SQL,
        &[
            "import { sql } from 'kysely';\nimport { sortBy } from './sort';\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${sortBy(req.query.c)}`.execute(db); // <-",
            "import { sql } from 'kysely';\nimport { newest } from './sort';\nexport const f = (req) => sql`SELECT * FROM t WHERE id = ${req.query.id} ORDER BY ${newest}`.execute(db); // <-",
            "import { sql } from 'kysely';\nexport const f = (req) => sql`SELECT * FROM t ORDER BY ${req.order}`.execute(db); // <-",
            "import { sql } from 'kysely';\nexport const list = (order) => sql`SELECT * FROM t ORDER BY ${order}`.execute(db); // <-",
        ],
    );
    // This library's statements take more text at their end.
    none_correct(
        "src/a.ts",
        SQL,
        &[
            // A parameter with the name of the tag hides it.
            "import { sql } from 'kysely';\nexport const f = (req, sql) => db.query(sql`SELECT * FROM t WHERE n = ${req.query.n}`); // <-",
            "import { SQL } from 'sql-template-strings';\nexport const f = (req) => db.query(SQL`SELECT * FROM t WHERE id = ${req.query.id} ORDER BY `.append(req.query.o)); // <-"],
    );
    // The binding tag itself: it is not called correct either.
    all_open(
        "src/a.ts",
        SQL,
        &[
            "import { sql } from 'kysely';\nexport const f = (req) => sql`SELECT * FROM t WHERE id = ${req.params.id} AND n = ${Number(req.query.n)}`.execute(db); // <-",
            "import { sql } from 'drizzle-orm';\nexport async function f(req) {\n  const { id, name: n } = req.body;\n  const at = new Date();\n  await db.execute(sql`UPDATE t SET n = ${n}, at = ${at} WHERE id = ${id}`); // <-\n}",
            "import { sql } from 'drizzle-orm';\nexport async function POST(request) {\n  const { id } = await request.json();\n  await db.execute(sql`DELETE FROM t WHERE id = ${id}`); // <-\n}",
            "import { sql } from 'kysely';\nconst newest = sql.raw('created_at DESC');\nexport const f = (req) => sql`SELECT * FROM t WHERE id = ${req.query.id}`.execute(db); // <-",
        ],
    );
}

#[test]
fn a_fixed_list_is_fixed_only_when_every_use_of_it_is_read() {
    all_faults(
        "src/a.ts",
        SQL,
        &[
            "const COLS = { a: 'a' };\nfunction f(req) {\n  [COLS.a] = [req.query.c];\n  return db.query(`SELECT ${COLS.a} FROM t`); // <-\n}",
            "const COLS = { a: 'a' };\nfunction f(req) {\n  ({ c: COLS.a } = req.query);\n  return db.query(`SELECT ${COLS.a} FROM t`); // <-\n}",
            "const COLS = { a: 'a' };\nfunction f(req) {\n  for (COLS.a of req.body.cols) {\n    db.query(`SELECT ${COLS.a} FROM t`); // <-\n  }\n}",
            // The rest of a pattern, a cast, a second holder, a method that sorts out nothing.
            "const COLS = { a: 'a' };\nfunction f(req) {\n  ({ ...COLS.a } = req.query);\n  return db.query(`SELECT ${COLS.a} FROM t`); // <-\n}",
            "const COLS = { a: 'a' };\nfunction f(req) {\n  (COLS.a as any) = req.query.c;\n  return db.query(`SELECT ${COLS.a} FROM t`); // <-\n}",
            "const COLS = { a: 'a' };\nfunction f(req) {\n  const o = { cols: COLS };\n  o.cols.a = req.query.c;\n  return db.query(`SELECT ${COLS.a} FROM t`); // <-\n}",
            "const COLS = ['a'];\nfunction f(req) {\n  COLS.with(0, 'b');\n  Reflect.set(COLS, 0, req.query.c);\n  return db.query(`SELECT ${COLS.join(',')} FROM t`); // <-\n}",
            "const COLS = { a: ['a'] };\nfunction f(req) {\n  const own = COLS.a;\n  own.push(req.query.c);\n  return db.query(`SELECT ${COLS.a.join(',')} FROM t`); // <-\n}",
            // The list that is compared with is the sender's own, or a text.
            "function f(req) {\n  const c = req.query.c;\n  const spec = req.body;\n  const allowed = spec.cols;\n  if (!allowed.includes(c)) throw new Error();\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
            "const LETTERS = 'abc';\nfunction f(req) {\n  const c = req.query.c;\n  if (!LETTERS.includes(c)) throw new Error();\n  return db.query(`SELECT ${c} FROM t`); // <-\n}",
        ],
    );
    all_faults(
        "app/a.py",
        SQL,
        &[
            "def f(request):\n    spec = request.json\n    allowed = spec['cols']\n    col = request.args['c']\n    if col not in allowed:\n        raise ValueError()\n    cur.execute(f\"SELECT {col} FROM t\")  # <-",
            "COLS = {'a': 'a'}\ndef f(request):\n    COLS['a'], x = request.GET['c'], 1\n    cur.execute(f\"SELECT {COLS['a']} FROM t\")  # <-",
            "COLS = {'a': 'a'}\ndef f(request):\n    for COLS['a'] in request.json:\n        cur.execute(f\"SELECT {COLS['a']} FROM t\")  # <-",
            "COLS = {'a': 'a'}\ndef f(request):\n    globals()['COLS'] = request.json\n    cur.execute(f\"SELECT {COLS['a']} FROM t\")  # <-",
            "COLS = {'a': 'a'}\ndef f(request):\n    COLS |= request.json\n    cur.execute(f\"SELECT {COLS['a']} FROM t\")  # <-",
            // A number in brackets is no text: the other side is written out.
            "def f(request):\n    cur.execute(f\"SELECT * FROM t WHERE n = {(1) * request.GET['n']}\")  # <-",
            // Psycopg's raw text, and a class of its name from elsewhere.
            "from psycopg2 import sql\nfrom psycopg2.extensions import AsIs\ndef f(request):\n    cur.execute(sql.SQL(\"SELECT * FROM t WHERE {}\").format(sql.Literal(AsIs(request.GET['w']))))  # <-",
            "from psycopg2 import sql\nfrom tools import Identifier\ndef f(request):\n    cur.execute(sql.SQL(\"SELECT {} FROM t\").format(Identifier(request.GET['w'])))  # <-",
            "def f(request):\n    User._meta.db_table = request.GET['t']\n    cur.execute(f\"SELECT * FROM {User._meta.db_table}\")  # <-",
            // Names of a library that are something else here.
            "from tools import UUID\ndef f(request):\n    cur.execute(f\"SELECT * FROM t WHERE id = '{UUID(request.GET['id'])}'\")  # <-",
            "def f(request, str):\n    cur.execute(f\"SELECT * FROM t WHERE id = '{str('a')}'\")  # <-",
        ],
    );
    // These two are correct. The check no longer says so, because fixed parts prove nothing.
    all_faults(
        "src/a.ts",
        SQL,
        &[
            "const SORT = { new: 'created_at', name: 'name' } as const;\ntype Sort = keyof typeof SORT;\nfunction f(req) {\n  if (!(req.query.s in SORT)) return;\n  return db.query(`SELECT * FROM t ORDER BY ${SORT[req.query.s as Sort]}`); // <-\n}",
            "const COLS = ['a', 'b'];\nfunction f(req) {\n  if (COLS.length > 1) console.log(COLS.map((c) => c.length));\n  return db.query(`SELECT ${COLS.join(', ')} FROM t`); // <-\n}",
        ],
    );
}

#[test]
fn a_command_is_fixed_only_with_all_its_options() {
    all_faults(
        "app/a.py",
        SHELL,
        &[
            "def f(request):\n    subprocess.run('bash', shell=True, input=request.data)  # <-",
            "def f(request):\n    subprocess.run('make build', shell=True, env=request.json)  # <-",
            "def f(request):\n    subprocess.run('npm install', shell=True, cwd=request.json['dir'])  # <-",
            "def f(request):\n    os.environ['PATH'] = request.GET['p']\n    subprocess.run('ls', shell=True, env=os.environ)  # <-",
            "def f(request):\n    subprocess.run('bash', shell=True, stdin=request.stream)  # <-",
            "def f(request):\n    subprocess.Popen('ls', -1, request.GET['program'], shell=True)  # <-",
            // Quoted, but as the program itself or for a program that runs its argument.
            "def f(request):\n    subprocess.run(shlex.quote(request.GET['name']), shell=True)  # <-",
            "def f(request):\n    subprocess.run(f\"{shlex.quote(request.GET['name'])} --version\", shell=True)  # <-",
            "def f(request):\n    subprocess.run(f\"npx tsx -e {shlex.quote(request.GET['x'])}\", shell=True)  # <-",
            "def f(request):\n    subprocess.run(f\"awk {shlex.quote(request.GET['x'])} a.txt\", shell=True)  # <-",
            "def f(request):\n    subprocess.run(f\"cat {shlex.quote(request.GET['x'])} | sh\", shell=True)  # <-",
            "from tools import shlex\ndef f(request):\n    subprocess.run(f\"cat {shlex.quote(request.GET['x'])}\", shell=True)  # <-",
        ],
    );
    all_faults(
        "src/a.js",
        EXEC,
        &[
            "app.post('/x', (req, res) => {\n  execSync('bash', { input: req.body.script }); // <-\n});",
            "app.post('/x', (req, res) => {\n  execSync('make build', { ...req.body }); // <-\n});",
            "app.post('/x', (req, res) => {\n  const env = req.body;\n  exec('make build', { env }, done); // <-\n});",
            // A list of arguments. No tool reports one today; the row would stand as it came.
            "app.post('/x', (req, res) => {\n  spawn('docker', ['exec', 'web', 'sh', '-c', req.body.cmd]); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('npx', ['tsx', '-e', req.body.code]); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('deno', ['eval', req.body.code]); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('timeout', ['5', 'bash', '-c', req.body.cmd]); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('find', ['/srv', '-exec', req.body.cmd]); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('tar', ['xf', 'a.tar', req.body.name]); // <-\n});",
            // The whole list, or a part of unknown length.
            "app.post('/x', (req, res) => {\n  spawn('git', req.body.args); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('ls', req.body.args); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('ls', [...req.body.args]); // <-\n});",
            "app.post('/x', (req, res) => {\n  spawn('ls', [req.body.dir], { cwd: '/srv', env: req.body.env }); // <-\n});",
        ],
    );
    all_correct(
        "src/a.js",
        EXEC,
        &["execSync('npm run build', { stdio: 'inherit', env: process.env }); // <-"],
    );
    // Where a folder comes from is not shown.
    all_open(
        "src/a.js",
        EXEC,
        &["exec('git rev-parse HEAD', { cwd: dir }, (err, out) => done(out)); // <-"],
    );
}

#[test]
fn a_loader_is_never_known_by_its_name() {
    all_faults(
        "app/a.py",
        LOAD,
        &[
            "SafeLoader = yaml.UnsafeLoader\ndef f(request):\n    return yaml.load(request.data, Loader=SafeLoader)  # <-",
            "import yaml\nyaml.SafeLoader = yaml.UnsafeLoader\ndef f(request):\n    return yaml.load(request.data, Loader=yaml.SafeLoader)  # <-",
            "import yaml\nsetattr(yaml, 'SafeLoader', yaml.UnsafeLoader)\ndef f(request):\n    return yaml.load(request.data, Loader=yaml.SafeLoader)  # <-",
            "from yaml import UnsafeLoader as SafeLoader\ndef f(request):\n    return yaml.load(request.data, Loader=SafeLoader)  # <-",
            "from loaders import yaml\ndef f(request):\n    return yaml.load(request.data, Loader=yaml.SafeLoader)  # <-",
            // The library's own.
            "from yaml import SafeLoader\nimport yaml\ndef f(request):\n    return yaml.load(request.data, Loader=SafeLoader)  # <-",
            "def f(request):\n    return yaml.load(request.data, Loader=yaml.CSafeLoader)  # <-",
        ],
    );
    all_open(
        "app/a.py",
        LOAD,
        &[
            "from loaders import SafeLoader\ndef f(request):\n    return yaml.load(request.data, Loader=SafeLoader)  # <-",
            "def f(data, SafeLoader):\n    return yaml.load(data, Loader=SafeLoader)  # <-",
        ],
    );
}

fn env(content: &str) -> Fit {
    FileText::new(".env", content).floor_row("SEC-NO-SECRET-FILE-1", 0)
}

#[test]
fn a_committed_env_file_is_asserted_whatever_it_holds() {
    for content in [
        "DATABASE_URL=\"sqlserver://db.example.com:1433;database=app;user=sa;password=Hunter2pw;encrypt=true\"",
        "DB_URL=jdbc:sqlserver://db.example.com:1433;databaseName=app;user=sa;password=Hunter2pw",
        "AMQP=amqp://mq.example.com?user=app&pass=hunter2",
        "SEARCH=host=db.example.com user=app password=hunter2",
        "JWT=my-signing-phrase",
        "SESSION=keyboard-cat",
        "HMAC=correct-horse-battery",
        "COOKIE_SIGNING=keyboard-cat-42",
        "SIGNER=\"correct horse battery\"",
        "UNLOCK=hunter2",
        "DB_PASSWORD=your-company-rocks",
        "DB_PASSWORD=your-mothers-maiden-name",
        "DB_PASSWORD=/etc/Hunter2",
        "DB_PASSWORD=/mnt/Hunter2",
        "DB_PASSWORD=$UMMER2026",
        "DB_PASSWORD=hunter2...",
        "PROD_DATABASE_URL=postgres://app:Sup3rS3cretPw99@localhost:5433/app",
        "PROD_DATABASE_URL=postgres://app:Sup3rS3cretPw99@db:5433/app",
        // The harmless value stands in front.
        "STRIPE=pk_live_abc,sk_live_abc",
        "SENTRY_DSN=https://abc123:def456@o1.ingest.sentry.io/1",
        // Written off with a mark, and still in the file.
        "PORT=3000\n# DB_PASSWORD=hunter2",
        "# admin password: sommerregen",
        "PORT=3000\n# admin password: sommerregen",
        "# db_password=correcthorse",
        "# postgres://app:sommerregen@db.example.com/app",
        "API_KEY=encrypted:sommerregen",
        "API_KEY=vault:hunter2",
        "API_KEY={{hunter2}}",
        // Settings alone, or a name or value that says nothing.
        "TWILIO_AUTH_TOKEN_ID=correct-horse",
        "ALERT_URL=https://alerts.example.com/hook/hunter2pw",
        "ALERT_URL=https://alerts.example.com/correcthorse",
        "ALERT_URL=https://hunter@alerts.example.com",
        "DATABASE_URL=postgres://app:some_dev_pw@localhost:5432/app",
        "THEME=dark",
        "PORT=3000 # the old password was hunter2",
        "AUTH_PROVIDER=google",
        "TOKEN=$CI_TOKEN",
        "PORT=3000\nLOG_LEVEL=info\nNODE_ENV=development\nAPP_URL=http://localhost:3000\nTOKEN_TTL=3600",
        "API_URL=https://api.example.com/api/v1\nREDIS_URL=redis://localhost:6379\nCACHE=on",
        "DATABASE_URL=postgres://app:app@127.0.0.1:5432/app",
        "JWT_SECRET=your-jwt-secret-here\nAPI_KEY=your_api_key\nSTRIPE_KEY=sk_live_...",
    ] {
        assert_eq!(env(&format!("{content}\n")), Fit::Fault, "{content}");
    }
}

#[test]
fn a_logged_value_is_harmless_only_when_it_is_measured() {
    all_faults(
        "src/a.ts",
        LOG_JS,
        &[
            "function f(req) {\n  console.log('tokens', tokens.slice(0, 5)); // <-\n}",
            "function f(req) {\n  console.log(cvv.slice(0, 3)); // <-\n}",
            "function f(req) {\n  console.log(tokenCount, dump, blob); // <-\n}",
            "function f(req) {\n  console.log(rows.filter((r) => r.password !== null)); // <-\n}",
            "function f(req) {\n  console.log(users.map((u) => ({ ...u, password: !!u.password }))); // <-\n}",
            "function f(req) {\n  console.log(password.substring(0, 2)); // <-\n}",
            "function f(req) {\n  console.log(maxTokens, export_); // <-\n}",
            "function f(req) {\n  console.log(maxTokens, dump.slice(0, 5), req.toString()); // <-\n}",
            "function f(req) {\n  console.log(maxTokens, session.id); // <-\n}",
            "function f(req) {\n  console.log(!!token, this); // <-\n}",
        ],
    );
    all_faults(
        "app/a.py",
        LOG_PY,
        &[
            "def f(request):\n    logger.info('sessions %s', sessions[:5])  # <-",
            "def f(request):\n    logger.info('pw %s', password[:8])  # <-",
            "def f(request):\n    logger.info(ssn[-8:])  # <-",
            "def f(request):\n    logger.info(ssn[-4:])  # <-",
            "def f(request):\n    logger.info(cache.len(token))  # <-",
        ],
    );
    // A few characters of what is one key by its name.
    all_open(
        "src/a.ts",
        LOG_JS,
        &[
            "console.log('key', apiKey.slice(-4)); // <-",
            "console.log(user.id, usage.totalTokens); // <-",
        ],
    );
}

#[test]
fn a_named_value_or_a_link_is_harmless_only_in_a_known_shape() {
    all_faults(
        "app/a.py",
        "l:S105",
        &[
            "db_password = '/etc/Hunter2'  # <-",
            "db_password = '/mnt/Hunter2'  # <-",
            "admin_password = 'your-company-rocks'  # <-",
            "admin_password = 'your secret garden'  # <-",
            "stripe_key = 'pk_live_abc sk_live_abc'  # <-",
        ],
    );
    all_open(
        "app/a.py",
        "l:S105",
        &[
            "password_file = '/hunter2'  # <-",
            "token_url = 'https://hooks.example.com/hunter2pw'  # <-",
        ],
    );
    all_faults(
        "src/a.js",
        URL,
        &[
            "const u = `https://x.com/unsubscribe?token=${sessionToken}`; // <-",
            "const u = `https://x.com/unsubscribe?token=${user.accessToken}`; // <-",
            "const u = `https://api.x.com/v1?api_key=pk.${SECRET}`; // <-",
            "const u = `https://api.x.com/v1?api_key=pk.hunter2`; // <-",
            "const u = `https://api.x.com/v1?signature=${password}`; // <-",
            "const u = `https://x.com/?u=https://maps.googleapis.com/maps/api/js?key=${SECRET}`; // <-",
            "const u = `https://api.x.com/v1?key=${not_public_key_password}`; // <-",
        ],
    );
    all_open(
        "src/a.js",
        URL,
        &[
            "const u = `https://x.com/unsubscribe?token=${token}`; // <-",
            "const u = `https://maps.googleapis.com/maps/api/js?key=${process.env.OPENAI_API_KEY}`; // <-",
        ],
    );
    all_correct(
        "src/a.js",
        URL,
        &["const u = 'https://api.mapbox.com/styles?access_token=pk.eyJ1IjoiZmFrZSJ9.fake'; // <-"],
    );
}

#[test]
fn what_a_weak_hash_protects_is_never_certain() {
    none_correct(
        "app/a.py",
        "s:weak-hash-python",
        &[
            "def f(passphrase):\n    return hashlib.md5(passphrase.encode(), usedforsecurity=False).hexdigest()  # <-",
            "def f(license_code):\n    return hashlib.md5(license_code, usedforsecurity=False).hexdigest()  # <-",
        ],
    );
}

#[test]
fn a_switch_beside_a_local_address_keeps_its_row() {
    all_faults(
        "src/a.js",
        TLS,
        &[
            "const c = tls.connect('https://localhost:8443', { host: 'pay.example.com', rejectUnauthorized: false }); // <-",
            "https.request('https://localhost:8443', { ...opts, rejectUnauthorized: false }); // <-",
            "openAll('https://localhost:8443', { rejectUnauthorized: false }); // <-",
            "https.get('https://localhost:8443/x', { rejectUnauthorized: false, timeout: 5 }); // <-",
            "const a = process.env.NODE_ENV === mode && mode !== 'production' ? { rejectUnauthorized: false } : {}; // <-",
        ],
    );
    all_faults(
        "app/a.py",
        TLS,
        &["httpx.Client(base_url='https://localhost:8443', host=PAY, verify=False)  # <-"],
    );
}
