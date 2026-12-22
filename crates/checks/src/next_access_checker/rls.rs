//! What the repository's own SQL says about who the database lets in.
//!
//! The question is asked only for a client that carries the visitor's session (or nobody's): for
//! it, row level security decides. The answer is "protected" only when the migrations show it:
//! row level security is on and the policies name the person asking. When the SQL does not show
//! it, the answer is [`Verdict::NotShown`] and never a fault, because the setting may have been
//! made outside the repository.

use std::collections::{BTreeSet, HashMap};

use super::data::Thing;
use super::words::Op;
use crate::arch_checker::RepoView;
use crate::supabase::splitter::{split_statements, split_statements_strict};
use crate::supabase::timeline::{build_timeline_from_globs, Timeline};

/// What the database does for a visitor's client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    /// Row level security is on and names the person asking.
    Protected,
    /// Anybody who is signed in gets every row; nobody else gets any.
    SignedInOnly,
    /// A policy lets everybody in.
    EverybodyByPolicy,
    /// Row level security is off for the table.
    Off,
    NotShown(String),
}

/// Who one policy lets in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admits {
    ByName,
    SignedIn,
    Everybody,
    /// A condition that says nothing about the person (`published = true`).
    Unclear,
}

pub(super) struct Database {
    timeline: Timeline,
    /// The name and the rule of every policy, by file and line.
    policies: HashMap<(String, usize), Vec<(String, String)>>,
    /// The last `alter policy` of a policy, by its name.
    altered: HashMap<String, String>,
    /// Function name to its lower case definition.
    functions: HashMap<String, String>,
    /// A loop or a trigger switches row level security on for tables it does not write out.
    switched_on_elsewhere: bool,
    /// Files that hold a statement nobody can read to its end.
    unreadable: BTreeSet<String>,
    /// More than one database project, and no way to tell which one the app uses.
    several: bool,
    empty: bool,
}

