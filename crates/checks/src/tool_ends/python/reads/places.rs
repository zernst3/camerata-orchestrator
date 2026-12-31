//! What one place says about a field, and what a function takes by its parameters.

use super::*;

impl<'s> Runner<'_, '_, '_, 's> {
    /// What one place says.
    pub(super) fn place(&self, tree: &Syntax<'s>, at: At, is_for_it: bool, found: &mut Found<'_>) {
        let program = self.program();
        if let Some((_, keys)) = asked_for(self.flow, tree, at) {
            // `if "key" not in args: raise ..` cannot do without it.
            let need = match insists_on_key(program, at) {
                Some(_) => Need::Needed,
                None => Need::Copes,
            };
            // Asked for in a loop, what comes of it is said by the code that reads it.
            let is_told = keys.len() == 1 || need == Need::Needed;
            for key in keys.into_iter().filter(|_| is_told) {
                found.read(&key, need, program.place(at), is_for_it);
            }
        }
        for (key, call, need) in named_by_callers(program, self.flow.roles, at)
            .into_iter()
            .flatten()
        {
            let names = self.flow.names(call);
            if names.has(found.start.name) {
                let is_for_it = names.listed().is_some();
                let around = program.function_of(at);
                let around = around.filter(|_| call != at && program.callee(call) == around);
                let left_out = around.and_then(|around| left_out(program, call, around, at));
                // Without a word about it, `args[key]` says what it always says.
                let need = match left_out {
                    Some(left_out) if is_for_it => {
                        let owner = self.flow.owner(call);
                        let uses = self.fits_taken_out(call, (owner, false), &key, left_out, found);
                        let ends = matches!(left_out, LeftOut::Breaks | LeftOut::Refuses);
                        match uses.iter().any(|one| ends || one.how == How::Wants) {
                            true => Need::Needed,
                            false => Need::Copes,
                        }
                    }
                    _ => need,
                };
                let on = program
                    .child(at, "value")
                    .or_else(|| program.child(program.child(at, "function")?, "object"));
                let of_the_model = match on.and_then(|on| self.flow.roles.of(on)) {
                    Some(Role::Args(added)) => added.by(&key) == Some(By::Model),
                    _ => false,
                };
                if let Some(left_out) = left_out.filter(|_| is_for_it && of_the_model) {
                    found.taken_out.push((key.clone(), call, left_out));
                }
                found.read(&key, need, program.place(at), is_for_it);
            }
        }
        let Some(role) = self.flow.roles.of(at) else {
            return;
        };
        if role.is_whole() && !role.is_a_call() {
            for key in listed(program, at).into_iter().flatten() {
                found.read(&key, Need::Copes, program.place(at), is_for_it);
            }
        }
        match role {
            // `args.pop("note", None)` by itself takes it out and reads nothing.
            Role::Field(..) if is_taken_out(program, at) => {}
            Role::Field(key, by) => {
                let by = match by {
                    By::Others => whose(self.flow, at, &key, found.start.name),
                    by => Some(by),
                };
                let Some(by) = by else {
                    return;
                };
                let place = program.place(at);
                found.spoken.stands(&key, program.source(at), &place);
                if let Some(need) = need(program, self.flow.roles, at, &key, MAX_NAMES) {
                    let mut read = Read::new(given_by(Some(by), need), program.place(at));
                    read.instead_of = instead_of(self.flow, at, &key);
                    read.leaves_nothing = leaves_nothing(program, at);
                    read.is_asked = is_asked(tree, at.node);
                    found.add(&key, read, is_for_it);
                }
            }
            // `action` after `action = Click(**args)`: the check is where the class is called.
            Role::Checked(..) if is_given_a_value(program, at) => {}
            Role::Checked(class, added) if found.checked.insert(class) => {
                // A check that every tool goes through fails for this one as well.
                let is_for_it = is_for_it || *self.flow.names(at) == Names::all();
                let Some(fields) = checked_by(program, class) else {
                    self.lose(found, at, CHECKED);
                    return;
                };
                let is_model = refuses(program, class);
                let (flow, tool) = (self.flow, found.start.name);
                let goes_on = Refused { flow, tool }.goes_on(at);
                let owner = self.flow.owner(at);
                let fits = Fits {
                    program,
                    roles: self.flow.roles,
                    is_shared: false,
                    function: owner,
                    fields: BTreeSet::new(),
                };
                let Some(tree) = program.tree(at.file) else {
                    return;
                };
                for (key, needed) in fields.needed {
                    let by = added.by(&key);
                    let is_at_times = || {
                        !fits.always(tree, at, &key)
                            || !self.is_always_run(owner, &key, found, MAX_FUNCTIONS)
                    };
                    // `Ship(**args) if args["kind"] == "ship" else ..`
                    let is_only_its_own = fits.is_for_one_value(tree, at, &key);
                    let goes_on = goes_on.then_some(GOES_ON);
                    let goes_on = goes_on.or_else(|| is_at_times().then_some(AT_TIMES));
                    let is_missed =
                        !needed && fields.about.get(&key).is_some_and(|about| about.may_miss);
                    let about = fields.about.get(&key).map(|about| match is_model {
                        true => about.clone(),
                        false => About::default(),
                    });
                    if let Some(about) =
                        about.filter(|_| is_for_it && by == Some(By::Model) && !is_only_its_own)
                    {
                        let checks = Checks {
                            needed,
                            converts: true,
                            goes_on,
                        };
                        let one = FieldUse::checked(&about, checks, program.place(at));
                        found.uses.entry(key.clone()).or_default().push(one);
                    }
                    if by.is_some() {
                        let need = match (needed, goes_on) {
                            (false, _) => Need::Copes,
                            (_, Some(_)) => Need::HandedOn,
                            _ => Need::Needed,
                        };
                        let need = given_by(by, need);
                        let mut read = Read::new(need, program.place(at));
                        // The check lets it be missing and puts nothing there.
                        read.leaves_nothing = is_missed;
                        found.add(&key, read, is_for_it);
                    }
                }
            }
            Role::Name | Role::Calls | Role::Call | Role::Asked => return,
            _ => {}
        }
        found.uses_arguments |= is_for_it;
        found.uses_them_itself |= is_for_it && self.is_for_few(at);
    }

    /// What the code around `call` does with a field that the function it calls takes out by its
    /// name. That code stands in `owner`, and other tools may run it as well.
    pub(super) fn fits_taken_out(
        &self,
        call: At,
        (owner, is_shared): (At, bool),
        key: &str,
        left_out: LeftOut,
        found: &Found<'_>,
    ) -> Vec<FieldUse> {
        let program = self.program();
        let Some(tree) = program.tree(call.file) else {
            return Vec::new();
        };
        let fits = Fits {
            program,
            roles: self.flow.roles,
            is_shared,
            function: owner,
            fields: BTreeSet::new(),
        };
        let mut uses = fits.taken_out(tree, call, key, left_out);
        if !self.is_always_run(owner, key, found, MAX_FUNCTIONS) {
            uses.iter_mut().for_each(|one| one.always = false);
        }
        uses.retain(|one| !is_shared || one.is_refused_without());
        uses
    }

    /// The parameters of `function` that `call` fills with fields.
    pub(super) fn fields_of(&self, call: At, function: At) -> Vec<Parameter<'s>> {
        let program = self.program();
        let Some(Role::Args(added)) = self.flow.roles.spread_into(call) else {
            return Vec::new();
        };
        let given = given(program, call, function);
        let bound = first_given(program, call, function);
        let parameters = program.parameters(function).into_iter().enumerate();
        parameters
            .filter(|(index, p)| {
                p.star == Star::None
                    && *index >= bound
                    && !given.iter().any(|(i, _)| i == index)
                    && added.by(p.name) == Some(By::Model)
            })
            .map(|(_, parameter)| parameter)
            .collect()
    }

    /// What the tool's own code does with the values of the fields. `fields`: the parameters that
    /// are one each.
    pub(super) fn fits(
        &self,
        (function, is_shared): (At, bool),
        fields: &[Parameter<'s>],
        name: &str,
        uses: &mut BTreeMap<String, Vec<FieldUse>>,
    ) {
        let program = self.program();
        let Some(tree) = program.tree(function.file) else {
            return;
        };
        let fits = Fits {
            program,
            roles: self.flow.roles,
            is_shared,
            function,
            fields: fields.iter().map(|p| p.name).collect(),
        };
        let mut places: Vec<(String, At)> = Vec::new();
        for parameter in fields {
            let key = parameter.name.to_string();
            let at = program.place(At {
                node: parameter.node,
                ..function
            });
            if parameter.default.is_none() {
                uses.entry(key.clone()).or_default().push(FieldUse {
                    how: How::Takes {
                        name: None,
                        is_call: false,
                        guarded: false,
                    },
                    always: true,
                    place: at,
                });
            }
            let all = program.places(function.file, (function.node, parameter.name));
            let all = all.filter(|node| *node != parameter.node);
            places.extend(all.map(|node| (key.clone(), At { node, ..function })));
        }
        let nodes = self.nodes_of(function.file);
        for at in nodes.get(&function).into_iter().flatten() {
            let is_for_it = {
                let names = self.flow.names(*at);
                names.has(name) && (names.listed().is_some() || !fields.is_empty())
            };
            if let Some(Role::Field(key, By::Model)) = self.flow.roles.of(*at).filter(|_| is_for_it)
            {
                if need(program, self.flow.roles, *at, &key, MAX_NAMES) == Some(Need::Needed)
                    && tree.is(at.node, "subscript")
                {
                    uses.entry(key.clone())
                        .or_default()
                        .push(fits.fails(tree, *at, &key));
                }
                places.push((key, *at));
            }
            let asked = asked_for(self.flow, tree, *at).filter(|_| is_for_it);
            if let Some((Role::Args(added), keys)) = asked {
                for key in keys
                    .into_iter()
                    .filter(|key| added.by(key) == Some(By::Model))
                {
                    let found = fits.asks_key(tree, *at, &key);
                    uses.entry(key).or_default().extend(found);
                }
            }
            if is_for_it {
                let is_of_the_model = |key: &str| match self.flow.roles.of(*at) {
                    Some(Role::Args(added)) => added.by(key) == Some(By::Model),
                    _ => false,
                };
                for (key, one) in fits.asks_all(tree, *at) {
                    if is_of_the_model(&key) {
                        uses.entry(key).or_default().push(one);
                    }
                }
            }
            // `if not args.get(key): raise ..` in a loop over the names.
            let named = named_by_callers(program, self.flow.roles, *at).filter(|_| is_for_it);
            for (key, by, _) in named.into_iter().flatten().filter(|(_, by, _)| by == at) {
                let mut found = fits.uses(tree, by, &key, true);
                found.retain(|one| matches!(one.how, How::Insists(_)));
                uses.entry(key).or_default().extend(found);
            }
        }
        let mut asked: HashMap<String, Vec<NodeId>> = HashMap::new();
        for (key, at) in &places {
            if fits.is_asked(tree, *at) {
                asked.entry(key.clone()).or_default().push(at.node);
            }
        }
        for (key, at) in places {
            // What is asked only after it is used comes too late.
            let reached = Reached::new(tree, at.node, function.node);
            let in_time = |ask: &NodeId| {
                // `berth = berth.strip()` gives it the new value last.
                let up = tree.parent(*ask);
                let gives = tree.is(up, "assignment") && tree.field(*ask) == "left";
                let ask = if gives { up } else { *ask };
                ask == at.node
                    || (!gives && reached.is_in_one_statement(ask))
                    || reached.after(ask, &[]) != Before::Never
            };
            let is_asked = asked.get(&key).is_some_and(|all| all.iter().any(in_time));
            let mut found = fits.uses(tree, at, &key, is_asked);
            let is_parameter = fields.iter().any(|parameter| parameter.name == key);
            if is_parameter && program.name_at(at).is_some() {
                match holds(program, at) {
                    Holds::AsGiven => {}
                    Holds::Cleaned => found.retain(|one| {
                        matches!(one.how, How::Is(_) | How::LeavesOut(_) | How::Refuses(_))
                            || matches!(&one.how, How::Insists(at) if at.missing)
                    }),
                    Holds::Recased => {
                        found.retain(|one| matches!(&one.how, How::Insists(at) if at.missing));
                    }
                    Holds::Another => continue,
                }
            }
            if !found.is_empty() {
                uses.entry(key).or_default().extend(found);
            }
        }
    }

    /// The parameters of a function that a library runs, as the fields it reads.
    pub(in crate::tool_ends::python) fn of_parameters(&self, function: At, name: &str) -> Run {
        let program = self.program();
        let mut run = Run {
            name: name.to_string(),
            reads: BTreeMap::new(),
            uses: BTreeMap::new(),
            lost: None,
            handed: None,
            other_way: None,
            answers_all: false,
            set_on_call: BTreeSet::new(),
            place: program.place(program.child(function, "name").unwrap_or(function)),
        };
        let mut lost = is_wrapped(program, function).then_some(DECORATED);
        let mut fields = Vec::new();
        for (_, parameter) in filled_by_the_model(program, function) {
            match parameter.star {
                Star::None => {
                    let read = by_parameter(program, function, &parameter);
                    run.reads.insert(parameter.name.to_string(), read);
                    fields.push(parameter);
                }
                // `**_` only lets them pass.
                Star::Two => {
                    let name = (function.node, parameter.name);
                    let mut places = program.places(function.file, name);
                    if places.any(|node| node != parameter.node) {
                        lost = Some(KEYS_READ);
                    }
                }
                Star::One => {}
            }
        }
        if self.damaged.contains(&function.file) {
            lost = Some(DAMAGED);
        }
        run.lost = lost.map(|reason| Unsure {
            place: run.place.clone(),
            reason: reason.to_string(),
        });
        self.fits((function, false), &fields, name, &mut run.uses);
        run
    }
}

