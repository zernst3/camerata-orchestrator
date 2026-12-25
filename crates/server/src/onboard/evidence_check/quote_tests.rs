//! Quotes of several lines and quotes with left-out parts: found where they stand in the file,
//! and still held when a part of them is not there.

use super::*;
use crate::onboard::MergedLocation;

fn row(path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/school".to_string(),
        path: path.to_string(),
        line,
        rule_id: "AI-OPEN-TABLE".to_string(),
        severity: "critical".to_string(),
        snippet: snippet.to_string(),
        detail: "Every signed-in user reads the table.".to_string(),
        ..Finding::default()
    }
}

/// The row after the check over the one file `text`: its line and whether it is held.
fn checked(text: &str, line: usize, snippet: &str) -> (usize, bool) {
    let mut rows = vec![row("a.txt", line, snippet)];
    let files = [("a.txt".to_string(), text.to_string())];
    verify_evidence(&mut rows, &files, None);
    let held = rows[0].captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE);
    // The export re-check asks the same question about the row as the scan left it.
    assert_eq!(
        snippet_near_line(text, snippet, rows[0].line),
        !held,
        "the scan and the re-check agree at line {}",
        rows[0].line
    );
    (rows[0].line, held)
}

/// `code` with its first line at line `at`, after lines that say nothing.
fn at_line(at: usize, code: &str) -> String {
    let before: String = (1..at).map(|n| format!("-- line {n}\n")).collect();
    format!("{before}{code}")
}

/// The first line of `text` that holds `part`.
fn line_of(text: &str, part: &str) -> usize {
    let at = text.lines().position(|l| l.contains(part));
    at.expect("the line is in the text") + 1
}

// ── The two findings a real run held although their code is in the file ─────────────────────

const CHILDREN: &str = "\
create table public.children (
  id uuid primary key default gen_random_uuid(),
  guardian_id uuid not null references public.guardians (user_id) on delete cascade,
  first_name text not null check (char_length(first_name) between 1 and 80),
  birth_date date not null,
  medical_note text check (char_length(medical_note) <= 500),
  created_at timestamptz not null default now()
);

create index children_guardian_idx on public.children (guardian_id);

revoke all on public.children from anon, authenticated;
grant select, insert, update on public.children to authenticated;
";

#[test]
fn a_quote_of_two_lines_is_found_where_it_stands() {
    let text = at_line(151, CHILDREN);
    let quote = "revoke all on public.children from anon, authenticated;\n\
                 grant select, insert, update on public.children to authenticated;";
    // The finder cited the table, and the check held the finding.
    assert_eq!(checked(&text, 151, quote), (162, false));
}

const PAPERS: &str = "\
create function public.papers_for_test(p_learner uuid)
returns table (
  full_name text,
  birth_date date,
  id_card_number text,
  eyesight text,
  medical_remark text,
  checked_at timestamptz
)
language sql
stable
security definer
set search_path = ''
as $$
  select p.full_name, t.birth_date, t.id_card_number, t.eyesight, t.medical_remark, t.checked_at
    from public.test_papers t
    join public.learners p on p.id = t.learner_id
   where t.learner_id = p_learner;
$$;

revoke execute on function public.papers_for_test(uuid) from public;
grant execute on function public.papers_for_test(uuid) to anon, authenticated;
";
const PAPERS_QUOTE: &str = "\
create function public.papers_for_test(p_learner uuid)
...
security definer
...
   where t.learner_id = p_learner;
$$;

revoke execute on function public.papers_for_test(uuid) from public;
grant execute on function public.papers_for_test(uuid) to anon, authenticated;";

#[test]
fn a_quote_with_parts_left_out_is_found() {
    let text = at_line(137, PAPERS);
    assert_eq!(checked(&text, 137, PAPERS_QUOTE), (137, false));
    // The other sign for the same thing, and a wrong line.
    let one_sign = PAPERS_QUOTE.replace("...", "\u{2026}");
    assert_eq!(checked(&text, 158, &one_sign), (137, false));
    // Dots before the first and after the last line leave nothing out that matters.
    let around = format!("...\n{PAPERS_QUOTE}\n  ...");
    assert_eq!(checked(&text, 40, &around), (137, false));
}

// ── An invented or altered quote stays held ─────────────────────────────────────────────────

