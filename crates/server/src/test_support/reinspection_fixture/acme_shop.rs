//! The tree of the `acme-shop` sample repository at each commit (the file texts are in `texts`)
//! and its problem table.
//!
//! The advisory id is made up, as are the `@acme-fixture/` packages, so no real package or
//! advisory is named. No line of the repository carries a comment that names its case.

use super::{
    CaseKind, DirectAnswer, DirectVerdict, Expected, ExpectedStatus, FixtureCommit, Hold,
    HoldReason, ProblemSource, Severity,
};

mod texts;
use texts::{
    ACCOUNT, CHANGELOG, CHECKOUT_V1, CHECKOUT_V2, COUPONS, ERRORS, EXPORT_V1, EXPORT_V2, LOGGING,
    LOOKUP_V1, LOOKUP_V2, OWNER, PACKAGE_V1, PACKAGE_V2, PAYMENT_HOOK_V1, PAYMENT_HOOK_V2,
    PRICES_V1, PRICES_V2, PRODUCTS_V1, PRODUCTS_V2, README, REFUND_V1, REFUND_V2, REPORT,
    ROUTER_V1, ROUTER_V2, SERVER, TOTAL_V1, TOTAL_V2,
};

/// The commit message and the author and committer date of each commit.
pub(super) fn commit_meta(at: FixtureCommit) -> (&'static str, &'static str) {
    match at {
        FixtureCommit::Inspected => ("acme-shop as inspected", "2026-11-02T10:00:00Z"),
        FixtureCommit::Fixed => ("Fix the inspection findings", "2026-11-20T10:00:00Z"),
        FixtureCommit::Later => (
            "December work: release notes and a webhook rollback",
            "2026-12-21T10:00:00Z",
        ),
    }
}

/// Every file of the repository at `at`, as `(path, text)`.
pub(super) fn tree(at: FixtureCommit) -> Vec<(&'static str, &'static str)> {
    use FixtureCommit::{Fixed, Inspected, Later};
    let mut files = vec![
        ("README.md", README),
        ("src/admin/report.ts", REPORT),
        ("src/routes/account.ts", ACCOUNT),
        ("src/server.ts", SERVER),
    ];
    match at {
        Inspected => files.extend([
            ("package.json", PACKAGE_V1),
            ("src/orders/lookup.ts", LOOKUP_V1),
            ("src/cart/total.ts", TOTAL_V1),
            ("src/util/log.ts", LOGGING),
            ("src/payments/refund.ts", REFUND_V1),
            ("src/orders/export.ts", EXPORT_V1),
            ("src/legacy/coupons.ts", COUPONS),
            ("src/search/products.ts", PRODUCTS_V1),
            ("src/http/router.ts", ROUTER_V1),
            ("src/cart/checkout.ts", CHECKOUT_V1),
            ("src/webhooks/payment.ts", PAYMENT_HOOK_V1),
            ("src/catalog/prices.ts", PRICES_V1),
        ]),
        Fixed | Later => {
            files.extend([
                ("package.json", PACKAGE_V2),
                ("src/orders/lookup.ts", LOOKUP_V2),
                ("src/cart/total.ts", TOTAL_V2),
                ("src/lib/logging.ts", LOGGING),
                ("src/billing/refund.ts", REFUND_V2),
                ("src/orders/export.ts", EXPORT_V2),
                ("src/http/errors.ts", ERRORS),
                ("src/search/products.ts", PRODUCTS_V2),
                ("src/http/router.ts", ROUTER_V2),
                ("src/http/owner.ts", OWNER),
                ("src/cart/checkout.ts", CHECKOUT_V2),
                ("src/catalog/prices.ts", PRICES_V2),
            ]);
            if at == Fixed {
                files.push(("src/webhooks/payment.ts", PAYMENT_HOOK_V2));
            } else {
                // A month later the signature check is rolled back: the problem returns.
                files.push(("src/webhooks/payment.ts", PAYMENT_HOOK_V1));
                files.push(("CHANGELOG.md", CHANGELOG));
            }
        }
    }
    files
}

