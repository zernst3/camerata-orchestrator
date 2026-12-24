//! The rewrite and proxy rules of a repository (#1776): where a call to its own address really goes.
//!
//! A rule is followed only when it shows where it leads. Otherwise the call is not compared.

use camerata_api_types::app_server::{Base, Entry, RepoLists, Rewrite};

use super::fit::{fits, most_exact, shows_it_means, Hole, Parts};

/// One rule with the addresses it takes.
#[derive(Debug, Clone)]
pub struct Rule<'a> {
    pub takes: Parts,
    pub rewrite: &'a Rewrite,
}

/// Where the rules send an address.
pub enum Leads<'a> {
    /// No rule takes it.
    Nowhere,
    /// One may take it, and the code does not show where it ends.
    NotShown,
    To {
        address: Parts,
        base: &'a Base,
        rule: &'a Rewrite,
    },
}

/// The rules of a repository. `false` when it has one whose addresses the code does not show, which
/// may take any address.
pub fn rules(lists: &RepoLists) -> (Vec<Rule<'_>>, bool) {
    let mut whole = true;
    let mut out = Vec::new();
    for entry in &lists.entries {
        let Entry::Rewrite(rewrite) = entry else {
            continue;
        };
        match rewrite.address.get() {
            Some(address) => {
                let takes = Parts::of(address);
                if !shows_the_page(rewrite, &takes) {
                    out.push(Rule { takes, rewrite });
                }
            }
            None => whole = false,
        }
    }
    (out, whole)
}

/// Whether the rule gives the app's one page for every address nothing else answers. That is no
/// answer to a call.
fn shows_the_page(rewrite: &Rewrite, takes: &Parts) -> bool {
    let to_a_page = rewrite
        .to
        .get()
        .is_some_and(|to| to == "/" || to.ends_with(".html"));
    rewrite.base == Base::SameOrigin && takes.is_catch_all() && takes.len() == 1 && to_a_page
}

/// Where `rules` send `address`.
pub fn lead<'a>(rules: &[Rule<'a>], address: &Parts) -> Leads<'a> {
    let taking: Vec<(Parts, &Rule<'a>)> = rules
        .iter()
        .filter(|rule| fits(address, &rule.takes, Hole::OneValue))
        .map(|rule| (rule.takes.clone(), rule))
        .collect();
    if taking.is_empty() {
        // With another reading of its holes a rule may take it.
        let may_take = |rule: &Rule<'_>| fits(address, &rule.takes, Hole::Anything);
        return if rules.iter().any(may_take) {
            Leads::NotShown
        } else {
            Leads::Nowhere
        };
    }
    let one = most_exact(address, &taking).filter(|rule| shows_it_means(address, &rule.takes));
    let sent = one.and_then(|rule| {
        let to = Parts::of(rule.rewrite.to.get()?);
        Some((rule.rewrite, rule.takes.sent_on(&to, address)?))
    });
    match sent {
        Some((rule, address)) => Leads::To {
            address,
            base: &rule.base,
            rule,
        },
        None => Leads::NotShown,
    }
}
