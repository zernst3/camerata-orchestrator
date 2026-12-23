//! The jump to another finding and the way back (#1137).
//!
//! A reviewer reading one finding often meets another by name: "Possible duplicate of RULE at
//! file:line", "merge into", "decided with", an outlier of a group. Each of those is a link that
//! takes the table to the named finding. The reviewer then has to be able to return to the row
//! they came from without searching, so the host keeps one [`JumpOrigin`] and shows a "Back to"
//! control while it is set. This module holds what that needs and nothing that draws.

use camerata_api_types::review_view::SiteRow;

/// Where a jump came from: enough to open that row again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpOrigin {
    /// The sub-group the row sits in (what the tree reads its sites from).
    pub node_id: String,
    pub site_key: String,
    pub rule_id: String,
    /// `src/lib.rs:42`, for the control's words.
    pub place: String,
}

impl JumpOrigin {
    /// The origin a row makes when the reviewer leaves it by a link. `node_id` is the sub-group
    /// the host found the row in.
    pub fn of_row(node_id: &str, row: &SiteRow) -> Self {
        Self {
            node_id: node_id.to_string(),
            site_key: row.site_key.clone(),
            rule_id: row.rule_id.clone(),
            place: format!("{}:{}", row.path, row.line),
        }
    }

    /// The words of the "Back to" control.
    pub fn label(&self) -> String {
        format!("Back to {} at {}", self.rule_id, self.place)
    }
}

/// The lane a door from another lane left, kept by the shell so every lane has a way back
/// (#1137). It is one step: using it, or arriving in the lane it names (by the control or by the tabs),
/// drops it; a tab switch to some other lane leaves it standing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneOrigin {
    pub lane: super::shell::Lane,
}

impl LaneOrigin {
    /// The words of the shell's "Back to" control.
    pub fn label(&self) -> String {
        format!("Back to {}", self.lane.label())
    }
}

/// What a door does to the shell's origin: a door that opens another lane remembers the lane it
/// left; a door into the lane the reviewer is already in changes nothing (the lane's own "Back
/// to" handles rows inside it).
pub fn lane_origin_after_door(
    current: super::shell::Lane,
    wanted: super::shell::Lane,
    kept: Option<LaneOrigin>,
) -> Option<LaneOrigin> {
    if current == wanted {
        kept
    } else {
        Some(LaneOrigin { lane: current })
    }
}

/// What a jump does to the origin: a jump to the row the reviewer is already on changes nothing
/// (it would otherwise leave a "Back to" that returns to the same place), and any other jump
/// remembers the row it left. A jump from nowhere (no row focused) keeps an earlier origin.
pub fn origin_after_jump(
    current: Option<JumpOrigin>,
    leaving: Option<JumpOrigin>,
    target_key: &str,
) -> Option<JumpOrigin> {
    match leaving {
        Some(l) if l.site_key == target_key => current,
        Some(l) => Some(l),
        None => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(key: &str) -> JumpOrigin {
        JumpOrigin {
            node_id: format!("sub:{key}"),
            site_key: key.to_string(),
            rule_id: "SEC-1".to_string(),
            place: "src/a.rs:7".to_string(),
        }
    }

    #[test]
    fn the_control_names_the_row_you_came_from() {
        assert_eq!(origin("a").label(), "Back to SEC-1 at src/a.rs:7");
    }

    #[test]
    fn a_jump_remembers_the_row_it_left() {
        let after = origin_after_jump(None, Some(origin("a")), "b");
        assert_eq!(after, Some(origin("a")));
    }

    #[test]
    fn a_second_jump_goes_back_one_step_not_to_the_first_row() {
        let after = origin_after_jump(Some(origin("a")), Some(origin("b")), "c");
        assert_eq!(after, Some(origin("b")));
    }

    #[test]
    fn a_jump_to_the_row_you_are_on_leaves_the_origin_alone() {
        let after = origin_after_jump(Some(origin("a")), Some(origin("b")), "b");
        assert_eq!(after, Some(origin("a")));
        assert_eq!(origin_after_jump(None, Some(origin("b")), "b"), None);
    }

    #[test]
    fn a_door_from_another_lane_remembers_that_lane_and_one_into_the_same_lane_does_not() {
        use super::super::shell::Lane;
        let back = lane_origin_after_door(Lane::Escalations, Lane::Tree, None);
        assert_eq!(
            back,
            Some(LaneOrigin {
                lane: Lane::Escalations
            })
        );
        assert_eq!(back.unwrap().label(), "Back to Escalations");
        // Inside the lane it is the lane's own "Back to"; the shell keeps what it had.
        assert_eq!(lane_origin_after_door(Lane::Tree, Lane::Tree, None), None);
        let kept = Some(LaneOrigin {
            lane: Lane::EngineCheck,
        });
        assert_eq!(lane_origin_after_door(Lane::Tree, Lane::Tree, kept), kept);
        // A second door goes back one step: the lane it left last.
        assert_eq!(
            lane_origin_after_door(Lane::Tree, Lane::EngineCheck, kept),
            Some(LaneOrigin { lane: Lane::Tree })
        );
    }

    #[test]
    fn a_jump_from_no_focused_row_keeps_what_was_remembered() {
        assert_eq!(
            origin_after_jump(Some(origin("a")), None, "z"),
            Some(origin("a"))
        );
        assert_eq!(origin_after_jump(None, None, "z"), None);
    }
}
