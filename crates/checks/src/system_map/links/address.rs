//! Where a call of the app goes: to an address a server of the app answers, or to another company.

use std::collections::BTreeSet;

use camerata_api_types::system_map::{NotDeterminedReason, PartKind};

use super::routes::{Answer, Routes};
use super::{Miss, Target};
use crate::client_server::address::{Address, Base, NotShown, Segment};
use crate::client_server::app::AppCall;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::{OpenReason, Service};
use crate::system_map::outside;
use crate::system_map::requests::is_near;

/// One server of the repository with its addresses.
pub(super) struct Server {
    pub folder: String,
    pub routes: Routes,
    pub ports: BTreeSet<u16>,
    /// Where it may answer more than the map lists.
    pub open: Vec<Pattern>,
    /// Whether it hands some requests on to another server.
    pub rewrites: bool,
}

impl Server {
    pub(super) fn new(service: &Service, routes: Routes) -> Self {
        let rewritten = service.opens.iter().any(|o| o.why == OpenReason::Rewrites);
        Server {
            folder: service.folder.clone(),
            routes,
            ports: service.ports.clone(),
            open: service.opens.iter().map(|o| o.below.clone()).collect(),
            rewrites: rewritten || !service.rewrites.is_empty(),
        }
    }

    /// An app that answers no address of its own.
    pub(super) fn with_no_address(folder: &str) -> Self {
        Server {
            folder: folder.to_string(),
            routes: Routes::default(),
            ports: BTreeSet::new(),
            open: Vec::new(),
            rewrites: false,
        }
    }

    fn is_open_at(&self, path: &[Segment]) -> bool {
        self.open.iter().any(|below| {
            let fits = |(i, part): (usize, &Part)| match (part, path.get(i)) {
                (Part::Many | Part::ManyOrNone | Part::Optional, _) => true,
                (Part::Text(text), Some(Segment::Text(own))) => text == own,
                (_, Some(_)) => true,
                (_, None) => false,
            };
            below.0.iter().enumerate().all(fits)
        })
    }
}

/// The company behind a host, by its name when it is in the table. A host of the app's own network
/// (`http://api:8000`) is a server of the app, and no file says which one.
pub(super) fn behind(host: &str) -> Target {
    if is_near(host) {
        return Target::Missing(Miss {
            reason: NotDeterminedReason::NoCodeForTarget,
            kind: Some(PartKind::Endpoint),
            subject: outside::host_name(host),
        });
    }
    match outside::by_host(host) {
        Some(company) => Target::Company(company),
        None => outside::host_name(host).map_or_else(at_run_time, Target::Host),
    }
}

pub(super) struct Servers {
    pub list: Vec<Server>,
    /// Whether the repository holds a server that is not read at all.
    pub others: bool,
}

impl Servers {
    /// Every end of a call from a file of the package in `folder`.
    pub(super) fn targets(&self, call: &AppCall, folder: &str) -> Vec<Target> {
        let mut out: Vec<Target> = Vec::new();
        for address in &call.addresses {
            let own = self.list.iter().position(|s| s.folder == folder);
            let methods: Vec<Option<&str>> = match &call.methods {
                Some(names) => names.iter().map(|m| Some(m.as_str())).collect(),
                None => vec![None],
            };
            for method in methods {
                let target = self.target(address, method, own);
                if !out.contains(&target) {
                    out.push(target);
                }
            }
        }
        if out.is_empty() {
            out.push(at_run_time());
        }
        out
    }

    /// Where a schedule goes that calls `path` of the app in `folder`.
    pub(super) fn scheduled(&self, path: &str, folder: &str) -> Target {
        let own = self.list.iter().position(|s| s.folder == folder);
        let address = Address {
            base: Base::SameOrigin,
            path: path_segments(path),
            trailing_slash: false,
            query: crate::client_server::fields::Fields::none(),
        };
        self.target(&address, Some("GET"), own)
    }

