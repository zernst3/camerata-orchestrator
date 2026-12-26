//! One correct and one faulty piece of code for each of the 53 rules added in December 2026: the 15
//! rules for AI features (#1768), the 15 rules on how an app behaves (#1767) and the 23 general
//! rules (#1791). The correct piece
//! looks like the faulty one on purpose. No model runs here: this test holds that the rule names the
//! fault of the faulty piece and accepts the form of the correct one, that each form stands only in
//! its own piece and that no file is left out.
//!
//! A case with more than one file writes each path as a comment.

use camerata_rules::{corpus_path, load_corpus, Rule};
use std::path::PathBuf;

struct Case {
    rule: &'static str,
    /// The files are `<name>_right.<ext>` and `<name>_unsafe.<ext>`.
    name: &'static str,
    ext: &'static str,
    /// Code only the correct piece has.
    allowed: &'static str,
    /// Code only the faulty piece has.
    fault: &'static str,
    /// What the rule says about that fault.
    named: &'static str,
    /// The words by which the rule accepts the correct piece.
    accepted: &'static str,
}

const AI_APP: &[Case] = &[
    Case {
        rule: "AI-APP-ANSWER-FITS-APP-DATA-1",
        name: "answer_fits",
        ext: "ts",
        allowed: "order.totalCents !== bill.totalCents",
        fault: "bill.certainty < 0.9",
        named: "the amount of a bill that is never held against its order",
        accepted: "values that don't fit and go to a person while the others go on",
    },
    Case {
        rule: "AI-APP-DELETED-CONTENT-LEAVES-INDEX-1",
        name: "deleted_content",
        ext: "ts",
        allowed: "{ onDelete: \"cascade\" }",
        fault: "await index.namespace(doc.teamId).upsert(",
        named: "when nothing in the code removes that copy",
        accepted: "a foreign key with `ON DELETE CASCADE` from the passages to the document",
    },
    Case {
        rule: "AI-APP-ENDPOINT-CALLER-CHECK-1",
        name: "endpoint_caller",
        ext: "ts",
        allowed: "await limit.limit(session.user.id);",
        fault: "POST(req: Request) {\n  const { messages }",
        named: "calls a model on the app's account with no check of the caller or no limit for each caller",
        accepted: "a verified session or token together with a count for each user, team or network address",
    },
    Case {
        rule: "AI-APP-FAILURE-HANDLED-1",
        name: "failure_handled",
        ext: "ts",
        allowed: "answer.status === \"completed\" ? \"done\" : \"unfinished\"",
        fault: "status: \"done\",",
        named: "is saved, sent or acted on with no look at why it ended",
        accepted: "a name from a setting",
    },
    Case {
        rule: "AI-APP-MODEL-OUTPUT-CHECKED-1",
        name: "model_output",
        ext: "ts",
        allowed: "z.enum([\"sales\", \"refunds\"])",
        fault: "await pool.query(sql);",
        named: "as a whole database statement",
        accepted: "structured output with fixed choices, numbers or dates from which the code builds a query with parameters",
    },
    Case {
        rule: "AI-APP-MODEL-USE-BOUNDED-1",
        name: "model_use",
        ext: "ts",
        allowed: "new ToolLoopAgent({",
        fault: "while (true) {",
        named: "an agent loop that ends only when the model stops",
        accepted: "20 steps for `ToolLoopAgent`",
    },
    Case {
        rule: "AI-APP-NO-DANGEROUS-SETTINGS-1",
        name: "dangerous_settings",
        ext: "yml",
        allowed: "--allowedTools \"Read\" \"Edit\" \"Bash(npm test)\"",
        fault: "--dangerously-skip-permissions",
        named: "`--dangerously-skip-permissions` in a script",
        accepted: "allow rules for named commands",
    },
    Case {
        rule: "AI-APP-ONE-EMBEDDING-MODEL-1",
        name: "embedding_model",
        ext: "ts",
        allowed: "create({ ...embedding, input: question })",
        fault: "model: \"text-embedding-3-small\"",
        named: "an index that code fills with one model and searches with another",
        accepted: "one constant, setting or function that both sides use",
    },
    Case {
        rule: "AI-APP-OUTSIDE-TEXT-IS-DATA-1",
        name: "outside_text",
        ext: "ts",
        allowed: "<documents>${documents}</documents>",
        fault: "Use these documents:\\n${documents}`",
        named: "an uploaded document, a web page, an email, a review or a stored text that customers or strangers can write, put into a `system` or `developer` message",
        accepted: "the name, company or profile of the user who makes this call",
    },
    Case {
        rule: "AI-APP-PRIVACY-NOTICE-NAMES-AI-1",
        name: "privacy_notice",
        ext: "tsx",
        allowed: "Companies that provide our AI features process the messages",
        fault: "We share your data only with Stripe for payments and with our hosting company.",
        named: "which has neither the provider's name nor a kind of recipient that fits it",
        accepted: "a named kind, such as \"companies that provide our AI features\"",
    },
    Case {
        rule: "AI-APP-PROMPT-DATA-MINIMAL-1",
        name: "prompt_data",
        ext: "ts",
        allowed: ".select({ firstName: customers.firstName, plan: customers.plan, renewsOn: customers.renewsOn })",
        fault: "await db.select().from(customers)",
        named: "whole records of people sent to an outside AI provider when the task uses only a few fields",
        accepted: "fields picked by name, or a query that selects only such columns",
    },
    Case {
        rule: "AI-APP-SEARCH-SCOPED-1",
        name: "search_scoped",
        ext: "ts",
        allowed: "index.namespace(orgId).query(",
        fault: "supabaseAdmin.rpc(\"match_sections\"",
        named: "a database function such as `match_documents` that takes no owner and runs with a key that passes by row level security",
        accepted: "a namespace, a collection or a store for each customer, chosen from the session",
    },
    Case {
        rule: "AI-APP-THREE-RISKS-APART-1",
        name: "three_risks",
        ext: "ts",
        allowed: "createDraft: createDraft(owner)",
        fault: "sendEmail: sendEmail(owner)",
        named: "in which outside text, private data and an action meet with no person in between",
        accepted: "an action fixed in code to a place private to the user, such as a draft",
    },
    Case {
        rule: "AI-APP-TOOLS-ACT-AS-USER-1",
        name: "tools_act_as_user",
        ext: "ts",
        allowed: ".eq(\"customer_id\", session.customerId)",
        fault: ".eq(\"customer_id\", customerId)",
        named: "takes the id of the user, the customer or the record from the model with nothing that ties it to the person in the session",
        accepted: "an id from the model in a query that is also limited to the session's user or team",
    },
    Case {
        rule: "AI-APP-TOOLS-ASK-FIRST-1",
        name: "tools_ask_first",
        ext: "ts",
        allowed: ".set({ deletedAt: new Date() })",
        fault: "if (!confirmed) return",
        named: "when the model itself fills an argument such as `confirmed: true`",
        accepted: "a trash, an archive or a change that can be restored",
    },
];

