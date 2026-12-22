//! Who uses a table: whether the repository shows that every use goes through a client with the
//! secret key (#1707, A4). Such a table is right with row level security and no policy.
//!
//! Only what is plain to see counts. Every mention of the table in the app's code has to be
//! `X.from("table")`, and X has to be made by `createClient(` with a secret key: in this file, or
//! by a constant or function of that name in the repository. Anything else is no proof.

/// The code files that can use a table. SQL is read by the timeline.
const CODE: &[&str] = &[
    ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".vue", ".svelte", ".astro",
    ".py", ".rb", ".go", ".java", ".kt", ".cs", ".php", ".dart", ".swift", ".rs",
];

/// How many constants or functions may stand between a use and `createClient(`.
const STEPS: usize = 3;

/// Whether every use of the table in the code goes through a client with the secret key, and there
/// is at least one.
pub(super) fn only_the_secret_key_uses(files: &[(String, String)], table: &str) -> bool {
    let code: Vec<String> = files
        .iter()
        .filter(|(path, _)| CODE.iter().any(|end| path.ends_with(end)))
        .map(|(_, text)| without_comments(text))
        .collect();
    let mut uses = 0;
    for file in &code {
        for (at, _) in file.match_indices(table) {
            let (before, after) = (&file[..at], &file[at + table.len()..]);
            if before.ends_with(is_word) || after.starts_with(is_word) {
                continue;
            }
            // `orders: {` in the generated types of the database
            if !before.ends_with(['"', '\'', '`']) && after.trim_start().starts_with(": {") {
                continue;
            }
            let Some(client) = client_of(before, after) else {
                return false;
            };
            if !has_secret_key(client, file, &code, STEPS) {
                return false;
            }
            uses += 1;
        }
    }
    uses > 0
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The client in `client.from("table")`, with the text before and after the name of the table.
fn client_of<'a>(before: &'a str, after: &str) -> Option<&'a str> {
    let quote = before.chars().next_back()?;
    if !matches!(quote, '"' | '\'' | '`') || !after.starts_with(quote) {
        return None;
    }
    let call = before[..before.len() - 1].trim_end().strip_suffix('(')?;
    let object = call.trim_end().strip_suffix("from")?.trim_end();
    let object = object.strip_suffix('.')?.trim_end();
    // `admin().from(..)`
    let object = object.strip_suffix("()").unwrap_or(object);
    let start = object.trim_end_matches(is_word).len();
    let chained = object[..start].trim_end().ends_with(['.', ')', ']']);
    (start < object.len() && !chained).then_some(&object[start..])
}

/// Whether all that the repository calls `name` is a client with a secret key. The definitions of
/// the file itself count before those of other files.
fn has_secret_key(name: &str, file: &str, code: &[String], steps: usize) -> bool {
    let here = definitions(file, name);
    let all: Vec<(&str, &str)> = if here.is_empty() {
        code.iter()
            .flat_map(|file| {
                definitions(file, name)
                    .into_iter()
                    .map(move |d| (d, file.as_str()))
            })
            .collect()
    } else {
        here.into_iter().map(|d| (d, file)).collect()
    };
    !all.is_empty()
        && all.into_iter().all(|(definition, file)| {
            is_made_with_a_secret_key(definition)
                || steps > 0
                    && called_alone(definition).is_some_and(|next| {
                        next != name && has_secret_key(next, file, code, steps - 1)
                    })
        })
}

/// What stands behind `const name =` and `function name(..)`, up to the end of the statement.
fn definitions<'a>(file: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    for (at, _) in file.match_indices(name) {
        let (before, after) = (&file[..at], &file[at + name.len()..]);
        if before.ends_with(is_word) || after.starts_with(is_word) {
            continue;
        }
        let next = after.trim_start();
        match before.split_whitespace().next_back().unwrap_or_default() {
            "const" | "let" | "var" => out.push(statement(after, false)),
            "function" => out.push(statement(after, true)),
            // set again, a parameter or taken out of an object: nothing shows what it is
            _ if next.starts_with('=') && !next.starts_with("==")
                || next.starts_with(':')
                || is_untyped_parameter(before, next)
                || is_destructured(before) =>
            {
                out.push("");
            }
            _ => {}
        }
    }
    out
}

/// `(admin) => ..` and `function f(admin) {`
fn is_untyped_parameter(before: &str, next: &str) -> bool {
    let rest = next.trim_start_matches(|c: char| c != ')' && c != ';' && c != '\n');
    let after = rest.trim_start_matches(')').trim_start();
    before.trim_end().ends_with(['(', ','])
        && rest.starts_with(')')
        && (after.starts_with("=>") || after.starts_with('{'))
}

/// `const { supabase } = ..`
fn is_destructured(before: &str) -> bool {
    let Some(open) = before.rfind('{') else {
        return false;
    };
    let head = before[..open].trim_end();
    !before[open..].contains('}')
        && ["const", "let", "var"]
            .iter()
            .any(|word| head.ends_with(word))
}

fn statement(text: &str, is_function: bool) -> &str {
    let mut depth = 0;
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => {
                depth -= 1;
                if depth < 0 || is_function && depth == 0 && c == '}' {
                    return &text[..at + 1];
                }
            }
            (None, ';') if depth == 0 => return &text[..at],
            _ => {}
        }
    }
    text
}

