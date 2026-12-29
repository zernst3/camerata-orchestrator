//! How much the chosen files are, beside the whole repository (#450).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::ChosenFile;
use crate::onboard::count::counted_lines;

/// Above this share of the lines a full inspection is recommended.
pub const FULL_ABOVE_PERCENT: u8 = 60;

/// Files and the lines in them, counted as every inspection counts lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amount {
    pub files: usize,
    pub lines: usize,
}

impl std::ops::AddAssign for Amount {
    fn add_assign(&mut self, other: Self) {
        self.files += other.files;
        self.lines += other.lines;
    }
}

/// The amount one reason brings in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByReason {
    /// [`super::Reason::group`].
    pub reason: String,
    pub amount: Amount,
}

/// The size of a choice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    /// One entry for each reason that occurs. A file counts once.
    pub by_reason: Vec<ByReason>,
    /// Everything an inspection reads.
    pub whole: Amount,
}

impl Size {
    /// The size of `chosen` out of all the `files`.
    pub(super) fn of(chosen: &[ChosenFile], files: &[(String, String)]) -> Self {
        let lines: HashMap<&str, usize> = files
            .iter()
            .map(|(path, text)| (path.as_str(), counted_lines(text)))
            .collect();
        let mut size = Self {
            by_reason: Vec::new(),
            whole: Amount {
                files: files.len(),
                lines: lines.values().sum(),
            },
        };
        for file in chosen {
            let lines = lines.get(file.path.as_str()).copied().unwrap_or(0);
            size.add(file.reason.group(), Amount { files: 1, lines });
        }
        size
    }

    /// The sizes of several repositories together.
    pub fn sum<'s>(sizes: impl IntoIterator<Item = &'s Self>) -> Self {
        let mut sum = Self::default();
        for size in sizes {
            sum.whole += size.whole;
            for part in &size.by_reason {
                sum.add(&part.reason, part.amount);
            }
        }
        sum
    }

    fn add(&mut self, reason: &str, amount: Amount) {
        match self.by_reason.iter_mut().find(|b| b.reason == reason) {
            Some(there) => there.amount += amount,
            None => self.by_reason.push(ByReason {
                reason: reason.to_string(),
                amount,
            }),
        }
    }

    /// All chosen files.
    pub fn chosen(&self) -> Amount {
        let mut all = Amount::default();
        for part in &self.by_reason {
            all += part.amount;
        }
        all
    }

    /// The warning when the chosen files are more than `percent` of the lines.
    pub fn full_is_better(&self, percent: u8) -> Option<String> {
        let (chosen, whole) = (self.chosen().lines, self.whole.lines);
        (chosen * 100 > whole * usize::from(percent)).then(|| {
            format!(
                "{} percent of the code would be read. A full inspection is recommended above \
                 {percent} percent.",
                (chosen * 100).div_ceil(whole)
            )
        })
    }
}
