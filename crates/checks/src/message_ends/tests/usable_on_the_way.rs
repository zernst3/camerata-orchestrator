//! Something of the app's own between the call that sends and the connection, or between the
//! connection and the handler, that adds a field to the message.

use super::{repo, Seen};

const PAGE: &str = "const socket = new WebSocket(`ws://${location.host}/live`);\nsocket.onmessage = (event) => {\n  const m = JSON.parse(event.data);\n  if (m.type === \"paid\") show(m.order.toFixed(), m.at.trim());\n  if (m.type === \"sent\") done(m.id.toFixed());\n};\n";

fn lines(seen: &Seen) -> Vec<String> {
    seen.found.lines(&seen.lists)
}

const LINE: &str = "class Line:\n    def __init__(self, ws):\n        self.ws = ws\n\n    async def send_json(self, data):\n        CHANGE\n";
const MANAGER: &str = "class WebSocketManager:\n    def __init__(self):\n        self.all = []\n\n    async def connect(self, ws: WebSocket):\n        await ws.accept()\n        self.all.append(ws)\n\n    async def send_json(self, data):\n        for ws in self.all:\n            CHANGE\n\n\nmanager = WebSocketManager()\n";
const SENDS: &str = "    await X.send_json({\"type\": \"paid\", \"order\": 1})\n    await X.send_json({\"type\": \"sent\", \"id\": 1})\n";

fn python(class: &str, change: &str, handler: &str, page: &str) -> Seen {
    let class = class.replace("CHANGE", change);
    let server = format!("from fastapi import FastAPI, WebSocket\n\napp = FastAPI()\n\n\n{class}\n\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n{handler}");
    repo(&[
        ("server/__init__.py", ""),
        ("server/live.py", &server),
        ("web/live.ts", page),
    ])
}

/// An object of the app stands around the connection and stamps each message.
#[test]
fn an_object_around_the_connection_in_python() {
    let in_line = [
        "data[\"at\"] = now()\n        await self.ws.send_json(data)",
        "await self.ws.send_json({**data, \"at\": now()})",
        "data.update(stamp())\n        await self.ws.send_json(data)",
    ];
    let of = |object: &str| SENDS.replace('X', object);
    let handlers = [
        format!("    line = Line(ws)\n{}", of("line")),
        format!("    ws = Line(ws)\n{}", of("ws")),
        format!(
            "    await serve(Line(ws))\n\n\nasync def serve(ws: Line):\n{}",
            of("ws")
        ),
    ];
    for change in in_line {
        for handler in &handlers {
            let seen = python(LINE, change, handler, PAGE);
            assert!(
                seen.found.differences.is_empty(),
                "{change}\n{handler} {:#?}",
                lines(&seen)
            );
        }
    }
    let handler = format!("    await manager.connect(ws)\n{}", of("manager"));
    for change in [
        "await ws.send_json({**data, \"at\": now()})",
        "data[\"at\"] = now()\n            await ws.send_json(data)",
    ] {
        let seen = python(MANAGER, change, &handler, PAGE);
        assert!(
            seen.found.differences.is_empty(),
            "{change} {:#?}",
            lines(&seen)
        );
    }
}

/// The same object without that field, and with it but another one missing.
#[test]
fn an_object_around_the_connection_that_adds_nothing() {
    let line = format!("    line = Line(ws)\n{}", SENDS.replace('X', "line"));
    let manager = format!(
        "    await manager.connect(ws)\n{}",
        SENDS.replace('X', "manager")
    );
    for (class, change, handler) in [
        (LINE, "await self.ws.send_json(data)", &line),
        (MANAGER, "await ws.send_json(data)", &manager),
    ] {
        let seen = python(class, change, handler, PAGE);
        assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
        let all = lines(&seen).concat();
        assert!(all.contains("`at` is read"), "{all}");
        let page = PAGE.replace("m.at.trim()", "1");
        let seen = python(class, change, handler, &page);
        assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    }
    let page = PAGE.replace("m.order", "m.orderId");
    for (class, change, handler) in [
        (
            LINE,
            "await self.ws.send_json({**data, \"at\": now()})",
            &line,
        ),
        (
            LINE,
            "data[\"at\"] = now()\n        await self.ws.send_json(data)",
            &line,
        ),
        (
            LINE,
            "data.update({\"at\": now()})\n        await self.ws.send_json(data)",
            &line,
        ),
        (
            MANAGER,
            "data[\"at\"] = now()\n            await ws.send_json(data)",
            &manager,
        ),
    ] {
        let seen = python(class, change, handler, &page);
        let all = lines(&seen).concat();
        assert_eq!(seen.found.differences.len(), 1, "{change} {all}");
        assert!(all.contains("`orderId` is read"), "{all}");
    }
}

