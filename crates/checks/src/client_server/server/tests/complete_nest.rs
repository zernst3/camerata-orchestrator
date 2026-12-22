//! Nest: a list of fields that is called complete is complete, and an address that is listed is
//! answered. What is refused and which address answers was asked of the real Nest 12.7.4 with
//! class-validator 0.15.1 on 2026-12-22.

use super::fields::shown;
use super::{only, route};

const IMPORTS: &str = "import { Controller, Get, Post, Body, Query, Param, Res, Module, UploadedFile, UseInterceptors, ValidationPipe, forwardRef, BadRequestException, NotFoundException, applyDecorators } from '@nestjs/common';\nimport { NestFactory } from '@nestjs/core';\nimport { IsString, IsOptional, IsInt, ValidateIf } from 'class-validator';\nimport { ConfigModule } from '@nestjs/config';\n";

fn files(create: &str, setup: &str, code: &str) -> String {
    format!("{IMPORTS}{code}\nasync function start() {{ const app = await NestFactory.create({create}); {setup} await app.listen(3000); }}\nstart();")
}

/// The addresses of an app whose module is `AppModule`.
fn app(code: &str) -> Vec<String> {
    only(&[("main.ts", &files("AppModule", "", code))])
}

/// The fields of the only address of a controller.
fn fields(setup: &str, code: &str) -> (String, String) {
    let code = format!("{code}\n@Module({{ controllers: [A] }}) class AppModule {{}}");
    let found = route(&[("main.ts", &files("AppModule", setup, &code))]);
    (shown(&found.needs), shown(&found.gives))
}

const PIPE: &str = "app.useGlobalPipes(new ValidationPipe());";

/// What a body of the class `D` needs.
fn needs(classes: &str) -> String {
    fields(
        PIPE,
        &format!("{classes}\n@Controller('a') class A {{ @Post() x(@Body() d: D) {{ return {{ id: 1 }}; }} }}"),
    )
    .0
}

#[test]
fn a_question_mark_lets_no_field_be_left_out() {
    for (properties, expected) in [
        (
            "@IsString() name: string; @IsString() nick?: string;",
            "name nick",
        ),
        (
            "@IsString() name: string; @IsOptional() @IsString() nick?: string;",
            "name",
        ),
        ("@IsString() name: string; nick?: string;", "name"),
        ("@IsString() name = 'a';", ""),
        ("@IsString() name: string = undefined;", "name"),
        ("@IsString() name: string = null;", "name"),
        ("@IsString() name!: string;", "name"),
        // It is needed for some requests.
        (
            "@ValidateIf((o) => o.x) @IsString() name: string;",
            " and more",
        ),
        (
            "@IsOptional({ groups: ['a'] }) @IsString() name: string;",
            " and more",
        ),
    ] {
        assert_eq!(
            needs(&format!("class D {{ {properties} }}")),
            expected,
            "{properties}"
        );
    }
}

#[test]
fn the_rules_of_a_base_class_hold_for_a_property_that_is_written_again() {
    let base =
        "class B { @IsString() a: string; }\nclass O { @IsOptional() @IsString() a: string; }\n";
    for (class, expected) in [
        ("class D extends B { a: string; }", "a"),
        ("class D extends B { @IsOptional() a: string; }", ""),
        ("class D extends O { @IsString() a: string; }", ""),
        ("class D extends B { @IsString() a: string; }", "a"),
        ("class D extends B { a: string = 'x'; }", ""),
        ("class D extends B { @Own() a: string; }", " and more"),
    ] {
        assert_eq!(needs(&format!("{base}{class}")), expected, "{class}");
    }
    // The default may be gone when the property is written again.
    assert_eq!(
        needs("class B { @IsString() a = 'x'; }\nclass D extends B { a: string; }"),
        " and more"
    );
}

