//! Which server an address goes to, and what shows it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::fit::Tree;
use super::groups::{self, with_prefix, Key, Proven};
use super::proxies::{self, Proxies};
use super::rewrites::{self, Hosts};
use super::{Proof, Reason};
use crate::client_server::address::{Address, Base, NotShown, Segment};
use crate::client_server::app::AppCall;
use crate::client_server::server::packages::Packages;
use crate::client_server::server::{Framework, ServerSide, Service};
use crate::client_server::syntax::Program;

/// Where a call goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Goes {
    /// To the service at this place of the list, with the path it gets.
    To {
        service: usize,
        path: Vec<Segment>,
        proof: Proof,
    },
    Outside,
    /// The base is not proven yet: other calls on it may prove it.
    Base(Key),
    Unknown(Reason),
}

/// Everything about a repository that shows where a call goes.
pub(super) struct Map<'a> {
    pub(super) servers: &'a ServerSide,
    pub(super) trees: Vec<Tree>,
    pub(super) packages: Packages,
    proxies: Proxies,
    pub(super) hosts: Hosts,
    has_front: bool,
    proven: HashMap<Key, Proven>,
}

impl<'a> Map<'a> {
    pub(super) fn new(
        program: &Program<'_>,
        files: &[(String, String)],
        servers: &'a ServerSide,
        calls: &[AppCall],
        steps: &mut u64,
    ) -> Self {
        let packages = Packages::read(files);
        let trees = servers
            .services
            .iter()
            .map(|s| Tree::new(&s.routes, ignores_case(s)))
            .collect();
        let mut map = Map {
            servers,
            trees,
            proxies: Proxies::read(program, &packages),
            hosts: Hosts::read(files),
            has_front: rewrites::has_front(files),
            packages,
            proven: HashMap::new(),
        };
        let mut on_base: BTreeMap<Key, BTreeSet<Vec<Segment>>> = BTreeMap::new();
        for call in calls {
            for address in &call.addresses {
                if let Goes::Base(key) = map.goes(address, &call.place.file) {
                    on_base.entry(key).or_default().insert(address.path.clone());
                }
            }
        }
        map.proven = groups::prove(&on_base, &servers.services, &map.trees, steps);
        map
    }

    /// Where the address goes. A base that other calls prove leads to its server.
    pub(super) fn follow(&self, address: &Address, file: &str) -> Goes {
        match self.goes(address, file) {
            Goes::Base(key) => match self.proven.get(&key) {
                Some(proven) => Goes::To {
                    service: proven.service,
                    path: with_prefix(&proven.prefix, &address.path),
                    proof: Proof::MatchesProve {
                        others: proven.fitting,
                    },
                },
                None => Goes::Base(key),
            },
            goes => goes,
        }
    }

    fn goes(&self, address: &Address, file: &str) -> Goes {
        let folder = self.packages.folder_of(file);
        let key = |base: String| {
            Goes::Base(Key {
                folder: folder.to_string(),
                base,
            })
        };
        if let Some(function) = function_path(address) {
            return self.function(function);
        }
        match &address.base {
            Base::NotShown(NotShown::RunTime) => Goes::Unknown(Reason::AddressAtRunTime),
            Base::NotShown(NotShown::Changed) => Goes::Unknown(Reason::AddressChanged),
            Base::NotShown(NotShown::Undecodable) => Goes::Unknown(Reason::Undecodable),
            Base::SupabaseFunction => self.function(&address.path),
            Base::Host(_) => Goes::Outside,
            Base::Setting(name) if is_of_one_object(name) => Goes::Unknown(Reason::BaseNotProven),
            Base::Setting(name) => key(format!("setting {name}")),
            Base::Local { port, .. } => match self.on_this_machine(*port) {
                Some(service) => Goes::To {
                    service,
                    path: address.path.clone(),
                    proof: Proof::LocalBase,
                },
                None => key(format!("local {port:?}")),
            },
            Base::SameOrigin => self.same_origin(&address.path, folder, key),
        }
    }