impl Database {
    /// The SQL that belongs to the app in folder `app`: its own when it has any, else the
    /// repository's.
    pub(super) fn read(files: &[(String, String)], app: &str) -> Self {
        let sql: Vec<&(String, String)> = files
            .iter()
            .filter(|(p, _)| p.ends_with(".sql") && !p.contains("node_modules/"))
            .collect();
        let own: Vec<&(String, String)> = sql
            .iter()
            .copied()
            .filter(|(p, _)| !app.is_empty() && p.starts_with(&format!("{app}/")))
            .collect();
        let chosen = if own.is_empty() { sql } else { own };
        let projects: BTreeSet<&str> = chosen
            .iter()
            .filter_map(|(p, _)| p.find("supabase/migrations/").map(|at| &p[..at]))
            .collect();
        let chosen: Vec<(String, String)> = chosen.into_iter().cloned().collect();
        let timeline = build_timeline_from_globs(
            &RepoView {
                spec: "",
                files: &chosen,
            },
            &["**/*.sql"],
            &[],
        );
        let mut db = Database {
            timeline,
            policies: HashMap::new(),
            altered: HashMap::new(),
            functions: HashMap::new(),
            switched_on_elsewhere: false,
            unreadable: BTreeSet::new(),
            several: projects.len() > 1,
            empty: chosen.is_empty(),
        };
        let mut sorted: Vec<&(String, String)> = chosen.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, text) in sorted {
            if split_statements_strict(text).is_err() {
                db.unreadable.insert(path.clone());
            }
            for s in split_statements(text) {
                let lower = s.text.to_ascii_lowercase();
                let writes_it_out = lower.starts_with("alter table");
                if !writes_it_out && lower.contains("enable row level security") {
                    db.switched_on_elsewhere = true;
                }
                if let Some((name, rule)) = policy_of(&lower, "create") {
                    db.policies
                        .entry((path.clone(), s.line))
                        .or_default()
                        .push((name, rule));
                } else if let Some((name, rule)) = policy_of(&lower, "alter") {
                    if rule.contains(" using") || rule.contains(" with check") {
                        db.altered.insert(name, rule);
                    }
                } else if lower.starts_with("create") && lower.contains(" function ") {
                    if let Some(at) = lower.find(" function ") {
                        let name = lower[at + 10..].split('(').next().unwrap_or("").trim();
                        db.functions.insert(bare(name).to_string(), lower.clone());
                    }
                }
            }
        }
        db
    }

    /// What the database does when a visitor's client does `op` on `name`.
    pub(super) fn decide(&self, name: &str, schema: Option<&str>, thing: Thing, op: Op) -> Verdict {
        if self.empty {
            return Verdict::NotShown(
                "the code that was inspected holds no database migrations, so it does not show whether row level security is on"
                    .to_string(),
            );
        }
        if self.several {
            return Verdict::NotShown(
                "there is more than one database project and the code does not show which one this app uses".to_string(),
            );
        }
        match thing {
            Thing::Function => self.decide_function(name),
            Thing::Bucket => self.decide_bucket(name, op),
            Thing::Table => self.decide_table(name, schema, op),
        }
    }

    fn decide_function(&self, name: &str) -> Verdict {
        match self.functions.get(&name.to_ascii_lowercase()) {
            Some(text) if names_the_person(text) => Verdict::Protected,
            _ => Verdict::NotShown(format!(
                "the code does not show whether the database function `{name}` checks who is asking"
            )),
        }
    }

    fn decide_bucket(&self, name: &str, op: Op) -> Verdict {
        let not_shown = || {
            Verdict::NotShown(format!(
                "the code does not show who may use the file store `{name}`"
            ))
        };
        let key = ("storage".to_string(), "objects".to_string());
        let Some(state) = self.timeline.tables.get(&key) else {
            return not_shown();
        };
        let quoted = format!("'{}'", name.to_ascii_lowercase());
        let texts: Vec<String> = self
            .texts_of(state)
            .into_iter()
            .filter(|t| t.contains(&quoted) && applies(t, op))
            .collect();
        if !texts.is_empty() && texts.iter().all(|t| self.admits(t, op) == Admits::ByName) {
            Verdict::Protected
        } else {
            not_shown()
        }
    }

    /// Whether the policies of a table give a row to the person it belongs to, and none of them
    /// gives every row to everybody.
    pub(super) fn keeps_for_owner(&self, name: &str, schema: Option<&str>, op: Op) -> bool {
        let Some(state) = self.table(name, schema).filter(|s| s.rls_enabled) else {
            return false;
        };
        let admits: Vec<Admits> = self
            .texts_of(state)
            .iter()
            .filter(|t| applies(t, op))
            .map(|t| self.admits(t, op))
            .collect();
        !self.several
            && admits.contains(&Admits::ByName)
            && !admits.contains(&Admits::Everybody)
            && !admits.contains(&Admits::SignedIn)
    }

    fn table(
        &self,
        name: &str,
        schema: Option<&str>,
    ) -> Option<&crate::supabase::timeline::TableState> {
        let (schema, table) = match (schema, name.split_once('.')) {
            (Some(s), _) => (s, name),
            (None, Some((s, t))) => (s, t),
            (None, None) => ("public", name),
        };
        self.timeline
            .tables
            .iter()
            .find(|((s, t), _)| s.eq_ignore_ascii_case(schema) && t.eq_ignore_ascii_case(table))
            .map(|(_, state)| state)
    }

    fn decide_table(&self, name: &str, schema: Option<&str>, op: Op) -> Verdict {
        let Some(state) = self.table(name, schema) else {
            return Verdict::NotShown(format!(
                "no migration in the code creates `{name}`, so it does not show whether row level security is on"
            ));
        };
        let own_files = state
            .policies
            .iter()
            .map(|p| &p.established_at)
            .chain(&state.rls_established_at);
        for place in own_files {
            if self.unreadable.contains(&place.file) {
                return Verdict::NotShown(format!(
                    "`{}` could not be read to its end, so the code does not show whether row level security is on for `{name}`",
                    place.file
                ));
            }
        }
        if !state.rls_enabled {
            let turned_off = !state.repo_created && state.rls_established_at.is_some();
            return if (state.repo_created || turned_off)
                && !self.switched_on_elsewhere
                && self.unreadable.is_empty()
            {
                Verdict::Off
            } else {
                Verdict::NotShown(format!(
                    "the migrations do not show whether row level security is on for `{name}`"
                ))
            };
        }
        let mut names_nobody = false;
        let mut signed_in = false;
        let mut limited_by_name = false;
        let mut everybody = false;
        for text in self.texts_of(state).iter().filter(|t| applies(t, op)) {
            let admits = self.admits(text, op);
            if text.contains(" as restrictive") {
                limited_by_name |= admits == Admits::ByName;
                continue;
            }
            match admits {
                Admits::ByName => {}
                Admits::SignedIn => signed_in = true,
                Admits::Everybody => everybody = true,
                Admits::Unclear => names_nobody = true,
            }
        }
        if limited_by_name {
            Verdict::Protected
        } else if everybody {
            Verdict::EverybodyByPolicy
        } else if names_nobody {
            Verdict::NotShown(format!(
                "row level security is on for `{name}`, and one of its policies does not say who is asking"
            ))
        } else if signed_in {
            Verdict::SignedInOnly
        } else {
            Verdict::Protected
        }
    }

    /// The text of every policy that stands on a table today.
    fn texts_of(&self, state: &crate::supabase::timeline::TableState) -> Vec<String> {
        state
            .policies
            .iter()
            .map(|p| {
                let place = (p.established_at.file.clone(), p.established_at.line);
                let own = self.policies.get(&place).and_then(|texts| {
                    let name = p.name.to_ascii_lowercase();
                    texts
                        .iter()
                        .find(|(n, _)| *n == name)
                        .or_else(|| texts.first())
                });
                let own = own.map(|(_, rule)| rule.clone()).unwrap_or_default();
                match self.altered.get(&p.name.to_ascii_lowercase()) {
                    // The change says what is allowed now; for whom and for what stays.
                    Some(change) => {
                        let head = own.find(" using").or_else(|| own.find(" with check"));
                        let tail = change.find(" using").or_else(|| change.find(" with check"));
                        match (head, tail) {
                            (Some(h), Some(t)) => format!("{}{}", &own[..h], &change[t..]),
                            _ => own,
                        }
                    }
                    None => own,
                }
            })
            .collect()
    }

    fn admits(&self, text: &str, op: Op) -> Admits {
        let condition = condition_of(text, op);
        let squeezed: String = condition.chars().filter(|c| !c.is_whitespace()).collect();
        let bare_condition = squeezed.trim_matches(|c| c == '(' || c == ')');
        let to_signed_in = roles_of(text)
            .is_some_and(|r| r.iter().all(|r| !matches!(r.as_str(), "anon" | "public")));
        if bare_condition == "true" {
            return if to_signed_in {
                Admits::SignedIn
            } else {
                Admits::Everybody
            };
        }
        if bare_condition == "false" {
            return Admits::ByName;
        }
        let only_signed_in = squeezed.contains("auth.role()='authenticated'")
            || squeezed.contains("auth.role())='authenticated'")
            || ["auth.uid()", "selectauth.uid()"].iter().any(|u| {
                bare_condition.replace(')', "") == format!("{}isnotnull", u.replace(')', ""))
            });
        if only_signed_in {
            return Admits::SignedIn;
        }
        if self.names(&condition, 0) {
            Admits::ByName
        } else {
            Admits::Unclear
        }
    }

    /// Whether a condition names the person asking, itself or through a function it calls.
    fn names(&self, condition: &str, depth: usize) -> bool {
        if names_the_person(condition) {
            return true;
        }
        if depth > 4 {
            return false;
        }
        let mut start = None;
        for (at, c) in condition.char_indices() {
            if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
                start.get_or_insert(at);
            } else {
                if c == '(' {
                    let called = start.map(|s| bare(&condition[s..at]));
                    if let Some(body) = called.and_then(|n| self.functions.get(n)) {
                        if self.names(body.split_once('(').map_or("", |b| b.1), depth + 1) {
                            return true;
                        }
                    }
                }
                start = None;
            }
        }
        false
    }
}

