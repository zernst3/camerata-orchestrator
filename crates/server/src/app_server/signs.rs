//! Whether the code of a run shows both ends that are compared (#1776): a call an app makes, and a
//! server that answers one. Without both there is nothing to compare, and asking the agents for the
//! lists would only cost.
//!
//! The signs are read by code and are set wide: one too many costs a list, one too few leaves an app
//! uncompared. A client's own page routing is no sign of a server.

use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;

use super::not_listed::{holds_no_code, may_be_a_server_not_read};
use crate::onboard::files::read_local_repo_files;
use crate::onboard::scope::ScanScope;

/// What the operator reads when a run shows only one end, after "App and server: ".
pub(crate) const NOTHING_TO_COMPARE: &str =
    "nothing to compare, because the code that was read does not show both a call of an app and a \
     server that answers it.";

/// The ends the code read so far shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Signs {
    calls: bool,
    answers: bool,
}

impl Signs {
    pub(crate) fn both(self) -> bool {
        self.calls && self.answers
    }

    /// Read one repository. `not_read` are its files of a type the inspection does not read: a
    /// server may be written in one.
    pub(crate) fn add(&mut self, files: &[(String, String)], not_read: &[String]) {
        self.answers |= not_read.iter().any(|p| may_be_a_server_not_read(p));
        for (path, text) in files.iter().filter(|(path, _)| !holds_no_code(path)) {
            if self.both() {
                return;
            }
            self.calls = self.calls || CALL.is_match(text);
            self.answers = self.answers || shows_a_server(path, text);
        }
    }

    /// Read every source of a run, before the first of them is reviewed. One that can't be read says
    /// nothing here; the inspection reports it.
    pub(crate) async fn of_sources(sources: &[(String, PathBuf)], scope: &ScanScope) -> Self {
        let mut signs = Self::default();
        for (repo, root) in sources {
            let (root, scope) = (root.clone(), scope.for_repo(repo.trim()));
            let read = tokio::task::spawn_blocking(move || read_local_repo_files(&root, &scope));
            if let Ok(Ok(read)) = read.await {
                signs.add(&read.files, &read.not_inspected);
            }
            if signs.both() {
                break;
            }
        }
        signs
    }
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of this file")
}

/// A request to a server, in the ways the common clients write it.
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        \bfetch\s*[(<] | axios | XMLHttpRequest | HttpClient | \bky\b | superagent | \bgot\s*[.(]
        | \$http\b | \$fetch\b | use(?:Fetch|SWR|Query|Mutation)\b | createApi\b | EventSource
        | WebSocket | sendBeacon | \$\.(?:ajax|get|post|getJSON)\b | \brequest\s*[<(]
        | \bhttp\.(?:get|post|put|patch|delete|request|Get|Post|NewRequest)\b
        | \bhttpx\b | \brequests\.(?:get|post|put|patch|delete|request|Session)\b | urllib
        | \baiohttp\b | URLSession | Alamofire | Retrofit | OkHttp | \bDio\b | RestTemplate
        | WebClient | Faraday | Net::HTTP | HTTParty | Guzzle | curl_init | reqwest
        | functions\.invoke | httpsCallable | (?i:trpc|graphql) | gql` | ApolloClient
        | \bhx-(?:get|post|put|patch|delete)\b | <form\b[^>]*\baction\s*=
        # A helper of the app: `api.get('/orders')`, `callApi('/orders')`.
        | (?:^|[^@\w.])\w*(?:[Aa]pi|API|[Cc]lient|[Hh]ttp)\w*\s*(?:\.\s*\w+\s*)?(?:<[^>\n]*>)?\(\s*["'`]/
        "#,
    )
});

