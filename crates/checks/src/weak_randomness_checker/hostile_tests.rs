//! A value that the file shows to grant access is a defect whatever its name leaves open, and a
//! place is called correct only when the line shows the whole reason.

use super::*;
use crate::arch_checker::SEVERITY_MEDIUM;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    WeakTokenRandomnessChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn assert_defects(severity: &str, samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let v = rows(path, content);
        assert_eq!(v.len(), 1, "{content}");
        assert_eq!(
            v[0].grade,
            ViolationGrade::Defect,
            "{content}\n{}",
            v[0].message
        );
        assert_eq!(v[0].severity, severity, "{content}");
    }
}

fn assert_open(samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let v = rows(path, content);
        assert_eq!(v.len(), 1, "{content}");
        assert_eq!(v[0].grade, ViolationGrade::Review, "{content}");
        assert!(
            !v[0].message.contains("calls this correct"),
            "{content}\n{}",
            v[0].message
        );
    }
}

#[test]
fn a_session_id_that_the_file_uses_for_access_is_a_defect() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "const sessionId = Math.random().toString(36).slice(2);\nres.cookie('sid', sessionId, { httpOnly: true });\n"),
            ("a.ts", "const sessionId = Math.random().toString(36);\nres.setHeader('Set-Cookie', `sid=${sessionId}`);\n"),
            ("a.ts", "const sessionId = Math.random().toString(36);\nheaders.append('Authorization', sessionId);\n"),
            ("a.ts", "function createSession(user) {\n  const sessionId = Math.random().toString(36);\n  sessions.set(sessionId, user);\n  return sessionId;\n}\n"),
            ("a.ts", "async function login(user) {\n  const sessionId = Math.random().toString(36);\n  await db.logins.create({ id: sessionId, userId: user.id });\n}\n"),
            ("a.py", "session_id = str(random.random())\nresponse.set_cookie('sid', session_id)\n"),
            ("a.ts", "const sid = Math.random().toString(36);\nconst sessionId = sid;\nreq.session.id = sessionId;\n"),
            ("a.ts", "const nonce = Math.random().toString(36);\nres.setHeader('Content-Security-Policy', `script-src 'nonce-${nonce}'`);\n"),
        ],
    );
    assert_open(&[
        ("a.ts", "const sessionId = Math.random().toString(36);\n"),
        ("a.ts", "const sessionId = Math.random().toString(36);\nanalytics.track('open', { sessionId });\n"),
        ("a.ts", "const nonce = Math.random().toString(36);\n"),
    ]);
}

#[test]
fn a_code_made_in_a_function_that_hands_out_access_is_a_defect() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "async function sendOtp(email) {\n  const code = Math.floor(100000 + Math.random() * 900000);\n  await db.codes.create({ email, code });\n}\n"),
            ("a.ts", "async function requestPasswordReset(email) {\n  const code = Math.random().toString(36).slice(2);\n  await store(email, code);\n}\n"),
            ("a.ts", "async function sendVerificationCode(to) {\n  const n = Math.floor(Math.random() * 1e6);\n  await mail(to, n);\n}\n"),
            ("a.ts", "function verifyEmailToken(user) {\n  user.code = Math.random().toString(36);\n}\n"),
            ("a.ts", "function resetPasswordTimeout(u) {\n  u.pw = Math.random().toString(36);\n}\n"),
            ("a.py", "def check_otp(user):\n    user.pin = random.randint(1000, 9999)\n"),
            ("a.ts", "function generateToken() {\n  const out = [];\n  for (let i = 0; i < 32; i++) {\n    out.push(TABLE[Math.floor(Math.random() * TABLE.length)]);\n  }\n  return out.join('');\n}\n"),
        ],
    );
    assert_defects(
        SEVERITY_HIGH,
        &[(
            "a.ts",
            "function refreshAccessToken() {\n  return Math.random().toString(36);\n}\n",
        )],
    );
}

#[test]
fn a_word_picked_at_random_is_a_weak_password() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            (
                "a.ts",
                "const password = words[Math.floor(Math.random() * words.length)];\n",
            ),
            ("a.py", "password = random.choice(WORDS)\n"),
            ("a.py", "secret = random.choice(NAMES)\n"),
        ],
    );
}

#[test]
fn a_name_that_ends_like_a_measure_does_not_make_a_random_text_one() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "const minPassword = Math.random().toString(36);\n"),
            (
                "a.ts",
                "const apiKeyTokenTime = Math.random().toString(36);\n",
            ),
        ],
    );
}

