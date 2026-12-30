//! Rows that a loop takes out of a list and writes one by one.

use super::*;

const TABLE: &str = "create table options (id serial primary key, label text not null, rank int);";

fn said(code: &str) -> (Vec<String>, Vec<Option<String>>) {
    let found = compared_with(&[TABLE], code, &[]);
    let open = found.not_compared.iter().map(|n| n.name.clone());
    (differences(&found), open.collect())
}

/// A loop over `rows` with `body`.
fn over(rows: &str, body: &str) -> String {
    format!(
        "async function seed(x: any) {{
           const options = {rows};
           for (const option of options) {{ {body} }}
         }}"
    )
}

const PLAIN: &str = "const { error } = await supabase.from('options').insert(option);
    if (error) throw error;";

#[test]
fn each_row_of_the_list_is_compared() {
    let right = "[{ label: 'a', rank: 1 }, { label: 'b', rank: 2 }]";
    let wrong = "[{ label: 'a', rank: 1 }, { label: 'b', place: 2 }]";
    let short = "[{ label: 'a', rank: 1 }, { rank: 2 }]";
    for body in [
        PLAIN,
        "option.rank = 3; await supabase.from('options').insert({ ...option });",
        "try { await supabase.from('options').insert([option]); } catch (e) {}",
    ] {
        assert_eq!(said(&over(right, body)), (vec![], vec![]), "{body}");
        let (certain, open) = said(&over(wrong, body));
        assert_eq!(certain, ["column options.place (never made)"], "{body}");
        assert!(open.is_empty(), "{body} {open:?}");
        let (certain, open) = said(&over(short, body));
        assert_eq!(
            (certain.len(), open.len()),
            (1, 0),
            "{body} {certain:?} {open:?}"
        );
        assert!(certain[0].contains("options.label"), "{certain:?}");
    }
}

/// `a` goes to one table and `b` to another one, or not at all.
#[test]
fn a_row_that_a_condition_may_keep_back_is_no_certain_fault() {
    let mixed = "[{ label: 'a', rank: 1 }, { label: 'b', place: 2 }]";
    let short = "[{ label: 'a', rank: 1 }, { rank: 2 }]";
    for body in [
        "if (option.rank) await supabase.from('options').insert(option);",
        "if (!option.rank) continue; await supabase.from('options').insert(option);",
        "if (option.place) { await other(option.place); continue; }
         await supabase.from('options').insert(option);",
        "option.rank && (await supabase.from('options').insert(option));",
    ] {
        for (rows, name) in [(mixed, "options.place"), (short, "options.label")] {
            let (certain, open) = said(&over(rows, body));
            assert_eq!(certain, Vec::<String>::new(), "{body}");
            assert_eq!(open, [Some(name.to_string())], "{body}");
        }
        // Every row has it, so the one that comes has it too.
        let every = "[{ label: 'a', place: 1 }, { label: 'b', place: 2 }]";
        assert_eq!(said(&over(every, body)).0.len(), 1, "{body}");
    }
}

#[test]
fn a_list_that_the_code_does_not_show_stays_open() {
    for rows in ["await load()", "x.options", "[{ label: 'a' }, ...x.more]"] {
        let (certain, open) = said(&over(rows, PLAIN));
        assert_eq!((certain, open), (vec![], vec![None]), "{rows}");
    }
    // Only the keys, or one part of each row.
    for head in [
        "const option in options",
        "const { option } of options",
        "const [option] of options",
    ] {
        let code =
            over("[{ label: 'a', place: 1 }]", PLAIN).replace("const option of options", head);
        assert_eq!(said(&code), (vec![], vec![None]), "{head}");
    }
}

#[test]
fn what_the_list_got_later_counts() {
    let code = "async function seed(more: any) {
        const options = [{ label: 'a' }];
        options.push({ label: 'b', place: 2 });
        for (const option of options) await supabase.from('options').insert(option);
    }";
    assert_eq!(
        said(code),
        (
            vec!["column options.place (never made)".to_string()],
            vec![]
        )
    );
    let gone = code.replace(
        "options.push({ label: 'b', place: 2 });",
        "change(options);",
    );
    assert_eq!(said(&gone), (vec![], vec![None]));
}
