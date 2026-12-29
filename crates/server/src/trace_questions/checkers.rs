//! What the names of a call say: a check, a signature, a login or none of them. And which checks of
//! packages are known, because their code is not in the repositories.

use std::sync::OnceLock;

use regex::Regex;

/// Calls that look at a value and may refuse it.
const CHECKS: &str = r"(?x)
  (?i:valid|check|verif|assert|ensure|sanit|allow|escape|guard|refine|coerce|match|schema)\w*
  | (?:^|\.)(?:is|has|must|safe)_?[A-Z]\w* | (?:^|\.)(?:is|must)_\w+
  | (?i:parse|safeParse|parseAsync|safeParseAsync|parseInt|parseFloat|Number|int|float|UUID)$
  | \.(?:test|includes|startsWith|endsWith|startswith|endswith|has|full_?match|equals)$ | ^(?:basename|includes)$";
/// Calls named like one of those that look at nothing: they read a text, or make something.
const NO_CHECKS: &str = r"(?x)(?i:(?:^|\.)(?:JSON|Date|URL|url|qs|querystring|path|cookies?|yaml|csv|dayjs|marked)\.parse\w*$
  |body_?parser|checkout|allowed_?origins)|(?:^|\.)(?:create|generate|get|make|build|new|load|fetch|set|log)(?:[A-Z_]\w*)?$";
/// Calls that say who is there. A token does no more: what else the request holds is open.
const LOGINS: &str = r"(?i)user|session|auth|log_?in|logged|signed_?in|admin|role|permission|member|account|tenant|jwt|jose|id_?token|access_?token|bearer|claims|passport";
const SIGNATURES: &str = r"(?i)signature|hmac|constructEvent|webhook|timingSafeEqual|compare_digest|secret|api_?key|svix|signing";
/// Calls that give or make a signature and compare nothing.
const MAKES: &str = r"(?:^|\.)(?:create|generate|get|make|build|new|load|fetch|set|log|sign|issue|read)(?:[A-Z_]\w*)?$|(?i:(?:^|[._])(?:hmac|sha\d*)|(?:^|\.)digest)$";
/// Calls of packages that throw for a wrong signature.
const THROWS: &str = r"(?i)(?:^|\.)constructEvent(?:Async)?$|(?:webhooks?|svix|wh)\.verify$";

fn is_like(cell: &'static OnceLock<Option<Regex>>, look: &str, text: &str) -> bool {
    let look = cell.get_or_init(|| Regex::new(look).ok()).as_ref();
    look.is_some_and(|look| look.is_match(text))
}

/// Whether a call by these names looks at a value and may refuse it.
pub(super) fn is_a_check(chain: &str) -> bool {
    static CHECK: OnceLock<Option<Regex>> = OnceLock::new();
    static NONE: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&CHECK, CHECKS, chain) && !is_like(&NONE, NO_CHECKS, chain) && !is_a_login(chain)
}

pub(super) fn is_a_login(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, LOGINS, chain)
}

pub(super) fn names_a_signature(text: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, SIGNATURES, text)
}

/// Whether a call by these names compares a signature or a key.
pub(super) fn is_a_signature(chain: &str) -> bool {
    static MADE: OnceLock<Option<Regex>> = OnceLock::new();
    names_a_signature(chain) && !is_like(&MADE, MAKES, chain) && !is_a_login(chain)
}

pub(super) fn reads_a_text(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, NO_CHECKS, chain)
}

/// Checks of packages and of the language, and calls whose object is looked at by itself.
const PACKAGES: &str = r"(?x)
  \.(?:test|match|search|matches|full_?match|includes|include\?|contains|has|startsWith|startswith|equals)$
  | (?:^|\.)(?:is|validate|is_valid)_?(?i:uuid|guid|email|url|int|integer|safeInteger|numeric|number|finite|decimal
      |ip|ipv4|ipv6|iso\w*|alpha\w*|hexadecimal|hex|mongoId|objectId|validObjectId|slug|cuid|ulid)$
  | ^(?:uuid|ObjectId|mongoose|Uuid)\.(?:validate|isValid\w*)$ | ^validator\.is(?:In|Whitelisted)$";
/// Calls of packages that compare a signature or a key.
const COMPARES: &str = r"(?i)timing_?safe_?equal|compare_digest|hash_equals|secure_compare|fixedTimeEquals|MessageDigest\.isEqual|hmac\.Equal|constructEvent(?:Async)?$|(?:webhooks?|svix|wh|receiver)\.verify$|subtle\.verify$";

