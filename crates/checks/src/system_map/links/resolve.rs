//! From what a place in the code names to the part of the map it is.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartId, PartKind};

use super::address::behind;
use super::address::Servers;
use super::scan::{FileUses, What};
use super::walk::UseId;
use super::{Miss, Sources, Target};
use crate::client_server::app::AppSide;
use crate::client_server::syntax::{FileId, Program};
use crate::system_map::build::{Builder, Found};
use crate::system_map::outside;

/// One end of a use: the part, and whether the code names it at the place.
pub(super) type End = Result<(PartId, bool), Miss>;

pub(super) struct Resolver<'r, 's> {
    pub program: &'r Program<'s>,
    pub app: &'r AppSide,
    pub servers: &'r Servers,
    pub sources: &'r Sources<'r>,
    /// The tables the code defines, by the name they have in the code.
    pub definitions: BTreeMap<String, Vec<PartId>>,
}

impl Resolver<'_, '_> {
    /// The ends of every use. A table that is only used gets its part here. The ones whose system
    /// is shown come first, so the order of the files never decides which part a name means.
    pub(super) fn all(
        &self,
        files: &BTreeMap<FileId, FileUses>,
        map: &mut Builder,
    ) -> HashMap<UseId, Vec<End>> {
        let mut out: HashMap<UseId, Vec<End>> = HashMap::new();
        let is_open = |what: &What| matches!(what, What::Store { system: None, .. });
        for open in [false, true] {
            for (id, file) in files {
                let Some(module) = self.program.module(*id) else {
                    continue;
                };
                for (i, one) in file.uses.iter().enumerate() {
                    if is_open(&one.what) != open {
                        continue;
                    }
                    let line = module.tree.line(one.node).max(1);
                    let at = CodeSpot::new(self.program.path(*id), line);
                    let ends = self
                        .targets(&one.what, &at, map)
                        .into_iter()
                        .filter_map(|t| self.part_of(t, &at, map).transpose())
                        .collect();
                    out.insert((*id, i), ends);
                }
            }
        }
        out
    }

    /// The folder of the package that `path` is in, as the reader of the servers names it.
    pub(super) fn folder_of<'s>(&'s self, path: &'s str) -> &'s str {
        self.sources
            .services
            .js_packages_of(path)
            .next()
            .map_or("", |(root, _)| root)
    }

    fn targets(&self, what: &What, at: &CodeSpot, map: &mut Builder) -> Vec<Target> {
        let one = match what {
            What::Call(i, hosts) => {
                return self
                    .servers
                    .targets(&self.app.calls[*i], self.folder_of(&at.path))
                    .into_iter()
                    .flat_map(|target| match target {
                        // `https://pay.example/${body.id}`: the host is all that has to be known.
                        Target::Missing(Miss {
                            reason: NotDeterminedReason::AddressBuiltAtRunTime,
                            ..
                        }) if !hosts.is_empty() => hosts.iter().map(|h| behind(h)).collect(),
                        target => vec![target],
                    })
                    .collect();
            }
            What::Company(name) => Some(Target::Company(name)),
            What::Host(host) => Some(behind(host)),
            What::NoCode(file) => Some(Target::Missing(Miss {
                reason: NotDeterminedReason::NoCodeForTarget,
                kind: None,
                subject: Some(file.clone()),
            })),
            What::Step(name) => Some(Target::Missing(Miss {
                reason: NotDeterminedReason::ActionNotShown,
                kind: None,
                subject: Some(name.clone()),
            })),
            What::Model(name) => Some(match self.sources.tables.get(name) {
                Some(table) => self.known(PartKind::Store, table, None, at, map),
                None => missing(PartKind::Store, name),
            }),
            What::Defined(name) => Some(match self.definitions.get(name).map(Vec::as_slice) {
                Some([only]) => Target::Part(only.clone(), true),
                Some(_) => Target::Missing(Miss {
                    reason: NotDeterminedReason::MoreThanOneFits,
                    kind: Some(PartKind::Store),
                    subject: Some(name.clone()),
                }),
                None => self.known(PartKind::Store, name, None, at, map),
            }),
            What::Store { .. } => self.store(what, at, map),
            What::Bucket { system, name } => {
                Some(self.found(PartKind::Bucket, name, Some(system), at, map))
            }
            What::Message { system, name } => {
                Some(self.found(PartKind::Message, name, Some(system), at, map))
            }
            What::NotShown {
                reason,
                kind,
                subject,
            } => Some(Target::Missing(Miss {
                reason: reason.clone(),
                kind: Some(kind.clone()),
                subject: subject.clone(),
            })),
        };
        one.into_iter().collect()
    }

