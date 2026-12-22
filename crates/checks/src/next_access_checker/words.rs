//! The names this check knows: which calls ask who somebody is, which ones refuse, which ones
//! read or change data, and which records are personal or about money.

/// Packages whose job is signing people in. A function imported from one of them answers "who is
/// this", unless [`NOT_A_LOOKUP`] says otherwise.
const AUTH_PACKAGES: &[&str] = &[
    "next-auth",
    "@auth/",
    "@clerk/",
    "better-auth",
    "@auth0/",
    "@workos-inc/",
    "iron-session",
    "jose",
    "jsonwebtoken",
    "lucia",
    "firebase-admin/auth",
    "next-firebase-auth-edge",
    "@kinde-oss/",
    "@descope/",
    "@stackframe/",
    "@propelauth/",
    "@logto/",
    "supertokens-node",
    "@okta/",
    "@aws-amplify/adapter-nextjs",
    "aws-jwt-verify",
];

/// Exports of those packages that say nothing about the person asking.
const NOT_A_LOOKUP: &[&str] = &[
    "signIn",
    "signOut",
    "signUp",
    "handleAuth",
    "SignJWT",
    "sign",
    "toNextJsHandler",
    "nextCookies",
    "createRouteMatcher",
    "PrismaAdapter",
    "DrizzleAdapter",
    "SupabaseAdapter",
];

pub(super) fn is_auth_package(specifier: &str) -> bool {
    AUTH_PACKAGES.iter().any(|p| {
        specifier == p.trim_end_matches('/')
            || specifier.starts_with(p)
                && (p.ends_with('/') || specifier.as_bytes().get(p.len()) == Some(&b'/'))
    })
}

pub(super) fn is_lookup_export(name: &str) -> bool {
    !NOT_A_LOOKUP.contains(&name)
        && !name.starts_with("create")
        && !name.ends_with("Provider")
        && !name.ends_with("Error")
}

/// Exports that refuse by themselves when nobody is signed in.
pub(super) fn refuses_by_itself(path: &[String], args_text: &str) -> bool {
    let last = path.last().map_or("", String::as_str);
    if matches!(
        last,
        "withApiAuthRequired" | "withPageAuthRequired" | "timingSafeEqual" | "constructEvent"
    ) || (last == "protect" && path.iter().any(|p| p.starts_with("auth")))
    {
        return true;
    }
    let squeezed: String = args_text.split_whitespace().collect();
    (last == "getUser"
        && (squeezed.contains("or:'redirect'")
            || squeezed.contains("or:\"redirect\"")
            || squeezed.contains("or:'throw'")))
        || (last == "withAuth" && squeezed.contains("ensureSignedIn:true"))
}

/// Methods that answer "who is this" on whatever object they are called.
pub(super) fn is_lookup_method(path: &[String]) -> bool {
    let [.., on, last] = path else { return false };
    match last.as_str() {
        "getSession"
        | "validateSession"
        | "verifyIdToken"
        | "verifySessionCookie"
        | "jwtVerify"
        | "getClaims"
        | "validateSessionCookie"
        | "getSessionFromCookie" => true,
        "getUser" => on != "admin",
        // A payment that was started here: only who made it has its long random id.
        "retrieve" => {
            on == "paymentIntents" || (on == "sessions" && path.iter().any(|p| p == "checkout"))
        }
        "verify" => matches!(
            on.as_str(),
            "jwt" | "jsonwebtoken" | "jose" | "webhook" | "wh" | "Webhook"
        ),
        _ => false,
    }
}

/// Whether a call throws when the proof is not there, so that going on is the answer.
pub(super) fn throws_unless_proven(path: &[String]) -> bool {
    matches!(
        path.last().map_or("", String::as_str),
        "verify" | "jwtVerify" | "verifyIdToken" | "verifySessionCookie" | "constructEvent"
    )
}

/// The tables a session is looked up in.
pub(super) fn is_about_sessions(table: &str) -> bool {
    words_of(table).iter().any(|w| {
        matches!(
            singular(w).as_str(),
            "session" | "token" | "user" | "account" | "key"
        )
    })
}

/// `SENDER_IP_RANGES`, `isInIpRange` and `allowedIps`: a list of network addresses.
pub(super) fn names_known_addresses(name: &str) -> bool {
    let words = words_of(name);
    let has = |wanted: &[&str]| words.iter().any(|w| wanted.contains(&w.as_str()));
    // `PRIVATE_IP_RANGES` is where the app itself must not call.
    let of_the_app = has(&[
        "private", "local", "internal", "reserved", "blocked", "denied",
    ]);
    has(&["ip", "ips"])
        && !of_the_app
        && has(&[
            "range",
            "ranges",
            "allowed",
            "allowlist",
            "whitelist",
            "trusted",
            "allow",
        ])
}

