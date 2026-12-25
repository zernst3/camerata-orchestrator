//! A table that a query reaches through another one, and the way there.

use super::*;

const TABLES: &str = "create table profiles (id uuid primary key, full_name text);
create table tasks (id uuid primary key, title text, owner_id uuid references profiles(id),
  checked_by uuid constraint tasks_checker references profiles(id),
  parent_id uuid references tasks(id));
create table tags (id uuid primary key, label text);
create table task_tags (task_id uuid references tasks(id), tag_id uuid references tags(id));
create table notes (id uuid primary key, task_id uuid references tasks(id), body text);
create view busy as select id, title from tasks;";

fn asked(table: &str, select: &str) -> Comparison {
    let code = format!("supabase.from('{table}').select('{select}');");
    compared(&[TABLES], &code)
}

#[test]
fn a_way_that_the_files_show_is_compared_in_full() {
    for (table, select) in [
        ("tasks", "id, profiles!tasks_owner_id_fkey(full_name)"),
        ("tasks", "id, owner:profiles!owner_id(full_name)"),
        ("tasks", "id, profiles!tasks_checker!inner(full_name)"),
        ("tasks", "id, owner:owner_id(full_name)"),
        ("tasks", "id, checker:tasks_checker(full_name)"),
        ("tasks", "id, parent:tasks!parent_id(title)"),
        ("tasks", "id, tags(label)"),
        ("tasks", "id, tags!task_tags(label)"),
        ("tags", "id, tasks!inner(title)"),
        ("tasks", "id, notes(body)"),
        (
            "notes",
            "id, tasks!left(title, profiles!owner_id(full_name))",
        ),
        ("profiles", "id, tasks!tasks_owner_id_fkey(title)"),
    ] {
        let found = asked(table, select);
        assert!(differences(&found).is_empty(), "{select}: {found:?}");
        assert_eq!(found.compared, 1, "{select}: {:?}", found.not_compared);
    }
}

#[test]
fn a_way_that_no_file_shows_is_said() {
    for (table, select, name, words) in [
        (
            "tasks",
            "id, profiles!tasks_user_id_fkey(full_name)",
            "tasks.profiles",
            "through `tasks_user_id_fkey`",
        ),
        (
            "tags",
            "id, profiles(full_name)",
            "tags.profiles",
            "no key between `tags` and `profiles`",
        ),
        // Two keys lead there, and the query does not say which.
        (
            "tasks",
            "id, profiles(full_name)",
            "tasks.profiles",
            reasons::TWO_WAYS,
        ),
        ("notes", "id, busy(*)", "notes.busy", "is a view"),
    ] {
        let found = asked(table, select);
        assert!(differences(&found).is_empty(), "{select}: {found:?}");
        assert_eq!(found.compared, 0, "{select}");
        assert!(reason(&found, name).contains(words), "{select}: {found:?}");
    }
}

#[test]
fn a_missing_column_behind_an_unknown_way_is_still_a_difference() {
    let found = asked("tags", "id, profiles(nick)");
    assert_eq!(differences(&found), ["column profiles.nick (never made)"]);
}
