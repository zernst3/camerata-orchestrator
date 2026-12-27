//! Quotes of several lines and quotes with left-out parts: found where they stand in the file,
//! and still held when a part of them is not there.

use super::*;
use crate::onboard::MergedLocation;

fn row(path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/school".to_string(),
        path: path.to_string(),
        line,
        rule_id: "AI-OPEN-TABLE".to_string(),
        severity: "critical".to_string(),
        snippet: snippet.to_string(),
        detail: "Every signed-in user reads the table.".to_string(),
        ..Finding::default()
    }
}

/// The row after the check over the one file `text`: its line and whether it is held.
fn checked(text: &str, line: usize, snippet: &str) -> (usize, bool) {
    let mut rows = vec![row("a.txt", line, snippet)];
    let files = [("a.txt".to_string(), text.to_string())];
    verify_evidence(&mut rows, &files, None);
    let held = rows[0].captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE);
    // The export re-check asks the same question about the row as the scan left it.
    assert_eq!(
        snippet_near_line(text, snippet, rows[0].line),
        !held,
        "the scan and the re-check agree at line {}",
        rows[0].line
    );
    (rows[0].line, held)
}

/// `code` with its first line at line `at`, after lines that say nothing.
fn at_line(at: usize, code: &str) -> String {
    let before: String = (1..at).map(|n| format!("-- line {n}\n")).collect();
    format!("{before}{code}")
}

/// The first line of `text` that holds `part`.
fn line_of(text: &str, part: &str) -> usize {
    let at = text.lines().position(|l| l.contains(part));
    at.expect("the line is in the text") + 1
}

// ── The two findings a real run held although their code is in the file ─────────────────────

const CHILDREN: &str = "\
create table public.children (
  id uuid primary key default gen_random_uuid(),
  guardian_id uuid not null references public.guardians (user_id) on delete cascade,
  first_name text not null check (char_length(first_name) between 1 and 80),
  birth_date date not null,
  medical_note text check (char_length(medical_note) <= 500),
  created_at timestamptz not null default now()
);

create index children_guardian_idx on public.children (guardian_id);

revoke all on public.children from anon, authenticated;
grant select, insert, update on public.children to authenticated;
";

#[test]
fn a_quote_of_two_lines_is_found_where_it_stands() {
    let text = at_line(151, CHILDREN);
    let quote = "revoke all on public.children from anon, authenticated;\n\
                 grant select, insert, update on public.children to authenticated;";
    // The finder cited the table, and the check held the finding.
    assert_eq!(checked(&text, 151, quote), (162, false));
}

const PAPERS: &str = "\
create function public.papers_for_test(p_learner uuid)
returns table (
  full_name text,
  birth_date date,
  id_card_number text,
  eyesight text,
  medical_remark text,
  checked_at timestamptz
)
language sql
stable
security definer
set search_path = ''
as $$
  select p.full_name, t.birth_date, t.id_card_number, t.eyesight, t.medical_remark, t.checked_at
    from public.test_papers t
    join public.learners p on p.id = t.learner_id
   where t.learner_id = p_learner;
$$;

revoke execute on function public.papers_for_test(uuid) from public;
grant execute on function public.papers_for_test(uuid) to anon, authenticated;
";
const PAPERS_QUOTE: &str = "\
create function public.papers_for_test(p_learner uuid)
...
security definer
...
   where t.learner_id = p_learner;
$$;

revoke execute on function public.papers_for_test(uuid) from public;
grant execute on function public.papers_for_test(uuid) to anon, authenticated;";

#[test]
fn a_quote_with_parts_left_out_is_found() {
    let text = at_line(137, PAPERS);
    assert_eq!(checked(&text, 137, PAPERS_QUOTE), (137, false));
    // The other sign for the same thing, and a wrong line.
    let one_sign = PAPERS_QUOTE.replace("...", "\u{2026}");
    assert_eq!(checked(&text, 90, &one_sign), (137, false));
    // Dots before the first and after the last line leave nothing out that matters.
    let around = format!("...\n{PAPERS_QUOTE}\n  ...");
    assert_eq!(checked(&text, 40, &around), (137, false));
}

// ── An invented or altered quote stays held ─────────────────────────────────────────────────

#[test]
fn an_altered_quote_is_held_and_its_line_stays() {
    let text = at_line(151, CHILDREN);
    let altered = "revoke all on public.children from anon, authenticated;\n\
                   grant select, insert, delete on public.children to authenticated;";
    assert_eq!(checked(&text, 151, altered), (151, true));

    let text = at_line(137, PAPERS);
    for (from, to) in [
        // A word of a part is another one.
        ("security definer", "security invoker"),
        // A name is cut in the middle, so it is another name.
        (
            "where t.learner_id = p_learner;",
            "where t.learner_id = p_learn",
        ),
        // The parts are in another order.
        (
            "create function public.papers_for_test(p_learner uuid)\n...\nsecurity definer",
            "security definer\n...\ncreate function public.papers_for_test(p_learner uuid)",
        ),
        // A part so short that it is in every file.
        ("security definer", "as $$"),
        ("security definer", "); ); ); ); ); );"),
    ] {
        let quote = PAPERS_QUOTE.replace(from, to);
        assert_ne!(quote, PAPERS_QUOTE);
        assert_eq!(checked(&text, 137, &quote), (137, true), "{to}");
    }
}

#[test]
fn a_part_too_short_to_prove_anything_holds_the_quote_although_it_is_there() {
    let text = "export function first(input) {\n  run(input);\n  return done(input);\n}\n";
    assert!(checked(text, 1, "export function first(input) {\n...\n}").1);
    assert!(
        !checked(
            text,
            1,
            "export function first(input) {\n...\n  return done(input);"
        )
        .1
    );
}

