//! The order in which the files of one folder ran, and for which of them it is clear.
//!
//! Tools sort the names as text or by the value of their numbers, and an author may have meant
//! something else again. One file with a number of another length must not make the whole folder
//! unclear: a file has a clear place when it has the same files before it in every order.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::File;
use crate::supabase::replay_files::{number_order, run_order};

/// The files in the order in which they ran, each with whether its place is clear.
pub(super) fn ordered<'a>(own: &[&'a File]) -> Vec<(&'a File, bool)> {
    // What only says how the database should look in the end stands behind the migrations.
    let is_end = |f: &File| f.0.contains("supabase/schemas/");
    let sorted = |by: &dyn Fn(&str, &str) -> Ordering| {
        let mut files = own.to_vec();
        files.sort_by(|a, b| is_end(a).cmp(&is_end(b)).then_with(|| by(&a.0, &b.0)));
        files
    };
    let by_text = sorted(&|a, b| a.cmp(b));
    // Prisma runs its folders in the order of their names.
    if own.iter().all(|f| f.0.contains("/migration.")) {
        return by_text.into_iter().map(|f| (f, true)).collect();
    }
    let of_the_tool = |path: &str| path.contains(FOLDER);
    let is_one_folder = own.iter().all(|f| is_end(f) || of_the_tool(&f.0));
    let width = usual_width(own);
    let by_number = sorted(
        &|a, b| match is_one_folder && of_the_tool(a) && of_the_tool(b) {
            true => meant(a, width).cmp(&meant(b, width)),
            false => number_order(a, b),
        },
    );
    let ran = sorted(&run_order);
    let clear = clear_places(&ran, &[by_text, by_number]);
    ran.into_iter().zip(clear).collect()
}

/// For each place of `ran` whether every other order has the same file there and the same files
/// before it.
fn clear_places(ran: &[&File], others: &[Vec<&File>]) -> Vec<bool> {
    let mut clear = vec![true; ran.len()];
    for other in others {
        // The files that only one of the two orders has had so far.
        let mut open: BTreeMap<&str, i32> = BTreeMap::new();
        for (at, (own, other)) in ran.iter().zip(other).enumerate() {
            clear[at] &= open.is_empty() && own.0 == other.0;
            for (path, by) in [(&own.0, 1), (&other.0, -1)] {
                let count = open.entry(path).or_default();
                *count += by;
                if *count == 0 {
                    open.remove(path.as_str());
                }
            }
        }
    }
    clear
}

/// The folder of the Supabase command line, which sorts the names as text.
const FOLDER: &str = "supabase/migrations/";

/// The number at the start of a name in that folder, and what stands behind it.
fn number_of(path: &str) -> (&str, &str) {
    let name = path.split_once(FOLDER).map_or(path, |(_, name)| name);
    let end = name.find(|c: char| !c.is_ascii_digit());
    name.split_at(end.unwrap_or(name.len()))
}

/// `20260817` and `20260817120000`: a day, with or without its time.
fn is_date(number: &str) -> bool {
    number.starts_with("20") && matches!(number.len(), 8 | 10 | 12 | 14)
}

/// The length that most numbers of the folder have, without the dates.
fn usual_width(own: &[&File]) -> usize {
    let mut widths: BTreeMap<usize, usize> = BTreeMap::new();
    let numbers = own.iter().map(|f| number_of(&f.0).0);
    for number in numbers.filter(|number| !number.is_empty() && !is_date(number)) {
        *widths.entry(number.len()).or_default() += 1;
    }
    let most = widths.into_iter().max_by_key(|(_, count)| *count);
    most.map_or(0, |(width, _)| width)
}

/// Where the author of a file in a folder of the Supabase command line meant it to stand. A day
/// without a time starts its day. Among `001` to `109` the number `00201` stands behind `002`: as
/// the number 201 it would have no zeros before it.
fn meant(path: &str, width: usize) -> (bool, usize, String, &str, &str) {
    let (number, rest) = number_of(path);
    if is_date(number) {
        return (false, 14, format!("{number:0<14}"), "", rest);
    }
    let is_between = width > 0 && number.len() > width && number.starts_with('0');
    let (first, second) = number.split_at(if is_between { width } else { number.len() });
    let value = first.trim_start_matches('0');
    // A name without a number stands behind the others, as text sorts it.
    (
        number.is_empty(),
        value.len(),
        value.to_string(),
        second,
        rest,
    )
}
