//! How the parts connect: what the code of each screen, address and job calls, reads, writes and
//! sends.
//!
//! 1. The program, the calls of the app and the addresses of its servers come from the reader of
//!    #1640 ([`crate::client_server`]). There is no second one here.
//! 2. One pass over each file lists what its code uses and which other code it goes on to
//!    ([`scan`], [`stores`], [`tasks`]).
//! 3. Each use is resolved to a part, or to what the code does not show about it ([`Resolver`]).
//! 4. From each part the walk follows its code and links it to every use it reaches ([`walk`]).
//!
//! **Nothing is silent.** A use with no part behind it is a gap with its reason, and one that no
//! part reaches is a gap that names the part it uses.

mod address;
mod code;
mod entries;
mod requests;
mod resolve;
mod routes;
mod scan;
mod stores;
mod tasks;
mod walk;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use camerata_api_types::system_map::{
    Certainty, CodeSpot, LinkKind, NotDeterminedReason, PartId, PartKind,
};

use self::address::{Server, Servers};
use self::code::Code;
pub(super) use self::code::HOLE;
use self::entries::{code_of, whole_file, Entries};
use self::resolve::Resolver;
use self::routes::{Answers, Routes};
use self::scan::{FileUses, Known, Use, What};
use self::walk::{UseId, Walk};
use super::build::{Builder, Does, Found, Gap};
use super::databases::Databases;
use super::outside;
use super::screens::Screen;
use super::services::Services;
use super::sql_text;
use crate::client_server::app::{self, AppSide, Typed, WrittenAddress};
use crate::client_server::server::{self, Framework, Methods, ServerSide};
use crate::client_server::syntax::{in_parallel, FileId, Program, Unread, DAMAGED, TOO_MUCH};
use crate::dead_code_checker::exclusions::{has_generated_marker, is_generated_path};
use crate::extract::lang_for_path;
use crate::model_calls::skipped;

/// What one end of a use turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    /// A part, and whether the code names it at the place.
    Part(PartId, bool),
    Company(&'static str),
    /// A company that is not in the table, by its host.
    Host(String),
    Missing(Miss),
}

/// What the code does not show about one end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Miss {
    pub reason: NotDeterminedReason,
    pub kind: Option<PartKind>,
    pub subject: Option<String>,
}

/// What the readers of the parts found that the connections start from.
pub(super) struct Sources<'f> {
    pub files: &'f [(String, String)],
    /// Files of the repository that are not in `files`.
    pub left_out: &'f [String],
    pub services: &'f Services,
    pub databases: &'f Databases<'f>,
    pub screens: Vec<Screen>,
    /// The table of each model of a Prisma schema, by the name the client has for it.
    pub models: BTreeMap<String, String>,
    /// [`super::limits::MAX_WALK_STEPS`], smaller in a test.
    pub walk_steps: u64,
}

pub(super) fn read(sources: &Sources<'_>, map: &mut Builder) {
    let (program, mut unread) = Program::read(sources.files, |path| !skipped(path));
    map.work.add_steps(program.work.total());
    say_unread(&unread, sources, map);
    // The place of a file can be its address, so one that is left out may still be a part.
    let code = |path: &&String| lang_for_path(path).is_some() && !skipped(path);
    let left_out = sources.left_out.iter().filter(code);
    unread.extend(left_out.map(|path| (path.clone(), DAMAGED)));
    let app = app_side(&program, sources.files);
    let server = server::read(&program, sources.files, &unread, skipped);
    let mut entries = Entries::default();
    let servers = endpoints(&program, &server, sources, &mut entries, map);
    for screen in &sources.screens {
        entries.add(&screen.part, whole_file(&program, &screen.path, true));
        for frame in &screen.frames {
            entries.add(&screen.part, whole_file(&program, frame, false));
        }
    }
    let files = scanned(&program, &app, sources, map);
    let definitions = definitions(&program, &files, sources, map);
    jobs(&program, &files, sources, &mut entries, map);
    let resolver = Resolver {
        program: &program,
        app: &app,
        servers: &servers,
        sources,
        definitions,
    };
    let targets = resolver.all(&files, map);
    schedules(&program, &resolver, &mut entries, map);
    connect(&program, &files, &targets, &entries, sources, map);
    let app = Written {
        registered: registered(&server),
        app: &app,
        sources: sources
            .files
            .iter()
            .map(|(path, source)| (path.as_str(), source.as_str()))
            .collect(),
    };
    rest(&app, &servers, &files, sources, map);
}