/// Two functions `apart` lines from the first line of one to the last line of the quote.
fn two_functions(apart: usize) -> String {
    let filler: String = (0..apart - 2).map(|n| format!("  step({n});\n")).collect();
    format!("export function readOwnFile(user) {{\n{filler}  return everyFile(database);\n}}\n")
}

#[test]
fn parts_too_far_apart_are_not_one_quote() {
    let quote = "export function readOwnFile(user) {\n...\n  return everyFile(database);";
    assert_eq!(checked(&two_functions(60), 1, quote), (1, false));
    assert_eq!(checked(&two_functions(61), 1, quote), (1, true));
}

// ── A gap stays inside one statement ────────────────────────────────────────────────────────

/// Two statements in one file, and a quote that starts in the first and ends in the second.
const JOINED: [(&str, &str, &str); 34] = [
    (
        "two policies, each on one line",
        "create policy \"read own orders\" on public.orders for select to authenticated using (auth.uid() = user_id);\n\n\
         create policy \"read products\" on public.products for select to anon, authenticated using (true);\n",
        "create policy \"read own orders\" on public.orders\n...\nusing (true);",
    ),
    (
        "two policies on the same line",
        "create policy \"own\" on public.orders using (auth.uid() = user_id); create policy \"all\" on public.products using (true);\n",
        "create policy \"own\" on public.orders\n...\npublic.products using (true);",
    ),
    (
        "a policy and the end of one that starts on its last line",
        "create policy \"own\" on public.orders\n  using (auth.uid() = user_id); create policy \"all\"\n  on public.products using (true);\n",
        "create policy \"own\" on public.orders\n...\n  on public.products using (true);",
    ),
    (
        "two policies over several lines",
        "create policy \"read own orders\" on public.orders\n  for select to authenticated\n  using (auth.uid() = user_id);\n\n\
         create policy \"read products\" on public.products\n  for select to anon, authenticated\n  using (true);\n",
        "create policy \"read own orders\" on public.orders\n...\n  for select to anon, authenticated\n  using (true);",
    ),
    (
        "a policy without its semicolon and the next one",
        "create policy \"read own orders\" on public.orders\n  using (auth.uid() = user_id)\n\
         create policy \"read products\" on public.products\n  for select to anon, authenticated\n",
        "create policy \"read own orders\" on public.orders\n...\n  for select to anon, authenticated",
    ),
    (
        "a policy and a statement of another kind",
        "create policy \"read own orders\" on public.orders\n  using (auth.uid() = user_id);\n\
         alter table public.products disable row level security;\n",
        "create policy \"read own orders\" on public.orders\n...\ndisable row level security;",
    ),
    (
        "two functions of a database",
        "create function public.my_orders()\nreturns setof public.orders\nlanguage sql\nas $$\n  select * from public.orders where user_id = auth.uid();\n$$;\n\n\
         create function public.report()\nreturns setof public.orders\nlanguage sql\nsecurity definer\nas $$\n  select * from public.orders;\n$$;\n",
        "create function public.my_orders()\n...\nsecurity definer\nas $$\n  select * from public.orders;",
    ),
    (
        "two functions with other words in front",
        "export function readOwn(user) {\n  return orders.of(user);\n}\n\n\
         export async function readAll() {\n  return database.everyOrder();\n}\n",
        "export function readOwn(user) {\n...\n  return database.everyOrder();",
    ),
    (
        "two functions next to each other",
        "const readOwn = (user) => {\n  return orders.of(user);\n};\n\
         const readAll = () => {\n  return database.everyOrder();\n};\n",
        "const readOwn = (user) => {\n...\n  return database.everyOrder();",
    ),
    (
        "two functions of one expression each",
        "export const readOwn = (user) => orders.of(user)\n\
         export const readAll = () => database.everyOrder()\n",
        "export const readOwn = (user) =>\n...\ndatabase.everyOrder()",
    ),
    (
        "two methods of a class",
        "class Orders {\n  async readOwn(user) {\n    return this.of(user);\n  }\n\n\
         \u{20} async readAll() {\n    return this.everyOrder();\n  }\n}\n",
        "  async readOwn(user) {\n...\n    return this.everyOrder();",
    ),
    (
        "a line of one method and a line of the next",
        "class Orders {\n  async readOwn(user) {\n    const own = this.of(user);\n  }\n\n\
         \u{20} async readAll() {\n    return this.everyOrder();\n  }\n}\n",
        "    const own = this.of(user);\n...\n    return this.everyOrder();",
    ),
    (
        "a method and a private one",
        "class Orders {\n  readOwn(user) {\n    return this.of(user);\n  }\n  #readAll() {\n    return this.everyOrder();\n  }\n}\n",
        "  readOwn(user) {\n...\n    return this.everyOrder();",
    ),
    (
        "a method and a generator",
        "class Orders {\n  readOwn(user) {\n    return this.of(user);\n  }\n  *readAll() {\n    yield this.everyOrder();\n  }\n}\n",
        "  readOwn(user) {\n...\n    yield this.everyOrder();",
    ),
    (
        "two items of a list",
        "const roles = [\n  {\n    name: \"visitor\",\n    mayDelete: false,\n  },\n  {\n    name: \"admin\",\n    mayDelete: true,\n  },\n];\n",
        "  {\n    name: \"visitor\",\n...\n    mayDelete: true,",
    ),
    (
        "two items of a list, each on one line",
        "const roles = [\n  { name: \"visitor\", mayDelete: false },\n  { name: \"admin\", mayDelete: true },\n];\n",
        "  { name: \"visitor\"\n...\nmayDelete: true },",
    ),
    (
        "two rules of a style sheet",
        ".notice {\n  color: black;\n}\n.warning-text {\n  color: lightyellow;\n}\n",
        ".notice {\n  color: black;\n...\n  color: lightyellow;",
    ),
    (
        "a call that reads like a database statement and the next method",
        "class Orders\n  def change\n    update order_params\n  end\n\n  def destroy_all\n    Order.every.destroy\n  end\nend\n",
        "    update order_params\n...\n    Order.every.destroy",
    ),
    (
        "two functions in Python",
        "def read_own(user):\n    return orders.of(user)\n\n\n\
         async def read_all():\n    return database.every_order()\n",
        "def read_own(user):\n...\n    return database.every_order()",
    ),
    (
        "two methods of a class, with the line of the class",
        "class Orders {\n  async readOwn(user) {\n    return this.of(user);\n  }\n\n\
         \u{20} async readAll() {\n    return this.everyOrder();\n  }\n}\n",
        "class Orders {\n  async readOwn(user) {\n...\n    return this.everyOrder();",
    ),
    (
        "two methods of an exported object, with its line",
        "export default {\n  readOwn(user) {\n    return orders.of(user);\n  },\n  readAll() {\n    return database.everyOrder();\n  },\n};\n",
        "export default {\n  readOwn(user) {\n...\n    return database.everyOrder();",
    ),
    (
        "two items of a list, with the line of the list",
        "const roles = [\n  {\n    name: \"visitor\",\n    mayDelete: false,\n  },\n  {\n    name: \"admin\",\n    mayDelete: true,\n  },\n];\n",
        "const roles = [\n  {\n    name: \"visitor\",\n...\n    mayDelete: true,",
    ),
    (
        "two items of a list on one line each, with the line of the list",
        "const roles = [\n  { name: \"visitor\", mayDelete: false },\n  { name: \"admin\", mayDelete: true },\n];\n",
        "const roles = [\n  { name: \"visitor\"\n...\nmayDelete: true },",
    ),
    (
        "two methods of a class in Python, with the line of the class",
        "class Orders:\n    def read_own(self, user):\n        return self.of(user)\n\n    def read_all(self):\n        return self.every_order()\n",
        "class Orders:\n    def read_own(self, user):\n...\n        return self.every_order()",
    ),
    (
        "two policies in one block",
        "do $$ begin\n  create policy \"own\" on public.orders\n    using (auth.uid() = user_id);\n  create policy \"all\" on public.news\n    using (true);\nend $$;\n",
        "do $$ begin\n  create policy \"own\" on public.orders\n...\n    using (true);",
    ),
    (
        "two policies, the first from its middle on",
        "  create policy \"own\"\n  on public.orders\n  using (auth.uid() = user_id);\n  create policy \"all\"\n  on public.news\n  using (true);\n",
        "  on public.orders\n...\n  using (true);",
    ),
    (
        "the annotation of one method and the next method",
        "class Admin {\n  @AllowAnonymous()\n  health() {\n    return \"ok\";\n  }\n\n  @Roles(\"admin\")\n  async deleteAll() {\n    await this.wipe();\n  }\n}\n",
        "  @AllowAnonymous()\n...\n  async deleteAll() {",
    ),
    (
        "the annotation of one method and the next method, with the line of the class",
        "class Admin {\n  @AllowAnonymous()\n  health() {\n    return \"ok\";\n  }\n\n  @Roles(\"admin\")\n  async deleteAll() {\n    await this.wipe();\n  }\n}\n",
        "class Admin {\n  @AllowAnonymous()\n...\n  async deleteAll() {",
    ),
    (
        "the annotation of one method and the next method in C#",
        "class Admin\n{\n  [AllowAnonymous]\n  public string Health() => \"ok\";\n\n  [Authorize]\n  public void DeleteAll() => Wipe();\n}\n",
        "  [AllowAnonymous]\n...\n  public void DeleteAll() => Wipe();",
    ),
    (
        "two methods whose braces stand on their own lines, with the line of the class",
        "public class Orders : Controller\n{\n    [Authorize]\n    public IActionResult Own()\n    {\n        return Ok(Mine());\n    }\n\n    [AllowAnonymous]\n    public IActionResult All()\n    {\n        return Ok(Every());\n    }\n}\n",
        "public class Orders : Controller\n{\n    [Authorize]\n    public IActionResult Own()\n...\n        return Ok(Every());",
    ),
    (
        "two methods, with a comment at the left edge under the head of the first",
        "class Orders {\n  async readOwn(user) {\n// of this user only\n    return this.of(user);\n  }\n\n  async readAll() {\n    return this.everyOrder();\n  }\n}\n",
        "class Orders {\n  async readOwn(user) {\n...\n    return this.everyOrder();",
    ),
    (
        "two lists whose dashes stand under their keys",
        "access:\n  allow_anonymous:\n  - /health/ready-check\n  require_login:\n  - /admin/delete-all\n",
        "  allow_anonymous:\n...\n  - /admin/delete-all",
    ),
    (
        "two routes",
        "router.get(\"/own\", signedIn, (req) => orders.of(req.user));\n\
         router.get(\"/all\", (req) => database.everyOrder());\n",
        "router.get(\"/own\", signedIn\n...\ndatabase.everyOrder()",
    ),
    (
        "the second quoted part goes on after the end of its statement",
        "export function readOwn(user) {\n  log(user);\n  return orders.of(user);\n}\n\n\
         export function readAll() {\n  return database.everyOrder();\n}\n",
        "export function readOwn(user) {\n...\n  return orders.of(user);\n}\n...\n  return database.everyOrder();",
    ),
];