/// `createClient(url, process.env.SUPABASE_SECRET_KEY)`, and no other way to a client beside it.
/// `createServerClient` acts as the person whose cookie it reads, whatever key it gets.
fn is_made_with_a_secret_key(definition: &str) -> bool {
    let calls: Vec<usize> = definition
        .match_indices("createClient")
        .filter(|(at, _)| !definition[..*at].ends_with(is_word))
        .map(|(at, word)| at + word.len())
        .collect();
    let [call] = calls.as_slice() else {
        return false;
    };
    // `createClient<Database>(`
    let Some(open) = definition[*call..].find('(') else {
        return false;
    };
    let arguments = statement(&definition[call + open + 1..], false).to_ascii_uppercase();
    let secret = ["SERVICE_ROLE", "SECRET_KEY"];
    let other = [
        "ANON",
        "PUBLISHABLE",
        "AUTHORIZATION",
        "ACCESSTOKEN",
        "??",
        "||",
    ];
    secret.iter().any(|word| arguments.contains(word))
        && !other.iter().any(|word| arguments.contains(word))
        && !["createServerClient", "createBrowserClient"]
            .iter()
            .any(|word| definition.contains(word))
}

/// `= admin()` or `= await admin()` gives `admin`.
fn called_alone(definition: &str) -> Option<&str> {
    let value = definition.trim().strip_prefix('=')?.trim();
    let value = value.strip_prefix("await ").unwrap_or(value).trim();
    let name = value.strip_suffix("()")?;
    (!name.is_empty() && name.chars().all(is_word)).then_some(name)
}

/// The text without lines that are only a comment.
fn without_comments(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with(['/', '*', '#']))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADMIN: &str = "export const admin = createClient(\n  process.env.SUPABASE_URL!,\n  process.env.SUPABASE_SERVICE_ROLE_KEY!,\n);\n";
    const MAKE: &str = "export function makeAdmin() {\n  return createClient<Database>(url, process.env.SUPABASE_SECRET_KEY!, { auth: { persistSession: false } });\n}\n";

    fn proven(files: &[&str]) -> bool {
        let files: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(at, text)| (format!("src/{at}.ts"), text.to_string()))
            .collect();
        only_the_secret_key_uses(&files, "events")
    }

    #[test]
    fn only_plain_uses_with_the_secret_key_are_proof() {
        let import = "import { admin } from './admin';\n";
        let rows: &[(bool, &[&str])] = &[
            (true, &[ADMIN, &format!("{import}await admin.from('events').insert({{ id }});")]),
            (true, &[ADMIN, &format!("{import}await admin\n  .from(\"events\")\n  .insert({{ id }});")]),
            (true, &[ADMIN, "// events\nawait admin.from('events').select();", "type T = {\n  events: {\n    Row: {}\n  }\n}"]),
            (true, &[MAKE, "const db = makeAdmin();\nawait db.from('events').select();"]),
            (true, &[MAKE, "const db = await makeAdmin();\nawait db.from('events').select();", "const db = createBrowserClient(a, b);\ndb.from('notes')"]),
            (true, &[MAKE, "await makeAdmin().from('events').select();"]),
            // no use, or one through another client
            (false, &[ADMIN]),
            (false, &[ADMIN, "await admin.from('events').select();", "const db = createBrowserClient(a, b);\nawait db.from('events').select();"]),
            (false, &["const db = createServerClient(url, process.env.SUPABASE_SERVICE_ROLE_KEY!, { cookies });\nawait db.from('events').select();"]),
            (false, &["const db = createClient(url, process.env.SUPABASE_ANON_KEY!);\nawait db.from('events').select();"]),
            (false, &["const db = createClient(url, process.env.SUPABASE_SECRET_KEY ?? process.env.KEY);\nawait db.from('events').select();"]),
            (false, &["const db = createClient(url, process.env.SUPABASE_SECRET_KEY!, { global: { headers: { Authorization: token } } });\nawait db.from('events').select();"]),
            // two clients of one name, a parameter, a value out of an object
            (false, &[ADMIN, "export const admin = createBrowserClient(a, b);", "await admin.from('events').select();"]),
            (false, &[ADMIN, "export async function f(admin: Client) {\n  await admin.from('events').select();\n}"]),
            (false, &[ADMIN, "const f = async (admin) => {\n  await admin.from('events').select();\n}"]),
            (false, &[ADMIN, "const { admin } = await clients();\nawait admin.from('events').select();"]),
            (false, &[ADMIN, "let admin = createClient(url, process.env.SUPABASE_SECRET_KEY!);\nadmin = other;\nawait admin.from('events').select();"]),
            (false, &["await admin.from('events').select();"]),
            // a mention that isn't read
            (false, &[ADMIN, "await admin.from('events').select();", "await db.from('teams').select('id, events(id)');"]),
            (false, &[ADMIN, "await admin.from('events').select();", "ch.on('postgres_changes', { table: 'events' }, show);"]),
            (false, &[ADMIN, "await admin.from('events').select();", "const table = 'events';"]),
        ];
        for (at, (expected, files)) in rows.iter().enumerate() {
            assert_eq!(proven(files), *expected, "row {at}: {files:#?}");
        }
    }
}