fn names_the_person(text: &str) -> bool {
    ["auth.uid()", "auth.jwt()", "auth.email()", "request.jwt"]
        .iter()
        .any(|n| text.contains(n))
}

/// The last part of a dotted name, without quotes.
fn bare(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name).trim_matches('"')
}

/// The name of a policy and its rule: the statement without the name, which is free text, and
/// with one space where it breaks its lines.
fn policy_of(statement: &str, verb: &str) -> Option<(String, String)> {
    let mut text = String::new();
    let mut quote = None;
    for c in statement.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            _ => {}
        }
        if quote.is_some() || !c.is_whitespace() {
            text.push(c);
        } else if !text.ends_with(' ') {
            text.push(' ');
        }
    }
    let rest = text.strip_prefix(verb)?.strip_prefix(" policy ")?;
    let (name, rule) = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => rest.split_once(' ')?,
    };
    // `supabase db pull` writes every name in quotes: `"auth"."uid"() = "user_id"`.
    let rule = rule.trim().replace('"', "");
    Some((name.to_string(), format!("{verb} policy {rule}")))
}

/// The part of a policy before its conditions: name, table, command and roles.
fn head_of(text: &str) -> &str {
    let end = text
        .find(" using")
        .into_iter()
        .chain(text.find(" with check"))
        .min();
    &text[..end.unwrap_or(text.len())]
}

