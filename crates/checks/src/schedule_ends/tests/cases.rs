//! Many schedules beside the files of an app, in the text files of `cases`, each with what is said
//! of it. The results were judged one by one; they are no copy of what the code happened to say.
//! What is known to be wrong stands under "Wrong today", with what is true.

use super::{compared, lines, NEXT};
use crate::client_server::Place;
use crate::ends_shared::{assert_apps, assert_rows, spot};
use crate::schedule_ends::form::{Again, Comparison, Kind};

const NEXT_PAGE: &str = "export default function Page() { return null; }";
const NEXT_API: &str = "export default function run(req, res) { res.json({}); }";
const GET: &str = "export const GET = () => Response.json({});";

/// All that is said of the schedules: `agrees`, a fault, or `open` with its reason, and the other
/// end behind an `@`. What stands beside an agreement follows it.
fn said(found: &Comparison) -> String {
    let at = |place: Option<&Place>| place.map_or(String::new(), |p| format!(" @ {}", spot(p)));
    let mut all = vec!["agrees".to_string(); found.agree];
    all.extend(
        found
            .beside
            .iter()
            .map(|n| format!("beside: {:?}{}", n.why, at(n.because_of.as_ref()))),
    );
    all.extend(found.differences.iter().map(|d| {
        let what = match &d.kind {
            Kind::NoRoute => "no route".to_string(),
            Kind::Method { taken } => format!("takes only {}", taken.join(" ")),
            Kind::Redirected(Again::SlashMissing) => "wants a slash".to_string(),
            Kind::Redirected(Again::SlashTooMany) => "wants no slash".to_string(),
            Kind::Redirected(Again::Rule) => "redirected".to_string(),
            Kind::OnlyPage => "only a page".to_string(),
            Kind::PrefixLeftOut { prefix } => format!("without {prefix}"),
        };
        format!("{what}{}", at(d.other.as_ref()))
    }));
    all.extend(
        found
            .not_compared
            .iter()
            .map(|n| format!("open: {:?}{}", n.why, at(n.because_of.as_ref()))),
    );
    all.extend(
        found
            .not_read
            .iter()
            .map(|n| format!("not read: {:?} @ {}", n.why, spot(&n.place))),
    );
    match all.is_empty() {
        true => "-".to_string(),
        false => all.join(", "),
    }
}

