use super::*;

fn floor(path: &str, rule: &str, source: &str, line: usize) -> Fit {
    FileText::new(path, source).floor_row(rule, line)
}

fn is_unclear(fit: Fit) -> bool {
    matches!(fit, Fit::Unclear(_))
}

/// Built from pieces so that no file here holds the shape of a real key.
fn header() -> String {
    format!("-----BEGIN {} KEY-----", "PRIVATE")
}

/// Letters that look like key text and are none.
fn key_text() -> &'static str {
    "MIIEvQfake0Fake1Fake2Fake3Fake4Fake5Fake6Fake7Fake8Fake9FakeAFakeB"
}

#[test]
fn a_header_without_key_text_is_no_private_key() {
    let row = |source: &str| floor("src/key.ts", "SEC-NO-PRIVATE-KEY-1", source, 1);
    let h = header();
    for correct in [
        format!("if (!key.startsWith('{h}')) throw new Error('not a PEM');"),
        format!("const pem = `{h}\\n${{body}}\\n-----END`;"),
        format!("{h}\n<your key here>\n-----END"),
        format!("{h}\n...\n"),
    ] {
        assert!(matches!(row(&correct), Fit::Correct(_)), "{correct}");
    }
    let text = key_text();
    let cut: Vec<String> = text
        .as_bytes()
        .chunks(22)
        .map(|c| format!("  '{}\\n' +", String::from_utf8_lossy(c)))
        .collect();
    for hostile in [
        format!("{h}\n{text}\n-----END"),
        format!("KEY=\"{h}\\n{text}\\n-----END\""),
        // Cut into short lines of a string.
        format!("const k = '{h}\\n' +\n{}\n'-----END'", cut.join("\n")),
        // The key text stands somewhere else in the file.
        format!("const HEAD = '{h}';\nconst A = 1;\nconst BODY = '{text}';"),
        // A placeholder in a comment beside the real text.
        format!("# <your key here>\n{h}\n{text}"),
    ] {
        assert_eq!(row(&hostile), Fit::Fault, "{hostile}");
    }
}

#[test]
fn a_vendor_value_is_judged_by_what_it_opens() {
    let row = |source: &str, line| floor("src/a.ts", "SEC-NO-VENDOR-TOKEN-1", source, line);
    let google = format!("{}{}", "AI", "zaSyFakeFakeFakeFakeFakeFakeFakeFake123");
    let aws = format!("{}{}", "AK", "IA2FAKEFAKEFAKE4");
    let firebase = format!("const c = {{\n  apiKey: '{google}',\n  authDomain: 'a.firebaseapp.com',\n  projectId: 'a',\n}};");
    assert!(matches!(row(&firebase, 2), Fit::Correct(_)));
    assert!(matches!(
        row(
            &format!("src = 'https://maps.googleapis.com/maps/api/js?key={google}'"),
            1
        ),
        Fit::Correct(_)
    ));
    assert!(matches!(
        row(&format!("{}{}", "AKIAIOSFODNN7", "EXAMPLE"), 1),
        Fit::Correct(_)
    ));
    assert!(matches!(row(&format!("id = '{aws}'"), 1), Fit::Low(_)));
    assert!(is_unclear(row(&format!("const k = '{google}';"), 1)));
    for hostile in [
        // The same key calls Gemini.
        format!("const c = {{ apiKey: '{google}', authDomain: 'a', projectId: 'a' }};\nnew GoogleGenerativeAI(c.apiKey);"),
        // The secret stands with the id.
        format!("const id = '{aws}';\nconst s = 'aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hI6kL9o';"),
        // Another vendor's token on the line of a harmless key.
        format!("k = 'AKIAIOSFODNN7{}', t = '{}_fake'", "EXAMPLE", "ghp"),
        format!("k = 'AKIAIOSFODNN7{}', id = '{aws}', s = 'aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hI6kL9o'", "EXAMPLE"),
    ] {
        assert_eq!(row(&hostile, 1), Fit::Fault, "{hostile}");
    }
}