#[test]
fn a_method_that_is_written_again_takes_the_place_of_the_one_of_the_base() {
    let base = "abstract class B { @Get('list') list() { return { a: 1 } } @Get('one') one() { return { b: 1 } } }\n";
    let with = |class: &str| {
        app(&format!(
            "{base}{class}\n@Module({{ controllers: [A] }}) class AppModule {{}}"
        ))
    };
    assert_eq!(
        with("@Controller('a') class A extends B { list() { return { c: 1 } } @Get('one') one() { return { d: 1 } } }"),
        ["GET /a/one"]
    );
    assert_eq!(
        with("@Controller('a') class A extends B { @Get('new') more() {} }"),
        ["GET /a/list", "GET /a/new", "GET /a/one"]
    );
    // Neither of these takes the place of a method.
    assert_eq!(
        with("@Controller('a') class A extends B { static list() {} one(): any; }"),
        ["GET /a/list", "GET /a/one"]
    );
    // One in between counts as well.
    assert_eq!(
        with("abstract class M extends B { list() {} }\n@Controller('a') class A extends M {}"),
        ["GET /a/one"]
    );
    // The name is not shown.
    assert!(with("@Controller('a') class A extends B { [NAME]() {} }").contains(&"open /a".into()));
    let one = "abstract class B { @Get('one') one() { return { b: 1 } } }\n";
    let gives = |class: &str| fields("", &format!("{one}{class}")).1;
    assert_eq!(
        gives("@Controller('a') class A extends B { @Get('one') one() { return { d: 1 } } }"),
        "d"
    );
    assert_eq!(gives("@Controller('a') class A extends B {}"), "b");
    // The address stays and another function answers.
    assert_eq!(
        gives("@Controller('a') class A extends B { one = () => ({ own: 1 }) }"),
        " and more"
    );
}

#[test]
fn a_controller_that_no_module_reaches_is_not_known_to_answer() {
    let two = "@Controller('a') class A { @Get() x() {} }\n@Controller('gone') class G { @Get() g() {} @Post(':id') p() {} }\n";
    let with = |modules: &str| app(&format!("{two}{modules}"));
    let gone = ["GET /a", "open /gone", "open /gone/{value}"];
    let both = ["GET /a", "GET /gone", "POST /gone/{value}"];
    for modules in [
        "@Module({ controllers: [A] }) class AppModule {}",
        "@Module({ controllers: [G] }) class Lost {}\n@Module({ controllers: [A] }) class AppModule {}",
        "@Module({ controllers: [A], imports: [ConfigModule.forRoot({ isGlobal: true })] }) class AppModule {}",
        "@Module({ controllers: [A], imports: [Empty] }) class AppModule {}\n@Module({}) class Empty {}",
    ] {
        assert_eq!(with(modules), gone, "{modules}");
    }
    for modules in [
        "@Module({ controllers: [A, G] }) class AppModule {}",
        "@Module({ controllers: [G] }) class M {}\n@Module({ controllers: [A], imports: [M] }) class AppModule {}",
        "@Module({ controllers: [G] }) class M {}\n@Module({ controllers: [A], imports: [forwardRef(() => M)] }) class AppModule {}",
        "@Module({ controllers: [G] }) class M {}\n@Module({ imports: [M] }) class N {}\n@Module({ controllers: [A], imports: [cond ? N : A] }) class AppModule {}",
        "@Module({ controllers: [G] }) class Base {}\n@Module({ imports: [] }) class M extends Base {}\n@Module({ controllers: [A], imports: [M] }) class AppModule {}",
        "@Module({}) class M { static forRoot() { return { module: M, controllers: [G] }; } }\n@Module({ controllers: [A], imports: [M.forRoot()] }) class AppModule {}",
        "@Module({}) class M {}\n@Module({ controllers: [A], imports: [{ module: M, controllers: [G] }] }) class AppModule {}",
        "const all = [G];\n@Module({ controllers: [A, ...all] }) class AppModule {}",
        // What is not shown keeps every controller.
        "@Module({ controllers: list() }) class AppModule {}",
        "@Module({ controllers: [A, ...more()] }) class AppModule {}",
        "@Module({ controllers: [A], imports: [...OTHERS] }) class AppModule {}",
        "@Module({ controllers: [A], imports: [make()] }) class AppModule {}\nfunction make() { return build(); }",
        "@Module(options) class AppModule {}",
        "@Own() class AppModule {}",
        "@Module({ controllers: [A] }) class AppModule extends mixin() {}",
        "@Module({ controllers: [A], imports: [ConfigModule.forRoot({ with: [G] })] }) class AppModule {}",
    ] {
        let found = with(modules);
        assert!(both.iter().all(|line| found.contains(&(*line).to_string())), "{modules}: {found:?}");
    }
    // The start is given something that is not shown.
    let start = files(
        "await root()",
        "",
        &format!("{two}@Module({{ controllers: [A] }}) class AppModule {{}}"),
    );
    assert_eq!(only(&[("main.ts", &start)]), both);
}

