//! Which programs may run the code of each package, and what each of them is given.
//!
//! A setting agrees only for the program and the host that the files show it is given to. So every
//! file of a host, every service of a compose file and every Dockerfile is a program of its own,
//! and a name is set for a package only when each program that may run its code gets it. A program
//! whose settings are not shown gets none. This is the one place that decides it: what a tool gives
//! ([`super::tools`]) asks the same list.

use std::collections::{BTreeMap, BTreeSet};

use super::deployment::{compose, docker, fly, Named, Service};
use super::form::{Ends, Kind, Set, SettingName};
use crate::client_server::server::packages::{within, Packages};
use crate::client_server::Place;
use crate::extract::resolver::directory_of;
use crate::model_calls::skipped;

/// Files of a host other than Vercel, `fly.toml` and Kubernetes.
const HOSTS: [&str; 19] = [
    "Procfile",
    "amplify.yml",
    "app.yaml",
    "apprunner.yaml",
    "ecosystem.config.cjs",
    "ecosystem.config.js",
    "firebase.json",
    "heroku.yml",
    "netlify.toml",
    "railway.json",
    "railway.toml",
    "render.yaml",
    "serverless.yaml",
    "serverless.yml",
    "wrangler.json",
    "wrangler.jsonc",
    "wrangler.toml",
    "captain-definition",
    "Dockerrun.aws.json",
];
/// Packages that build an app for one host.
const HOST_PACKAGES: [&str; 6] = [
    "@astrojs/cloudflare",
    "@astrojs/netlify",
    "@netlify/plugin-nextjs",
    "@opennextjs/cloudflare",
    "@sveltejs/adapter-cloudflare",
    "@sveltejs/adapter-netlify",
];
pub(super) const VERCEL_PACKAGES: [&str; 2] = ["@astrojs/vercel", "@sveltejs/adapter-vercel"];
/// Published images that hold a finished program, such as a database, and never the app. Any other
/// image may hold it, so a name that is missing here only leaves a setting open.
const PUBLISHED: [&str; 88] = [
    "adminer",
    "apache/kafka",
    "arangodb",
    "arizephoenix/phoenix",
    "axllent/mailpit",
    "bitnami/kafka",
    "bitnami/mariadb",
    "bitnami/mongodb",
    "bitnami/mysql",
    "bitnami/postgresql",
    "bitnami/rabbitmq",
    "bitnami/redis",
    "bitnami/zookeeper",
    "bitnamilegacy/kafka",
    "bitnamilegacy/postgresql",
    "bitnamilegacy/redis",
    "caddy",
    "cassandra",
    "chrislusf/seaweedfs",
    "chromadb/chroma",
    "clickhouse/clickhouse-server",
    "cockroachdb/cockroach",
    "confluentinc/cp-kafka",
    "confluentinc/cp-zookeeper",
    "couchdb",
    "dpage/pgadmin4",
    "dragonflydb/dragonfly",
    "eclipse-mosquitto",
    "elasticsearch",
    "falkordb/falkordb",
    "getmeili/meilisearch",
    "grafana/grafana",
    "grafana/loki",
    "grafana/tempo",
    "haproxy",
    "hashicorp/vault",
    "httpd",
    "influxdb",
    "jaegertracing/all-in-one",
    "kong",
    "langfuse/langfuse",
    "langfuse/langfuse-worker",
    "localstack/localstack",
    "maildev/maildev",
    "mailhog/mailhog",
    "mariadb",
    "mcr.microsoft.com/mssql/server",
    "memcached",
    "memgraph/memgraph",
    "milvusdb/milvus",
    "minio/mc",
    "minio/minio",
    "mongo",
    "mongo-express",
    "mysql",
    "nats",
    "neo4j",
    "nginx",
    "ollama/ollama",
    "opensearchproject/opensearch",
    "otel/opentelemetry-collector",
    "otel/opentelemetry-collector-contrib",
    "paradedb/paradedb",
    "pgvector/pgvector",
    "phpmyadmin",
    "postgis/postgis",
    "postgres",
    "prom/alertmanager",
    "prom/node-exporter",
    "prom/prometheus",
    "provectuslabs/kafka-ui",
    "qdrant/qdrant",
    "quay.io/coreos/etcd",
    "quay.io/keycloak/keycloak",
    "quay.io/minio/minio",
    "rabbitmq",
    "redis",
    "redis/redis-stack",
    "redis/redis-stack-server",
    "searxng/searxng",
    "supabase/postgres",
    "surrealdb/surrealdb",
    "timescale/timescaledb",
    "timescale/timescaledb-ha",
    "traefik",
    "typesense/typesense",
    "valkey/valkey",
    "zookeeper",
];

