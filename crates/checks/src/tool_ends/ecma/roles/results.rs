//! What a function of the repository gives back in an object, which may say that it failed:
//! `return { ok: false }` at one end, `return { ok: true, value }` at the other.

use super::{returned, Role, Roles};
use crate::client_server::syntax::{At, Value};
use crate::tool_ends::ecma::objects::{members, object, says_nothing};

impl<'s> Roles<'_, 's> {
    /// The part `key` of what the call behind `on` gives back. An end that lacks it gives none.
    pub(super) fn of_result(&self, on: At, key: &str) -> Option<Role<'s>> {
        let Value::Code(call) = self.program.value(on) else {
            return None;
        };
        if self.program.kind(call) != "call_expression" {
            return None;
        }
        let ends = self.program.returns(self.callee(call)?);
        let mut roles = Vec::new();
        for end in ends {
            let Some(result) = object(self.program, end) else {
                if says_nothing(self.program, end) {
                    continue;
                }
                return None;
            };
            let parts = members(self.program, result);
            match parts.get(key) {
                Some(at) if says_nothing(self.program, at) => {}
                Some(at) => roles.push(self.of(at)?),
                None if parts.whole => {}
                None => return None,
            }
        }
        // A field that one end gives may come from somewhere else at the other.
        returned(roles.into_iter()).filter(|role| !matches!(role, Role::Field(..)))
    }
}
