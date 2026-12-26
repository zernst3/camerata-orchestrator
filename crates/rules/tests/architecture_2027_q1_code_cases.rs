//! One correct and one unsafe piece of code for each architecture rule whose correction changes what
//! is reported and that had none (#1221). With the pairs of `corpus_fix_architecture.rs` and the
//! small apps of `crates/checks/tests/fixtures/database_layer_apps/` they are the input of the run
//! with a real model that decides whether a rule lands. No model runs here: this test holds that
//! each unsafe case has a fault the rule names, that the correct case does not have it, and that no
//! case is left out. `shared.requirements.txt` is the `requirements.txt` the Python cases stand next
//! to, because one rule depends on the version of PyYAML.
//!
//! The pairs in `SILENT` hold no fault and end in `_right` and `_other`. They show code that a rule
//! leaves alone.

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
        named: "or in the database (`real`, `float4`, `float8`, `double precision`",
    },
    Case {
        rule: "ARCH-IDEMPOTENCY-KEYS-1",
        name: "idempotency",
        ext: "ts",
        allowed: "orders.put(\"/orders/:id/address\"",
        fault: "const charge = await charges.create(req.params.id);",
        named: "nothing on the server recognizes the repeat, so the customer pays twice",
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
        named: "a foreign-key column with no index in the final schema",
    },
    Case {
        rule: "ARCH-BOUNDARY-VALIDATION-1",
        name: "boundary_validation",
        ext: "ts",
        allowed: "throw new Error(\"insufficient funds\")",
        fault: "req.body as Transfer",
        named: "no validation step runs before that",
    },
    Case {
        rule: "ARCH-NO-STORE-SENSITIVE-RESPONSES-1",
        name: "no_store",
        ext: "ts",
        allowed: "\"Cache-Control\", \"no-store\"",
        fault: "\"private, no-cache, max-age=0\"",
        named: "a GET response with a secret, or with especially sensitive data such as health, bank or identity document data, that the browser may keep because nothing marks it `no-store`",
    },
    Case {
        rule: "SEC-NO-UNSAFE-DESERIALIZATION-1",
        name: "yaml_loader",
        ext: "py",
        allowed: "Loader=yaml.SafeLoader",
        fault: "Loader=yaml.FullLoader",
        named: "FullLoader on data from outside, also where PyYAML 5 takes it because no loader is named, is a fault too, as grave as the others before PyYAML 5.4 and medium from 5.4 on",
    },
    Case {
        rule: "ARCH-STRUCTURED-ERRORS-1",
        name: "error_shapes",
        ext: "ts",
        allowed: "{ error: \"Another team has this name.\" }",
        fault: "{ message: \"Another team has this name.\" }",
        named: "endpoints of one API put the error in different places and the code that reads it expects only one of them, so the user sees an empty or a wrong message",
    },
    Case {
        rule: "UI-UTC-DATES-1",
        name: "receipt_time",
        ext: "ts",
        allowed: "timeZone: \"UTC\", timeZoneName: \"short\"",
        fault: "order.paidAt.toLocaleString(\"en-US\");",
        named: "formats a time with no time zone given, so the server's own setting decides",
    },
    Case {
        rule: "ARCH-UTC-TIMESTAMPS-1",
        name: "meeting_time",
        ext: "tsx",
        allowed: "startsAt: new Date(startsAt).toISOString()",
        fault: "schedule({ title, startsAt })",
        named: "the text of a `datetime-local` field that the server reads as if the user were in the server's zone",
    },
    Case {
        rule: "UI-QUERY-LIBRARY-1",
        name: "mixed_loading",
        ext: "tsx",
        allowed: "const { data: projects = [] } = useQuery({",
        fault: ".then((loaded) => current && setProjects(loaded))",
        named: "the same kind of data loaded by hand (`useEffect`, `fetch` and `useState`) in some components and through the library in others",
    },
    Case {
        rule: "ARCH-REPO-RETURNS-DOMAIN-1",
        name: "closed_session",
        ext: "py",
        allowed: "options=[joinedload(Order.customer)]",
        fault: "return session.get(Order, order_id)
",
        named: "a method opens a session, closes it and returns an ORM object whose related data the caller then reads for the first time",
    },
    Case {
        rule: "ARCH-SERVICE-DI-1",
        name: "second_pool",
        ext: "ts",
        allowed: "class InvoiceService {
  async openInvoices",
        fault: "private readonly pool = new Pool(",
        named: "to the same database for which the app already has one: each pool holds its own connections",
    },
];

