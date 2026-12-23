//! A weak value near a name that speaks of access is a defect unless every use of it in the file
//! is read and harmless. What a name leaves open is no reason to doubt the row.

use super::*;

fn said(path: &str, content: &str) -> String {
    let files = vec![(path.to_string(), content.to_string())];
    let rows = WeakTokenRandomnessChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    let words: Vec<&str> = rows
        .iter()
        .map(|v| {
            if v.grade == ViolationGrade::Defect {
                v.severity
            } else if v.message.contains("calls this correct") {
                "correct"
            } else {
                "open"
            }
        })
        .collect();
    words.join(" ")
}

/// All samples that are not judged as `expected`, so one run shows every one of them.
fn assert_said(expected: &str, samples: &[(&str, &str)]) {
    let wrong: Vec<String> = samples
        .iter()
        .map(|(path, content)| (said(path, content), content))
        .filter(|(got, _)| got != expected)
        .map(|(got, content)| format!("{got}:\n{content}"))
        .collect();
    assert!(wrong.is_empty(), "not {expected}:\n{}", wrong.join("\n"));
}

#[test]
fn a_session_id_a_nonce_or_a_link_id_is_a_credential_wherever_it_is_kept() {
    assert_said(
        "medium",
        &[
            ("a.ts", "export function start() {\n  const sessionId = Math.random().toString(36);\n  return { sessionId };\n}\n"),
            ("a.ts", "const sessionId = Math.random().toString(36);\nawait redis.set(`sess:${sessionId}`, uid);\n"),
            ("a.ts", "const sessionId = Math.random().toString(36);\nlocalStorage.setItem('session', sessionId);\n"),
            ("a.ts", "const sessionId = Math.random().toString(36);\nawait prisma.session.create({ data: { id: sessionId } });\n"),
            ("a.ts", "const nonce = Math.random().toString(36);\nurl.searchParams.set('nonce', nonce);\n"),
            // Relatives.
            ("a.ts", "const linkId = Math.random().toString(36);\nawait db.links.insert({ linkId, owner });\n"),
            ("a.ts", "const nonce = Date.now();\nawait siwe.prepare({ nonce });\n"),
            ("a.ts", "const tokens = users.map(() => Math.random().toString(36));\n"),
            ("a.py", "tokens = random.sample(range(10**8), 5)\n"),
        ],
    );
}

#[test]
fn a_harmless_name_in_a_function_that_hands_out_access_is_no_reason() {
    assert_said(
        "medium",
        &[
            ("a.ts", "function createResetToken(user) {\n  const sample = Math.random().toString(36);\n  user.code = sample;\n}\n"),
            ("a.ts", "function resetPassword(user) {\n  const id = Math.random().toString(36);\n  mail(user, `/reset?t=${id}`);\n}\n"),
            // Relatives.
            ("a.ts", "function createResetToken(user) {\n  const requestId = Math.random().toString(36);\n  mail(user, requestId);\n}\n"),
            ("a.ts", "function createResetToken(user) {\n  const t = Date.now().toString(36);\n  const seal = sign('x');\n  mail(user, t);\n}\n"),
            ("a.ts", "function resetPassword(user) {\n  const t = Date.now();\n  mail(user, `/reset?t=${t}`);\n}\n"),
        ],
    );
}

#[test]
fn a_time_or_a_number_that_goes_into_a_call_may_come_out_as_the_token() {
    assert_said(
        "medium",
        &[
            ("a.ts", "const resetToken = scramble(Date.now());\n"),
            ("a.ts", "saveResetToken(user, Date.now());\n"),
            ("a.ts", "const resetToken = wait(Math.random());\n"),
            (
                "a.ts",
                "const token = tokens[Math.floor(Math.random() * tokens.length)];\n",
            ),
            ("a.py", "next_token = random.choice(vocabulary)\n"),
            ("a.ts", "const resetToken = <any>Math.random();\n"),
            ("a.ts", "const resetToken = keep(Math.random()) > 0;\n"),
        ],
    );
}