#[test]
fn an_altered_quote_is_held_and_its_line_stays() {
    let text = at_line(151, CHILDREN);
    let altered = "revoke all on public.children from anon, authenticated;\n\
                   grant select, insert, delete on public.children to authenticated;";
    assert_eq!(checked(&text, 151, altered), (151, true));

    let text = at_line(137, PAPERS);
    for (from, to) in [
        // A word of a part is another one.
        ("security definer", "security invoker"),
        // A name is cut in the middle, so it is another name.
        (
            "where t.learner_id = p_learner;",
            "where t.learner_id = p_learn",
        ),
        // The parts are in another order.
        (
            "create function public.papers_for_test(p_learner uuid)\n...\nsecurity definer",
            "security definer\n...\ncreate function public.papers_for_test(p_learner uuid)",
        ),
        // A part so short that it is in every file.
        ("security definer", "as $$"),
        ("security definer", "); ); ); ); ); );"),
    ] {
        let quote = PAPERS_QUOTE.replace(from, to);
        assert_ne!(quote, PAPERS_QUOTE);
        assert_eq!(checked(&text, 137, &quote), (137, true), "{to}");
    }
}

#[test]
fn a_part_too_short_to_prove_anything_holds_the_quote_although_it_is_there() {
    let text = "export function first(input) {\n  run(input);\n  return done(input);\n}\n";
    assert!(checked(text, 1, "export function first(input) {\n...\n}").1);
    assert!(
        !checked(
            text,
            1,
            "export function first(input) {\n...\n  return done(input);"
        )
        .1
    );
}

/// Two functions `apart` lines from the first line of one to the last line of the quote.
fn two_functions(apart: usize) -> String {
    let filler: String = (0..apart - 2).map(|n| format!("  step({n});\n")).collect();
    format!("export function readOwnFile(user) {{\n{filler}  return everyFile(database);\n}}\n")
}

#[test]
fn parts_too_far_apart_are_not_one_quote() {
    let quote = "export function readOwnFile(user) {\n...\n  return everyFile(database);";
    assert_eq!(checked(&two_functions(60), 1, quote), (1, false));
    assert_eq!(checked(&two_functions(61), 1, quote), (1, true));
}

// ── Dots in code are code ───────────────────────────────────────────────────────────────────

#[test]
fn dots_inside_code_leave_nothing_out() {
    let text = "const Button = (props) => {\n  const { onClick } = props;\n  track(onClick);\n  \
                return <button {...props} />;\n};\n";
    // The dots stand on a line with code, so the quote says these lines follow each other.
    for quote in [
        "const Button = (props) => {\n  ...props\n  return <button {...props} />;",
        "const Button = (props) => {\n  // ...\n  return <button {...props} />;",
        "const Button = (props) => { ... return <button {...props} />;",
    ] {
        assert!(checked(text, 1, quote).1, "{quote}");
    }
}

#[test]
fn the_dots_of_a_python_body_are_read_as_code_first() {
    let stub = "\
class Store(Protocol):
    def load(self, key: str) -> bytes:
        ...

    def save(self, key: str, value: bytes) -> None:
        ...
";
    let text = format!("{}{stub}", "import typing\n".repeat(30));
    let whole = "    def save(self, key: str, value: bytes) -> None:\n        ...";
    assert_eq!(checked(&text, 3, whole), (35, false));
    // The body is short, but the file has it word for word.
    let both =
        "    def load(self, key: str) -> bytes:\n        ...\n\n    def save(self, key: str, \
                value: bytes) -> None:\n        ...";
    assert_eq!(checked(&text, 3, both), (32, false));
    // As a gap the dots still need every other part to be there.
    let altered = "    def load(self, key: str) -> str:\n        ...";
    assert!(checked(&text, 32, altered).1);
}

// ── Several places with the same lines ──────────────────────────────────────────────────────

const GRANT: &str =
    "revoke all on public.notes from anon;\ngrant select on public.notes to anon;\n";

#[test]
fn of_several_copies_the_nearest_to_the_cited_line_wins() {
    let filler = |n: usize| "select 1;\n".repeat(n);
    let text = format!(
        "{}{GRANT}{}{GRANT}{}{GRANT}",
        filler(9),
        filler(28),
        filler(28)
    );
    let starts: Vec<usize> = (text.lines().enumerate())
        .filter(|(_, l)| l.starts_with("revoke"))
        .map(|(n, _)| n + 1)
        .collect();
    assert_eq!(starts, [10, 40, 70]);
    for (cited, wins) in [(1, 10), (20, 10), (30, 40), (52, 40), (60, 70), (200, 70)] {
        assert_eq!(checked(&text, cited, GRANT), (wins, false), "cited {cited}");
    }
}

#[test]
fn a_line_inside_the_quoted_lines_is_not_moved_to_a_copy_that_starts_nearer() {
    let body: String = (0..20).map(|n| format!("  step({n});\n")).collect();
    let block = format!("begin_of_the_job();\n{body}end_of_the_job();\n");
    let text = format!("{block}{block}");
    // Line 18 is in the first block (1 to 22). The copy starts at 23, which is nearer than 1.
    assert_eq!(checked(&text, 18, &block), (1, false));
    // Of a quote with parts left out too.
    let short = "begin_of_the_job();\n...\nend_of_the_job();";
    assert_eq!(checked(&text, 18, short), (1, false));
    assert_eq!(checked(&text, 23, short), (23, false));
}