    /// The table a use names. `None` for a table of the database itself.
    pub(super) fn store(&self, what: &What, at: &CodeSpot, map: &mut Builder) -> Option<Target> {
        let What::Store { system, name } = what else {
            return None;
        };
        let own = name.starts_with("information_schema") || name.starts_with("pg_");
        (!own).then(|| self.found(PartKind::Store, name, *system, at, map))
    }

    /// The part a target is, made when it is there by its use alone. `Ok(None)` past the limit.
    pub(super) fn part_of(
        &self,
        target: Target,
        at: &CodeSpot,
        map: &mut Builder,
    ) -> Result<Option<(PartId, bool)>, Miss> {
        let service = self.sources.services.of(&at.path);
        match target {
            Target::Part(id, sure) => {
                map.seen(&id, service);
                Ok(Some((id, sure)))
            }
            Target::Company(name) => {
                map.call_of(name, at);
                Ok(outside::part(name, at.clone(), service, map).map(|id| (id, true)))
            }
            Target::Host(name) => {
                map.call_of(&name, at);
                Ok(outside::part(&name, at.clone(), service, map).map(|id| (id, true)))
            }
            Target::Missing(miss) => Err(miss),
        }
    }

    /// The known part of this name, or one that is only known by its use.
    fn found(
        &self,
        kind: PartKind,
        name: &str,
        system: Option<&str>,
        at: &CodeSpot,
        map: &mut Builder,
    ) -> Target {
        if let Some(target) = self.pick(&kind, name, system, at, map) {
            return target;
        }
        let part = map.part(Found {
            kind: kind.clone(),
            name,
            home: "",
            system,
            apart: system,
            at: at.clone(),
            made: false,
            told_apart: None,
            seen_in: self.sources.services.of(&at.path),
        });
        part.map_or_else(
            || {
                Target::Missing(Miss {
                    reason: NotDeterminedReason::LimitReached,
                    kind: Some(kind),
                    subject: None,
                })
            },
            |id| Target::Part(id, true),
        )
    }

    /// The part of this name, which some code has to make.
    fn known(
        &self,
        kind: PartKind,
        name: &str,
        system: Option<&str>,
        at: &CodeSpot,
        map: &Builder,
    ) -> Target {
        self.pick(&kind, name, system, at, map)
            .unwrap_or_else(|| missing(kind, name))
    }

    /// The one part of this name: the one of the same package before the ones of others.
    fn pick(
        &self,
        kind: &PartKind,
        name: &str,
        system: Option<&str>,
        at: &CodeSpot,
        map: &Builder,
    ) -> Option<Target> {
        let folder = self.sources.services.folder_of(&at.path);
        let fits = map.of_name(kind, name, folder, |part| same_system(part, system));
        Some(match fits.as_slice() {
            [] => return None,
            [only] => Target::Part(only.clone(), true),
            _ => Target::Missing(Miss {
                reason: NotDeterminedReason::MoreThanOneFits,
                kind: Some(kind.clone()),
                subject: Some(name.to_string()),
            }),
        })
    }
}

/// Whether a use of one system can mean a part of the other. What is not shown fits all.
fn same_system(part: Option<&str>, used: Option<&str>) -> bool {
    // Supabase is a Postgres, and a library for Postgres reads its tables too.
    let family = |s: &str| if s == "Supabase" { "Postgres" } else { s }.to_string();
    match (part, used) {
        (Some(part), Some(used)) => family(part) == family(used),
        _ => true,
    }
}

fn missing(kind: PartKind, name: &str) -> Target {
    Target::Missing(Miss {
        reason: NotDeterminedReason::NoCodeForTarget,
        kind: Some(kind),
        subject: Some(name.to_string()),
    })
}