/// A server in JavaScript or TypeScript, where the word "route" alone also stands in every app
/// with pages.
static SCRIPT_SERVER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        ["'](?:express|fastify|koa|hono|restify|polka|elysia|h3|hapi|micro|sails|itty-router
              |koa-router|@koa/router|@hapi/hapi|graphql-yoga|type-graphql|aws-lambda|@vercel/node
              |@azure/functions|next/server|(?:@nestjs|@hono|@feathersjs|@loopback|@adonisjs)/[\w./-]+
              |@trpc/server[\w/-]*|@apollo/server[\w/-]*|apollo-server[\w-]*
              |firebase-functions[\w/]*|convex/server|encore\.dev/api)["']
        | \bcreateServer\s*\( | \b(?:Deno|Bun)\.serve\b | \bserve\s*\( | \bNextApiRe(?:quest|sponse)\b
        | \bexport\s+(?:async\s+)?(?:function|const)\s+(?:GET|POST|PUT|PATCH|DELETE)\b
        | \breq(?:uest)?\b\s*(?::[^,()]{1,80})?,\s*_?(?:res|response|reply)\b
        | \bdefineEventHandler\b | \bexports\.handler\b | \bexport\s+const\s+handler\b
        | addEventListener\(\s*["']fetch["'] | \bResponse\.json\s*\( | \bnew\s+Response\s*\(
        | \b(?:app|server|fastify|\w*[Rr]outer|routes?)\s*\.\s*
          (?:get|post|put|patch|delete|all|route)\s*\(\s*["'`]/
        "#,
    )
});

/// A server in another language the inspection reads.
static OTHER_SERVER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        [Rr]out(?:e|er|es|ing)\b | Router | Controller | Handle(?:r|Func)\b | urlpatterns | Blueprint
        | FastAPI | Flask | [Ss]inatra | \bHttp(?:Get|Post|Put|Patch|Delete)\b
        | \bMap(?:Get|Post|Put|Patch|Delete)\b | @(?:Get|Post|Put|Patch|Delete|Request)Mapping
        | HttpServlet | \$_(?:GET|POST|REQUEST|SERVER)\b | php://input
        | \#\[(?:get|post|put|patch|delete)\( | ResponseWriter | ListenAndServe
        | \.(?:get|post|put|patch|delete)\(\s*["']/
        "#,
    )
});

/// A server in a language that is mostly used for apps with a screen, where "controller" is a word
/// of the screen.
static SERVER_IN_AN_APP_LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        @(?:Get|Post|Put|Patch|Delete|Request)Mapping | @RestController | \brouting\s*\{
        | io\.ktor\.server | \bimport\s+Vapor\b | package:shelf
        "#,
    )
});

/// A file that describes the addresses of a server.
static DESCRIPTION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?m)^\s*\{?\s*"?(?:openapi|swagger)"?\s*:"#));

const SCRIPT: &[&str] = &[
    "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "vue", "svelte", "astro", "html",
];
const APP_LANGUAGES: &[&str] = &["swift", "kt", "kts", "dart", "m", "mm"];
const DATA: &[&str] = &["json", "jsonc", "json5", "yaml", "yml", "toml", "xml"];

fn shows_a_server(path: &str, text: &str) -> bool {
    let ending = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let is = |list: &[&str]| ending.as_deref().is_some_and(|e| list.contains(&e));
    if is(DATA) {
        DESCRIPTION.is_match(text)
    } else if is(SCRIPT) {
        SCRIPT_SERVER.is_match(text)
    } else if is(APP_LANGUAGES) {
        SERVER_IN_AN_APP_LANGUAGE.is_match(text)
    } else {
        OTHER_SERVER.is_match(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signs(files: &[(&str, &str)]) -> Signs {
        let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
        let mut signs = Signs::default();
        signs.add(&files.collect::<Vec<_>>(), &[]);
        signs
    }

    #[test]
    fn an_app_with_pages_and_no_server_shows_only_its_calls() {
        let app = signs(&[
            (
                "src/App.tsx",
                "import { BrowserRouter, Routes, Route, useNavigate } from 'react-router-dom';\n\
                 export const App = () => <Routes><Route path=\"/orders\" element={<Orders />} /></Routes>;\n",
            ),
            (
                "src/router/index.ts",
                "export const router = createRouter({ routes: [{ path: '/orders' }] });\n\
                 router.push('/orders');\n",
            ),
            ("src/api.ts", "export const list = () => fetch('/api/orders');\n"),
            ("ios/OrdersViewController.swift", "class OrdersViewController {}\n"),
            ("README.md", "app.get('/orders', (req, res) => res.json([]));\n"),
        ]);
        assert_eq!((app.calls, app.answers), (true, false));
    }

    #[test]
    fn a_server_that_nobody_calls_shows_no_call() {
        for (path, text) in [
            (
                "server.js",
                "const app = express();\napp.get('/a', (req, res) => res.json({}));\n",
            ),
            (
                "main.py",
                "api = FastAPI()\n@api.get(\"/a\")\ndef a(): return {}\n",
            ),
            (
                "supabase/functions/a/index.ts",
                "Deno.serve(() => new Response('ok'));\n",
            ),
        ] {
            let server = signs(&[(path, text)]);
            assert_eq!((server.calls, server.answers), (false, true), "{path}");
        }
    }

    #[test]
    fn servers_are_seen_in_the_ways_they_are_written() {
        for (path, text) in [
            (
                "app/api/orders/route.ts",
                "export async function GET() { return list(); }\n",
            ),
            (
                "pages/api/a.ts",
                "export default function a(req: NextApiRequest, res: NextApiResponse) {}\n",
            ),
            (
                "src/orders.controller.ts",
                "import { Controller, Get } from '@nestjs/common';\n",
            ),
            (
                "routes/orders.js",
                "module.exports = (router) => { router.get('/orders', list); };\n",
            ),
            (
                "config/routes.rb",
                "Rails.application.routes.draw do\nend\n",
            ),
            ("cmd/main.go", "mux.HandleFunc(\"/orders\", list)\n"),
            ("routes/web.php", "Route::get('/orders', 'Orders@index');\n"),
            (
                "Orders.java",
                "@GetMapping(\"/orders\")\nList<Order> all() {}\n",
            ),
            ("Program.cs", "app.MapGet(\"/orders\", () => 1);\n"),
            ("src/main.rs", "#[get(\"/orders\")]\nfn all() {}\n"),
            ("src/Server.kt", "routing { get(\"/orders\") { } }\n"),
            ("openapi.yaml", "openapi: 3.0.0\npaths: {}\n"),
        ] {
            assert!(signs(&[(path, text)]).answers, "{path}");
        }
        let mut other = Signs::default();
        other.add(&[], &["lib/shop_web/router.ex".to_string()]);
        assert!(other.answers, "a language the inspection does not read");
        let mut contract = Signs::default();
        contract.add(&[], &["contracts/Token.sol".to_string()]);
        assert!(!contract.answers);
    }

    #[test]
    fn calls_are_seen_in_the_ways_they_are_written() {
        for (path, text) in [
            ("a.ts", "const r = await fetch(`${BASE}/orders`);\n"),
            ("a.ts", "export const all = () => api.get('/orders');\n"),
            ("a.ts", "callApi<Order[]>('/orders');\n"),
            ("a.ts", "axios.post(url, body);\n"),
            ("a.vue", "const { data } = useFetch('/orders');\n"),
            ("a.html", "<form method=\"post\" action=\"/orders\">\n"),
            ("a.dart", "await http.get(Uri.parse('$base/orders'));\n"),
            ("A.swift", "URLSession.shared.dataTask(with: url)\n"),
            ("a.py", "requests.get(f\"{BASE}/orders\")\n"),
        ] {
            assert!(signs(&[(path, text)]).calls, "{text}");
        }
        assert!(!signs(&[("a.ts", "export const total = (a, b) => a + b;\n")]).calls);
    }

    /// The two ends may stand in two repositories, whichever is read first.
    #[tokio::test]
    async fn the_ends_of_all_sources_count_together() {
        let folder = tempfile::tempdir().unwrap();
        let mut sources = Vec::new();
        for (repo, text) in [
            ("acme/api", "app.get('/a', (req, res) => res.json({}));\n"),
            ("acme/web", "export const a = () => fetch('/a');\n"),
        ] {
            let root = folder.path().join(repo);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("index.js"), text).unwrap();
            sources.push((repo.to_string(), root));
        }
        let scope = ScanScope::default();
        assert!(Signs::of_sources(&sources, &scope).await.both());
        assert!(!Signs::of_sources(&sources[..1], &scope).await.both());
        assert!(!Signs::of_sources(&sources[1..], &scope).await.both());
    }
}
