//! One correct and one unsafe piece of code for each architecture rule whose correction changes what
//! is reported and that had none (#1221). With the pairs of `corpus_fix_architecture.rs` and the
//! small apps of `crates/checks/tests/fixtures/database_layer_apps/` they are the input of the run
//! with a real model that decides whether a rule lands. No model runs here: this test holds that
//! each unsafe case has a fault the rule names, that the correct case does not have it, and that no
//! case is left out. `shared.requirements.txt` is the `requirements.txt` the Python cases stand next
//! to, because one rule depends on the version of PyYAML.

use camerata_rules::{corpus_path, load_corpus, Rule};
use std::path::PathBuf;

struct Case {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_unsafe.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the correct case has: the safe form.
    allowed: &'static str,
    /// Code only the unsafe case has.
    fault: &'static str,
    /// What the rule says about that fault.
    named: &'static str,
}

const CASES: &[Case] = &[
    Case {
        rule: "ARCH-EXACT-DECIMALS-1",
        name: "exact_decimals",
        ext: "ts",
        allowed: "total_cents integer not null",
        fault: "total double precision not null",
        named: "never by binary floating-point (f64, double, Number, etc.)",
    },
    Case {
        rule: "ARCH-IDEMPOTENCY-KEYS-1",
        name: "idempotency",
        ext: "ts",
        allowed: "orders.put(\"/orders/:id/address\"",
        fault: "await emails.sendReceipt(req.params.id)",
        named: "only when each repeated call triggers a new external effect, such as another charge, email or job",
    },
    Case {
        rule: "ARCH-STRUCTURED-ERRORS-1",
        name: "structured_errors",
        ext: "ts",
        allowed: ".type(\"application/problem+json\")",
        fault: ".send(\"No such user\")",
        named: "each endpoint defines its own custom error response shape",
    },
    Case {
        rule: "ARCH-NO-LEAKY-ERROR-DETAILS-1",
        name: "error_details",
        ext: "cs",
        allowed: "app.UseDeveloperExceptionPage();",
        fault: "new { error.Message, error.StackTrace }",
        named: "serializes the caught exception's own message, stack trace or database driver error text directly into the HTTP response body",
    },
    Case {
        rule: "SQL-DB-INDEX-1",
        name: "fk_index",
        ext: "sql",
        allowed: "primary key (order_id, product_id)",
        fault: "id uuid primary key default",
        named: "When a migration adds a foreign-key column, the same migration adds an index on it",
    },
    Case {
        rule: "UI-UTC-DATES-1",
        name: "dates",
        ext: "tsx",
        allowed: "visit.priceCents / 100).toLocaleString(\"en-US\"",
        fault: "new Date(visit.bookedAtUtc).toLocaleString()",
        named: "formats dates inline at each call site using the platform's locale-aware formatting (toLocaleString",
    },
    Case {
        rule: "ARCH-UTC-TIMESTAMPS-1",
        name: "timestamps",
        ext: "py",
        allowed: "zone: ZoneInfo",
        fault: "paid_at=datetime.now()",
        named: "the domain holds timestamps as naive (timezone-less) values",
    },
    Case {
        rule: "ARCH-BOUNDARY-VALIDATION-1",
        name: "boundary_validation",
        ext: "ts",
        allowed: "throw new Error(\"insufficient funds\")",
        fault: "req.body as Transfer",
        named: "no validation step runs at the controller boundary",
    },
    Case {
        rule: "UI-QUERY-LIBRARY-1",
        name: "query_library",
        ext: "tsx",
        allowed: "const order = await getOrder(id);",
        fault: ".then(setOrder);",
        named: "manual useState plus useEffect plus fetch",
    },
    Case {
        rule: "ARCH-NO-STORE-SENSITIVE-RESPONSES-1",
        name: "no_store",
        ext: "ts",
        allowed: "\"Cache-Control\", \"no-store\"",
        fault: "\"private, no-cache, max-age=0\"",
        named: "A header with private, no-cache or max-age=0 without no-store is not enough",
    },
    Case {
        rule: "SEC-NO-UNSAFE-DESERIALIZATION-1",
        name: "yaml_loader",
        ext: "py",
        allowed: "Loader=yaml.SafeLoader",
        fault: "Loader=yaml.FullLoader",
        named: "with FullLoader only where the project uses a PyYAML version older than 5.4",
    },
    Case {
        rule: "ARCH-REPO-RETURNS-DOMAIN-1",
        name: "repo_returns",
        ext: "cs",
        allowed: "public class Order\n",
        fault: "Task<DataRow?> Find(Guid id);",
        named: "return a type of the persistence library (a row, a query result",
    },
    Case {
        rule: "ARCH-SERVICE-DI-1",
        name: "service_di",
        ext: "ts",
        allowed: "import { db } from \"../lib/db\";",
        fault: "new PostgresOrderRepository(",
        named: "Each service constructs the concrete repository it needs directly",
    },
];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus_fix_architecture")
}