/// The settings of the host with a schedule that calls `call`, `METHOD /address` or an address
/// alone, and `more` keys.
fn host(call: &str, more: &str) -> String {
    let more = if more.is_empty() {
        String::new()
    } else {
        format!(", {more}")
    };
    match call.split_once(' ') {
        Some((method, path)) => format!(
            r#"{{ "schedules": {{ "a": {{ "path": "{path}", "requestMethod": "{method}" }} }}{more} }}"#
        ),
        None => format!(r#"{{ "crons": [{{ "path": "{call}" }}]{more} }}"#),
    }
}

/// Rows `call << file ++ file: text` in an app with `package`. `usual` gives a file its text.
fn assert_files(rows: &str, package: &str, usual: impl Fn(&str) -> &'static str) {
    assert_rows(rows, |row| {
        let (call, files) = row.split_once(" << ").expect("`call << files`");
        let host = host(call, "");
        let mut all = vec![("vercel.json", host.as_str())];
        let own = files.split(" ++ ").map(|file| match file.split_once(": ") {
            Some(whole) => whole,
            None => (file, usual(file)),
        });
        all.extend(own);
        if !package.is_empty() && all.iter().all(|(path, _)| *path != "package.json") {
            all.push(("package.json", package));
        }
        // An app of Next.js with pages alone has no server that is read.
        if package == NEXT.1 {
            all.push(("app/api/other/route.ts", GET));
        }
        said(&compared(&all))
    });
}

/// Rows `call << text` with the text in `file` of an app of Next.js that answers `/api/clean`.
fn assert_next(rows: &str, file: &str) {
    assert_rows(rows, |row| {
        let (call, text) = row.split_once(" << ").expect("`call << text`");
        let host = host(call, "");
        let route = ("app/api/clean/route.ts", GET);
        said(&compared(&[
            NEXT,
            ("vercel.json", &host),
            route,
            (file, text),
        ]))
    });
}

#[test]
fn files_of_next() {
    assert_files(include_str!("cases/next_files.txt"), NEXT.1, |path| {
        let is_code = path.contains("route.") || path.contains("routes.");
        match (is_code, path.contains("pages/api")) {
            (true, _) => GET,
            (_, true) => NEXT_API,
            _ => NEXT_PAGE,
        }
    });
}

#[test]
fn settings_of_next() {
    assert_next(include_str!("cases/next_settings.txt"), "next.config.ts");
}

#[test]
fn code_in_front_of_next() {
    assert_next(include_str!("cases/in_front.txt"), "middleware.ts");
}

#[test]
fn files_of_svelte() {
    let package = r#"{ "devDependencies": { "@sveltejs/kit": "2" } }"#;
    assert_files(include_str!("cases/svelte_files.txt"), package, |_| GET);
}

#[test]
fn files_of_nuxt() {
    let package = r#"{ "dependencies": { "nuxt": "4" } }"#;
    assert_files(
        include_str!("cases/nuxt_files.txt"),
        package,
        |path| match path.ends_with(".vue") {
            true => "<template><p>a</p></template>",
            false => "export default defineEventHandler(() => 1);",
        },
    );
}

#[test]
fn handlers_of_nuxt() {
    let package = r#"{ "dependencies": { "nuxt": "4" } }"#;
    let guard =
        "export const guard = (event) => { if (event.method !== \"GET\") throw new Error(); };";
    assert_rows(include_str!("cases/nuxt_handlers.txt"), |body| {
        let body = match body.contains("return ") || body.starts_with("//") {
            true => format!("{body}\n"),
            false => format!("return {body};"),
        };
        let handler = format!("export default defineEventHandler((event) => {{\n{body}\n}});");
        let files = [
            ("package.json", package),
            ("vercel.json", &host("/api/clean", "")),
            ("server/api/clean.ts", &handler),
            ("server/utils/guard.ts", guard),
        ];
        match compared(&files).agree {
            1 => "every method",
            _ => "not shown",
        }
        .to_string()
    });
}

#[test]
fn files_of_astro() {
    let package = r#"{ "dependencies": { "astro": "5" } }"#;
    assert_files(include_str!("cases/astro_files.txt"), package, |_| {
        "export const prerender = false; export const GET = () => new Response(\"a\");"
    });
}

#[test]
fn files_of_functions() {
    assert_files(include_str!("cases/function_files.txt"), "", |_| NEXT_API);
}

#[test]
fn rules_of_the_host() {
    assert_rows(include_str!("cases/vercel_rules.txt"), |row| {
        let (call, more) = row.split_once(" << ").expect("`call << more`");
        let host = host(call, more);
        let route = ("app/api/clean/route.ts", GET);
        said(&compared(&[NEXT, ("vercel.json", &host), route]))
    });
}

#[test]
fn servers_beside_the_app() {
    assert_rows(include_str!("cases/other_servers.txt"), |row| {
        let (call, file) = row.split_once(" << ").expect("`call << file`");
        let host = host(call, "");
        let route = ("app/api/other/route.ts", GET);
        let file = file.split_once(": ").expect("`path: text`");
        said(&compared(&[NEXT, ("vercel.json", &host), route, file]))
    });
}

#[test]
fn files_with_schedules() {
    assert_rows(include_str!("cases/host_files.txt"), |row| {
        let file = row.split_once(": ").expect("`path: text`");
        let both = format!("{GET} export const POST = GET;");
        said(&compared(&[NEXT, ("app/api/clean/route.ts", &both), file]))
    });
}

#[test]
fn small_apps() {
    let text = include_str!("cases/apps.txt").replace("<CR>\n", "\r\n");
    assert_apps(&text, |files| {
        let found = compared(files);
        let places = found.not_compared.iter().chain(&found.beside);
        let places = places.map(|n| {
            let because = n.because_of.as_ref().map_or("-".to_string(), spot);
            format!("because of: {} and {because}", spot(&n.at))
        });
        let hidden = found.not_read.iter();
        let hidden = hidden.map(|n| format!("not read: {}: {}", spot(&n.place), n.why.words()));
        let mut all = vec![format!("{} of {} agree", found.agree, found.calls)];
        all.extend(lines(&found));
        all.extend(places.chain(hidden));
        all.join("\n")
    });
}