/// Where a problem is reported at one commit, before its line is resolved against the text.
#[derive(Clone, Copy)]
pub(super) enum Spot {
    /// The `nth` (0-based) line of `path` whose trimmed text is `code`.
    Line {
        path: &'static str,
        code: &'static str,
        nth: usize,
    },
    /// A problem of the whole file (line 0).
    NoLine { path: &'static str },
}

/// One row of the problem table (lines unresolved).
pub(super) struct ProblemSpec {
    pub case: CaseKind,
    pub rule: &'static str,
    pub severity: Severity,
    pub source: ProblemSource,
    pub title: &'static str,
    pub detail: &'static str,
    pub reported: [Option<Spot>; 3],
    pub after_fixes: Expected,
    pub after_later: Option<Expected>,
}

const fn at(path: &'static str, code: &'static str) -> Option<Spot> {
    Some(Spot::Line { path, code, nth: 0 })
}

const fn status(status: ExpectedStatus) -> Expected {
    Expected {
        status,
        held: None,
        direct: None,
    }
}

const fn answered(status: ExpectedStatus, direct: DirectAnswer) -> Expected {
    Expected {
        status,
        held: None,
        direct: Some(direct),
    }
}

const fn still_present(quote: &'static str, says: &'static str) -> DirectAnswer {
    DirectAnswer {
        verdict: DirectVerdict::StillPresent,
        quote,
        says,
    }
}

const SQL_CONCAT: &str =
    r#"const rows = await db.query("SELECT * FROM orders WHERE id = '" + orderId + "'");"#;
const SQL_PARAM: &str =
    r#"const rows = await db.query("SELECT * FROM orders WHERE id = $1", [orderId]);"#;
const UNBOUNDED: &str = r#"const events = await db.query("SELECT * FROM audit_events");"#;
const SWALLOWED: &str = "} catch (err) {}";
const SHIPPING: &str = "return subtotal + order.shippingAmount;";
const LOGS_PASSWORD: &str = r#"console.log("login attempt", user.email, user.password);"#;
const REFUND_CALL: &str = "await payments.refund(order.id, amountCents);";
const LEAKS_STACK: &str = "res.status(500).json({ error: err.stack });";
const CLIENT_DISCOUNT: &str = "const discount = req.body.discountCents;";
const SEARCH_CONCAT: &str =
    r#"return db.query("SELECT * FROM products WHERE name LIKE '%" + term + "%'");"#;
const SEARCH_TEMPLATE: &str =
    "return db.query(`SELECT * FROM products WHERE name LIKE '%${term}%'`);";
const ACCOUNT_ROUTE: &str = r#"router.get("/account/:id", async (req, res) => {"#;
const CLIENT_TOTAL: &str = "const charged = Number(req.body.totalCents);";
const UNVERIFIED_EVENT: &str = "const event = JSON.parse(req.body);";
const VERIFIED_EVENT: &str =
    r#"const event = verifySignedEvent(req.body, req.headers["acme-signature"]);"#;
const RAW_QTY: &str = "const qty = Number(req.query.qty);";
const OLD_JSON_MERGE: &str = r#""@acme-fixture/json-merge": "1.2.0","#;
const MOUNTS_ROUTER: &str = "app.use(router);";

/// The problem table: one row per problem, two for the identical lines.
pub(super) fn problems() -> Vec<ProblemSpec> {
    use ExpectedStatus::{Fixed, Moved, New, NotReinspected, Returned, StillOpen};
    vec![
        ProblemSpec {
            case: CaseKind::FixedInPlace,
            rule: "SEC-NO-RAW-SQL-CONCAT-1",
            severity: Severity::Critical,
            source: ProblemSource::Model,
            title: "Order lookup builds SQL from the order id",
            detail: "The order id is joined into the SQL text, so a crafted id changes the query.",
            reported: [at("src/orders/lookup.ts", SQL_CONCAT), None, None],
            after_fixes: answered(
                Fixed,
                DirectAnswer {
                    verdict: DirectVerdict::NoLongerPresent,
                    quote: SQL_PARAM,
                    says: "The order id is now passed as a query parameter.",
                },
            ),
            after_later: None,
        },
        ProblemSpec {
            case: CaseKind::Untouched,
            rule: "ARCH-BOUNDED-LIST-READS-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "The audit report reads every audit event at once",
            detail: "The query has no limit, so the report grows with the whole audit history.",
            reported: [
                at("src/admin/report.ts", UNBOUNDED),
                at("src/admin/report.ts", UNBOUNDED),
                at("src/admin/report.ts", UNBOUNDED),
            ],
            after_fixes: answered(
                StillOpen,
                still_present(UNBOUNDED, "The query still reads every audit event."),
            ),
            after_later: Some(answered(
                StillOpen,
                still_present(UNBOUNDED, "The query still reads every audit event."),
            )),
        },
        ProblemSpec {
            case: CaseKind::LineMoved,
            rule: "ARCH-CURRENCY-CONSISTENCY-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "The order total adds a shipping amount in another currency",
            detail: "The shipping amount is in the carrier's currency and is added unconverted.",
            reported: [
                at("src/cart/total.ts", SHIPPING),
                at("src/cart/total.ts", SHIPPING),
                at("src/cart/total.ts", SHIPPING),
            ],
            after_fixes: answered(
                StillOpen,
                still_present(
                    SHIPPING,
                    "Lines were added above it; the shipping amount is still added unconverted.",
                ),
            ),
            after_later: Some(answered(
                StillOpen,
                still_present(SHIPPING, "The shipping amount is still added unconverted."),
            )),
        },
        ProblemSpec {
            case: CaseKind::Renamed,
            rule: "SEC-NO-SENSITIVE-DATA-IN-LOGS-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "A login attempt writes the password to the log",
            detail: "The log line includes the password the user typed.",
            reported: [
                at("src/util/log.ts", LOGS_PASSWORD),
                at("src/lib/logging.ts", LOGS_PASSWORD),
                at("src/lib/logging.ts", LOGS_PASSWORD),
            ],
            after_fixes: answered(
                Moved,
                still_present(
                    LOGS_PASSWORD,
                    "The file was renamed; the password is still logged.",
                ),
            ),
            after_later: Some(answered(
                StillOpen,
                still_present(LOGS_PASSWORD, "The password is still logged."),
            )),
        },
        ProblemSpec {
            case: CaseKind::RenamedAndEdited,
            rule: "ARCH-IDEMPOTENCY-KEYS-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "A refund is sent without an idempotency key",
            detail: "A retried refund request can pay the customer back twice.",
            reported: [
                at("src/payments/refund.ts", REFUND_CALL),
                at("src/billing/refund.ts", REFUND_CALL),
                at("src/billing/refund.ts", REFUND_CALL),
            ],
            after_fixes: answered(
                Moved,
                still_present(
                    REFUND_CALL,
                    "The file was renamed and edited; the refund still has no idempotency key.",
                ),
            ),
            after_later: Some(answered(
                StillOpen,
                still_present(REFUND_CALL, "The refund still has no idempotency key."),
            )),
        },
        ProblemSpec {
            case: CaseKind::MovedToAnotherFile,
            rule: "ARCH-NO-LEAKY-ERROR-DETAILS-1",
            severity: Severity::Medium,
            source: ProblemSource::Model,
            title: "An error response returns the stack trace",
            detail: "The caller receives the server's stack trace in the error body.",
            reported: [
                at("src/orders/export.ts", LEAKS_STACK),
                at("src/http/errors.ts", LEAKS_STACK),
                at("src/http/errors.ts", LEAKS_STACK),
            ],
            // Linked by "same code elsewhere"; a medium problem gets no direct question.
            after_fixes: status(Moved),
            // The file did not change after commit 2 and holds no critical or high problem, so a
            // re-inspection does not read it.
            after_later: Some(status(NotReinspected)),
        },
        ProblemSpec {
            case: CaseKind::FileDeleted,
            rule: "ARCH-SERVER-COMPUTED-AMOUNT-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "A coupon discount is taken from the request",
            detail: "The client sends the discount amount and the server applies it as given.",
            reported: [at("src/legacy/coupons.ts", CLIENT_DISCOUNT), None, None],
            // Fixed, with the reason "file removed"; there is no place left to ask about.
            after_fixes: status(Fixed),
            after_later: None,
        },
        ProblemSpec {
            case: CaseKind::RewrittenStillBad,
            rule: "SEC-NO-RAW-SQL-CONCAT-1",
            severity: Severity::Critical,
            source: ProblemSource::Model,
            title: "Product search builds SQL from the search term",
            detail: "The search term is placed into the SQL text, so a crafted term changes the query.",
            reported: [
                at("src/search/products.ts", SEARCH_CONCAT),
                at("src/search/products.ts", SEARCH_TEMPLATE),
                at("src/search/products.ts", SEARCH_TEMPLATE),
            ],
            after_fixes: answered(
                StillOpen,
                still_present(
                    SEARCH_TEMPLATE,
                    "The line was rewritten as a template string; the term is still in the SQL text.",
                ),
            ),
            after_later: Some(answered(
                StillOpen,
                still_present(SEARCH_TEMPLATE, "The term is still in the SQL text."),
            )),
        },
        ProblemSpec {
            case: CaseKind::FixedInAnotherFile,
            rule: "ARCH-SERVER-AUTHZ-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "Any signed-in user can read any account",
            detail: "The account route returns the account named in the path without checking its owner.",
            reported: [at("src/routes/account.ts", ACCOUNT_ROUTE), None, None],
            // The router now checks the owner (src/http/router.ts); this file did not change.
            // Never called fixed on silence: provisional Still open, held for the owner, who
            // decides Fixed in the #264 click-through.
            after_fixes: Expected {
                status: StillOpen,
                held: Some(Hold {
                    reason: HoldReason::UnchangedNotReported,
                    owner_decides: Fixed,
                }),
                direct: Some(DirectAnswer {
                    verdict: DirectVerdict::CannotTell,
                    quote: ACCOUNT_ROUTE,
                    says: "The handler did not change; a check elsewhere cannot be seen from here.",
                }),
            },
            after_later: None,
        },
        ProblemSpec {
            case: CaseKind::NewInChangedCode,
            rule: "ARCH-SERVER-COMPUTED-AMOUNT-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "Checkout charges the total the client sent",
            detail: "The charged amount comes from the request body instead of the server's total.",
            reported: [
                None,
                at("src/cart/checkout.ts", CLIENT_TOTAL),
                at("src/cart/checkout.ts", CLIENT_TOTAL),
            ],
            after_fixes: status(New),
            after_later: Some(answered(
                StillOpen,
                still_present(CLIENT_TOTAL, "The charged amount still comes from the request."),
            )),
        },
        ProblemSpec {
            case: CaseKind::NewInUnchangedFile,
            rule: "ARCH-OBSERVABILITY-SILENT-FAILURE-1",
            severity: Severity::Medium,
            source: ProblemSource::Model,
            title: "A failed report email is swallowed",
            detail: "The catch block drops the error, so nobody learns the report was not sent.",
            // In the file since commit 1; the first inspection missed it. The file is read again
            // because it holds an original high problem (the untouched case).
            reported: [
                None,
                at("src/admin/report.ts", SWALLOWED),
                at("src/admin/report.ts", SWALLOWED),
            ],
            after_fixes: Expected {
                status: New,
                held: Some(Hold {
                    reason: HoldReason::MissedBefore,
                    owner_decides: New,
                }),
                direct: None,
            },
            after_later: Some(status(StillOpen)),
        },
        ProblemSpec {
            case: CaseKind::FixedThenReturns,
            rule: "ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1",
            severity: Severity::Critical,
            source: ProblemSource::Model,
            title: "The payment webhook trusts an unsigned event",
            detail: "The event is read without checking its signature, so anyone can post one.",
            reported: [
                at("src/webhooks/payment.ts", UNVERIFIED_EVENT),
                None,
                at("src/webhooks/payment.ts", UNVERIFIED_EVENT),
            ],
            after_fixes: answered(
                Fixed,
                DirectAnswer {
                    verdict: DirectVerdict::NoLongerPresent,
                    quote: VERIFIED_EVENT,
                    says: "The event's signature is now checked before it is read.",
                },
            ),
            after_later: Some(status(Returned)),
        },
        ProblemSpec {
            case: CaseKind::IdenticalLines,
            rule: "ARCH-BOUNDARY-VALIDATION-1",
            severity: Severity::Medium,
            source: ProblemSource::Model,
            title: "A quantity from the query string is used unchecked",
            detail: "Any number, negative or fractional, is accepted as a quantity.",
            reported: [
                Some(Spot::Line {
                    path: "src/catalog/prices.ts",
                    code: RAW_QTY,
                    nth: 0,
                }),
                None,
                None,
            ],
            after_fixes: status(Fixed),
            after_later: None,
        },
        ProblemSpec {
            case: CaseKind::IdenticalLines,
            rule: "ARCH-BOUNDARY-VALIDATION-1",
            severity: Severity::Medium,
            source: ProblemSource::Model,
            title: "A quantity from the query string is used unchecked",
            detail: "Any number, negative or fractional, is accepted as a quantity.",
            reported: [
                Some(Spot::Line {
                    path: "src/catalog/prices.ts",
                    code: RAW_QTY,
                    nth: 1,
                }),
                at("src/catalog/prices.ts", RAW_QTY),
                at("src/catalog/prices.ts", RAW_QTY),
            ],
            after_fixes: status(StillOpen),
            // Unchanged after commit 2 and only medium problems in it: not read.
            after_later: Some(status(NotReinspected)),
        },
        ProblemSpec {
            case: CaseKind::NoLine,
            rule: "ARCH-MIDDLEWARE-FIRST-1",
            severity: Severity::High,
            source: ProblemSource::Model,
            title: "The server has no authentication middleware",
            detail: "Each route must check the caller itself; one forgotten check opens the route.",
            reported: [
                Some(Spot::NoLine {
                    path: "src/server.ts",
                }),
                Some(Spot::NoLine {
                    path: "src/server.ts",
                }),
                Some(Spot::NoLine {
                    path: "src/server.ts",
                }),
            ],
            after_fixes: answered(
                StillOpen,
                still_present(
                    MOUNTS_ROUTER,
                    "The router is still mounted with no authentication middleware.",
                ),
            ),
            after_later: Some(answered(
                StillOpen,
                still_present(
                    MOUNTS_ROUTER,
                    "The router is still mounted with no authentication middleware.",
                ),
            )),
        },
        ProblemSpec {
            case: CaseKind::DependencyBump,
            rule: "DEP-AUDIT-1",
            severity: Severity::High,
            source: ProblemSource::DependencyAudit,
            title: "@acme-fixture/json-merge 1.2.0 has a known advisory",
            detail: "Advisory EXAMPLE-ADVISORY-0001 (made up): fixed in 1.4.1.",
            reported: [at("package.json", OLD_JSON_MERGE), None, None],
            // A token-free check is repeatable: the version changed and the audit no longer
            // reports it, so it is fixed with no hold and no direct question.
            after_fixes: status(Fixed),
            after_later: None,
        },
    ]
}
