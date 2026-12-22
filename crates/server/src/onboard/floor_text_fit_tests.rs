//! The floor's rows after the rule texts: correct code makes none, a fault stays, an open
//! question is held. The reasons themselves are tested in `camerata_checks::text_fit`.

use super::audit_content;

fn rows(path: &str, content: &str) -> Vec<(String, bool)> {
    audit_content("me/app", path, content)
        .into_iter()
        .map(|f| {
            assert_eq!(
                f.needs_review && !f.in_test,
                f.confidence.as_deref() == Some("needs-review"),
                "a held row says so in both places: {f:#?}"
            );
            (f.rule_id, f.needs_review)
        })
        .collect()
}

const NONE: [(String, bool); 0] = [];

#[test]
fn code_the_texts_call_correct_makes_no_row() {
    for (path, content) in [
        ("src/db.ts", "const r = await sql`SELECT * FROM t WHERE id = ${id}`;\n"),
        ("src/db.ts", "const q = `SELECT * FROM t WHERE id IN (${ids.map(() => '?').join(',')})`;\n"),
        ("app/db.py", "cur.execute(f\"SELECT * FROM {User._meta.db_table} WHERE id = %s\", [i])\n"),
        ("app/db.py", "cur.execute(f\"SELECT * FROM t LIMIT {int(n)}\")\n"),
        ("src/net.ts", "const o = process.env.NODE_ENV === 'production' ? {} : { rejectUnauthorized: false };\n"),
        ("app/cfg.py", "cfg = yaml.load(\n    text,\n    Loader=yaml.SafeLoader,\n)\n"),
        (".env", "PORT=3000\nNEXT_PUBLIC_SITE=https://example.com\n"),
        ("certs/ca.pem", "-----BEGIN CERTIFICATE-----\nMIIfake\n"),
        ("src/map.ts", "s.src = `https://maps.googleapis.com/maps/api/js?key=${key}`;\n"),
    ] {
        assert_eq!(rows(path, content), NONE, "{path}: {content}");
    }
    let header = format!(
        "if (!pem.startsWith('-----BEGIN {} KEY-----')) throw e;\n",
        "PRIVATE"
    );
    assert_eq!(rows("src/pem.ts", &header), NONE);
}

#[test]
fn a_fault_keeps_its_row() {
    let one = |path: &str, content: &str, rule: &str| {
        assert_eq!(
            rows(path, content),
            [(rule.to_string(), false)],
            "{path}: {content}"
        );
    };
    one(
        "app/v.py",
        "def v(request):\n    cur.execute(f\"SELECT * FROM t WHERE id = {request.GET['id']}\")\n",
        "SEC-NO-RAW-SQL-CONCAT-1",
    );
    one(
        "src/net.ts",
        "const a = new https.Agent({ rejectUnauthorized: false });\n",
        "SEC-NO-DISABLED-TLS-1",
    );
    one(
        "app/v.py",
        "def v(request):\n    return pickle.loads(request.body)\n",
        "SEC-NO-UNSAFE-DESERIALIZATION-1",
    );
    one(".env", "JWT_SECRET=hunter2\n", "SEC-NO-SECRET-FILE-1");
    one(
        "src/db.rs",
        "let q = format!(\"SELECT * FROM t WHERE id = {}\", id);\n",
        "SEC-NO-RAW-SQL-CONCAT-1",
    );
}

#[test]
fn an_open_question_is_held_and_not_asserted() {
    assert_eq!(
        rows(
            "app/db.py",
            "def f(name):\n    cur.execute(f\"SELECT * FROM t WHERE n = '{name}'\")\n"
        ),
        [("SEC-NO-RAW-SQL-CONCAT-1".to_string(), true)]
    );
    // A key store whose content was not read.
    assert_eq!(
        rows("release.p12", ""),
        [("SEC-NO-SECRET-FILE-1".to_string(), true)]
    );
}

#[test]
fn an_access_key_id_without_its_secret_is_low() {
    let content = format!("const id = '{}{}';\n", "AK", "IA2FAKEFAKEFAKE4");
    let found = audit_content("me/app", "src/s3.ts", &content);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, "low");
}