/// The lines that register addresses, by file: a text there is an address of the server itself.
fn registered(side: &ServerSide) -> BTreeMap<&str, Vec<(u32, u32)>> {
    let mut out: BTreeMap<&str, Vec<(u32, u32)>> = BTreeMap::new();
    for route in side.services.iter().flat_map(|s| &s.routes) {
        let lines = (route.place.line, route.place.end_line);
        out.entry(&route.place.file).or_default().push(lines);
    }
    out
}

/// Files whose code is not in the program, or not all of it. One that is nested too deeply is
/// counted with the languages already.
fn say_unread(unread: &Unread, sources: &Sources<'_>, map: &mut Builder) {
    for (path, why) in unread {
        let reason = match *why {
            DAMAGED => NotDeterminedReason::FileNotRead,
            TOO_MUCH => NotDeterminedReason::LimitReached,
            _ => continue,
        };
        map.gap(Gap {
            service: sources.services.of(path),
            link_kind: Some(LinkKind::Calls),
            at: Some(CodeSpot::new(path, 1)),
            ..Gap::new(reason)
        });
    }
}

fn app_side(program: &Program<'_>, files: &[(String, String)]) -> AppSide {
    let generated: BTreeSet<&str> = files
        .iter()
        .filter(|(path, source)| is_generated_path(path) || has_generated_marker(source))
        .map(|(path, _)| path.as_str())
        .collect();
    app::read(program, |file| !generated.contains(program.path(file)))
}