const APP_BEHAVIOR: &[Case] = &[
    Case {
        rule: "ARCH-CACHE-REFRESH-1",
        name: "cache_refresh",
        ext: "tsx",
        allowed: "redirect(\"/projects\");",
        fault: "mutationFn: createProject,",
        named: "a TanStack Query, SWR, RTK Query or Apollo entry that is neither invalidated nor updated",
        accepted: "There a Server Action has to call `revalidatePath`, `updateTag`, `refresh`, `redirect`",
    },
    Case {
        rule: "ARCH-CACHE-SCOPE-1",
        name: "cache_scope",
        ext: "ts",
        allowed: "(userId: string) => db.invoice.findMany(",
        fault: "() => db.invoice.findMany({ where: { userId: user.id }",
        named: "`unstable_cache(() => getOrders(userId), ['orders'])` with `userId` from outside the function",
        accepted: "an id passed as an argument of `unstable_cache` or `lru_cache`, because arguments are part of the key",
    },
    Case {
        rule: "ARCH-ERROR-REPORTING-1",
        name: "error_reporting",
        ext: "py",
        allowed: "ADMINS = [(\"Team\", os.environ[\"ALERT_EMAIL\"])]",
        fault: "print(\"checkout failed\", error)",
        named: "`console.error` or `print` on a host that keeps its output for only hours or days, such as Vercel, is no such way",
        accepted: "Django with `ADMINS` and email set up",
    },
    Case {
        rule: "ARCH-EXTERNAL-SERVICE-ONE-PLACE-1",
        name: "external_service",
        ext: "ts",
        allowed: "createClient(env.SUPABASE_URL, env.SUPABASE_SECRET_KEY",
        fault: "await fetch(\"https://api.resend.com/emails\", {",
        named: "three or more files write their requests by hand, with the address, the headers and the handling of errors repeated and not the same",
        accepted: "the browser, server, proxy and admin clients of Supabase",
    },
    Case {
        rule: "ARCH-FILTER-IN-DATABASE-1",
        name: "filter_in_database",
        ext: "ts",
        allowed: "prisma.orderLine.findMany(",
        fault: "data.reduce((sum, o) => sum + o.total_cents, 0)",
        named: "when a total or a count is made from a read that a platform cuts off without saying so (1,000 rows by default on Supabase)",
        accepted: "the lines of one order",
    },
    Case {
        rule: "ARCH-LOAD-IN-STEPS-1",
        name: "load_in_steps",
        ext: "tsx",
        allowed: "customerId={order.customerId}",
        fault: "<Comments postId={id} />",
        named: "whose own request needs nothing from that answer, because the id was already in the address",
        accepted: "a request that needs a value from the answer before it",
    },
    Case {
        rule: "ARCH-MAIN-PATH-COMPLETE-1",
        name: "main_path",
        ext: "tsx",
        allowed: "<form action={saveProfile}>",
        fault: "toast.success(\"Profile saved\");",
        named: "a success message although nothing was sent or stored (`toast.success('Saved')` with no call before it",
        accepted: "a form that sends itself to its `action` or to a form service, and the button inside it",
    },
    Case {
        rule: "ARCH-OUTBOUND-ADDRESS-CHECKED-1",
        name: "outbound_address",
        ext: "ts",
        allowed: "https://api.github.com/repos/acme/",
        fault: "await fetch(url,",
        named: "a check that the text is a URL (`z.url()`)",
        accepted: "a fixed host with a value from the request only in the path or the query",
    },
    Case {
        rule: "ARCH-PATH-STAYS-IN-FOLDER-1",
        name: "path_in_folder",
        ext: "ts",
        allowed: "{ root: MANUALS }",
        fault: "path.join(MANUALS, name)",
        named: "`path.join` or `path.normalize` alone",
        accepted: "`res.sendFile(name, { root })`",
    },
    Case {
        rule: "ARCH-PAYMENT-MATCHES-ORDER-1",
        name: "payment_matches",
        ext: "ts",
        allowed: "await markPaid(session.metadata.orderId)",
        fault: "await markPaid(String(req.query.order))",
        named: "it marks the order that the request names",
        accepted: "through an id in `metadata` or `client_reference_id` that the server set itself, also without a comparison of the amount",
    },
    Case {
        rule: "ARCH-PRIVILEGED-FIELD-WRITE-1",
        name: "privileged_field",
        ext: "sql",
        allowed: "create table admins (",
        fault: "role text not null default 'member'",
        named: "lets people insert or update their own row in a table with such a field and compares only whose row it is",
        accepted: "roles or plans in a table that people can't write to",
    },
    Case {
        rule: "UI-DOUBLE-SUBMIT-1",
        name: "double_submit",
        ext: "tsx",
        allowed: "await db.invitation.upsert({",
        fault: "await db.booking.create({ data: { userId, slotId } });",
        named: "a control that stays usable while its request runs, when the server creates a new record for each request that arrives",
        accepted: "a server that recognizes the repeat, by a unique constraint, an upsert",
    },
    Case {
        rule: "UI-ERROR-BOUNDARY-1",
        name: "error_boundary",
        ext: "tsx",
        allowed: "errorElement: <SomethingWentWrong />,",
        fault: "<BrowserRouter>",
        named: "no `ErrorBoundary` or `errorElement` on a route in React Router",
        accepted: "one boundary at the root, also when no other part has one",
    },
    Case {
        rule: "UI-OPTIMISTIC-UNDO-1",
        name: "optimistic_undo",
        ext: "tsx",
        allowed: "optimisticData: tasks.filter(",
        fault: "await supabase.from(\"tasks\").delete().eq(\"id\", id);",
        named: "A `catch` is no failure path when the client returns its errors as a value, as Supabase does",
        accepted: "`mutate` in SWR with `optimisticData`, unless `rollbackOnError` is false",
    },
    Case {
        rule: "UI-STALE-RESPONSE-1",
        name: "stale_response",
        ext: "tsx",
        allowed: "queryKey: [\"customers\", text],",
        fault: ".then(setCustomers)",
        named: "A debounce alone doesn't close it, because a slow first request still overlaps",
        accepted: "when the changing value is part of the key",
    },
];

