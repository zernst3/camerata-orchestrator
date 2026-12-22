//! `acme-shop-planted` (#789): the made-up client sample the Fix tier click-through walks.
//!
//! Two repositories of a made-up shop with planted problems, and the client's Fix package:
//! seven Fixes in the package's order, one per planted problem. The sample carries what the Fix
//! tier flow (section 2 of the flow on #247) needs to show every kind of row once:
//!
//! - **one excluded Fix**: [`EXCLUDED`] (Fix 7), which the client does not want; the owner says
//!   so in the chat at step 3 and it greys out under "Not requested";
//! - **one Fix needing a decision**: [`NEEDS_DECISION`] (Fix 5), whose finding reads "Decide
//!   before it can be fixed" in the Owner queue at step 5;
//! - **one Unit of Work that changes a test**: the Unit of Work of [`CHANGES_A_TEST`] (Fix 2),
//!   whose scripted builder edits an existing test, so the Owner queue reads "A test was changed.
//!   Review it." at step 5;
//! - **one conflicting pair**: [`CONFLICTING_PAIR`] (Fix 3 and Fix 4). The planner predicts
//!   them apart (their findings live in different files), but both scripted builders also add a
//!   helper at the same place in `src/money.ts`, so their real diffs overlap and the pair check
//!   finds the conflict before delivery.
//!
//! One planted problem per severity tier (critical, high, medium, low). Fix 5 and Fix 6 live in
//! the same file, so the planner joins them into one Unit of Work ("both edit src/logger.ts").
//!
//! Only Fix 1's planted problem is found by the deterministic checks the seed's inspection runs
//! with no model (it is the critical one the release gate holds); Fix 2 to Fix 7 are found by a
//! model's review, which the walk never asks. Each Fix's [`Fix::found_by`] says which, and the
//! seed checks every Fix that has one. How a sealed inspection's findings become the client's Fix
//! package is not decided yet (#399), so the walk stops at step 3 until it is.
//!
//! Every name is made up, nothing is shaped like a secret and the code is a few lines per file.
//! Each Fix carries the change its scripted builder writes ([`Change`]), as exact text to find and
//! the text that replaces it, so the stub script builder (`script.rs`) can compose a Unit of Work's
//! branch from them and the tests can check it with real git.

/// The web shop: TypeScript.
pub const WEB: &str = "acme/shop-web";

/// The shop's API: Python.
pub const API: &str = "acme/shop-api";

/// The repositories, in the order the project lists them.
pub const REPOSITORIES: [&str; 2] = [WEB, API];

/// The client project's name, as the Projects home lists it.
pub const PROJECT: &str = "Acme Shop";

/// The made-up client.
pub const CLIENT: &str = "Example Client Ltd";

/// The Fix the client does not want (step 3).
pub const EXCLUDED: &str = "Fix 7";

/// What the owner types in the coordinator chat at step 3.
pub const SCOPE_MESSAGE: &str = "The client wants everything except Fix 7";

/// The Fix whose finding needs the owner's decision before it can be fixed (step 5).
pub const NEEDS_DECISION: &str = "Fix 5";

/// The Fix whose scripted builder edits an existing test (step 5).
pub const CHANGES_A_TEST: &str = "Fix 2";

/// The two Fixes the planner predicts apart whose real diffs overlap (step 9).
pub const CONFLICTING_PAIR: [&str; 2] = ["Fix 3", "Fix 4"];

/// The file both halves of the conflicting pair change.
pub const PAIR_OVERLAP: &str = "src/money.ts";

/// One file of a repository at the sealed inspection's commit.
#[derive(Debug, Clone, Copy)]
pub struct File {
    pub path: &'static str,
    pub text: &'static str,
}

/// One edit a scripted builder makes: `find` must occur exactly once in the file as the Unit of
/// Work's branch has it at that point, and is replaced by `replace`.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub path: &'static str,
    pub find: &'static str,
    pub replace: &'static str,
}

/// How severe the planted problem is, as the sealed inspection rated its finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

impl Severity {
    /// A Unit of Work holding a critical or high finding is re-checked as soon as its review
    /// passes; the rest wait for **Re-check now** (owner ruling A7).
    pub fn rechecked_at_once(self) -> bool {
        matches!(self, Severity::Critical | Severity::High)
    }
}

