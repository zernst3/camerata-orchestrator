//! Values that are said to be built by the app and may be anything: read in a form the code has no
//! word for, filled in elsewhere, or given back by something nobody looked into.

use super::*;

/// A sender of the job whose value `path` comes from `lines`, with `more` files beside it.
fn from(what: &'static str, lines: &[&str], value: &str, more: Files<'_>) -> Hidden {
    let head = lines.iter().map(|line| format!("  {line}\n"));
    let code = format!(
        "export async function finish(req, id) {{\n{}  await inngest.send({{ name: \
         'file/uploaded', data: {{ path: {value} }} }});\n}}\n",
        head.collect::<String>()
    );
    let quote = format!("data: {{ path: {value} }}");
    let mut one = sent(what, &code, 2 + lines.len(), &quote, "app");
    one.files.extend(owned(more));
    one
}

/// The same in a file of another language.
fn in_file(what: &'static str, path: &str, code: &str, line: usize, quote: &str) -> Hidden {
    let files: Files<'_> = &[(JOB, JOB_CODE), (path, code)];
    let place = supplier(&format!("1-shop/{path}"), line, quote, "app");
    hidden(what, files, open_row(), no_fault(&[place]))
}

#[tokio::test]
async fn a_request_read_in_any_words() {
    let flask = "def finish():
    path = request.json['path']
    bus.publish('file/uploaded', path=path)
";
    let args = "def finish():
    path = request.args.get('path')
    bus.publish('file/uploaded', path=path)
";
    let fast = "@app.post('/finish')
def finish(body: Body):
    bus.publish('file/uploaded', path=body.path)
";
    let text = "def finish():
    path = request.json['path']
    bus.publish('file/uploaded', f'{path}')
";
    let rails = "def finish
  path = params.fetch(:path)
  Bus.publish('file/uploaded', path: path)
end
";
    let laravel = "<?php
function finish() {
  $path = request('path');
  $this->bus->publish('file/uploaded', ['path' => $path]);
}
";
    let go = "package web

func Finish(w http.ResponseWriter, r *http.Request) {
  path := r.FormValue(\"path\")
  bus.Publish(\"file/uploaded\", path)
}
";
    stay_open(vec![
        in_file("request.json", "web/a.py", flask, 3, "path=path"),
        in_file("request.args", "web/a.py", args, 3, "path=path"),
        in_file(
            "the body as a parameter",
            "web/a.py",
            fast,
            3,
            "path=body.path",
        ),
        in_file(
            "inside a text",
            "web/a.py",
            text,
            3,
            "bus.publish('file/uploaded', f'{path}')",
        ),
        in_file("params.fetch", "web/a.rb", rails, 3, "path: path"),
        in_file(
            "request('path')",
            "web/a.php",
            laravel,
            4,
            "'path' => $path",
        ),
        in_file(
            "FormValue",
            "web/a.go",
            go,
            5,
            "bus.Publish(\"file/uploaded\", path)",
        ),
        from(
            "queryParam",
            &["const path = queryParam(req, 'path');"],
            "path",
            &[],
        ),
        from(
            "a list in the request",
            &["const file = _.find(req.body.files, { id });"],
            "file.path",
            &[],
        ),
        from(
            "a list in the request, searched",
            &["const file = req.body.files.find((f) => f.id === id);"],
            "file.path",
            &[],
        ),
        from(
            "a request taken apart in a loop",
            &[
                "let path = '';",
                "for (const one of req.body.files) path = one.path;",
            ],
            "path",
            &[],
        ),
        from(
            "a cookie",
            &[
                "const store = await cookies();",
                "const path = store.get('path');",
            ],
            "path.value",
            &[],
        ),
    ])
    .await;
}

#[tokio::test]
async fn what_a_browser_holds() {
    let form = "export function Form() {
  const [path, setPath] = useState('');
  const save = () => inngest.send({ name: 'file/uploaded', data: { path } });
  return <input onChange={(e) => setPath(e.target.value)} onBlur={save} />;
}
";
    let mut typed = sent("a field of a form", form, 3, "data: { path }", "app");
    typed.files[1].0 = "web/form.tsx".to_string();
    typed.answer["suppliers"][0]["path"] = json!("1-shop/web/form.tsx");
    stay_open(vec![
        typed,
        from(
            "localStorage",
            &["const path = localStorage.getItem('path');"],
            "path",
            &[],
        ),
        from(
            "the address bar",
            &["const path = window.location.hash;"],
            "path",
            &[],
        ),
        from("a hook", &["const { path } = useParams();"], "path", &[]),
    ])
    .await;
}

#[tokio::test]
async fn a_value_that_is_filled_in_elsewhere() {
    let class = "export class Finish {
  take(req) {
    this.path = req.body.path;
  }
  async done() {
    await inngest.send({ name: 'file/uploaded', data: { path: this.path } });
  }
}
";
    let of_the_file = "let path = '';
export function take(req) {
  path = req.body.path;
}
export async function done() {
  await inngest.send({ name: 'file/uploaded', data: { path } });
}
";
    let header = "import { headers } from 'next/headers';
export const currentPath = async () => (await headers()).get('x-path');
";
    let state = "export const state = { path: '' };
export const take = (req) => { state.path = req.body.path; };
";
    stay_open(vec![
        sent("this.path", class, 6, "data: { path: this.path }", "app"),
        sent(
            "a name of the file",
            of_the_file,
            6,
            "data: { path }",
            "app",
        ),
        from(
            "a header read in another file",
            &["const path = await currentPath();"],
            "path",
            &[("web/path.ts", header)],
        ),
        from("an import", &[], "state.path", &[("web/state.ts", state)]),
        from("a name that nothing fills", &[], "lastPath", &[]),
        from("a parameter", &[], "id", &[]),
        from(
            "one part of a text",
            &["const row = await db.files.find(id);"],
            "`${row.folder}/${req.body.name}`",
            &[],
        ),
        from(
            "one of two",
            &["const row = await db.files.find(id);"],
            "row ? row.path : req.body.path",
            &[],
        ),
        from(
            "put over the stored one",
            &["const row = { ...(await db.files.find(id)), ...req.body };"],
            "row.path",
            &[],
        ),
        from(
            "changed after it was read",
            &[
                "const row = await db.files.find(id);",
                "row.path = req.body.path;",
            ],
            "row.path",
            &[],
        ),
    ])
    .await;
}