    /// Whether some server answers the path `start` begins with, by any method.
    pub(super) fn knows(&self, start: &str) -> bool {
        let path = path_segments(start);
        self.list
            .iter()
            .any(|s| s.routes.answer(&path, None) != Answer::None)
    }

    fn target(&self, address: &Address, method: Option<&str>, own: Option<usize>) -> Target {
        let all = || (0..self.list.len()).collect::<Vec<_>>();
        let shown = address.shown_path();
        let named = method.map_or_else(|| shown.clone(), |m| format!("{m} {shown}"));
        match &address.base {
            Base::NotShown(NotShown::RunTime | NotShown::Changed | NotShown::Undecodable) => {
                at_run_time()
            }
            Base::Host(host) => behind(host),
            Base::SupabaseFunction => missing(
                NotDeterminedReason::FrameworkNotRead,
                format!("Supabase function {shown}"),
            ),
            Base::SameOrigin => {
                if let Some(own) = own {
                    let found = self.among(&[own], address, method, &named, true);
                    let hands_on = self.list[own].rewrites;
                    if found.is_some() || !hands_on {
                        return found.unwrap_or_else(|| self.nobody(&[own], address, named, false));
                    }
                }
                self.among(&all(), address, method, &named, false)
                    .unwrap_or_else(|| self.nobody(&all(), address, named, true))
            }
            Base::Local { port, .. } => {
                let by_port: Vec<usize> = all()
                    .into_iter()
                    .filter(|i| port.is_some_and(|p| self.list[*i].ports.contains(&p)))
                    .collect();
                let asked = if by_port.is_empty() { all() } else { by_port };
                self.among(&asked, address, method, &named, false)
                    .unwrap_or_else(|| self.nobody(&asked, address, named, true))
            }
            Base::Setting(setting) => self
                .among(&all(), address, method, &named, false)
                .unwrap_or_else(|| {
                    missing(
                        NotDeterminedReason::BaseAddressNotShown,
                        format!("{setting} {shown}"),
                    )
                }),
        }
    }

    /// The part among the servers `asked` that answers, or what is not shown about it. `None`
    /// when none of them knows the address.
    fn among(
        &self,
        asked: &[usize],
        address: &Address,
        method: Option<&str>,
        named: &str,
        sure: bool,
    ) -> Option<Target> {
        let answers: Vec<Answer> = asked
            .iter()
            .map(|i| self.list[*i].routes.answer(&address.path, method))
            .filter(|a| *a != Answer::None)
            .collect();
        let reason = match answers.as_slice() {
            [] => return None,
            [Answer::Part(id)] => return Some(Target::Part(id.clone(), sure)),
            [Answer::MethodNotShown] => NotDeterminedReason::ActionNotShown,
            [Answer::MayBe] => NotDeterminedReason::AddressBuiltAtRunTime,
            _ => NotDeterminedReason::MoreThanOneFits,
        };
        Some(missing(reason, named.to_string()))
    }

    /// No address of the map fits. That is only said of the app when all of the server is read.
    /// `any` is whether a server that is not read may be the one that is called.
    fn nobody(&self, asked: &[usize], address: &Address, named: String, any: bool) -> Target {
        let open = asked
            .iter()
            .any(|i| self.list[*i].is_open_at(&address.path));
        let reason = if open || (any && self.others) {
            NotDeterminedReason::FrameworkNotRead
        } else {
            NotDeterminedReason::NoCodeForTarget
        };
        missing(reason, named)
    }
}

fn missing(reason: NotDeterminedReason, subject: String) -> Target {
    Target::Missing(Miss {
        reason,
        kind: Some(PartKind::Endpoint),
        subject: Some(subject),
    })
}

fn at_run_time() -> Target {
    Target::Missing(Miss {
        reason: NotDeterminedReason::AddressBuiltAtRunTime,
        kind: Some(PartKind::Endpoint),
        subject: None,
    })
}

fn path_segments(path: &str) -> Vec<Segment> {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| Segment::Text(s.to_string()))
        .collect()
}