/// The settings one program gets: each name with its file and line.
type Gets<'f> = BTreeMap<&'f str, (&'f str, usize)>;

#[derive(Default)]
struct Program<'f> {
    gets: Gets<'f>,
    /// Vercel runs it.
    on_vercel: bool,
}

/// The programs that may run the code of each package, by its folder.
#[derive(Default)]
pub(super) struct Programs<'f>(BTreeMap<String, Vec<Program<'f>>>);

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn is_compose(path: &str) -> bool {
    let file = name_of(path);
    let is_yaml = file.ends_with(".yml") || file.ends_with(".yaml");
    let start = file.split('.').next().unwrap_or(file);
    // `docker-compose-local.yml` as well.
    let rest = start.strip_prefix("docker-").unwrap_or(start);
    let rest = rest.strip_prefix("compose");
    is_yaml && rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_']))
}

pub(super) fn is_dockerfile(path: &str) -> bool {
    let file = name_of(path);
    file == "Dockerfile"
        || (file.starts_with("Dockerfile.") && !file.ends_with(".dockerignore"))
        || file.ends_with(".Dockerfile")
}

/// Whether the file at `path` tells a host other than Vercel to run something.
pub(super) fn is_host(path: &str, text: &str) -> bool {
    let file = name_of(path);
    let is_fly = file == "fly.toml" || (file.starts_with("fly.") && file.ends_with(".toml"));
    let is_yaml = file.ends_with(".yml") || file.ends_with(".yaml");
    let runs = |kind: &str| {
        let kinds = [
            "CronJob",
            "DaemonSet",
            "Deployment",
            "Job",
            "Pod",
            "StatefulSet",
        ];
        kinds.contains(&kind.trim().trim_matches(['"', '\'']))
    };
    let mut kinds = text.lines().filter_map(|line| line.strip_prefix("kind:"));
    HOSTS.contains(&file) || is_fly || (is_yaml && kinds.any(runs))
}

/// The name of an image without its version and the usual place it comes from.
pub(super) fn plain_image(image: &str) -> &str {
    let image = image.split('@').next().unwrap_or(image);
    let from = image.rfind('/').map_or(0, |i| i + 1);
    let image = image[from..]
        .find(':')
        .map_or(image, |i| &image[..from + i]);
    let image = image.strip_prefix("docker.io/").unwrap_or(image);
    image.strip_prefix("library/").unwrap_or(image)
}

pub(super) fn is_published(image: &str) -> bool {
    PUBLISHED.contains(&plain_image(image))
}

/// Whether an image is a finished program that never has a part of the app in it. A web server may
/// hand out the pages of the app and put a value in them.
pub(super) fn is_of_somebody(image: &str) -> bool {
    let is_server = matches!(plain_image(image), "caddy" | "httpd" | "nginx");
    is_published(image) && !is_server
}