/// The 17 general rules and the six that came out of the parked rules (#1791).
const GENERAL: &[Case] = &[
    Case {
        rule: "ARCH-BOUNDED-WORK-1",
        name: "bounded_work",
        ext: "py",
        allowed: "async with at_once:",
        fault: "*[mailer.send(s.email",
        named: "for each item of a list that grows with the customers, all started at once",
        accepted: "items in groups, with `p-limit`, a semaphore",
    },
    Case {
        rule: "ARCH-CANCEL-ABANDONED-WORK-1",
        name: "abandoned_work",
        ext: "ts",
        allowed: "req.on(\"close\", () => {",
        fault: "while (true) {",
        named: "an endless loop that asks the database for news",
        accepted: "that stops what was started",
    },
    Case {
        rule: "ARCH-CONFIG-CHECKED-AT-START-1",
        name: "config_checked",
        ext: "ts",
        allowed: ".parse(process.env);",
        fault: "process.env.APP_URL || \"http://localhost:3000\"",
        named: "because live code goes on with a made-up value",
        accepted: "a schema or a settings class with required fields",
    },
    Case {
        rule: "ARCH-GENERATED-CODE-1",
        name: "generated_code",
        ext: "ts",
        allowed: "Row & { label: string }",
        fault: "label?: string",
        named: "A generated file holds a hand edit that the next run wipes out",
        accepted: "a file of the app's own that wraps or extends generated types",
    },
    Case {
        rule: "ARCH-GRACEFUL-SHUTDOWN-1",
        name: "graceful_shutdown",
        ext: "ts",
        allowed: "server.close(() => process.exit(0));",
        fault: "logger.info(\"stopping\");\n  process.exit(0);",
        named: "calls `process.exit()` or `sys.exit()` without waiting for the running requests",
        accepted: "`server.close()` followed by the exit, with an upper time",
    },
    Case {
        rule: "ARCH-MISSING-VALUE-1",
        name: "missing_value",
        ext: "tsx",
        allowed: "if (!invite) return notFound();",
        fault: "if (error) throw error;\n  return <h1>",
        named: "code that uses the result as if it were always there",
        accepted: "`if (!user) return notFound()`",
    },
    Case {
        rule: "ARCH-NO-IMPORT-CYCLES-1",
        name: "import_cycles",
        ext: "py",
        allowed: "if TYPE_CHECKING:",
        fault: "# app/models/customer.py\nfrom app.models.order import Order",
        named: "a chain of imports that comes back to its first file",
        accepted: "an import under `if TYPE_CHECKING:`",
    },
    Case {
        rule: "ARCH-NO-SURPRISE-MUTATION-1",
        name: "surprise_mutation",
        ext: "tsx",
        allowed: "next.push(item);",
        fault: "items.push(item);",
        named: "React state or props that are edited and not replaced",
        accepted: "a list or an object that the function has made itself, also after `map`",
    },
    Case {
        rule: "ARCH-NO-TEST-BRANCH-1",
        name: "no_test_branch",
        ext: "ts",
        allowed: "process.env.NODE_ENV !== \"test\") app.listen(3000)",
        fault: "req.headers.get(\"x-e2e\") === \"1\"",
        named: "Something from outside sets it off: a header",
        accepted: "a test run that doesn't start the server",
    },
    Case {
        rule: "ARCH-OBSERVABILITY-LOG-LEVELS-1",
        name: "log_levels",
        ext: "py",
        allowed: "logger.exception(",
        fault: "print(e)",
        named: "whose errors go out only as loose text",
        accepted: "Python's `logging` in any form, also without settings of its own",
    },
    Case {
        rule: "ARCH-READ-NEEDED-COLUMNS-1",
        name: "needed_columns",
        ext: "tsx",
        allowed: "post.body.slice(0, 160)",
        fault: "pdf: Buffer;",
        named: "that loads a large column with every row while all code that gets the rows reads only the others",
        accepted: "a column that the code reads later in the same work, also for a short extract",
    },
    Case {
        rule: "ARCH-REQUEST-DATA-ISOLATION-1",
        name: "request_data",
        ext: "ts",
        allowed: "new AsyncLocalStorage<",
        fault: "this.user = user;",
        named: "a field of an object that is created once",
        accepted: "`AsyncLocalStorage` and `contextvars`",
    },
    Case {
        rule: "ARCH-REQUEST-LIMITS-1",
        name: "request_limits",
        ext: "ts",
        allowed: "limits: { fileSize:",
        fault: "multer.memoryStorage()",
        named: "multer without `limits.fileSize`",
        accepted: "a higher limit on one route that needs it, such as 200 MB for videos",
    },
    Case {
        rule: "ARCH-TYPES-SAY-WHAT-1",
        name: "types_say_what",
        ext: "ts",
        allowed: "references auth.users (id)",
        fault: "cancelSubscription(\"closed by customer\"",
        named: "Arguments of the same type are in the wrong order",
        accepted: "`profiles.id`, which holds the id of the user in many Supabase projects",
    },
    Case {
        rule: "STYLE-SMALL-UNITS-1",
        name: "small_units",
        ext: "ts",
        allowed: "includeArchived = false",
        fault: "class ImageCdn implements StorageProvider",
        named: "at least two of them hold a method that only throws \"not implemented\"",
        accepted: "options that vary one job, such as `includeDeleted`",
    },
    Case {
        rule: "TESTING-DOC-EXAMPLES-RUN-1",
        name: "doc_examples",
        ext: "md",
        allowed: "import { toSlug } from \"slug-tools\";",
        fault: "import { slugify } from \"slug-tools\";",
        named: "it imports a name that the package doesn't export",
        accepted: "an example that fits the code, also when no test runs it",
    },
    Case {
        rule: "TESTING-FAILED-CHECK-SHOWS-VALUES-1",
        name: "check_shows_values",
        ext: "ts",
        allowed: "expect(user.locked).toBe(true);",
        fault: "expect(cart.total === 90).toBe(true);",
        named: "working out the comparison first and checking only its result",
        accepted: "a condition for which the library has no ready check, such as one with `some()`",
    },
    Case {
        rule: "TESTING-FILES-FOUND-1",
        name: "test_files_found",
        ext: "ts",
        allowed: "\"test:e2e\": \"playwright test\"",
        fault: "include: [\"tests/**/*.test.ts\"]",
        named: "`src/pay.test.ts` when `include` is only `['tests/**/*.test.ts']`",
        accepted: "such as browser tests for Playwright that Jest leaves out",
    },
    Case {
        rule: "UI-DOWNLOAD-NEEDED-CODE-1",
        name: "needed_code",
        ext: "tsx",
        allowed: "await import(\"xlsx\")",
        fault: "import * as XLSX from \"xlsx\";",
        named: "the router imports all pages at the top, so that a chart in the admin area comes with the landing page",
        accepted: "`import()` in a click handler",
    },
    Case {
        rule: "UI-PUBLIC-PAGES-IN-HTML-1",
        name: "public_pages",
        ext: "tsx",
        allowed: "\"use client\";",
        fault: "document.getElementById(\"root\")!",
        named: "a page that loads its article or product in `useEffect`, `onMounted` or `useQuery` with nothing loaded beforehand",
        accepted: "a page with `'use client'` whose text stands in the component",
    },
    Case {
        rule: "UI-SHARED-STATE-1",
        name: "shared_state",
        ext: "tsx",
        allowed: "dispatch(addressSaved(address))",
        fault: "setCartCount((count) => count + 1);",
        named: "the same fact in two shared places that the code writes separately",
        accepted: "a copy that a form edits and hands back when it is saved",
    },
    Case {
        rule: "UI-SIDE-EFFECTS-1",
        name: "side_effects",
        ext: "tsx",
        allowed: "function toggle() {",
        fault: "useState(false);\n  fetch(",
        named: "starts while the body of a client component or a hook runs",
        accepted: "a handler such as `onClick` or `onSubmit`, also one that is defined in the body",
    },
    Case {
        rule: "UI-STABLE-LIST-KEYS-1",
        name: "list_keys",
        ext: "vue",
        allowed: ":key=\"line.id\"",
        fault: ":key=\"i\"",
        named: "a row that is tied to its position",
        accepted: "an id that is made once when the item is created, by a counter or `crypto.randomUUID()`",
    },
];

