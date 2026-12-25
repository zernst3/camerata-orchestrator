//! The lines that start a server. What stands around them meets every answer, and the file of an
//! address says nothing about it.

use std::sync::LazyLock;

use regex::Regex;

use crate::two_ends::spelling::signs::is_comment;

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

/// The first line of a file that starts a server.
pub(super) fn starts(_: &str, text: &str) -> Vec<usize> {
    let lines = (1usize..).zip(text.lines());
    let mut found = lines.filter(|(_, line)| !is_comment(line) && STARTS.is_match(line));
    found.next().map(|(n, _)| n).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(starts("a", line), [1], "{line}");
        }
        for line in ["const router = express.Router();", "// app.use(shape)"] {
            assert!(starts("a", line).is_empty(), "{line}");
        }
    }
}