    fn same_origin(&self, path: &[Segment], folder: &str, key: impl Fn(String) -> Goes) -> Goes {
        let origin = || key("origin".to_string());
        if self.has_front {
            return origin();
        }
        let to = |service| Goes::To {
            service,
            path: path.to_vec(),
            proof: Proof::SameOrigin,
        };
        let is_next = |s: &Service| s.frameworks.contains(&Framework::NextJs);
        let own = |folder: &str| {
            let services = &self.servers.services;
            services
                .iter()
                .position(|s| s.folder == folder && is_next(s))
        };
        if let Some(service) = own(folder) {
            return to(service);
        }
        match self.proxies.sends(folder, path) {
            proxies::Sent::To(address) => return self.by_proxy(address),
            proxies::Sent::NotShown => return origin(),
            proxies::Sent::Not => {}
        }
        match self.hosts.sends(folder, path) {
            Some(rewrites::Sent::Outside) => return Goes::Outside,
            // A page that answers for every other address says nothing about a server.
            Some(_) => return origin(),
            None => {}
        }
        // Code that several apps share runs in each of them.
        let name = self
            .packages
            .all()
            .iter()
            .find(|p| p.folder == folder)
            .map_or("", |p| p.name.as_str());
        let mut users = self
            .packages
            .all()
            .iter()
            .filter(|p| !name.is_empty() && p.uses.contains(name))
            .filter_map(|p| own(&p.folder));
        match (users.next(), users.next()) {
            (Some(service), None) => to(service),
            (Some(_), Some(_)) => Goes::Unknown(Reason::WhichServer),
            _ => origin(),
        }
    }

    fn by_proxy(&self, address: Address) -> Goes {
        let service = match &address.base {
            Base::Local { port, .. } => self.on_this_machine(*port),
            Base::Setting(_) => self.only_server(),
            Base::Host(_) => return Goes::Outside,
            _ => None,
        };
        match service {
            Some(service) => Goes::To {
                service,
                path: address.path,
                proof: Proof::DevProxy,
            },
            None => Goes::Unknown(self.no_server(Reason::WhichServer)),
        }
    }

    /// The server on a port, or the only one of the repository.
    fn on_this_machine(&self, port: Option<u16>) -> Option<usize> {
        let services = &self.servers.services;
        if let Some(port) = port {
            let mut on_port = (0..services.len()).filter(|i| services[*i].ports.contains(&port));
            match (on_port.next(), on_port.next()) {
                (Some(only), None) => return Some(only),
                (Some(_), Some(_)) => return None,
                _ => {}
            }
        }
        let only = self.only_server()?;
        // A server that names another port is not the one on this port.
        (port.is_none() || services[only].ports.is_empty()).then_some(only)
    }

    fn only_server(&self) -> Option<usize> {
        let services = &self.servers.services;
        (services.len() == 1 && self.servers.others.is_empty()).then_some(0)
    }

    fn function(&self, path: &[Segment]) -> Goes {
        let services = &self.servers.services;
        let mut found =
            (0..services.len()).filter(|i| services[*i].frameworks.contains(&Framework::Supabase));
        match (found.next(), found.next()) {
            (Some(service), None) => Goes::To {
                service,
                path: path.to_vec(),
                proof: Proof::Functions { others: 0 },
            },
            (Some(_), Some(_)) => Goes::Unknown(Reason::WhichServer),
            _ => Goes::Unknown(Reason::NoServer),
        }
    }

    /// `why`, unless there is no server at all that could be the one.
    pub(super) fn no_server(&self, why: Reason) -> Reason {
        match self.servers.others.first() {
            Some(other) => Reason::OtherServer(other.name),
            None if self.servers.services.is_empty() => Reason::NoServer,
            None => why,
        }
    }
}

/// `src/api.ts:this.base` and a name that is given another value may differ from one use to the
/// next, so calls on it do not prove each other.
fn is_of_one_object(name: &str) -> bool {
    name.split_once(':').is_some_and(|(file, _)| {
        let ending = file.rsplit('.').next().unwrap_or(file);
        matches!(
            ending,
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts"
        )
    })
}

/// The path of `<project>/functions/v1/<name>`, whatever the project's address is.
fn function_path(address: &Address) -> Option<&[Segment]> {
    let is_project = match &address.base {
        Base::Host(host) => host.ends_with(".supabase.co"),
        Base::Setting(_) | Base::Local { .. } => true,
        _ => false,
    };
    match address.path.as_slice() {
        [Segment::Text(a), Segment::Text(b), rest @ ..]
            if is_project && a == "functions" && b == "v1" =>
        {
            Some(rest)
        }
        _ => None,
    }
}

/// Express, and Nest on it, take `/Orders` for `/orders`.
fn ignores_case(service: &Service) -> bool {
    let known = [Framework::Express, Framework::Nest];
    known.iter().any(|f| service.frameworks.contains(f))
}