#[test]
fn a_date_or_a_number_with_a_use_that_is_not_read_is_no_reason() {
    assert_said(
        "medium",
        &[
            ("a.ts", "const tokenTime = Date.now().toString(36);\n"),
            ("a.ts", "const tokenExpiresAt = Date.now() + 5;\nmail(user, tokenExpiresAt);\n"),
            ("a.ts", "const tokenCount = Math.floor(Math.random() * 1e9);\nmail(user, tokenCount);\n"),
            // Used on a line with a harmless use, far below, or in a function inside.
            ("a.ts", "function createToken() {\n  const now = Date.now();\n  if (now > limit) mail(user, now);\n}\n"),
            ("a.ts", "function createToken() {\n  const now = Date.now();\n  if (now > limit) return;\n  const send = () => {\n    mail(user, now);\n  };\n  send();\n}\n"),
        ],
    );
    // A field of an object leaves the file, whatever a local of the same name does.
    assert_said(
        "medium",
        &[
            ("a.ts", "function createToken() {\n  const now = Date.now();\n  save({ code: now });\n}\nif (code < 10) log();\n"),
            ("a.ts", "function createToken(user) {\n  user.code = Date.now();\n}\nif (code < 10) log();\n"),
            ("a.ts", "const tokenExpiresAt = Date.now()\n  .toString(36);\n"),
        ],
    );
    let far = format!(
        "function createToken() {{\n  const now = Date.now();\n  if (now > limit) return;\n{}  mail(user, now);\n}}\n",
        "  step();\n".repeat(60)
    );
    assert_said("medium", &[("a.ts", &far)]);
}

#[test]
fn a_secure_part_counts_only_as_a_whole() {
    assert_said(
        "medium",
        &[
            (
                "a.ts",
                "const resetToken = Date.now() + crypto.randomUUID().charCodeAt(0);\n",
            ),
            (
                "a.ts",
                "const resetToken = Date.now() + first(crypto.randomUUID());\n",
            ),
            ("a.ts", "const resetToken = Date.now() + nanoid(8);\n"),
            (
                "a.ts",
                "const nanoid = () => 'a';\nconst resetToken = Date.now() + nanoid();\n",
            ),
            (
                "a.ts",
                "const crypto = { randomUUID: () => '1' };\nconst resetToken = Date.now() + crypto.randomUUID();\n",
            ),
            (
                "a.ts",
                "const resetToken = Date.now() + typeof crypto.randomUUID();\n",
            ),
            (
                "a.ts",
                "const resetToken = `${Date.now()}${crypto.randomUUID() ? 1 : 2}`;\n",
            ),
            ("a.ts", "const token = `${Date.now()}-${crypto.randomUUID()}`;\nmail(user, token.slice(0, 13));\n"),
            (
                "a.py",
                "random = Random() or SystemRandom()\nreset_token = random.choice(alphabet)\n",
            ),
        ],
    );
}

#[test]
fn a_place_whose_every_use_is_read_is_held_as_correct() {
    assert_said(
        "correct",
        &[
            ("a.ts", "function verifySession(s) {\n  if (Date.now() - s.createdAt > TTL) throw new Error('expired');\n}\n"),
            ("a.ts", "async function createSession(user) {\n  await save({ id: crypto.randomUUID(), expires: new Date(Date.now() + 864e5) });\n}\n"),
            ("a.py", "def create_token(user):\n    now = time.time()\n    payload = {\"sub\": user.id, \"iat\": now, \"exp\": now + 900}\n    return jwt.encode(payload, KEY)\n"),
            ("a.ts", "function verifyToken(t) {\n  const now = Date.now();\n  if (t.exp < now) throw new Error('expired');\n}\n"),
            ("a.ts", "const tokenExpiresAt = Date.now() + 5;\nsave({ token, tokenExpiresAt });\nif (tokenExpiresAt < limit) renew();\n"),
            ("a.ts", "async function refreshToken() {\n  await new Promise((r) => setTimeout(r, 200 + Math.random() * 100));\n}\n"),
            ("a.ts", "const token = `${Date.now()}-${crypto.randomUUID()}`;\n"),
            ("a.ts", "const token = Date.now() + nanoid();\n"),
        ],
    );
}

#[test]
fn a_measure_that_nothing_else_uses_is_open() {
    assert_said(
        "open",
        &[
            (
                "a.ts",
                "const maxTokens = Math.floor(Math.random() * 100);\n",
            ),
            ("a.ts", "const row = { tokenCount: Math.random() * 100 };\n"),
        ],
    );
}
