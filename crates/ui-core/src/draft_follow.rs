//! The ticks and picks of a results screen that was left and is back.
//!
//! The screen keeps its own ticks while another screen shows. Meanwhile the server may have changed
//! the saved draft: a rule saved on the Rules screen is put into it. Taking the draft as it is
//! would lose what was ticked since the last save, and keeping the screen's own would save over the
//! rule. So what changed in the draft since this screen saved it is laid over the screen's own.

use std::collections::HashMap;

/// Repository -> the ids ticked in it.
type Ticks = HashMap<String, Vec<String>>;
/// Repository and rule, in one key -> the option picked.
type Picks = HashMap<String, String>;

/// `mine` with the ticks that came and went between `before`, the draft as this screen last saved
/// it, and `now`, the draft as it is.
#[must_use]
pub fn ticks_with_changes(mine: &Ticks, before: &Ticks, now: &Ticks) -> Ticks {
    let nothing = Vec::new();
    let mut out = mine.clone();
    for (repo, now) in now {
        let before = before.get(repo).unwrap_or(&nothing);
        let came: Vec<&String> = now.iter().filter(|id| !before.contains(id)).collect();
        let went = |id: &String| before.contains(id) && !now.contains(id);
        if came.is_empty() && !before.iter().any(went) {
            continue;
        }
        let ids = out.entry(repo.clone()).or_default();
        ids.retain(|id| !went(id));
        for id in came {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
    }
    out
}

/// The same for the picks. An option this screen picked since it saved is the last word on its
/// rule.
#[must_use]
pub fn picks_with_changes(mine: &Picks, before: &Picks, now: &Picks) -> Picks {
    let mut out = mine.clone();
    for (rule, option) in now {
        let is_changed = before.get(rule) != Some(option);
        if is_changed && mine.get(rule) == before.get(rule) {
            out.insert(rule.clone(), option.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(of: &[(&str, &[&str])]) -> Ticks {
        of.iter()
            .map(|(repo, ids)| {
                let ids = ids.iter().map(ToString::to_string).collect();
                (repo.to_string(), ids)
            })
            .collect()
    }

    fn picks(of: &[(&str, &str)]) -> Picks {
        of.iter()
            .map(|(rule, option)| (rule.to_string(), option.to_string()))
            .collect()
    }

    #[test]
    fn a_draft_nobody_changed_leaves_the_screen_as_it_is() {
        let before = ticks(&[("me/a", &["A", "B"])]);
        let mine = ticks(&[("me/a", &["B", "C"])]);
        assert_eq!(ticks_with_changes(&mine, &before, &before), mine);
        let before = picks(&[("A", "1")]);
        let mine = picks(&[("A", "2")]);
        assert_eq!(picks_with_changes(&mine, &before, &before), mine);
    }

    #[test]
    fn a_rule_saved_or_removed_elsewhere_follows_and_a_tick_made_here_stays() {
        let before = ticks(&[("me/a", &["A", "B"])]);
        // Here C was ticked and A unticked; elsewhere D was saved and B removed.
        let mine = ticks(&[("me/a", &["B", "C"])]);
        let now = ticks(&[("me/a", &["A", "D"])]);
        assert_eq!(
            ticks_with_changes(&mine, &before, &now),
            ticks(&[("me/a", &["C", "D"])])
        );
    }

    #[test]
    fn a_rule_ticked_on_both_sides_is_there_once() {
        let before = ticks(&[("me/a", &[])]);
        let both = ticks(&[("me/a", &["A"])]);
        assert_eq!(ticks_with_changes(&both, &before, &both), both);
    }

    #[test]
    fn a_repository_the_draft_did_not_know_comes_with_its_ticks() {
        let now = ticks(&[("me/b", &["A"])]);
        assert_eq!(ticks_with_changes(&Ticks::new(), &Ticks::new(), &now), now);
        // One the draft has no word on any more keeps what is here.
        let mine = ticks(&[("me/a", &["A"])]);
        assert_eq!(ticks_with_changes(&mine, &mine, &Ticks::new()), mine);
    }

    #[test]
    fn an_option_picked_elsewhere_follows_unless_this_screen_picked_since() {
        let before = picks(&[("A", "1"), ("B", "1")]);
        let mine = picks(&[("A", "1"), ("B", "2")]);
        let now = picks(&[("A", "3"), ("B", "3"), ("C", "1")]);
        assert_eq!(
            picks_with_changes(&mine, &before, &now),
            picks(&[("A", "3"), ("B", "2"), ("C", "1")])
        );
    }
}
