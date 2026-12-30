//! Clients that only a type names.

use super::*;

const TYPES: &str = "import type { SupabaseClient } from '@supabase/supabase-js';
import { createClient } from '@supabase/supabase-js';
";
const ASK: &str = ".from('orders').select('id');";

fn found(code: &str) -> RepoDatabase {
    let code = code.replace("ASK", ASK);
    let admin = "import { createClient } from '@supabase/supabase-js';
        export const supabaseAdmin = createClient(url, key);
        export function connect() { return createClient(url, key); }";
    let files = [
        ("src/a.ts", &*format!("{TYPES}{code}")),
        ("src/admin.ts", admin),
    ];
    read(&files)
}

#[test]
fn a_type_that_is_looked_up_names_the_client() {
    for code in [
        "interface Context { supabase: SupabaseClient }
         async function load(db: Context['supabase']) { db ASK }",
        "function first(db: SupabaseClient, id: string) {}
         function load(db: Parameters<typeof first>[0]) { db ASK }",
        "class Session { getClient() { return createClient(url, key); } }
         function load(db: ReturnType<Session['getClient']>) { db ASK }",
        "function load(db: typeof import('./admin').supabaseAdmin) { db ASK }",
        "function load(db: ReturnType<typeof import('./admin').connect>) { db ASK }",
        "async function createContext() { return { supabase: createClient(url, key) }; }
         type Context = Awaited<ReturnType<typeof createContext>>;
         function load(ctx: Context) { ctx.supabase ASK }",
    ] {
        let found = found(code);
        assert_eq!(found.queries.len(), 1, "{code}");
        assert_eq!(found.queries_not_read, [], "{code}");
    }
}

#[test]
fn a_type_that_is_looked_up_and_names_another_thing_is_no_client() {
    for code in [
        "interface Context { list: string[] }
         function load(db: Context['list']) { db ASK }",
        "function first(id: Store, db: SupabaseClient) {} interface Store { from(name: string): Q }
         function load(db: Parameters<typeof first>[0]) { db ASK }",
    ] {
        assert_eq!(found(code).queries.len(), 0, "{code}");
    }
}

#[test]
fn a_method_of_a_class_gives_its_client() {
    for code in [
        "class Session { private db = createClient(url, key); getClient() { return this.db; } }
         function load(session: Session) { session.getClient() ASK }",
        "class Session { getClient(): SupabaseClient { return this.made(); } }
         function run(body: (session: Session) => Promise<void>) {}
         run(async (session) => { session.getClient() ASK });",
    ] {
        assert_eq!(found(code).queries.len(), 1, "{code}");
    }
    // The class gives something else, or the function hands over another thing.
    for code in [
        "class Session { getClient() { return new Map(); } }
         function load(session: Session) { session.getClient() ASK }",
        "class Session { getClient(): SupabaseClient { return this.made(); } }
         function run(body: (id: string, session: Session) => Promise<void>) {}
         run(async (session) => { session.getClient() ASK });",
    ] {
        assert_eq!(found(code).queries.len(), 0, "{code}");
    }
}

#[test]
fn a_client_that_is_waited_for() {
    for code in [
        "async function make() { return createClient(url, key); }
         async function load() { const [db, rows] = await Promise.all([make(), other()]); db ASK }",
        "async function make() { return createClient(url, key); }
         make().then((db) => db ASK);",
        "for (const db of [createClient(url, key), createClient(url, anon)]) { db ASK }",
    ] {
        assert_eq!(found(code).queries.len(), 1, "{code}");
    }
    let second = "async function make() { return createClient(url, key); }
         async function load() { const [db, rows] = await Promise.all([other(), make()]); db ASK }";
    assert_eq!(found(second).queries.len(), 0);
}