#[test]
fn a_file_with_a_secret_name_is_judged_by_its_content() {
    let row = |path: &str, source: &str| floor(path, "SEC-NO-SECRET-FILE-1", source, 0);
    for (path, correct) in [
        (
            ".env",
            "PORT=3000\nNEXT_PUBLIC_API_KEY=abc\nVITE_URL=https://a.example.com\n",
        ),
        (
            ".env.production",
            "API_KEY=\nJWT_SECRET=your-secret-here\nTOKEN_TTL=3600\n",
        ),
        (
            ".env",
            "DATABASE_URL=postgres://postgres:postgres@localhost:5432/app\n",
        ),
        (".env", "#/ public key\nAPI_KEY=\"encrypted:BDqfake\"\n"),
        (
            ".env",
            "STRIPE_PUBLISHABLE_KEY=pk_live_fake\nSUPABASE_ANON_KEY=eyJfake\n",
        ),
        ("certs/ca.pem", "-----BEGIN CERTIFICATE-----\nMIIfake\n"),
        ("android/app/debug.keystore", ""),
    ] {
        assert!(
            matches!(row(path, correct), Fit::Correct(_)),
            "{path}: {correct}"
        );
    }
    // Reported once, under the rule for private keys.
    assert!(matches!(row("server.key", &header()), Fit::Correct(_)));
    for (path, hostile) in [
        (".env", "PORT=3000\nJWT_SECRET=hunter2\n"),
        (".env", "export API_KEY='abc123'\n"),
        (
            ".env",
            "DATABASE_URL=postgres://app:s3cret@db.example.com/app\n",
        ),
        (".env", "NEXT_PUBLIC_STRIPE_SECRET=abc123\n"),
        (".env", "SETTING=sk_live_fake\n"),
        (
            ".env",
            "DATABASE_URL=postgres://app:s3cret@localhost.example.com/app\n",
        ),
        (".env", "SUPABASE_SERVICE_KEY=eyJfake\n"),
        (
            ".env.local",
            "MAIL_PASSWORD=\"your\" \nSMTP_PASSWORD=abc123\n",
        ),
    ] {
        assert_eq!(row(path, hostile), Fit::Fault, "{path}: {hostile}");
    }
    // Another container's database, and a value whose name says nothing.
    assert!(is_unclear(row(
        ".env",
        "DATABASE_URL=postgres://app:s3cretpw@db:5432/app\n"
    )));
    assert!(is_unclear(row(".env", "WEBHOOK=q8Zt4LmX91vBn3KsQ8zT\n")));
    for path in [
        "store.p12",
        "release.keystore",
        "slides.key",
        "id_rsa",
        ".env",
    ] {
        assert!(is_unclear(row(path, "")), "{path}");
    }
}

#[test]
fn a_secret_in_an_address_is_judged_by_its_value() {
    let row = |line: &str| floor("src/a.ts", "ARCH-NO-SECRETS-IN-URL-1", line, 1);
    for correct in [
        "src=\"https://maps.googleapis.com/maps/api/js?key=${KEY}\"",
        "https://api.example.com/x?api_key=<your key>",
        "`${base}/unsubscribe?token=${token}`",
        "`${base}/v1?key=${publishable_key}`",
    ] {
        assert!(matches!(row(correct), Fit::Correct(_)), "{correct}");
    }
    assert!(is_unclear(row("`${base}/f?signature=${sig}`")));
    assert!(is_unclear(row(
        "new WebSocket(`wss://a.example.com/ws?token=${t}`)"
    )));
    for hostile in [
        "fetch(`${base}/v1?api_key=${API_KEY}`)",
        "fetch('https://api.example.com/x?token=abc123def')",
        "`${base}/unsubscribe?token=abc123def`",
        "`${base}/v1?key=${publishable_key}&password=${pw}`",
        "`${base}/f?signature=${sig}&token=${t}`",
        "[`https://maps.googleapis.com/maps/api/js?key=${k}`, `${base}/x?token=${t}`]",
        "`${base}/reset?access_token=${session.token}`",
    ] {
        assert_eq!(row(hostile), Fit::Fault, "{hostile}");
    }
}

#[test]
fn a_public_value_is_no_secret_and_a_secret_is_never_public() {
    let row = |line: &str| floor("src/a.ts", "SEC-NO-HARDCODED-SECRETS-1", line, 1);
    let long = "a1B2c3D4e5F6g7H8i9J0k1L2";
    for correct in [
        format!("const googleClientId = '{long}.apps.googleusercontent.com';"),
        format!("const cfg = {{ siteKey: '{long}' }};"),
        format!("posthog.init({{ token: 'phc_{long}' }});"),
        "const tokenUrl = 'https://auth.example.com/oauth2/token/issue/now';".to_string(),
    ] {
        assert!(matches!(row(&correct), Fit::Correct(_)), "{correct}");
    }
    for hostile in [
        format!("const apiSecret = '{long}';"),
        format!("const clientIdSecret = '{long}';"),
        format!("const client_id = 'whsec_{long}';"),
        format!("const tokenName = '{long}';"),
        format!("const tokenUrl = 'https://a:{long}@example.com/';"),
        "const DB_DSN_PASSWORD = 'postgres://app:s3cretS3cret@db.example.com/app';".to_string(),
        format!("const tokenType = 'bearer'; h.set('x-api-key', '{long}');"),
        format!("const tokenType = 'bearer', secret = `{long}`;"),
        format!("const cfg = {{ siteKey: '{long}', secretKey: '{long}' }};"),
    ] {
        assert_eq!(row(&hostile), Fit::Fault, "{hostile}");
    }
}