/// The addresses of every server as parts, with the code that answers each.
fn endpoints(
    program: &Program<'_>,
    side: &ServerSide,
    sources: &Sources<'_>,
    entries: &mut Entries,
    map: &mut Builder,
) -> Servers {
    let not_read = |name: &str, path: &str, line: u32, reason| Gap {
        service: sources.services.of(path),
        part_kind: Some(PartKind::Endpoint),
        subject: Some(name.to_string().into()),
        at: Some(CodeSpot::new(path, line)),
        ..Gap::new(reason)
    };
    let mut list = Vec::new();
    for service in &side.services {
        let mut routes = Routes::default();
        let frameworks: Vec<Framework> = service.frameworks.iter().copied().collect();
        for route in &service.routes {
            let shown = route.pattern.shown();
            let named: Vec<(String, Answers, Option<&str>)> = match &route.methods {
                Methods::Of(names) => names
                    .iter()
                    // Every address that answers GET answers HEAD.
                    .filter(|m| *m != "HEAD" || !names.contains("GET"))
                    .map(|m| (format!("{m} {shown}"), Answers::One(m.clone()), Some(&**m)))
                    .collect(),
                Methods::Any => vec![(format!("ANY {shown}"), Answers::Every, None)],
                Methods::NotShown => vec![(shown.clone(), Answers::NotShown, None)],
            };
            let path = route.place.file.as_str();
            for (name, answers, method) in named {
                let part = map.part(Found {
                    kind: PartKind::Endpoint,
                    name: &name,
                    home: sources.services.folder_of(path),
                    system: None,
                    apart: None,
                    at: CodeSpot::new(path, route.place.line.max(1)),
                    made: true,
                    told_apart: None,
                    seen_in: sources.services.of(path),
                });
                let Some(part) = part else { continue };
                routes.add(&route.pattern, part.clone(), answers);
                entries.add(&part, entries::handler(program, route, &frameworks, method));
            }
            if route.methods == Methods::NotShown {
                let line = route.place.line.max(1);
                map.gap(not_read(
                    &shown,
                    path,
                    line,
                    NotDeterminedReason::ActionNotShown,
                ));
            }
        }
        for open in &service.opens {
            let name = frameworks.iter().map(|f| f.name()).collect::<Vec<_>>();
            let manifest = format!("{}/package.json", service.folder);
            let manifest = manifest.trim_start_matches('/');
            let (path, line) = match &open.place {
                Some(place) => (place.file.as_str(), place.line.max(1)),
                None => (manifest, 1),
            };
            let reason = NotDeterminedReason::FrameworkNotRead;
            map.gap(not_read(&name.join(" and "), path, line, reason));
        }
        if service.over_limit > 0 {
            map.gap(Gap {
                count: count(service.over_limit),
                part_kind: Some(PartKind::Endpoint),
                ..Gap::new(NotDeterminedReason::LimitReached)
            });
        }
        list.push(Server::new(service, routes));
    }
    // The reader lists no Next.js app without an address. A call to itself still ends there.
    for manifest in sources.services.manifests().filter(|m| m.has("next")) {
        let folder = manifest.path.rsplit_once('/').map_or("", |(f, _)| f);
        if !list.iter().any(|s| s.folder == folder) {
            list.push(Server::with_no_address(folder));
        }
    }
    let of_package = |name: &str, map: &Builder| map.names_framework(name, &PartKind::Endpoint);
    for other in side
        .others
        .iter()
        .filter(|o| !of_package(o.name, map))
        .collect::<Vec<_>>()
    {
        let reason = NotDeterminedReason::FrameworkNotRead;
        map.gap(not_read(other.name, &other.file, 1, reason));
    }
    // A package that names a server whose code was not found where the reader looks.
    let read: BTreeSet<(&str, &str)> = side
        .services
        .iter()
        .flat_map(|s| s.frameworks.iter().map(|f| (s.folder.as_str(), f.name())))
        .collect();
    let said: BTreeSet<&str> = side.others.iter().map(|o| o.name).collect();
    super::screens::servers_not_read(sources.services, map, |folder, name| {
        read.contains(&(folder, name)) || said.iter().any(|s| s.eq_ignore_ascii_case(name))
    });
    Servers {
        list,
        others: !side.others.is_empty(),
    }
}

/// The uses of every file, the SQL that reaches a function that runs it included.
fn scanned(
    program: &Program<'_>,
    app: &AppSide,
    sources: &Sources<'_>,
    map: &mut Builder,
) -> BTreeMap<FileId, FileUses> {
    let code = Code { program };
    let mut calls: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, call) in app.calls.iter().enumerate() {
        calls.entry(call.at).or_default().push(i);
    }
    let has_supabase = sources
        .services
        .manifests()
        .any(|m| m.depends_on.keys().any(|k| k.starts_with("@supabase/")));
    let known = Known {
        code,
        calls,
        has_supabase,
        models: sources.models.keys().cloned().collect(),
    };
    let ids: Vec<FileId> = program.files().map(|(id, _)| id).collect();
    let found = in_parallel(&ids, |id| scan::file(&known, *id));
    let mut files: BTreeMap<FileId, FileUses> = ids.into_iter().zip(found).collect();
    // `query(text)` runs the text of the one who calls it.
    let mut runs: HashMap<_, BTreeSet<usize>> = HashMap::new();
    for (function, index) in files.values().flat_map(|f| &f.runs_sql) {
        runs.entry(*function).or_default().insert(*index);
    }
    for (id, file) in &mut files {
        map.work.add(file.uses.len() + file.next.len() + 1);
        let mut more = Vec::new();
        for (node, to) in &file.next {
            for index in runs.get(to).into_iter().flatten() {
                let at = crate::client_server::syntax::At {
                    file: *id,
                    node: *node,
                };
                if code.kind(at) == "call_expression" {
                    for tables in stores::handed(code, at, *index) {
                        more.extend(scan::uses_of_sql(*node, tables, None));
                    }
                }
            }
        }
        file.uses.extend(more);
        file.uses.sort_by_key(|u| u.node);
    }
    files
}