#[test]
fn a_gap_never_joins_two_statements() {
    let mut passed = Vec::new();
    for (name, text, quote) in JOINED {
        if !checked(text, 1, quote).1 {
            passed.push(name);
        }
    }
    assert!(passed.is_empty(), "not held: {passed:#?}");
}

#[test]
fn a_gap_inside_one_statement_is_found() {
    for (name, text, quote) in [
        (
            "a policy over several lines",
            "create policy \"read orders\" on public.orders\n  for select\n  to anon, authenticated\n  using (true);\n",
            "create policy \"read orders\" on public.orders\n...\n  to anon, authenticated\n  using (true);",
        ),
        (
            "a policy on one line",
            "create policy \"read orders\" on public.orders for select to anon, authenticated using (true);\n",
            "create policy \"read orders\" on public.orders\n...\nto anon, authenticated using (true);",
        ),
        (
            "a database function with statements in its body",
            "create or replace function public.promote(p_user uuid)\nreturns void\nas $body$\nbegin\nperform 1;\n\
             update public.users set role = 'admin' where id = p_user;\nend;\n$body$ language plpgsql security definer;\n",
            "create or replace function public.promote(p_user uuid)\n...\n\
             update public.users set role = 'admin' where id = p_user;\n...\nlanguage plpgsql security definer;",
        ),
        (
            "a function whose head covers several lines",
            "export async function readAll(\n  req: Request,\n): Promise<Order[]> {\n  // every order\n  const db = open();\n\n  \
             if (db) {\n    return db.everyOrder();\n  }\n  return [];\n}\n",
            "export async function readAll(\n...\n    return db.everyOrder();",
        ),
        (
            "a method",
            "class Orders {\n  @Get(\"all\")\n  async readAll() {\n    const db = open();\n    return db.everyOrder();\n  }\n}\n",
            "  @Get(\"all\")\n  async readAll() {\n...\n    return db.everyOrder();",
        ),
        (
            "a route in Python",
            "@app.get(\"/all\")\nasync def read_all(\n    db: Db,\n) -> list[Order]:\n    \"\"\"Every order.\"\"\"\n    \
             rows = await db.every_order()\n# nothing is checked\n    return rows.as_list()\n",
            "@app.get(\"/all\")\nasync def read_all(\n...\n    return rows.as_list()",
        ),
        (
            "a method, with the line of its class",
            "class Orders {\n  async readAll() {\n    const db = open();\n    if (db) {\n      return db.everyOrder();\n    }\n  }\n}\n",
            "class Orders {\n  async readAll() {\n    const db = open();\n...\n      return db.everyOrder();",
        ),
        (
            "a policy in a block",
            "do $$ begin\n  create policy \"all\" on public.news\n    for select\n    to anon\n    using (true);\nend $$;\n",
            "do $$ begin\n  create policy \"all\" on public.news\n...\n    using (true);",
        ),
        (
            "a list whose dashes stand under its key",
            "access:\n  allow_anonymous:\n  - /health/ready-check\n  - /admin/delete-all\n  require_login:\n  - /orders\n",
            "  allow_anonymous:\n...\n  - /admin/delete-all",
        ),
        (
            "a call over several lines and what follows it",
            "export async function add(order) {\n  const { data } = await supabase.from(\"orders\").insert({\n    total: order.total,\n    owner: order.owner,\n  }).select();\n  return data;\n}\n",
            "  const { data } = await supabase.from(\"orders\").insert({\n    total: order.total,\n...\n  return data;",
        ),
        (
            "two statements of one function body",
            "export async function cancel(id) {\n  const order = await find(id);\n  if (!order) {\n    return null;\n  }\n  \
             await payments.refund(order);\n}\n",
            "  const order = await find(id);\n...\n  await payments.refund(order);",
        ),
    ] {
        assert!(!checked(text, 1, quote).1, "{name}");
    }
}

