//! What the checker reported from the start: credentials made from a weak source, and the uses
//! of randomness that open nothing.

use super::*;
use crate::arch_checker::SEVERITY_MEDIUM;

fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
    RepoView {
        spec: "test/repo",
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    }
}

fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn rule_hits(vs: &[ArchViolation]) -> Vec<&ArchViolation> {
    vs.iter()
        .filter(|v| v.rule_id == RULE_WEAK_TOKEN_RANDOMNESS)
        .collect()
}

// ── positives ───────────────────────────────────────────────────────────

#[test]
fn flags_math_random_share_token_as_high() {
    let f = files(vec![(
        "src/links/shareLink.ts",
        "export function createShareToken(): string {\n  const shareToken = Math.random().toString(36).slice(2);\n  return shareToken;\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert_eq!(vs[0].line, 2);
    assert_eq!(vs[0].object.as_deref(), Some("shareToken"));
}

#[test]
fn flags_math_random_access_token_as_high() {
    let f = files(vec![(
        "src/auth/access.ts",
        "const accessToken = Math.random().toString(36);\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

#[test]
fn flags_math_random_reset_code_as_medium() {
    let f = files(vec![(
        "src/auth/reset.ts",
        "const resetCode = Math.random().toString().slice(2, 8);\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(
        vs[0].severity, SEVERITY_MEDIUM,
        "a reset code alone isn't an unauth access grant: {vs:#?}"
    );
}

#[test]
fn flags_python_random_random_password_as_medium() {
    let f = files(vec![(
        "app/accounts.py",
        "temp_password = random.random()\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_MEDIUM);
}

#[test]
fn flags_python_secret_via_random_choice() {
    let f = files(vec![(
        "app/tokens.py",
        "api_secret = random.choice(string.ascii_letters)\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn flags_via_enclosing_function_name_when_no_local_assignment() {
    // No same-line assignment target and no wrapping call — the ONLY context is the
    // enclosing function's name declared several lines above.
    let f = files(vec![(
        "app/tokens.py",
        "def generate_share_token():\n    value = 0\n    # build it up\n    return random.random()\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(
        vs[0].severity, SEVERITY_HIGH,
        "share + token in the function name: {vs:#?}"
    );
}

#[test]
fn flags_via_enclosing_call_name_when_passed_as_an_argument() {
    let f = files(vec![(
        "src/lib.ts",
        "storeApiKey(Math.random().toString(36));\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn rand_call_is_boundary_checked_not_a_substring_match() {
    // `errand(` and `grandTotal(` both contain the literal bytes "rand(" — must NOT fire.
    let f = files(vec![
        ("a.go", "errand(shareToken)\n"),
        ("b.go", "grandTotal(shareToken)\n"),
    ]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn rand_call_alone_fires_when_word_bounded() {
    let f = files(vec![("a.rb", "share_token = rand(36**16).to_s(36)\n")]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

// ── safe twins: correct CSPRNG usage ───────────────────────────────────────

#[test]
fn crypto_random_uuid_for_a_token_is_never_flagged() {
    let f = files(vec![(
        "src/links/shareLink.ts",
        "const shareToken = crypto.randomUUID();\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn crypto_get_random_values_for_a_token_is_never_flagged() {
    let f = files(vec![(
        "src/links/shareLink.ts",
        "crypto.getRandomValues(shareTokenBuffer);\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn python_secrets_token_urlsafe_is_never_flagged() {
    let f = files(vec![(
        "app/tokens.py",
        "reset_code = secrets.token_urlsafe(16)\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

// ── safe twins: non-security use of a fast PRNG ────────────────────────────

#[test]
fn math_random_for_ui_jitter_is_never_flagged() {
    let f = files(vec![(
        "src/ui/toast.ts",
        "const jitterMs = Math.random() * 150;\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn math_random_for_animation_delay_is_never_flagged() {
    let f = files(vec![(
        "src/ui/confetti.tsx",
        "function nextAnimationDelayMs() {\n  return Math.random() * 400;\n}\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn math_random_for_array_shuffle_is_never_flagged() {
    let f = files(vec![(
        "src/lib/shuffle.ts",
        "function shuffleDisplayOrder(items) {\n  const j = Math.floor(Math.random() * items.length);\n  return j;\n}\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn math_random_for_sampling_is_never_flagged() {
    let f = files(vec![(
        "src/analytics/sample.ts",
        "const sampleRate = Math.random();\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn python_random_for_test_fixture_data_is_never_flagged() {
    let f = files(vec![(
        "tests/factories.py",
        "mock_color = random.choice(['red', 'green', 'blue'])\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn discriminator_suppresses_a_weak_keyword_collision() {
    // "session" is a WEAK keyword, but "jitter" in the same identifier marks this as UI
    // timing, not an actual session identifier — must be suppressed (prefer the false
    // negative over flagging every session-scoped animation helper).
    let f = files(vec![(
        "src/ui/presence.ts",
        "const sessionJitterMs = Math.random() * 50;\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn strong_keyword_is_never_suppressed_by_a_discriminator() {
    // Contrast the case above: "secret" is STRONG — even an odd co-occurring word must not
    // suppress it, because there's no safe reading of "the secret is just decorative."
    let f = files(vec![(
        "src/ui/theme.ts",
        "const secretColorSeed = Math.random();\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

// ── scoping / hygiene ───────────────────────────────────────────────────

#[test]
fn non_matching_extension_is_not_scoped_in() {
    let f = files(vec![("README.md", "shareToken = Math.random()\n")]);
    assert!(!crate::arch_checker::checker_applies(
        &WeakTokenRandomnessChecker,
        &f
    ));
}

#[test]
fn vendor_and_build_output_paths_are_skipped() {
    let f = files(vec![
        (
            "node_modules/pkg/index.js",
            "const shareToken = Math.random();\n",
        ),
        (
            "apps/ui/dist/bundle.js",
            "const shareToken = Math.random();\n",
        ),
    ]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn ignores_a_line_comment_occurrence() {
    let f = files(vec![(
        "a.ts",
        "// const shareToken = Math.random(); is banned\nconst x = 1;\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn ignores_a_block_comment_occurrence() {
    let f = files(vec![(
        "a.ts",
        "/* const shareToken = Math.random(); */\nconst x = 1;\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn ignores_a_python_hash_comment_occurrence() {
    let f = files(vec![("app.py", "# share_token = random.random()\nx = 1\n")]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn empty_file_does_not_panic() {
    let f = files(vec![("a.ts", "")]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn unterminated_block_comment_does_not_panic_and_suppresses_rest_of_file() {
    let f = files(vec![(
        "a.ts",
        "/* unterminated\nconst shareToken = Math.random();\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn non_ascii_content_does_not_panic() {
    let f = files(vec![(
        "a.ts",
        "// 日本語のコメント\nconst shareToken = crypto.randomUUID();\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

// ── widened entropy sources: non-PRNG, low-entropy value builders ─────────

#[test]
fn flags_date_now_based_access_id_as_high() {
    let f = files(vec![(
        "src/links/access.ts",
        "const accessId = Date.now().toString(36);\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

#[test]
fn flags_new_date_get_time_based_reset_code() {
    let f = files(vec![(
        "src/auth/reset.ts",
        "const resetCode = new Date().getTime().toString().slice(-6);\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_MEDIUM);
}

#[test]
fn flags_performance_now_based_session_token() {
    let f = files(vec![(
        "src/ui/session.ts",
        "const sessionToken = performance.now().toString(36);\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn flags_python_time_time_based_api_secret() {
    let f = files(vec![("app/tokens.py", "api_secret = str(time.time())\n")]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn python_datetime_time_constructor_is_not_confused_with_time_time() {
    // `datetime.time(10, 30)` builds a time-of-day object — it contains the literal bytes
    // "time.time(" but must NOT be treated as the entropy-source needle: the identifier
    // boundary check (char before the match can't be an identifier char) rejects it because
    // the preceding char is the "e" of "datetime".
    let f = files(vec![(
        "app/scheduling.py",
        "share_token = datetime.time(10, 30)\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn flags_os_getpid_based_share_link() {
    let f = files(vec![(
        "src/links/pid_link.py",
        "share_link_id = str(os.getpid())\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(
        vs[0].severity, SEVERITY_HIGH,
        "share + link/id credential shape: {vs:#?}"
    );
}

#[test]
fn flags_math_random_to_string_36_share_link_idiom() {
    // The exact idiom named in the design spec: `Math.random().toString(36)` feeding a
    // share-link value (as opposed to the existing coverage of the same idiom feeding a
    // "...Token"-named identifier) — exercises the "link" branch of the credential-name
    // check, not just "token".
    let f = files(vec![(
        "src/links/shareLink.ts",
        "const shareLink = Math.random().toString(36).slice(2);\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert_eq!(vs[0].object.as_deref(), Some("shareLink"));
}

// ── widened taint window: intermediate variable feeding a token a few lines later ──

#[test]
fn flags_weak_prng_via_intermediate_variable_assigned_to_a_token_later_same_function() {
    // Neither the PRNG line's own assignment target ("raw") nor the enclosing function name
    // ("nextId") names a credential — the ONLY way to catch this is following `raw` forward
    // to the line that folds it into `shareToken` a couple of lines down, still inside the
    // same function. A sibling function in the SAME file reuses "raw" for a benign
    // jitter/backoff value and must NOT fire — proving the widened taint window still
    // discriminates.
    let f = files(vec![(
        "src/links/id.ts",
        "function nextId(): string {\n  const raw = Math.random();\n  // a couple of unrelated lines in between\n  const shareToken = 'tok_' + raw.toString(36);\n  return shareToken;\n}\n\nfunction scheduleBackoff(): number {\n  const raw = Math.random();\n  const sessionJitterMs = raw * 100 + 50;\n  return sessionJitterMs;\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(
        vs[0].line, 2,
        "must attribute to the Math.random() call site"
    );
    assert_eq!(
        vs[0].severity, SEVERITY_HIGH,
        "share+token credential shape reached via the intermediate: {vs:#?}"
    );
    assert_eq!(
        vs[0].object.as_deref(),
        Some("shareToken"),
        "must name the credential the taint actually reached, not the boring intermediate: {vs:#?}"
    );
}

#[test]
fn flags_weak_prng_via_intermediate_variable_passed_as_a_call_argument_later() {
    // Same one-hop taint, but the intermediate is consumed as a CALL ARGUMENT rather than an
    // assignment RHS (`buildAccessToken(raw)` instead of `const x = ...raw...`).
    let f = files(vec![(
        "src/links/id.ts",
        "function nextValue(): string {\n  const raw = Math.random();\n  return buildAccessToken(raw);\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].line, 2);
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert_eq!(vs[0].object.as_deref(), Some("buildAccessToken"));
}

#[test]
fn intermediate_variable_taint_does_not_cross_into_a_later_sibling_function() {
    // `raw` in `otherHelper` is unrelated to the `raw` declared (and never consumed) inside
    // `unrelatedNoise` — the scan must stop at the new `function` declaration rather than
    // reading forward across the function boundary.
    let f = files(vec![(
        "src/links/id.ts",
        "function unrelatedNoise(): number {\n  const raw = Math.random();\n  return raw;\n}\n\nfunction otherHelper(): string {\n  const shareToken = 'tok_' + raw;\n  return shareToken;\n}\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

// ── discrimination preserved: CSPRNG safe twin alongside a positive, one module ────

#[test]
fn crypto_random_bytes_and_secrets_token_hex_twins_do_not_suppress_the_real_positive() {
    let f = files(vec![(
        "src/links/mixed.ts",
        "export function createShareToken(): string {\n  const shareToken = Math.random().toString(36).slice(2);\n  return shareToken;\n}\n\nexport function createShareTokenSecure(): string {\n  return crypto.randomBytes(32).toString('hex');\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].line, 2);
}

#[test]
fn python_secrets_token_hex_twin_alongside_a_weak_prng_password() {
    let f = files(vec![(
        "app/accounts.py",
        "def make_temp_password():\n    return random.random()\n\n\ndef make_api_token():\n    return secrets.token_hex(32)\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

// ── loop-accumulate shape: PRNG value built character-by-character ────────

#[test]
fn flags_loop_accumulated_share_token_via_compound_assign_and_fn_name() {
    // The shape from the design doc: a token built via `token += randomChar()` inside a
    // `for` loop, where BOTH the compound-assignment target (`token`) and the enclosing
    // function name (`generateShareToken`) independently reveal the credential — exercises
    // the fixed `+=` handling in `assignment_target`.
    let f = files(vec![(
        "src/links/shareLink.ts",
        "function generateShareToken() {\n  let token = '';\n  for (let i = 0; i < 32; i++) {\n    token += CHARS[Math.floor(Math.random() * CHARS.length)];\n  }\n  return token;\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH, "{vs:#?}");
    assert_eq!(
        vs[0].line, 4,
        "must attribute to the Math.random() call site: {vs:#?}"
    );
}

#[test]
fn flags_loop_accumulated_token_via_enclosing_fn_name_only_export_declaration() {
    // Here the LOCAL accumulator is a generic `result` — no security keyword at all. The
    // ONLY signal is the enclosing function's name, declared with `export function `, which
    // `declaration_name` did not previously recognize (it only matched a bare `function `
    // prefix), so an exported token generator with a generic local would have been missed
    // even after the `+=` fix.
    let f = files(vec![(
        "src/links/apiKey.ts",
        "export function generateApiKey() {\n  let result = '';\n  for (let i = 0; i < 16; i++) {\n    result += CHARS[Math.floor(Math.random() * CHARS.length)];\n  }\n  return result;\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn flags_loop_accumulated_token_via_compound_assign_with_generic_fn_name() {
    // The mirror image of the two tests above: the enclosing function name (`build`) carries
    // NO security keyword, so the compound-assignment target (`token`) is the only signal —
    // proving the `+=` fix alone (independent of enclosing-function-name recognition) closes
    // the gap.
    let f = files(vec![(
        "src/links/build.ts",
        "function build() {\n  let token = '';\n  for (let i = 0; i < 32; i++) {\n    token += CHARS[Math.floor(Math.random() * CHARS.length)];\n  }\n  return token;\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn loop_accumulated_csprng_twin_does_not_suppress_the_real_loop_accumulate_positive() {
    // Same module, same loop-accumulate shape: one function builds its token character-by-
    // character from `Math.random()` (must fire), the sibling builds it from
    // `crypto.randomBytes` (must NOT fire) — proving the widened accumulation handling still
    // discriminates CSPRNG usage rather than keying off "a loop that builds a string."
    let f = files(vec![(
        "src/links/mixed.ts",
        "function generateShareToken() {\n  let token = '';\n  for (let i = 0; i < 32; i++) {\n    token += CHARS[Math.floor(Math.random() * CHARS.length)];\n  }\n  return token;\n}\n\nfunction generateShareTokenSecure() {\n  let token = '';\n  const bytes = crypto.randomBytes(32);\n  for (let i = 0; i < bytes.length; i++) {\n    token += CHARS[bytes[i] % CHARS.length];\n  }\n  return token;\n}\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].line, 4, "{vs:#?}");
}

#[test]
fn benign_loop_accumulated_shuffle_string_is_never_flagged() {
    // Same accumulation shape (`+=` inside a `for` loop fed by `Math.random()`), but neither
    // the local (`label`) nor the enclosing function name (`shuffleDisplayLabel`) carries any
    // security keyword — must stay silent despite the widened `+=` handling.
    let f = files(vec![(
        "src/ui/shuffleLabel.ts",
        "function shuffleDisplayLabel() {\n  let label = '';\n  for (let i = 0; i < 8; i++) {\n    label += CHARS[Math.floor(Math.random() * CHARS.length)];\n  }\n  return label;\n}\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn benign_loop_accumulated_session_jitter_with_compound_assign_is_never_flagged() {
    // `sessionJitterMs` carries a WEAK keyword (`session`) co-occurring with a
    // DISCRIMINATOR_KEYWORDS hit (`jitter`) on the SAME identifier, now reached via `+=`
    // instead of `=` — must still suppress, mirroring
    // `discriminator_suppresses_a_weak_keyword_collision` but for the loop-accumulate shape.
    let f = files(vec![(
        "src/ui/backoff.ts",
        "function nextBackoffSchedule() {\n  let sessionJitterMs = 0;\n  for (let i = 0; i < 5; i++) {\n    sessionJitterMs += Math.random() * 50;\n  }\n  return sessionJitterMs;\n}\n",
    )]);
    assert!(rule_hits(&WeakTokenRandomnessChecker.check(&view(&f))).is_empty());
}

#[test]
fn arrow_function_const_declaration_enclosing_name_is_recognized() {
    // `const generateShareToken = () => { ... }` is the other extremely common JS/TS
    // declaration idiom alongside `function NAME()` / `export function NAME()` — confirms
    // the existing const-arrow branch of `declaration_name` already covers the
    // loop-accumulate shape too (no local security keyword; function name is the only
    // signal).
    let f = files(vec![(
        "src/links/build.ts",
        "const generateShareToken = () => {\n  let result = '';\n  for (let i = 0; i < 32; i++) {\n    result += CHARS[Math.floor(Math.random() * CHARS.length)];\n  }\n  return result;\n};\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

// ── mutation-gap tests (the master sequence plan section 2b) ────────

/// The scan gates each checker on its interest globs: if they stopped matching, the checker
/// would silently never run on any repo.
#[test]
fn the_checker_applies_to_every_language_it_reads() {
    for path in [
        "a.ts", "a.tsx", "a.js", "a.jsx", "a.py", "a.go", "a.rb", "a.java", "a.cs",
    ] {
        let f = files(vec![(path, "x\n")]);
        assert!(
            crate::arch_checker::checker_applies(&WeakTokenRandomnessChecker, &f),
            "{path}"
        );
    }
    let f = files(vec![("a.md", "x\n")]);
    assert!(!crate::arch_checker::checker_applies(
        &WeakTokenRandomnessChecker,
        &f
    ));
}

#[test]
fn a_credential_named_sibling_field_does_not_taint_an_unrelated_random_value() {
    // The random value is `widgetIndex`'s; `sessionToken: raw` on the same line is not its
    // consumer. Forward taint only follows LATER lines.
    let f = files(vec![(
        "src/ui/widget.ts",
        "const o = { sessionToken: raw, widgetIndex: Math.random() };\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    assert!(rule_hits(&hits).is_empty(), "{hits:#?}");
}

#[test]
fn a_later_standalone_use_is_found_past_a_longer_identifier_that_contains_the_name() {
    let f = files(vec![(
        "src/links/build.ts",
        "const raw = Math.random();\nconst rawId = 1, shareToken = 'x_' + raw;\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].object.as_deref(), Some("shareToken"));
}

#[test]
fn the_earliest_entropy_source_on_a_line_is_the_one_reported() {
    let f = files(vec![(
        "src/auth/token.ts",
        "const sessionToken = Math.random().toString(36) + Date.now();\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(vs[0].message.contains("`Math.random`"), "{}", vs[0].message);
    assert!(!vs[0].message.contains("`Date.now`"), "{}", vs[0].message);
}

#[test]
fn a_line_that_starts_with_an_equals_sign_does_not_panic_or_flag() {
    let f = files(vec![("a.js", "const token\n=Math.random();\n")]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    assert!(rule_hits(&hits).is_empty(), "{hits:#?}");
}

#[test]
fn a_path_separator_before_the_call_does_not_hide_the_assignment_target() {
    let f = files(vec![("a.rb", "reset_token = Kernel::rand(1000)\n")]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].object.as_deref(), Some("reset_token"));
}

#[test]
fn code_after_a_block_comment_that_ends_in_slashes_is_still_scanned() {
    // The comment is `/* a//*/`: its last two characters before `*/` are `//`, which must not
    // be re-read as a line comment that swallows the code after it.
    let f = files(vec![(
        "a.js",
        "/* a//*/ const sessionToken = Math.random();\n",
    )]);
    let hits = WeakTokenRandomnessChecker.check(&view(&f));
    assert_eq!(rule_hits(&hits).len(), 1, "{hits:#?}");
}