/// The tables the code itself defines, by the name they have there.
fn definitions(
    program: &Program<'_>,
    files: &BTreeMap<FileId, FileUses>,
    sources: &Sources<'_>,
    map: &mut Builder,
) -> BTreeMap<String, Vec<PartId>> {
    let mut out: BTreeMap<String, Vec<PartId>> = BTreeMap::new();
    for (id, file) in files {
        let path = program.path(*id);
        for definition in &file.definitions {
            let database = sources.databases.of(path, definition.system);
            let line = program
                .module(*id)
                .map_or(1, |m| m.tree.line(definition.node).max(1));
            let part = map.part(Found {
                kind: PartKind::Store,
                name: &definition.table,
                home: &database.folder,
                system: database.system,
                apart: database.apart,
                at: CodeSpot::new(path, line),
                made: true,
                told_apart: None,
                seen_in: database.service,
            });
            if let (Some(name), Some(part)) = (&definition.name, part) {
                let of_name = out.entry(name.clone()).or_default();
                if !of_name.contains(&part) {
                    of_name.push(part);
                }
            }
        }
    }
    out
}

/// The jobs the code registers.
fn jobs(
    program: &Program<'_>,
    files: &BTreeMap<FileId, FileUses>,
    sources: &Sources<'_>,
    entries: &mut Entries,
    map: &mut Builder,
) {
    for (id, file) in files {
        let path = program.path(*id);
        for task in &file.tasks {
            let line = program
                .module(*id)
                .map_or(1, |m| m.tree.line(task.call).max(1));
            let at = CodeSpot::new(path, line);
            let Some(name) = &task.name else {
                map.gap(Gap {
                    service: sources.services.of(path),
                    part_kind: Some(PartKind::Job),
                    subject: Some(task.system.into()),
                    at: Some(at),
                    ..Gap::new(NotDeterminedReason::NameBuiltAtRunTime)
                });
                continue;
            };
            let part = map.part(Found {
                kind: PartKind::Job,
                name,
                home: sources.services.folder_of(path),
                system: Some(task.system),
                apart: Some(task.system),
                at,
                made: true,
                told_apart: task.by_file.then_some(path),
                seen_in: sources.services.of(path),
            });
            if let Some(part) = part {
                let at = crate::client_server::syntax::At {
                    file: *id,
                    node: task.call,
                };
                entries.add(&part, [walk::Root { at, own: true }]);
            }
        }
    }
}

/// What the schedules of settings files and migrations run.
fn schedules(
    program: &Program<'_>,
    resolver: &Resolver<'_, '_>,
    entries: &mut Entries,
    map: &mut Builder,
) {
    for one in std::mem::take(&mut map.schedules) {
        let service = resolver.sources.services.of(&one.at.path);
        let not_shown = |map: &mut Builder| {
            map.gap(Gap {
                service: service.clone(),
                link_kind: Some(LinkKind::Calls),
                part: Some(one.job.clone()),
                at: Some(one.at.clone()),
                ..Gap::new(NotDeterminedReason::ActionNotShown)
            });
        };
        let uses: Vec<(LinkKind, Target)> = match &one.does {
            Does::Address(path) => {
                let folder = resolver.folder_of(&one.at.path);
                let target = resolver.servers.scheduled(path, folder);
                vec![(LinkKind::Calls, target)]
            }
            Does::Sql(text) => {
                let tables = sql_text::tables(text);
                let database = resolver.sources.databases.of(&one.at.path, None);
                let of = |link: LinkKind, names: BTreeSet<String>| {
                    names.into_iter().map(move |n| (link.clone(), n))
                };
                let named = of(LinkKind::Reads, tables.reads)
                    .chain(of(LinkKind::Writes, tables.writes))
                    .collect::<Vec<_>>();
                if named.is_empty() || tables.open {
                    not_shown(map);
                }
                named
                    .into_iter()
                    .filter_map(|(link, name)| {
                        let store = What::Store {
                            system: database.system,
                            name,
                        };
                        Some((link, resolver.store(&store, &one.at, map)?))
                    })
                    .collect()
            }
            Does::Steps => {
                not_shown(map);
                continue;
            }
            Does::Worker(main) => {
                let root = main.as_deref().and_then(|path| {
                    let exported = program.exported(program.file_at(path)?, "default");
                    let worker = program.member_of(exported, "scheduled");
                    code_of(program, worker)
                });
                match root {
                    Some(at) => entries.add(&one.job, [walk::Root { at, own: false }]),
                    None => not_shown(map),
                }
                continue;
            }
        };
        for (link, target) in uses {
            let end = match resolver.part_of(target, &one.at, map) {
                Ok(end) => end,
                Err(miss) => {
                    map.gap(Gap {
                        service: service.clone(),
                        link_kind: Some(link),
                        part: Some(one.job.clone()),
                        at: Some(one.at.clone()),
                        ..Gap::of(miss)
                    });
                    continue;
                }
            };
            if let Some((part, _)) = end {
                map.link(&one.job, &part, link, one.at.clone(), Certainty::Exact);
            }
        }
    }
}