/// A pair that holds no fault: the rule accepts the code of the `_other` file too, or that file alone
/// doesn't show enough to judge it. Neither file may be reported.
struct Silent {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_other.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the `_right` file has.
    allowed: &'static str,
    /// Code only the `_other` file has.
    other: &'static str,
    /// The words by which the rule leaves the `_other` file alone.
    accepted: &'static str,
    /// What the rule still reports beside it.
    still_a_fault: &'static str,
}

const SILENT: &[Silent] = &[
    // Two endpoints answer in two shapes, and no code that reads them is there.
    Silent {
        rule: "ARCH-STRUCTURED-ERRORS-1",
        name: "structured_errors",
        ext: "ts",
        allowed: ".type(\"application/problem+json\")",
        other: ".send(\"No such user\")",
        accepted: "When the callers aren't in the code you can see",
        still_a_fault: "endpoints of one API put the error in different places and the code that reads it expects only one of them",
    },
    // Nothing shows whether the server or the browser formats the time.
    Silent {
        rule: "UI-UTC-DATES-1",
        name: "dates",
        ext: "tsx",
        allowed: "visit.priceCents / 100).toLocaleString(\"en-US\"",
        other: "new Date(visit.bookedAtUtc).toLocaleString()",
        accepted: "When the code doesn't show where it runs or what the value holds, the answer is \"not determined\"",
        still_a_fault: "Text is formatted on the server with no time zone given, so people see the server's clock",
    },
    // The time has no zone, and nothing shows who reads it.
    Silent {
        rule: "ARCH-UTC-TIMESTAMPS-1",
        name: "timestamps",
        ext: "py",
        allowed: "zone: ZoneInfo",
        other: "paid_at=datetime.now()",
        accepted: "When the code doesn't show in which zone the other side writes or reads, the answer is \"not determined\"",
        still_a_fault: "A time without a zone is created as UTC or as the server's local time, and another part of the app reads or compares it as if it were in a different zone",
    },
    // One component loads by hand, and no other way stands beside it.
    Silent {
        rule: "UI-QUERY-LIBRARY-1",
        name: "query_library",
        ext: "tsx",
        allowed: "const order = await getOrder(id);",
        other: ".then(setOrder);",
        accepted: "A project with no query library that loads its data by hand in one consistent way has chosen another way and has no fault",
        still_a_fault: "the same kind of data loaded by hand (`useEffect`, `fetch` and `useState`) in some components and through the library in others",
    },
    // The repository returns the row of the database library.
    Silent {
        rule: "ARCH-REPO-RETURNS-DOMAIN-1",
        name: "repo_returns",
        ext: "cs",
        allowed: "public class Order\n",
        other: "Task<DataRow?> Find(Guid id);",
        accepted: "Row types of the database library, ORM classes, types of the app's own and a mix of them are all fine",
        still_a_fault: "a result that still needs a session or a connection that is already closed",
    },
    // The service opens a pool, and the shared one of the app isn't there.
    Silent {
        rule: "ARCH-SERVICE-DI-1",
        name: "service_di",
        ext: "ts",
        allowed: "import { db } from \"../lib/db\";",
        other: "new PostgresOrderRepository(",
        accepted: "When the code doesn't show whether two connections lead to the same database or two clients to the same account, the answer is \"not determined\"",
        still_a_fault: "to the same database for which the app already has one",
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

#[tokio::test]
async fn each_pair_without_a_fault_is_accepted_and_its_rule_still_names_one() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for pair in SILENT {
        let rule = corpus.get_by_id(pair.rule).expect(pair.rule);
        for words in [pair.accepted, pair.still_a_fault] {
            assert!(
                judged_text(rule).contains(words),
                "{}: does not say `{words}`",
                pair.rule
            );
        }
        let right = read(&format!("{}_right.{}", pair.name, pair.ext));
        let other = read(&format!("{}_other.{}", pair.name, pair.ext));
        assert!(right.contains(pair.allowed), "{}: right", pair.name);
        assert!(!right.contains(pair.other), "{}: right", pair.name);
        assert!(other.contains(pair.other), "{}: other", pair.name);
        assert!(!other.contains(pair.allowed), "{}: other", pair.name);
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
    for pair in SILENT {
        wanted.push(format!("{}_right.{}", pair.name, pair.ext));
        wanted.push(format!("{}_other.{}", pair.name, pair.ext));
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