/// A type that the page doesn't know, sent through an object that only passes it on.
#[test]
fn an_object_around_the_connection_leaves_nothing_open() {
    let line = format!("    line = Line(ws)\n{}", SENDS.replace('X', "line"));
    let change = "await self.ws.send_json(data)";
    let page = PAGE.replace("m.at.trim()", "1");
    let right = python(LINE, change, &line, &page);
    assert_eq!(lines(&right).len(), 1, "{:#?}", lines(&right));
    let wrong = python(LINE, change, &line.replace("\"paid\"", "\"payed\""), &page);
    assert_eq!(wrong.found.differences.len(), 2, "{:#?}", lines(&wrong));
    // It sends something of its own too.
    let more = format!("{change}\n        await self.ws.send_json(load())");
    let open = python(LINE, &more, &line.replace("\"paid\"", "\"payed\""), &page);
    assert!(
        !lines(&open).concat().contains("nothing sends it"),
        "{:#?}",
        lines(&open)
    );
}

/// A function around the handler of a job sets a field of it.
#[test]
fn a_function_around_the_handler_of_a_job() {
    let of = |around: &str, reads: &str| {
        let send = "import { Queue } from \"bullmq\";\nconst mail = new Queue(\"mail\");\nexport const go = (to: string) => mail.add(\"hello\", { to });\n";
        let work = format!("import {{ Worker }} from \"bullmq\";\n{around}\nnew Worker(\"mail\", traced(async (job) => {{ send(job.data.to.trim(), job.data.{reads}.trim()); }}));\n");
        repo(&[("src/send.ts", send), ("src/work.ts", &work)])
    };
    for around in [
        "const traced = (run) => async (job) => { job.data.trace = id(); return run(job); };",
        "function traced(run) {\n  return async (job, token) => {\n    Object.assign(job.data, { trace: id() });\n    return run(job, token);\n  };\n}",
        "const traced = (run) => (job) => run({ ...job, data: { ...job.data, trace: id() } });",
        "const traced = (run) => async (job) => { job.data = { ...job.data, trace: id() }; return run(job); };",
        "const traced = (run) => async (job) => { stamp(job); return run(job); };",
    ] {
        println!("{around}");
        let seen = of(around, "trace");
        assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    }
    // It only looks at the job.
    let logs = "const traced = (run) => async (job) => { log.info(job.id); return run(job); };";
    let seen = of(logs, "trace");
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
}

const MODELS: &str = "from pydantic import BaseModel, ConfigDict\nfrom .base import CAMEL, Base\n\n\nclass Paid(BaseModel):\n    CONFIG\n    type: str = \"paid\"\n    order_id: int\n";

/// Settings of a model that stand in another file, and a field that is made by a method.
#[test]
fn settings_of_a_model_that_stand_elsewhere() {
    let base = "from pydantic import BaseModel, ConfigDict\nfrom pydantic.alias_generators import to_camel\n\nCAMEL = ConfigDict(alias_generator=to_camel, serialize_by_alias=True)\n\n\ndef settings():\n    return CAMEL\n\n\nclass Base(BaseModel):\n    model_config = CAMEL\n";
    let of = |models: &str, reads: &str| {
        let server = "from fastapi import FastAPI, WebSocket\nfrom .models import Paid\n\napp = FastAPI()\n\n\n@app.websocket(\"/live\")\nasync def live(ws: WebSocket):\n    await ws.accept()\n    await ws.send_json(Paid(order_id=1).model_dump())\n    await ws.send_json({\"type\": \"sent\", \"id\": 1})\n";
        let page = PAGE.replace(
            "m.order.toFixed(), m.at.trim()",
            &format!("m.{reads}.toFixed()"),
        );
        repo(&[
            ("server/__init__.py", ""),
            ("server/base.py", base),
            ("server/models.py", models),
            ("server/live.py", server),
            ("web/live.ts", &page),
        ])
    };
    for (config, reads) in [
        ("model_config = CAMEL", "orderId"),
        ("model_config = settings()", "orderId"),
        ("model_config: ConfigDict = CAMEL", "orderId"),
        ("model_config = {**CAMEL}", "orderId"),
    ] {
        let seen = of(&MODELS.replace("CONFIG", config), reads);
        assert!(
            seen.found.differences.is_empty(),
            "{config} {:#?}",
            lines(&seen)
        );
    }
    let made = "@made\n    @property\n    def total(self) -> int:\n        return 1\n";
    let models = MODELS.replace("CONFIG", made);
    let models = models.replace(
        "from .base",
        "from pydantic import computed_field as made\nfrom .base",
    );
    let seen = of(&models, "total");
    assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    // Settings that are written out and change no name, and a plain property.
    for config in [
        "model_config = ConfigDict(frozen=True)",
        "model_config = {\"extra\": \"forbid\"}",
        "@property\n    def total(self) -> int:\n        return 1\n",
    ] {
        let seen = of(&MODELS.replace("CONFIG", config), "orderId");
        assert_eq!(
            seen.found.differences.len(),
            1,
            "{config} {:#?}",
            lines(&seen)
        );
    }
}

