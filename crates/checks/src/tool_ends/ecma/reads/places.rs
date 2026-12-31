//! What one place says about a field, and the checks around it.

use super::*;

impl<'s> Runner<'_, '_, '_, 's> {
    /// What one place says. Code that runs for other tools as well can do without the field.
    pub(super) fn place(
        &self,
        module: &Module<'s>,
        at: At,
        is_for_it: bool,
        found: &mut Found<'_>,
    ) {
        let program = self.program();
        let named = named_elsewhere(program, self.flow.roles, module, at);
        for one in named.into_iter().flat_map(|elsewhere| elsewhere.named) {
            let names = self.flow.names(one.by);
            if names.has(found.start.name) {
                let is_for_it = names.listed().is_some();
                found.read(program, one, is_for_it);
            }
        }
        let mut read = |key: &str, need: Need, at: At| {
            let mut read = Read::new(need, Place::of(program, at));
            read.is_asked = is_asked(&module.tree, at.node);
            if is_for_it || need == Need::Copes {
                if need != Need::Copes {
                    read.instead_of = instead_of(self.flow, at, key);
                }
                add(&mut found.reads, key, read);
            } else {
                read.need = Need::Copes;
                add(&mut found.shared, key, read);
            }
        };
        if let Some((_, keys)) = asked_for(self.flow, module, at) {
            // `if (!("key" in args)) throw ..` cannot do without it.
            let need = match insists_on_key(program, at) {
                Some(_) => Need::Needed,
                None => Need::Copes,
            };
            // Asked for in a loop, what comes of it is said by the code that reads it.
            let is_told = keys.len() == 1 || need >= Need::Taken;
            for key in keys.into_iter().filter(|_| is_told) {
                read(&key, need, at);
            }
        }
        // `{ definition: { filter } }` fails without the field, like `args.definition.filter`.
        if let Some((key, by, has_default)) = self.flow.roles.field_apart(module, at) {
            read(
                key,
                need_of(
                    by,
                    if has_default {
                        Need::Copes
                    } else {
                        Need::Needed
                    },
                ),
                at,
            );
        }
        let Some(role) = self.flow.roles.of(at) else {
            return;
        };
        if matches!(role, Role::Args(_)) || role.is_sifted() {
            let names = listed(program, at).into_iter().flatten();
            for key in names.chain(beside(program, at)) {
                read(&key, Need::Copes, at);
            }
        }
        match role {
            Role::Field(key, by) => {
                let by = match by {
                    By::Others => whose(self.flow, at, key, found.start.name),
                    by => Some(by),
                };
                let Some(by) = by else {
                    return;
                };
                let tree = &module.tree;
                let place = Place::of(program, at);
                found.spoken.stands(key, tree.text(at.node), &place);
                let up = tree.parent(at.node);
                let is_method = tree.field(at.node) == "function" && tree.is(up, "call_expression");
                let is_asked =
                    is_method && asked_for(self.flow, module, At { node: up, ..at }).is_some();
                if let Some(need) = need(program, at, key).filter(|_| !is_asked) {
                    read(key, need_of(by, need), at);
                }
            }
            // `const ship = shipSchema.parse(args)`: the check is where the schema is called.
            Role::Checked(..) | Role::Result(..)
                if matches!(module.tree.field(at.node), "name" | "left")
                    && module.tree.is(at.node, "identifier") => {}
            Role::Checked(schema, added) | Role::Result(schema, added)
                if found.checked.insert(schema) =>
            {
                // A check that every tool goes through fails for this one as well.
                let is_for_all = *self.flow.names(at) == Names::all();
                let check = schema;
                // It may be seen first where another function has the checked value.
                let at = self.checking(check, found.start.name).unwrap_or(at);
                let module = program.module(at.file).unwrap_or(module);
                let schema = self.given_for(schema, found.start.name, MAX_FUNCTIONS);
                let schema = self.of_name(schema, found.start.name);
                let schema = self.of_its_wrapper(schema, &found.start).unwrap_or(schema);
                let fields = zod(program, schema).filter(|fields| fields.whole);
                let fields = fields.or_else(|| {
                    // `z.object(shape)` of `wrapped(shape, code)`.
                    let shape = self.of_its_wrapper(shape_in_call(program, schema)?, &found.start);
                    Some(shown_fields(program, shape?)).filter(|fields| fields.whole)
                });
                let Some(fields) = fields else {
                    let own = self.flow.roles.own_schemas();
                    if is_of_the_tool(program, &own, schema) {
                        found.uses_arguments |= is_for_it;
                        found.uses_them_itself |= is_for_it && self.is_for_few(at);
                    } else {
                        self.lose(found, at, CHECKED);
                    }
                    return;
                };
                let is_for_it = is_for_it || is_for_all;
                let goes_on = OnceCell::new();
                let goes_on = || {
                    *goes_on.get_or_init(|| {
                        let (flow, tool) = (self.flow, found.start.name);
                        Refused { flow, tool }.goes_on(check)
                    })
                };
                let owner = self.flow.owner(at);
                let fits = Fits {
                    program,
                    roles: self.flow.roles,
                    is_shared: false,
                };
                for (key, needed) in fields.needed {
                    let Some(by) = added.by(&key) else {
                        continue;
                    };
                    let is_at_times = || {
                        !fits.always(module, at, &key, owner)
                            || !self.is_always_run(owner, &key, found, MAX_FUNCTIONS)
                    };
                    // `args.kind === "ship" ? shipSchema.parse(args) : ..`
                    let is_only_its_own = fits.is_for_one_value(module, at, &key);
                    let open = goes_on().then_some(GOES_ON);
                    let open = open.or_else(|| is_at_times().then_some(AT_TIMES));
                    let place = Place::of(program, at);
                    let about = fields.about.get(&key);
                    let is_missed = !needed && about.is_some_and(|about| about.may_miss);
                    let about = about.filter(|_| is_for_it && by == By::Model && !is_only_its_own);
                    if let Some(about) = about {
                        let checks = Checks {
                            needed,
                            converts: false,
                            goes_on: open,
                        };
                        let uses = found.uses.entry(key.clone()).or_default();
                        uses.push(FieldUse::checked(about, checks, place.clone()));
                    }
                    let need = match (needed, by) {
                        (false, _) => Need::Copes,
                        (true, By::Either) => Need::SetAtTimes,
                        (true, By::Others) => Need::OfOthers,
                        (true, By::Model) if open.is_some() => Need::HandedOn,
                        (true, By::Model) => Need::Needed,
                    };
                    let need = if is_for_it { need } else { Need::Copes };
                    let mut read = Read::new(need, place);
                    // The check lets it be missing and puts nothing there.
                    read.leaves_nothing = is_missed;
                    add(&mut found.reads, &key, read);
                }
            }
            Role::Name | Role::Calls | Role::Call | Role::Message | Role::Asked => return,
            _ => {}
        }
        found.uses_arguments |= is_for_it;
        found.uses_them_itself |= is_for_it && self.is_for_few(at);
    }

    /// The call `schema.parse(args)` of the schema that stands at `check`, when the code of the
    /// tool gets there.
    fn checking(&self, check: At, name: &str) -> Option<At> {
        let tree = &self.program().module(check.file)?.tree;
        let method = tree.parent(check.node);
        let call = At {
            node: tree.parent(method),
            ..check
        };
        let is_it = tree.is(method, "member_expression")
            && matches!(self.flow.roles.of(call),
                Some(Role::Checked(by, _) | Role::Result(by, _)) if by == check);
        (is_it && self.flow.names(call).has(name)).then_some(call)
    }

    /// What the tool's own code does with a field. A function it shares may expect others: it only
    /// says which field nobody may leave out.
    pub(super) fn fits(&self, module: &Module<'s>, at: At, owner: At, found: &mut Found<'_>) {
        let is_shared = !self.is_its_own(at, owner, found);
        if is_shared && !self.always_comes_by(owner, found, MAX_FUNCTIONS) {
            return;
        }
        let fits = Fits {
            program: self.program(),
            roles: self.flow.roles,
            is_shared,
        };
        let mut all: Vec<(String, Vec<FieldUse>)> = Vec::new();
        match self.flow.roles.of(at) {
            Some(Role::Field(key, By::Model)) => {
                all.push((key.to_string(), fits.uses(module, at, key, owner)));
            }
            Some(_) => {}
            None => {
                if let Some((role, keys)) = asked_for(self.flow, module, at) {
                    let asked = keys.into_iter().filter(|key| is_of_the_model(&role, key));
                    all.extend(asked.map(|key| {
                        let uses = fits.asks_key(module, at, &key, owner);
                        (key, uses.into_iter().collect())
                    }));
                }
                // `if (!args[key]) throw ..` in a loop over the names.
                for (role, key) in self.of_each_name(module, at) {
                    if is_of_the_model(&role, &key) {
                        let mut uses = fits.uses(module, at, &key, owner);
                        uses.retain(|one| matches!(one.how, How::Insists(_)));
                        all.push((key, uses));
                    }
                }
            }
        }
        if let Some((key, By::Model, false)) = self.flow.roles.field_apart(module, at) {
            all.push((key.to_string(), fits.apart(module, at, key, owner)));
        }
        for (key, mut uses) in all {
            if uses.is_empty() {
                continue;
            }
            if !self.is_always_run(owner, &key, found, MAX_FUNCTIONS) {
                uses.iter_mut().for_each(|one| one.always = false);
            }
            for one in &mut uses {
                one.always = one.always
                    && (!matches!(one.how, How::Refuses(_))
                        || self.is_always_run(owner, NO_FIELD, found, MAX_FUNCTIONS));
            }
            uses.retain(|one| !is_shared || one.is_refused_without());
            found.uses.entry(key).or_default().extend(uses);
        }
    }

    /// The same for a field that the tool's own code has a function take out by its name, with
    /// `args[key]` at `at`.
    pub(super) fn fits_taken_out(&self, module: &Module<'s>, at: At, found: &mut Found<'_>) {
        let program = self.program();
        let on = module.tree.child(at.node, "object");
        let role = on.and_then(|node| self.flow.roles.of(At { node, ..at }));
        let named = named_elsewhere(program, self.flow.roles, module, at);
        for one in named.into_iter().flat_map(|elsewhere| elsewhere.named) {
            let (Some(left_out), Some(module)) = (one.left_out, program.module(one.by.file)) else {
                continue;
            };
            let owner = self.flow.owner(one.by);
            let is_shared = !self.is_its_own(one.by, owner, found);
            let is_run = self.flow.names(one.by).has(found.start.name)
                && (!is_shared || self.always_comes_by(owner, found, MAX_FUNCTIONS));
            let is_given = role.as_ref();
            if !is_run || !is_given.is_some_and(|role| is_of_the_model(role, &one.key)) {
                continue;
            }
            let fits = Fits {
                program,
                roles: self.flow.roles,
                is_shared,
            };
            let mut uses = fits.taken_out(module, one.by, &one.key, owner, left_out);
            if !self.is_always_run(owner, &one.key, found, MAX_FUNCTIONS) {
                uses.iter_mut().for_each(|one| one.always = false);
            }
            uses.retain(|one| !is_shared || one.is_refused_without());
            found.uses.entry(one.key).or_default().extend(uses);
        }
    }

    /// Whether `owner`, around `at`, is code of this tool and no other. A function that is called
    /// for this tool alone is.
    fn is_its_own(&self, at: At, owner: At, found: &Found<'_>) -> bool {
        let is_alone = || {
            let names = self.flow.names(at);
            names.listed().is_some_and(|names| names.len() == 1)
        };
        found.start.runs.contains(&owner)
            || found.start.picked_in.contains(&owner)
            || self.is_written_in_it(owner, found)
            || is_alone()
    }

    /// The fields that `args[key]` at `at` reads in a loop over their names.
    fn of_each_name(&self, module: &Module<'s>, at: At) -> Vec<(Role<'s>, String)> {
        let tree = &module.tree;
        let here = |node| At { node, ..at };
        let found = || {
            let index = module.bare(tree.child(at.node, "index")?);
            let role = self.flow.roles.of(here(tree.child(at.node, "object")?))?;
            let is_name = tree.is(index, "identifier");
            let keys = is_name.then(|| of_a_loop(self.program(), module, here(index)))??;
            Some(keys.into_iter().map(|key| (role.clone(), key)).collect())
        };
        found().unwrap_or_default()
    }

    /// The schema that the code of one tool gives a function that checks for many:
    /// `checked(shipSchema, args)`.
    fn given_for(&self, schema: At, name: &str, left: usize) -> At {
        let (Value::Param(file, param), Some(left)) =
            (self.program().value(schema), left.checked_sub(1))
        else {
            return schema;
        };
        let function = At {
            file,
            node: param.function,
        };
        let calls = self.flow.roles.callers_of(function).iter();
        let given = calls.filter(|call| self.flow.names(**call).has(name));
        let given = given.filter_map(|call| {
            let arguments = self.program().module(call.file)?.arguments(call.node);
            let here = |node: NodeId| At { node, ..*call };
            let of_the_tool = arguments
                .iter()
                .filter_map(|node| self.flow.roles.of(here(*node)));
            let is_checked = of_the_tool.into_iter().any(|role| role.is_whole());
            is_checked.then(|| arguments.get(param.index).copied().map(here))
        });
        let mut given: Vec<Option<At>> = given.collect();
        given.dedup();
        match given.as_slice() {
            [Some(only)] if param.path.is_empty() => self.given_for(*only, name, left),
            _ => schema,
        }
    }

    /// What the call of the wrapper around the code of the tool gives for its parameter at `at`:
    /// `wrapped(shape, code)`.
    pub(super) fn of_its_wrapper(&self, at: At, start: &Start<'_>) -> Option<At> {
        let Value::Param(file, param) = self.program().value(at) else {
            return None;
        };
        let Value::Code(call) = self.program().value(start.within?) else {
            return None;
        };
        let wrapper = At {
            file,
            node: param.function,
        };
        let is_it = self.program().callee(call) == Some(wrapper) && param.path.is_empty();
        let arguments = self.program().module(call.file)?.arguments(call.node);
        let given = arguments.get(param.index).filter(|_| is_it)?;
        Some(At {
            node: *given,
            ..call
        })
    }

    /// `schemas[name]` for one name.
    fn of_name(&self, schema: At, name: &str) -> At {
        let taken = self.flow.taken(schema).flatten();
        let own = taken.and_then(|taken| taken.list.into_iter().find(|(key, _)| key == name));
        own.map_or(schema, |(_, at)| at)
    }
}

/// Whether the field `key` of the arguments is what the model gave.
fn is_of_the_model(role: &Role<'_>, key: &str) -> bool {
    match role {
        Role::Args(added) => added.by(key) == Some(By::Model),
        role => role.is_sifted(),
    }
}

/// The need of a field that somebody else than the model may give.
fn need_of(by: By, need: Need) -> Need {
    match by {
        By::Either if need != Need::Copes => Need::SetAtTimes,
        By::Others if need != Need::Copes => Need::OfOthers,
        _ => need,
    }
}
