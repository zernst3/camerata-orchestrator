//! Names and functions that lead to each other on many ways: each is looked up once for the steps
//! that are left, however many ways lead to it.

use super::super::client::client;
use super::super::clients::Clients;
use super::*;

/// How many functions lead to the next two each.
const STAGES: usize = 11;

/// `a0` gives back what `a1` or `b1` gives, and so on; the last ones give `end`.
fn stages(end: &str) -> String {
    let mut code = String::from("import { createClient } from '@supabase/supabase-js';\n");
    for at in 0..STAGES {
        let next = at + 1;
        for side in ["a", "b"] {
            code.push_str(&format!(
                "function {side}{at}(x) {{ if (x) return a{next}(x); return b{next}(x); }}\n"
            ));
        }
    }
    for side in ["a", "b"] {
        code.push_str(&format!("function {side}{STAGES}() {{ return {end}; }}\n"));
    }
    code
}

fn looks(code: &str, name: &str) -> (bool, usize) {
    let files = [("src/a.ts".to_string(), code.to_string())];
    let (program, _) = Program::read(&files, |_| true);
    let (file, module) = program.files().next().expect("the file is read");
    let clients = Clients::new(&program);
    let member = module.members_called("from")[0];
    let object = module.tree.child(member, "object").expect("an object");
    assert_eq!(module.tree.text(object), name);
    let found = client(&clients, At { file, node: object });
    (found.is_some(), clients.looks())
}

#[test]
fn functions_that_lead_to_each_other_are_walked_once() {
    // Without a memory this takes 2^11 looks and more.
    let code = format!("{}a0(y).from('orders').select('id');", stages("other()"));
    let (_, looked) = looks(&code, "a0(y)");
    assert!(looked < 30 * STAGES, "{looked}");
}

#[test]
fn a_name_that_is_given_in_many_places_is_asked_once_for_each() {
    let mut code = String::from("let db; let other;\n");
    for _ in 0..200 {
        code.push_str("db = other; other = db;\n");
    }
    code.push_str("db.from('orders').select('id');");
    let (is_client, looked) = looks(&code, "db");
    assert!(!is_client);
    assert!(looked < 200 * 2 * 15, "{looked}");
}

#[test]
fn the_memory_does_not_change_what_is_found() {
    // The way through `a` is one step too long, the one through `near` is not.
    let mut code = String::from("import { createClient } from '@supabase/supabase-js';\n");
    code.push_str("const c0 = createClient(url, key);\n");
    for at in 1..=11 {
        code.push_str(&format!("const c{at} = c{};\n", at - 1));
    }
    let far = format!("{code}c11.from('orders').select('id');");
    let near = format!("{code}c3.from('orders').select('id');");
    let is_found = |code: &str| {
        let found = read(&[("src/a.ts", code)]);
        found.queries.len()
    };
    assert_eq!(is_found(&near), 1);
    assert_eq!(is_found(&far), 0);
    let both = format!("{far}\nc3.from('orders').select('id');");
    assert_eq!(is_found(&both), 1);
}
