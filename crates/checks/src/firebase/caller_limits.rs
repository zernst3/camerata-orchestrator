//! Which parts of a condition surely keep an ordinary signed-in account out. OWNERSHIP and
//! ADMIN-CLAIMS hold a finding only for these. Each names its whole reason: who sets the value that
//! is compared, and that the caller can't. Everything else counts as no limit, because a condition
//! such as `banned == false` or `role in ['user', 'admin']` is one that everybody passes.

use super::grants::{covers, creates, updates, Grant, Site};
use super::rules_model::{Cond, RoleLookup};
use super::rules_parse::Segment;

/// The names of a claim, a mark or a role that only an administrator has.
const ADMIN_WORDS: &[&str] = &[
    "admin",
    "administrator",
    "isadmin",
    "ismoderator",
    "isstaff",
    "issuperadmin",
    "moderator",
    "staff",
    "superadmin",
    "superuser",
];

/// The roles in one document that may change it.
const EDITOR_WORDS: &[&str] = &["admin", "editor", "owner", "writer"];

/// Claims that Firebase sets for every account. The user chooses some of them, such as `name`.
const COMMON_CLAIMS: &[&str] = &[
    "aud",
    "auth_time",
    "email",
    "email_verified",
    "exp",
    "firebase",
    "iat",
    "iss",
    "name",
    "phone_number",
    "picture",
    "sub",
    "user_id",
];

const CLAIMS: &str = "request.auth.token";
const INCOMING: &str = "request.resource.data";
const STORED: &str = "resource.data";

fn is_word(words: &[&str], text: &str) -> bool {
    words.contains(&text.to_ascii_lowercase().replace('_', "").as_str())
}

/// The text of a quoted string without an escape or another quote in it.
fn quoted(text: &str) -> Option<&str> {
    let mark = text.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let inner = text.strip_prefix(mark)?.strip_suffix(mark)?;
    (!inner.is_empty() && !inner.contains(['\'', '"', '\\'])).then_some(inner)
}

fn quoted_list(text: &str) -> Option<Vec<String>> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    inner
        .split(',')
        .map(|item| quoted(item.trim()).map(str::to_string))
        .collect()
}

/// `subject` has to be one of `values`: `s == 'a'`, `s in ['a', 'b']`, `s == true` or `s` alone.
struct Demand<'a> {
    subject: &'a str,
    values: Vec<String>,
}

fn demand(atom: &str) -> Demand<'_> {
    if let Some((subject, right)) = atom.split_once("==") {
        let value = match right {
            "true" | "false" => Some(right),
            _ => quoted(right),
        };
        if let Some(value) = value {
            return Demand {
                subject,
                values: vec![value.to_string()],
            };
        }
    }
    // Without the space after a bracket: `roles[id]in['a']`.
    if let Some((left, _)) = atom.rsplit_once("in[") {
        let list = quoted_list(&atom[left.len() + 2..]);
        if let (Some(values), true) = (list, left.ends_with([' ', ']', ')'])) {
            return Demand {
                subject: left.trim_end(),
                values,
            };
        }
    }
    // `'admin' in <list>`.
    if let Some((value, subject)) = atom.split_once(" in ") {
        if let Some(value) = quoted(value) {
            return Demand {
                subject,
                values: vec![value.to_string()],
            };
        }
    }
    Demand {
        subject: atom,
        values: vec!["true".to_string()],
    }
}

