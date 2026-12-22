//! Copies that the texts of the three rules call correct, next to a copy that stays a fault.

use super::*;

const WEB: &str = r#"{ "name": "web", "dependencies": { "react": "19", "vite": "7" } }"#;
const NEXT: &str = r#"{ "name": "web", "dependencies": { "react": "19", "next": "16" } }"#;

const HOOK: &str = "  useEffect(() => {
    function onDown(event) {
      if (box.current && !box.current.contains(event.target)) {
        setOpen(false);
      }
    }
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, []);";

fn menu(name: &str) -> String {
    format!(
        "import {{ useEffect, useRef, useState }} from 'react';\n\
         export function {name}() {{\n  const box = useRef(null);\n\
         \x20 const [open, setOpen] = useState(false);\n{HOOK}\n\
         \x20 return <div ref={{box}}>{{open}}</div>;\n}}\n"
    )
}

/// Two copies of one function under two names, at two paths, in a repository with `manifests`.
fn pair(a: &str, b: &str, manifests: &[(&str, &str)]) -> Vec<(String, String)> {
    let first = ts_discount("applyDiscount", "order", "user", "base", "0.2");
    let second = ts_discount("reducePrice", "order", "user", "base", "0.2");
    let mut all = files(manifests);
    all.extend(files(&[(a, first.as_str()), (b, second.as_str())]));
    all
}

const APART: [(&str, &str); 3] = [
    ("src/price.ts", "supabase/functions/pay/index.ts"),
    ("apps/web/src/price.ts", "apps/shop/src/price.ts"),
    ("src/price.ts", "examples/basic/price.ts"),
];

const MANIFESTS: [(&str, &str); 2] = [
    ("apps/web/package.json", r#"{ "name": "web" }"#),
    ("apps/shop/package.json", r#"{ "name": "shop" }"#),
];

#[test]
fn a_helper_in_programs_that_cannot_import_from_each_other_is_correct() {
    for (a, b) in APART {
        let all = pair(a, b, &MANIFESTS);
        assert!(found(CloneRule::NamingOneConcept, &all).is_empty(), "{b}");
    }
    let near = pair("src/price.ts", "src/cart.ts", &MANIFESTS);
    assert_eq!(found(CloneRule::NamingOneConcept, &near).len(), 1);
}

#[test]
fn packages_that_can_share_code_are_one_program() {
    let shared = [
        (
            "apps/web/package.json",
            r#"{ "name": "web", "dependencies": { "@acme/core": "*" } }"#,
        ),
        (
            "apps/shop/package.json",
            r#"{ "name": "shop", "dependencies": { "@acme/core": "*" } }"#,
        ),
        ("packages/core/package.json", r#"{ "name": "@acme/core" }"#),
    ];
    let all = pair(APART[1].0, APART[1].1, &shared);
    assert_eq!(found(CloneRule::NamingOneConcept, &all).len(), 1);
    let edge = pair(
        "supabase/functions/pay/index.ts",
        "supabase/functions/refund/index.ts",
        &[],
    );
    assert_eq!(found(CloneRule::NamingOneConcept, &edge).len(), 1);
}

#[test]
fn only_the_copies_that_can_share_code_are_listed() {
    let mut all = pair("src/price.ts", "src/cart.ts", &[]);
    let third = ts_discount("cutPrice", "order", "user", "base", "0.2");
    all.push(("supabase/functions/pay/index.ts".to_string(), third));
    let vs = found(CloneRule::NamingOneConcept, &all);
    assert_eq!(vs.len(), 1);
    let paths: Vec<&str> = vs[0].facts.sites.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths, ["src/cart.ts", "src/price.ts"]);
}

/// A decision may be a price or a permission: the candidate stays, with the reason.
#[test]
fn a_decision_in_separate_programs_stays_and_says_why_it_may_be_correct() {
    for (a, b) in APART {
        let vs = found(CloneRule::SingleSourceLogic, &pair(a, b, &MANIFESTS));
        assert_eq!(vs.len(), 1, "{b}");
        assert!(vs[0].facts.correct_reason.is_some(), "{b}");
    }
    let near = found(
        CloneRule::SingleSourceLogic,
        &pair("src/price.ts", "src/cart.ts", &MANIFESTS),
    );
    assert_eq!(near[0].facts.correct_reason, None);
}

#[test]
fn a_hint_in_the_browser_next_to_the_server_stays_and_says_so() {
    let mut all = pair(
        "components/Total.tsx",
        "app/api/pay/route.ts",
        &[("package.json", NEXT)],
    );
    all[1].1.insert_str(0, "'use client';\n");
    let vs = found(CloneRule::SingleSourceLogic, &all);
    assert_eq!(vs.len(), 1);
    assert!(vs[0]
        .facts
        .correct_reason
        .is_some_and(|r| r.contains("browser")));
    // Two copies on the server are a fault, whatever the browser does.
    let more = ts_discount("third", "order", "user", "base", "0.3");
    all.push(("app/api/refund/route.ts".to_string(), more));
    let vs = found(CloneRule::SingleSourceLogic, &all);
    assert_eq!(vs[0].facts.correct_reason, None);
    // And so are two copies in the browser.
    let web = pair("src/a.ts", "src/b.ts", &[("package.json", WEB)]);
    assert_eq!(
        found(CloneRule::SingleSourceLogic, &web)[0]
            .facts
            .correct_reason,
        None
    );
}

#[test]
fn a_component_that_a_tool_copied_into_the_project_is_correct() {
    let (a, b) = (menu("Menu"), menu("Picker"));
    let at = |x: &str, y: &str| {
        found(
            CloneRule::SharedPrimitive,
            &files(&[("package.json", WEB), (x, &a), (y, &b)]),
        )
    };
    assert_eq!(at("src/Menu.tsx", "src/Picker.tsx").len(), 1);
    assert!(at("src/components/ui/menu.tsx", "src/Picker.tsx").is_empty());
    assert!(at("src/components/ui/menu.tsx", "src/components/ui/picker.tsx").is_empty());
}

#[test]
fn a_function_of_a_few_lines_is_no_helper_under_two_names() {
    let short = |name: &str| {
        format!(
            "export function {name}(a, b) {{\n\
             \x20 return a.x > 1 && b.y < 2 ? a.x * b.y + 3 : a.z === 4 && b.w !== 5 ? a.z - b.w / 6 : a.q > 7 ? a.q % 8 : b.r;\n}}\n"
        )
    };
    let all = files(&[
        ("src/a.ts", &short("slug")),
        ("src/b.ts", &short("urlPart")),
    ]);
    assert!(!index_of(&all).families.is_empty(), "the copies are seen");
    assert!(found(CloneRule::NamingOneConcept, &all).is_empty());
}
