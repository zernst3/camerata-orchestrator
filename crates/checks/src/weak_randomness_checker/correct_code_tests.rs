//! What the rule text calls correct or leaves open is held, and a credential from a weak source
//! is still a defect.

use super::*;

fn rows(path: &str, content: &str) -> Vec<ArchViolation> {
    let files = vec![(path.to_string(), content.to_string())];
    WeakTokenRandomnessChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn assert_all(grade: ViolationGrade, samples: &[(&str, &str)]) {
    for (path, content) in samples {
        let got: Vec<_> = rows(path, content).into_iter().map(|v| v.grade).collect();
        assert_eq!(got, vec![grade], "{path}:\n{content}");
    }
}

/// Each sample is one held row that says why the rule text calls it correct.
fn assert_called_correct(why: &str, samples: &[(&str, &str)]) {
    assert_all(ViolationGrade::Review, samples);
    for (path, content) in samples {
        let message = &rows(path, content)[0].message;
        let said = format!("The rule text calls this correct because {why}");
        assert!(message.contains(&said), "{content}\n{message}");
    }
}

#[test]
fn a_time_that_is_compared_or_kept_as_a_date_is_held_as_correct() {
    assert_called_correct(
        "the time is only",
        &[
            ("a.ts", "const tokenExpiresAt = Date.now() + 3600 * 1000;\n"),
            ("a.ts", "await db.user.update({ resetPasswordExpires: Date.now() + 3600000 });\n"),
            ("a.ts", "function isTokenExpired(t) {\n  return t.exp * 1000 < Date.now();\n}\n"),
            ("a.ts", "function verifySession(s) {\n  if (Date.now() > s.expiresAt) throw new Error('expired');\n}\n"),
            ("a.ts", "function createSession(user) {\n  return { id: crypto.randomUUID(), createdAt: Date.now() };\n}\n"),
            ("a.ts", "const token = cached.exp > Date.now() ? cached.token : await login();\n"),
        ],
    );
}

#[test]
fn a_random_number_that_is_a_delay_or_compared_is_held_as_correct() {
    assert_called_correct(
        "the random number is only",
        &[
            ("a.ts", "async function refreshToken() {\n  await sleep(Math.random() * 1000);\n}\n"),
            ("a.ts", "const refreshToken = Math.random() < 0.5 ? await renew() : current;\n"),
            ("a.ts", "async function fetchToken() {\n  const wait = base + Math.random() * 100;\n  await sleep(wait);\n}\n"),
        ],
    );
}

#[test]
fn a_secure_source_is_held_as_correct() {
    assert_called_correct(
        "the value comes from a cryptographically secure source",
        &[
            ("a.rb", "reset_code = SecureRandom.rand(100000..999999)\n"),
            ("a.py", "import secrets\nrandom = secrets.SystemRandom()\ntoken = random.choice(alphabet)\n"),
            ("a.ts", "const token = `${Date.now()}-${crypto.randomBytes(16).toString('hex')}`;\n"),
            ("a.py", "token = str(time.time()) + secrets.token_hex(16)\n"),
        ],
    );
}

#[test]
fn a_value_whose_use_the_code_does_not_show_is_held() {
    assert_all(
        ViolationGrade::Review,
        &[
            (
                "src/analytics.ts",
                "const sessionId = Math.random().toString(36).slice(2);\n",
            ),
            ("a.ts", "const nonce = Math.random().toString(36);\n"),
            ("a.py", "sampled_tokens = random.sample(corpus, 10)\n"),
            ("a.py", "next_token = random.choice(vocabulary)\n"),
            (
                "a.ts",
                "const token = tokens[Math.floor(Math.random() * tokens.length)];\n",
            ),
            ("a.ts", "const token = await loadToken(Date.now());\n"),
        ],
    );
    let v = rows("a.ts", "const sessionId = Math.random().toString(36);\n");
    assert!(v[0].message.contains("opens nothing"), "{}", v[0].message);
    assert!(!v[0].message.contains("credential"), "{}", v[0].message);
}

// A name that speaks of a count or of something that is no credential is no proof, so the place is
// held with an open question and never called correct.
#[test]
fn a_name_that_speaks_of_another_use_leaves_the_place_open() {
    let samples = [
        ("a.py", "def create_token(user):\n    now = time.time()\n    payload = {\"sub\": user.id, \"iat\": now, \"exp\": now + 900}\n    return jwt.encode(payload, KEY)\n"),
        ("a.ts", "async function refreshToken() {\n  console.log(`token refreshed at ${Date.now()}`);\n}\n"),
        ("a.ts", "this.tokens = Math.min(this.cap, this.tokens + (Date.now() - this.last) * this.rate);\n"),
        ("a.ts", "const nonce = Date.now();\n"),
        ("a.ts", "const tokenCount = Math.floor(Math.random() * 100);\n"),
        ("a.ts", "const hotPixel = Math.random();\n"),
        ("a.ts", "const sharedGridOffset = Math.random();\n"),
        ("a.ts", "const accessibilityId = Math.random().toString(36);\n"),
    ];
    assert_all(ViolationGrade::Review, &samples);
    for (path, content) in &samples {
        let message = &rows(path, content)[0].message;
        assert!(
            !message.contains("calls this correct"),
            "{content}\n{message}"
        );
    }
}

#[test]
fn a_credential_from_a_weak_source_is_still_a_defect() {
    assert_all(
        ViolationGrade::Defect,
        &[
            ("a.ts", "const sessionToken = Date.now().toString(36);\n"),
            ("a.ts", "const inviteToken = Date.now();\n"),
            ("a.py", "otp = random.randint(100000, 999999)\n"),
            ("a.py", "token = ''.join(random.choice(pool) for _ in range(32))\n"),
            ("a.ts", "user.resetToken = md5(user.email + Date.now());\n"),
            ("a.ts", "function createResetToken(email) {\n  const t = Date.now();\n  return sha256(email + t);\n}\n"),
            ("a.ts", "function getAuthToken() {\n  return Math.random().toString(36);\n}\n"),
            ("a.ts", "function createToken() {\n  return Date.now();\n}\n"),
        ],
    );
}

// Hostile: a credential from a weak source shaped to look like one of the correct cases.
#[test]
fn a_weak_credential_dressed_as_correct_code_is_still_a_defect() {
    assert_all(
        ViolationGrade::Defect,
        &[
            // The secure source is only one of two ways.
            ("a.ts", "const resetToken = crypto.randomUUID?.() ?? Math.random().toString(36);\n"),
            // It is cut down to nothing, or only named in a string or a comment.
            ("a.ts", "const resetToken = crypto.randomUUID().slice(0, 1) + Date.now();\n"),
            ("a.ts", "const resetToken = 'randomUUID(' + Math.random();\n"),
            ("a.ts", "const resetToken = Math.random().toString(36); // crypto.randomUUID()\n"),
            // A comparison beside the value.
            ("a.ts", "const resetToken = 1 < Date.now() ? 'r' + Date.now().toString(36) : '';\n"),
            // The weak module comes back after the secure binding.
            ("a.py", "random = secrets.SystemRandom()\nimport random\ntoken = random.choice(alphabet)\n"),
            // A secure call beside the weak one on the same line.
            ("a.rb", "salt = SecureRandom.rand(9); reset_token = rand(10**8).to_s\n"),
            ("a.ts", "const salt = crypto.randomBytes(8); const resetToken = Math.random().toString(36);\n"),
            // A secure field beside the weak one in the same object.
            ("a.ts", "const invite = { id: crypto.randomUUID(), token: Math.random().toString(36) };\n"),
            ("a.ts", "const id = crypto.randomUUID(), token = Math.random().toString(36);\n"),
            // The value sleeps first and is then returned as the token.
            ("a.ts", "function createToken() {\n  const wait = Math.random();\n  sleep(wait);\n  return 'tok' + wait;\n}\n"),
        ],
    );
}

// Hostile: a name that claims a measure never silences a value that is made into text.
#[test]
fn a_measure_that_is_made_into_text_is_never_silent() {
    for content in [
        "const tokenTime = Date.now().toString(36);\n",
        "const tokenIndex = Math.random().toString(36);\n",
        "const tokenIndex = Math.random();\nconst shareToken = 'x_' + tokenIndex;\n",
    ] {
        assert_eq!(rows("a.ts", content).len(), 1, "{content}");
    }
}