/// The one key that `subject` reads from the map `base`: `base.key`, `base['key']` or
/// `base.get('key', <nothing>)`. A default that means something could stand for the value that is
/// asked for, except where the caller sends the map: a key that is left out gives nothing.
fn key_of<'a>(subject: &'a str, base: &str) -> Option<&'a str> {
    let rest = subject.strip_prefix(base)?;
    if let Some(args) = rest.strip_prefix(".get(").and_then(|r| r.strip_suffix(')')) {
        let (key, default) = args.split_once(',')?;
        let default = default.trim();
        let nothing = ["false", "null", "''", "\"\"", "[]"].contains(&default)
            || (base == INCOMING && quoted(default).is_some());
        return nothing.then(|| quoted(key.trim())).flatten();
    }
    if let Some(key) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return quoted(key);
    }
    rest.strip_prefix('.')
        .filter(|key| !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The demand asks `name` for an admin value, or `name` itself is an admin mark that must be true.
fn asks_for_admin(name: &str, values: &[String]) -> bool {
    match values {
        [only] if only == "true" => is_word(ADMIN_WORDS, name),
        all => all.iter().all(|value| is_word(ADMIN_WORDS, value)),
    }
}

/// `atom` asks for an admin claim, which only a server sets.
fn is_admin_claim(atom: &str) -> bool {
    let Demand { subject, values } = demand(atom);
    key_of(subject, CLAIMS)
        .is_some_and(|name| !COMMON_CLAIMS.contains(&name) && asks_for_admin(name, &values))
}

/// The parts ask for an address that the rules name, and for the proof that the caller owns it.
fn is_verified_address(parts: &[String]) -> bool {
    let named = parts.iter().any(|part| {
        let Demand { subject, values } = demand(part);
        key_of(subject, CLAIMS) == Some("email") && values.iter().all(|v| v.contains('@'))
    });
    let verified = [
        "request.auth.token.email_verified",
        "request.auth.token.email_verified==true",
    ];
    named && parts.iter().any(|part| verified.contains(&part.as_str()))
}

/// The parts of a condition that all have to hold; `None` when it has alternatives or was not read
/// in full, so that no single part is sure to decide.
pub(crate) fn parts(cond: &Cond) -> Option<Vec<String>> {
    if cond.has_disjunction() {
        return None;
    }
    cond.atoms()
}

/// `request.auth.uid` compared with people who are named in the rules.
fn is_fixed_person(atom: &str) -> bool {
    let Demand { subject, values } = demand(atom);
    let is_id = |v: &String| v != "true" && v != "false";
    (subject == "request.auth.uid" && values.iter().all(is_id))
        || atom
            .strip_suffix("==request.auth.uid")
            .is_some_and(|id| quoted(id).is_some())
}

/// Only people whose ids the rules name pass this rule.
pub(crate) fn by_fixed_people(site: &Site<'_>) -> bool {
    parts(&site.cond).is_some_and(|all| all.iter().any(|a| is_fixed_person(a)))
}

/// The field of the caller's own document that `subject` reads, and nothing after it.
fn own_field(subject: &str) -> Option<RoleLookup> {
    let lookup = Cond::rtdb(subject).role_lookups().pop()?;
    let ends = [".", "['", "[\""].iter().zip(["", "']", "\"]"]);
    let whole = subject.starts_with("get(/databases/")
        && subject.matches("get(").count() == 1
        && ends.into_iter().any(|(open, close)| {
            subject.ends_with(&format!(").data{open}{}{close}", lookup.field))
        });
    whole.then_some(lookup)
}

/// What a grant asks of the role that `lookup` reads.
pub(crate) struct Asked {
    lookup: RoleLookup,
    /// The values that open the grant; empty when they were not read.
    values: Vec<String>,
    /// The parts that show who passes the grant already.
    holders: Vec<String>,
}

impl Asked {
    pub(crate) fn by(cond: &Cond, lookup: &RoleLookup) -> Asked {
        let reads = |atom: &&String| own_field(demand(atom).subject).as_ref() == Some(lookup);
        let atoms = cond.atoms().unwrap_or_default();
        let known = atoms.iter().filter(reads).count() == cond.role_lookups().len();
        Asked {
            lookup: lookup.clone(),
            values: atoms
                .iter()
                .filter(reads)
                .filter(|_| known)
                .flat_map(|atom| demand(atom).values)
                .collect(),
            holders: parts(cond)
                .unwrap_or_default()
                .iter()
                .filter(reads)
                .cloned()
                .collect(),
        }
    }

    /// `atom` keeps the caller from writing a value that opens the grant.
    fn is_kept_by(&self, atom: &str) -> bool {
        let field = self.lookup.field.as_str();
        // The document itself is the right, so whoever writes it has it.
        if field.is_empty() {
            return false;
        }
        let incoming = |subject: &str| key_of(subject, INCOMING) == Some(field);
        if let Some((left, right)) = atom.split_once("==") {
            let stored = |subject: &str| key_of(subject, STORED) == Some(field);
            if (incoming(left) && stored(right)) || (stored(left) && incoming(right)) {
                return true;
            }
        }
        if let Some((left, right)) = atom.split_once("!=") {
            return incoming(left)
                && !self.values.is_empty()
                && self
                    .values
                    .iter()
                    .all(|v| Some(v.as_str()) == quoted(right));
        }
        let changed = format!("{INCOMING}.diff({STORED}).affectedKeys()");
        let list = |call: &str| {
            atom.strip_prefix(call)
                .and_then(|r| quoted_list(r.strip_suffix(')')?))
        };
        let allowed = [&changed, &format!("{INCOMING}.keys()")]
            .iter()
            .find_map(|keys| list(&format!("{keys}.hasOnly(")));
        let refused = [&changed, &format!("{INCOMING}.keys()")]
            .iter()
            .find_map(|keys| list(&format!("!{keys}.hasAny(")));
        if allowed.is_some_and(|keys| !keys.iter().any(|k| k == field))
            || refused.is_some_and(|keys| keys.iter().any(|k| k == field))
        {
            return true;
        }
        let Demand { subject, values } = demand(atom);
        subject != atom
            && !atom.starts_with(['\'', '"'])
            && incoming(subject)
            && !self.values.is_empty()
            && !values.iter().any(|v| self.values.contains(v))
    }

    /// Why no user can raise the role through `site`, or `None` when they may.
    pub(crate) fn why_safe(&self, site: &Site<'_>) -> Option<&'static str> {
        if site.grant == Grant::Lock {
            return Some("nobody may write the document");
        }
        let parts = parts(&site.cond)?;
        if parts.iter().any(|p| is_admin_claim(p)) || is_verified_address(&parts) {
            return Some("only an account with an admin claim or a verified address that the rules name may write it");
        }
        if parts.iter().any(|p| self.holders.contains(p)) {
            return Some("only a user who already has the role may write it");
        }
        parts.iter().any(|p| self.is_kept_by(p)).then_some(
            "its holder may write the document but not the value that this line asks for",
        )
    }

    /// Every rule that may create or change the document of the role keeps users from raising it.
    pub(crate) fn is_out_of_reach(&self, sites: &[Site<'_>], file: &str) -> bool {
        let wildcard = |name: &str| Segment::Wildcard {
            name: name.to_string(),
            recursive: false,
        };
        let document = [
            Segment::Literal("databases".to_string()),
            wildcard("database"),
            Segment::Literal("documents".to_string()),
            Segment::Literal(self.lookup.collection.clone()),
            wildcard("id"),
        ];
        sites
            .iter()
            .filter(|s| s.file.path == file && touches(s, &document))
            .filter(|s| creates(&s.allow.methods) || updates(&s.allow.methods))
            .all(|s| self.why_safe(s).is_some())
    }
}

/// Some path is matched by `site` and by `path`.
pub(crate) fn touches(site: &Site<'_>, path: &[Segment]) -> bool {
    let v2 = site.file.parsed.version == Some(2);
    let own = &site.block.effective_path;
    covers(own, path, v2) || covers(path, own, v2)
}

/// Why `site` lets only a chosen few through, beside its comparison with the incoming document.
pub(crate) fn chosen_few(site: &Site<'_>, sites: &[Site<'_>]) -> Option<&'static str> {
    let parts = parts(&site.cond)?;
    if parts.iter().any(|p| is_admin_claim(p)) {
        return Some("an admin claim, which only a server sets, also decides who may update");
    }
    if is_verified_address(&parts) {
        return Some("only a verified address that the rules name may update");
    }
    let by_stored_admin = |atom: &String| {
        let Demand { subject, values } = demand(atom);
        let file = &site.file.path;
        if let Some(lookup) = own_field(subject) {
            return asks_for_admin(&lookup.field, &values)
                && Asked::by(&Cond::rtdb(atom), &lookup).is_out_of_reach(sites, file);
        }
        let admins = atom.starts_with("exists(/databases/")
            && atom.ends_with("/documents/admins/$(request.auth.uid))")
            && atom.matches("/documents/").count() == 1;
        let document = RoleLookup {
            collection: "admins".to_string(),
            field: String::new(),
        };
        admins && Asked::by(&Cond::rtdb("true"), &document).is_out_of_reach(sites, file)
    };
    if parts.iter().any(by_stored_admin) {
        return Some("only a user whose own document names them an admin may update, and no user can write that");
    }
    let by_document_role = |atom: &String| {
        if atom == "resource.data.members[request.auth.uid]!=null" {
            return true;
        }
        let Demand { subject, values } = demand(atom);
        subject == "resource.data.roles[request.auth.uid]"
            && values.iter().all(|v| is_word(EDITOR_WORDS, v))
    };
    // The roles come from the stored document, so whoever may change it otherwise can take one.
    let others_are_owners = || {
        sites
            .iter()
            .filter(|s| !std::ptr::eq(*s, site) && s.file.path == site.file.path)
            .filter(|s| updates(&s.allow.methods) && touches(s, &site.block.effective_path))
            .all(|s| {
                s.grant == Grant::Lock
                    || self::parts(&s.cond).is_some_and(|all| {
                        all.iter().any(|a| {
                            (by_document_role(a) && parts.contains(a))
                                || is_admin_claim(a)
                                || is_stored_owner(a)
                        })
                    })
            })
    };
    (parts.iter().any(by_document_role) && others_are_owners())
        .then_some("the stored document also decides who may update, by a member or a role in it")
}

/// `request.auth.uid == resource.data.<field>`.
fn is_stored_owner(atom: &str) -> bool {
    atom.strip_prefix("request.auth.uid==")
        .or_else(|| atom.strip_suffix("==request.auth.uid"))
        .is_some_and(|other| key_of(other, STORED).is_some())
}

/// Only the owner of the path or of the stored file or an admin passes this rule, or nobody does.
pub(crate) fn owner_or_nobody(site: &Site<'_>) -> bool {
    let limited = |atom: &String| {
        site.wildcards.iter().any(|w| {
            *atom == format!("request.auth.uid=={w}") || *atom == format!("{w}==request.auth.uid")
        }) || atom
            .strip_prefix("request.auth.uid==")
            .or_else(|| atom.strip_suffix("==request.auth.uid"))
            .is_some_and(|other| key_of(other, "resource.metadata").is_some())
            || is_admin_claim(atom)
    };
    site.grant == Grant::Lock || parts(&site.cond).is_some_and(|all| all.iter().any(limited))
}