/// Who reached a use.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reached {
    Nobody,
    One(PartId),
    Several,
}

/// Walk from every part and link it to what it reaches. What nobody reaches is said.
fn connect(
    program: &Program<'_>,
    files: &BTreeMap<FileId, FileUses>,
    targets: &HashMap<UseId, Vec<resolve::End>>,
    entries: &Entries,
    sources: &Sources<'_>,
    map: &mut Builder,
) {
    let mut walk = Walk {
        program,
        files,
        steps: 0,
        limit: sources.walk_steps,
    };
    let place = |(id, i): UseId, one: &Use| {
        let line = program.module(id).map_or(1, |m| m.tree.line(one.node));
        debug_assert!(files.get(&id).is_some_and(|f| i < f.uses.len()));
        CodeSpot::new(program.path(id), line.max(1))
    };
    let mut followed = true;
    let mut reached: HashMap<UseId, Reached> = HashMap::new();
    for (part, roots) in &entries.0 {
        let (found, whole) = walk.from(roots);
        if !whole {
            followed = false;
            map.gap(Gap {
                link_kind: Some(LinkKind::Calls),
                part: Some(part.clone()),
                ..Gap::new(NotDeterminedReason::LimitReached)
            });
        }
        for (id, own) in found {
            let by = reached.entry(id).or_insert(Reached::Nobody);
            *by = match by {
                Reached::Nobody => Reached::One(part.clone()),
                Reached::One(one) if one == part => continue,
                _ => Reached::Several,
            };
            let one = &files[&id.0].uses[id.1];
            for end in targets.get(&id).into_iter().flatten() {
                if let (Ok((to, sure)), Some(link)) = (end, &one.link) {
                    let certainty = if own && one.sure && *sure {
                        Certainty::Exact
                    } else {
                        Certainty::Derived
                    };
                    map.link(part, to, link.clone(), place(id, one), certainty);
                }
            }
        }
    }
    map.work.add_steps(walk.steps);
    for (id, file) in files {
        for (i, one) in file.uses.iter().enumerate() {
            let use_id = (*id, i);
            let by = reached.get(&use_id).unwrap_or(&Reached::Nobody);
            for end in targets.get(&use_id).into_iter().flatten() {
                let at = place(use_id, one);
                let service = sources.services.of(&at.path);
                let gap = match end {
                    Err(miss) => Gap {
                        part: match by {
                            Reached::One(part) => Some(part.clone()),
                            _ => None,
                        },
                        ..Gap::of(miss.clone())
                    },
                    Ok((part, _)) if one.link.is_none() => Gap {
                        part_kind: map.kind_of(part),
                        subject: map.name_of(part).map(Into::into),
                        part: Some(part.clone()),
                        ..Gap::new(NotDeterminedReason::ActionNotShown)
                    },
                    // Past the limit nobody knows who else would have come here.
                    Ok((part, _)) if *by == Reached::Nobody && followed => Gap {
                        part_kind: map.kind_of(part),
                        part: Some(part.clone()),
                        ..Gap::new(NotDeterminedReason::CallerNotShown)
                    },
                    Ok(_) => continue,
                };
                map.gap(Gap {
                    service,
                    link_kind: one.link.clone(),
                    at: Some(at),
                    ..gap
                });
            }
        }
    }
}