/// Whether the code of a check is known without its definition.
pub(super) fn is_of_a_package(chain: &str, is_signature: bool) -> bool {
    static CHECK: OnceLock<Option<Regex>> = OnceLock::new();
    static SIGN: OnceLock<Option<Regex>> = OnceLock::new();
    if is_signature {
        is_like(&SIGN, COMPARES, chain)
    } else {
        is_like(&CHECK, PACKAGES, chain)
    }
}

/// Whether a call of a package throws for a wrong signature.
pub(super) fn throws_for_a_signature(chain: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    is_like(&FIND, THROWS, chain)
}

/// Whether the code of a function compares a signature or a key with one that it makes or knows.
pub(super) fn compares(code: &str) -> bool {
    static SAFE: OnceLock<Option<Regex>> = OnceLock::new();
    static PLAIN: OnceLock<Option<Regex>> = OnceLock::new();
    static MAKES: OnceLock<Option<Regex>> = OnceLock::new();
    let safe = r"(?i)timing_?safe_?equal|compare_digest|hash_equals|secure_compare|fixedTimeEquals|isEqual\(|constructEvent|hmac\.Equal|\.verify\(";
    // Not with a text, a number or nothing: `signature !== ''`.
    let plain = r"[!=]==?\s*(?:[A-Za-z_$][\w$]*\.)*[A-Za-z_$][\w$]*";
    let nothing = r"[!=]==?\s*(?:null|undefined|None|true|false)\b";
    let code = Regex::new(nothing).map_or_else(|_| code.into(), |look| look.replace_all(code, ""));
    is_like(&SAFE, safe, &code)
        || is_like(&PLAIN, plain, &code)
            && is_like(&MAKES, r"(?i)hmac|digest|sha\d|sign|secret|key", &code)
}

/// Whether the key in the code is one that every browser gets to see.
pub(super) fn is_a_public_key(code: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let look = r"(?i)PUBLIC_|_PUBLIC\b|\bVITE_|\bREACT_APP_|publishable|anon_?key";
    is_like(&FIND, look, code)
}

/// Whether a value may be the message that a signature is made over: the body or the request.
pub(super) fn is_a_message(value: &str) -> bool {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let last = value.rsplit('.').next().unwrap_or(value);
    is_like(
        &FIND,
        r"(?i)raw|body|payload|text|buf|data|message|content",
        last,
    ) || matches!(
        value,
        "req" | "request" | "event" | "ctx" | "context" | "c" | "r"
    )
}

/// Whether a pattern says how the whole of a good value looks.
pub(super) fn is_tight(text: &str, is_whole: bool) -> bool {
    let is_closed = ["$/", "$\"", "$'", "$`", "\\z", "\\Z"]
        .iter()
        .any(|end| text.contains(end));
    let text = text.replace("\\.", "");
    (is_whole || text.contains('^') && is_closed)
        && ![".*", ".+", "\\S*", "\\S+"]
            .iter()
            .any(|any| text.contains(any))
}

#[cfg(test)]
mod tests {
    use super::{is_a_check, is_a_signature};

    #[test]
    fn a_check_looks_at_a_value_and_a_login_does_not() {
        for call in [
            "pathSchema.parse",
            "isOwnPath",
            "path.includes",
            "schema.safeParse",
            "Number",
            "validate",
            "is_own_path",
        ] {
            assert!(is_a_check(call), "{call}");
        }
        for call in [
            "requireUser",
            "getUser",
            "inngest.send",
            "JSON.parse",
            "auth",
            "checkSession",
            "jwt.verify",
            "verifyIdToken",
            "getSchema",
            "log",
        ] {
            assert!(!is_a_check(call), "{call}");
        }
    }

    #[test]
    fn a_signature_is_compared_and_not_made() {
        for call in [
            "verifySignature",
            "stripe.webhooks.constructEvent",
            "timingSafeEqual",
            "hmac.compare_digest",
        ] {
            assert!(is_a_signature(call), "{call}");
        }
        for call in [
            "getUser",
            "createSignedUrl",
            "generateToken",
            "createHmac",
            "getSecret",
            "jwt.verify",
            "verifyIdToken",
            "log",
        ] {
            assert!(!is_a_signature(call), "{call}");
        }
    }
}