#[test]
fn the_path_of_a_module_that_is_not_reached_does_not_count() {
    let code = "@Controller('a') class A { @Get() x() {} }\n@Module({ controllers: [A] }) class Lost {}\n@Module({ controllers: [A], imports: [RouterModule.register([{ path: 'admin', module: Lost }])] }) class AppModule {}";
    let source =
        files("AppModule", "", code).replace("{ NestFactory }", "{ NestFactory, RouterModule }");
    assert_eq!(only(&[("main.ts", &source)]), ["GET /a"]);
}

#[test]
fn a_refusal_in_the_method_that_names_another_field_may_ask_for_more() {
    let dto = "class D { @IsString() name: string; @IsOptional() @IsString() note?: string; }\n";
    let with = |parameters: &str, body: &str| {
        fields(PIPE, &format!("{dto}@Controller('a') class A {{ @Post(':id') x({parameters}) {{ {body} return {{ id: 1 }}; }} }}")).0
    };
    let d = "@Body() d: D";
    for (parameters, body, expected) in [
        ("@Body('name') n: string", "if (!n) throw new BadRequestException('no');", " and more"),
        ("@Query('q') q: string", "if (!q) throw new BadRequestException('no');", " and more"),
        (d, "if (!d.note) throw new BadRequestException('no');", "name and more"),
        (d, "if (!d.note) { throw new BadRequestException('no'); }", "name and more"),
        (d, "if (d.note) { return { id: 2 }; } throw new BadRequestException('no');", "name and more"),
        (d, "const { note } = d; if (!note) throw new BadRequestException('no');", "name and more"),
        (d, "const { note: text } = d; if (!text) throw new BadRequestException('no');", "name and more"),
        (d, "if (isBad(d)) throw new BadRequestException('no');", "name and more"),
        (d, "d.note.split(',').forEach((one) => { if (!one) throw new BadRequestException('no'); });", "name and more"),
        (d, "switch (d.note) { case 'a': break; default: throw new BadRequestException('no'); }", "name and more"),
        (d, "try { read(d.note); } catch (e) { throw new BadRequestException('no'); }", "name and more"),
        ("@Body() d: D, @Res() res", "if (!d.note) { res.status(400).json({}); return; }", "name and more"),
        ("@UploadedFile() file", "if (!file) throw new BadRequestException('no');", " and more"),
        // What it asks for is in the list, or it is no field of the body or the query.
        (d, "if (d.name === 'x') throw new BadRequestException('no');", "name"),
        (d, "const found = await this.all.find(d.name); if (!found) throw new NotFoundException();", "name"),
        (d, "const { name } = d; if (!name) throw new BadRequestException('no');", "name"),
        ("@Body() d: D, @Param('id') id: string", "if (!this.all[id]) throw new NotFoundException();", "name"),
        // It refuses nothing.
        (d, "if (d.note) this.log(d.note);", "name"),
        ("@Body('name') n: string", "", ""),
    ] {
        assert_eq!(with(parameters, body), expected, "({parameters}) {body}");
    }
}

