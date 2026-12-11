//! Tests for the inputs extractor (#461), through the production entry point like the prompt
//! extractor's tests, whose helpers they share.

mod ecma;
mod hints;
mod python;
mod review;
mod sample;
mod values;

pub(crate) use crate::ai_app::extractors::prompts::tests::{inventory, one_site};
use crate::ai_app::inventory::{
    Completeness, DataHint, DataInput, InputSource, Traced,
};

/// The exact phrase every partly traced list carries.
pub(crate) const NOT_TRACED: &str = "inputs not traced beyond this function";

/// The inputs of the one call site of `files`.
#[track_caller]
pub(crate) fn inputs_of(files: &[(&str, &str)]) -> Traced<DataInput> {
    one_site(files).inputs
}

/// The (source, name, hint) of each input, sorted.
pub(crate) fn summary(inputs: &Traced<DataInput>) -> Vec<(InputSource, String, Option<DataHint>)> {
    let mut out: Vec<_> = inputs
        .items
        .iter()
        .map(|i| (i.source, i.name.clone(), i.hint))
        .collect();
    out.sort();
    out
}

pub(crate) fn input(source: InputSource, name: &str) -> (InputSource, String, Option<DataHint>) {
    (source, name.to_string(), None)
}

pub(crate) fn personal(
    source: InputSource,
    name: &str,
) -> (InputSource, String, Option<DataHint>) {
    (
        source,
        name.to_string(),
        Some(DataHint::NameSuggestsPersonalData),
    )
}

#[track_caller]
pub(crate) fn assert_complete(inputs: &Traced<DataInput>) {
    assert_eq!(inputs.completeness, Completeness::Complete, "{inputs:#?}");
}

#[track_caller]
pub(crate) fn assert_not_traced(inputs: &Traced<DataInput>) {
    match &inputs.completeness {
        Completeness::NotDetermined { reason } => assert_eq!(reason.as_str(), NOT_TRACED),
        other => panic!("expected not traced, got {other:?}: {inputs:#?}"),
    }
}