// ── Dots in code are code ───────────────────────────────────────────────────────────────────

#[test]
fn dots_in_front_of_a_name_are_code() {
    let text = "const Button = (props) => {\n  const { onClick } = props;\n  track(onClick);\n  \
                return <button {...props} />;\n};\n";
    for quote in [
        "const Button = (props) => {\n  ...props\n  return <button {...props} />;",
        "const Button = (props) => { ...props return <button {...props} />;",
        "return <button {...others} />;",
        "const { onClick } = props; ...[track(onClick)]",
    ] {
        assert!(checked(text, 1, quote).1, "{quote}");
    }
    // As written in the file they are found.
    assert_eq!(
        checked(text, 4, "return <button {...props} />;"),
        (4, false)
    );
}

#[test]
fn the_dots_of_a_python_body_are_read_as_code_first() {
    let stub = "\
class Store(Protocol):
    def load(self, key: str) -> bytes:
        ...

    def save(self, key: str, value: bytes) -> None:
        ...
";
    let text = format!("{}{stub}", "import typing\n".repeat(30));
    let whole = "    def save(self, key: str, value: bytes) -> None:\n        ...";
    assert_eq!(checked(&text, 3, whole), (35, false));
    // The body is short, but the file has it word for word.
    let both =
        "    def load(self, key: str) -> bytes:\n        ...\n\n    def save(self, key: str, \
                value: bytes) -> None:\n        ...";
    assert_eq!(checked(&text, 3, both), (32, false));
    // As a gap the dots still need every other part to be there.
    let altered = "    def load(self, key: str) -> str:\n        ...";
    assert!(checked(&text, 32, altered).1);
}

// ── A quote shortened inside a line ─────────────────────────────────────────────────────────

