//! Settings that something else than the code of the app may read by itself: a package, a program in
//! an image, or what a page tells about. Such a name in an
//! example file is no other spelling of what the code reads: the app may need both.

use std::collections::{BTreeMap, BTreeSet};

use super::deployment::compose;
use super::form::{Ends, Kind, MayRead, Reader, SettingName};
use super::installed;
use super::names::is_slip;
use super::programs::is_compose;
use super::started::{is_of, projects};
use crate::arch_checker::RepoView;
use crate::client_server::server::packages::Packages;
use crate::ends_shared::holds_word;

/// What each known package reads, one package in each line.
const KNOWN: &str = include_str!("package_settings.txt");

/// Names that the system reads itself. None of them is another spelling of a setting of the app.
const OF_THE_SYSTEM: &str = include_str!("system_names.txt");

/// The names that the system gives their meaning.
pub(super) fn of_the_system() -> impl Iterator<Item = &'static str> {
    OF_THE_SYSTEM.lines().filter(|row| !row.starts_with('#'))
}

/// Whether the system, and nobody else, gives the name its meaning.
pub(super) fn is_of_the_system(name: &str) -> bool {
    of_the_system().any(|row| row == name)
}

/// Whether `name` is what the table calls `row`: the same name, or one of a family such as
/// `@azure/*` and `SENTRY_*`.
fn is_it(row: &str, name: &str) -> bool {
    match row.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => row == name,
    }
}

/// The names that every program for PostgreSQL reads. The table has them as `PG*`, for there are more.
const OF_POSTGRES: [&str; 10] = [
    "PGHOST",
    "PGPORT",
    "PGUSER",
    "PGPASSWORD",
    "PGDATABASE",
    "PGSSLMODE",
    "PGPASSFILE",
    "POSTGRES_USER",
    "POSTGRES_PASSWORD",
    "POSTGRES_DB",
];

/// Whether `name` is one of a known family with a wrong letter in it: `PGPASWORD`.
fn is_misspelled(name: &str) -> bool {
    let is_known = OF_POSTGRES.contains(&name);
    let is_wrong = |known: &&str| known.len() > 7 && is_slip(known, name);
    !is_known && OF_POSTGRES.iter().any(is_wrong)
}

/// Words in the names of packages that settings of any app begin with too.
const EVERYDAY: [&str; 24] = [
    "admin", "auth", "cache", "client", "config", "core", "data", "database", "email", "http",
    "logging", "mail", "password", "public", "secret", "server", "service", "session", "site",
    "smtp", "storage", "token", "user", "worker",
];

/// The words in the names of images that a compose file hands a whole file of settings to. An image
/// of `postgres` reads `POSTGRES_PASSWORD`, and nothing of a payment service.
fn images_with_file((path, text): &(String, String), own: &BTreeSet<String>) -> Vec<String> {
    if !is_compose(path) || !text.contains("env_file") {
        return Vec::new();
    }
    let services = compose(text).0.into_iter();
    let services = services.filter(|s| s.context.is_none() && s.takes_file);
    let mut images: Vec<&str> = services.filter_map(|s| s.image).collect();
    // A service in braces: `{ image: acme/cache, env_file: .env }`.
    let in_braces = text.lines().filter(|line| line.contains("env_file"));
    images
        .extend(in_braces.filter_map(|line| line.split("image:").nth(1)?.split([',', '}']).next()));
    let of_others = images.iter().filter(|image| !is_of(own, image));
    let words = of_others.flat_map(|image| image.split(|c: char| !c.is_ascii_alphanumeric()));
    let mut words: Vec<String> = words.map(str::to_ascii_uppercase).collect();
    if words
        .iter()
        .any(|w| w.starts_with("POSTGRES") || w == "PGVECTOR")
    {
        words.extend(["PG", "POSTGRES"].map(str::to_string));
    }
    words
}

/// Whether a line of a page says something about `name`, more than its place in a list.
pub(super) fn is_told(line: &str, name: &str) -> bool {
    let is_list = line.trim_start().starts_with(['|', '-', '*', '#', '+']);
    !is_list
        && line.trim().contains(' ')
        && holds_word(line, name, &['_'])
        && !line.contains(&format!("{name}="))
}

pub(super) fn read(repo: &RepoView<'_>, packages: &Packages, ends: &mut Ends) {
    let files = repo.files;
    let used = installed::read(files, packages);
    let mut read_by_known: Vec<&str> = Vec::new();
    let mut unknown: BTreeSet<&str> = used.iter().map(String::as_str).collect();
    for row in KNOWN.lines().filter(|row| !row.starts_with('#')) {
        let mut words = row.split(' ');
        let package = words.next().unwrap_or_default();
        if used.iter().any(|name| is_it(package, name)) {
            read_by_known.extend(words);
            unknown.retain(|name| !is_it(package, name));
        }
    }
    let own = projects(repo, packages);
    // `ACME_TRACKING_URI` beside a package `acme`, which the table doesn't know.
    let words: BTreeSet<&str> = unknown
        .iter()
        .flat_map(|name| name.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| word.len() >= 4 && !EVERYDAY.contains(word))
        // `shop-language-data` of the project `shop` says nothing about `SHOP_URL`.
        .filter(|word| !own.contains(*word))
        .collect();
    let is_known = |name: &str| read_by_known.contains(&name);
    let of_a_package = |name: &str| {
        let first = name.split('_').next().unwrap_or(name).to_ascii_lowercase();
        words.contains(first.as_str()) || read_by_known.iter().any(|row| is_it(row, name))
    };
    let images = files.iter().flat_map(|file| images_with_file(file, &own));
    let images: BTreeSet<String> = images.collect();
    let in_image = |name: &str| images.contains(name.split('_').next().unwrap_or(name));
    let pages = files.iter().filter(|(path, _)| path.ends_with(".md"));
    let pages: Vec<&str> = pages.map(|(_, text)| text.as_str()).collect();
    let told = |name: &str| {
        let mut with = pages.iter().filter(|text| text.contains(name));
        with.any(|text| text.lines().any(|line| is_told(line, name)))
    };
    // What only the page itself lists is told there too.
    let names = ends.sets.iter().filter(|s| s.kind != Kind::Code);
    let names: BTreeSet<&SettingName> = names.map(|s| &s.name).collect();
    let mut found = BTreeMap::new();
    for name in names {
        // No package reads a name of its own with a mistake in it.
        if is_misspelled(name.as_str()) {
            continue;
        }
        let (by, is_known) = match name.as_str() {
            name if is_known(name) => (MayRead::Package, true),
            name if of_a_package(name) => (MayRead::Package, told(name)),
            name if in_image(name) => (MayRead::Image, true),
            name if told(name) => (MayRead::Page, true),
            _ => continue,
        };
        found.insert(name.clone(), Reader { by, is_known });
    }
    ends.may_read = found;
}
