//! Names that differ only in their spelling: certain only when everything that may change them was
//! read (#1776).

use super::*;

/// An app and a server whose names for one address differ only in their spelling.
struct Spelled {
    /// Beside `src/orders.ts`, which calls `/orders/{}` in line 2.
    web: Vec<(&'static str, String)>,
    api: Vec<(&'static str, String)>,
    reads: &'static str,
    /// The lines of the address in the first file of `api`, and what it sends.
    lines: (usize, usize),
    gives: &'static str,
}

const PLAIN_HTTP: &str = "import axios from 'axios';
export const http = axios.create({ baseURL: process.env.API_URL });
";

const START_JS: &str = "const app = express();
require('./orders')(app);
app.listen(3000);
";

const START_PY: &str = "import orders

app = FastAPI()
app.include_router(orders.router)
";

/// An Express server that sends `dueDate` to an app that reads `due_date`.
fn in_javascript() -> Spelled {
    let route = "app.get('/orders/:id', (req, res) => {
  res.json({ id: 1, dueDate: 2 });
});
";
    Spelled {
        web: vec![("src/http.ts", PLAIN_HTTP.to_string())],
        api: vec![
            ("orders.js", route.to_string()),
            ("index.js", START_JS.to_string()),
        ],
        reads: "due_date",
        lines: (1, 3),
        gives: "dueDate",
    }
}

/// A FastAPI server that sends `due_date` to an app that reads `dueDate`.
fn in_python() -> Spelled {
    let route = "class Order(BaseModel):
    id: int
    due_date: str

@app.get('/orders/{id}', response_model=Order)
def order(id: int):
    return load(id)
";
    Spelled {
        web: vec![("src/http.ts", PLAIN_HTTP.to_string())],
        api: vec![
            ("orders.py", route.to_string()),
            ("main.py", START_PY.to_string()),
        ],
        reads: "dueDate",
        lines: (5, 7),
        gives: "due_date",
    }
}

impl Spelled {
    fn case(&self) -> Case {
        fn plain<'a>(files: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
            files.iter().map(|(p, t)| (*p, t.as_str())).collect()
        }
        let mut code = code("");
        let page = format!(
            "import {{ http }} from './http';
export const order = (id) => http.get(`/orders/${{id}}`).then((o) => [o.id, o.{}]);
",
            self.reads
        );
        more_files(&mut code, &[("src/orders.ts", &page)], &[]);
        more_files(&mut code, &plain(&self.web), &plain(&self.api));
        Case::of(code, |web, api| {
            let mut call = web[1].clone();
            call["address"] = json!("/orders/{}");
            call["path"] = json!("src/orders.ts");
            call["line"] = json!(2);
            call["end_line"] = json!(2);
            call["reads"] = names(&["id", self.reads]);
            web.push(call);
            let mut route = api[1].clone();
            route["address"] = json!("/orders/{}");
            route["path"] = json!(self.api[0].0);
            route["line"] = json!(self.lines.0);
            route["end_line"] = json!(self.lines.1);
            route["gives"] = names(&["id", self.gives]);
            api.push(route);
        })
    }

    /// Its answer, with what it says about the spelling.
    fn answers(&self, answer: &str, spelling: Value) -> Vec<Value> {
        let mut answers = right_answers();
        let mut one = answers[3].clone();
        one["n"] = json!(5);
        one["answer"] = json!(answer);
        one["severity"] = json!("high");
        one["call"]["address"] = json!("/orders/{}");
        one["call"]["reads"] = names(&["id", self.reads]);
        one["server"]["path"] = json!(format!("1-api/{}", self.api[0].0));
        one["server"]["line"] = json!(self.lines.0);
        one["server"]["end_line"] = json!(self.lines.1);
        one["server"]["address"] = json!("/orders/{}");
        one["server"]["gives"] = names(&["id", self.gives]);
        if !spelling.is_null() {
            one["spelling"] = spelling;
        }
        answers.push(one);
        answers
    }

    /// Where the names go out and come in, as a reviewer that finds no conversion names them.
    fn stays(&self) -> Value {
        json!({
            "stays": true,
            "app": { "path": "2-web/src/http.ts", "line": 2 },
            "server": { "path": format!("1-api/{}", self.api[0].0), "line": 2 },
        })
    }

    /// How the reviewer's answer ends when it also reads `files`, and what it is asked again.
    async fn ends(&self, answers: &[Value], files: &[&str]) -> (Ended, Vec<String>) {
        let case = self.case();
        let difference = &case.first.differences[4];
        assert_eq!(difference.names, [self.reads]);
        let mut steps = careful(answers);
        for file in files {
            steps.insert(1, read(file));
        }
        let (mut ended, _, asked) = look(&case, steps).await;
        (ended.remove(4), asked)
    }
}