/// Whether a function is made to stand in front of another one, by its name.
pub(super) fn sounds_like_a_step(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["middleware", "guard", "step", "gate", "protect", "policy"]
        .iter()
        .any(|w| n.contains(w))
        || sounds_like_a_check(name)
}

/// Whether a function's name says that it looks at who is asking. Used only where the function
/// itself cannot be read: a name proves nothing, so the answer is then "not determined".
pub(super) fn sounds_like_a_check(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let subject = [
        "auth",
        "session",
        "user",
        "signedin",
        "loggedin",
        "login",
        "permission",
        "role",
        "admin",
        "access",
        "owner",
        "member",
        "identity",
        "principal",
        "viewer",
        "actor",
    ];
    let verb = [
        "require",
        "assert",
        "ensure",
        "check",
        "verify",
        "validate",
        "enforce",
        "guard",
        "protect",
        "authorize",
        "authenticate",
        "with",
        "can",
        "has",
        "is",
        "must",
        "current",
        "getcurrent",
        "getsession",
        "getuser",
        "get",
    ];
    n.starts_with("authoriz")
        || n.starts_with("authentic")
        || matches!(n.as_str(), "auth" | "protect" | "guard" | "currentuser")
        || (verb.iter().any(|v| n.starts_with(v))
            && subject
                .iter()
                .any(|s| n.ends_with(s) || n.contains(&format!("{s}or")))
            && !n.starts_with("getuserby"))
}

/// Header names that carry a secret or a signature the code can compare.
pub(super) fn is_credential_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "authorization"
        || n == "cookie"
        || n == "x-api-key"
        || n.ends_with("-signature")
        || n.contains("secret")
        || n.contains("-token")
}

/// What a data call does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Op {
    Read,
    Create,
    Change,
}

pub(super) fn prisma_op(name: &str) -> Option<Op> {
    Some(match name {
        "findMany" | "findFirst" | "findUnique" | "findUniqueOrThrow" | "findFirstOrThrow"
        | "aggregate" | "groupBy" | "count" => Op::Read,
        "create" | "createMany" | "createManyAndReturn" => Op::Create,
        "update" | "updateMany" | "upsert" | "delete" | "deleteMany" => Op::Change,
        _ => return None,
    })
}

pub(super) fn model_op(name: &str) -> Option<Op> {
    Some(match name {
        "find" | "findOne" | "findById" | "countDocuments" | "aggregate" | "distinct"
        | "exists" | "findAll" | "findByPk" | "findAndCountAll" => Op::Read,
        "create" | "insertMany" | "bulkCreate" => Op::Create,
        "updateOne" | "updateMany" | "deleteOne" | "deleteMany" | "findByIdAndUpdate"
        | "findByIdAndDelete" | "findOneAndUpdate" | "findOneAndDelete" | "replaceOne"
        | "destroy" => Op::Change,
        _ => return None,
    })
}

/// The operation named by the calls made on a table: `.insert(...)`, `.set(...)`.
pub(super) fn chain_op(name: &str) -> Option<Op> {
    Some(match name {
        "insert" | "add" | "insertOne" | "insertMany" | "values" | "upload" => Op::Create,
        "update" | "upsert" | "delete" | "set" | "del" | "updateOne" | "updateMany"
        | "deleteOne" | "deleteMany" | "replaceOne" | "bulkWrite" | "remove"
        | "findOneAndUpdate" | "findOneAndDelete" | "move" => Op::Change,
        _ => return None,
    })
}

/// Whether a package reads and writes a database, by the words of its name. Any other package
/// that makes a client asks a service of somebody else.
pub(super) fn is_database_package(specifier: &str) -> bool {
    let s = specifier.to_ascii_lowercase();
    [
        "prisma",
        "drizzle",
        "sql",
        "postgres",
        "mongo",
        "database",
        "supabase",
        "firebase",
        "neon",
        "planetscale",
        "zenstack",
        "knex",
        "kysely",
        "sequelize",
        "typeorm",
        "firestore",
    ]
    .iter()
    .any(|w| s.contains(w))
        || s.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| matches!(w, "db" | "pg" | "orm" | "turso" | "xata"))
}

/// How much is at stake in a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Stake {
    Plain,
    Personal,
    Money,
}

const MONEY: &[&str] = &[
    "invoice",
    "payment",
    "payout",
    "order",
    "transaction",
    "billing",
    "salary",
    "payroll",
    "refund",
    "balance",
    "charge",
    "subscription",
    "bank",
    "expense",
    "ledger",
    "receipt",
    "wallet",
    "iban",
    "payslip",
    "commission",
];
const PERSONAL: &[&str] = &[
    "user",
    "customer",
    "patient",
    "client",
    "employee",
    "member",
    "profile",
    "person",
    "people",
    "contact",
    "lead",
    "address",
    "message",
    "conversation",
    "email",
    "medical",
    "diagnosis",
    "appointment",
    "booking",
    "reservation",
    "candidate",
    "applicant",
    "student",
    "account",
    "document",
    "session",
    "credential",
    "prescription",
    "guest",
    "passport",
    "consent",
];