fn read(file: &str) -> String {
    std::fs::read_to_string(folder().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Everything of `rule` that an inspection hands to the model.
fn judged_text(rule: &Rule) -> String {
    let mut text = vec![rule.title.clone()];
    text.extend(rule.qualifies().map(str::to_string));
    for option in &rule.options {
        text.push(option.label.clone());
        text.push(option.directive.clone());
    }
    // The texts wrap their lines, so a phrase is looked for with one space between two words.
    text.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
async fn each_unsafe_case_has_a_fault_its_rule_names_and_the_correct_case_does_not() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for case in CASES {
        let rule = corpus.get_by_id(case.rule).expect(case.rule);
        assert!(
            judged_text(rule).contains(case.named),
            "{}: does not say `{}`",
            case.rule,
            case.named
        );
        let right = read(&format!("{}_right.{}", case.name, case.ext));
        let faulty = read(&format!("{}_unsafe.{}", case.name, case.ext));
        assert!(right.contains(case.allowed), "{}: right", case.name);
        assert!(!right.contains(case.fault), "{}: right", case.name);
        assert!(faulty.contains(case.fault), "{}: unsafe", case.name);
        assert!(!faulty.contains(case.allowed), "{}: unsafe", case.name);
    }
}

#[test]
fn every_file_belongs_to_a_case() {
    // The four pairs that `corpus_fix_architecture.rs` reads.
    let mut wanted: Vec<String> = [
        "shared.requirements.txt",
        "login_less_safe_setting_unsafe.ts",
        "login_library_default_right.ts",
        "login_other_library_default_right.ts",
        "login_own_copy_unsafe.ts",
        "rotation_default_right.toml",
        "rotation_off_unsafe.toml",
        "yen_right.ts",
        "yen_unsafe.ts",
    ]
    .map(str::to_string)
    .to_vec();
    for case in CASES {
        wanted.push(format!("{}_right.{}", case.name, case.ext));
        wanted.push(format!("{}_unsafe.{}", case.name, case.ext));
    }
    let mut found: Vec<String> = std::fs::read_dir(folder())
        .expect("the folder")
        .map(|e| e.expect("an entry").file_name().into_string().unwrap())
        .collect();
    wanted.sort();
    found.sort();
    assert_eq!(found, wanted);
}

/// The code has to show why a case is correct. A comment may only name the file that comes next, so
/// that a model never takes the answer from a sentence no code holds.
#[test]
fn a_comment_in_a_case_only_names_a_file() {
    for entry in std::fs::read_dir(folder()).expect("the folder") {
        let file = entry.expect("an entry").file_name().into_string().unwrap();
        for line in read(&file).lines() {
            let line = format!(" {}", line.trim());
            for sign in [" // ", " # ", " -- ", " /*", " {/*", " <!--"] {
                if let Some((_, comment)) = line.split_once(sign) {
                    let names_a_file = comment.contains('.') && !comment.contains(' ');
                    assert!(names_a_file, "{file}: `{}`", line.trim());
                }
            }
        }
    }
}