/// One Fix of the client's package: one planted problem and the change that fixes it.
#[derive(Debug, Clone, Copy)]
pub struct Fix {
    /// The client's numbering, as the package writes it.
    pub id: &'static str,
    pub repository: &'static str,
    pub severity: Severity,
    pub title: &'static str,
    /// Where the finding lives: the planner's mechanical prediction of the files the Fix writes.
    pub finding_files: &'static [&'static str],
    /// The rule the seed's inspection (the deterministic checks only, no model) finds the planted
    /// problem by, in one of `finding_files`; the seed fails when it does not. `None`: those
    /// checks do not find it (a model's review does), so the seed cannot check it is planted.
    pub found_by: Option<&'static str>,
    /// What the scripted builder writes, in order. It may reach past `finding_files` (the
    /// conflicting pair does).
    pub changes: &'static [Change],
}

/// The web shop at the sealed inspection's commit.
pub const WEB_FILES: &[File] = &[
    File {
        path: "package.json",
        text: "{\n  \"name\": \"shop-web\",\n  \"private\": true,\n  \"scripts\": { \"test\": \"node --test test/\" }\n}\n",
    },
    File {
        path: "src/money.ts",
        text: "export const CURRENCY = 'USD';\n",
    },
    File {
        path: "src/cart.ts",
        text: "import { CURRENCY } from './money';\n\
               \n\
               export function cartTotal(prices: number[]): string {\n\
               \x20 const total = prices.reduce((sum, p) => sum + p, 0);\n\
               \x20 return `${total} ${CURRENCY}`;\n\
               }\n",
    },
    File {
        path: "src/checkout.ts",
        text: "export function checkout(email: string, amount: number) {\n\
               \x20 return { email, amount };\n\
               }\n",
    },
    File {
        path: "src/logger.ts",
        text: "export function logOrder(email: string, total: string) {\n\
               \x20 console.log('order', email, total);\n\
               }\n\
               \n\
               export function logError(err: unknown) {\n\
               \x20 console.log('error', err);\n\
               }\n",
    },
    // Fails at the sealed commit (0.1 + 0.2 is not 0.3 in floating point): the baseline's one
    // already failing test, which Fix 3 makes pass.
    File {
        path: "test/cart.test.ts",
        text: "import { cartTotal } from '../src/cart';\n\
               \n\
               test('adds two prices', () => {\n\
               \x20 expect(cartTotal([0.1, 0.2])).toBe('0.3 USD');\n\
               });\n",
    },
    File {
        path: "test/checkout.test.ts",
        text: "import { checkout } from '../src/checkout';\n\
               \n\
               test('keeps the email', () => {\n\
               \x20 expect(checkout('buyer@example.com', 5).email).toBe('buyer@example.com');\n\
               });\n",
    },
];

/// What the client's suite gives at the sealed commit, per repository: the answer the container
/// runner's double gives for **Run baseline** (step 2). Every failing test is already failing.
pub const BASELINES: &[(&str, u32, u32)] = &[(WEB, 1, 1), (API, 1, 0)];

/// The API at the sealed inspection's commit.
pub const API_FILES: &[File] = &[
    File {
        path: "app/orders.py",
        text: "def find_order(db, order_id):\n\
               \x20   return db.execute(\"SELECT * FROM orders WHERE id = \" + order_id)\n",
    },
    File {
        path: "app/auth.py",
        text: "import hashlib\n\
               \n\
               \n\
               def hash_password(password):\n\
               \x20   return hashlib.md5(password.encode()).hexdigest()\n",
    },
    File {
        path: "app/admin.py",
        text: "def is_admin(headers):\n\
               \x20   return headers.get(\"X-Admin\") == \"yes\"\n",
    },
    File {
        path: "tests/test_auth.py",
        text: "from app.auth import hash_password\n\
               \n\
               \n\
               def test_hash_length():\n\
               \x20   assert len(hash_password(\"x\")) == 32\n",
    },
];

