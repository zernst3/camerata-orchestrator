//! The rules for calls to other services (#1668), one file for each rule so that a rule can be
//! taken out on its own.
//!
//! They use the frame of `more_than_one_server`, and what is proven is the same: the rule is on by
//! default, the finder is sent the words that settle each case and its answer becomes one problem
//! under one rule. No model is called, so how well a real model judges the samples is NOT proven
//! here (that is the test apps' job, #1663).

use camerata_rules::RuleKind;

use super::data_kept_together::Files;
use super::more_than_one_server::Spec;

mod call_limits;
mod call_retries;