/// `path` as seen from `folder`, or `None` when it lies outside or is not a plain path.
pub(super) fn joined(folder: &str, path: &str) -> Option<String> {
    if path.starts_with('/') || path.contains(['$', '{', ':']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// How an image is built.
#[derive(Clone)]
struct Build {
    context: String,
    file: String,
    /// It takes all of the Dockerfile, and not one stage.
    is_whole: bool,
}

impl Build {
    fn of(folder: &str, service: &Service<'_>) -> Option<Self> {
        let context = joined(folder, service.context?)?;
        Some(Build {
            file: joined(&context, service.dockerfile.unwrap_or("Dockerfile"))?,
            context,
            is_whole: service.target.is_none(),
        })
    }
}

struct Reader<'f, 'p> {
    files: &'f [(String, String)],
    packages: &'p Packages,
    /// Folders of packages that hold others: a program built there may run any of them.
    workspaces: BTreeSet<String>,
    /// Dockerfiles that another file names. Any other is a program by itself.
    used: BTreeSet<String>,
    found: Programs<'f>,
}

impl<'f> Programs<'f> {
    pub(super) fn read(files: &'f [(String, String)], packages: &Packages) -> Self {
        let own = || files.iter().filter(|(path, _)| !skipped(path));
        let holds_others = |(path, text): &&(String, String)| match name_of(path) {
            "pnpm-workspace.yaml" => true,
            "package.json" => serde_json::from_str::<serde_json::Value>(text)
                .is_ok_and(|json| json.get("workspaces").is_some()),
            _ => false,
        };
        let workspaces = own().filter(holds_others);
        let mut reader = Reader {
            files,
            packages,
            workspaces: workspaces
                .map(|(p, _)| directory_of(p).to_string())
                .collect(),
            used: BTreeSet::new(),
            found: Programs::default(),
        };
        reader.compose_files();
        for (path, text) in own() {
            let folder = directory_of(path);
            if name_of(path) == "fly.toml" {
                reader.fly(path, text);
            } else if is_host(path, text) {
                reader.unknown(folder);
            } else if name_of(path) == "vercel.json" {
                reader.vercel(folder);
            }
        }
        for package in packages.all() {
            let uses = |names: &[&str]| names.iter().any(|name| package.uses.contains(*name));
            if uses(&HOST_PACKAGES) {
                reader.unknown(&package.folder);
            }
            if uses(&VERCEL_PACKAGES) {
                reader.vercel(&package.folder);
            }
        }
        for (path, _) in own().filter(|(path, _)| is_dockerfile(path)) {
            if !reader.used.contains(path) {
                let build = Build {
                    context: directory_of(path).to_string(),
                    file: path.clone(),
                    is_whole: true,
                };
                reader.built(path, &build, Vec::new(), true);
            }
        }
        reader.found
    }

    /// Whether anything else than Vercel may run the package in `folder`.
    pub(super) fn run_elsewhere(&self, folder: &str) -> bool {
        let of_package = self.0.get(folder).into_iter().flatten();
        of_package.into_iter().any(|program| !program.on_vercel)
    }

    /// The names that every program of a package gets.
    pub(super) fn set(&self, ends: &mut Ends) {
        for (unit, programs) in &self.0 {
            let Some((first, others)) = programs.split_first() else {
                continue;
            };
            for (name, (file, line)) in &first.gets {
                let Some(own) = SettingName::read(name) else {
                    continue;
                };
                if !others.iter().all(|program| program.gets.contains_key(name)) {
                    continue;
                }
                let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
                ends.sets.push(Set {
                    name: own,
                    kind: Kind::Deployment,
                    unit: unit.clone(),
                    place: Place {
                        file: (*file).to_string(),
                        line,
                        end_line: line,
                    },
                });
            }
        }
    }
}

impl<'f> Reader<'f, '_> {
    fn is_package(&self, folder: &str) -> bool {
        self.packages.all().iter().any(|p| p.folder == folder)
    }

    /// The packages whose code may run when something in `folder` is started: the nearest one, and
    /// those in it when it only holds them together.
    fn covered(&self, folder: &str) -> BTreeSet<String> {
        let inside = format!("{folder}/x");
        let base = self.packages.folder_of(inside.trim_start_matches('/'));
        let mut found = BTreeSet::from([base.to_string()]);
        if !self.is_package(base) || self.workspaces.contains(base) {
            let all = self.packages.all().iter();
            found.extend(
                all.filter(|p| within(&p.folder, base))
                    .map(|p| p.folder.clone()),
            );
        }
        found
    }

    fn add(&mut self, unit: &str, program: Program<'f>) {
        self.found
            .0
            .entry(unit.to_string())
            .or_default()
            .push(program);
    }

    /// A program in `folder` whose settings are not shown.
    fn unknown(&mut self, folder: &str) {
        for unit in self.covered(folder) {
            self.add(&unit, Program::default());
        }
    }

    fn vercel(&mut self, folder: &str) {
        for unit in self.covered(folder) {
            let gets = Gets::new();
            self.add(
                &unit,
                Program {
                    gets,
                    on_vercel: true,
                },
            );
        }
    }

    /// A program that is built as `build` says and gets `names` from the file at `path`. Its names
    /// count for the package in whose own folder it is built.
    fn built(&mut self, path: &'f str, build: &Build, names: Vec<Named<'f>>, is_shown: bool) {
        self.used.insert(build.file.clone());
        let docker_file = self.files.iter().find(|(p, _)| *p == build.file);
        let docker_file = docker_file.map(|(path, text)| (path.as_str(), docker(text)));
        let mut gets = Gets::new();
        if let Some((docker_at, built)) = docker_file {
            if is_published(built.image) {
                return;
            }
            if build.is_whole && name_of(docker_at) == "Dockerfile" {
                gets.extend(
                    built
                        .given
                        .into_iter()
                        .map(|(n, line)| (n, (docker_at, line))),
                );
            }
        }
        gets.extend(names.into_iter().map(|(name, line)| (name, (path, line))));
        if !is_shown {
            gets.clear();
        }
        let home = directory_of(&build.file).to_string();
        let mut units = self.covered(&home);
        if home != build.context {
            if self.is_package(&home) {
                // Its place shows the program, but it may run the code around it as well.
                let around = format!("{}/x", build.context);
                let around = self.packages.folder_of(around.trim_start_matches('/'));
                units.insert(around.to_string());
            } else {
                units.extend(self.covered(&build.context));
            }
        }
        let mut gets = Some(gets);
        for unit in units {
            let gets = if unit == home { gets.take() } else { None };
            let gets = gets.unwrap_or_default();
            self.add(
                &unit,
                Program {
                    gets,
                    on_vercel: false,
                },
            );
        }
    }

    fn fly(&mut self, path: &'f str, text: &'f str) {
        let folder = directory_of(path);
        let fly = fly(text);
        let file = joined(folder, fly.dockerfile.unwrap_or("Dockerfile"));
        let Some(file) = file.filter(|_| !fly.builds_otherwise) else {
            return self.unknown(folder);
        };
        // Its own place shows the program, wherever the Dockerfile stands.
        let docker_file = self.files.iter().find(|(p, _)| *p == file);
        let mut gets = Gets::new();
        if let Some((docker_at, text)) = docker_file.filter(|(p, _)| name_of(p) == "Dockerfile") {
            let of_image = docker(text).given.into_iter();
            gets.extend(of_image.map(|(name, line)| (name, (docker_at.as_str(), line))));
        }
        gets.extend(
            fly.names
                .into_iter()
                .map(|(name, line)| (name, (path, line))),
        );
        self.used.insert(file);
        let mut gets = Some(gets);
        for unit in self.covered(folder) {
            let gets = if unit == folder { gets.take() } else { None };
            let gets = gets.unwrap_or_default();
            self.add(
                &unit,
                Program {
                    gets,
                    on_vercel: false,
                },
            );
        }
    }

    fn compose_files(&mut self) {
        let own = self.files.iter().filter(|(path, _)| !skipped(path));
        let read: Vec<_> = own
            .filter(|(path, _)| is_compose(path))
            .map(|(path, text)| (path.as_str(), directory_of(path), compose(text)))
            .collect();
        let builds: BTreeMap<&str, Build> = read
            .iter()
            .flat_map(|(_, folder, (services, _))| services.iter().map(move |s| (*folder, s)))
            .filter_map(|(folder, s)| Some((plain_image(s.image?), Build::of(folder, s)?)))
            .collect();
        // `compose.override.yml` only changes the services that stand beside it.
        let is_override = |path: &str| name_of(path).contains(".override.");
        let known: BTreeSet<(&str, &str)> = read
            .iter()
            .filter(|(path, _, _)| !is_override(path))
            .flat_map(|(_, folder, (all, _))| all.iter().map(move |s| (*folder, s.name)))
            .collect();
        for (path, folder, (services, all_read)) in read {
            // One of several files, such as `compose.prod.yml`: nothing shows which are used.
            let is_shown = name_of(path).matches('.').count() == 1;
            if !all_read {
                self.unknown(folder);
            }
            for service in services {
                if is_override(path) && known.contains(&(folder, service.name)) {
                    continue;
                }
                let of_image = service.image.map(plain_image);
                let build = Build::of(folder, &service).or_else(|| builds.get(of_image?).cloned());
                if let Some(build) = build {
                    if !all_read {
                        self.unknown(directory_of(&build.file));
                    }
                    self.built(path, &build, service.names, is_shown);
                } else if service.context.is_none()
                    && service.image.is_some_and(|i| !is_published(i))
                {
                    self.unknown(folder);
                    for mount in service.mounts.iter().filter_map(|m| joined(folder, m)) {
                        self.unknown(&mount);
                    }
                }
            }
        }
    }
}