/// The client's Fix package, in the package's order.
pub const PACKAGE: &[Fix] = &[
    Fix {
        id: "Fix 1",
        repository: API,
        severity: Severity::Critical,
        title: "Order lookup builds its SQL by joining strings",
        finding_files: &["app/orders.py"],
        found_by: Some("SEC-NO-RAW-SQL-CONCAT-1"),
        changes: &[Change {
            path: "app/orders.py",
            find: "db.execute(\"SELECT * FROM orders WHERE id = \" + order_id)",
            replace: "db.execute(\"SELECT * FROM orders WHERE id = ?\", (order_id,))",
        }],
    },
    Fix {
        id: "Fix 2",
        repository: API,
        severity: Severity::High,
        title: "Passwords are hashed with MD5",
        finding_files: &["app/auth.py"],
        found_by: None,
        changes: &[
            Change {
                path: "app/auth.py",
                find: "hashlib.md5(password.encode()).hexdigest()",
                replace: "hashlib.sha256(password.encode()).hexdigest()",
            },
            // The existing test pinned the old hash's length: the builder edits it.
            Change {
                path: "tests/test_auth.py",
                find: "== 32",
                replace: "== 64",
            },
        ],
    },
    Fix {
        id: "Fix 3",
        repository: WEB,
        severity: Severity::Medium,
        title: "The cart total adds prices as floating point numbers",
        finding_files: &["src/cart.ts"],
        found_by: None,
        changes: &[
            Change {
                path: "src/money.ts",
                find: "export const CURRENCY = 'USD';\n",
                replace: "export const CURRENCY = 'USD';\n\
                          \n\
                          export function roundCents(value: number): number {\n\
                          \x20 return Math.round(value * 100) / 100;\n\
                          }\n",
            },
            Change {
                path: "src/cart.ts",
                find: "import { CURRENCY } from './money';",
                replace: "import { CURRENCY, roundCents } from './money';",
            },
            Change {
                path: "src/cart.ts",
                find: "return `${total} ${CURRENCY}`;",
                replace: "return `${roundCents(total)} ${CURRENCY}`;",
            },
        ],
    },
    Fix {
        id: "Fix 4",
        repository: WEB,
        severity: Severity::Medium,
        title: "Checkout accepts a negative amount",
        finding_files: &["src/checkout.ts"],
        found_by: None,
        changes: &[
            Change {
                path: "src/money.ts",
                find: "export const CURRENCY = 'USD';\n",
                replace: "export const CURRENCY = 'USD';\n\
                          \n\
                          export function isAmount(value: number): boolean {\n\
                          \x20 return Number.isFinite(value) && value >= 0;\n\
                          }\n",
            },
            Change {
                path: "src/checkout.ts",
                find: "export function checkout(email: string, amount: number) {\n",
                replace: "import { isAmount } from './money';\n\
                          \n\
                          export function checkout(email: string, amount: number) {\n\
                          \x20 if (!isAmount(amount)) throw new Error('amount');\n",
            },
        ],
    },
    Fix {
        id: "Fix 5",
        repository: WEB,
        severity: Severity::Low,
        title: "The order log writes the customer's email address",
        finding_files: &["src/logger.ts"],
        found_by: None,
        changes: &[Change {
            path: "src/logger.ts",
            find: "console.log('order', email, total);",
            replace: "console.log('order', total);",
        }],
    },
    Fix {
        id: "Fix 6",
        repository: WEB,
        severity: Severity::Low,
        title: "Errors are logged as information",
        finding_files: &["src/logger.ts"],
        found_by: None,
        changes: &[Change {
            path: "src/logger.ts",
            find: "console.log('error', err);",
            replace: "console.error('error', err);",
        }],
    },
    Fix {
        id: "Fix 7",
        repository: API,
        severity: Severity::Medium,
        title: "The admin check trusts a request header",
        finding_files: &["app/admin.py"],
        found_by: None,
        changes: &[Change {
            path: "app/admin.py",
            find: "return headers.get(\"X-Admin\") == \"yes\"",
            replace: "return False",
        }],
    },
];

/// The files of `repository` at the sealed inspection's commit.
pub fn files_of(repository: &str) -> &'static [File] {
    match repository {
        WEB => WEB_FILES,
        API => API_FILES,
        other => panic!("{other} is not a repository of {PROJECT}"),
    }
}

/// The Fix with `id`.
pub fn fix(id: &str) -> &'static Fix {
    PACKAGE
        .iter()
        .find(|f| f.id == id)
        .unwrap_or_else(|| panic!("{id} is not in the package"))
}

/// Whether `path` is a test file of the sample (the paths a builder may add to, but where an edit
/// of an existing file pauses the run for the owner).
pub fn is_test_file(path: &str) -> bool {
    path.starts_with("test/") || path.starts_with("tests/")
}
