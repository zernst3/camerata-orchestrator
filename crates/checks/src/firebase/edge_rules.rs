//! The deterministic edges of three rules that are mostly judgment: OWNERSHIP (4), FIELD-VALIDATION
//! (5) and ADMIN-CLAIMS (9).
//!
//! Each states only the part that is a checkable fact (which side of a comparison, whether the
//! incoming document is read at all, whether a role field can be written by its holder). The
//! judgment halves (which collections are per-user, which fields matter, whether claims are the
//! better pattern) belong to the advisory tier, which is why the checker keeps these ids in the
//! advisory prompt.

use std::collections::{BTreeSet, HashSet};

use super::caller_limits::{is_fixed_person, limit_of, may_limit_field, parts, Limit};
use super::grants::{changes_data, creates, finding, relative_segments, Grant, Site};
use super::rules_model::{RoleLookup, Target};
use super::rules_parse::{MatchBlock, Method, Segment};
use super::{held, RULE_ADMIN_CLAIMS, RULE_FIELD_VALIDATION, RULE_OWNERSHIP};
use crate::arch_checker::{ArchViolation, ViolationGrade, SEVERITY_HIGH, SEVERITY_MEDIUM};
use crate::firebase::rules_parse::Service;

fn updates(methods: &BTreeSet<Method>) -> bool {
    super::grants::expand(methods).contains(&Method::Update)
}

fn firestore(site: &Site<'_>) -> bool {
    site.file.service == Service::Firestore
}

