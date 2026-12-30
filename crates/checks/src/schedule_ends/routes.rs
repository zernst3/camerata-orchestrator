//! The apps a schedule may call, from the servers that [`crate::client_server`] reads. What it
//! reads is used as it is; this turns it into the form and adds what a schedule needs besides. For
//! a folder without such a server, [`super::frameworks`] looks at the places of the files.

use super::form::{App, Does, Ending, Ends, Open, Route, Rule, Target, Why};
use super::{frameworks, in_front, next_settings, pages, unread_servers};
use crate::arch_checker::RepoView;
use crate::client_server::server::pattern::Pattern;
use crate::client_server::server::{Destination, Framework, OpenReason, Service};
use crate::client_server::server_routes;

/// The apps in the folders that `ends` calls.
pub(super) fn read(repo: &RepoView<'_>, ends: &Ends) -> Vec<App> {
    let has_perhaps = ends
        .calls
        .iter()
        .any(|c| matches!(c.target, Target::Perhaps { .. }));
    let called = |folder: &str| {
        ends.calls
            .iter()
            .any(|c| matches!(&c.target, Target::App(f) if f == folder))
            || has_perhaps
    };
    let side = server_routes(repo);
    let folders: Vec<&str> = side.services.iter().map(|s| s.folder.as_str()).collect();
    let mut found: Vec<App> = side
        .services
        .iter()
        .filter(|s| called(&s.folder))
        .map(|service| app(repo.files, service, &folders, ends))
        .collect();
    let mut others: Vec<&str> = ends
        .calls
        .iter()
        .filter_map(|c| match &c.target {
            Target::App(folder) if !folders.contains(&folder.as_str()) => Some(folder.as_str()),
            _ => None,
        })
        .collect();
    if has_perhaps && folders.is_empty() {
        others.push("");
    }
    others.sort_unstable();
    others.dedup();
    for folder in others {
        let Some(mut app) = frameworks::read(repo.files, folder, &folders) else {
            continue;
        };
        let host = |f: &String| f == folder;
        let rules = ends.host_rules.iter().filter(|(f, _)| host(f));
        app.rules = rules.map(|(_, rule)| rule.clone()).collect();
        let fronts = in_front::of_host(repo.files, folder, false);
        app.opens.extend(in_front::opens(&fronts));
        app.fronts.extend(fronts);
        let of_host = ends.host_endings.iter().find(|(f, _)| host(f));
        app.ending = both(app.ending, of_host.map(|(_, ending)| ending));
        found.push(app);
    }
    found
}

fn app(files: &[(String, String)], service: &Service, folders: &[&str], ends: &Ends) -> App {
    let is_next = service.frameworks.contains(&Framework::NextJs);
    let only_next = is_next && service.frameworks.len() == 1;
    let mut settings = is_next.then(|| next_settings::read(files, &service.folder));
    let mut routes: Vec<Route> = service
        .routes
        .iter()
        .map(|r| Route {
            methods: r.methods.clone(),
            pattern: r.pattern.clone(),
            place: r.place.clone(),
            only_html: false,
        })
        .collect();
    if is_next {
        routes.extend(pages::read(files, &service.folder));
    }
    let mut opens: Vec<Open> = service
        .opens
        .iter()
        .map(|o| Open {
            below: o.below.clone(),
            except: o.except.clone(),
            why: match o.why {
                OpenReason::NotRead => Why::PartNotRead,
                OpenReason::Rewrites => Why::MayBeRewritten,
            },
            place: o.place.clone(),
        })
        .collect();
    if service.over_limit > 0 {
        opens.push(Open {
            below: Pattern::default(),
            except: Vec::new(),
            why: Why::PartNotRead,
            place: None,
        });
    }
    opens.extend(unread_servers::read(files, &service.folder, folders, None));
    opens.extend(pages::opens(files, &service.folder, is_next));
    let hidden = settings.as_mut().and_then(|s| s.hidden.take());
    if let Some((file, _)) = &hidden {
        // Every rule of the settings is known now, as far as it matters.
        let is_of_settings = |o: &Open| {
            let place = o.place.as_ref();
            o.why == Why::MayBeRewritten && place.is_some_and(|p| p.file == *file)
        };
        opens.retain(|o| !is_of_settings(o));
    }
    let mut rules: Vec<Rule> = service
        .rewrites
        .iter()
        .map(|rule| {
            let (from, exact) = super::vercel::source_pattern(&rule.source);
            Rule {
                from,
                exact,
                conditional: rule.conditional,
                does: settings
                    .as_ref()
                    .map_or(Does::NotShown, |s| s.does(&rule.place)),
                way: match &rule.destination {
                    Destination::Inside(to) => super::sent_on::way(Some(&rule.source), Some(to)),
                    _ => None,
                },
                place: rule.place.clone(),
            }
        })
        .collect();
    rules.extend(hidden.into_iter().flat_map(|(_, rules)| rules));
    // `client_server` knows what Next.js itself runs in front, and nothing of the host.
    let mut fronts = in_front::of_host(files, &service.folder, is_next);
    opens.extend(in_front::opens(&fronts));
    if is_next {
        fronts.extend(in_front::of_next(files, &service.folder));
    }
    let host = |folder: &String| *folder == service.folder;
    rules.extend(
        ends.host_rules
            .iter()
            .filter(|(folder, _)| host(folder))
            .map(|(_, rule)| rule.clone()),
    );
    let own = match settings {
        Some(settings) if only_next => settings.ending,
        // Express answers both forms unless it is told otherwise; the others tell them apart.
        _ if service.frameworks.iter().all(|f| *f == Framework::Express) => Ending::Either,
        _ => Ending::NotShown,
    };
    let of_host = ends.host_endings.iter().find(|(folder, _)| host(folder));
    App {
        folder: service.folder.clone(),
        routes,
        rules,
        opens,
        fronts,
        prefix: service.base_path.clone(),
        ending: both(own, of_host.map(|(_, ending)| ending)),
        any_case: !only_next,
    }
}

/// The ending when the app and the host each ask for one.
fn both(app: Ending, host: Option<&Ending>) -> Ending {
    match (app, host) {
        (app, None) => app,
        // The host redirects before the app is asked.
        (Ending::Either | Ending::NotShown | Ending::WithSlashNotShown, Some(host)) => host.clone(),
        (Ending::WithSlash(at), Some(Ending::WithSlash(_))) => Ending::WithSlash(at),
        (Ending::WithoutSlash(at), Some(Ending::WithoutSlash(of_host))) => {
            Ending::WithoutSlash(at.or_else(|| of_host.clone()))
        }
        _ => Ending::NotShown,
    }
}
