//! What a service of a compose file takes over from another part of it: `<<: *shop`, where
//! `x-shop: &shop` says what the program is built from, and `build: *build`.

use std::collections::BTreeMap;

use super::deployment::Service;

/// What a part says about the program.
#[derive(Clone, Default)]
struct Part<'t> {
    image: Option<&'t str>,
    context: Option<&'t str>,
    dockerfile: Option<&'t str>,
    target: Option<&'t str>,
    mounts: Vec<&'t str>,
    /// It says itself how it is built, so nothing of that is taken over.
    is_built_here: bool,
    /// It takes something over.
    takes: bool,
}

impl<'t> Part<'t> {
    /// Take what this part doesn't say itself.
    fn take(&mut self, other: &Part<'t>) {
        self.takes = true;
        self.image = self.image.or(other.image);
        if self.mounts.is_empty() {
            self.mounts.clone_from(&other.mounts);
        }
        if !self.is_built_here && self.context.is_none() {
            self.take_build(other);
        }
    }

    fn take_build(&mut self, other: &Part<'t>) {
        self.takes = true;
        self.context = other.context;
        self.dockerfile = other.dockerfile;
        self.target = other.target;
    }

    /// One line of the part. `keys` stand between the part and the line.
    fn read(&mut self, keys: &[&str], key: &str, value: &'t str, named: &Named<'t>) {
        let parts = || {
            let names = value.trim_matches(['[', ']']).split(',');
            names.filter_map(|name| named.get(name.trim().strip_prefix('*')?))
        };
        let plain = Some(value).filter(|v| !v.is_empty() && !v.contains(['$', '{', '*', '&']));
        match (keys, key) {
            ([], "<<") => parts().for_each(|part| self.take(part)),
            (["build"], "<<") => parts().for_each(|part| self.take_build(part)),
            ([], "image") => self.image = Some(value).filter(|v| !v.starts_with(['*', '&'])),
            ([], "build") => {
                self.is_built_here = true;
                (self.context, self.dockerfile, self.target) = (plain, None, None);
                parts().for_each(|part| self.take_build(part));
            }
            // A part that is a `build` of its own.
            ([] | ["build"], "context") => self.context = plain,
            ([] | ["build"], "dockerfile") => self.dockerfile = plain,
            ([] | ["build"], "target") => self.target = plain,
            _ => {}
        }
    }
}

type Named<'t> = BTreeMap<&'t str, Part<'t>>;

/// A part of the file that is being read.
struct Open<'t> {
    /// How many keys stand around it, with its own.
    inside: usize,
    /// `&shop`.
    name: Option<&'t str>,
    service: Option<&'t str>,
    part: Part<'t>,
}

/// Give each service what it takes over and doesn't say itself.
pub(super) fn fill<'t>(text: &'t str, services: &mut [Service<'t>]) {
    if !text.contains(": *") && !text.contains(": [*") {
        return;
    }
    let of_services = read(text);
    for service in services.iter_mut().filter(|s| !s.is_shared) {
        let Some(part) = of_services.get(service.name).filter(|part| part.takes) else {
            continue;
        };
        service.image = service.image.or(part.image);
        if service.context.is_none() {
            service.context = part.context;
            service.dockerfile = part.dockerfile;
            service.target = part.target;
        }
        if service.mounts.is_empty() {
            service.mounts.clone_from(&part.mounts);
        }
    }
}

/// The services by name, each with what it takes over.
fn read(text: &str) -> Named<'_> {
    let (mut named, mut services) = (Named::new(), Named::new());
    let mut around: Vec<(usize, &str)> = Vec::new();
    let mut open: Vec<Open<'_>> = Vec::new();
    for line in text.lines() {
        let inner = line.trim();
        if inner.is_empty() || inner.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start().len();
        let entry = inner.strip_prefix("- ").map(str::trim);
        around.retain(|(d, _)| *d < depth || (entry.is_some() && *d == depth));
        while let Some(done) = open.pop_if(|part| part.inside > around.len()) {
            close(done, &mut named, &mut services);
        }
        let keys: Vec<&str> = around.iter().map(|(_, key)| *key).collect();
        if let Some(entry) = entry {
            let folder = entry.trim_matches(['"', '\'']).split(':').next();
            for part in open.iter_mut().filter(|p| keys[p.inside..] == ["volumes"]) {
                part.part
                    .mounts
                    .extend(folder.filter(|f| f.starts_with('.')));
            }
            continue;
        }
        let Some((key, value)) = inner.split_once(':') else {
            continue;
        };
        let key = key.trim_matches(['"', '\'']);
        let value = value.split(" #").next().unwrap_or_default().trim();
        let value = value.trim_matches(['"', '\'']);
        for part in &mut open {
            part.part.read(&keys[part.inside..], key, value, &named);
        }
        around.push((depth, key));
        let name = value.strip_prefix('&').map(str::trim);
        let service = (keys == ["services"]).then_some(key);
        if name.is_some() || service.is_some() {
            open.push(Open {
                inside: around.len(),
                name,
                service,
                part: Part::default(),
            });
        }
    }
    while let Some(done) = open.pop() {
        close(done, &mut named, &mut services);
    }
    services
}

fn close<'t>(done: Open<'t>, named: &mut Named<'t>, services: &mut Named<'t>) {
    if let Some(service) = done.service {
        services.insert(service, done.part.clone());
    }
    if let Some(name) = done.name {
        named.insert(name, done.part);
    }
}
