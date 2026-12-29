//! What a Fix tells its reader to do, in one order on every surface: the fix written for this code
//! first, then the general advice of its rules.

use super::subgroups::FixFacts;
use super::vocabulary as v;

impl FixFacts {
    /// "What to do": the fix written for this code, else the general advice, else a sentence that
    /// says there is none. Never empty. When the one says all the other does, the longer stands.
    pub(crate) fn what_to_do(&self) -> &str {
        let fitted = self.worked_example.trim();
        if self.fix.contains(fitted) {
            return Some(self.fix.trim())
                .filter(|text| !text.is_empty())
                .unwrap_or(v::NO_FIX_WRITTEN);
        }
        [&self.worked_example, &self.fix]
            .into_iter()
            .map(|text| text.trim())
            .find(|text| !text.is_empty())
            .unwrap_or(v::NO_FIX_WRITTEN)
    }

    /// The general advice beside a fix written for this code; `None` when "What to do" is that
    /// advice, or says all of it.
    pub(crate) fn general_advice(&self) -> Option<&str> {
        let fitted = self.worked_example.trim();
        let general = self.fix.trim();
        let says_more = !fitted.is_empty()
            && !general.is_empty()
            && !fitted.contains(general)
            && !general.contains(fitted);
        says_more.then_some(general)
    }

    /// The "General advice" cell of the Fix plan: never empty.
    pub(super) fn general_advice_cell(&self) -> &str {
        match self.general_advice() {
            Some(general) => general,
            None if self.worked_example.trim().is_empty() => v::GENERAL_IS_WHAT_TO_DO,
            None => v::NO_GENERAL_ADVICE,
        }
    }
}