/// The words of a table name: `orderItems`, `order_items` and `"public.OrderItem"` alike.
fn words_of(table: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut before_lower = false;
    for c in table.chars() {
        if !c.is_ascii_alphanumeric() {
            out.push(String::new());
            before_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && before_lower {
            out.push(String::new());
        }
        before_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        if let Some(w) = out.last_mut() {
            w.push(c.to_ascii_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies") {
        return format!("{stem}y");
    }
    for ending in ["sses", "xes", "ches", "shes"] {
        if word.ends_with(ending) {
            return word[..word.len() - 2].to_string();
        }
    }
    match word.strip_suffix('s') {
        Some(stem) if !stem.ends_with('s') && stem.len() > 2 => stem.to_string(),
        _ => word.to_string(),
    }
}

pub(super) fn stake_of(table: &str) -> Stake {
    let words: Vec<String> = words_of(table).iter().map(|w| singular(w)).collect();
    if lists_kinds(&words) {
        Stake::Plain
    } else if words.iter().any(|w| MONEY.contains(&w.as_str())) {
        Stake::Money
    } else if words.iter().any(|w| PERSONAL.contains(&w.as_str())) {
        Stake::Personal
    } else {
        Stake::Plain
    }
}

/// Lists that every app shows alike: `currency`, `lead_Industry_Type`.
pub(super) fn is_the_same_for_everybody(table: &str) -> bool {
    let words: Vec<String> = words_of(table).iter().map(|w| singular(w)).collect();
    words.last().is_some_and(|w| is_a_list(w)) || lists_kinds(&words)
}

fn is_a_list(word: &str) -> bool {
    matches!(
        word,
        "currency" | "country" | "language" | "locale" | "timezone" | "industry"
    )
}

/// `lead_Industry_Type` holds industries and no lead.
fn lists_kinds(words: &[String]) -> bool {
    matches!(words, [.., list, last] if is_a_list(list) && matches!(last.as_str(), "type" | "code" | "name"))
}

/// Two spellings of one table: `Invoice`, `invoices` and `invoice`.
pub(super) fn table_key(table: &str) -> String {
    words_of(table)
        .iter()
        .map(|w| singular(w))
        .collect::<Vec<_>>()
        .join("_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_recognised_in_every_spelling() {
        for t in [
            "invoices",
            "Invoice",
            "customerInvoices",
            "public.invoice_lines",
        ] {
            assert_eq!(stake_of(t), Stake::Money, "{t}");
        }
        for t in [
            "users",
            "patient_files",
            "Addresses",
            "UserProfile",
            "user_language",
        ] {
            assert_eq!(stake_of(t), Stake::Personal, "{t}");
        }
        for t in [
            "posts",
            "reorderHints",
            "borders",
            "userless",
            "plans",
            "lead_country_codes",
        ] {
            assert_eq!(stake_of(t), Stake::Plain, "{t}");
        }
        assert_eq!(table_key("OrderItems"), table_key("order_item"));
    }

    #[test]
    fn a_name_that_sounds_like_a_check_is_told_from_one_that_does_not() {
        for n in [
            "requireUser",
            "assertAdmin",
            "getCurrentUser",
            "withAuth",
            "isLoggedIn",
            "authorize",
        ] {
            assert!(sounds_like_a_check(n), "{n}");
        }
        for n in [
            "getUserById",
            "formatDate",
            "isWeekend",
            "listInvoices",
            "canvas",
            "issue",
        ] {
            assert!(!sounds_like_a_check(n), "{n}");
        }
    }

    #[test]
    fn a_database_package_is_told_from_the_client_of_a_service() {
        for p in [
            "@prisma/client",
            "drizzle-orm/node-postgres",
            "@acme/db",
            "pg",
            "@libsql/client",
            "@mikro-orm/core",
        ] {
            assert!(is_database_package(p), "{p}");
        }
        for p in ["stripe", "@react-email/form", "resend", "@acme/platform"] {
            assert!(!is_database_package(p), "{p}");
        }
    }

    #[test]
    fn an_auth_package_is_matched_by_its_whole_name() {
        assert!(is_auth_package("next-auth"));
        assert!(is_auth_package("next-auth/jwt"));
        assert!(is_auth_package("@clerk/nextjs/server"));
        assert!(!is_auth_package("jose-tools"));
        assert!(!is_auth_package("next-authors"));
    }
}
