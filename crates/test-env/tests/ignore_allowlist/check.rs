//! STUB (red first): the comparison is not written yet, so every refusal case fails.
use std::path::Path;

pub struct Outcome {
    pub files: usize,
    pub ignored: usize,
    pub listed: usize,
    pub refusals: Vec<String>,
}

pub fn check_tree(_root: &Path, _list_text: &str, _list_label: &str) -> Outcome {
    Outcome {
        files: 0,
        ignored: 0,
        listed: 0,
        refusals: Vec::new(),
    }
}
