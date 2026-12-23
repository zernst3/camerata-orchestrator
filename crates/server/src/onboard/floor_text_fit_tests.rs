//! The floor's rows after the rule texts: a fault stays, and what a text calls correct or leaves
//! open is held, never dropped. The reasons themselves are tested in `camerata_checks::text_fit`.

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

/// Each path and content makes rows, all held with the reason of the text.
fn is_held_as_correct(path: &str, content: &str) {
    let rows = audit_content("me/app", path, content);
    assert!(!rows.is_empty(), "{path}: {content}");
    for row in &rows {
        assert!(row.needs_review, "{path}: {content}: {row:#?}");
        assert!(
            row.detail
                .contains("the rule text calls this correct because"),
            "{row:#?}"
        );
    }
}

#[test]
fn code_the_texts_call_correct_is_held_and_not_asserted() {
    for (path, content) in [
        ("src/net.ts", "const o = process.env.NODE_ENV === 'production' ? {} : { rejectUnauthorized: false };\n"),
        ("certs/ca.pem", "-----BEGIN CERTIFICATE-----\nMIIfake\n"),
    ] {
        is_held_as_correct(path, content);
    }
    let header = format!(
        "if (!pem.startsWith('-----BEGIN {} KEY-----')) throw e;\n",
        "PRIVATE"
    );
    is_held_as_correct("src/pem.ts", &header);
}

/// The text calls these correct, and the checks can't show it: they are asserted, as they were
/// before the checks read the texts.
#[test]
fn a_correct_answer_that_the_code_does_not_prove_is_asserted() {
    for (path, content) in [
        (
            "src/db.ts",
            "const q = `SELECT * FROM t WHERE id IN (${ids.map(() => '?').join(',')})`;\n",
        ),
        (
            "app/db.py",
            "cur.execute(f\"SELECT * FROM {User._meta.db_table} WHERE id = %s\", [i])\n",
        ),
        (
            "app/db.py",
            "cur.execute(f\"SELECT * FROM t LIMIT {int(n)}\")\n",
        ),
        (
            "app/db.py",
            "t = User._meta.db_table\ncur.execute(f\"SELECT * FROM {t} WHERE id = %s\", [i])\n",
        ),
        (
            "app/db.py",
            "n = int(n)\ncur.execute(f\"SELECT * FROM t LIMIT {n}\")\n",
        ),
        (".env", "PORT=3000\nNEXT_PUBLIC_SITE=https://example.com\n"),
    ] {
        let found = rows(path, content);
        assert!(found.iter().any(|(_, held)| !held), "{path}: {content}");
    }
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
        "def v(request):\n    i = request.GET['id']\n    cur.execute(f\"SELECT * FROM t WHERE id = {i}\")\n",
        "SEC-NO-RAW-SQL-CONCAT-1",
    );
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
    // The tag of a library, a loader and a map key, each known by its name alone.
    for (path, content) in [
        ("src/db.ts", "import { sql } from 'kysely';\nconst r = await sql`SELECT * FROM t WHERE id = ${req.params.id}`;\n"),
        ("app/cfg.py", "cfg = yaml.load(\n    text,\n    Loader=yaml.SafeLoader,\n)\n"),
        ("src/map.ts", "s.src = `https://maps.googleapis.com/maps/api/js?key=${key}`;\n"),
    ] {
        let found = audit_content("me/app", path, content);
        assert!(!found.is_empty(), "{path}: {content}");
        for row in &found {
            assert!(row.needs_review, "{row:#?}");
            assert!(!row.detail.contains("calls this correct"), "{row:#?}");
        }
    }
    // A key store whose content was not read.
    assert_eq!(
        rows("release.p12", ""),
        [("SEC-NO-SECRET-FILE-1".to_string(), true)]
    );
}

#[test]
fn an_access_key_id_without_its_secret_is_low() {
    let content = format!("const id = '{}{}';\n", "AK", "IA2FAKEFAKEFAKEFA4");
    let found = audit_content("me/app", "src/s3.ts", &content);
    // The general secret search and the one for vendors' tokens both find it.
    assert!(!found.is_empty());
    assert!(found.iter().all(|f| f.severity == "low"), "{found:#?}");
}
