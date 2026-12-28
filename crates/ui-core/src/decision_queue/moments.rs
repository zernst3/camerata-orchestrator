//! The moment a decision is made is what the server knows it by: a request that arrives a second time
//! is the decision it has, and one that was taken back is not put back. So the same decision made
//! again, right after its undo, must not carry the same second.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use camerata_api_types::decisions::NewDecisionReq;

use super::name_of;

/// The last second given to each decision, for the seconds that have not passed yet.
#[derive(Debug, Default)]
pub struct Moments(HashMap<u64, i64>);

impl Moments {
    /// The second `req` is made in, at the time `now`: one after the last when the same was decided
    /// on the same row or group in this second already.
    pub fn of(&mut self, req: &NewDecisionReq, now: i64) -> i64 {
        self.0.retain(|_, given| *given >= now);
        let mut what = DefaultHasher::new();
        (name_of(req), format!("{:?}", req.state), req.reason.trim()).hash(&mut what);
        let what = what.finish();
        let at = self.0.get(&what).map_or(now, |given| given + 1);
        self.0.insert(what, at);
        at
    }
}