/// The field a parameter takes.
pub(super) fn by_parameter(
    program: &PythonProgram<'_>,
    function: At,
    parameter: &Parameter<'_>,
) -> Read {
    let here = |node| At { node, ..function };
    let need = match parameter.default {
        Some(_) => Need::Copes,
        None => Need::Needed,
    };
    let default = parameter.default.map(|node| program.source(here(node)));
    let mut read = Read::new(need, program.place(here(parameter.node)));
    read.leaves_nothing = default == Some("None");
    read.is_parameter = true;
    read
}

/// Whether the code gives the name at `at` its value, so what it holds is met there as well.
fn is_given_a_value(program: &PythonProgram<'_>, at: At) -> bool {
    let name = program.name_at(at);
    let mut bound = name
        .into_iter()
        .flat_map(|name| program.bound(at.file, name));
    bound.any(|bound| matches!(bound, Bound::Value(node) if *node != at.node))
}

/// Whether a decorator stands above a function that may give it more than its caller does, such as
/// the user.
pub(super) fn is_wrapped(program: &PythonProgram<'_>, function: At) -> bool {
    program.decorators(function).iter().any(|decorator| {
        let text = program.source(*decorator);
        let name = text.split('(').next().unwrap_or_default();
        let name = name.rsplit('.').next().unwrap_or_default();
        !PLAIN_DECORATORS.contains(&name) && !only_passes_on(program, *decorator)
    })
}