#[test]
fn a_row_near_its_quote_keeps_its_line() {
    let text = at_line(151, CHILDREN);
    let quote = "revoke all on public.children from anon, authenticated;\n\
                 grant select, insert, update on public.children to authenticated;";
    for cited in 159..=165 {
        assert_eq!(checked(&text, cited, quote), (cited, false));
    }
}

// ── What is masked, and the absorbed places ─────────────────────────────────────────────────

#[test]
fn a_masked_quote_is_found_in_the_file_that_holds_the_key() {
    let key = format!("sk_live_{}", "a1B2c3D4e5F6g7H8i9J0k1L2");
    let code =
        format!("const stripe = new Stripe('{key}');\nawait stripe.charges.create(order);\n");
    let text = at_line(
        30,
        &format!("{code}log(order);\nawait notifyTheShop(order);\n"),
    );
    let mut quote = code.clone();
    crate::onboard::redact::redact_string(&mut quote);
    assert!(!quote.contains(&key), "{quote}");
    assert_eq!(checked(&text, 3, &quote), (30, false));
    let gap = format!(
        "{}\n...\nawait notifyTheShop(order);",
        quote.lines().next().unwrap()
    );
    assert_eq!(checked(&text, 3, &gap), (30, false));
}

#[test]
fn an_absorbed_place_is_found_the_same_way() {
    let text = format!("{}\n{PAPERS}", at_line(151, CHILDREN));
    let files = [("b.sql".to_string(), text.clone())];
    let mut f = row("b.sql", 151, "create table public.children (");
    let site =
        |line, snippet| MergedLocation::site("acme/school", "b.sql", line, "AI-X", snippet, false);
    f.also_locations = vec![
        site(3, "revoke all on public.children from anon, authenticated;\ngrant select, insert, update on public.children to authenticated;"),
        site(3, PAPERS_QUOTE),
        site(3, "revoke all on public.children from anon;\ngrant everything on public.children;"),
    ];
    let mut rows = vec![f];
    let counts = verify_evidence(&mut rows, &files, None);
    let lines: Vec<usize> = rows[0].also_locations.iter().map(|s| s.line).collect();
    assert_eq!(lines, [162, line_of(&text, "create function"), 3]);
    assert_eq!((counts.site_verified, counts.site_unverified), (2, 1));
    assert_eq!(
        rows[0]
            .captures
            .get(EVIDENCE_UNVERIFIED_SITES_CAPTURE)
            .map(String::as_str),
        Some("b.sql:3")
    );
}

// ── A large file ────────────────────────────────────────────────────────────────────────────

/// A file of 20,000 lines where each quote stands once, and the start of a quote stands often.
fn large_file() -> String {
    (0..20_000)
        .map(|n| match n % 4 {
            0 => "begin_of_a_common_job();\n".to_string(),
            1 => format!("  const value_{n} = read({n});\n"),
            2 => format!("  write(value_{}, {n});\n", n - 1),
            _ => "\n".to_string(),
        })
        .collect()
}

#[test]
fn many_findings_in_a_large_file_read_it_once() {
    let text = large_file();
    let files = [("a.txt".to_string(), text)];
    let mut rows: Vec<Finding> = Vec::new();
    for i in 0..300 {
        let n = i * 64 + 1;
        let real = format!("const value_{n} = read({n});\nwrite(value_{n}, {});", n + 1);
        let gap = format!(
            "begin_of_a_common_job();\n...\nwrite(value_{n}, {});",
            n + 1
        );
        let invented = format!("begin_of_a_common_job();\n...\nwrite(value_{n}, nowhere_at_all);");
        for quote in [real, gap, invented] {
            rows.push(row("a.txt", 20_000 - n, &quote));
        }
    }
    let before = std::time::Instant::now();
    super::quote_place::reset_read_count();
    let counts = verify_evidence(&mut rows, &files, None);
    eprintln!("900 findings in 20,000 lines: {:?}", before.elapsed());
    assert!(
        super::quote_place::read_count() <= 3,
        "as it is and as masked"
    );
    for (i, three) in rows.chunks(3).enumerate() {
        assert_eq!(three[0].line, i * 64 + 2, "the whole quote");
        assert_eq!(
            three[2].line,
            20_000 - (i * 64 + 1),
            "the invented one stays"
        );
    }
    assert_eq!((counts.verified, counts.unverified), (600, 300));
}