/// FIREBASE-RULES-OWNERSHIP-1: an `update` (or `write`) rule that compares the caller only to the
/// INCOMING document. `request.resource` is the document as the caller sends it, so
/// `request.auth.uid == request.resource.data.authorId` lets any signed-in user take over any
/// document by sending their own id; Firebase's own update example checks `resource.data`.
pub(crate) fn ownership(sites: &[Site<'_>]) -> Vec<ArchViolation> {
    let mut out = Vec::new();
    for site in sites.iter().filter(|s| firestore(s)) {
        if !updates(&site.allow.methods) || site.cond.has_disjunction() {
            continue;
        }
        let targets = site.cond.uid_targets(&site.wildcards);
        // Every uid comparison must be against the incoming document; any other target (the
        // stored document, a wildcard, something this reader does not model) is not recognised.
        let incoming: Vec<&str> = targets
            .iter()
            .filter_map(|t| match t {
                Target::Incoming(f) => Some(f.as_str()),
                _ => None,
            })
            .collect();
        if incoming.is_empty() || incoming.len() != targets.len() {
            continue;
        }
        let Some(field) = incoming
            .iter()
            .copied()
            .find(|f| !site.cond.pins_field(f, &site.wildcards))
        else {
            continue;
        };
        // Another check of the caller beside the comparison decides who gets that far.
        let mut beside = Limit::Nobody;
        for limit in parts(&site.cond)
            .unwrap_or_default()
            .iter()
            .map(|a| limit_of(a))
        {
            if limit != Limit::Nobody && matches!(beside, Limit::Nobody | Limit::Unclear) {
                beside = limit;
            }
        }
        let path = site.display_path();
        let mut body = format!(
            "{} lets a signed-in user update any document under `{path}` by sending `{field}` set to their own id: the rule compares the caller to the INCOMING document (`request.resource.data.{field}`) and never to the stored one (`resource.data.{field}`) (`{}`). Firebase's own update example checks `resource.data`. One example in Firebase's guide to insecure rules prints this form. It has the same gap, because the caller chooses every value in the document they send.",
            site.whereabouts(site.allow.line),
            site.allow_text(),
        );
        let by = match beside {
            Limit::Nobody | Limit::Unclear => None,
            Limit::Claim => Some("a claim of the account"),
            Limit::Stored => Some("the stored document"),
            Limit::Lookup => Some("another stored document"),
        };
        if let Some(by) = by {
            let why = format!("{by} also decides who may update");
            body = format!("{} Without that check: {body}", held(&why));
        } else if beside == Limit::Unclear {
            body.push_str(" The rule asks for something else about the caller too. If only a few people pass that, such as admins or members of this document, no change is needed.");
        }
        out.push(finding(
            RULE_OWNERSHIP,
            site.file,
            site.allow.line,
            Some(path),
            SEVERITY_HIGH,
            if beside == Limit::Nobody {
                ViolationGrade::Defect
            } else {
                ViolationGrade::Review
            },
            &body,
        ));
    }
    out
}

/// FIREBASE-RULES-FIELD-VALIDATION-1: a write grant that never reads the incoming document, so
/// nothing constrains which fields or types are written. One review-graded row per match block.
pub(crate) fn field_validation(sites: &[Site<'_>]) -> Vec<ArchViolation> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, usize)> = BTreeSet::new();
    // Any reference to the incoming document, anywhere in the block, makes it silent: partial
    // validation is a judgment, not a fact. Read once per block, not once per allow.
    let mut reads_incoming: HashSet<*const MatchBlock> = HashSet::new();
    for site in sites {
        if site.cond.references("request.resource.data") {
            reads_incoming.insert(std::ptr::from_ref(site.block));
        }
    }
    // The writes of fixed people come last, so they stand for a block only when it has no others.
    let by_fixed_people = |site: &Site<'_>| {
        parts(&site.cond).is_some_and(|all| all.iter().any(|a| is_fixed_person(a)))
    };
    let (fixed, others): (Vec<_>, Vec<_>) = sites
        .iter()
        .filter(|s| firestore(s))
        .partition(|s| by_fixed_people(s));
    for site in others.into_iter().chain(fixed) {
        let key = (site.file.path.clone(), site.block.line);
        if seen.contains(&key) {
            continue;
        }
        let block_validates = reads_incoming.contains(&std::ptr::from_ref(site.block));
        if block_validates {
            seen.insert(key);
            continue;
        }
        let writes_documents = creates(&site.allow.methods) || updates(&site.allow.methods);
        // Open, auth-only and test-mode grants belong to their own rules; `if false` writes
        // nothing; an unrecognised condition is still a write rule that never reads the document.
        let owned_elsewhere = matches!(
            site.grant,
            Grant::Open | Grant::AuthOnly | Grant::TestMode(_) | Grant::Lock
        );
        // A write gated by a custom claim or a document lookup is a role check; which fields such
        // a writer may set is a judgment, not a fact (owner call, 2026-10-25).
        if !writes_documents || owned_elsewhere || site.cond.gated_by_claim_or_lookup() {
            continue;
        }
        seen.insert(key);
        let path = site.display_path();
        let mut body = format!(
            "In `{}`, writes to `{path}` (line {}, `{}`) never look at the incoming document, so nothing is validated: any field of any type can be written, including fields the application treats as privileged such as `role`, `isAdmin`, `credits` or `price`. Firestore documents are schemaless, so the rules are the only place field names and types can be constrained. If writes are validated elsewhere, for example in a Cloud Function, no change is needed.",
            site.file.path,
            site.allow.line,
            site.allow_text(),
        );
        let own = !site.cond.has_disjunction()
            && site
                .cond
                .uid_targets(&site.wildcards)
                .iter()
                .any(|t| matches!(t, Target::Wildcard(_)));
        if by_fixed_people(site) {
            let why = "only people whose ids the rules name may write here";
            body = format!("{} {body}", held(why));
        } else if own {
            body.push_str(" A user's own private documents with no protected field, such as notes or settings, need none either.");
        }
        out.push(finding(
            RULE_FIELD_VALIDATION,
            site.file,
            site.allow.line,
            Some(path),
            SEVERITY_MEDIUM,
            ViolationGrade::Review,
            &body,
        ));
    }
    out
}

/// FIREBASE-ADMIN-CLAIMS-1: a role read from a document that its holder may also write. An allow
/// that reads `<collection>/{request.auth.uid}.<field>` grants access by that role; if another
/// rule lets each user write their own `<collection>/{uid}` document without pinning `<field>`,
/// any user can set the role on themselves.
pub(crate) fn admin_claims(sites: &[Site<'_>]) -> Vec<ArchViolation> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, usize, String, String)> = BTreeSet::new();
    for grant in sites.iter().filter(|s| firestore(s)) {
        for lookup in grant.cond.role_lookups() {
            let key = (
                grant.file.path.clone(),
                grant.allow.line,
                lookup.collection.clone(),
                lookup.field.clone(),
            );
            if !seen.insert(key) {
                continue;
            }
            // The owner-writable rule for the same collection, one wildcard deep: the one that
            // leaves the role most open, then the first.
            let writer = sites
                .iter()
                .filter(|w| firestore(w) && w.file.path == grant.file.path)
                .filter(|w| owner_can_write_role(w, &lookup.collection, &lookup.field))
                .map(|w| (raise(w, grant, &lookup), w))
                .min_by_key(|(raise, w)| (*raise, w.allow.line));
            let Some((mut raise, writer)) = writer else {
                continue;
            };
            let plain = lookup.field.to_ascii_lowercase().replace('_', "");
            if NO_ROLES.contains(&plain.as_str()) {
                raise = Raise::NoRole;
            }
            let path = format!("/{}/{{uid}}", lookup.collection);
            let mut body = format!(
                "{} grants access based on the `{field}` field of the caller's own `{coll}` document, and line {wline} (`{wallow}`) lets each user write that document without pinning `{field}`. A user can set `{field}` on their own document to the value that this line asks for and gain that access.",
                grant.whereabouts(grant.allow.line),
                field = lookup.field,
                coll = lookup.collection,
                wline = writer.allow.line,
                wallow = writer.allow_text(),
            );
            match raise.correct_because() {
                Some(why) => body = format!("{} Without that: {body}", held(why)),
                None if raise == Raise::Unclear => body.push_str(
                    " That line may limit who writes or what the field may hold in a way this check does not read. If it does, no change is needed.",
                ),
                None => {}
            }
            out.push(finding(
                RULE_ADMIN_CLAIMS,
                grant.file,
                grant.allow.line,
                Some(path),
                SEVERITY_HIGH,
                if raise == Raise::Yes {
                    ViolationGrade::Defect
                } else {
                    ViolationGrade::Review
                },
                &body,
            ));
        }
    }
    out
}

/// Fields that hold no role. The rule on protected fields covers them.
const NO_ROLES: &[&str] = &[
    "balance",
    "banned",
    "blocked",
    "credit",
    "credits",
    "ispremium",
    "paid",
    "plan",
    "premium",
    "price",
    "subscription",
    "tier",
];

/// Whether the holder of a role can raise it through a write rule, the worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Raise {
    Yes,
    Unclear,
    OnlyHolders,
    OnlyClaims,
    OnlyDelete,
    NoRole,
}

impl Raise {
    fn correct_because(self) -> Option<&'static str> {
        match self {
            Raise::Yes | Raise::Unclear => None,
            Raise::OnlyHolders => Some("only a user who already has the role may write it"),
            Raise::OnlyClaims => {
                Some("only an account with a claim that a server sets may write it")
            }
            Raise::OnlyDelete => Some("its holder may delete the document but not write the role"),
            Raise::NoRole => {
                Some("the field is no role, and the rule on protected fields covers it")
            }
        }
    }
}

