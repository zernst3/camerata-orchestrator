//! The checker's fixtures: each shape's positives, and each guard's safe twins with a control.

use super::*;

fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn run(f: &[(String, String)]) -> Vec<ArchViolation> {
    SharedConstantChecker.check(&RepoView {
        spec: "test/repo",
        files: f,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn run_pairs(pairs: Vec<(&str, &str)>) -> Vec<ArchViolation> {
    run(&files(pairs))
}

// ── positives ──────────────────────────────────────────────────────────────

#[test]
fn kebab_queue_name_bare_in_two_files_is_flagged() {
    let v = run_pairs(vec![
        ("src/api/orders.ts", "publish('orders-high', msg);\n"),
        ("src/worker/consume.ts", "subscribe('orders-high', h);\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].rule_id, RULE_SHARED_CONSTANT);
    assert_eq!(v[0].object.as_deref(), Some("orders-high"));
    assert_eq!(v[0].file, "src/api/orders.ts");
    assert_eq!(v[0].line, 1);
    assert_eq!(v[0].severity, SEVERITY_MEDIUM);
    let m = &v[0].message;
    for needle in [
        "src/api/orders.ts:1",
        "src/worker/consume.ts:1",
        "bare literal in 2 files",
        "one home",
    ] {
        assert!(m.contains(needle), "{needle} missing: {m}");
    }
}

#[test]
fn colon_channel_name_across_three_files_lists_all_locations() {
    let v = run_pairs(vec![
        ("src/a.ts", "emit('user:signup');\non('user:signup', h);\n"),
        ("src/b.ts", "\nemit('user:signup');\n"),
        ("src/c.ts", "\n\non('user:signup', h);\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    let m = &v[0].message;
    for needle in [
        "bare literal in 3 files",
        "src/a.ts:1",
        "src/b.ts:2",
        "src/c.ts:3",
    ] {
        assert!(m.contains(needle), "{needle} missing: {m}");
    }
}

#[test]
fn route_template_bare_in_client_and_server_is_correct() {
    let v = run_pairs(vec![
        ("src/client/api.ts", "fetch('/api/v1/orders');\n"),
        ("src/server/routes.ts", "router.get('/api/v1/orders', h);\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn route_in_python_decorator_is_correct() {
    let v = run_pairs(vec![
        (
            "app/orders.py",
            "@app.route('/api/v1/orders')\ndef orders():\n    pass\n",
        ),
        ("app/client.py", "client.get('/api/v1/orders')\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn route_in_rust_attribute_is_correct() {
    let v = run_pairs(vec![
        ("src/a.rs", "#[get(\"/api/v1/orders\")]\nasync fn a() {}\n"),
        ("src/b.rs", "fn b() { client.get(\"/api/v1/orders\"); }\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn screaming_snake_action_type_without_a_union_is_flagged() {
    let v = run_pairs(vec![
        (
            "src/actions.ts",
            "export function add() { return { type: 'ADD_TODO' }; }\n",
        ),
        (
            "src/reducer.ts",
            "switch (a.type) { case 'ADD_TODO': break; }\n",
        ),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].object.as_deref(), Some("ADD_TODO"));
}

#[test]
fn decimal_rate_in_arithmetic_in_two_files_is_flagged() {
    let v = run_pairs(vec![
        ("src/cart.ts", "const t = total * 0.12;\n"),
        ("src/invoice.ts", "const t = subtotal * 0.12;\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].object.as_deref(), Some("0.12"));
}

#[test]
fn number_spellings_normalize_to_one_value() {
    let v = run_pairs(vec![
        ("src/cart.ts", "const t = total * .12;\n"),
        ("src/invoice.ts", "const t = subtotal * 0.120;\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].object.as_deref(), Some("0.12"));
}

#[test]
fn existing_home_with_one_bare_copy_elsewhere_is_flagged() {
    let v = run_pairs(vec![
        (
            "src/queues.ts",
            "export const ORDERS_QUEUE = 'orders-high';\n",
        ),
        ("src/worker.ts", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].file, "src/worker.ts");
    let m = &v[0].message;
    for needle in ["ORDERS_QUEUE", "src/queues.ts:1", "1 other file"] {
        assert!(m.contains(needle), "{needle} missing: {m}");
    }
}

#[test]
fn as_const_object_member_is_a_home() {
    let v = run_pairs(vec![
        (
            "src/queues.ts",
            "export const Queues = { orders: 'orders-high' } as const;\n",
        ),
        ("src/a.ts", "publish('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`Queues`"), "{}", v[0].message);
}

#[test]
fn python_module_level_constant_is_a_home() {
    let v = run_pairs(vec![
        ("app/const.py", "ORDERS_QUEUE: Final = 'orders-high'\n"),
        ("app/worker.py", "q.subscribe('orders-high')\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`ORDERS_QUEUE`"), "{}", v[0].message);
}

#[test]
fn rust_const_item_is_a_home() {
    let v = run_pairs(vec![
        ("src/cfg.rs", "pub const BUCKET: &str = \"user-uploads\";\n"),
        (
            "src/upload.rs",
            "fn up() { client.bucket(\"user-uploads\"); }\n",
        ),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`BUCKET`"), "{}", v[0].message);
}

#[test]
fn findings_are_sorted_and_stable() {
    let input = vec![
        ("src/z.ts", "publish('orders-high');\nsend('a-queue');\n"),
        ("src/y.ts", "subscribe('orders-high');\n"),
        ("src/x.ts", "pull('a-queue');\n"),
    ];
    let first = run_pairs(input.clone());
    let mut reversed = input;
    reversed.reverse();
    let second = run_pairs(reversed);
    assert_eq!(first, second, "input order must not matter");
    assert_eq!(first.len(), 2, "{first:#?}");
    let keys: Vec<(&str, usize)> = first.iter().map(|v| (v.file.as_str(), v.line)).collect();
    assert_eq!(keys, [("src/x.ts", 1), ("src/y.ts", 1)]);
}

// ── safe twins ─────────────────────────────────────────────────────────────

/// A guard proof: `guarded` is silent, and `control` (the same text without the feature the
/// guard keys on) is flagged exactly once, so the silence is the guard's doing and not an
/// accident of the fixture.
fn assert_guarded(guarded: Vec<(&str, &str)>, control: Vec<(&str, &str)>) {
    let silent = run_pairs(guarded);
    assert!(
        silent.is_empty(),
        "guarded input must be silent: {silent:#?}"
    );
    let flagged = run_pairs(control);
    assert_eq!(
        flagged.len(),
        1,
        "control must be flagged once: {flagged:#?}"
    );
}

#[test]
fn twin_same_value_in_two_languages_is_not_grouped() {
    assert_guarded(
        vec![
            ("src/api.ts", "publish('orders-high');\n"),
            ("app/server.py", "client.publish('orders-high')\n"),
        ],
        vec![
            ("src/api.ts", "publish('orders-high');\n"),
            ("src/other.ts", "publish('orders-high');\n"),
        ],
    );
    // Three families, one copy each.
    let v = run_pairs(vec![
        ("src/api.ts", "publish('orders-high');\n"),
        ("app/api.py", "publish('orders-high')\n"),
        ("src/api.rs", "fn f() { publish(\"orders-high\"); }\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_same_literal_twice_in_one_file_is_silent() {
    assert_guarded(
        vec![(
            "src/a.ts",
            "publish('orders-high');\nsubscribe('orders-high');\n",
        )],
        vec![
            ("src/a.ts", "publish('orders-high');\n"),
            ("src/b.ts", "subscribe('orders-high');\n"),
        ],
    );
}

#[test]
fn twin_test_and_fixture_files_are_not_counted() {
    let body = "publish('orders-high');\n";
    let v = run_pairs(vec![
        ("src/a.ts", body),
        ("src/a.test.ts", body),
        ("fixtures/x.ts", body),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // Each test-shaped location on its own, against an ordinary path as the control.
    for test_path in [
        "src/a.spec.ts",
        "src/__tests__/b.ts",
        "e2e/b.ts",
        "src/b.stories.tsx",
        "src/__mocks__/b.ts",
    ] {
        assert_guarded(
            vec![("src/a.ts", body), (test_path, body)],
            vec![("src/a.ts", body), ("src/ordinary.ts", body)],
        );
    }
    let py = "publish('orders-high')\n";
    for test_path in [
        "tests/b.py",
        "app/seeds/b.py",
        "app/conftest.py",
        "app/b_test.py",
        "app/tests.py",
        "app/test_b.py",
    ] {
        assert_guarded(
            vec![("app/a.py", py), (test_path, py)],
            vec![("app/a.py", py), ("app/ordinary.py", py)],
        );
    }
}

#[test]
fn twin_config_and_settings_files_are_not_counted() {
    let py = "CACHES = make({'default': {'LOCATION': 'orders-cache'}})\n";
    let ts = "export default defineConfig({ queue: 'orders-high' });\n";
    // The spec's own pair, with the spec's own value (a header-shaped prefix, so doubly out).
    let v = run_pairs(vec![
        ("config/settings/dev.py", "X = {'L': 'cache-orders'}\n"),
        ("config/settings/prod.py", "X = {'L': 'cache-orders'}\n"),
        ("vite.config.ts", ts),
        ("vitest.config.ts", ts),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    assert_guarded(
        vec![
            ("config/settings/dev.py", py),
            ("config/settings/prod.py", py),
        ],
        vec![("app/dev.py", py), ("app/prod.py", py)],
    );
    assert_guarded(
        vec![("vite.config.ts", ts), ("vitest.config.ts", ts)],
        vec![("src/a.ts", ts), ("src/b.ts", ts)],
    );
    assert_guarded(
        vec![("app/settings.py", py), ("app/settings/prod.py", py)],
        vec![("app/a.py", py), ("app/b.py", py)],
    );
    assert_guarded(
        vec![
            ("src/environments/environment.ts", ts),
            ("src/environments/environment.prod.ts", ts),
        ],
        vec![("src/a.ts", ts), ("src/b.ts", ts)],
    );
}

#[test]
fn twin_migrations_scripts_and_generated_are_not_counted() {
    let py = "register('orders-high')\n";
    let ts = "register('orders-high');\n";
    let v = run_pairs(vec![
        ("migrations/0001.py", py),
        ("migrations/0002.py", py),
        ("scripts/a.ts", ts),
        ("scripts/b.ts", ts),
        ("src/gen.ts", "// @generated\nregister('orders-high');\n"),
        ("src/real.ts", ts),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    assert_guarded(
        vec![("migrations/0001.py", py), ("migrations/0002.py", py)],
        vec![("app/a.py", py), ("app/b.py", py)],
    );
    assert_guarded(
        vec![("scripts/a.ts", ts), ("scripts/b.ts", ts)],
        vec![("src/a.ts", ts), ("src/b.ts", ts)],
    );
    assert_guarded(
        vec![
            ("src/gen.ts", "// @generated\nregister('orders-high');\n"),
            ("src/real.ts", ts),
        ],
        vec![("src/gen.ts", ts), ("src/real.ts", ts)],
    );
    assert_guarded(
        vec![("docs/a.ts", ts), ("examples/b.ts", ts)],
        vec![("src/a.ts", ts), ("src/b.ts", ts)],
    );
}

#[test]
fn twin_declaration_and_emitted_files_are_not_counted() {
    let ts = "register('orders-high');\n";
    assert_guarded(
        vec![("src/types.d.ts", ts), ("src/real.ts", ts)],
        vec![("src/types.ts", ts), ("src/real.ts", ts)],
    );
    // A committed `X.js` beside `X.ts` is build output, not a second module.
    let v = run_pairs(vec![
        ("src/a.ts", "register('orders-high');\n"),
        ("src/a.js", "register('orders-high');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_i18n_key_via_t_call_is_disqualified_everywhere() {
    assert_guarded(
        vec![
            ("src/a.tsx", "const x = t('errors-required');\n"),
            ("src/b.tsx", "const y = label('errors-required');\n"),
            ("src/c.tsx", "const z = label('errors-required');\n"),
        ],
        vec![
            ("src/a.tsx", "const x = pick('errors-required');\n"),
            ("src/b.tsx", "const y = label('errors-required');\n"),
        ],
    );
    for callee in [
        "t",
        "$t",
        "i18n.t",
        "i18next.t",
        "translate",
        "tr",
        "gettext",
        "ngettext",
        "pgettext",
        "_",
        "__",
        "formatMessage",
        "defineMessage",
        "useTranslation",
    ] {
        let a = format!("const x = {callee}('errors-required');\n");
        assert_guarded(
            vec![
                ("src/a.ts", &a),
                ("src/b.ts", "label('errors-required');\n"),
            ],
            vec![
                ("src/a.ts", "pick('errors-required');\n"),
                ("src/b.ts", "label('errors-required');\n"),
            ],
        );
    }
}

#[test]
fn twin_i18n_key_in_a_python_gettext_call_is_disqualified() {
    assert_guarded(
        vec![
            ("app/a.py", "msg = _('errors-required')\n"),
            ("app/b.py", "label('errors-required')\n"),
            ("app/c.py", "label('errors-required')\n"),
        ],
        vec![
            ("app/b.py", "label('errors-required')\n"),
            ("app/c.py", "label('errors-required')\n"),
        ],
    );
}

#[test]
fn twin_i18n_key_present_in_locales_json_is_disqualified() {
    let a = "label('errors-required');\n";
    assert_guarded(
        vec![
            (
                "locales/en.json",
                "{\n  \"errors-required\": \"Required\"\n}\n",
            ),
            ("src/a.ts", a),
            ("src/b.ts", a),
        ],
        vec![
            ("locales/en.json", "{\n  \"other-key\": \"Required\"\n}\n"),
            ("src/a.ts", a),
            ("src/b.ts", a),
        ],
    );
    for catalogue in [
        "src/i18n/en.json",
        "app/lang/en.json",
        "app/langs/en.json",
        "public/translations/en.json",
        "src/messages/en.json",
        "src/intl/en.json",
    ] {
        assert_guarded(
            vec![
                (catalogue, "{\"errors-required\": \"Required\"}"),
                ("src/a.ts", a),
                ("src/b.ts", a),
            ],
            vec![
                ("src/other/en.json", "{\"errors-required\": \"Required\"}"),
                ("src/a.ts", a),
                ("src/b.ts", a),
            ],
        );
    }
}

#[test]
fn twin_i18n_key_in_yaml_catalogues_is_disqualified() {
    let a = "label('errors-required');\n";
    for yaml in [
        "errors-required: Required\n",
        "\"errors-required\": Required\n",
        "'errors-required': Required\n",
        "forms:\n  errors-required: Required\n",
        "- errors-required: Required\n",
    ] {
        assert_guarded(
            vec![("locales/en.yaml", yaml), ("src/a.ts", a), ("src/b.ts", a)],
            vec![
                ("locales/en.yaml", "other: 1\n"),
                ("src/a.ts", a),
                ("src/b.ts", a),
            ],
        );
    }
    assert_guarded(
        vec![
            ("config/locales/en.yml", "errors-required: Required\n"),
            ("src/a.ts", a),
            ("src/b.ts", a),
        ],
        vec![
            ("config/locales/en.yml", "x: 1\n"),
            ("src/a.ts", a),
            ("src/b.ts", a),
        ],
    );
}

#[test]
fn twin_catalogue_values_are_not_keys() {
    // `errors-required` appears only as a VALUE in the catalogue: not an i18n key.
    let a = "label('errors-required');\n";
    let v = run_pairs(vec![
        ("locales/en.json", "{\"message\": \"errors-required\"}"),
        ("src/a.ts", a),
        ("src/b.ts", a),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn twin_class_name_attribute_and_cn_call_are_disqualified() {
    // The spec's pair (`items-center` is also a Tailwind prefix, so doubly out).
    let v = run_pairs(vec![
        (
            "src/a.tsx",
            "export const A = () => <div className=\"items-center\" />;\n",
        ),
        ("src/b.ts", "export const b = cn('items-center');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // A custom class name, which only the position guards can recognise.
    assert_guarded(
        vec![
            (
                "src/a.tsx",
                "export const A = () => <div className=\"card-header\" />;\n",
            ),
            ("src/b.ts", "export const x = label('card-header');\n"),
            ("src/c.ts", "export const y = label('card-header');\n"),
        ],
        vec![
            ("src/b.ts", "export const x = label('card-header');\n"),
            ("src/c.ts", "export const y = label('card-header');\n"),
        ],
    );
    for callee in [
        "cn",
        "cx",
        "clsx",
        "classnames",
        "classNames",
        "cva",
        "tv",
        "twMerge",
        "twJoin",
        "tw",
        "css",
        "styled",
        "keyframes",
        "createGlobalStyle",
        "sx",
    ] {
        let a = format!("export const a = {callee}('card-header');\n");
        assert_guarded(
            vec![("src/a.ts", &a), ("src/b.ts", "label('card-header');\n")],
            vec![
                ("src/a.ts", "pick('card-header');\n"),
                ("src/b.ts", "label('card-header');\n"),
            ],
        );
    }
    for attr in ["className", "class", "classList", "id", "htmlFor"] {
        let a = format!("export const A = () => <div {attr}=\"card-header\" />;\n");
        assert_guarded(
            vec![("src/a.tsx", &a), ("src/b.ts", "label('card-header');\n")],
            vec![
                ("src/a.tsx", "export const A = pick('card-header');\n"),
                ("src/b.ts", "label('card-header');\n"),
            ],
        );
    }
}

#[test]
fn twin_tailwind_prefixed_token_is_disqualified_by_shape() {
    let v = run_pairs(vec![
        ("src/a.ts", "pick('text-gray-500');\n"),
        ("src/b.ts", "pick('text-gray-500');\n"),
        ("src/c.ts", "pick('hover:bg-red-500');\n"),
        ("src/d.ts", "pick('hover:bg-red-500');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_css_keyword_value_under_a_css_property_key_is_excluded() {
    let a = "export const s = { justifyContent: 'space-between' };\n";
    let v = run_pairs(vec![("src/a.ts", a), ("src/b.ts", a)]);
    assert!(v.is_empty(), "{v:#?}");
    // The property key alone excludes the occurrence, whatever the value is (O4).
    assert_guarded(
        vec![
            (
                "src/a.ts",
                "export const s = { transition: 'fade-quick' };\n",
            ),
            (
                "src/b.ts",
                "export const s = { transition: 'fade-quick' };\n",
            ),
        ],
        vec![
            (
                "src/a.ts",
                "export function s() { return { queue: 'fade-quick' }; }\n",
            ),
            (
                "src/b.ts",
                "export function s() { return { queue: 'fade-quick' }; }\n",
            ),
        ],
    );
    // kebab-case property keys too.
    assert_guarded(
        vec![
            (
                "app/a.py",
                "def f():\n    return {'transition': 'fade-quick'}\n",
            ),
            (
                "app/b.py",
                "def f():\n    return {'transition': 'fade-quick'}\n",
            ),
        ],
        vec![
            ("app/a.py", "def f():\n    return {'queue': 'fade-quick'}\n"),
            ("app/b.py", "def f():\n    return {'queue': 'fade-quick'}\n"),
        ],
    );
}

#[test]
fn twin_env_var_name_is_disqualified() {
    let ts = vec![
        ("src/a.ts", "const q = process.env['ORDERS_QUEUE'];\n"),
        ("src/b.ts", "register('ORDERS_QUEUE');\n"),
        ("src/c.ts", "register('ORDERS_QUEUE');\n"),
    ];
    assert_guarded(
        ts,
        vec![
            ("src/b.ts", "register('ORDERS_QUEUE');\n"),
            ("src/c.ts", "register('ORDERS_QUEUE');\n"),
        ],
    );
    assert_guarded(
        vec![
            ("app/a.py", "q = os.environ['ORDERS_QUEUE']\n"),
            ("app/b.py", "register('ORDERS_QUEUE')\n"),
            ("app/c.py", "register('ORDERS_QUEUE')\n"),
        ],
        vec![
            ("app/b.py", "register('ORDERS_QUEUE')\n"),
            ("app/c.py", "register('ORDERS_QUEUE')\n"),
        ],
    );
    for first in [
        ("src/a.ts", "const q = getenv('ORDERS_QUEUE');\n"),
        ("src/a.ts", "const q = env('ORDERS_QUEUE');\n"),
        ("src/a.ts", "const q = config.env('ORDERS_QUEUE');\n"),
        ("src/a.ts", "const c = { env: 'ORDERS_QUEUE' };\n"),
        ("app/a.py", "q = os.getenv('ORDERS_QUEUE')\n"),
        ("app/a.py", "q = os.environ.get('ORDERS_QUEUE')\n"),
        (
            "src/a.rs",
            "fn f() { let q = std::env::var(\"ORDERS_QUEUE\"); }\n",
        ),
        (
            "src/a.rs",
            "fn f() { let q = env::var_os(\"ORDERS_QUEUE\"); }\n",
        ),
    ] {
        let family_ts = first.0.ends_with(".ts");
        let family_py = first.0.ends_with(".py");
        let (b, c) = if family_ts {
            ("src/b.ts", "src/c.ts")
        } else if family_py {
            ("app/b.py", "app/c.py")
        } else {
            ("src/b.rs", "src/c.rs")
        };
        let body = if family_ts {
            "register('ORDERS_QUEUE');\n"
        } else if family_py {
            "register('ORDERS_QUEUE')\n"
        } else {
            "fn f() { register(\"ORDERS_QUEUE\"); }\n"
        };
        let silent = run_pairs(vec![first, (b, body), (c, body)]);
        assert!(silent.is_empty(), "{first:?}: {silent:#?}");
    }
    // The env-name guard is for S3 values only: a kebab value under `env(..)` is not one.
    let v = run_pairs(vec![
        ("src/a.ts", "env('orders-high');\n"),
        ("src/b.ts", "register('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn twin_screaming_snake_member_of_a_union_type_is_disqualified() {
    assert_guarded(
        vec![
            (
                "src/types.ts",
                "export type Status = 'IN_PROGRESS' | 'DONE';\n",
            ),
            ("src/a.ts", "if (s === 'IN_PROGRESS') {}\n"),
            ("src/b.ts", "if (s === 'IN_PROGRESS') {}\n"),
        ],
        vec![
            ("src/types.ts", "export type Status = 'DONE';\n"),
            ("src/a.ts", "if (s === 'IN_PROGRESS') {}\n"),
            ("src/b.ts", "if (s === 'IN_PROGRESS') {}\n"),
        ],
    );
    // An `as const` tuple that a type is derived from is a type source too.
    assert_guarded(
            vec![
                (
                    "src/types.ts",
                    "export const STATUSES = ['IN_PROGRESS', 'DONE'] as const;\nexport type Status = (typeof STATUSES)[number];\n",
                ),
                ("src/a.ts", "if (s === 'IN_PROGRESS') {}\n"),
                ("src/b.ts", "if (s === 'IN_PROGRESS') {}\n"),
            ],
            vec![
                ("src/types.ts", "export const STATUSES = ['DONE'] as const;\n"),
                ("src/a.ts", "if (s === 'IN_PROGRESS') {}\n"),
                ("src/b.ts", "if (s === 'IN_PROGRESS') {}\n"),
            ],
        );
    // Kebab members of a union are S1 values: the same guard.
    assert_guarded(
        vec![
            (
                "src/types.ts",
                "export type Lane = 'orders-high' | 'orders-low';\n",
            ),
            ("src/a.ts", "publish('orders-high');\n"),
            ("src/b.ts", "publish('orders-high');\n"),
        ],
        vec![
            ("src/types.ts", "export type Lane = 'orders-low';\n"),
            ("src/a.ts", "publish('orders-high');\n"),
            ("src/b.ts", "publish('orders-high');\n"),
        ],
    );
}

#[test]
fn twin_enum_initializer_is_disqualified() {
    assert_guarded(
        vec![
            (
                "src/types.ts",
                "export enum S { InProgress = 'IN_PROGRESS' }\n",
            ),
            ("src/a.ts", "if (s === 'IN_PROGRESS') {}\n"),
            ("src/b.ts", "if (s === 'IN_PROGRESS') {}\n"),
        ],
        vec![
            (
                "src/types.ts",
                "export const S = { InProgress: 'IN_PROGRESS' };\n",
            ),
            ("src/a.ts", "if (s === 'IN_PROGRESS') {}\n"),
            ("src/b.ts", "if (s === 'IN_PROGRESS') {}\n"),
        ],
    );
}

#[test]
fn twin_python_literal_and_enum_are_disqualified() {
    let uses = |first: &'static str| {
        vec![
            ("app/types.py", first),
            ("app/a.py", "if s == 'IN_PROGRESS':\n    pass\n"),
            ("app/b.py", "if s == 'IN_PROGRESS':\n    pass\n"),
        ]
    };
    let control = vec![
        ("app/a.py", "if s == 'IN_PROGRESS':\n    pass\n"),
        ("app/b.py", "if s == 'IN_PROGRESS':\n    pass\n"),
    ];
    assert_guarded(uses("Status = Literal['IN_PROGRESS']\n"), control.clone());
    assert_guarded(
        uses("class Status(Enum):\n    IN_PROGRESS = 'IN_PROGRESS'\n"),
        control,
    );
}

#[test]
fn twin_import_specifier_shaped_string_is_disqualified() {
    // The spec's pair: an import and a test mock. Neither is a bare copy of a constant.
    let v = run_pairs(vec![
        ("src/a.ts", "import x from 'react-dom/client';\n"),
        ("src/b.ts", "jest.mock('react-dom/client');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // And a specifier anywhere removes the value from the other users.
    assert_guarded(
        vec![
            ("src/a.ts", "import x from 'react-dom/client';\n"),
            ("src/b.ts", "label('react-dom/client');\n"),
            ("src/c.ts", "label('react-dom/client');\n"),
        ],
        vec![
            ("src/b.ts", "label('react-dom/client');\n"),
            ("src/c.ts", "label('react-dom/client');\n"),
        ],
    );
    for first in [
        "const x = require('react-dom/client');\n",
        "const x = await import('react-dom/client');\n",
        "export * from 'react-dom/client';\n",
        "vi.mock('react-dom/client');\n",
        "require.resolve('react-dom/client');\n",
    ] {
        let silent = run_pairs(vec![
            ("src/a.ts", first),
            ("src/b.ts", "label('react-dom/client');\n"),
            ("src/c.ts", "label('react-dom/client');\n"),
        ]);
        assert!(silent.is_empty(), "{first}: {silent:#?}");
    }
    assert_guarded(
        vec![
            ("app/a.py", "m = importlib.import_module('app/plugins')\n"),
            ("app/b.py", "label('app/plugins')\n"),
            ("app/c.py", "label('app/plugins')\n"),
        ],
        vec![
            ("app/b.py", "label('app/plugins')\n"),
            ("app/c.py", "label('app/plugins')\n"),
        ],
    );
}

#[test]
fn twin_mime_header_encoding_and_cache_tokens_are_excluded() {
    let body = "res.setHeader('content-type', 'application/json');\n\
                    res.setHeader('x-request-id', id);\n\
                    enc('utf-8');\ncache('no-cache');\nmode('same-origin');\n\
                    locale('en-us');\nver('1.2.0-beta');\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_header_call_receivers_disqualify_a_value_that_has_no_header_shape() {
    for first in [
        "res.setHeader('tenant-id', v);\n",
        "const v = req.getHeader('tenant-id');\n",
        "res.header('tenant-id', v);\n",
        "res.headers.set('tenant-id', v);\n",
        "res.headers.append('tenant-id', v);\n",
        "const v = res.headers.get('tenant-id');\n",
        "res.headers.has('tenant-id');\n",
        "res.headers.delete('tenant-id');\n",
        "res.headers.insert('tenant-id', v);\n",
    ] {
        let silent = run_pairs(vec![
            ("src/a.ts", first),
            ("src/b.ts", "label('tenant-id');\n"),
            ("src/c.ts", "label('tenant-id');\n"),
        ]);
        assert!(silent.is_empty(), "{first}: {silent:#?}");
    }
    // The same verbs on a receiver that is not a headers object are ordinary calls.
    let v = run_pairs(vec![
        ("src/a.ts", "cache.set('tenant-id', v);\n"),
        ("src/b.ts", "store.get('tenant-id');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_guarded(
        vec![
            ("app/a.py", "v = response.headers.get('tenant-id')\n"),
            ("app/b.py", "label('tenant-id')\n"),
            ("app/c.py", "label('tenant-id')\n"),
        ],
        vec![
            ("app/b.py", "label('tenant-id')\n"),
            ("app/c.py", "label('tenant-id')\n"),
        ],
    );
}

#[test]
fn twin_platform_tokens_are_excluded() {
    let body = "t('linux-x64');\ntarget('wasm32-unknown-unknown');\nattr('aria-label');\nattr('data-testid');\narch('x86_64');\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_host_port_date_ip_and_uuid_fail_the_shape() {
    let body = "f('localhost:3000');\nf('2024-01-01');\nf('127.0.0.1');\nf('0.0.0.0');\n\
                    f('123e4567-e89b-12d3-a456-426614174000');\nf('db:5432');\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_filesystem_paths_and_urls_are_excluded() {
    let body = "f('./data/seed.json');\nf('/tmp/cache');\nf('config/default.yaml');\n\
                    f('https://api.example.com/v1');\nf('/usr/local/bin');\nf('../shared/lib');\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_object_keys_and_subscripts_are_not_counted() {
    // The spec's pair (`x-` is also a header prefix, so doubly out).
    let v = run_pairs(vec![
        ("src/a.ts", "const h = { 'x-tenant': 1 };\n"),
        ("src/b.ts", "const t = row['x-tenant'];\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    assert_guarded(
        vec![
            ("src/a.ts", "const h = { 'tenant-id': 1 };\n"),
            ("src/b.ts", "const t = row['tenant-id'];\n"),
        ],
        vec![
            ("src/a.ts", "const h = { id: 'tenant-id' };\n"),
            ("src/b.ts", "const t = pick('tenant-id');\n"),
        ],
    );
    assert_guarded(
        vec![
            ("app/a.py", "h = {'tenant-id': 1}\n"),
            ("app/b.py", "t = row['tenant-id']\n"),
        ],
        vec![
            ("app/a.py", "h = {'id': 'tenant-id'}\n"),
            ("app/b.py", "t = pick('tenant-id')\n"),
        ],
    );
    assert_guarded(
        vec![
            ("src/a.rs", "fn f() { let t = row[\"tenant-id\"]; }\n"),
            ("src/b.rs", "fn f() { let t = row[\"tenant-id\"]; }\n"),
        ],
        vec![
            ("src/a.rs", "fn f() { let t = pick(\"tenant-id\"); }\n"),
            ("src/b.rs", "fn f() { let t = pick(\"tenant-id\"); }\n"),
        ],
    );
}

#[test]
fn twin_dotted_only_and_snake_only_strings_are_out_of_scope() {
    let body = "f('orders.created');\nf('order_created');\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_single_word_strings_are_out_of_scope() {
    let body = "f('pending');\nf('orders');\nf('GET');\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_logger_name_is_disqualified() {
    for first in [
        "const l = getLogger('svc-orders');\n",
        "const l = logging.getLogger('svc-orders');\n",
        "const l = get_logger('svc-orders');\n",
        "const l = log.child('svc-orders');\n",
        "const l = logger('svc-orders');\n",
        "const s = span('svc-orders');\n",
        "const s = tracer.instrument('svc-orders');\n",
        "const s = trace_span('svc-orders');\n",
        "const s = info_span('svc-orders');\n",
        "const s = debug_span('svc-orders');\n",
    ] {
        let silent = run_pairs(vec![
            ("src/a.ts", first),
            ("src/b.ts", "tag('svc-orders');\n"),
        ]);
        assert!(silent.is_empty(), "{first}: {silent:#?}");
    }
    assert_guarded(
        vec![
            ("app/a.py", "log = logging.getLogger('svc-orders')\n"),
            ("app/b.py", "tag('svc-orders')\n"),
        ],
        vec![
            ("app/a.py", "tag('svc-orders')\n"),
            ("app/b.py", "tag('svc-orders')\n"),
        ],
    );
    assert_guarded(
        vec![
            (
                "src/a.rs",
                "fn f() { let s = info_span(\"svc-orders\"); }\n",
            ),
            ("src/b.rs", "fn f() { tag(\"svc-orders\"); }\n"),
        ],
        vec![
            ("src/a.rs", "fn f() { tag(\"svc-orders\"); }\n"),
            ("src/b.rs", "fn f() { tag(\"svc-orders\"); }\n"),
        ],
    );
}

#[test]
fn twin_dom_event_names_are_excluded_but_custom_channels_count() {
    let v = run_pairs(vec![
        ("src/a.ts", "el.addEventListener('click', h);\n"),
        ("src/b.ts", "el.addEventListener('click', h);\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    let v = run_pairs(vec![
        ("src/a.ts", "bus.on('order:created', h);\n"),
        ("src/b.ts", "bus.emit('order:created');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].object.as_deref(), Some("order:created"));
}

#[test]
fn v11_event_names_under_event_callees_disqualify_a_value() {
    // Real DOM and Node events are single words today, so the shape already drops them; the
    // guard is pinned directly so a future widening of the shape cannot reopen it.
    let ctx_for = |callee: &str| LiteralCtx {
        callee: Some(callee.to_string()),
        callee_chain: Some(callee.to_string()),
        ..LiteralCtx::default()
    };
    for callee in [
        "addEventListener",
        "removeEventListener",
        "on",
        "once",
        "off",
        "emit",
    ] {
        for event in [
            "click",
            "keydown",
            "SIGTERM",
            "uncaughtException",
            "message",
        ] {
            assert!(
                context_disqualifies(Shape::Token, event, &ctx_for(callee)),
                "{callee} {event}"
            );
        }
        assert!(
            !context_disqualifies(Shape::Token, "order:created", &ctx_for(callee)),
            "{callee} custom"
        );
    }
    let process_on = LiteralCtx {
        callee: Some("on".to_string()),
        callee_chain: Some("process.on".to_string()),
        ..LiteralCtx::default()
    };
    assert!(context_disqualifies(Shape::Token, "SIGINT", &process_on));
    assert!(!context_disqualifies(
        Shape::Token,
        "click",
        &ctx_for("publish")
    ));
}

#[test]
fn twin_serde_rename_and_cfg_feature_attributes_are_excluded() {
    let rename =
        "#[derive(Serialize)]\nstruct S {\n    #[serde(rename = \"created-at\")]\n    a: u8,\n}\n";
    let v = run_pairs(vec![("src/a.rs", rename), ("src/b.rs", rename)]);
    assert!(v.is_empty(), "{v:#?}");
    let cfg = "#[cfg(feature = \"extra-fast\")]\nfn f() {}\n";
    let v = run_pairs(vec![("src/a.rs", cfg), ("src/b.rs", cfg)]);
    assert!(v.is_empty(), "{v:#?}");
    // The same text as an ordinary string is flagged.
    let plain = "fn f() { pick(\"created-at\"); }\n";
    let v = run_pairs(vec![("src/a.rs", plain), ("src/b.rs", plain)]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn twin_python_decorator_arguments_that_are_not_routes_are_excluded() {
    let task = "@celery.task(queue='orders-high')\ndef work():\n    pass\n";
    assert_guarded(
        vec![("app/a.py", task), ("app/b.py", task)],
        vec![
            ("app/a.py", "work(queue='orders-high')\n"),
            ("app/b.py", "work(queue='orders-high')\n"),
        ],
    );
}

#[test]
fn twin_rust_macro_bodies_are_not_extracted() {
    let body = "fn f() { let j = json!({\"q\": \"orders-high\"}); }\n";
    let v = run_pairs(vec![("src/a.rs", body), ("src/b.rs", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_interpolated_and_concatenated_strings_are_skipped() {
    let ts = "const u = `/api/${v}`;\nconst q = 'orders-' + tier;\n";
    let v = run_pairs(vec![("src/a.ts", ts), ("src/b.ts", ts)]);
    assert!(v.is_empty(), "{v:#?}");
    let py = "u = f'/api/{v}'\nq = 'orders-' 'high'\n";
    let v = run_pairs(vec![("app/a.py", py), ("app/b.py", py)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_decimal_outside_arithmetic_is_not_counted() {
    let v = run_pairs(vec![
        ("src/a.ts", "export const s = { opacity: 0.8 };\n"),
        ("src/b.ts", "export const s = { scale: 0.8 };\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // The excluded round fractions, even in arithmetic.
    for fraction in ["0.5", "0.25", "0.75"] {
        let a = format!("const t = total * {fraction};\n");
        let v = run_pairs(vec![("src/a.ts", &a), ("src/b.ts", &a)]);
        assert!(v.is_empty(), "{fraction}: {v:#?}");
    }
    // Every bare copy must be an operand: one stray copy removes the value.
    assert_guarded(
        vec![
            ("src/a.ts", "const t = total * 0.12;\n"),
            ("src/b.ts", "const t = subtotal * 0.12;\n"),
            (
                "src/c.ts",
                "function f() { const fee = 0.12; return fee; }\n",
            ),
        ],
        vec![
            ("src/a.ts", "const t = total * 0.12;\n"),
            ("src/b.ts", "const t = subtotal * 0.12;\n"),
        ],
    );
}

#[test]
fn decimal_rates_work_in_python_and_rust_arithmetic() {
    let v = run_pairs(vec![
        ("app/a.py", "t = total * 0.12\n"),
        ("app/b.py", "t = subtotal * 0.12\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    let v = run_pairs(vec![
        ("src/a.rs", "fn f(t: f64) -> f64 { t * 0.12 }\n"),
        ("src/b.rs", "fn g(t: f64) -> f64 { t + t * 0.12 }\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn a_rate_with_a_home_flags_each_arithmetic_copy() {
    let v = run_pairs(vec![
        ("src/fees.ts", "export const FEE_RATE = 0.12;\n"),
        ("src/cart.ts", "const t = total * 0.12;\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`FEE_RATE`"), "{}", v[0].message);
    // A non-arithmetic bare copy of the same number removes it.
    let v = run_pairs(vec![
        ("src/fees.ts", "export const FEE_RATE = 0.12;\n"),
        ("src/cart.ts", "const t = total * 0.12;\n"),
        (
            "src/ui.ts",
            "const s = { opacity: 0.12 };\nconst x = pick(0.12);\n",
        ),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_integers_and_time_units_are_out_of_scope() {
    let body = "const a = t * 60;\nconst b = t * 1000;\nconst c = t * 86400;\n\
                    const d = t * 1048576;\nconst e = t + 404;\nconst f = t + 8080;\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_two_homes_and_no_bare_copies_is_silent() {
    let v = run_pairs(vec![
        ("src/a.ts", "export const Q = 'orders-high';\n"),
        ("src/b.ts", "export const Q = 'orders-high';\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn two_homes_with_a_bare_copy_name_both_homes() {
    let v = run_pairs(vec![
        ("src/a.ts", "export const QUEUE_A = 'orders-high';\n"),
        ("src/b.ts", "export const QUEUE_B = 'orders-high';\n"),
        ("src/c.ts", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    let m = &v[0].message;
    for needle in [
        "`QUEUE_A` in `src/a.ts:1`",
        "`QUEUE_B` in `src/b.ts:1`",
        "1 other file",
    ] {
        assert!(m.contains(needle), "{needle} missing: {m}");
    }
}

#[test]
fn twin_home_file_own_bare_use_is_ignored() {
    let v = run_pairs(vec![
        (
            "src/q.ts",
            "export const ORDERS_QUEUE = 'orders-high';\nlog('orders-high');\n",
        ),
        ("src/other.ts", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("1 other file"), "{}", v[0].message);
    // With no other file there is nothing to flag.
    let v = run_pairs(vec![(
        "src/q.ts",
        "export const ORDERS_QUEUE = 'orders-high';\nlog('orders-high');\n",
    )]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn twin_sql_fragment_callees_are_excluded() {
    for callee in [
        "sql", "raw", "query", "execute", "prepare", "select", "insert", "update", "delete",
        "where", "orderBy", "groupBy",
    ] {
        let first = format!("db.{callee}('orders-high');\n");
        let v = run_pairs(vec![
            ("src/a.ts", &first),
            ("src/b.ts", "publish('orders-high');\n"),
        ]);
        assert!(v.is_empty(), "{callee}: {v:#?}");
    }
    // The spec's pair, and the callees that ARE the rule's target.
    let v = run_pairs(vec![
        ("src/a.ts", "query('orders-high');\n"),
        ("src/b.ts", "raw('orders-high');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    for callee in ["collection", "model", "channel", "bucket", "topic", "queue"] {
        let a = format!("db.{callee}('orders-high');\n");
        let v = run_pairs(vec![
            ("src/a.ts", &a),
            ("src/b.ts", "publish('orders-high');\n"),
        ]);
        assert_eq!(v.len(), 1, "{callee}: {v:#?}");
    }
}

#[test]
fn value_level_guards_ignore_excluded_files() {
    // The i18n call sits in a test file, which is not read: it cannot disqualify the value.
    let v = run_pairs(vec![
        ("src/a.test.tsx", "const x = t('errors-required');\n"),
        ("src/b.ts", "label('errors-required');\n"),
        ("src/c.ts", "label('errors-required');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn a_guard_in_one_language_family_does_not_reach_another() {
    // `t('errors-required')` in Python does not disqualify the TypeScript copies.
    let v = run_pairs(vec![
        ("app/a.py", "msg = _('errors-required')\n"),
        ("src/b.ts", "label('errors-required');\n"),
        ("src/c.ts", "label('errors-required');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn twin_empty_and_malformed_inputs_never_panic() {
    let _ = run_pairs(vec![
        ("src/a.ts", ""),
        ("src/b.ts", "\u{0}\u{1}\u{2}\u{ffff}"),
        ("src/c.rs", "fn f( { let = ;"),
        ("src/d.tsx", "<div className=\"a-b"),
        ("app/e.py", "def (:\n x = 'orders-high"),
        ("locales/en.json", "{ not json"),
        ("locales/en.yaml", ": : :\n- - -\n"),
        ("src/f.ts", "const a = `${"),
    ]);
    assert!(run_pairs(vec![]).is_empty());
    assert!(run_pairs(vec![("README.md", "orders-high"), ("a.txt", "orders-high")]).is_empty());
}

#[test]
fn message_is_client_voice_without_dashes_or_tool_names() {
    let v = run_pairs(vec![
        (
            "src/queues.ts",
            "export const ORDERS_QUEUE = 'orders-high';\n",
        ),
        ("src/a.ts", "subscribe('orders-high');\n"),
        ("src/b.ts", "publish('orders-high');\n"),
    ]);
    let plain = run_pairs(vec![
        ("src/a.ts", "subscribe('orders-high');\n"),
        ("src/b.ts", "publish('orders-high');\n"),
    ]);
    for m in [&v[0].message, &plain[0].message] {
        assert!(!m.contains('\u{2014}') && !m.contains('\u{2013}'), "{m}");
        for banned in [
            "camerata", "Camerata", "eslint", "ESLint", "Sonar", "Semgrep",
        ] {
            assert!(!m.contains(banned), "{banned} in {m}");
        }
    }
}

// ── review fixes: test code ────────────────────────────────────────────────

#[test]
fn python_test_modules_are_not_counted_cases_17_18_51_98() {
    // 17: Django's tests.py exercising the route the app also uses.
    let v = run_pairs(vec![
        (
            "orders/client.py",
            "def fetch(c):\n    return c.publish('orders-high')\n",
        ),
        (
            "orders/tests.py",
            "def t(c):\n    c.publish('orders-high')\n",
        ),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // 18: pytest's test_*.py.
    let v = run_pairs(vec![
        (
            "orders/client.py",
            "def fetch(c):\n    return c.publish('orders-high')\n",
        ),
        (
            "orders/test_client.py",
            "def test_x(c):\n    c.publish('orders-high')\n",
        ),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // 51: a status literal asserted in tests.py.
    let v = run_pairs(vec![
        (
            "orders/services.py",
            "def status(x):\n    return 'in-progress'\n",
        ),
        (
            "orders/tests.py",
            "def test_a():\n    assert status('x') == 'in-progress'\n",
        ),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // 98: tests.py, a tests/ directory and one real use: one copy.
    let c = "c.publish('orders-high')\n";
    let v = run_pairs(vec![
        ("orders/tests.py", c),
        ("orders/tests/test_x.py", c),
        ("orders/x.py", c),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // The control: two ordinary modules are flagged.
    let v = run_pairs(vec![("orders/x.py", c), ("orders/y.py", c)]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn rust_test_only_code_is_not_counted_cases_27_56_78() {
    // 27: a value asserted inside an inline test module.
    let v = run_pairs(vec![
            ("src/api.rs", "pub fn publish_all() { publish(\"orders-high\"); }\n"),
            (
                "src/worker.rs",
                "pub fn run() { subscribe(Q); }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { let expected = \"orders-high\"; assert!(expected.len() > 0); }\n}\n",
            ),
        ]);
    assert!(v.is_empty(), "{v:#?}");
    // 56: two files whose only copy is inside a test module.
    let t = "#[cfg(test)]\nmod tests { fn t() { let q = \"orders-high\"; } }\n";
    let v = run_pairs(vec![("src/a.rs", t), ("src/b.rs", t)]);
    assert!(v.is_empty(), "{v:#?}");
    // 78: a constant defined in a test module is not the application's home.
    let v = run_pairs(vec![
        (
            "src/a.rs",
            "#[cfg(test)]\nmod tests { const Q: &str = \"orders-high\"; }\n",
        ),
        ("src/b.rs", "fn b() { publish(\"orders-high\"); }\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // The control: the same copies outside test code are flagged.
    let plain = "fn t() { let q = \"orders-high\"; }\n";
    let v = run_pairs(vec![("src/a.rs", plain), ("src/b.rs", plain)]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

// ── review fixes: homes ────────────────────────────────────────────────────

/// Every shape of module-level home the extractors model, as (path, source) in one language
/// family, for the value `orders-high` (or a route for an enum, whose S1 members the type
/// itself owns).
fn home_shapes() -> Vec<(&'static str, &'static str, &'static str)> {
    // (path a, path b, source)
    vec![
            ("src/a.ts", "src/b.ts", "export const Q = 'orders-high';\n"),
            ("src/a.js", "src/b.js", "export const QUEUES = Object.freeze({ ORDERS: 'orders-high' });\n"),
            ("src/a.ts", "src/b.ts", "export default { ORDERS: 'orders-high' };\n"),
            ("src/a.js", "src/b.js", "module.exports = { ORDERS: 'orders-high' };\n"),
            ("src/a.js", "src/b.js", "exports.ORDERS = 'orders-high';\n"),
            ("src/a.ts", "src/b.ts", "export namespace Q { export const ORDERS = 'orders-high'; }\n"),
            ("src/a.ts", "src/b.ts", "export class Q { static ORDERS = 'orders-high'; }\n"),
            ("app/a.py", "app/b.py", "ORDERS_QUEUE = 'orders-high'\n"),
            ("app/a.py", "app/b.py", "class Queues:\n    ORDERS = 'orders-high'\n"),
            ("src/a.rs", "src/b.rs", "pub const Q: &str = \"orders-high\";\n"),
            (
                "src/a.rs",
                "src/b.rs",
                "pub static Q: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| \"orders-high\".to_string());\n",
            ),
            (
                "src/a.rs",
                "src/b.rs",
                "lazy_static! { pub static ref Q: String = \"orders-high\".to_string(); }\n",
            ),
            ("src/a.rs", "src/b.rs", "pub fn queue() -> &'static str { \"orders-high\" }\n"),
        ]
}

#[test]
fn twin_two_homes_and_no_bare_copies_is_silent_for_every_home_shape() {
    for (a, b, src) in home_shapes() {
        let v = run_pairs(vec![(a, src), (b, src)]);
        assert!(v.is_empty(), "{src}: {v:#?}");
        // A bare copy in a third file is reported against the homes, never as "give it one home".
        let ext = a.rsplit('.').next().unwrap();
        let bare = match ext {
            "py" => "subscribe('orders-high')\n",
            "rs" => "fn w() { subscribe(\"orders-high\"); }\n",
            _ => "subscribe('orders-high');\n",
        };
        let third = format!("src/c.{ext}");
        let third = if ext == "py" {
            "app/c.py".to_string()
        } else {
            third
        };
        let v = run_pairs(vec![(a, src), (b, src), (&third, bare)]);
        assert_eq!(v.len(), 1, "{src}: {v:#?}");
        assert!(
            v[0].message.contains("defined as the constants")
                || v[0].message.contains(", and as the constants"),
            "{src}: {}",
            v[0].message
        );
        assert!(
            !v[0].message.contains("Give it one home"),
            "{}",
            v[0].message
        );
    }
}

#[test]
fn a_single_home_of_every_shape_is_named_in_the_finding_cases_23_75_84_92() {
    // 84: a class attribute, then a bare use.
    let v = run_pairs(vec![
        (
            "app/queues.py",
            "class Queues:\n    ORDERS = 'orders-high'\n",
        ),
        ("app/worker.py", "def w():\n    subscribe('orders-high')\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`Queues.ORDERS`"), "{}", v[0].message);
    // 92: Object.freeze.
    let v = run_pairs(vec![
        (
            "src/queues.js",
            "export const QUEUES = Object.freeze({ ORDERS: 'orders-high' });\n",
        ),
        ("src/worker.js", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`QUEUES`"), "{}", v[0].message);
    // 23: an enum member. Its type is the home of a name, and a route in a request is correct.
    let v = run_pairs(vec![
        (
            "src/routes.ts",
            "export enum Routes { Orders = '/api/orders' }\n",
        ),
        ("src/a.ts", "fetch('/api/orders');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // 24: two enums with the same route, no bare copy.
    let e = "export enum Routes { Orders = '/api/orders' }\n";
    let v = run_pairs(vec![("src/a.ts", e), ("src/b.ts", e)]);
    assert!(v.is_empty(), "{v:#?}");
    // 85: a namespace member.
    let v = run_pairs(vec![
        (
            "src/q.ts",
            "export namespace Q { export const ORDERS = 'orders-high'; }\n",
        ),
        ("src/w.ts", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(v[0].message.contains("`Q.ORDERS`"), "{}", v[0].message);
}

#[test]
fn django_choices_and_typed_enum_members_are_still_owned_by_their_type_cases_74_75_79() {
    let choices =
        "class Status(models.TextChoices):\n    IN_PROGRESS = 'in-progress', 'In progress'\n";
    let v = run_pairs(vec![
        ("billing/models.py", choices),
        ("orders/models.py", choices),
    ]);
    assert!(v.is_empty(), "74: {v:#?}");
    let v = run_pairs(vec![
        ("orders/models.py", choices),
        (
            "orders/views.py",
            "def v():\n    return Order.objects.filter(status='in-progress')\n",
        ),
    ]);
    assert!(v.is_empty(), "75: {v:#?}");
    let e = "export const enum K { A = 'ORDERS_HIGH' }\n";
    let v = run_pairs(vec![("src/a.ts", e), ("src/b.ts", e)]);
    assert!(v.is_empty(), "79: {v:#?}");
}

#[test]
fn unattributed_class_bodies_are_neither_home_nor_bare() {
    // A class the walker cannot name: not a home, and not a copy either.
    let nested = "def f():\n    class C:\n        Q = 'orders-high'\n";
    let v = run_pairs(vec![
        ("app/a.py", nested),
        ("app/b.py", "subscribe('orders-high')\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    let v = run_pairs(vec![
        (
            "src/a.ts",
            "function f() { class C { static Q = 'orders-high'; } }\n",
        ),
        ("src/b.ts", "subscribe('orders-high');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn config_files_contribute_homes_but_never_bare_copies_case_58() {
    let v = run_pairs(vec![
        ("src/api.ts", "publish('orders-high');\n"),
        (
            "src/config/queues.ts",
            "export const ORDERS_QUEUE = 'orders-high';\n",
        ),
        ("src/worker.ts", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    let m = &v[0].message;
    assert!(
        m.contains("defined once as the constant `ORDERS_QUEUE`"),
        "{m}"
    );
    assert!(m.contains("src/config/queues.ts:1"), "{m}");
    assert!(!m.contains("Give it one home"), "{m}");
    // A bare copy in a config file is still not counted.
    let v = run_pairs(vec![
        ("src/config/a.ts", "publish('orders-high');\n"),
        ("src/b.ts", "publish('orders-high');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // A root-level file's constant is a home too; its bare copies are not counted.
    let v = run_pairs(vec![
        ("constants.ts", "export const Q = 'orders-high';\n"),
        ("src/b.ts", "publish('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn a_constant_in_a_test_file_is_not_a_home_case_97() {
    let v = run_pairs(vec![
        ("src/a.test.ts", "export const Q = 'orders-high';\n"),
        ("src/a.ts", "publish('orders-high');\n"),
        ("src/b.ts", "subscribe('orders-high');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert!(
        v[0].message.contains("bare literal in 2 files"),
        "{}",
        v[0].message
    );
    assert!(!v[0].message.contains("a.test.ts"), "{}", v[0].message);
}

// ── review fixes: environment variable names ───────────────────────────────

#[test]
fn env_var_names_read_through_any_environment_receiver_cases_11_12_13_14_15_73() {
    let two = |a: (&str, &str), b: (&str, &str)| run_pairs(vec![a, b]);
    // 11: os.environ.setdefault.
    let line = "os.environ.setdefault('DJANGO_SETTINGS_MODULE', 'proj.settings')\n";
    let v = run_pairs(vec![
        ("proj/asgi.py", line),
        ("proj/wsgi.py", line),
        ("proj/celery.py", line),
    ]);
    assert!(v.is_empty(), "11: {v:#?}");
    // 12 and 73: Django's request.META, by subscript and by .get.
    let v = two(
        (
            "app/utils.py",
            "def f(r):\n    return r.META['HTTP_X_FORWARDED_FOR']\n",
        ),
        (
            "app/views.py",
            "def g(r):\n    return r.META.get('HTTP_X_FORWARDED_FOR')\n",
        ),
    );
    assert!(v.is_empty(), "12: {v:#?}");
    let g = "def g(r):\n    return r.META.get('HTTP_X_FORWARDED_FOR')\n";
    let v = two(("app/utils.py", g), ("app/views.py", g));
    assert!(v.is_empty(), "73: {v:#?}");
    // 13: Deno.env.get.
    let d = "export const u = Deno.env.get('DATABASE_URL_RO');\n";
    let v = two(("src/db.ts", d), ("src/jobs.ts", d));
    assert!(v.is_empty(), "13: {v:#?}");
    // 14: std::env::set_var, and remove_var.
    let v = two(
        (
            "src/bin/worker.rs",
            "fn main() { std::env::set_var(\"RUST_LOG\", \"debug\"); }\n",
        ),
        (
            "src/main.rs",
            "fn main() { std::env::set_var(\"RUST_LOG\", \"info\"); }\n",
        ),
    );
    assert!(v.is_empty(), "14: {v:#?}");
    let r = "fn main() { std::env::remove_var(\"RUST_LOG\"); }\n";
    let v = two(("src/a.rs", r), ("src/b.rs", r));
    assert!(v.is_empty(), "remove_var: {v:#?}");
    // 15: python-decouple config().
    let c = "url = config('DATABASE_URL_RO')\n";
    let v = two(("app/cache.py", c), ("app/db.py", c));
    assert!(v.is_empty(), "15: {v:#?}");
    // putenv / unsetenv.
    for call in [
        "os.putenv('ORDERS_QUEUE', 'x')",
        "os.unsetenv('ORDERS_QUEUE')",
    ] {
        let src = format!("{call}\n");
        let v = two(("app/a.py", &src), ("app/b.py", &src));
        assert!(v.is_empty(), "{call}: {v:#?}");
    }
    // The control: the same name through an ordinary call is a domain value.
    let v = two(
        ("app/a.py", "register('ORDERS_QUEUE')\n"),
        ("app/b.py", "register('ORDERS_QUEUE')\n"),
    );
    assert_eq!(v.len(), 1, "{v:#?}");
}

// ── review fixes: HTML attribute values ────────────────────────────────────

#[test]
fn jsx_attribute_values_are_not_counted_cases_01_02_03_10_65_72_88() {
    let cases: [(&str, &str, &str); 7] = [
            (
                "01",
                "export const A = () => <input autoComplete=\"current-password\" />;\n",
                "export const B = () => <input autoComplete=\"current-password\" />;\n",
            ),
            (
                "02",
                "export const A = () => <input type=\"datetime-local\" />;\n",
                "export const B = () => <input type=\"datetime-local\" />;\n",
            ),
            (
                "03",
                "export const A = () => <Icon name=\"chevron-down\" />;\n",
                "export const B = () => <Icon name=\"chevron-down\" />;\n",
            ),
            (
                "10",
                "export const A = () => <Trans i18nKey=\"checkout-title\" />;\n",
                "export const B = () => <Trans i18nKey=\"checkout-title\" />;\n",
            ),
            (
                "65",
                "export const A = () => <iframe sandbox=\"allow-scripts\" />;\n",
                "export const B = () => <iframe sandbox=\"allow-scripts\" />;\n",
            ),
            (
                "72",
                "export const A = () => <button data-testid=\"submit-button\" />;\n",
                "export const B = () => <button data-testid=\"submit-button\" />;\n",
            ),
            (
                "88",
                "export const A = () => <input autoComplete={'current-password'} />;\n",
                "export const B = () => <input {...p} autoComplete={cond ? 'current-password' : 'off'} />;\n",
            ),
        ];
    for (id, a, b) in cases {
        let v = run_pairs(vec![("src/A.tsx", a), ("src/B.tsx", b)]);
        assert!(v.is_empty(), "{id}: {v:#?}");
        // The control: the same text as a plain call argument is flagged.
        let plain = a
            .split('"')
            .nth(1)
            .or_else(|| a.split('\'').nth(1))
            .unwrap()
            .to_string();
        let call = format!("pick('{plain}');\n");
        let v = run_pairs(vec![("src/a.ts", &call), ("src/b.ts", &call)]);
        assert_eq!(v.len(), 1, "{id} control: {v:#?}");
    }
}

#[test]
fn a_route_in_href_or_to_is_correct_cases_06_82() {
    let v = run_pairs(vec![
            ("src/Nav.tsx", "export const Nav = () => <Link to=\"/orders/new\">New</Link>;\n"),
            (
                "src/router.tsx",
                "export const routes = createBrowserRouter([{ path: '/orders/new', element: <New/> }]);\n",
            ),
        ]);
    assert!(v.is_empty(), "06: {v:#?}");
    let v = run_pairs(vec![
        (
            "src/components/Empty.tsx",
            "export const E = () => <Link href=\"/orders/new\">Create</Link>;\n",
        ),
        (
            "src/components/Nav.tsx",
            "export const Nav = () => <Link href=\"/orders/new\">New</Link>;\n",
        ),
    ]);
    assert!(v.is_empty(), "82: {v:#?}");
}

#[test]
fn django_widget_attrs_are_html_attributes_case_60() {
    let w = "class F(forms.Form):\n    pw = forms.CharField(widget=forms.PasswordInput(attrs={'autocomplete': 'current-password'}))\n";
    let v = run_pairs(vec![("app/forms.py", w), ("app/forms2.py", w)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn preact_class_attribute_in_a_jsx_file_is_read_cleanly_case_07() {
    let a = "export const A = () => <div class=\"is-active\">a</div>;\n";
    let b = "export const B = () => <div class=\"is-active\">b</div>;\n";
    let v = run_pairs(vec![("src/a.jsx", a), ("src/b.jsx", b)]);
    assert!(v.is_empty(), "{v:#?}");
    let v = run_pairs(vec![("src/a.tsx", a), ("src/b.tsx", b)]);
    assert!(v.is_empty(), "90: {v:#?}");
}

// ── review fixes: positions ────────────────────────────────────────────────

#[test]
fn a_union_type_member_is_not_a_copy_case_54() {
    let v = run_pairs(vec![
        ("src/a.ts", "const f = () => '/uploads/avatars';\n"),
        ("src/b.ts", "const g = () => '/uploads/avatars';\n"),
        (
            "src/types.ts",
            "export type R = '/uploads/avatars' | '/uploads/logos';\n",
        ),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    let m = &v[0].message;
    assert!(m.contains("bare literal in 2 files"), "{m}");
    assert!(!m.contains("types.ts"), "{m}");
}

#[test]
fn class_list_calls_are_class_names_cases_08_71() {
    let a = "export function open(el: HTMLElement) { el.classList.add('is-open'); }\n";
    let b = "export function show(el: HTMLElement) { el.classList.toggle('is-open'); }\n";
    let v = run_pairs(vec![("src/menu.ts", a), ("src/modal.ts", b)]);
    assert!(v.is_empty(), "{v:#?}");
    let v = run_pairs(vec![
        ("src/menu.ts", "el.classList.add('is-active');\n"),
        ("src/modal.ts", "el.classList.toggle('is-active');\n"),
    ]);
    assert!(v.is_empty(), "71: {v:#?}");
}

#[test]
fn string_concatenation_is_not_arithmetic_cases_83_31() {
    let v = run_pairs(vec![
        ("src/a.ts", "export const m = 'rate ' + 0.12;\n"),
        ("src/b.ts", "export const n = 'fee ' + 0.12;\n"),
    ]);
    assert!(v.is_empty(), "83: {v:#?}");
    let v = run_pairs(vec![
        ("src/a.ts", "export const msg = 'rate ' + 0.12;\n"),
        (
            "src/b.ts",
            "export const t = (total: number) => total * 0.12;\n",
        ),
    ]);
    assert!(v.is_empty(), "31: {v:#?}");
    let v = run_pairs(vec![
        ("app/a.py", "m = 'rate ' + 0.12\n"),
        ("app/b.py", "t = total * 0.12\n"),
    ]);
    assert!(v.is_empty(), "python: {v:#?}");
}

#[test]
fn a_comment_before_the_specifier_does_not_hide_it_cases_76_94_57() {
    let v = run_pairs(vec![
        (
            "src/a.js",
            "const m = import(/* webpackChunkName: \"x\" */ 'lodash-es');\n",
        ),
        ("src/b.js", "use('lodash-es');\n"),
        ("src/c.js", "use2('lodash-es');\n"),
    ]);
    assert!(v.is_empty(), "76: {v:#?}");
    let v = run_pairs(vec![
        (
            "app/a.py",
            "import importlib\nm = importlib.import_module(\n    # plugin\n    'plugins-core')\n",
        ),
        ("app/b.py", "use('plugins-core')\n"),
        ("app/c.py", "use2('plugins-core')\n"),
    ]);
    assert!(v.is_empty(), "94: {v:#?}");
}

// ── scope decisions ────────────────────────────────────────────────────────

#[test]
fn rates_need_two_significant_digits_cases_28_29_30() {
    for (id, a, b) in [
        (
            "28",
            "export const s = (ms: number) => ms * 0.001;\n",
            "export const t = (ms: number) => ms * 0.001;\n",
        ),
        (
            "29",
            "export const w = (x: number) => x * 0.9;\n",
            "export const v = (x: number) => x * 0.9;\n",
        ),
    ] {
        let v = run_pairs(vec![("src/a.ts", a), ("src/b.ts", b)]);
        assert!(v.is_empty(), "{id}: {v:#?}");
    }
    let v = run_pairs(vec![
        ("src/a.py", "def f(x):\n    return x + 1e-9\n"),
        ("src/b.py", "def g(y):\n    return y + 1e-9\n"),
    ]);
    assert!(v.is_empty(), "30: {v:#?}");
    // Two significant digits stay in scope, with any number of leading zeros.
    for rate in ["0.12", "0.075", "0.0825"] {
        let src = format!("export const t = (x: number) => x * {rate};\n");
        let v = run_pairs(vec![("src/a.ts", &src), ("src/b.ts", &src)]);
        assert_eq!(v.len(), 1, "{rate}: {v:#?}");
    }
}

#[test]
fn django_url_names_are_not_domain_values_case_16() {
    let v = run_pairs(vec![
            (
                "orders/views.py",
                "from django.shortcuts import redirect\ndef done(request):\n    return redirect('orders:detail', pk=1)\n",
            ),
            (
                "payments/views.py",
                "from django.urls import reverse\ndef back(request):\n    return reverse('orders:detail', args=[1])\n",
            ),
        ]);
    assert!(v.is_empty(), "{v:#?}");
    for call in ["reverse", "reverse_lazy", "redirect", "resolve_url"] {
        let src = format!("x = {call}('orders:detail')\n");
        let other = "y = pick('orders:detail')\n";
        let v = run_pairs(vec![
            ("app/a.py", &src),
            ("app/b.py", other),
            ("app/c.py", other),
        ]);
        assert!(v.is_empty(), "{call}: {v:#?}");
    }
    // A route passed to redirect() is correct too.
    let v = run_pairs(vec![
        ("src/a.ts", "res.redirect('/orders/new');\n"),
        ("src/b.ts", "res.redirect('/orders/new');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn values_group_within_the_nearest_package_root_case_46() {
    let src = "publish('orders-high');\n";
    // Conventional monorepo containers.
    let v = run_pairs(vec![
        ("apps/web/src/api.ts", src),
        ("apps/mobile/src/api.ts", src),
    ]);
    assert!(v.is_empty(), "46: {v:#?}");
    // Declared packages.
    let v = run_pairs(vec![
        ("web/package.json", "{}"),
        ("mobile/package.json", "{}"),
        ("web/src/api.ts", src),
        ("mobile/src/api.ts", src),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    let v = run_pairs(vec![
        ("svc/pyproject.toml", ""),
        ("lib/pyproject.toml", ""),
        ("svc/app/a.py", "c.publish('orders-high')\n"),
        ("lib/app/b.py", "c.publish('orders-high')\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    let v = run_pairs(vec![
        ("crates/a/Cargo.toml", ""),
        ("crates/b/Cargo.toml", ""),
        (
            "crates/a/src/lib.rs",
            "fn f() { c.publish(\"orders-high\"); }\n",
        ),
        (
            "crates/b/src/lib.rs",
            "fn g() { c.publish(\"orders-high\"); }\n",
        ),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // Two files inside one package still group.
    let v = run_pairs(vec![
        ("web/package.json", "{}"),
        ("web/src/api.ts", src),
        ("web/src/other/api.ts", src),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
    // And a home in one package does not make another package's copy a bare copy of it.
    let v = run_pairs(vec![
        ("apps/web/src/q.ts", "export const Q = 'orders-high';\n"),
        ("apps/mobile/src/w.ts", "subscribe('orders-high');\n"),
    ]);
    assert!(v.is_empty(), "{v:#?}");
    // No manifest and no container: one package, the repo root.
    let v = run_pairs(vec![("src/a/api.ts", src), ("src/b/api.ts", src)]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

// ── cheap protocol tokens from the review ──────────────────────────────────

#[test]
fn cipher_error_code_date_format_region_and_model_tokens_are_protocol_cases_32_34_35_95() {
    for v in [
        "aes-256-gcm",
        "sha-256",
        "rsa-oaep",
        "chacha20-poly1305",
        "hmac-sha256",
        "ERR_MODULE_NOT_FOUND",
        "ERR_INVALID_ARG_TYPE",
        "hh:mm:ss",
        "yyyy-mm-dd",
        "dd/mm/yyyy",
        "us-east-1",
        "eu-central-1",
        "ap-southeast-2",
        "us-gov-west-1",
        "gpt-4o-mini",
        "claude-3-5-sonnet",
        "gemini-1.5-pro",
        "text-embedding-3-small",
    ] {
        let kind = if v.starts_with("ERR_") {
            Shape::ScreamingSnake
        } else {
            Shape::Token
        };
        assert!(
            shape_of(LiteralKind::Str, v).is_some(),
            "{v} must pass the shape first"
        );
        assert!(is_protocol_or_style_value(v), "{v} ({kind:?})");
    }
    for v in [
        "orders-high",
        "retry-queue-2",
        "order:created",
        "us-orders",
        "regions-east-1",
    ] {
        assert!(!is_protocol_or_style_value(v), "{v}");
    }
    let body = "c.createCipheriv('aes-256-gcm', k, iv);\nd.format('hh:mm:ss');\nregion('us-east-1');\nmodel('gpt-4o-mini');\nif (e.code === 'ERR_MODULE_NOT_FOUND') {}\n";
    let v = run_pairs(vec![("src/a.ts", body), ("src/b.ts", body)]);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn request_and_response_verbs_and_span_callees_take_protocol_names_cases_44_49_61() {
    for call in [
        "req.get('idempotency-key')",
        "res.set('idempotency-key', v)",
        "request.get('idempotency-key')",
        "response.set('idempotency-key', v)",
        "tracer.start_as_current_span('idempotency-key')",
        "tracer.startSpan('idempotency-key')",
        "tracer.startActiveSpan('idempotency-key', f)",
        "Sentry.setTag('idempotency-key', s)",
        "scope.set_tag('idempotency-key', s)",
        "span.setAttribute('idempotency-key', s)",
    ] {
        let src = format!("{call};\n");
        let other = "pick('idempotency-key');\n";
        let v = run_pairs(vec![
            ("src/a.ts", &src),
            ("src/b.ts", other),
            ("src/c.ts", other),
        ]);
        assert!(v.is_empty(), "{call}: {v:#?}");
    }
    // The same verbs on a receiver that is neither a request, a response nor headers.
    let v = run_pairs(vec![
        ("src/a.ts", "store.get('idempotency-key');\n"),
        ("src/b.ts", "cache.set('idempotency-key', v);\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

// ── DOM lookups ────────────────────────────────────────────────────────────

#[test]
fn dom_element_ids_and_selectors_are_not_domain_values_case_09() {
    let v = run_pairs(vec![
        (
            "src/a.ts",
            "export const a = document.getElementById('main-nav');\n",
        ),
        (
            "src/b.ts",
            "export const b = document.getElementById('main-nav');\n",
        ),
    ]);
    assert!(v.is_empty(), "09: {v:#?}");
    for call in [
        "document.getElementById('main-nav')",
        "document.querySelector('main-nav')",
        "document.querySelectorAll('main-nav')",
        "el.closest('main-nav')",
        "el.matches('main-nav')",
        "document.getElementsByClassName('main-nav')",
        "document.getElementsByName('main-nav')",
        "$('main-nav')",
        "jQuery('main-nav')",
    ] {
        let first = format!("{call};\n");
        let other = "pick('main-nav');\n";
        let v = run_pairs(vec![
            ("src/a.ts", &first),
            ("src/b.ts", other),
            ("src/c.ts", other),
        ]);
        // `$(..)` / `jQuery(..)` guard only selector-shaped first arguments (`#id`, `.class`,
        // `[attr]`), which cannot have a domain shape anyway; a bare name is an ordinary call.
        let jquery = call.starts_with('$') || call.starts_with("jQuery");
        assert_eq!(v.is_empty(), !jquery, "{call}: {v:#?}");
    }
    // The control: the same text through an ordinary call is a domain value.
    let v = run_pairs(vec![
        ("src/a.ts", "pick('main-nav');\n"),
        ("src/b.ts", "pick('main-nav');\n"),
    ]);
    assert_eq!(v.len(), 1, "{v:#?}");
}

#[test]
fn jquery_selector_arguments_are_dom_lookups() {
    for (value, selector_like) in [
        ("#main-nav", true),
        (".main-nav", true),
        ("[main-nav]", true),
        ("main-nav", false),
    ] {
        for callee in ["$", "jQuery"] {
            let ctx = LiteralCtx {
                callee: Some(callee.to_string()),
                callee_chain: Some(callee.to_string()),
                ..LiteralCtx::default()
            };
            assert_eq!(
                context_disqualifies(Shape::Token, value, &ctx),
                selector_like,
                "{callee}({value})"
            );
        }
    }
}

// ── contract ───────────────────────────────────────────────────────────────

#[test]
fn checker_answers_its_rule_id_and_scopes_to_source_and_catalogue_files() {
    assert_eq!(SharedConstantChecker.rule_ids(), &[RULE_SHARED_CONSTANT]);
    for path in [
        "src/a.ts",
        "src/a.tsx",
        "src/a.js",
        "src/a.jsx",
        "src/a.mjs",
        "src/a.cjs",
        "app/a.py",
        "src/a.rs",
        "locales/en.json",
        "src/i18n/en.yaml",
        "public/translations/en.yml",
    ] {
        assert!(
            crate::arch_checker::checker_applies(&SharedConstantChecker, &files(vec![(path, "")])),
            "{path}"
        );
    }
    assert!(!crate::arch_checker::checker_applies(
        &SharedConstantChecker,
        &files(vec![("README.md", ""), ("data/x.json", ""), ("a.go", "")])
    ));
}

// ── shape classifier ───────────────────────────────────────────────────────

#[test]
fn s1_matches_separated_lowercase_tokens() {
    for v in [
        "orders-high",
        "user:signup",
        "uploads/avatars",
        "feature-new-checkout",
        "svc-orders.v2",
        "order:created",
        "a1-b2",
        "cache:orders:v2",
    ] {
        assert!(is_separated_token(v), "{v}");
        assert_eq!(shape_of(LiteralKind::Str, v), Some(Shape::Token), "{v}");
    }
}

#[test]
fn s1_rejects_everything_the_spec_names_and_the_boundaries() {
    for v in [
        "order_created",     // snake only
        "orders.created",    // dot only
        "Content-Type",      // uppercase
        "localhost:3000",    // host:port
        "db:5432",           // host:port
        "2024-01-01",        // no letter
        "127.0.0.1",         // no separator
        "0.0.0.0",           // no separator
        "-orders-high",      // starts with a separator
        "orders-high-",      // ends with a separator
        "orders--high",      // empty segment
        "a-b",               // too short
        "abc",               // too short, single word
        "orders",            // single word
        "pending",           // single word
        "orders-.high",      // segment starts with a dot
        "orders-high.",      // segment ends with a dot
        "orders high",       // whitespace
        "orders_high-low",   // underscore
        "Orders-High",       // uppercase
        "/api/v1/orders",    // a route, S2 not S1
        "https://x.example", // URL
    ] {
        assert!(!is_separated_token(v), "{v}");
    }
    let long = format!("a-{}", "b".repeat(63));
    assert_eq!(long.len(), 65);
    assert!(!is_separated_token(&long), "65 chars is over the limit");
    let max = format!("a-{}", "b".repeat(62));
    assert_eq!(max.len(), 64);
    assert!(is_separated_token(&max), "64 chars is allowed");
}

#[test]
fn s2_matches_route_templates_with_at_least_two_segments() {
    for v in [
        "/api/v1/orders",
        "/orders/:id",
        "/users/{id}/avatar",
        "/users/[id]/avatar",
        "/api/orders/*",
        "/api/users/:user_id/posts",
        "/health/live",
    ] {
        assert!(is_route_template(v), "{v}");
        assert_eq!(shape_of(LiteralKind::Str, v), Some(Shape::Route), "{v}");
    }
}

#[test]
fn s2_rejects_roots_single_segments_files_and_malformed_templates() {
    for v in [
        "/",
        "/api",
        "/tmp/x.txt",
        "api/v1/orders",   // not rooted
        "/api//orders",    // empty segment
        "/api/orders/",    // trailing slash
        "/Api/orders",     // uppercase
        "/api/1orders",    // segment must start with a letter
        "/api/:1id",       // param must start with a letter or underscore
        "/api/{Id}",       // uppercase param
        "/api/{}",         // empty param
        "/api/orders?x=1", // query string
        "/api/or ders",
    ] {
        assert!(!is_route_template(v), "{v}");
    }
}

#[test]
fn s3_matches_multi_word_screaming_snake() {
    for v in [
        "ORDER_CREATED",
        "IN_PROGRESS",
        "ADD_TODO",
        "HTTP_2_UPGRADE",
        "A1_B2C",
    ] {
        assert!(is_screaming_snake(v), "{v}");
        assert_eq!(
            shape_of(LiteralKind::Str, v),
            Some(Shape::ScreamingSnake),
            "{v}"
        );
    }
}

#[test]
fn s3_rejects_single_words_malformed_names_and_the_boundaries() {
    for v in [
        "PENDING",
        "GET",
        "UTF8",
        "A_B",      // under 5 characters
        "_ORDER_X", // leading underscore
        "ORDER_",   // trailing underscore
        "ORDER__X", // empty word
        "1ORDER_X", // starts with a digit
        "Order_Created",
        "order_created",
    ] {
        assert!(!is_screaming_snake(v), "{v}");
    }
    let long = format!("A_{}", "B".repeat(63));
    assert_eq!(long.len(), 65);
    assert!(!is_screaming_snake(&long));
    let max = format!("A_{}", "B".repeat(62));
    assert!(is_screaming_snake(&max));
}

#[test]
fn n1_matches_decimals_strictly_between_zero_and_one_except_the_round_fractions() {
    for v in ["0.12", "0.15", "0.999", "0.075", "0.0825", "0.15"] {
        assert!(is_decimal_rate(v), "{v}");
        assert_eq!(shape_of(LiteralKind::Number, v), Some(Shape::Rate), "{v}");
    }
    for v in [
        "0.5",
        "0.25",
        "0.75",
        "0",
        "1",
        "1.5",
        "12",
        "86400",
        "60",
        "1000",
        "404",
        "100",
        "-0.12",
        "NaN",
        "abc",
        "",
        // One significant digit: a scale or an epsilon, not a rate (scope decision A).
        "0.1",
        "0.2",
        "0.9",
        "0.01",
        "0.001",
        "0.000000001",
    ] {
        assert!(!is_decimal_rate(v), "{v}");
    }
}

#[test]
fn a_string_that_spells_a_number_is_not_a_rate_and_a_number_is_not_a_token() {
    assert_eq!(shape_of(LiteralKind::Str, "0.12"), None);
    assert_eq!(shape_of(LiteralKind::Number, "orders-high"), None);
}

// ── value-level protocol, style and platform tokens ────────────────────────

#[test]
fn tailwind_variants_and_utilities_are_style_values() {
    for v in [
        "text-gray-500",
        "bg-red-500",
        "items-center",
        "justify-between",
        "hover:underline",
        "sm:flex-row",
        "dark:bg-black",
        "md:px-4",
        "group-hover:visible",
        "peer-checked",
        "min-w-0",
        "line-clamp-3",
        "will-change-transform",
        "2xl:text-lg",
    ] {
        assert!(is_protocol_or_style_value(v), "{v}");
    }
}

#[test]
fn css_keywords_and_property_names_are_style_values() {
    for v in [
        "flex-start",
        "flex-end",
        "space-between",
        "space-around",
        "space-evenly",
        "inline-block",
        "inline-flex",
        "border-box",
        "content-box",
        "sans-serif",
        "pre-wrap",
        "break-word",
        "ease-in",
        "ease-out",
        "ease-in-out",
        "row-reverse",
        "column-reverse",
        "no-repeat",
        "margin-top",
        "background-color",
        "text-align",
        "z-index",
    ] {
        assert!(is_protocol_or_style_value(v), "{v}");
    }
}

#[test]
fn css_property_names_match_in_camel_and_kebab_case() {
    for v in [
        "justifyContent",
        "justify-content",
        "backgroundColor",
        "marginTop",
        "zIndex",
        "opacity",
        "transition",
        "gridTemplateColumns",
    ] {
        assert!(is_css_property(v), "{v}");
    }
    for v in ["orders", "queue", "name", "env", "type", "ordersHigh", ""] {
        assert!(!is_css_property(v), "{v}");
    }
}

#[test]
fn http_protocol_tokens_are_excluded() {
    for v in [
        "application/json",
        "text/html",
        "image/png",
        "multipart/form-data",
        "font/woff2",
        "no-cache",
        "no-store",
        "must-revalidate",
        "same-origin",
        "same-site",
        "cross-origin",
        "strict-origin-when-cross-origin",
        "no-referrer",
        "unsafe-url",
        "force-cache",
        "only-if-cached",
        "no-cors",
        "utf-8",
        "base64url",
        "utf-16le",
        "en-us",
        "pt-br",
        "zh-hans",
        "1.2.0-beta",
        "v2.0.1",
        "123e4567-e89b-12d3-a456-426614174000",
        "x-request-id",
        "sec-fetch-mode",
        "if-none-match",
        "accept-language",
        "content-type",
        "access-control-allow-origin",
        "cache-control",
        "proxy-authorization",
        "www-authenticate",
        "user-agent",
        "set-cookie",
        "last-modified",
        "retry-after",
        "transfer-encoding",
        "keep-alive",
    ] {
        assert!(is_protocol_or_style_value(v), "{v}");
    }
}

#[test]
fn platform_and_html_attribute_tokens_are_excluded() {
    for v in [
        "linux-x64",
        "darwin-arm64",
        "win32-x64",
        "linux-musl",
        "freebsd-x64",
        "wasm32-unknown-unknown",
        "aria-label",
        "aria-hidden",
        "data-testid",
        "xmlns-xlink",
        "xlink-href",
    ] {
        assert!(is_protocol_or_style_value(v), "{v}");
    }
    assert!(is_protocol_or_style_value("x86_64"));
    assert!(is_protocol_or_style_value("aarch64"));
}

#[test]
fn filesystem_paths_urls_and_odd_characters_are_excluded() {
    for v in [
        "./data/seed.json",
        "../shared/config",
        "~/orders/cache",
        "/tmp/cache",
        "/usr/local/bin",
        "/etc/orders/app",
        "/var/lib/orders",
        "/opt/orders/run",
        "/home/app/orders",
        "/dev/shm/orders",
        "/proc/self/exe",
        "/mnt/data/orders",
        "/srv/orders/www",
        "config/default.yaml",
        "assets/logo.svg",
        "orders/export.csv",
        "docs/readme.md",
        "src/main.ts",
        "https://api.example.com/v1",
        "orders-*",
        "orders-high?x",
        "a=b-c",
        "user@host-name",
        "orders#high",
        "100%-width",
        "orders-(high)",
        "orders high-low",
        "orders-high\n",
    ] {
        assert!(is_protocol_or_style_value(v), "{v}");
    }
}

#[test]
fn domain_values_are_not_protocol_or_style_values() {
    for v in [
        "orders-high",
        "user:signup",
        "uploads/avatars",
        "feature-new-checkout",
        "svc-orders.v2",
        "order:created",
        "/api/v1/orders",
        "/orders/:id",
        "/users/{id}/avatar",
        "ORDER_CREATED",
        "ADD_TODO",
        "IN_PROGRESS",
        "user-uploads",
        "retry-queue",
        "tenant-events",
    ] {
        assert!(!is_protocol_or_style_value(v), "{v}");
    }
}

// ── file-level exclusions ──────────────────────────────────────────────────

fn excluded(path: &str) -> bool {
    is_excluded_file(path, "", &HashSet::new())
}

#[test]
fn f1_test_fixture_mock_story_and_seed_paths_are_excluded() {
    for p in [
        "src/a.test.ts",
        "src/a.spec.tsx",
        "src/tests/a.ts",
        "src/__tests__/a.ts",
        "tests/test_orders.py",
        "app/orders_test.py",
        "src/fixtures/x.ts",
        "fixtures/x.ts",
        "src/__mocks__/x.ts",
        "e2e/login.ts",
        "cypress/support/a.ts",
        "src/a.stories.tsx",
        "app/conftest.py",
        "conftest.py",
        "app/tests.py",
        "app/test_x.py",
        "orders/test_client.py",
        "app/seeds/orders.py",
        "db/seed/orders.ts",
        "src/test/helper.rs",
    ] {
        assert!(excluded(p), "{p}");
    }
    for p in [
        "src/latest/a.ts",
        "src/contest.ts",
        "app/orders.py",
        "src/seeded.ts",
        "src/attest.rs",
    ] {
        assert!(!excluded(p), "{p}");
    }
}

#[test]
fn f2_root_level_dot_dir_and_config_shaped_files_are_excluded() {
    for p in [
        "main.py",
        "index.ts",
        "lib.rs",
        ".storybook/preview.ts",
        ".github/scripts/a.py",
        "src/.eslintrc.js",
        "src/vite.config.ts",
        "vitest.config.ts",
        "src/jest.setup.ts",
        "src/app.conf.js",
        "src/eslintrc.js",
        "src/setupTests.ts",
        "src/test-setup.ts",
        "src/app.workspace.ts",
        "src/instrumentation.ts",
        "src/middleware.ts",
        "src/proxy.ts",
        "src/service-worker.ts",
        "src/sw.js",
        "src/manifest.ts",
        "src/reportWebVitals.ts",
        "src/polyfills.ts",
        "src/preload.ts",
        "src/env.ts",
        "src/global.ts",
        "src/globals.ts",
        "src/register.ts",
        "src/vite-env.d.ts",
        "src/next-env.d.ts",
    ] {
        assert!(excluded(p), "{p}");
    }
}

#[test]
fn f2_settings_and_deployment_directories_are_excluded_at_any_depth() {
    for p in [
        "app/settings.py",
        "app/settings/dev.py",
        "config/settings/prod.py",
        "src/config/queues.ts",
        "apps/api/conf/a.ts",
        "src/env/a.ts",
        "src/environments/environment.ts",
        "deploy/a.py",
        "infra/a.ts",
        "terraform/a.py",
        "k8s/a.py",
        "helm/a.py",
    ] {
        assert!(excluded(p), "{p}");
    }
    for p in [
        "src/api/orders.ts",
        "src/settings_view.ts",
        "src/configuration/a.ts",
        "src/envelope.ts",
        "app/orders/settings_page.py",
    ] {
        assert!(!excluded(p), "{p}");
    }
}

#[test]
fn f3_migrations_generated_declaration_and_emitted_files_are_excluded() {
    for p in [
        "db/migrations/0001.py",
        "db/migration/a.ts",
        "alembic/env_a.py",
        "app/alembic/versions/a.py",
        "app/versions/a.py",
        "src/generated/a.ts",
        "src/types.d.ts",
        "src/types.d.mts",
        "src/types.d.cts",
        "app/orders.pyi",
    ] {
        assert!(excluded(p), "{p}");
    }
    let emitted: HashSet<&str> = ["src/a.js"].into_iter().collect();
    assert!(is_excluded_file("src/a.js", "", &emitted));
    assert!(!is_excluded_file("src/b.js", "", &emitted));
}

#[test]
fn f3_generated_markers_in_the_first_ten_lines_exclude_a_file() {
    for marker in [
        "// @generated",
        "// Code generated by protoc. DO NOT EDIT.",
        "# DO NOT EDIT",
        "# do not edit",
        "// auto-generated by x",
        "// automatically generated",
        "// AUTOGENERATED",
    ] {
        let src = format!("{marker}\nconst a = 1;\n");
        assert!(
            is_excluded_file("src/a.ts", &src, &HashSet::new()),
            "{marker}"
        );
    }
    let line_ten = format!("{}// @generated\n", "\n".repeat(9));
    assert!(is_excluded_file("src/a.ts", &line_ten, &HashSet::new()));
    let line_eleven = format!("{}// @generated\n", "\n".repeat(10));
    assert!(!is_excluded_file("src/a.ts", &line_eleven, &HashSet::new()));
    assert!(!is_excluded_file(
        "src/a.ts",
        "const a = 1;\n",
        &HashSet::new()
    ));
}

#[test]
fn f4_scripts_tools_docs_examples_samples_and_benchmarks_are_excluded() {
    for p in [
        "scripts/a.ts",
        "app/scripts/a.py",
        "tools/a.rs",
        "docs/snippets/a.ts",
        "examples/a.py",
        "samples/a.ts",
        "benchmarks/a.rs",
    ] {
        assert!(excluded(p), "{p}");
    }
    assert!(!excluded("src/descriptions/a.ts"));
    assert!(!excluded("src/scripting/a.ts"));
}
