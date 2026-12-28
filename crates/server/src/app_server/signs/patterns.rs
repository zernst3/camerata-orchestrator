//! How a call and a server are written, in the languages an inspection reads.

use std::sync::LazyLock;

use regex::Regex;

pub(super) fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of this file")
}

/// A request to a server, in the ways the common clients write it.
pub(super) static CALL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        \bfetch\s*[(<] | axios | XMLHttpRequest | HttpClient | \bky\b | superagent | \bgot\s*[.(]
        | \bofetch\b | \bwretch\b | \balova\b | \bneedle\b
        | \$http\b | \$fetch\b | use(?:Fetch|Fetcher|SWR|Query|Mutation)\b | createApi\b
        | EventSource | WebSocket | sendBeacon | \brequest\s*[<(]
        | (?:\$|\bjQuery)\.(?:ajax|get|post|getJSON|getScript)\b | \)\s*\.load\(\s*["'`]
        | \bhttp\.(?:get|post|put|patch|delete|request|Get|Post|PostForm|NewRequest\w*)\b
        | \b\w*[Cc]lient\.Do\(
        | \bhttpx\b | \brequests\.(?:get|post|put|patch|delete|request|Session)\b | urllib
        # `session.get("user")` reads a cookie, `session.get(url)` and `session.get(f"{BASE}/a")` call.
        | \bsession\.(?:post|put|patch|delete|request)\(
        | \bsession\.get\(\s*(?:[A-Za-z_][\w.]*\s*[,)+] | [rbf]?["'](?:https?: | / | \{))
        | \baiohttp\b | URLSession | Alamofire | Retrofit | OkHttp | \bDio\b | RestTemplate
        | HttpURLConnection | \bVolley\b | \b(?:String|JsonObject|JsonArray)Request\b
        | @(?:GET|POST|PUT|PATCH|DELETE|HTTP)\s*\(
        | WebClient | Faraday | Net::HTTP | HTTParty | Guzzle | curl_init | reqwest
        | functions\.invoke | httpsCallable | (?i:trpc|graphql) | gql` | ApolloClient
        | \bhx-(?:get|post|put|patch|delete)\b | <form\b[^>]*\baction\s*=
        | \b(?:form_with|form_for|form_tag|button_to)\b
        # A helper of the app: `api.get('/orders')`, `this.api.get('/orders')`, `callApi('/orders')`.
        | (?:^|[^@\w.])(?:\w+\.){0,3}
          \w*(?:[Aa]pi|API|[Cc]lient|[Hh]ttp|[Bb]ackend)\w*\s*(?:\.\s*\w+\s*)?(?:<[^>\n]*>)?\(\s*["'`]/
        "#,
    )
});

/// A server in JavaScript or TypeScript, where the word "route" alone also stands in every app
/// with pages.
pub(super) static SCRIPT_SERVER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        ["'](?:express|fastify|koa|hono|restify|polka|elysia|h3|hapi|micro|sails|itty-router
              |koa-router|@koa/router|@hapi/hapi|graphql-yoga|type-graphql|aws-lambda|@vercel/node
              |routing-controllers|tsoa|inversify-express-utils|moleculer-web|parse-server
              |serverless-http|@middy/core|nitropack[\w/]*|socket\.io|graphql-tools
              |@azure/functions|next/server|(?:@nestjs|@hono|@feathersjs|@loopback|@adonisjs)/[\w./-]+
              |(?:@ioc:Adonis|@strapi|@graphql-tools|@marblejs|@keystone-6)/[\w./-]+
              |@trpc/server[\w/-]*|@apollo/server[\w/-]*|apollo-server[\w-]*
              |firebase-functions[\w/]*|convex/server|encore\.dev/api)["']
        | \bcreateServer\s*\( | \b(?:Deno|Bun)\.serve\b | \bNextApiRe(?:quest|sponse)\b
        | \bexport\s+(?:async\s+)?(?:function|const)\s+(?:GET|POST|PUT|PATCH|DELETE)\b
        | \breq(?:uest)?\b\s*(?::[^,()]{1,80})?,\s*_?(?:res|response|reply)\b
        | \bdefineEventHandler\b | \bexports\.handler\b | \bexport\s+const\s+handler\b
        | \bexport\s+(?:default\s+)?(?:async\s+)?function\s+handler\b
        | \bcreateCoreController\b
        | \b(?:app|server|fastify|\w*[Rr]outer|routes?)\s*\.\s*
          (?:get|post|put|patch|delete|all|route)\s*\(\s*["'`]/
        "#,
    )
});

/// What may be a server in JavaScript or TypeScript and may be something else: a service worker, a
/// loader of a page.
pub(super) static SCRIPT_MAY_ANSWER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        \bserve\s*\( | addEventListener\(\s*["']fetch["'] | \bResponse\.json\s*\(
        | \bnew\s+Response\s*\(
        | \bexports\.\w+\s*=\s*(?:async\s*)?(?:function\b[^(]*)?\(?\s*
          (?:_?event|evt|req|request|ctx|context)\b
        | \bexport\s+(?:async\s+)?(?:function|const|let)\s+(?:loader|action)\b
        | \b(?:method|path)\s*:[^{}]{1,200}?\bhandler\s*:
        | \bresolvers\s*[:=] | \bQuery\s*:\s*\{ | \btypeDefs\b
        "#,
    )
});

/// A server in another language the inspection reads.
pub(super) static OTHER_SERVER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        [Rr]out(?:e|er|es|ing)\b | Router | Controller | Handle(?:r|Func)\b | urlpatterns | Blueprint
        | FastAPI | Flask | [Bb]ottle | [Ss]inatra | Grape::API | Slim\\
        | \bHttp(?:Get|Post|Put|Patch|Delete)\b | FastEndpoints
        | \bMap(?:Get|Post|Put|Patch|Delete)\b | @(?:Get|Post|Put|Patch|Delete|Request)Mapping
        | HttpServlet | \$_(?:GET|POST|REQUEST|SERVER)\b | php://input | wp_ajax_
        | \#\[(?:get|post|put|patch|delete)\( | ResponseWriter | ListenAndServe
        | warp::path | poem::
        | \.(?:get|post|put|patch|delete|GET|POST|PUT|PATCH|DELETE|Get|Post|Put|Patch|Delete)\(\s*["']/
        | \bdef\s+\w*handler\s*\( | http\.server | socketserver | serve_forever
        "#,
    )
});

/// A server in a language that is mostly used for apps with a screen, where "controller" is a word
/// of the screen.
pub(super) static SERVER_IN_AN_APP_LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        @(?:Get|Post|Put|Patch|Delete|Request)Mapping | @RestController | \brouting\s*\{
        | io\.ktor\.server | io\.micronaut\.http | io\.javalin | \bJavalin\b | org\.http4k
        | io\.vertx | (?:javax|jakarta)\.ws\.rs | @Path\(
        | \bimport\s+(?:Vapor|Hummingbird|Kitura|NIOHTTP1)\b
        | package:(?:shelf|dart_frog|serverpod|conduit|alfred|angel3)\w*/ | \bHttpServer\.bind\b
        "#,
    )
});

/// A file that describes the addresses of a server, or the functions a host runs as one.
pub(super) static DESCRIPTION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?mx) ^\s*\{?\s*"?(?:openapi|swagger)"?\s*: | AWS::(?:Serverless|ApiGateway|Lambda)\b "#,
    )
});

/// The packages of a server, as `package.json` names them.
pub(super) static SERVER_PACKAGES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?x)
        "(?:express|fastify|koa|hono|restify|polka|elysia|h3|micro|sails|@hapi/hapi|graphql-yoga
           |routing-controllers|tsoa|inversify-express-utils|moleculer-web|parse-server|socket\.io
           |serverless|serverless-http|@middy/core|nitropack|payload|@nestjs/core|@feathersjs/feathers
           |@loopback/core|@loopback/rest|@adonisjs/core|@strapi/strapi|@keystone-6/core
           |@apollo/server|apollo-server[\w-]*|@trpc/server|firebase-functions|@remix-run/node
           |@azure/functions|convex)"\s*:
        "#,
    )
});