#[test]
fn a_time_that_may_become_the_token_is_never_called_correct() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "function createResetToken(email) {\n  const t = Date.now();\n  return encrypt(email, t);\n}\n"),
            ("a.ts", "const resetToken = encrypt(Date.now());\n"),
        ],
    );
    assert_open(&[
        ("a.ts", "const token = await exchangeToken(Date.now());\n"),
        ("a.ts", "touchToken(Date.now());\n"),
        (
            "a.ts",
            "const tokenCount = Math.floor(Math.random() * 100);\n",
        ),
        ("a.ts", "const nonce = Date.now();\n"),
    ]);
}

#[test]
fn a_secure_part_that_is_too_small_does_not_help() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            (
                "a.ts",
                "const resetToken = `${Date.now()}-${crypto.randomBytes(2).toString('hex')}`;\n",
            ),
            (
                "a.ts",
                "const resetToken = Date.now().toString() + crypto.randomInt(10);\n",
            ),
            (
                "a.py",
                "reset_token = str(time.time()) + secrets.token_hex(2)\n",
            ),
            (
                "a.py",
                "reset_token = str(time.time()) + secrets.choice('ab')\n",
            ),
            (
                "a.ts",
                "const resetToken = Date.now().toString() + crypto.randomBytes(16).length;\n",
            ),
        ],
    );
}

#[test]
fn a_harmless_call_on_the_line_does_not_hide_the_weak_one() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "const a = Math.random(), resetToken = Math.random().toString(36);\n"),
            ("a.ts", "if (Date.now() > last) resetToken = Math.random().toString(36);\n"),
            ("a.py", "random = secrets.SystemRandom()\nrandom = Random()\nreset_token = random.choice(alphabet)\n"),
        ],
    );
}

#[test]
fn an_arrow_and_a_shift_are_no_comparison() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            (
                "a.ts",
                "const makeResetToken = () => Date.now().toString(36);\n",
            ),
            (
                "a.ts",
                "const resetToken = pick(() => Math.random().toString(36));\n",
            ),
            ("a.ts", "const resetToken = Math.random() >>> 0;\n"),
            ("a.ts", "const resetToken = Date.now() >> 2;\n"),
            ("a.ts", "const resetToken = 1 << Date.now();\n"),
        ],
    );
}

#[test]
fn a_date_or_a_delay_that_is_also_the_token_is_a_defect() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "function createToken() {\n  const tokenTime = Date.now();\n  return tokenTime.toString(36);\n}\n"),
            ("a.ts", "function createToken() {\n  const createdAt = Date.now();\n  return createdAt;\n}\n"),
            ("a.ts", "function createToken() {\n  const wait = Math.random();\n  sleep(wait);\n  return wait;\n}\n"),
        ],
    );
    let content = "setTimeout(setResetToken, 0, Math.random().toString(36));\n";
    for row in rows("a.ts", content) {
        assert!(!row.message.contains("calls this correct"), "{content}");
    }
}

#[test]
fn a_secure_value_beside_the_weak_one_does_not_help() {
    for (path, content) in [
        (
            "a.ts",
            "saveResetCode(crypto.randomUUID(), Math.random().toString(36));\n",
        ),
        (
            "a.ts",
            "const resetCode = build(crypto.randomUUID(), Date.now().toString());\n",
        ),
    ] {
        let v = rows(path, content);
        assert_eq!(v.len(), 1, "{content}");
        assert_eq!(
            v[0].grade,
            ViolationGrade::Defect,
            "{content}\n{}",
            v[0].message
        );
    }
}

#[test]
fn a_comparison_or_a_date_beside_the_token_does_not_hide_it() {
    assert_defects(
        SEVERITY_MEDIUM,
        &[
            ("a.ts", "const resetToken = Math.random() < 0.5 ? 'a' : 'b' + Math.random().toString(36);\n"),
            ("a.ts", "const resetToken = cached ? cached : Math.random().toString(36);\n"),
            ("a.ts", "const resetToken = secure ? randomUUID() : Math.random().toString(36);\n"),
        ],
    );
    let content = "const resetTokenAt = Date.now(), resetToken = resetTokenAt;\n";
    let v = rows("a.ts", content);
    assert_eq!(v.len(), 1, "{content}");
    assert!(!v[0].message.contains("calls this correct"), "{content}");
}
