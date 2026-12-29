//! The cases the text of ARCH-SHARED-CONSTANT-1 names as correct or as not determined, and the
//! planted faults next to them.

use super::*;

fn run(pairs: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    SharedConstantChecker.check(&RepoView {
        spec: "test/repo",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

fn two(a: &str, b: &str) -> Vec<ArchViolation> {
    run(&[("src/a.ts", a), ("src/b.ts", b)])
}

fn grades(vs: &[ArchViolation]) -> Vec<ViolationGrade> {
    vs.iter().map(|v| v.grade).collect()
}

#[test]
fn a_route_in_a_link_a_redirect_a_request_or_a_matcher_is_correct() {
    let fetch = "fetch('/api/v1/orders');\n";
    for other in [
        "redirect('/api/v1/orders');\n",
        "router.get('/api/v1/orders', h);\n",
        "export const nav = [{ href: '/api/v1/orders' }];\n",
        "if (pathname === '/api/v1/orders') go();\n",
        "switch (pathname) { case '/api/v1/orders': go(); }\n",
        "export const config = { matcher: ['/api/v1/orders'] };\n",
        "export const Routes = { orders: '/api/v1/orders' } as const;\n",
    ] {
        let vs = two(fetch, other);
        assert!(vs.is_empty(), "{other} {vs:#?}");
    }
    let link = run(&[
        ("src/a.tsx", "const a = <Link href=\"/orders/new\" />;\n"),
        ("src/b.tsx", "const b = <Link to=\"/orders/new\" />;\n"),
    ]);
    assert!(link.is_empty(), "{link:#?}");
    let python = run(&[
        (
            "app/orders.py",
            "@app.route('/api/v1/orders')\ndef orders():\n    pass\n",
        ),
        (
            "app/mw.py",
            "def f(r):\n    if r.path == '/api/v1/orders':\n        pass\n",
        ),
    ]);
    assert!(python.is_empty(), "{python:#?}");
}

/// Each place that is compared is correct by itself: two of them make no row, and neither does one
/// beside a place whose use is not seen.
#[test]
fn a_route_that_is_only_compared_makes_no_row() {
    let ways = [
        "if (path === '/api/v1/orders') go();\n",
        "if (path != '/api/v1/orders') go();\n",
        "switch (path) { case '/api/v1/orders': go(); }\n",
    ];
    for way in ways {
        let vs = two(way, "function g() { return '/api/v1/orders'; }\n");
        assert!(vs.is_empty(), "{way} {vs:#?}");
    }
    let python = run(&[
        (
            "app/a.py",
            "def f(r):\n    return r.path == '/api/v1/orders'\n",
        ),
        ("app/b.py", "def g(r):\n    return '/api/v1/orders'\n"),
    ]);
    assert!(python.is_empty(), "{python:#?}");
    // Added to something, or given for a case, it is not compared.
    for other in [
        "function f(a) { const p = a + '/api/v1/orders'; return p; }\n",
        "function f(a) { switch (a) { case 1: return '/api/v1/orders'; } }\n",
    ] {
        let vs = two(other, "function g() { return '/api/v1/orders'; }\n");
        assert_eq!(grades(&vs), [ViolationGrade::Review], "{other}");
    }
}

#[test]
fn a_path_whose_use_is_not_seen_is_held_for_review() {
    let vs = two(
        "function f() { const p = '/uploads/avatars'; return p; }\n",
        "function g() { return '/uploads/avatars'; }\n",
    );
    assert_eq!(grades(&vs), [ViolationGrade::Review], "{vs:#?}");
}

#[test]
fn a_literal_the_type_checker_compares_with_a_type_is_correct() {
    let uses = [
        ("src/a.ts", "save({ status: 'in-progress' });\n"),
        ("src/b.ts", "save({ status: 'in-progress' });\n"),
    ];
    for (path, types) in [
        (
            "src/types/database.d.ts",
            "export type Status = 'in-progress' | 'done';\n",
        ),
        (
            "src/generated/db.ts",
            "export type Status = 'in-progress' | 'done';\n",
        ),
        (
            "packages/types/status.ts",
            "export type Status = 'in-progress' | 'done';\n",
        ),
        (
            "src/schema.ts",
            "export const Status = z.enum(['in-progress', 'done']);\n",
        ),
    ] {
        let vs = run(&[uses[0], uses[1], (path, types)]);
        assert!(vs.is_empty(), "{path} {vs:#?}");
    }
    let trpc = "throw new TRPCError({ code: 'BAD_REQUEST' });\n";
    assert!(two(trpc, trpc).is_empty());
    let auth = "supabase.auth.onAuthStateChange((e) => { if (e === 'SIGNED_IN') go(); });\n";
    assert!(two(auth, auth).is_empty());
}

#[test]
fn a_query_key_a_table_and_a_function_name_in_a_request_are_correct() {
    for (a, b) in [
        (
            "useQuery({ queryKey: ['order-items'], queryFn });\n",
            "queryClient.invalidateQueries({ queryKey: ['order-items'] });\n",
        ),
        (
            "useSWR('order-items', load);\n",
            "client.setQueryData(['order-items'], x);\n",
        ),
        (
            "db.from('order-items').select();\n",
            "db.from('order-items').delete();\n",
        ),
        (
            "supabase.functions.invoke('send-email');\n",
            "supabase.functions.invoke('send-email');\n",
        ),
    ] {
        let vs = two(a, b);
        assert!(vs.is_empty(), "{a} {vs:#?}");
    }
}

#[test]
fn programs_that_cannot_import_from_each_other_are_not_compared() {
    let channel = "publish('orders-high');\n";
    for other in ["supabase/functions/notify/index.ts", "public/embed.js"] {
        let vs = run(&[("src/a.ts", channel), (other, channel)]);
        assert!(vs.is_empty(), "{other} {vs:#?}");
    }
    let functions = run(&[
        ("supabase/functions/notify/index.ts", channel),
        ("supabase/functions/remind/index.ts", channel),
    ]);
    assert_eq!(grades(&functions), [ViolationGrade::Defect]);
}

#[test]
fn an_equal_rate_may_be_a_tax_and_a_discount() {
    let vs = two(
        "const tax = total * 0.12;\n",
        "const discount = total * 0.12;\n",
    );
    assert_eq!(grades(&vs), [ViolationGrade::Review]);
    assert!(
        vs[0].message.contains("by chance"),
        "the message says so: {}",
        vs[0].message
    );
}

#[test]
fn a_name_nothing_shows_the_meaning_of_is_held_for_review() {
    for src in [
        "open('week-view');\n",
        "function f() { return { code: 'QUOTA_EXCEEDED' }; }\n",
    ] {
        assert_eq!(grades(&two(src, src)), [ViolationGrade::Review], "{src}");
    }
}

#[test]
fn equal_names_of_two_kinds_of_thing_are_held_for_review() {
    for (a, b) in [
        (
            "storage.bucket('invoice-files');\n",
            "createQueue('invoice-files');\n",
        ),
        (
            "isFeatureEnabled('new-checkout');\n",
            "emit('new-checkout');\n",
        ),
    ] {
        assert_eq!(grades(&two(a, b)), [ViolationGrade::Review], "{a}");
    }
}

#[test]
fn the_event_names_of_an_outside_service_are_not_asserted() {
    let topic = "on('orders/create', handle);\n";
    let vs = run(&[
        ("src/webhooks/orders.ts", topic),
        ("src/webhooks/audit.ts", topic),
    ]);
    assert_eq!(grades(&vs), [ViolationGrade::Review]);
}

#[test]
fn the_names_the_rule_lists_stay_a_fault() {
    for (a, b) in [
        ("queue.add('orders-high');\n", "new Queue('orders-high');\n"),
        (
            "publish('user:signup');\n",
            "subscribe('user:signup', h);\n",
        ),
        (
            "supabase.channel('invoice-changes');\n",
            "supabase.channel('invoice-changes');\n",
        ),
        (
            "supabase.storage.from('user-uploads').upload(f);\n",
            "supabase.storage.from('user-uploads').remove(f);\n",
        ),
        (
            "isFeatureEnabled('new-checkout');\n",
            "useFlag('new-checkout');\n",
        ),
        (
            "track('checkout-started');\n",
            "analytics.track('checkout-started');\n",
        ),
        (
            "dispatch({ type: 'ORDER_CREATED' });\n",
            "bus.emit('ORDER_CREATED');\n",
        ),
        (
            "cache.get('user:profile');\n",
            "cache.del('user:profile');\n",
        ),
        (
            "export const ORDERS_QUEUE = 'orders-high';\n",
            "subscribe('orders-high');\n",
        ),
    ] {
        let vs = two(a, b);
        assert_eq!(grades(&vs), [ViolationGrade::Defect], "{a} {vs:#?}");
    }
}

#[test]
fn a_fault_lists_only_the_places_that_mean_the_same() {
    let vs = run(&[
        ("src/a.ts", "publish('orders-high');\n"),
        ("src/b.ts", "subscribe('orders-high');\n"),
        ("src/c.ts", "open('orders-high');\n"),
    ]);
    assert_eq!(grades(&vs), [ViolationGrade::Defect]);
    assert!(!vs[0].message.contains("src/c.ts"), "{}", vs[0].message);
}
