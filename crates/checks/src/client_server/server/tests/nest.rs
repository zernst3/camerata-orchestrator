use super::{lines, only, route, side};
use crate::client_server::server::Framework;

const IMPORTS: &str = "import { Controller, Get, Post, Put, Delete, All, Sse, Version, Body, Res, Module, VERSION_NEUTRAL, VersioningType, RequestMethod, applyDecorators, ValidationPipe, UseInterceptors } from '@nestjs/common';\nimport { NestFactory, RouterModule } from '@nestjs/core';\nimport { SwaggerModule } from '@nestjs/swagger';\n";

/// The start of an app with `setup` between its making and its `listen`.
fn main(setup: &str) -> String {
    format!("{IMPORTS}import {{ AppModule }} from './app.module';\nasync function bootstrap() {{ const app = await NestFactory.create(AppModule); {setup} await app.listen(3001); }}\nbootstrap();")
}

fn app(setup: &str, code: &str) -> Vec<String> {
    only(&[
        ("package.json", r#"{"dependencies":{"@nestjs/core":"11"}}"#),
        ("src/main.ts", &main(setup)),
        ("src/cats.controller.ts", &format!("{IMPORTS}{code}")),
    ])
}

const CATS: &str = "@Controller('cats') export class CatsController { @Get() all() {} @Get(':id') one() {} @Post('new') add() {} }";

#[test]
fn a_controller_and_its_methods_make_the_addresses() {
    assert_eq!(
        app("", CATS),
        ["GET /cats", "GET /cats/{value}", "POST /cats/new"]
    );
    assert_eq!(
        app(
            "",
            "@Controller() class A { @All(['a', 'b']) x() {} @Sse('events') y() {} helper() {} }"
        ),
        ["ANY /a", "ANY /b", "GET /events"]
    );
    assert_eq!(
        app(
            "",
            "@Controller({ path: ['a', 'b'] }) class A { @Delete() x() {} }"
        ),
        ["DELETE /a", "DELETE /b"]
    );
}

#[test]
fn a_class_that_is_no_controller_answers_nothing() {
    assert_eq!(
        app("", &format!("{CATS} class Other {{ @Get('x') a() {{}} }} @Injectable() class S {{ get() {{}} }}")),
        ["GET /cats", "GET /cats/{value}", "POST /cats/new"]
    );
    let other = side(&[(
        "a.ts",
        "import { Controller, Get } from 'my-form-library';\n@Controller('cats') class A { @Get() a() {} }",
    )]);
    assert!(other.services.is_empty(), "{other:?}");
}

#[test]
fn a_global_prefix_stands_before_every_address_but_the_left_out_ones() {
    let one = "@Controller() class A { @Get('cats') a() {} @Get('health') b() {} @Post('health') c() {} }";
    assert_eq!(
        app("app.setGlobalPrefix('api');", one),
        ["GET /api/cats", "GET /api/health", "POST /api/health"]
    );
    assert_eq!(
        app("app.setGlobalPrefix('api', { exclude: ['health'] });", one),
        ["GET /api/cats", "GET /health", "POST /health"]
    );
    assert_eq!(
        app("app.setGlobalPrefix('api', { exclude: [{ path: 'health', method: RequestMethod.GET }] });", one),
        ["GET /api/cats", "GET /health", "POST /api/health"]
    );
    // Which one is left out is not shown: both addresses count as answered.
    assert_eq!(
        app(
            "app.setGlobalPrefix('api', { exclude: [HEALTH] });",
            "@Controller() class A { @Get('cats') a() {} }"
        ),
        ["GET /api/cats", "GET /cats"]
    );
    assert_eq!(
        app(
            "app.setGlobalPrefix('api', { exclude: [':page'] });",
            "@Controller() class A { @Get('cats') a() {} }"
        ),
        ["GET /cats"],
        "a pattern leaves out what it matches"
    );
    assert_eq!(
        app("app.setGlobalPrefix(config.get('PREFIX'));", one),
        ["open /"]
    );
    assert_eq!(
        app(
            "if (x) { app.setGlobalPrefix('api'); }",
            "@Controller() class A { @Get('cats') a() {} }"
        ),
        ["GET /api/cats", "GET /cats"],
        "it may not be set"
    );
}

#[test]
fn a_script_that_never_listens_is_no_second_reading_of_the_app() {
    let seed = "import { NestFactory } from '@nestjs/core';\nasync function seed() { const app = await NestFactory.create(M); await app.get(S).run(); }\nseed();";
    let main = main("app.setGlobalPrefix('api');");
    let with = |files: &[(&str, &str)]| {
        let controller = format!("{IMPORTS}@Controller('cats') class A {{ @Get() a() {{}} }}");
        let mut all = vec![("src/cats.ts", controller.as_str())];
        all.extend(files);
        only(&all)
    };
    assert_eq!(
        with(&[("src/main.ts", &main), ("src/seed.ts", seed)]),
        ["GET /api/cats"]
    );
    // The only one there is: it is served in a way that is not shown.
    assert_eq!(with(&[("src/seed.ts", seed)]), ["GET /cats"]);
}

#[test]
fn a_version_stands_between_the_prefix_and_the_controller() {
    let code = "@Controller({ path: 'cats', version: '1' }) class A { @Get() a() {} @Version('2') @Get('b') b() {} @Version(VERSION_NEUTRAL) @Get('c') c() {} }";
    let plain = "@Controller('dogs') class B { @Get() a() {} }";
    let uri = "app.setGlobalPrefix('api'); app.enableVersioning({ type: VersioningType.URI });";
    assert_eq!(
        app(uri, code),
        ["GET /api/cats/c", "GET /api/v1/cats", "GET /api/v2/cats/b"]
    );
    assert_eq!(app(uri, plain), ["GET /api/dogs"]);
    assert_eq!(app("app.enableVersioning();", plain), ["GET /dogs"]);
    assert_eq!(
        app(
            "app.enableVersioning({ defaultVersion: ['1', '2'] });",
            plain
        ),
        ["GET /v1/dogs", "GET /v2/dogs"]
    );
    assert_eq!(
        app("app.enableVersioning({ type: VersioningType.URI, prefix: 'ver-', defaultVersion: '1' });", plain),
        ["GET /ver-1/dogs"]
    );
    assert_eq!(
        app("app.enableVersioning({ type: VersioningType.URI, prefix: false, defaultVersion: '1' });", plain),
        ["GET /1/dogs"]
    );
    // A version in a header does not change the address.
    assert_eq!(
        app(
            "app.enableVersioning({ type: VersioningType.HEADER, header: 'v' });",
            code
        ),
        ["GET /cats", "GET /cats/b", "GET /cats/c"]
    );
    assert_eq!(
        app("app.enableVersioning({ type: kind() });", plain),
        ["open /"]
    );
    assert_eq!(
        app(
            "app.setGlobalPrefix('api'); app.enableVersioning({ defaultVersion: V });",
            plain
        ),
        ["open /api"]
    );
    assert_eq!(app("", code), ["GET /cats", "GET /cats/b", "GET /cats/c"]);
}

#[test]
fn what_a_controller_does_not_show_opens_the_server_below_what_it_shows() {
    let open = |code: &str| app("app.setGlobalPrefix('api');", code);
    assert_eq!(
        open("@Controller(NAME()) class A { @Get('x') a() {} }"),
        ["open /api"]
    );
    assert_eq!(
        open("@Controller('cats') class A { @Get(name()) a() {} @Get('b') b() {} }"),
        ["GET /api/cats/b", "open /api/cats"]
    );
    assert_eq!(
        open("import { Crud } from '@nestjsx/crud';\n@Crud({}) @Controller('cats') class A { constructor(public service) {} }"),
        ["open /api/cats"]
    );
    assert_eq!(
        open("import { TypedRoute } from '@nestia/core';\n@Controller('cats') class A { @TypedRoute.Get('x') a() {} }"),
        ["open /api/cats"]
    );
    assert_eq!(
        open("import { Base } from 'some-package';\n@Controller('cats') class A extends Base { @Get('x') a() {} }"),
        ["GET /api/cats/x", "open /api/cats"]
    );
    // Decorators known to add no address, and those of the repository that hold none.
    assert_eq!(
        open("import { ApiTags } from '@nestjs/swagger';\nconst Roles = (r) => SetMetadata('roles', r);\n@ApiTags('x') @Controller('cats') class A { @Roles('a') @ApiTags('y') helper() {} @Get('x') @Roles('a') a() {} }"),
        ["GET /api/cats/x"]
    );
    assert_eq!(
        open("const Route = (p) => applyDecorators(Get(p), Other());\n@Controller('cats') class A { @Route('x') a() {} }"),
        ["open /api/cats"]
    );
}

#[test]
fn the_methods_of_a_base_class_are_inherited() {
    assert_eq!(
        app("", "class Base { @Get('list') list() {} }\n@Controller('cats') class A extends Base { @Get('x') a() {} }"),
        ["GET /cats/list", "GET /cats/x"]
    );
}

#[test]
fn a_module_may_stand_below_a_path_of_its_own() {
    let with = |routes: &str| {
        app(
            "",
            &format!(
                "@Controller('cats') class Cats {{ @Get() a() {{}} }}\n@Controller('dogs') class Dogs {{ @Get() a() {{}} }}\n@Controller('birds') class Birds {{ @Get() a() {{}} }}\n\
                 @Module({{ controllers: [Cats] }}) class CatsModule {{}}\n@Module({{ controllers: [Dogs] }}) class DogsModule {{}}\n@Module({{ controllers: [Birds], imports: [RouterModule.register({routes})] }}) class AppModule {{}}"
            ),
        )
    };
    assert_eq!(
        with("[{ path: 'admin', module: CatsModule, children: [{ path: 'sub', module: DogsModule }] }]"),
        ["GET /admin/cats", "GET /admin/sub/dogs", "GET /birds"]
    );
    assert_eq!(
        with("[{ path: P, module: CatsModule }]"),
        ["GET /birds", "GET /dogs", "open /"]
    );
    assert_eq!(
        with("routes()"),
        ["GET /birds", "GET /cats", "GET /dogs", "open /"]
    );
}

#[test]
fn a_module_of_a_package_may_answer_addresses_of_its_own() {
    let with = |import: &str, module: &str| {
        app(
            "app.setGlobalPrefix('api');",
            &format!("{import}\n{CATS}\n@Module({{ imports: [{module}] }}) class M {{}}"),
        )
        .into_iter()
        .filter(|l| l.starts_with("open"))
        .collect::<Vec<_>>()
    };
    let none: [String; 0] = [];
    assert_eq!(
        with(
            "import { ConfigModule } from '@nestjs/config';",
            "ConfigModule.forRoot({})"
        ),
        none
    );
    assert_eq!(
        with(
            "import { LoggerModule } from 'nestjs-pino';",
            "LoggerModule"
        ),
        none
    );
    assert_eq!(
        with("", "OtherModule"),
        ["open /"],
        "nobody knows what it is"
    );
    assert_eq!(with("class OtherModule {}", "OtherModule"), none);
    assert_eq!(
        with(
            "import { AdminModule } from '@adminjs/nestjs';",
            "AdminModule.createAdminAsync({})"
        ),
        ["open /"]
    );
    assert_eq!(
        with(
            "import { GraphQLModule } from '@nestjs/graphql';",
            "GraphQLModule.forRoot({})"
        ),
        ["open /api/graphql", "open /graphql"]
    );
}

#[test]
fn what_is_set_up_on_the_app_itself_is_read_as_on_express() {
    assert_eq!(
        app("app.use(helmet());", CATS).last().map(String::as_str),
        Some("open /")
    );
    assert_eq!(
        app("app.enableCors(); app.useGlobalPipes(new ValidationPipe()); const c = app.get(Config); app.useStaticAssets('public'); app.use((req, res, next) => next());", CATS),
        ["GET /cats", "GET /cats/{value}", "POST /cats/new"]
    );
    assert_eq!(
        app(
            "SwaggerModule.setup('docs', app, SwaggerModule.createDocument(app, config));",
            CATS
        ),
        [
            "GET /cats",
            "GET /cats/{value}",
            "POST /cats/new",
            "open /docs",
            "open /docs-json",
            "open /docs-yaml"
        ]
    );
    assert_eq!(
        app(
            "app.getHttpAdapter().get('/raw', (req, res) => { res.json({}); });",
            CATS
        ),
        ["? /cats", "? /cats/new", "? /cats/{value}", "open /"]
    );
    assert_eq!(
        app("", &format!("{CATS} export const consume = {{ configure(consumer) {{ consumer.apply(proxy()).forRoutes('x'); }} }};")),
        ["? /cats", "? /cats/new", "? /cats/{value}", "open /"]
    );
}

#[test]
fn a_middleware_class_is_judged_by_its_use() {
    let with = |body: &str| {
        app("", &format!("@Injectable() class Log {{ use(req, res, next) {{ {body} }} }}\n{CATS}\nclass M {{ configure(consumer) {{ consumer.apply(Log).forRoutes('*'); }} }}"))
    };
    assert_eq!(with("log(req.url); next();").len(), 3);
    assert_eq!(
        with("if (req.url === '/x') { return res.json({}); } next();")
            .last()
            .map(String::as_str),
        Some("open /")
    );
}

#[test]
fn the_fields_come_from_the_class_behind_the_body_when_it_is_checked() {
    let fields = |setup: &str, code: &str| {
        let found = route(&[
            ("package.json", r#"{"dependencies":{"@nestjs/core":"11"}}"#),
            ("src/main.ts", &main(setup)),
            ("src/a.ts", &format!("{IMPORTS}import {{ IsString, IsOptional, IsInt, ValidateIf }} from 'class-validator';\n{code}")),
        ]);
        let shown = |f: &crate::client_server::fields::Fields| {
            let names: Vec<&str> = f.names.iter().map(String::as_str).collect();
            format!("{}{}", names.join(" "), if f.complete { "" } else { " +" })
        };
        (shown(&found.needs), shown(&found.gives))
    };
    let dto = "class Base { @IsInt() size: number; }\nclass Dto extends Base { @IsString() name: string; @IsOptional() @IsString() note: string; @IsString() kind?: string; @IsString() from = 'a'; loose: string; }\nclass Cat { id: string; name: string; }\n";
    let handler = |result: &str, body: &str| {
        format!("{dto}@Controller('cats') class A {{ @Post() a(@Body() dto: Dto){result} {{ {body} }} }}")
    };
    let pipe = "app.useGlobalPipes(new ValidationPipe());";
    assert_eq!(
        fields(pipe, &handler(": Promise<Cat>", "return this.s.add(dto);")),
        // The type of the answer names fields and does not show that these are all.
        ("kind name size".into(), "id name +".into())
    );
    // Some requests are refused without it and others are not.
    assert_eq!(
        fields(pipe, "class Dto { @IsString() name: string; @ValidateIf((o) => o.x) @IsString() x: string; }\n@Controller('cats') class A { @Post() a(@Body() dto: Dto) {} }").0,
        "name +"
    );
    assert_eq!(
        fields("", &handler("", "return { a: 1, b };")),
        (" +".into(), "a b".into()),
        "nothing checks the body"
    );
    // An interceptor may wrap every answer.
    assert_eq!(
        fields(
            "app.useGlobalInterceptors(new Wrap());",
            &handler(": Cat", "")
        )
        .1,
        " +"
    );
    assert_eq!(
        fields(
            pipe,
            "@Controller('a') class A { @Post() a(@Body() dto: Unknown) { return this.x(); } }"
        ),
        (" +".into(), " +".into())
    );
    assert_eq!(
        fields(
            pipe,
            "@Controller('a') class A { @Post() a(@Body('name') name: string) { return []; } }"
        )
        .0,
        ""
    );
}

#[test]
fn a_nest_app_is_a_service_with_its_port() {
    let side = side(&[
        ("package.json", r#"{"dependencies":{"next":"16"}}"#),
        ("app/api/a/route.ts", "export function GET() {}"),
        (
            "api/package.json",
            r#"{"dependencies":{"@nestjs/core":"11"}}"#,
        ),
        ("api/src/main.ts", &main("")),
        ("api/src/cats.ts", &format!("{IMPORTS}{CATS}")),
    ]);
    assert_eq!(side.services.len(), 2, "{side:#?}");
    let nest = side.services.iter().find(|s| s.folder == "api").unwrap();
    assert!(nest.frameworks.contains(&Framework::Nest));
    assert!(nest.ports.contains(&3001));
    assert_eq!(lines(nest).len(), 3);
}

#[test]
fn a_damaged_controller_opens_its_server() {
    let found = app(
        "",
        &format!("{CATS}\n@Controller('x') class B {{ @Get('a' a() {{ }}"),
    );
    assert!(found.contains(&"open /".to_string()), "{found:?}");
}
