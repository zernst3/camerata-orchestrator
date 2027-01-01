//! Both ends of AI tools, one way of writing at a time. Every way that is read has a twin that
//! must not be, and every one that is not read must say so.

mod after_a_check;
mod another_key;
mod apps;
mod as_written;
mod aside;
mod ask;
mod asked_by_a_function;
mod asked_for_all;
mod beside;
mod beside_its_code;
mod beside_the_run;
mod called_python;
mod changed;
mod changed_later;
mod checked;
mod checked_for_many;
mod choices;
mod class_methods;
mod classes_ecma;
mod collected;
mod compare_ecma;
mod compare_python;
mod converted;
mod copied;
mod copied_python;
mod coverage_lines;
mod deeper;
mod described_ecma;
mod described_python;
mod described_twice;
mod done_without;
mod for_another;
mod form_of_servers;
mod given;
mod given_anew;
mod given_up_later;
mod gives_up;
mod gives_up_around;
mod handed_inside_an_object;
mod handed_out;
mod held_against_a_sum;
mod helpers;
mod in_a_circle;
mod inner;
mod inside;
mod insists;
mod itself;
mod joins;
mod kept_outside;
mod keys;
mod known_again;
mod left_out_fields;
mod library_ecma;
mod made_by_a_wrapper;
mod makers_python;
mod many;
mod named_again;
mod named_as_required_only;
mod names_and_loops;
mod names_in_a_list;
mod names_tried;
mod no_fields;
mod one_wrapper;
mod only_looks_like_it;
mod order;
mod other_callers;
mod own_ecma;
mod own_python;
mod parsed_in_place;
mod parsed_results;
mod parts_at_times;
mod passed;
mod patterns;
mod picked_by_name;
mod protocol;
mod put_around;
mod read_by_hand;
mod read_from;
mod recorded_calls;
mod refused_by_hand;
mod refused_texts;
mod renamed;
mod renamed_elsewhere;
mod run_ecma;
mod run_python;
mod schema_helper;
mod set_on_call;
mod shared_code;
mod survived;
mod taken_as_text;
mod taken_in;
mod taken_out;
mod taken_out_python;
mod takes_more;
mod text_elsewhere;
mod through_helpers;
mod told_and_made;
mod told_to_use;
mod trial;
mod turns;
mod two_halves;
mod two_schemas;
mod under_a_new_name;
mod unsure_ecma;
mod unsure_python;
mod values_ecma;
mod watched;

use crate::arch_checker::RepoView;
use crate::ends_shared::spot as at;
use crate::tool_ends::form::{Need, Run, RunBy, ToolEnds};
use crate::tool_ends::tool_ends;

pub(super) fn ends(files: &[(&str, &str)]) -> ToolEnds {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(p, c)| ((*p).to_string(), (*c).to_string()))
        .collect();
    tool_ends(&RepoView {
        spec: "acme/shop",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// The fields a run reads: `id!` is needed, `id~` handed on, `id?` one it can do without, `id<` only
/// compared, `id=` set by the code itself on some ways.
fn reads(run: &Run) -> String {
    let all: Vec<String> = run
        .reads
        .iter()
        .map(|(name, read)| {
            let mark = match read.need {
                Need::Needed | Need::Taken => '!',
                Need::HandedOn => '~',
                Need::OfOthers => '|',
                Need::SetAtTimes => '=',
                Need::Compared => '<',
                Need::Copes => '?',
            };
            format!("{name}{mark}")
        })
        .collect();
    all.join(", ")
}

/// Each described tool in one line: `get_order(orderId, note?) by code`. A list of fields that is
/// not whole ends in `...`.
pub(super) fn described(ends: &ToolEnds) -> Vec<String> {
    ends.described
        .iter()
        .map(|tool| {
            let mut fields: Vec<String> = tool
                .fields
                .needed
                .iter()
                .map(|(name, needed)| format!("{name}{}", if *needed { "" } else { "?" }))
                .collect();
            if !tool.fields.whole {
                fields.push("...".to_string());
            }
            let by = match &tool.by {
                RunBy::Code => "code".to_string(),
                RunBy::CodeForProvider => "code, name set by the provider".to_string(),
                RunBy::CodeBeside => "its class, name set by the provider".to_string(),
                RunBy::Itself(None) => "itself".to_string(),
                RunBy::Itself(Some(run)) => format!("itself({})", reads(run)),
                RunBy::NotShown(_) => "?".to_string(),
                RunBy::Elsewhere => "elsewhere".to_string(),
                RunBy::Page(_) => "a page".to_string(),
            };
            format!("{}({}) by {by}", tool.name, fields.join(", "))
        })
        .collect()
}

/// The names in each list.
pub(super) fn lists(ends: &ToolEnds) -> Vec<Vec<&str>> {
    ends.lists
        .iter()
        .map(|l| {
            l.tools
                .iter()
                .map(|i| ends.described[*i].name.as_str())
                .collect()
        })
        .collect()
}

/// Each piece of code that picks by name, in one line for each tool it runs. `any name`: some code may run
/// a tool that no line names.
/// `get_order(orderId!)`, `shows only`.
pub(super) fn runs(ends: &ToolEnds) -> Vec<String> {
    let mut lines = Vec::new();
    for dispatch in &ends.dispatches {
        for run in &dispatch.runs {
            lines.push(format!("{}({})", run.name, reads(run)));
        }
        if !dispatch.uses_arguments {
            lines.push("shows only".to_string());
        }
    }
    if ends.loose.iter().any(|l| l.names.has("another tool")) {
        lines.push("any name".to_string());
    }
    lines
}

/// The described tools of one file `a.ts`.
pub(super) fn described_in(source: &str) -> Vec<String> {
    described(&ends(&[("a.ts", source)]))
}

/// What one file `a.ts` runs.
pub(super) fn run_in(source: &str) -> Vec<String> {
    runs(&ends(&[("a.ts", source)]))
}

/// The described tools of one file `a.py`.
pub(super) fn described_in_python(source: &str) -> Vec<String> {
    described(&ends(&[("a.py", source)]))
}

/// What one file `a.py` runs.
pub(super) fn run_in_python(source: &str) -> Vec<String> {
    runs(&ends(&[("a.py", source)]))
}

#[test]
fn a_repository_without_tools_has_no_ends() {
    let found = ends(&[(
        "a.ts",
        "export const total = (a: number, b: number) => a + b;",
    )]);
    assert_eq!(found, ToolEnds::default());
}

#[test]
fn a_place_names_the_file_and_the_lines_of_the_description() {
    let found = ends(&[(
        "src/tools.ts",
        "\nexport const tools = [\n  {\n    name: \"get_order\",\n    input_schema: { type: \"object\", properties: {} },\n  },\n];\n",
    )]);
    assert_eq!(at(&found.described[0].place), "src/tools.ts:3");
    assert_eq!(found.described[0].place.end_line, 6);
    assert_eq!(at(&found.lists[0].place), "src/tools.ts:2");
}
