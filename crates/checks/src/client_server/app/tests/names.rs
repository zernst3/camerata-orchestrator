//! Names that get another value, and texts that are put together with a name.

use super::one;

#[test]
fn a_loop_may_give_a_name_another_value() {
    for changed in [
        "let p = '/v1/a'; for (p of list) x(); fetch(p);",
        "let p = '/v1/a'; for (p in list) x(); fetch(p);",
        "let p = '/v1/a'; for await (p of list) x(); fetch(p);",
        "let p = '/v1/a'; for ([p] of list) x(); fetch(p);",
        "const o = { p: '/v1/a' }; for (o.p of list) x(); fetch(o.p);",
    ] {
        assert_eq!(one(changed), ["a.ts:1 GET run time"], "{changed}");
    }
    for kept in [
        "const p = '/v1/a'; for (const p of list) x(p); fetch(p);",
        "const p = '/v1/a'; for (let p in list) x(p); fetch(p);",
        "const o = { p: '/v1/a' }; for (o.q of list) x(); fetch(o.p);",
    ] {
        assert_eq!(one(kept), ["a.ts:1 GET /v1/a"], "{kept}");
    }
}

#[test]
fn what_stands_between_the_parts_of_a_list_may_have_a_name() {
    for (source, read) in [
        ("fetch(['/v1', 'a'].join('/'));", "/v1/a"),
        ("const s = '/'; fetch(['/v1', 'a'].join(s));", "/v1/a"),
        ("fetch(['/v1', 'a'].join(sep));", "/v1{value}"),
        ("fetch(['/v1/a', 'b'].join());", "/v1/a,b"),
    ] {
        assert_eq!(one(source), [format!("a.ts:1 GET {read}")], "{source}");
    }
}
