//! The reader of the four texts `git diff` printed for the map before #896, kept for tests only.
//!
//! Until #896 the diff map was made from `git diff` text: the patch with `--unified=0`, the name
//! list, the blob list and the line counts, all with `-M`, cross-checked so a text cut short could
//! never read as a smaller change. The map is now made in process through gitoxide
//! ([`super::diff_map_between`]), and no system git is started. This reader stays as the
//! reference of the parity tests (`diff_map_parity_tests.rs`): they run the real git the way the
//! removed shell-out ran it, read its texts here, and require the gitoxide map to be the same. The
//! tests of the map's questions on literal diff text (`diff_map_tests.rs` and its siblings) build
//! their maps here too.

use std::collections::{BTreeMap, BTreeSet};

use super::numstat::{self, Counts};
use super::parse::{self, Body, FileDiff};
use super::{check_hunks, raw, Builder, DiffMap, DiffMapError, Lines};
use crate::client_source::rescan::parse_name_status_z;

impl DiffMap {
    /// Build the map from the four texts git prints for the same two commits. All four empty is
    /// "nothing changed".
    pub(super) fn from_git_text(texts: &GitTexts<'_>) -> Result<Self, DiffMapError> {
        let GitTexts {
            patch,
            name_status,
            numstat,
            raw,
        } = *texts;
        let files = parse::parse_patch(patch)?;
        let counted = numstat::parse_numstat_z(numstat)?;
        let expected = raw::expected_blocks(raw)?;
        if !name_status.is_empty() && !name_status.ends_with(b"\0") {
            return Err(DiffMapError::NameList {
                why: "it ends in the middle of a name".into(),
            });
        }
        let listed = parse_name_status_z(name_status);
        let mut builder = Builder::default();
        let mut named = std::collections::HashSet::new();
        // What the hunks add up to for each path, keyed as the line counts are, and whether every
        // block of that path had no body at all.
        let mut summed: BTreeMap<String, Counts> = BTreeMap::new();
        let mut bodiless: BTreeMap<String, bool> = BTreeMap::new();
        // Each block, by its old and new path, and whether it shows changes.
        let mut blocks: BTreeMap<(Option<String>, Option<String>), bool> = BTreeMap::new();
        for FileDiff {
            old_path,
            new_path,
            body,
        } in files
        {
            let hunks = match &body {
                Body::Text(hunks) => {
                    check_hunks(hunks, old_path.as_deref().or(new_path.as_deref()))?;
                    Some(hunks)
                }
                Body::Binary => None,
            };
            let has_body = hunks.is_none_or(|h| !h.is_empty());
            let old_text = old_path.as_deref().map(|p| builder.name(p)).transpose()?;
            let new_text = new_path.as_deref().map(|p| builder.name(p)).transpose()?;
            blocks.insert((old_text, new_text), has_body);
            let key = builder.name(
                new_path
                    .as_deref()
                    .or(old_path.as_deref())
                    .unwrap_or_default(),
            )?;
            *bodiless.entry(key.clone()).or_insert(true) &= !has_body;
            let counts = match hunks {
                Some(h) => Counts::Lines {
                    added: h.iter().map(|h| h.new_len).sum(),
                    removed: h.iter().map(|h| h.old_len).sum(),
                },
                None => Counts::Binary,
            };
            let merged = match summed.get(&key) {
                Some(before) => counts.plus(*before),
                None => counts,
            };
            summed.insert(key, merged);
            for path in [&old_path, &new_path].into_iter().flatten() {
                named.insert(builder.name(path)?);
            }
            let lines = match hunks {
                Some(h) => Lines::Hunks(h.clone()),
                None => Lines::BinaryChanged,
            };
            builder.add(old_path.as_deref(), new_path.as_deref(), lines)?;
        }
        if named != listed {
            let mut missing: Vec<&String> = listed.symmetric_difference(&named).collect();
            missing.sort();
            let shown: Vec<&str> = missing.iter().take(5).map(|s| s.as_str()).collect();
            return Err(DiffMapError::Disagrees {
                why: format!(
                    "{} path(s) are named by only one of them, among them {}",
                    missing.len(),
                    shown.join(", ")
                ),
            });
        }
        // Every block the blob list calls for is there, shows changes exactly when the content
        // changed, and nothing else is there.
        for want in expected {
            let name = want
                .new_path
                .clone()
                .or_else(|| want.old_path.clone())
                .unwrap_or_default();
            match blocks.remove(&(want.old_path, want.new_path)) {
                None => {
                    return Err(DiffMapError::Disagrees {
                        why: format!("the diff has no block for {name}, so it was cut short"),
                    })
                }
                Some(shown) if shown != want.changed => {
                    return Err(DiffMapError::Disagrees {
                        why: if want.changed {
                            format!(
                                "the content of {name} changed but the diff shows no change, so \
                                 it was cut short"
                            )
                        } else {
                            format!(
                                "the diff shows changes in {name}, whose content did not change"
                            )
                        },
                    })
                }
                Some(_) => {}
            }
        }
        if let Some((old, new)) = blocks.into_keys().next() {
            return Err(DiffMapError::Disagrees {
                why: format!(
                    "the diff has a block for {} that the blob list does not name",
                    new.or(old).unwrap_or_default()
                ),
            });
        }
        // A binary file whose content did not change (moved, or its mode changed) has no body and
        // is counted `-`; the blob list has already vouched that nothing in it changed.
        let agrees = |k: &String| {
            summed.get(k) == counted.get(k)
                || (bodiless.get(k) == Some(&true) && counted.get(k) == Some(&Counts::Binary))
        };
        if !summed.keys().chain(counted.keys()).all(agrees) {
            let differ: Vec<&str> = summed
                .keys()
                .chain(counted.keys())
                .filter(|k| !agrees(k))
                .map(String::as_str)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .take(5)
                .collect();
            return Err(DiffMapError::Disagrees {
                why: format!(
                    "the changed lines of {} do not add up to git's line counts, so the diff \
                     was cut short or changed",
                    differ.join(", ")
                ),
            });
        }
        Ok(builder.finish())
    }
}

/// The four texts git prints for one pair of commits, all with renames found (`-M`).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct GitTexts<'a> {
    /// `git diff --unified=0`.
    pub(super) patch: &'a [u8],
    /// `git diff --name-status -z`.
    pub(super) name_status: &'a [u8],
    /// `git diff --numstat -z`.
    pub(super) numstat: &'a [u8],
    /// `git diff --raw -z --no-abbrev`.
    pub(super) raw: &'a [u8],
}
