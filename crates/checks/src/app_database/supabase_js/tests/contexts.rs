//! Clients that come from around a function: from a wrapper, a context or a store.

use super::*;

const TYPES: &str = "import type { SupabaseClient } from '@supabase/supabase-js';
import { createClient } from '@supabase/supabase-js';
import { createContext, useContext } from 'react';
";
const ASK: &str = ".from('orders').select('id');";

fn queries(code: &str) -> usize {
    let code = code.replace("ASK", ASK);
    read(&[("src/a.ts", &format!("{TYPES}{code}"))])
        .queries
        .len()
}

#[test]
fn a_wrapper_says_what_its_function_gets() {
    for code in [
        "type Handler<T> = (user: string, db: SupabaseClient<Shop>) => T;
         function withUser<T>(run: Handler<T>) { return () => run('a', client()); }
         withUser((user, db) => db ASK);",
        "interface Context { asUser: { db: SupabaseClient } }
         function define(definition: { input: string; run(ctx: Context, input: string): void }) {}
         define({ input: 'x', async run(ctx, input) { ctx.asUser.db ASK } });
         define({ input: 'x', run: (ctx) => { const db = ctx.asUser.db; db ASK } });",
        "function withClient(run) { const db = createClient(url, key); return run('a', db); }
         withClient((user, db) => db ASK);",
        "type Store = { load(db: SupabaseClient): void };
         const store: Store = { load(db) { db ASK } };",
    ] {
        let expected = code.matches("ASK").count();
        assert_eq!(queries(code), expected, "{code}");
    }
}

#[test]
fn a_context_gives_what_its_type_says() {
    for code in [
        "const Shop = createContext<{ db: SupabaseClient } | undefined>(undefined);
         const useShop = () => { const shop = useContext(Shop); if (!shop) throw 1; return shop; };
         const { db } = useShop(); db ASK",
        "interface Held { db: SupabaseClient; token: string }
         const Shop = createContext<Api<Held> | null>(null); let old: Api<Held> | null = null;
         const useShop = () => { let s = useContext(Shop); if (!s) s = old; return useStore(s); };
         const { db } = useShop(); db ASK",
        "const Shop = createContext<{ db: SupabaseClient } | null>(null);
         useContext(Shop).db ASK",
    ] {
        assert_eq!(queries(code), 1, "{code}");
    }
}

#[test]
fn a_function_without_types_gets_the_client_of_its_callers() {
    for code in [
        "const clean = async (db, table) => { await db ASK }; clean(createClient(url, key), 'orders');",
        "function clean({ db }) { return db ASK } const db = createClient(url, key); clean({ db });",
        "function outer(db) { return inner(db); } function inner(db) { return db ASK }
         outer(createClient(url, key));",
    ] {
        assert_eq!(queries(code), 1, "{code}");
    }
    assert_eq!(
        queries("function clean(db) { return db ASK } clean(other());"),
        0
    );
    let itself = "function again(db) { again(db); return db ASK }";
    assert_eq!(queries(itself), 0);
}

#[test]
fn another_thing_from_a_wrapper_is_no_client() {
    for code in [
        "type Handler = (user: string, list: Map<string, string>) => void;
         function withUser(run: Handler) {} withUser((user, list) => list ASK);",
        "const Shop = createContext<{ list: string[]; db: SupabaseClient } | null>(null);
         const { list } = useContext(Shop); list ASK",
        "define({ run(ctx) { ctx.db ASK } });",
    ] {
        assert_eq!(queries(code), 0, "{code}");
    }
}
