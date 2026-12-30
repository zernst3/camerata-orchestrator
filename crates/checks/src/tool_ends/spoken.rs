//! Where the code says the name of a field. What it does with the value may stand far from there,
//! under another name, and whoever opens that line would look for the field in vain.

use std::collections::{BTreeMap, HashSet};

use super::form::{FieldUse, Read};
use crate::client_server::Place;

#[derive(Default)]
pub(super) struct Spoken {
    /// The first place that says the name of each field.
    named: BTreeMap<String, Place>,
    /// The places that have a field under another name.
    other: HashSet<(String, Place)>,
}

impl Spoken {
    /// The field `key` stands at `place`, where the code has `text`.
    pub(super) fn stands(&mut self, key: &str, text: &str, place: &Place) {
        if text.contains(key) {
            let named = self.named.entry(key.to_string());
            named.or_insert_with(|| place.clone());
        } else {
            self.other.insert((key.to_string(), place.clone()));
        }
    }

    /// Name the line that says the name of the field, where there is one.
    pub(super) fn settle(
        &self,
        reads: &mut BTreeMap<String, Read>,
        uses: &mut BTreeMap<String, Vec<FieldUse>>,
    ) {
        let settle = |key: &String, place: &mut Place| {
            if let Some(named) = self.named.get(key) {
                if self.other.contains(&(key.clone(), place.clone())) {
                    place.clone_from(named);
                }
            }
        };
        for (key, read) in reads.iter_mut() {
            settle(key, &mut read.place);
        }
        for (key, uses) in uses.iter_mut() {
            uses.iter_mut().for_each(|one| settle(key, &mut one.place));
        }
    }
}
