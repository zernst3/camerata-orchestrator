//! The files that start a server. What they mount meets every answer, and the file of an address
//! says nothing about it.

use std::sync::LazyLock;

use regex::Regex;

use super::signs::{holds_no_running_code, is_comment};
use super::way::{files_from, reads_imports};
use crate::app_server::review::RepoCode;

/// How many files may start one server. With more of them nobody knows which one answers.
pub(super) const MOST_STARTS: usize = 5;

/// How many imports lie between the start of a server and the file of an address.
const DEPTH: usize = 6;

/// What a file holds that makes a server, puts something around all of its answers, or sets how it
/// writes them.
static STARTS: LazyLock<Regex> = LazyLock::new(|| {
    let parts = [
        // JavaScript and TypeScript
        r"\bexpress\(\)",
        r"\bnew (?:Hono|Koa|Elysia)\b",
        r"\b[fF]astify\(",
        r"\bcreateServer\(",
        r"\.listen\(",
        r"\bapp\.use\(",
        r"\bNestFactory\b",
        r"\buseGlobal\w+\(",
        r"\b(?:Deno|Bun)\.serve\(",
        // Python
        r"\b(?:FastAPI|Flask|Starlette|Litestar|Sanic)\(",
        r"\.(?:include_router|add_middleware|register_blueprint)\(",
        r"^(?:MIDDLEWARE|INSTALLED_APPS|REST_FRAMEWORK)\s*=",
        // C#, Java and Kotlin
        r"\bWebApplication\.Create",
        r"\bCreateHostBuilder\b",
        r"\bAddControllers\b",
        r"\bAdd\w*JsonOptions\b",
        r"\bAddNewtonsoftJson\b",
        r"\bSpringApplication\b",
        r"@SpringBootApplication\b",
        r"@Configuration\b",
        r"@(?:Rest)?ControllerAdvice\b",
        r"\bWebMvcConfigurer\b",
        r"\bembeddedServer\(",
        // Go, Rust, Ruby and PHP
        r"\bListenAndServe",
        r"\bgin\.(?:Default|New)\(",
        r"\becho\.New\(",
        r"\bchi\.NewRouter\(",
        r"\bfiber\.New\(",
        r"\baxum::serve\b",
        r"\bHttpServer::new\b",
        r"\bRails\.application\b",
        r"\bRails::Application\b",
        r"\bconfig\.middleware\b",
        r"\bApplication::configure\(",
        r"\bextends HttpKernel\b",
    ];
    // The patterns are constants, held by the tests.
    #[allow(clippy::expect_used)]
    Regex::new(&parts.join("|")).expect("the patterns of this file")
});

/// The files that start the server of `route`, by their paths in the room. Empty when none is
/// found, which leaves open what stands around its answers.
pub(super) fn starts(side: &RepoCode, route: Option<&str>) -> Vec<String> {
    let all: Vec<String> = side
        .files
        .iter()
        .filter(|(path, text)| !holds_no_running_code(path) && starts_one(text))
        .map(|(path, _)| side.in_room(path))
        .collect();
    let Some(route) = route else {
        return all;
    };
    // One process of many: only the start that leads to the address is its own.
    let leads: Vec<String> = all
        .iter()
        .filter(|start| reads_imports(start) && files_from(side, start, DEPTH).contains(route))
        .cloned()
        .collect();
    // In Next.js the file of an address is started by itself.
    let own = route.strip_prefix(&side.folder).unwrap_or(route);
    if leads.is_empty() && is_its_own_start(own) {
        return vec![route.to_string()];
    }
    if leads.is_empty() {
        all
    } else {
        leads
    }
}

fn starts_one(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !is_comment(line));
    lines.any(|line| STARTS.is_match(line))
}

fn is_its_own_start(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_route = matches!(name, "route.ts" | "route.js" | "route.tsx");
    (is_route && path.contains("/app/")) || path.contains("/pages/api/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(files: &[(&str, &str)]) -> RepoCode {
        let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
        RepoCode {
            repo: "api".to_string(),
            files: files.collect(),
            folder: "1-api".to_string(),
            index: Default::default(),
        }
    }

    #[test]
    fn the_start_that_leads_to_the_address_is_the_one() {
        let api = side(&[
            (
                "index.js",
                "const orders = require('./orders');\nconst app = express();\n",
            ),
            ("orders.js", "const router = express.Router();\n"),
            ("worker.js", "createServer(health);\n"),
            ("test/start.js", "express();\n"),
        ]);
        assert_eq!(starts(&api, Some("1-api/orders.js")), ["1-api/index.js"]);
        // When none is seen to lead there, all of them may.
        let both = ["1-api/index.js", "1-api/worker.js"];
        assert_eq!(starts(&api, Some("1-api/others.js")), both);
    }

    #[test]
    fn no_start_is_said_as_none() {
        let api = side(&[(
            "orders.js",
            "app.get('/orders', list);\n// app.use(shape)\n",
        )]);
        assert!(starts(&api, Some("1-api/orders.js")).is_empty());
        let next = side(&[(
            "src/app/api/orders/route.ts",
            "export async function GET() {}\n",
        )]);
        let route = "1-api/src/app/api/orders/route.ts";
        assert_eq!(starts(&next, Some(route)), [route]);
    }

    #[test]
    fn servers_of_many_kinds_are_seen() {
        for line in [
            "app.use(shape);",
            "app = FastAPI(default_response_class=ApiAnswer)",
            "const nest = await NestFactory.create(AppModule);",
            "var builder = WebApplication.CreateBuilder(args);",
            "@SpringBootApplication",
            "MIDDLEWARE = [",
            "  config.middleware.use OliveBranch::Middleware",
            "log.Fatal(http.ListenAndServe(addr, mux))",
        ] {
            assert!(starts_one(line), "{line}");
        }
        assert!(!starts_one("const router = express.Router();"));
    }
}