/// `onSaved` in another component says nothing of this one.
#[test]
fn a_handler_that_is_a_value_counts_for_its_own_component() {
    let dialog = "<template><button @click=\"save\">x</button></template>\n<script setup>\nVALUE\nconst emit = defineEmits([\"closed\"]);\nfunction save() { emit(\"closed\"); }\n</script>\n";
    let page = "<script setup>\nimport Dialog from \"./Dialog.vue\";\n</script>\n<template><Dialog @saved=\"load\" @closed=\"load\" /></template>\n";
    let of = |value: &str, more: (&str, &str)| {
        repo(&[
            ("web/Dialog.vue", &dialog.replace("VALUE", value)),
            ("web/Page.vue", page),
            more,
        ])
    };
    for more in [
        ("web/Other.vue", "<script setup>\ndefineProps({ onSaved: Function });\n</script>\n<template><p>a</p></template>\n"),
        ("web/other.ts", "export const other = { onSaved: () => load() };\n"),
    ] {
        let seen = of("", more);
        assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
        assert!(lines(&seen).concat().contains("`saved`"), "{:#?}", lines(&seen));
    }
    for (value, more) in [
        ("defineProps({ onSaved: Function });", ("web/README.md", "")),
        (
            "import { values } from \"./values\";\ndefineProps(values);",
            (
                "web/values.ts",
                "export const values = { onSaved: Function };\n",
            ),
        ),
    ] {
        let seen = of(value, more);
        assert!(seen.found.differences.is_empty(), "{:#?}", lines(&seen));
    }
}

/// A name that is put together and only compared starts nothing.
#[test]
fn a_task_name_that_is_only_compared() {
    let of = |uses: &str| {
        let go = format!("from .tasks import app\n\nKNOWN = [\"app.tasks.mail\"]\n\n\ndef start():\n    app.send_task(\"app.tasks.mial\", args=[1])\n    app.send_task(\"app.tasks.mail\", args=[1])\n\n\ndef is_known(name):\n{uses}\n\n\ndef other(full):\n    run(full)\n");
        repo(&[
            ("app/__init__.py", ""),
            ("app/tasks.py", "from celery import Celery\n\napp = Celery(\"app\")\n\n\n@app.task(name=\"app.tasks.mail\")\ndef mail(to):\n    print(to)\n"),
            ("app/go.py", &go),
        ])
    };
    for uses in [
        "    return f\"app.tasks.{name}\" in KNOWN",
        "    return name.key == f\"app.tasks.{name}\"",
        "    full = f\"app.tasks.{name}\"\n    if full in KNOWN or full.startswith(\"b\"):\n        return True",
    ] {
        let seen = of(uses);
        assert_eq!(seen.found.differences.len(), 1, "{uses} {:#?}", lines(&seen));
        assert!(lines(&seen).concat().contains("app/go.py:7"), "{:#?}", lines(&seen));
    }
    for uses in [
        "    return find(f\"app.tasks.{name}\")",
        "    full = f\"app.tasks.{name}\"\n    if full in KNOWN:\n        find(full)",
        "    full = f\"app.tasks.{name}\"\n    return full",
    ] {
        let seen = of(uses);
        assert!(
            seen.found.differences.is_empty(),
            "{uses} {:#?}",
            lines(&seen)
        );
    }
}

/// A class of the app with a method `send` says nothing of a connection that the library gave.
#[test]
fn a_method_of_the_same_name_in_another_class() {
    let class = "class Mail:\n    def send(self, data):\n        post(data)\n\n\nclass Feed:\n    def __init__(self, link):\n        self.link = link\n        self.ws = None\n\n    async def start(self, message):\n        self.ws = await self.link.__aenter__()\n        await self.ws.send(json.dumps({\"type\": \"paid\", \"order\": 1}))\n        await self.ws.send(json.dumps({\"type\": \"sent\", \"id\": 1}))\n";
    let seen = python(class, "", "    await Feed(ws).start(1)\n", PAGE);
    assert_eq!(seen.found.differences.len(), 1, "{:#?}", lines(&seen));
    assert!(
        lines(&seen).concat().contains("`at` is read"),
        "{:#?}",
        lines(&seen)
    );
}