/// Whether `args.pop("note", None)` at `at` is a line of its own.
fn is_taken_out(program: &PythonProgram<'_>, at: At) -> bool {
    let Some(tree) = program.tree(at.file) else {
        return false;
    };
    let callee = tree.child(at.node, "function");
    let method = callee.and_then(|callee| tree.child(callee, "attribute"));
    tree.is(tree.parent(at.node), "expression_statement")
        && method.is_some_and(|method| tree.text(method) == "pop")
        && program.arguments(at).len() == 2
}

/// The need of a field that the code may have set itself.
pub(super) fn given_by(by: Option<By>, need: Need) -> Need {
    match by {
        Some(By::Either) if need != Need::Copes => Need::SetAtTimes,
        Some(By::Others) if need != Need::Copes => Need::OfOthers,
        _ => need,
    }
}

/// Whether `args.get("id")` stands at `at`, with nothing else to give.
fn leaves_nothing(program: &PythonProgram<'_>, at: At) -> bool {
    let method = program
        .child(at, "function")
        .and_then(|f| program.child(f, "attribute"));
    let arguments = program.arguments(at);
    let is_none = |node| program.source(At { node, ..at }) == "None";
    method.is_some_and(|method| program.source(method) == "get")
        && arguments.get(1).is_none_or(|a| is_none(a.value))
}
