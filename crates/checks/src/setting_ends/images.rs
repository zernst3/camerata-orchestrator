//! Which code of the repository an image has. `build: ./broker` with a `Dockerfile` that begins with
//! `FROM rabbitmq` is built here, and still it is no program of the app.

use std::collections::BTreeMap;

use super::deployment::{docker, Service};
use super::programs::{is_dockerfile, is_of_somebody, is_published, joined, plain_image};
use crate::extract::resolver::directory_of;

/// Who publishes images with a language, a system or a tool that builds, and no program.
const MAKERS: [&str; 20] = [
    "amazon/",
    "bitnami/node",
    "bitnami/python",
    "cgr.dev/chainguard/",
    "condaforge/",
    "continuumio/",
    "denoland/",
    "gcr.io/distroless/",
    "ghcr.io/astral-sh/",
    "ghcr.io/prefix-dev/",
    "mambaorg/",
    "mcr.microsoft.com/",
    "nikolaik/",
    "nvidia/",
    "oven/",
    "public.ecr.aws/docker/library/",
    "public.ecr.aws/lambda/",
    "pytorch/",
    "redhat/",
    "registry.access.redhat.com/",
];

/// Images that only make sense with a program of one's own.
const LANGUAGES: [&str; 14] = [
    "bun",
    "deno",
    "dotnet",
    "eclipse-temurin",
    "elixir",
    "erlang",
    "golang",
    "node",
    "openjdk",
    "php",
    "pypy",
    "python",
    "ruby",
    "rust",
];

/// The folders that an image with a language alone sees while it runs. They hold the program:
/// `image: python` with `.:/app`.
pub(super) fn mounted(folder: &str, service: &Service<'_>) -> Option<Vec<String>> {
    let name = plain_image(service.image.filter(|image| is_plain(image))?);
    let is_language = LANGUAGES.contains(&name.rsplit('/').next().unwrap_or(name));
    let seen = service.mounts.iter().filter_map(|m| joined(folder, m));
    let seen: Vec<String> = seen.collect();
    (is_language && service.context.is_none() && !seen.is_empty()).then_some(seen)
}

/// What a `Dockerfile` says about its image.
struct Image<'f> {
    /// Something else than a language may be in it.
    has_more: bool,
    /// It is a finished program, such as a database.
    is_of_somebody: bool,
    copies: Vec<&'f str>,
    /// The folders that compose files build it from.
    contexts: Vec<String>,
}

pub(super) struct Images<'f>(BTreeMap<&'f str, Image<'f>>);

impl<'f> Images<'f> {
    pub(super) fn read(
        files: &'f [(String, String)],
        composed: &[(&str, Vec<Service<'_>>)],
    ) -> Self {
        let all = files.iter().filter(|(path, _)| is_dockerfile(path));
        let mut found: BTreeMap<&str, Image<'_>> = all
            .map(|(path, text)| {
                let docker = docker(text);
                let mut copies = docker.copies;
                // Without a copy the code comes in some other way, or it is a program of somebody
                // else: `pip install some-relay`.
                let name = plain_image(docker.image).rsplit('/').next();
                let is_language = name.is_some_and(|name| LANGUAGES.contains(&name));
                if copies.is_empty() && is_language && text.contains("git clone") {
                    copies.push(".");
                }
                let image = Image {
                    has_more: docker.starts_from_web
                        || !is_plain(docker.image)
                        || docker.from_images.iter().any(|i| !is_plain(i)),
                    is_of_somebody: is_of_somebody(docker.image),
                    copies,
                    contexts: Vec::new(),
                };
                (path.as_str(), image)
            })
            .collect();
        for (path, services) in composed {
            for service in services {
                if let Some((context, file)) = build(directory_of(path), service) {
                    if let Some(image) = found.get_mut(file.as_str()) {
                        image.contexts.push(context);
                    }
                }
            }
        }
        Images(found)
    }

    /// What the image of a `Dockerfile` has beside a finished program of somebody else. `None` for
    /// every other image.
    pub(super) fn beside_a_program(&self, path: &str) -> Option<Vec<String>> {
        let image = self.0.get(path).filter(|image| image.is_of_somebody)?;
        let own = [directory_of(path), ""].into_iter();
        let all = own.chain(image.contexts.iter().map(String::as_str));
        Some(all.flat_map(|c| sources(c, &image.copies)).collect())
    }

    /// The files and folders that a service has the code of. `None` when that isn't sure.
    pub(super) fn of_service(&self, folder: &str, service: &Service<'_>) -> Option<Vec<String>> {
        let (context, file) = build(folder, service)?;
        let Some(image) = self.0.get(file.as_str()) else {
            // The file isn't here, and the folder says what may be in the image.
            return Some(vec![context]);
        };
        if image.has_more {
            return None;
        }
        let seen = service.mounts.iter().filter_map(|m| joined(folder, m));
        Some(sources(&context, &image.copies).chain(seen).collect())
    }

    /// The same for the image of a `Dockerfile`.
    pub(super) fn of_file(&self, path: &str) -> Option<Vec<String>> {
        let image = self.0.get(path).filter(|image| !image.has_more)?;
        let folder = directory_of(path);
        if !image.contexts.is_empty() {
            let all = image.contexts.iter();
            return Some(all.flat_map(|c| sources(c, &image.copies)).collect());
        }
        // Nothing shows the folder that it is built from: its own, or the whole repository. A name
        // that is copied says enough for both, and `.` only for its own.
        let named = image.copies.iter().copied().filter(|c| !is_all(c));
        let named: Vec<&str> = named.collect();
        let own = sources(folder, &image.copies);
        Some(own.chain(sources("", &named)).collect())
    }
}

pub(super) fn build(folder: &str, service: &Service<'_>) -> Option<(String, String)> {
    let context = joined(folder, service.context?)?;
    let file = joined(&context, service.dockerfile.unwrap_or("Dockerfile"))?;
    Some((context, file))
}

fn is_all(copied: &str) -> bool {
    matches!(copied, "." | "./" | "/" | "*") || copied.starts_with('$')
}

/// The sources of a copy as paths of the repository. `src/*.py` says its folder.
fn sources<'a>(context: &'a str, copies: &'a [&str]) -> impl Iterator<Item = String> + 'a {
    copies.iter().filter_map(move |copied| {
        let plain = match copied.find(['*', '?', '$']) {
            _ if is_all(copied) => "",
            Some(at) => copied[..at]
                .rsplit_once('/')
                .map_or("", |(folder, _)| folder),
            None => copied,
        };
        joined(context, plain.trim_start_matches('/'))
    })
}

/// Whether an image has nothing but a language, a system or a tool that builds.
fn is_plain(image: &str) -> bool {
    let name = plain_image(image);
    let is_known = !name.contains('/') || MAKERS.iter().any(|maker| name.starts_with(maker));
    is_known && !name.contains('$') && !is_published(image)
}

/// Whether a file is `part`, or lies in it.
pub(super) fn lies_in(file: &str, part: &str) -> bool {
    let rest = file.strip_prefix(part);
    part.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
