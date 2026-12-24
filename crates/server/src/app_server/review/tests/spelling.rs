//! Names that differ only in their spelling: never certain, always for a person (#1776).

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

/// The row a person decides on.
fn held(ended: &Ended) -> (&str, &str, String) {
    let Ended::Confirmed(one) = ended else {
        panic!("{ended:?}");
    };
    let held = one.held.as_ref().expect("it is never certain");
    (
        &one.difference.names[0],
        &one.severity,
        held.in_words("The call and the address of the server"),
    )
}

#[tokio::test]
async fn a_difference_of_spelling_alone_is_held_whatever_was_read_and_answered() {
    for side in [in_javascript(), in_python()] {
        let server = format!("1-api/{}", side.api[0].0);
        let start = format!("1-api/{}", side.api[1].0);
        for answer in ["differ", "agree", "cannot_tell"] {
            for files in [&[][..], &["2-web/src/http.ts", &server, &start][..]] {
                let answers = side.answers(answer, Value::Null);
                let (ended, asked) = side.ends(&answers, files).await;
                assert_eq!(asked, Vec::<String>::new());
                let (name, severity, words) = held(&ended);
                assert_eq!(
                    (name, severity),
                    (side.reads, "medium"),
                    "the answer says high"
                );
                let place = format!("`{}` line ", side.api[1].0);
                let left = words.split("were not read").nth(1).unwrap_or("");
                assert_eq!(left.contains(&place), files.is_empty(), "{answer}: {words}");
            }
        }
    }
}

/// The converters of the fourth review that a whole reading of the code missed.
#[tokio::test]
async fn a_converter_that_nobody_sees_never_makes_a_difference_certain() {
    let tidy = "export const tidy = (o) => pairs(o).map(([k, v]) => [split(k).join('_'), v]);\n";
    for (in_web, names_it, path, text) in [
        (
            true,
            true,
            "src/main.tsx",
            "window.fetch = async (...all) => again(await real(...all));\n",
        ),
        (
            true,
            false,
            "src/setup.ts",
            "import client from './http';\nshape(client);\n",
        ),
        (
            false,
            true,
            "plugins/answers.js",
            "module.exports = async (app) => app.addHook('preSerialization', shape);\n",
        ),
        (
            false,
            true,
            "src/app.module.ts",
            "@Module({ providers: [{ provide: APP_INTERCEPTOR, useClass: Shape }] })\n",
        ),
        (
            false,
            false,
            "models.py",
            "from acme_core import ApiModel\nclass Order(ApiModel):\n    pass\n",
        ),
    ] {
        let mut side = in_javascript();
        let files = if in_web { &mut side.web } else { &mut side.api };
        files.push((path, text.to_string()));
        files.push(("lib/tidy.ts", tidy.to_string()));
        let there = format!("{}/{path}", if in_web { "2-web" } else { "1-api" });
        let answers = side.answers("differ", Value::Null);
        for read in [&[][..], &[there.as_str()][..]] {
            let ended = side.ends(&answers, read).await.0;
            let (_, _, words) = held(&ended);
            if names_it {
                let place = format!("`{path}` line 1");
                assert!(words.contains(&place), "{path}: {words}");
            }
        }
    }
}

/// Code can't tell whether a line really changes the names, so the row stays and names it.
#[tokio::test]
async fn a_line_that_the_reviewer_names_stands_in_the_row_and_takes_it_away_never() {
    let mut side = in_javascript();
    let http = "// the client\nimport axios from 'axios';\nconst http = wrap(axios, (r) => tidy(r.data));\n";
    side.web = vec![("src/http.ts", http.to_string())];
    let at = |path: &str, line: usize| json!({ "changed_at": { "path": path, "line": line } });
    let names_one = "The reviewer names this line as the one that changes it";
    for line in [2, 3] {
        for answer in ["agree", "differ"] {
            let answers = side.answers(answer, at("2-web/src/http.ts", line));
            let (ended, _) = side.ends(&answers, &["2-web/src/http.ts"]).await;
            let (_, _, words) = held(&ended);
            let place = format!("{names_one}: `src/http.ts` line {line} in acme/web.");
            assert!(words.contains(&place), "{words}");
        }
    }
    // Not read, a comment, no such line or file, and forms that nobody asked for.
    let good = side.answers("agree", at("2-web/src/http.ts", 3));
    let (ended, _) = side.ends(&good, &[]).await;
    assert!(!held(&ended).2.contains(names_one));
    for spelling in [
        at("2-web/src/http.ts", 1),
        at("2-web/src/http.ts", 99),
        at("2-web/src/nowhere.ts", 1),
        json!({ "stays": true }),
        json!("no"),
        json!({ "changed_at": "http.ts" }),
    ] {
        let answers = side.answers("agree", spelling.clone());
        let (ended, asked) = side.ends(&answers, &["2-web/src/http.ts"]).await;
        assert_eq!(asked, Vec::<String>::new(), "{spelling}");
        assert!(!held(&ended).2.contains(names_one), "{spelling}");
    }
}

#[tokio::test]
async fn the_places_that_could_change_the_names_are_named_and_counted() {
    let mut side = in_javascript();
    let one = |n: usize| format!("const a{n} = humps.camelize(k);\n");
    side.web.push(("src/keys.ts", (0..60).map(one).collect()));
    side.api.push((
        "rename.js",
        "send({ due_date: order.dueDate });\n".to_string(),
    ));
    let sheet = side.case().sheet();
    let question = sheet.text.split("## Question 5").nth(1).unwrap();
    for words in [
        "`due_date` and `dueDate`",
        "- 2-web/src/keys.ts at line 1, 2, 3, ",
        // Sixty signs, the start of the server and two lines with the other spelling: 40 are named.
        "There are 23 more that are not named.",
    ] {
        assert!(question.contains(words), "{words}: {question}");
    }
    let answers = side.answers("differ", Value::Null);
    let (ended, _) = side.ends(&answers, &["2-web/src/keys.ts"]).await;
    let (_, _, words) = held(&ended);
    assert!(
        words.contains("line 8 in acme/web; and 32 more."),
        "{words}"
    );
    assert!(words.contains("were not read: 23 more."), "{words}");
}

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
    let files = [
        "2-web/src/http.ts",
        "1-api/OrdersController.cs",
        "1-api/Program.cs",
    ];
    let (ended, _) = side
        .ends(&side.answers("differ", Value::Null), &files)
        .await;
    assert!(
        open(&ended).contains("upper and lower case"),
        "{}",
        open(&ended)
    );
}