fn applies(text: &str, op: Op) -> bool {
    let roles = roles_of(text);
    if roles.is_some_and(|r| {
        r.iter()
            .all(|r| !matches!(r.as_str(), "anon" | "authenticated" | "public"))
    }) {
        return false;
    }
    let head = head_of(text);
    let after = head.rfind(" for ").map(|at| &head[at + 5..]);
    match after.and_then(|a| a.split_whitespace().next()) {
        Some("select") => op == Op::Read,
        Some("insert") => op == Op::Create,
        Some("update" | "delete") => op == Op::Change,
        _ => true,
    }
}

fn roles_of(text: &str) -> Option<Vec<String>> {
    let head = head_of(text);
    let at = head.rfind(" to ")?;
    Some(
        head[at + 4..]
            .split(',')
            .map(|r| r.trim().trim_matches('"').to_string())
            .collect(),
    )
}

/// The condition that counts for `op`: `with check` for a new row, else `using`.
fn condition_of(text: &str, op: Op) -> String {
    let check = text.find(" with check").map(|at| &text[at + 11..]);
    let using = text.find(" using").map(|at| {
        let end = text.find(" with check").filter(|c| *c > at);
        &text[at + 6..end.unwrap_or(text.len())]
    });
    let chosen = if op == Op::Create {
        check.or(using)
    } else {
        using.or(check)
    };
    chosen
        .unwrap_or("")
        .trim()
        .trim_end_matches(';')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decide(sql: &str, table: &str, op: Op) -> Verdict {
        let files = vec![(
            "supabase/migrations/20260101000000_init.sql".to_string(),
            sql.to_string(),
        )];
        Database::read(&files, "").decide(table, None, Thing::Table, op)
    }

    const TABLE: &str = "create table invoices (id uuid primary key, user_id uuid);\n";
    const ON: &str = "alter table invoices enable row level security;\n";

    #[test]
    fn a_policy_that_names_the_person_protects() {
        for policy in [
            "create policy own on invoices for select using (auth.uid() = user_id);",
            "create policy own on invoices using ((select auth.uid()) = user_id);",
            "create policy \"Own rows\" on public.invoices for all to authenticated using (user_id = (auth.jwt() ->> 'sub')::uuid);",
            "create policy team on invoices for select using (exists (select 1 from members m where m.org = org and m.user_id = auth.uid()));",
        ] {
            let sql = format!("{TABLE}{ON}{policy}");
            assert_eq!(decide(&sql, "invoices", Op::Read), Verdict::Protected, "{policy}");
        }
    }

    #[test]
    fn a_policy_that_names_the_person_through_a_function_protects() {
        let sql = format!(
            "{TABLE}{ON}create function private.my_orgs() returns setof uuid language sql as $$ select org from members where user_id = auth.uid() $$;\ncreate policy team on invoices for select using (org in (select private.my_orgs()));"
        );
        assert_eq!(decide(&sql, "invoices", Op::Read), Verdict::Protected);
        let unknown = sql.replace("auth.uid()", "'x'");
        assert!(matches!(
            decide(&unknown, "invoices", Op::Read),
            Verdict::NotShown(_)
        ));
    }

    #[test]
    fn row_level_security_with_no_policy_lets_nobody_in() {
        assert_eq!(
            decide(&format!("{TABLE}{ON}"), "invoices", Op::Read),
            Verdict::Protected
        );
    }

    #[test]
    fn an_open_policy_a_signed_in_policy_and_no_row_level_security_are_told_apart() {
        let with = |p: &str| decide(&format!("{TABLE}{ON}{p}"), "invoices", Op::Read);
        assert_eq!(
            with("create policy a on invoices for select using (true);"),
            Verdict::EverybodyByPolicy
        );
        for p in [
            "create policy a on invoices for select to authenticated using (true);",
            "create policy a on invoices for select using (auth.role() = 'authenticated');",
            "create policy a on invoices for select using ((select auth.uid()) is not null);",
        ] {
            assert_eq!(with(p), Verdict::SignedInOnly, "{p}");
        }
        assert_eq!(decide(TABLE, "invoices", Op::Read), Verdict::Off);
    }

    #[test]
    fn the_policy_of_another_command_does_not_count() {
        let sql = format!(
            "{TABLE}{ON}create policy a on invoices for insert with check (true);\ncreate policy b on invoices for select using (auth.uid() = user_id);"
        );
        assert_eq!(decide(&sql, "invoices", Op::Read), Verdict::Protected);
        assert_eq!(
            decide(&sql, "invoices", Op::Create),
            Verdict::EverybodyByPolicy
        );
    }

    #[test]
    fn a_dropped_policy_and_a_changed_one_are_read_as_they_stand_today() {
        let sql = format!(
            "{TABLE}{ON}create policy a on invoices for select using (true);\ndrop policy a on invoices;\ncreate policy b on invoices for select using (auth.uid() = user_id);"
        );
        assert_eq!(decide(&sql, "invoices", Op::Read), Verdict::Protected);
        let sql = format!(
            "{TABLE}{ON}create policy b on invoices for select using (auth.uid() = user_id);\nalter policy b on invoices using (true);"
        );
        assert_eq!(
            decide(&sql, "invoices", Op::Read),
            Verdict::EverybodyByPolicy
        );
    }

    #[test]
    fn what_the_sql_does_not_show_is_not_shown() {
        for (sql, why) in [
            ("create table other (id uuid);", "no migration"),
            (
                "create table invoices (id uuid);\ndo $$ begin execute format('alter table %I enable row level security', 'invoices'); end $$;",
                "a loop switches it on",
            ),
            (
                "create policy a on invoices for select using (auth.uid() = user_id);",
                "a policy and nothing else",
            ),
            (
                "create table invoices (id uuid);\ncreate function broken() as $$ select 1",
                "a file that ends in the middle",
            ),
        ] {
            assert!(
                matches!(decide(sql, "invoices", Op::Read), Verdict::NotShown(_)),
                "{why}"
            );
        }
        assert!(matches!(
            Database::read(&[], "").decide("invoices", None, Thing::Table, Op::Read),
            Verdict::NotShown(_)
        ));
    }

    #[test]
    fn two_database_projects_are_told_apart_by_the_apps_folder() {
        let on = format!("{TABLE}{ON}");
        let files: Vec<(String, String)> = [
            ("apps/web/supabase/migrations/1_a.sql", on.as_str()),
            ("apps/shop/supabase/migrations/1_a.sql", TABLE),
        ]
        .iter()
        .map(|(p, t)| ((*p).to_string(), (*t).to_string()))
        .collect();
        let ask = |app: &str| {
            Database::read(&files, app).decide("invoices", None, Thing::Table, Op::Read)
        };
        assert_eq!(ask("apps/web"), Verdict::Protected);
        assert_eq!(ask("apps/shop"), Verdict::Off);
        assert!(matches!(ask("apps/admin"), Verdict::NotShown(_)));
    }

    #[test]
    fn a_file_store_is_protected_by_its_own_policy_only() {
        let sql = "create policy p on storage.objects for select using (bucket_id = 'receipts' and auth.uid()::text = owner);";
        let files = vec![("supabase/migrations/1_a.sql".to_string(), sql.to_string())];
        let db = Database::read(&files, "");
        assert_eq!(
            db.decide("receipts", None, Thing::Bucket, Op::Read),
            Verdict::Protected
        );
        assert!(matches!(
            db.decide("photos", None, Thing::Bucket, Op::Read),
            Verdict::NotShown(_)
        ));
    }

    /// The name of a policy is free text: `to`, `for` and `using` in it say nothing, and a line
    /// may break anywhere.
    #[test]
    fn the_name_of_a_policy_and_its_line_breaks_change_nothing() {
        let on = "alter table invoices enable row level security;\n";
        for (rule, wanted) in [
            (
                "CREATE POLICY \"Allow full access to own invoices\"\n    ON invoices\nUSING (user_id = auth.uid())\nWITH CHECK (user_id = auth.uid());",
                Verdict::Protected,
            ),
            (
                "create policy \"give access to all\" on invoices using (true);",
                Verdict::EverybodyByPolicy,
            ),
            (
                "create policy \"open for insert to staff using a link\" on invoices\nfor select\nto authenticated\nusing (true);",
                Verdict::SignedInOnly,
            ),
            (
                "create policy \"for the service\" on invoices to service_role using (true);",
                Verdict::Protected,
            ),
        ] {
            let sql = format!("{TABLE}{on}{rule}");
            assert_eq!(decide(&sql, "invoices", Op::Read), wanted, "{rule}");
        }
        let changed = format!(
            "{TABLE}{on}create policy \"access to own using id\" on invoices using (user_id = auth.uid());\nalter policy \"access to own using id\" on invoices\nusing (true);"
        );
        assert_eq!(
            decide(&changed, "invoices", Op::Read),
            Verdict::EverybodyByPolicy
        );
    }

    /// What `supabase db pull` and `pg_dump` write: every name in quotes.
    #[test]
    fn a_policy_with_every_name_in_quotes() {
        let sql = format!(
            "{TABLE}{ON}create policy \"Own rows\" on \"public\".\"invoices\" for update using ((\"auth\".\"uid\"() = \"user_id\")) with check ((\"auth\".\"uid\"() = \"user_id\"));\ncreate policy \"New rows\" on \"public\".\"invoices\" for insert to \"authenticated\" with check (true);\ncreate policy \"All rows\" on \"public\".\"invoices\" for select using (true);"
        );
        assert_eq!(decide(&sql, "invoices", Op::Change), Verdict::Protected);
        assert_eq!(decide(&sql, "invoices", Op::Create), Verdict::SignedInOnly);
        assert_eq!(
            decide(&sql, "invoices", Op::Read),
            Verdict::EverybodyByPolicy
        );
    }
}