/// The folder of each group and its cases.
const GROUPS: &[(&str, &[Case])] = &[
    ("corpus_fix_ai_app", AI_APP),
    ("corpus_fix_app_behavior", APP_BEHAVIOR),
    ("corpus_fix_general", GENERAL),
];

fn folder(group: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(group)
}

fn read(group: &str, file: &str) -> String {
    std::fs::read_to_string(folder(group).join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn files(group: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder(group))
        .expect("the folder")
        .map(|e| {
            let name = e.expect("an entry").file_name();
            name.into_string().expect("a file name in UTF-8")
        })
        .collect();
    found.sort();
    found
}

/// The directive of the default option, the only text of a rule that the reviewer judges by.
fn directive(rule: &Rule) -> &str {
    &rule
        .resolved_option(None)
        .unwrap_or_else(|| panic!("{}: has a default", rule.id.0))
        .directive
}

#[tokio::test]
async fn each_rule_names_the_fault_and_accepts_the_correct_lookalike() {
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    for (group, cases) in GROUPS {
        for case in *cases {
            let rule = corpus.get_by_id(case.rule).expect(case.rule);
            for words in [case.named, case.accepted] {
                assert!(
                    directive(rule).contains(words),
                    "{}: does not say `{words}`",
                    case.rule
                );
            }
            let right = read(group, &format!("{}_right.{}", case.name, case.ext));
            let faulty = read(group, &format!("{}_unsafe.{}", case.name, case.ext));
            assert!(right.contains(case.allowed), "{}: right", case.name);
            assert!(!right.contains(case.fault), "{}: right", case.name);
            assert!(faulty.contains(case.fault), "{}: unsafe", case.name);
            assert!(!faulty.contains(case.allowed), "{}: unsafe", case.name);
        }
    }
}

/// A rule for AI features has its pair here, and so does each rule on the way an app behaves.
#[tokio::test]
async fn every_ai_rule_that_the_reviewer_judges_has_a_pair() {
    // Found by a mechanical check, with its cases in the keyed sample app of the checks crate.
    const CHECKED_BY_CODE: &str = "AI-APP-NO-BROWSER-PROVIDER-CALLS-1";
    let corpus = load_corpus(&corpus_path()).await.expect("the corpus loads");
    let mut wanted: Vec<&str> = corpus
        .iter()
        .map(|r| r.id.0.as_str())
        .filter(|id| id.starts_with("AI-APP-") && *id != CHECKED_BY_CODE)
        .collect();
    let mut paired: Vec<&str> = AI_APP.iter().map(|c| c.rule).collect();
    wanted.sort_unstable();
    paired.sort_unstable();
    assert_eq!(paired, wanted);
}

#[test]
fn every_file_belongs_to_a_case() {
    for (group, cases) in GROUPS {
        let mut wanted: Vec<String> = cases
            .iter()
            .flat_map(|c| ["right", "unsafe"].map(|kind| format!("{}_{kind}.{}", c.name, c.ext)))
            .collect();
        wanted.sort();
        assert_eq!(files(group), wanted, "{group}");
    }
}

/// The code has to show why a case is correct. A comment may only name the file that comes next.
#[test]
fn a_comment_in_a_case_only_names_a_file() {
    for (group, _) in GROUPS {
        for file in files(group) {
            for line in read(group, &file).lines() {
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
}
