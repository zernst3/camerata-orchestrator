//! The names of what gets the arguments of a tool call.

use super::*;

/// The names of the methods and keys that some call gives the arguments of a tool call to. Each is
/// worked out when it is asked for: a repository has many calls, and few of these names are keys of
/// a tool.
pub(in crate::tool_ends::python) struct RunAs<'a, 'p, 's> {
    program: &'a PythonProgram<'s>,
    roles: &'a Roles<'p, 's>,
    calls: HashMap<String, Vec<At>>,
    known: RefCell<HashMap<String, bool>>,
}

impl<'a, 'p, 's> RunAs<'a, 'p, 's> {
    pub(in crate::tool_ends::python) fn new(
        program: &'a PythonProgram<'s>,
        roles: &'a Roles<'p, 's>,
    ) -> Self {
        let mut calls: HashMap<String, Vec<At>> = HashMap::new();
        for call in program.all("call") {
            if let Some(name) = called_by(program, call) {
                calls.entry(name).or_default().push(call);
            }
        }
        RunAs {
            program,
            roles,
            calls,
            known: RefCell::default(),
        }
    }

    pub(in crate::tool_ends::python) fn contains(&self, name: &str) -> bool {
        if let Some(known) = self.known.borrow().get(name) {
            return *known;
        }
        let mut calls = self.calls.get(name).into_iter().flatten();
        let is_it = calls.any(|call| gives_arguments(self.program, self.roles, *call));
        self.known.borrow_mut().insert(name.to_string(), is_it);
        is_it
    }
}

/// The last word of what is called: `run` in `tool["run"](..)` and in `tool.run(..)`.
pub(super) fn called_by(program: &PythonProgram<'_>, call: At) -> Option<String> {
    held_as(program, program.child(call, "function")?)
}

pub(in crate::tool_ends::python) fn gives_arguments(
    program: &PythonProgram<'_>,
    roles: &Roles<'_, '_>,
    call: At,
) -> bool {
    let is_whole = |node| {
        let role = roles.of(At { node, ..call });
        role.is_some_and(|role| role.is_whole() && !role.is_a_call())
    };
    program.arguments(call).iter().any(|a| is_whole(a.value))
}

/// The calls of what tools hold under `key`: `tool["run"](block.input)`.
pub(in crate::tool_ends::python) fn calls_of_own(
    program: &PythonProgram<'_>,
    key: &str,
) -> Vec<At> {
    let calls = program.all("call");
    calls
        .filter(|call| called_by(program, *call).as_deref() == Some(key))
        .collect()
}