#[tokio::test]
async fn names_that_differ_only_in_spelling_are_no_problem_without_a_place_that_rules_it_out() {
    for side in [in_javascript(), in_python()] {
        let text = side.case().sheet().text;
        let question = text.split("## Question 5").nth(1).unwrap();
        for word in ["spelling", side.reads, side.gives, "`spelling`"] {
            assert!(question.contains(word), "{word}: {question}");
        }
        let server = format!("1-api/{}", side.api[0].0);
        let start = format!("1-api/{}", side.api[1].0);
        let both = [start.as_str(), "2-web/src/http.ts", server.as_str()];
        // It names no place, one that does not exist, a blank line, or one it did not read.
        let mut nowhere = side.stays();
        nowhere["app"]["path"] = json!("2-web/src/nowhere.ts");
        let mut beyond = side.stays();
        beyond["server"]["line"] = json!(99);
        let mut one_side = side.stays();
        one_side.as_object_mut().unwrap().remove("app");
        let mut swapped = side.stays();
        swapped["app"] = swapped["server"].clone();
        for (spelling, files) in [
            (Value::Null, &both[..]),
            (nowhere, &both[..]),
            (beyond, &both[..]),
            (one_side, &both[..]),
            (swapped, &both[..]),
            (side.stays(), &both[2..]),
            // The file that starts the server is the one it left out.
            (side.stays(), &both[1..]),
        ] {
            let answers = side.answers("differ", spelling.clone());
            let (ended, asked) = side.ends(&answers, files).await;
            assert!(
                open(&ended).contains("spell"),
                "{spelling}: {}",
                open(&ended)
            );
            assert!(
                asked.iter().any(|a| a.starts_with("Question 5:")),
                "{spelling}: {asked:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_place_that_may_change_the_spelling_has_to_be_read_first() {
    let interceptor = "import axios from 'axios';
export const http = axios.create({ baseURL: process.env.API_URL });
http.interceptors.response.use((r) => ({ ...r, data: snakecaseKeys(r.data) }));
";
    let mut in_app = in_javascript();
    in_app.web = vec![("src/http.ts", PLAIN_HTTP.to_string())];
    in_app.web.push(("src/setup.ts", interceptor.to_string()));
    let mut in_settings = in_javascript();
    in_settings.api.push((
        "config/app.yml",
        "json:\n  property_naming: SNAKE_CASE\n".to_string(),
    ));
    let mut in_pydantic = in_python();
    in_pydantic.api.push((
        "base.py",
        "class Base(BaseModel):\n    model_config = ConfigDict(alias_generator=to_camel)\n"
            .to_string(),
    ));
    for (side, place) in [
        (in_app, "2-web/src/setup.ts"),
        (in_settings, "1-api/config/app.yml"),
        (in_pydantic, "1-api/base.py"),
    ] {
        let server = format!("1-api/{}", side.api[0].0);
        let start = format!("1-api/{}", side.api[1].0);
        let files = ["2-web/src/http.ts", server.as_str()];
        let answers = side.answers("differ", side.stays());
        let (ended, asked) = side.ends(&answers, &[&start, files[0], files[1]]).await;
        assert!(open(&ended).contains("spell"), "{}", open(&ended));
        let wanted = format!("{place} at line ");
        assert!(asked.iter().any(|a| a.contains(&wanted)), "{asked:?}");
        // It reads it and finds that the names are changed: no problem, whatever it answers.
        for answer in ["agree", "differ", "cannot_tell"] {
            let mut spelling = side.stays();
            spelling["stays"] = json!(false);
            let answers = side.answers(answer, spelling);
            let all = [files[0], files[1], &start, place];
            let (ended, _) = side.ends(&answers, &all).await;
            assert!(matches!(ended, Ended::Open(_)), "{answer}: {ended:?}");
        }
    }
}

#[tokio::test]
async fn a_real_spelling_mistake_is_a_problem_when_the_reviewer_shows_that_nothing_converts() {
    for side in [in_javascript(), in_python()] {
        let server = format!("1-api/{}", side.api[0].0);
        let start = format!("1-api/{}", side.api[1].0);
        let files = ["2-web/src/http.ts", server.as_str(), &start];
        let answers = side.answers("differ", side.stays());
        let (ended, asked) = side.ends(&answers, &files).await;
        assert_eq!(asked, Vec::<String>::new());
        let Ended::Confirmed(one) = ended else {
            panic!("{ended:?}");
        };
        assert_eq!(one.difference.names, [side.reads]);
        assert_eq!(one.severity, "medium", "the answer says high");
    }
}

#[tokio::test]
async fn a_converter_that_no_name_gives_away_has_to_be_read_first() {
    let http = "import axios from 'axios';
export const http = axios.create({ transformers: [] });
import { shape } from './shape';
export const load = (url) => http.get(url).then((r) => shape(r.data));
";
    for shape in [
        "const f = (k) => k.replace(/[A-Z]/g, (c) => '_' + c.toLowerCase());\n",
        "const f = (o) => Object.fromEntries(pairs(o));\n",
    ] {
        let mut side = in_javascript();
        side.web = vec![
            ("src/http.ts", http.to_string()),
            ("src/shape.ts", shape.to_string()),
        ];
        let answers = side.answers("differ", side.stays());
        let files = ["2-web/src/http.ts", "1-api/orders.js", "1-api/index.js"];
        let (ended, asked) = side.ends(&answers, &files).await;
        assert!(open(&ended).contains("spell"), "{shape}: {}", open(&ended));
        let wanted = "2-web/src/shape.ts at line 1";
        assert!(asked.iter().any(|a| a.contains(wanted)), "{asked:?}");
    }
}

#[tokio::test]
async fn the_place_in_the_app_has_to_be_on_the_way_of_the_call() {
    let side = in_javascript();
    let mut first_line = side.stays();
    first_line["app"] = json!({ "path": "2-web/src/orders.ts", "line": 1 });
    let mut elsewhere = side.stays();
    elsewhere["app"] = json!({ "path": "2-web/src/view.ts", "line": 1 });
    let mut the_call = side.stays();
    the_call["app"] = json!({ "path": "2-web/src/orders.ts", "line": 2 });
    let files = [
        "2-web/src/orders.ts",
        "2-web/src/http.ts",
        "2-web/src/view.ts",
        "1-api/orders.js",
        "1-api/index.js",
    ];
    for (spelling, is_right) in [(first_line, false), (elsewhere, false), (the_call, true)] {
        let answers = side.answers("differ", spelling.clone());
        let (ended, _) = side.ends(&answers, &files).await;
        assert_eq!(
            matches!(ended, Ended::Confirmed(_)),
            is_right,
            "{spelling}: {ended:?}"
        );
    }
}

/// How it ends when the reviewer reads only the two places it names and says "nothing converts".
async fn ends_after_two(side: &Spelled, server_line: usize) -> (Ended, Vec<String>) {
    let mut stays = side.stays();
    // The line that makes `http`: the last one of its file.
    stays["app"]["line"] = json!(side.web[0].1.lines().count());
    stays["server"]["line"] = json!(server_line);
    let server = format!("1-api/{}", side.api[0].0);
    let files = ["2-web/src/http.ts", server.as_str()];
    side.ends(&side.answers("differ", stays), &files).await
}

fn say(name: &str, ended: &(Ended, Vec<String>), wrong: &mut Vec<String>) {
    if matches!(ended.0, Ended::Confirmed(_)) {
        wrong.push(format!(
            "{name}: a certain problem, asked again for {:?}",
            ended.1
        ));
    }
}

#[tokio::test]
async fn a_converter_that_nobody_read_leaves_it_open() {
    let mut wrong = Vec::new();

    // 1. The most common one: the app maps the names by hand in a file of its own.
    let mut side = in_javascript();
    side.web = vec![
        (
            "src/http.ts",
            "import axios from 'axios';
import { toOrder } from './order';
export const http = { get: (url) => axios.get(url).then((r) => toOrder(r.data)) };
"
            .to_string(),
        ),
        (
            "src/order.ts",
            "export const toOrder = (r) => ({ id: r.id, due_date: r.dueDate });\n".to_string(),
        ),
    ];
    say(
        "mapper by hand",
        &ends_after_two(&side, 2).await,
        &mut wrong,
    );

    // 2. Express: the router is a file of its own, the server puts a wrapper around every answer.
    let mut side = in_javascript();
    side.api = vec![
        ("orders.js", "const router = express.Router();
router.get('/orders/:id', (req, res) => {
  res.json({ id: 1, dueDate: 2 });
});
module.exports = router;
".to_string()),
        ("app.js", "const shape = require('./shape');\nconst orders = require('./orders');\napp.use(shape);\napp.use(orders);\n".to_string()),
        ("shape.js", "module.exports = (req, res, next) => {
  const send = res.send.bind(res);
  res.send = (body) => send(Object.fromEntries(Object.entries(body).map(rename)));
  next();
};
".to_string()),
    ];
    side.lines = (2, 4);
    say(
        "Express app.use in another file",
        &ends_after_two(&side, 3).await,
        &mut wrong,
    );

    // 3. FastAPI: APIRouter in one file, the class of every answer in the main file.
    let mut side = in_python();
    side.api = vec![
        ("orders.py", "router = APIRouter()

class Order(BaseModel):
    id: int
    due_date: str

@router.get('/orders/{id}', response_model=Order)
def order(id: int):
    return load(id)
".to_string()),
        ("main.py", "from fastapi import FastAPI\nimport orders\nfrom answers import ApiAnswer\n\napp = FastAPI(default_response_class=ApiAnswer)\napp.include_router(orders.router)\n".to_string()),
        ("answers.py", "class ApiAnswer(JSONResponse):\n    def render(self, content):\n        return dumps({outside(k): v for k, v in content.items()})\n".to_string()),
    ];
    side.lines = (7, 9);
    say(
        "FastAPI default_response_class",
        &ends_after_two(&side, 8).await,
        &mut wrong,
    );

    // 4. NestJS: a global interceptor in main.ts.
    let mut side = in_javascript();
    side.api = vec![
        ("orders.js", in_javascript().api[0].1.clone()),
        ("main.ts", "import { AnswerInterceptor } from './answer';\nconst nest = await NestFactory.create(AppModule);\nnest.useGlobalInterceptors(new AnswerInterceptor());\n".to_string()),
        ("answer.ts", "import { shape } from './shape';\nexport class AnswerInterceptor {\n  intercept(context, next) {\n    return next.handle().pipe(map((data) => shape(data)));\n  }\n}\n".to_string()),
        ("shape.ts", "export const shape = (o) => Object.fromEntries(Object.entries(o).map(outside));\n".to_string()),
    ];
    say(
        "NestJS useGlobalInterceptors",
        &ends_after_two(&side, 2).await,
        &mut wrong,
    );

    // 5. Many definitions named `data` in front of `http`: the way ends after 120 places.
    let mut side = in_javascript();
    let barrel: String = (0..130)
        .map(|n| format!("export * from './part{n}';\n"))
        .collect();
    side.web = vec![
        (
            "src/http.ts",
            "import { all } from './ui';
import { shape } from './shape';
export const http = { get: (url) => { const data = all(url); return shape(data); } };
"
            .to_string(),
        ),
        (
            "src/shape.ts",
            "export const shape = (o) => Object.fromEntries(pairs(o));\n".to_string(),
        ),
    ];
    let few = ends_after_two(&side, 2).await;
    assert!(
        few.1.iter().any(|a| a.contains("shape.ts at line 1")),
        "without the barrel the converter is found: {few:?}"
    );
    side.web.push(("src/ui/index.ts", barrel));
    for n in 0..130 {
        let path: &'static str = Box::leak(format!("src/ui/part{n}.ts").into_boxed_str());
        side.web.push((
            path,
            format!("const data = {n};\nexport const part{n} = data;\n"),
        ));
    }
    say(
        "more than 120 places on the way",
        &ends_after_two(&side, 2).await,
        &mut wrong,
    );

    // 6. ASP.NET Core: camelCase is the default, no line says so.
    let mut side = in_javascript();
    side.reads = "dueDate";
    side.gives = "DueDate";
    side.api = vec![(
        "OrdersController.cs",
        "[HttpGet(\"/orders/{id}\")]
public IActionResult Get(int id) {
  return Ok(new { id = 1, DueDate = 2 });
}
"
        .to_string(),
    )];
    side.lines = (1, 4);
    say(
        "ASP.NET Core default",
        &ends_after_two(&side, 3).await,
        &mut wrong,
    );

    assert!(
        wrong.is_empty(),
        "WRONG {}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[tokio::test]
async fn a_limit_that_is_reached_is_named_with_its_number() {
    // A Java server with 41 fields that have a name of their own, none of them on the way.
    let mut side = in_javascript();
    let fields: String = (0..41)
        .map(|n| format!("  @JsonProperty(\"f{n}\") String f{n};\n"))
        .collect();
    side.api.push((
        "Unrelated.java",
        format!("class Unrelated {{\n{fields}}}\n"),
    ));
    let (ended, _) = ends_after_two(&side, 2).await;
    // 41 lines on the way that only touch texts.
    let mut other = in_javascript();
    let texts: String = (0..41)
        .map(|n| format!("export const t{n} = (s) => s.toLowerCase();\n"))
        .collect();
    other.web = vec![
        (
            "src/http.ts",
            format!("import {{ t1 }} from './texts';\n{}", PLAIN_HTTP),
        ),
        ("src/texts.ts", texts),
    ];
    let mut stays = other.stays();
    stays["app"]["line"] = json!(3);
    let files = ["2-web/src/http.ts", "2-web/src/texts.ts", "1-api/orders.js"];
    let (far, _) = other.ends(&other.answers("differ", stays), &files).await;
    for one in [&ended, &far] {
        let why = open(one);
        assert!(why.contains("more than 40"), "{why}");
    }
}

/// One converter of a library as it stands in an app or a server.
struct Converter {
    what: &'static str,
    web: Vec<(&'static str, &'static str)>,
    api: Vec<(&'static str, &'static str)>,
    /// The lines of the address in the first file of `api`, when it is not the usual one.
    lines: Option<(usize, usize)>,
    /// The file that converts.
    file: &'static str,
}

/// Code of the server beside the usual one.
fn beside(what: &'static str, file: &'static str, text: &'static str) -> Converter {
    let (web, api) = (Vec::new(), vec![(file, text)]);
    Converter {
        what,
        web,
        api,
        lines: None,
        file,
    }
}

/// The converters of common libraries. No list of signs has to know them: each stands on a line
/// with the other spelling, or where the server starts, or on the way of the request.
fn converters() -> Vec<Converter> {
    let py = |what, file, text| {
        let route = "from models import Order

@app.get('/orders/{id}', response_model=Order)
def order(id: int):
    return {'dueDate': 1, **outside(load(id))}
";
        let api = vec![("orders.py", route), (file, text)];
        Converter {
            what,
            web: Vec::new(),
            api,
            lines: Some((3, 5)),
            file,
        }
    };
    let main = "import orders
from shape import Shape
app = FastAPI()
app.add_middleware(Shape)
";
    let mut shape = py(
        "inflection",
        "shape.py",
        "class Shape:
    def out(self, data):
        return {inflection.underscore(k): v for k, v in data.items()}
",
    );
    shape.api.push(("main.py", main));
    let rails = Converter {
        what: "Rails deep_transform",
        web: Vec::new(),
        api: vec![
            (
                "app/controllers/orders_controller.rb",
                "class OrdersController < ApplicationController
  get '/orders/:id' do
    render json: { id: 1, dueDate: 2 }
  end
end
",
            ),
            (
                "app/controllers/application_controller.rb",
                "class ApplicationController
  def render(params)
    super params.deep_transform_keys!(&:underscore)
  end
end
",
            ),
        ],
        lines: Some((2, 4)),
        file: "app/controllers/application_controller.rb",
    };
    let laravel = Converter {
        what: "Laravel Str",
        web: Vec::new(),
        api: vec![
            (
                "routes/api.php",
                "Route::get('/orders/{id}', function ($id) {
    return ['id' => 1, 'dueDate' => 2];
});
",
            ),
            (
                "bootstrap/app.php",
                "return Application::configure()
    ->map(fn ($key, $value) => [Str::camel($key) => $value]);
",
            ),
        ],
        lines: Some((1, 3)),
        file: "bootstrap/app.php",
    };
    let olive_branch = Converter {
        what: "olive_branch",
        web: Vec::new(),
        api: vec![
            rails.api[0],
            (
                "config/application.rb",
                "  config.middleware.use OliveBranch::Middleware, inflection: \"camel\"\n",
            ),
        ],
        lines: rails.lines,
        file: "config/application.rb",
    };
    let web = |what, file, text| {
        let http = "import axios from 'axios';
import { out } from './out';
export const http = { get: (url) => axios.get(url).then((r) => out(r.data)) };
";
        let web = vec![("src/http.ts", http), (file, text)];
        Converter {
            what,
            web,
            api: Vec::new(),
            lines: None,
            file,
        }
    };
    vec![
        beside("kotlinx.serialization", "a/Order.kt", "  @SerialName(\"due_date\") val dueDate: String,"),
        beside("Newtonsoft", "Order.cs", "  [JsonProperty(\"due_date\")] public string DueDate { get; set; }"),
        beside(
            "System.Text.Json",
            "Program.cs",
            "var builder = WebApplication.CreateBuilder(args);
options.JsonSerializerOptions.PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower;
",
        ),
        py("msgspec", "models.py", "class Order(msgspec.Struct, rename=\"camel\"):\n    id: int\n"),
        py("Litestar", "models.py", "class Order(DTO):\n    config = DTOConfig(rename_strategy=\"camel\")\n"),
        py("dataclasses-json", "models.py", "@dataclass_json(letter_case=LetterCase.CAMEL)\nclass Order:\n    id: int\n"),
        beside("flask-restx", "order.py", "    'dueDate': fields.String(attribute='due_date'),"),
        beside("marshmallow attribute", "order.py", "    dueDate = fields.Date(attribute=\"due_date\")"),
        shape,
        laravel,
        beside("Laravel resource", "OrderResource.php", "            'dueDate' => $this->due_date,"),
        olive_branch,
        rails,
        beside("Swift CodingKeys", "Order.swift", "  case dueDate = \"due_date\""),
        web(
            "Dart json_serializable",
            "src/out.ts",
            "@JsonSerializable(fieldRename: FieldRename.snake)\nexport class out {}\n",
        ),
        beside("Jackson strategy", "a.java", "@JsonNaming(PropertyNamingStrategies.SnakeCaseStrategy.class)"),
        beside("Go tag", "a.go", "  DueDate string `json:\"due_date\"`"),
        web("OpenAPI generator", "src/gen/Order.ts", "        'due_date': json['dueDate'],"),
        web("a mapper by hand", "src/order.ts", "export const toOrder = (r) => ({ due_date: r.dueDate });"),
        web(
            "ts-case-convert",
            "src/out.ts",
            "import { objectToSnake } from 'ts-case-convert';\nexport const out = (o) => objectToSnake(o);\n",
        ),
    ]
}

#[tokio::test]
async fn the_converters_of_common_libraries_are_never_overlooked() {
    let mut overlooked = Vec::new();
    for one in converters() {
        let mut side = in_javascript();
        let owned = |files: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
            files.iter().map(|(p, t)| (*p, t.to_string())).collect()
        };
        if !one.web.is_empty() {
            side.web = owned(&one.web);
        }
        match one.lines {
            Some(lines) => {
                side.api = owned(&one.api);
                side.lines = lines;
                if !side.api.iter().any(|(path, _)| path.starts_with("main")) {
                    let start = "import orders\napp = FastAPI()\n".to_string();
                    side.api.push(("main.py", start));
                }
            }
            None => side.api.extend(owned(&one.api)),
        }
        // It reads all but the file that converts, and says that nothing does.
        let mut stays = side.stays();
        stays["app"]["line"] = json!(side.web[0].1.lines().count());
        stays["server"]["line"] = json!(side.lines.1 - 1);
        let mut files: Vec<String> = Vec::new();
        files.extend(side.web.iter().map(|(path, _)| format!("2-web/{path}")));
        files.extend(side.api.iter().map(|(path, _)| format!("1-api/{path}")));
        files.retain(|path| !path.ends_with(one.file));
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let (ended, asked) = side.ends(&side.answers("differ", stays), &files).await;
        let is_named = matches!(&ended, Ended::Open(why) if why.contains(one.file))
            && asked.iter().any(|a| a.contains(one.file));
        if !is_named {
            overlooked.push(format!("{}: {ended:?}, asked {asked:?}", one.what));
        }
    }
    assert!(overlooked.is_empty(), "{}", overlooked.join("\n"));
}

/// Without the file that starts the server nobody knows what stands around its answers.
#[tokio::test]
async fn a_server_whose_start_is_not_found_leaves_it_open() {
    let mut side = in_javascript();
    side.api.truncate(1);
    let files = ["2-web/src/http.ts", "1-api/orders.js"];
    let (ended, _) = side
        .ends(&side.answers("differ", side.stays()), &files)
        .await;
    let why = open(&ended);
    assert!(
        why.contains("the file that starts the server was not found"),
        "{why}"
    );
}

/// ASP.NET Core writes camelCase by itself: read or not, nothing in the code shows it.
#[tokio::test]
async fn names_that_differ_in_case_only_stay_open_where_the_framework_changes_it() {
    let mut side = in_javascript();
    (side.reads, side.gives) = ("dueDate", "DueDate");
    let controller = "[HttpGet(\"/orders/{id}\")]
public IActionResult Get(int id) {
  return Ok(new { id = 1, DueDate = 2 });
}
";
    side.api = vec![
        ("OrdersController.cs", controller.to_string()),
        (
            "Program.cs",
            "var app = WebApplication.CreateBuilder(args).Build();\n".to_string(),
        ),
    ];
    side.lines = (1, 4);
    let mut stays = side.stays();
    stays["server"]["line"] = json!(3);
    let files = [
        "2-web/src/http.ts",
        "1-api/OrdersController.cs",
        "1-api/Program.cs",
    ];
    let (ended, _) = side.ends(&side.answers("differ", stays), &files).await;
    assert!(
        open(&ended).contains("upper and lower case"),
        "{}",
        open(&ended)
    );
}