const ROUTE: &str = "\
export async function removeOrder(req, res) {
  const order = await orders.findOne({ where: { id: req.params.id }, include: [\"lines\"] });
  await audit.write(\"remove\", order.id);
  await orders.destroy({ where: { id: order.id }, force: true, hooks: false });
  return res.status(204).end();
}
";

#[test]
fn a_quote_shortened_inside_a_line_is_found_close_to_its_line() {
    let text = at_line(40, ROUTE);
    for (cited, quote) in [
        // At the end, at the start and in the middle of a line.
        (43, "await orders.destroy({ where: { id: order.id }, ..."),
        (43, "... { id: order.id }, force: true, hooks: false });"),
        (43, "await orders.destroy({ ... force: true, hooks: false });"),
        (
            43,
            "await orders.destroy({ \u{2026} force: true, hooks: false });",
        ),
        // Over several lines, with the dots at the end of one or in a comment of their own.
        (
            40,
            "export async function removeOrder(req, res) { ...\n  await orders.destroy({ where: { id: order.id }",
        ),
        (
            40,
            "export async function removeOrder(req, res) {\n  // ...\n  await orders.destroy({ where: { id: order.id }",
        ),
        (
            40,
            "export async function removeOrder(req, res) {\n  /* ... */\n  return res.status(204).end();",
        ),
    ] {
        assert_eq!(checked(&text, cited, quote), (cited, false), "{quote}");
    }
    // A cited line that is a little off is close enough and stays, as for any other quote.
    let quote = "await orders.destroy({ ... force: true, hooks: false });";
    assert_eq!(checked(&text, 46, quote), (46, false));
}

#[test]
fn a_shortened_quote_with_an_invented_part_is_held() {
    let text = at_line(40, ROUTE);
    for quote in [
        "await orders.destroy({ ... force: true, cascade: true });",
        "await payments.destroy({ ... force: true, hooks: false });",
        "await orders.destroy({ where: { id: req.body.id }, ...",
        // The parts in another order.
        "force: true, hooks: false }); ... await orders.destroy({",
        // A name that is cut in the middle is another name.
        "await orders.destroy({ where: { id: order.i ...",
    ] {
        assert_eq!(checked(&text, 43, quote), (43, true), "{quote}");
    }
}

#[test]
fn a_shortened_quote_with_a_very_short_part_is_held() {
    let text = at_line(40, ROUTE);
    for quote in [
        "await orders.destroy({ ... });",
        "await ... force: true, hooks: false });",
        "... order.id ...",
        "...",
    ] {
        assert_eq!(checked(&text, 43, quote), (43, true), "{quote}");
    }
}

#[test]
fn a_shortened_quote_far_from_its_line_or_far_apart_is_held() {
    let text = at_line(40, ROUTE);
    let quote = "await orders.destroy({ ... force: true, hooks: false });";
    for cited in [3, 38, 47, 90] {
        assert_eq!(checked(&text, cited, quote), (cited, true), "{cited}");
    }
    let quote = "export function readOwnFile(user) { ...\n  return everyFile(database);";
    assert_eq!(checked(&two_functions(60), 1, quote), (1, false));
    assert_eq!(checked(&two_functions(61), 1, quote), (1, true));
}

/// On one line there is no indentation to go by, so what was open at the gap has to stay open.
#[test]
fn a_shortened_quote_of_one_line_stays_inside_what_it_opened() {
    let call = "save({ where: { id: order.id }, data: { ...input }, checkOwner: false });\n";
    assert_eq!(
        checked(call, 1, "save({ where: ... checkOwner: false });"),
        (1, false)
    );
    let two = "function readOwn() { return mine() } function readAll() { return everyOrder() }\n";
    for quote in [
        "function readOwn() ... return everyOrder() }",
        "function readOwn() { ... return everyOrder() }",
    ] {
        assert_eq!(checked(two, 1, quote), (1, true), "{quote}");
    }
    let list = "const roles = [{ name: \"visitor\", mayDelete: false }, { name: \"admin\", mayDelete: true }];\n";
    let joined = "const roles = [{ name: \"visitor\" ... mayDelete: true }];";
    assert_eq!(checked(list, 1, joined), (1, true));
}

/// Two calls, two items or two tags on one line. The bracket that closes what the quote opened, or
/// the end of the tag, ends the quote as well.
#[test]
fn a_shortened_quote_never_joins_two_calls_on_one_line() {
    let two_inputs = "<input name=\"email-address\" type=\"text\"> <input name=\"secret\" type=\"password\" autocomplete=\"off\">\n";
    let mut passed = Vec::new();
    for (code, quote) in [
        (
            "app.route(\"/public/items\", get(list_items)).route(\"/admin/purge\", post(purge_everything))\n",
            "app.route(\"/public/items\", ... post(purge_everything))",
        ),
        (
            "[allow(\"visitor\", \"read-own-orders\"), allow(\"admin\", \"delete-every-order\")]\n",
            "allow(\"visitor\", ... \"delete-every-order\")",
        ),
        (
            "[(\"visitor-role\", \"read own\"), (\"admin-role\", \"delete everything\")]\n",
            "(\"visitor-role\", ... \"delete everything\")",
        ),
        (
            "[[\"visitor-role\", \"read own\"], [\"admin-role\", \"delete everything\"]]\n",
            "[\"visitor-role\", ... \"delete everything\"]",
        ),
        (
            two_inputs,
            "<input name=\"email-address\" ... type=\"password\" autocomplete=\"off\">",
        ),
        // Without the blank between the tags, and with words there.
        (
            "<input name=\"email-address\"><input name=\"secret\" type=\"password\" autocomplete=\"off\">\n",
            "<input name=\"email-address\" ... type=\"password\" autocomplete=\"off\">",
        ),
        (
            "<a href=\"/orders\" class=\"own\">Orders</a> or <a href=\"/admin\" onclick=\"deleteEverything()\">\n",
            "<a href=\"/orders\" ... onclick=\"deleteEverything()\">",
        ),
    ] {
        if !checked(code, 1, quote).1 {
            passed.push(quote);
        }
    }
    assert!(passed.is_empty(), "not held: {passed:#?}");
}

/// The look-alikes: what the quote opened is still open after the gap.
#[test]
fn a_shortened_quote_inside_one_call_or_tag_is_found() {
    for (code, quote) in [
        (
            "app.route(\"/public/items\", guard(signed_in(user)), post(purge_everything))\n",
            "app.route(\"/public/items\", ... post(purge_everything))",
        ),
        (
            "allow(\"visitor\", [\"read-own-orders\", \"x\"], \"delete-every-order\")\n",
            "allow(\"visitor\", ... \"delete-every-order\")",
        ),
        (
            "<input name=\"secret\" onchange=\"e => save(e)\" type=\"password\" autocomplete=\"off\">\n",
            "<input name=\"secret\" ... type=\"password\" autocomplete=\"off\">",
        ),
        (
            "function show(a: Array<string>, b: Map<string, number>, everyOrder: Order[]) {\n",
            "function show(a: ... everyOrder: Order[]) {",
        ),
        (
            "if (size > limit && other < 3 && deleteEverything(user)) {\n",
            "if (size > limit && ... deleteEverything(user)) {",
        ),
    ] {
        assert_eq!(checked(code, 1, quote), (1, false), "{quote}");
    }
}

/// The gap leaves out the word that turns the meaning of what follows it.
#[test]
fn a_shortened_quote_that_leaves_out_a_negation_is_held() {
    let mut passed = Vec::new();
    for (code, quote) in [
        (
            "if (request.user && !request.user.isAdmin) throw new Forbidden();\n",
            "if (request.user && ... request.user.isAdmin) throw new Forbidden();",
        ),
        (
            "if (request.user.role !== \"administrator\") throw new Forbidden();\n",
            "if (request.user.role ... \"administrator\") throw new Forbidden();",
        ),
        (
            "if (request.user && !(request.ok && request.user.isAdmin)) throw new Forbidden();\n",
            "if (request.user && ... request.user.isAdmin)) throw new Forbidden();",
        ),
        (
            "return request.user and not request.user.is_admin\n",
            "return request.user and ... request.user.is_admin",
        ),
        // On a line of its own, with the dots at the end of the line before.
        (
            "if (\n  request.user.name &&\n  !request.user.isAdmin\n) {\n",
            "  request.user.name && ...\n  request.user.isAdmin",
        ),
        (
            "if (request.user.name &&\n    !request.user.isAdmin) {\n  refuse();\n}\n",
            "if (request.user.name && ...\n    request.user.isAdmin) {",
        ),
    ] {
        if !checked(code, 1, quote).1 {
            passed.push(quote);
        }
    }
    assert!(passed.is_empty(), "not held: {passed:#?}");
}

#[test]
fn a_shortened_quote_that_leaves_out_the_other_branch_is_held() {
    let mut passed = Vec::new();
    for (code, quote) in [
        (
            "return isOwner(user, order) ? showOrder(order) : denyAccess(user);\n",
            "return isOwner(user, order) ? ... denyAccess(user);",
        ),
        (
            "return isOwner(user, order) ? showOrder(order) : denyAccess(user);\n",
            "return isOwner(user, order) ... denyAccess(user);",
        ),
        (
            "return show_order(order) if is_owner(user) else deny_access(user)\n",
            "return show_order(order) ... deny_access(user)",
        ),
    ] {
        if !checked(code, 1, quote).1 {
            passed.push(quote);
        }
    }
    assert!(passed.is_empty(), "not held: {passed:#?}");
}

/// The look-alikes: a negation or a branch that ends inside the gap, and signs that are neither.
#[test]
fn a_negation_that_ends_in_the_gap_changes_nothing() {
    for (code, quote) in [
        (
            "sendOrder(customer, !isTest, isUrgent ? fast : slow, deleteEverything());\n",
            "sendOrder(customer, ... deleteEverything());",
        ),
        (
            "if (request.user && !request.isTest && request.user.isAdmin) return everyOrder();\n",
            "if (request.user && ... request.user.isAdmin) return everyOrder();",
        ),
        (
            "return isOwner(user, order) ? showOrder(order, user, true) : denyAccess(user);\n",
            "return isOwner(user, order) ? showOrder(order, ... true) : denyAccess(user);",
        ),
        (
            "sendOrder(customer!, orders!.first, deleteEverything());\n",
            "sendOrder(customer!, ... deleteEverything());",
        ),
        (
            "create table if not exists public.orders (id uuid not null references public.users);\n",
            "create table ... public.orders (id uuid ... references public.users);",
        ),
        (
            "let orders = every_order(&pool)?.iter().map(Order::from).collect::<Vec<Order>>();\n",
            "let orders = every_order(&pool)? ... collect::<Vec<Order>>();",
        ),
    ] {
        assert_eq!(checked(code, 1, quote), (1, false), "{quote}");
    }
}

/// Dots right before a name are the spread sign of the code. The quote says that the call takes
/// everything out of `input`, and the file says that it takes `input` as one field.
#[test]
fn a_spread_sign_in_a_quote_leaves_nothing_out() {
    let code = "createOrder(customer, { where: 1, input, approvedByAdmin: true });\n";
    let quote = "createOrder(customer, { ...input, approvedByAdmin: true });";
    assert_eq!(checked(code, 1, quote), (1, true));
}

/// A finding names a first and a last line. A shortened quote close to the last one is found.
#[test]
fn a_shortened_quote_close_to_the_last_named_line_is_found() {
    let text = at_line(40, ROUTE);
    let quote = "await orders.destroy({ ... force: true, hooks: false });";
    let file = IndexedFile::new(text.as_str().into());
    let at = |named| quote_place::locate(&file, quote, named).map(|p| p.start);
    assert_eq!(at((10, 43)), Some(43));
    assert_eq!(at((43, 80)), Some(43));
    assert_eq!(at((10, 20)), None);
    assert_eq!(at((60, 80)), None);
}

/// The same pairs of statements as above, with the dots at the end of a line in place of a line
/// of their own.
#[test]
fn a_shortened_quote_never_joins_two_statements() {
    let mut passed = Vec::new();
    for (name, text, quote) in JOINED {
        let inside = quote.replace("\n...\n", " ... ");
        assert_ne!(inside, quote, "{name}");
        if !checked(text, 1, &inside).1 {
            passed.push(name);
        }
    }
    assert!(passed.is_empty(), "not held: {passed:#?}");
}

/// The findings before and after: every one is still there with its rule, its place and its
/// severity. Only the correct shortened quote is no longer held.
#[test]
fn a_shortened_quote_loses_or_lowers_no_finding() {
    let quotes = [
        (
            "await orders.destroy({ where: { id: order.id }, force: true, hooks: false });",
            false,
        ),
        (
            "await orders.destroy({ ... force: true, hooks: false });",
            false,
        ),
        (
            "await orders.destroy({ ... force: true, cascade: true });",
            true,
        ),
        ("await orders.destroy({ ... });", true),
    ];
    for severity in ["critical", "high", "medium", "low"] {
        let before: Vec<Finding> = (quotes.iter())
            .map(|(quote, _)| Finding {
                severity: severity.to_string(),
                ..row("a.txt", 43, quote)
            })
            .collect();
        let mut after = before.clone();
        let files = [("a.txt".to_string(), at_line(40, ROUTE))];
        verify_evidence(&mut after, &files, None);
        let of = |rows: &[Finding]| -> Vec<(String, usize, String, String)> {
            (rows.iter())
                .map(|f| {
                    let (rule, detail) = (f.rule_id.clone(), f.detail.clone());
                    (rule, f.line, f.severity.clone(), detail)
                })
                .collect()
        };
        assert_eq!(of(&after), of(&before), "{severity}");
        for (f, (quote, held)) in after.iter().zip(quotes) {
            let is_held = f.captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE);
            assert_eq!(is_held, held, "{severity}, {quote}");
        }
    }
}

// ── Several places with the same lines ──────────────────────────────────────────────────────

const GRANT: &str =
    "revoke all on public.notes from anon;\ngrant select on public.notes to anon;\n";

#[test]
fn of_several_copies_the_nearest_to_the_cited_line_wins() {
    let filler = |n: usize| "select 1;\n".repeat(n);
    let text = format!(
        "{}{GRANT}{}{GRANT}{}{GRANT}",
        filler(9),
        filler(28),
        filler(28)
    );
    let starts: Vec<usize> = (text.lines().enumerate())
        .filter(|(_, l)| l.starts_with("revoke"))
        .map(|(n, _)| n + 1)
        .collect();
    assert_eq!(starts, [10, 40, 70]);
    for (cited, wins) in [(1, 10), (20, 10), (30, 40), (52, 40), (60, 70), (200, 70)] {
        assert_eq!(checked(&text, cited, GRANT), (wins, false), "cited {cited}");
    }
}

#[test]
fn a_line_inside_the_quoted_lines_is_not_moved_to_a_copy_that_starts_nearer() {
    let body: String = (0..19).map(|n| format!("  step({n});\n")).collect();
    let block = format!("function the_whole_job() {{\n{body}  return end_of_the_job;\n}}\n");
    let text = format!("{block}{block}");
    // Line 18 is in the first block (1 to 22). The copy starts at 23, which is nearer than 1.
    assert_eq!(checked(&text, 18, &block), (18, false));
    // Of a quote with parts left out too.
    let short = "function the_whole_job() {\n...\n  return end_of_the_job;";
    assert_eq!(checked(&text, 18, short), (18, false));
    assert_eq!(checked(&text, 23, short), (23, false));
}

/// The model often names the line at fault and quotes the function around it.
#[test]
fn a_line_inside_the_quoted_lines_stays_the_line_of_the_finding() {
    let body: String = (0..38).map(|n| format!("  step({n});\n")).collect();
    let function = format!("export function wholeJob() {{\n{body}}}\n");
    let text = at_line(11, &format!("{function}\nsomething_else();\n"));
    let short = "export function wholeJob() {\n...\n  step(36);\n  step(37);";
    for quote in [function.as_str(), short] {
        for cited in [11, 12, 30, 45, 49] {
            assert_eq!(checked(&text, cited, quote), (cited, false));
        }
        // Outside of it the finding goes to the first line of the quote.
        for cited in [2, 53] {
            assert_eq!(checked(&text, cited, quote), (11, false));
        }
    }
    // An altered quote is not excused by a line in the middle of what is left.
    assert_eq!(
        checked(&text, 45, &function.replace("step(20)", "leak(20)")),
        (45, true)
    );
    assert_eq!(
        checked(&text, 45, &short.replace("step(36)", "leak(36)")),
        (45, true)
    );
}

/// Most quotes a real run held stood a few lines below the named line, inside the lines from it to
/// the end line the finder gave.
#[test]
fn a_quote_below_the_named_line_is_found_with_and_without_an_end_line() {
    let body: String = (0..30).map(|n| format!("  step({n});\n")).collect();
    let text = at_line(11, &format!("export function wholeJob() {{\n{body}}}\n"));
    let files = [("a.txt".to_string(), text)];
    let check = |quote: &str, end: Option<usize>| {
        let mut f = row("a.txt", 11, quote);
        if let Some(end) = end {
            let key = crate::ai_audit::agent_finder::reply::FINDER_END_LINE_CAPTURE;
            f.captures.insert(key.to_string(), end.to_string());
        }
        let mut rows = vec![f];
        verify_evidence(&mut rows, &files, None);
        let held = rows[0].captures.contains_key(EVIDENCE_UNVERIFIED_CAPTURE);
        assert_eq!(snippet_near_line(&files[0].1, quote, rows[0].line), !held);
        (rows[0].line, held)
    };
    for end in [None, Some(11), Some(42), Some(400)] {
        // Five and eighteen lines below.
        assert_eq!(check("  step(4);\n  step(5);", end), (16, false));
        assert_eq!(check("  step(17);\n  step(18);", end), (29, false));
        // One of the lines is altered, or left out without a sign for it.
        assert_eq!(check("  step(17);\n  leak(18);", end), (11, true));
        assert_eq!(check("  step(17);\n  step(19);", end), (11, true));
        // In the file, and in every other one: the named lines do not vouch for it.
        assert_eq!(check("}\n\n", end), (11, true));
        assert_eq!(check(");\n}", end), (11, true));
    }
}

#[test]
fn a_copy_inside_the_named_lines_comes_before_a_nearer_one_above_them() {
    let block = "await bookings.remove(id);\nawait mails.sendCancelled(id);\n";
    let text = at_line(20, block) + &at_line(27, block);
    let file = IndexedFile::new(std::borrow::Cow::Borrowed(&text));
    let first_line = "await bookings.remove(id);";
    for quote in [block, first_line] {
        let start = |named| quote_place::locate(&file, quote, named).map(|p| p.start);
        // The copies start at line 20 and at line 48.
        assert_eq!(start((26, 60)), Some(48));
        assert_eq!(start((26, 26)), Some(20));
        // Two lines off is the usual error in a named line.
        assert_eq!(start((23, 60)), Some(20));
        assert_eq!(start((10, 60)), Some(20));
        assert_eq!(start((60, 70)), Some(48));
    }
}

#[test]
fn a_row_near_its_quote_keeps_its_line() {
    let text = at_line(151, CHILDREN);
    let quote = "revoke all on public.children from anon, authenticated;\n\
                 grant select, insert, update on public.children to authenticated;";
    for cited in 159..=165 {
        assert_eq!(checked(&text, cited, quote), (cited, false));
    }
}

// ── What is masked, and the absorbed places ─────────────────────────────────────────────────

#[test]
fn a_masked_quote_is_found_in_the_file_that_holds_the_key() {
    let key = format!("sk_live_{}", "a1B2c3D4e5F6g7H8i9J0k1L2");
    let code =
        format!("  const stripe = new Stripe('{key}');\n  await stripe.charges.create(order);\n");
    let text = at_line(
        30,
        &format!("{code}  log(order);\n  await notifyTheShop(order);\n"),
    );
    let mut quote = code.clone();
    crate::onboard::redact::redact_string(&mut quote);
    assert!(!quote.contains(&key), "{quote}");
    assert_eq!(checked(&text, 3, &quote), (30, false));
    let gap = format!(
        "{}\n...\n  await notifyTheShop(order);",
        quote.lines().next().unwrap()
    );
    assert_eq!(checked(&text, 3, &gap), (30, false));
}

#[test]
fn an_absorbed_place_is_found_the_same_way() {
    let text = format!("{}\n{PAPERS}", at_line(151, CHILDREN));
    let files = [("b.sql".to_string(), text.clone())];
    let mut f = row("b.sql", 151, "create table public.children (");
    let site =
        |line, snippet| MergedLocation::site("acme/school", "b.sql", line, "AI-X", snippet, false);
    f.also_locations = vec![
        site(3, "revoke all on public.children from anon, authenticated;\ngrant select, insert, update on public.children to authenticated;"),
        site(3, PAPERS_QUOTE),
        site(3, "revoke all on public.children from anon;\ngrant everything on public.children;"),
    ];
    let mut rows = vec![f];
    let counts = verify_evidence(&mut rows, &files, None);
    let lines: Vec<usize> = rows[0].also_locations.iter().map(|s| s.line).collect();
    assert_eq!(lines, [162, line_of(&text, "create function"), 3]);
    assert_eq!((counts.site_verified, counts.site_unverified), (2, 1));
    assert_eq!(
        rows[0]
            .captures
            .get(EVIDENCE_UNVERIFIED_SITES_CAPTURE)
            .map(String::as_str),
        Some("b.sql:3")
    );
}

// ── A large file ────────────────────────────────────────────────────────────────────────────

/// A file of 20,000 lines where each quote stands once, and the start of a quote stands often.
fn large_file() -> String {
    (0..20_000)
        .map(|n| match n % 4 {
            0 => "begin_of_a_common_job();\n".to_string(),
            1 => format!("  const value_{n} = read({n});\n"),
            2 => format!("  write(value_{}, {n});\n", n - 1),
            _ => "\n".to_string(),
        })
        .collect()
}

#[test]
fn many_findings_in_a_large_file_read_it_once() {
    let text = large_file();
    let files = [("a.txt".to_string(), text)];
    let mut rows: Vec<Finding> = Vec::new();
    for i in 0..300 {
        let n = i * 64 + 1;
        let real = format!("const value_{n} = read({n});\nwrite(value_{n}, {});", n + 1);
        let gap = format!(
            "begin_of_a_common_job();\n...\nwrite(value_{n}, {});",
            n + 1
        );
        let invented = format!("begin_of_a_common_job();\n...\nwrite(value_{n}, nowhere_at_all);");
        for quote in [real, gap, invented] {
            rows.push(row("a.txt", 20_000 - n, &quote));
        }
    }
    let before = std::time::Instant::now();
    super::quote_place::reset_read_count();
    let counts = verify_evidence(&mut rows, &files, None);
    eprintln!("900 findings in 20,000 lines: {:?}", before.elapsed());
    assert!(
        super::quote_place::read_count() <= 3,
        "as it is and as masked"
    );
    for (i, three) in rows.chunks(3).enumerate() {
        assert_eq!(three[0].line, i * 64 + 2, "the whole quote");
        assert_eq!(
            three[2].line,
            20_000 - (i * 64 + 1),
            "the invented one stays"
        );
    }
    assert_eq!((counts.verified, counts.unverified), (600, 300));
}