#[tokio::test]
async fn what_another_system_gives_back() {
    stay_open(vec![
        from(
            "the answer of another service",
            &[
                "const res = await fetch('https://files.example/last');",
                "const last = await res.json();",
            ],
            "last.path",
            &[],
        ),
        from(
            "the answer of a model",
            &["const said = await openai.chat.completions.create({ messages });"],
            "said.choices[0].message.content",
            &[],
        ),
        from(
            "a client that is called like a search",
            &["const { data } = await partner.search({ id });"],
            "data.path",
            &[],
        ),
        from(
            "what a write gives back",
            &["const row = await db.files.create({ data: req.body });"],
            "row.path",
            &[],
        ),
        from(
            "what a statement that writes gives back",
            &["const { rows } = await db.query('insert into files values ($1) returning *', [req.body.path]);"],
            "rows[0].path",
            &[],
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_quote_that_leaves_the_value_out() {
    let code = "export async function finish(req, id) {
  await inngest.send({
    name: 'file/uploaded',
    data: { id: crypto.randomUUID(), path: req.body.path },
  });
}
";
    stay_open(vec![
        sent("only the name", code, 3, "name: 'file/uploaded'", "app"),
        sent(
            "the field beside it",
            code,
            4,
            "id: crypto.randomUUID()",
            "app",
        ),
    ])
    .await;
}

#[tokio::test]
async fn a_value_from_a_request_read_before() {
    let of = |what, lines: &[&str], value: &str| {
        let head = lines.iter().map(|line| format!("  {line}\n"));
        let code = format!(
            "export async function finish(req) {{\n{}  await inngest.send({{ name: 'file/uploaded', \
             data: {{ path: {value} }} }});\n}}\n",
            head.collect::<String>()
        );
        let quote = format!("data: {{ path: {value} }}");
        sent(what, &code, 2 + lines.len(), &quote, "app")
    };
    let parameter = "export async function finish(path: string) {
  await inngest.send({ name: 'file/uploaded', data: { path: path } });
}
";
    let python = "def finish(request):
    body = request.POST
    bus.publish('file/uploaded', path=body['path'])
";
    let mut post = sent("request.POST", "", 3, "path=body['path']", "app");
    post.files = owned(&[(JOB, JOB_CODE), ("web/finish.py", python)]);
    post.answer["suppliers"][0]["path"] = json!("1-shop/web/finish.py");
    stay_open(vec![
        of(
            "req.json()",
            &["const body = await req.json();"],
            "body.path",
        ),
        of(
            "a row that was just changed",
            &["const row = await db.files.findOneAndUpdate(id, { path: req.body.path });"],
            "row.path",
        ),
        of(
            "input",
            &["const input = schemaless(await req.json());"],
            "input.path",
        ),
        of(
            "input of a procedure",
            &[
                "const run = ({ input }) => input;",
                "const input = run(req);",
            ],
            "input.path",
        ),
        of(
            "formData",
            &["const form = await req.formData();"],
            "form.get('path')",
        ),
        of("cookies", &["const jar = req.cookies;"], "jar.path"),
        of(
            "taken apart",
            &[
                "const { path: wanted } = await req.json();",
                "const full = `a/${wanted}`;",
            ],
            "full",
        ),
        of(
            "put in later",
            &["const row = {};", "Object.assign(row, req.body);"],
            "row.path",
        ),
        of(
            "read out of a text",
            &["const raw = Buffer.from(req.body.path, 'base64').toString();"],
            "raw",
        ),
        of("loaded", &["const row = yaml.load(req.body);"], "row.path"),
        post,
        sent(
            "its own parameter",
            parameter,
            2,
            "data: { path: path }",
            "app",
        ),
    ])
    .await;
}
