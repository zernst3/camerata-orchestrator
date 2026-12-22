//! How many calls were compared, and why the others were not.

use std::collections::BTreeMap;

use super::{CallResult, Outcome, Reason};
use crate::client_server::app::AppSide;

/// The record of one comparison.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Counts {
    /// Every call found, those the compiler checks and those past the limit among them.
    pub found: usize,
    /// Compared with an address of a server, whatever the result.
    pub compared: usize,
    pub not_compared: BTreeMap<Reason, usize>,
    /// Calls to another host.
    pub outside: usize,
    pub typed: usize,
    /// Of the compared ones: no address fits.
    pub missing: usize,
    /// Of the compared ones: the address does not answer the method.
    pub wrong_method: usize,
    /// Of the compared ones: the address fits and the method or the fields could not be compared.
    pub address_only: BTreeMap<Reason, usize>,
}

impl Counts {
    pub(super) fn of(side: &AppSide, results: &[CallResult]) -> Self {
        let typed = side.typed.values().sum();
        let mut counts = Counts {
            found: side.calls.len() + side.over_limit + typed,
            typed,
            ..Counts::default()
        };
        if side.over_limit > 0 {
            counts
                .not_compared
                .insert(Reason::OverLimit, side.over_limit);
        }
        for result in results {
            match &result.outcome {
                Outcome::Outside => counts.outside += 1,
                Outcome::NotCompared(why) => {
                    *counts.not_compared.entry(*why).or_default() += 1;
                }
                Outcome::Missing { .. } => {
                    counts.compared += 1;
                    counts.missing += 1;
                }
                Outcome::WrongMethod { .. } => {
                    counts.compared += 1;
                    counts.wrong_method += 1;
                }
                Outcome::Fits { only_address, .. } => {
                    counts.compared += 1;
                    if let Some(why) = only_address {
                        *counts.address_only.entry(*why).or_default() += 1;
                    }
                }
            }
        }
        counts
    }

    /// `calls found = compared + not compared + outside the app + checked by the compiler`. When
    /// it does not hold, a call was lost.
    pub fn adds_up(&self) -> bool {
        let not_compared: usize = self.not_compared.values().sum();
        self.found == self.compared + not_compared + self.outside + self.typed
    }
}