/// How far `writer`, which lets a user write their own document, lets them raise the role `lookup`
/// that `grant` reads.
fn raise(writer: &Site<'_>, grant: &Site<'_>, lookup: &RoleLookup) -> Raise {
    if !creates(&writer.allow.methods) && !updates(&writer.allow.methods) {
        return Raise::OnlyDelete;
    }
    let Some(parts) = parts(&writer.cond) else {
        return Raise::Yes;
    };
    let asked = grant.cond.atoms().unwrap_or_default();
    let own_document = format!("/documents/{}/$(request.auth.uid)", lookup.collection);
    let mut found = Raise::Yes;
    for part in &parts {
        let next = if part.contains(&own_document) {
            // The user writes this document too, so only the very role that the grant asks for
            // shows that they have the access already.
            if !asked.contains(part) || !part.contains(&lookup.field) {
                continue;
            }
            Raise::OnlyHolders
        } else {
            match limit_of(part) {
                Limit::Claim => Raise::OnlyClaims,
                Limit::Unclear | Limit::Lookup => Raise::Unclear,
                Limit::Nobody if may_limit_field(part, &lookup.field) => Raise::Unclear,
                Limit::Nobody | Limit::Stored => continue,
            }
        };
        found = found.max(next);
    }
    found
}

/// Whether `site` lets the owner of `/<collection>/{w}` create or change their own document
/// without pinning `field`.
fn owner_can_write_role(site: &Site<'_>, collection: &str, field: &str) -> bool {
    let rel = relative_segments(&site.file.service, &site.block.effective_path);
    let [Segment::Literal(c), Segment::Wildcard {
        name,
        recursive: false,
    }] = rel
    else {
        return false;
    };
    if c != collection {
        return false;
    }
    let m = &site.allow.methods;
    if !(creates(m) || updates(m) || changes_data(m)) {
        return false;
    }
    if site.cond.pins_field(field, &site.wildcards) {
        return false;
    }
    let owner_satisfies = match site.grant {
        Grant::Open | Grant::AuthOnly => true,
        Grant::Lock | Grant::TestMode(_) => false,
        Grant::Other => site
            .cond
            .uid_targets(&site.wildcards)
            .iter()
            .any(|t| match t {
                Target::Wildcard(w) => w == name,
                Target::Existing(_) | Target::Incoming(_) => true,
                Target::Other => false,
            }),
    };
    owner_satisfies
}