#[test]
fn a_pipe_that_is_not_read_may_refuse_a_single_field() {
    let one =
        "@Controller('a') class A { @Post() x(@Body('name') n: string) { return { id: 1 }; } }";
    assert_eq!(fields("", one).0, "");
    assert_eq!(fields(PIPE, one).0, "");
    assert_eq!(fields("app.useGlobalPipes(new Own());", one).0, " and more");
}

#[test]
fn a_check_of_the_query_may_refuse_a_request() {
    let dto = "class Q { @IsString() page: string; }\n";
    let with = |setup: &str, parameter: &str| {
        fields(setup, &format!("{dto}@Controller('a') class A {{ @Get() x({parameter}) {{ return {{ id: 1 }}; }} }}")).0
    };
    assert_eq!(with(PIPE, "@Query('page') p: string"), "");
    assert_eq!(with("", "@Query() q: Q"), "");
    assert_eq!(with(PIPE, "@Query() q: Q"), " and more");
    assert_eq!(
        with("", "@Query('page', ParseIntPipe) p: number"),
        " and more"
    );
}

#[test]
fn errors_that_are_collected_first_and_refused_afterwards_are_seen() {
    let dto = "class D { @IsString() name: string; @IsOptional() @IsString() note?: string; }\n";
    let with = |start: &str, condition: &str, change: &str, last: &str| {
        fields(PIPE, &format!("{dto}@Controller('a') class A {{ @Post() x(@Body() d: D) {{ {start} if ({condition}) {change} if ({last}) throw new BadRequestException('no'); return {{ id: 1 }}; }} }}")).0
    };
    for (start, change, last) in [
        (
            "const errors: string[] = [];",
            "errors.push('note');",
            "errors.length",
        ),
        (
            "const errors: any = {};",
            "{ errors.note = 'x'; }",
            "Object.keys(errors).length",
        ),
        ("let ok = true;", "ok = false;", "!ok"),
        ("let error;", "error = 'note missing';", "error"),
        ("let count = 0;", "count += 1;", "count > 0"),
        ("let count = 0;", "count++;", "count > 0"),
    ] {
        assert_eq!(
            with(start, "!d.note", change, last),
            "name and more",
            "{change}"
        );
        // What it asks for is in the list.
        assert_eq!(
            with(start, "d.name === 'x'", change, last),
            "name",
            "{change}"
        );
        // Nothing is refused because of the name that changes.
        assert_eq!(with(start, "!d.note", change, "other"), "name", "{change}");
    }
}

#[test]
fn a_list_of_a_module_that_is_changed_later_is_not_shown() {
    let with = |setup: &str| {
        let code = format!("@Controller('g') class G {{ @Get() g() {{}} }}\n@Module({{ controllers: [G] }}) class M {{}}\n@Controller('a') class A {{ @Get() x() {{}} }}\n{setup}");
        let source = files("AppModule", "", &code)
            .replace("{ NestFactory }", "{ NestFactory, RouterModule }");
        only(&[("main.ts", &source)])
    };
    let list = "const imports = [RouterModule.register([{ path: 'p', module: M }])];";
    let app = "@Module({ controllers: [A], imports }) class AppModule {}";
    for change in [
        "imports.push(M);",
        "if (process.env.X) imports.push(M);",
        "imports[1] = M;",
        "fill(imports);",
    ] {
        assert_eq!(
            with(&format!("{list}\n{change}\n{app}")),
            ["GET /a", "GET /p/g"],
            "{change}"
        );
    }
    // Nest and a call that only reads leave the list as it is.
    for same in ["", "log(imports.length); imports.map(f);"] {
        assert_eq!(
            with(&format!("{list}\n{same}\n{app}")),
            ["GET /a", "open /g"],
            "{same}"
        );
    }
    // The same for the list of the controllers.
    let of = |change: &str| {
        with(&format!(
            "const controllers = [A];\n{change}\n@Module({{ controllers }}) class AppModule {{}}"
        ))
    };
    assert_eq!(of("controllers.push(G);"), ["GET /a", "GET /g"]);
    assert_eq!(of(""), ["GET /a", "open /g"]);
}
