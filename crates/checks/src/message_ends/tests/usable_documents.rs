//! What a database or a check of the message gives back: its fields stand where it is described.

use super::repo;

fn seen(files: &[(&str, &str)]) -> (usize, usize) {
    let seen = repo(files);
    let all = seen.found.lines(&seen.lists).concat();
    (
        seen.found.differences.len(),
        all.matches("Can't tell").count(),
    )
}

const SCHEMA: &str = "new mongoose.Schema({ user: { type: String }, text: String })";

fn made(schema: &str, more: &str, body: &str, reads: &str) -> (usize, usize) {
    let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nsocket.on(\"said\", (m) => show(m.user, m.{reads}));\n");
    let model = format!("const mongoose = require(\"mongoose\");\nconst schema = {schema};\n{more}\nmodule.exports = mongoose.model(\"Note\", schema);\n");
    let server = format!("const {{ Server }} = require(\"socket.io\");\nconst Note = require(\"./note\");\nconst io = new Server(1);\nconst app = require(\"express\")();\napp.post(\"/notes\", async (req, res) => {{\n  {body}\n}});\n");
    seen(&[
        ("server.js", &server),
        ("note.js", &model),
        ("web.js", &page),
    ])
}

const WAYS: &[&str] = &[
    "const note = new Note(req.body); await note.save(); io.emit(\"said\", note);",
    "const note = await new Note(req.body).save(); io.emit(\"said\", note);",
    "const note = new Note(req.body); const saved = await note.save(); io.emit(\"said\", saved);",
    "const note = await Note.create(req.body); io.emit(\"said\", note);",
    "const note = await Note.findById(req.params.id); io.emit(\"said\", note);",
    "const note = await Note.findOneAndUpdate({}, req.body, { new: true }); io.emit(\"said\", note);",
    "const note = await Note.findById(1).populate(\"user\").lean(); io.emit(\"said\", note);",
    "const note = await Note.findById(1); io.emit(\"said\", { ...note.toObject(), at: 1 });",
];

#[test]
fn a_document_that_was_saved() {
    for body in WAYS {
        assert_eq!(made(SCHEMA, "", body, "text"), (0, 0), "{body}");
        assert_eq!(made(SCHEMA, "", body, "_id"), (0, 0), "{body}");
        assert_eq!(made(SCHEMA, "", body, "txt"), (1, 0), "{body}");
        // Without the option there are no times.
        assert_eq!(made(SCHEMA, "", body, "createdAt"), (1, 0), "{body}");
        let times = SCHEMA.replace("String })", "String }, { timestamps: true })");
        assert_eq!(made(&times, "", body, "createdAt"), (0, 0), "{body}");
        assert_eq!(made(&times, "", body, "txt"), (1, 0), "{body}");
    }
}

/// The description says more than its fields, or not all of them.
#[test]
fn a_document_that_may_hold_more() {
    let body = WAYS[0];
    for (schema, more) in [
        (SCHEMA, "schema.virtual(\"txt\").get(() => 1);"),
        (SCHEMA, "schema.add({ txt: String });"),
        (SCHEMA, "schema.plugin(require(\"some-plugin\"));"),
        (SCHEMA, "schema.set(\"toJSON\", { virtuals: true });"),
        (SCHEMA, "extend(schema);"),
        (SCHEMA, "schema.options.toJSON = { virtuals: true };"),
        (
            SCHEMA,
            "mongoose.model(\"Other\", schema).discriminator(\"Long\", long);",
        ),
        (SCHEMA, "mongoose.plugin(require(\"some-plugin\"));"),
        (
            "new mongoose.Schema({ user: String, text: String, ...more })",
            "",
        ),
        (
            "new mongoose.Schema({ user: String, text: String }, { strict: false })",
            "",
        ),
        (
            "new mongoose.Schema({ user: String, text: String }, { toJSON: { virtuals: true } })",
            "",
        ),
        (
            "new mongoose.Schema({ user: String, text: String }, options)",
            "",
        ),
    ] {
        assert_eq!(made(schema, more, body, "text"), (0, 0), "{schema} {more}");
        assert_eq!(made(schema, more, body, "txt"), (0, 1), "{schema} {more}");
    }
    // Its fields stand under a name of their own.
    let named = "new mongoose.Schema(fields)";
    let fields = |more: &str| made(named, more, body, "txt");
    assert_eq!(fields("var fields = { user: String };"), (1, 0));
    assert_eq!(
        fields("var fields = { user: String }; fields.txt = String;"),
        (0, 1)
    );
    // These say nothing of the fields.
    for more in [
        "schema.index({ user: 1 });",
        "schema.pre(\"save\", function (next) { next(); });",
        "schema.methods.short = function () { return this.text; };",
    ] {
        assert_eq!(made(SCHEMA, more, body, "txt"), (1, 0), "{more}");
    }
    // `id` is there for code of the server, and not in what is sent as text.
    assert_eq!(made(SCHEMA, "", body, "id").0, 0);
    // It isn't the document that goes out, or something is done to it.
    for body in [
        "const note = await Note.find(); io.emit(\"said\", note);",
        "const note = await Note.updateOne({}, req.body); io.emit(\"said\", note);",
        "const note = await Note.findById(1).select(pick); fill(note); io.emit(\"said\", note);",
        "const note = await Note.findById(1).lean(); note.txt = 1; io.emit(\"said\", note);",
    ] {
        assert_eq!(made(SCHEMA, "", body, "txt").0, 0, "{body}");
    }
}

/// `z.object(...).parse(m)` takes out what the description doesn't name.
#[test]
fn a_message_that_was_checked() {
    let run = |schema: &str, body: &str, reads: &str| {
        let page = format!("import {{ io }} from \"socket.io-client\";\nconst socket = io();\nform.onsubmit = () => socket.emit(\"say\", load());\nsocket.on(\"said\", (m) => show(m.user, m.{reads}));\n");
        let server = format!("import {{ Server }} from \"socket.io\";\nimport {{ z }} from \"zod\";\nconst io = new Server(1);\nconst Note = {schema};\nio.on(\"connection\", (socket) => {{\n  socket.on(\"say\", async (m) => {{\n    {body}\n  }});\n}});\n");
        seen(&[("server.ts", &server), ("web.ts", &page)])
    };
    let schema = "z.object({ user: z.string(), text: z.string().optional() })";
    for body in [
        "const note = Note.parse(m); io.emit(\"said\", note);",
        "io.emit(\"said\", Note.parse(m));",
        "const note = await Note.parseAsync(m); io.emit(\"said\", { ...note, at: 1 });",
        "const { success, data } = Note.safeParse(m); if (success) io.emit(\"said\", data);",
        "const read = Note.safeParse(m); if (!read.success) return; io.emit(\"said\", read.data);",
    ] {
        assert_eq!(run(schema, body, "text").0, 0, "{body}");
        assert_eq!(run(schema, body, "txt"), (1, 0), "{body}");
        for open in [
            "z.object({ user: z.string() }).passthrough()",
            "z.looseObject({ user: z.string() })",
            "z.object({ user: z.string() }).transform((one) => ({ ...one, txt: 1 }))",
            "z.object({ user: z.string() }).merge(More)",
            "z.object({ user: z.string(), ...more })",
            "z.object(shape);\nshape.txt = z.string();\nconst shape = { user: z.string() }",
        ] {
            assert_eq!(run(open, body, "txt").0, 0, "{open} {body}");
        }
    }
}