/// The app side with the lines that register addresses.
struct Written<'a> {
    app: &'a AppSide,
    registered: BTreeMap<&'a str, Vec<(u32, u32)>>,
    /// The text of each file.
    sources: HashMap<&'a str, &'a str>,
}

impl Written<'_> {
    /// Whether `address` stands where the server is put together: `app.use("/orders", orders)`.
    fn is_registered(&self, address: &WrittenAddress) -> bool {
        let line = address.place.line;
        let file = address.place.file.as_str();
        let of_file = self.registered.get(file).into_iter().flatten();
        if of_file
            .clone()
            .any(|(start, end)| (*start..=*end).contains(&line))
        {
            return true;
        }
        let source = self.sources.get(file);
        let text = source.and_then(|s| s.lines().nth(line.saturating_sub(1) as usize));
        text.is_some_and(|text| {
            [".use(", ".route(", ".mount(", ".register(", ".basePath("]
                .iter()
                .any(|call| text.contains(call))
        })
    }
}

/// What is known to be missing beside the uses themselves.
fn rest(
    side: &Written<'_>,
    servers: &Servers,
    files: &BTreeMap<FileId, FileUses>,
    sources: &Sources<'_>,
    map: &mut Builder,
) {
    let app = side.app;
    let calls = |reason| Gap {
        link_kind: Some(LinkKind::Calls),
        ..Gap::new(reason)
    };
    if app.over_limit > 0 {
        map.gap(Gap {
            count: count(app.over_limit),
            ..calls(NotDeterminedReason::LimitReached)
        });
    }
    for (kind, times) in &app.typed {
        let name = match kind {
            // Its code is in the repository and the walk follows it.
            Typed::ServerAction => continue,
            Typed::Generated => "A client made from the server's description",
            Typed::Hono => "Hono client",
            Typed::Trpc => "tRPC",
        };
        map.gap(Gap {
            count: count(*times),
            part_kind: Some(PartKind::Endpoint),
            subject: Some(name.into()),
            ..calls(NotDeterminedReason::FrameworkNotRead)
        });
    }
    for written in &app.written {
        // A text such as `/logo.png` stands in many places and is no address of the server.
        let is_address = written.start.starts_with("/api/") || servers.knows(&written.start);
        if is_address && !side.is_registered(written) {
            let path = &written.place.file;
            map.gap(Gap {
                service: sources.services.of(path),
                part_kind: Some(PartKind::Endpoint),
                subject: Some(written.start.as_str().into()),
                at: Some(CodeSpot::new(path, written.place.line.max(1))),
                ..calls(NotDeterminedReason::ActionNotShown)
            });
        }
    }
    for (path, _) in sources.files {
        if path.ends_with(".py") && !skipped(path) {
            map.gap(Gap {
                service: sources.services.of(path),
                subject: Some("Python".into()),
                at: Some(CodeSpot::new(path, 1)),
                ..calls(NotDeterminedReason::LanguageNotRead)
            });
        }
    }
    // A library that is imported and whose use is not shown anywhere.
    let used: BTreeSet<&str> = files.values().flat_map(|f| &f.companies).copied().collect();
    for (name, at) in map.imported.clone() {
        if !used.contains(name) {
            let service = sources.services.of(&at.path);
            let part = outside::part(name, at.clone(), service.clone(), map);
            map.gap(Gap {
                service,
                part_kind: Some(PartKind::OutsideService),
                part,
                at: Some(at),
                ..calls(NotDeterminedReason::ActionNotShown)
            });
        }
    }
}

fn count(times: usize) -> u32 {
    u32::try_from(times).unwrap_or(u32::MAX)
}
