//! A Socket.IO server in Python (`python-socketio`, Flask-SocketIO) beside an app in TypeScript.

use super::{linked, repo, Seen};

const SERVER: &str = "import socketio\n\nsio = socketio.AsyncServer(async_mode=\"asgi\")\nasgi = socketio.ASGIApp(sio)\n\n\n@sio.event\nasync def connect(sid, environ):\n    print(\"connected\", sid)\n\n\n@sio.on(\"game:join\")\nasync def join(sid, data):\n    await sio.enter_room(sid, data[\"code\"])\n    await sio.emit(\"game:players\", [data[\"name\"]], room=data[\"code\"])\n";
const APP: &str = "import { io } from \"socket.io-client\";\nconst socket = io(import.meta.env.VITE_URL);\nsocket.on(\"game:players\", show);\nexport const join = (code, name) => socket.emit(\"game:join\", { code, name });\n";

fn with(server: &str, app: &str) -> Seen {
    repo(&[("api/main.py", server), ("web/game.ts", app)])
}

#[test]
fn both_directions_meet() {
    with(SERVER, APP).is_right();
    let flask = "from flask import Flask\nfrom flask_socketio import SocketIO, emit\n\napp = Flask(__name__)\nsocketio = SocketIO(app)\n\n\n@socketio.on(\"game:join\")\ndef join(data):\n    emit(\"game:players\", [data[\"name\"]], broadcast=True)\n\n\nif __name__ == \"__main__\":\n    socketio.run(app)\n";
    with(flask, APP).is_right();
    // The name of the function, a call with the function, and a class.
    let app = APP.replace("game:join", "join");
    let event = SERVER.replace("@sio.on(\"game:join\")", "@sio.event");
    with(&event, &app).is_right();
    let class = "import socketio\nsio = socketio.AsyncServer()\n\n\nclass Game(socketio.AsyncNamespace):\n    async def on_connect(self, sid, environ):\n        pass\n\n    async def on_join(self, sid, data):\n        await self.emit(\"game:players\", [])\n\n\nsio.register_namespace(Game(\"/\"))\n";
    with(class, &app).is_right();
    let call = SERVER.replace("@sio.on(\"game:join\")\n", "") + "\n\nsio.on(\"game:join\", join)\n";
    with(&call, APP).is_right();
}

#[test]
fn a_name_that_the_server_can_not_receive_stays_a_difference() {
    assert_eq!(
        with(SERVER, &APP.replace("game:join", "game:jion")).differences(),
        linked(
            "Spelling",
            "web/game.ts:4 Sends /#game:jion",
            "api/main.py:12 Receives /#game:join"
        )
    );
    let app = format!("{APP}socket.on(\"result\", show);\n");
    assert_eq!(
        with(SERVER, &app).differences(),
        ["NobodySends: web/game.ts:5 Receives /#result"]
    );
    let server = format!("{SERVER}    await sio.emit(\"question\", 1)\n");
    assert_eq!(
        with(&server, APP).differences(),
        ["NobodyReceives: api/main.py:16 Sends /#question"]
    );
}

/// The server object goes to other files as an import or a parameter, and names are constants.
#[test]
fn a_server_in_several_files_is_followed() {
    let core = "import socketio\n\nsio = socketio.AsyncServer()\n";
    let names = "PLAYERS = \"game:players\"\n";
    let events = "from .core import sio\nfrom .names import PLAYERS\n\n\n@sio.on(\"game:join\")\nasync def join(sid, data):\n    await sio.emit(PLAYERS, [])\n";
    let given = "from .names import PLAYERS\n\n\ndef register(server):\n    @server.on(\"game:join\")\n    async def join(sid, data):\n        await server.emit(PLAYERS, [])\n";
    let main = "from .core import sio\nfrom .events import register\n\nregister(sio)\n";
    for (events, main) in [(events, "from . import events\n"), (given, main)] {
        let app = |text: &str| {
            repo(&[
                ("api/core.py", core),
                ("api/names.py", names),
                ("api/events.py", events),
                ("api/main.py", main),
                ("web/game.ts", text),
            ])
        };
        app(APP).is_right();
        assert_eq!(
            app(&APP.replace("game:join", "game:leave"))
                .differences()
                .len(),
            2,
            "{events}"
        );
    }
}

/// It may take or send any name.
#[test]
fn a_server_that_may_take_every_name_leaves_it_open() {
    let app = format!("{APP}socket.emit(\"game:leave\");\n");
    assert_eq!(with(SERVER, &app).differences().len(), 1);
    for more in [
        "\n\nsio.on(name, join)\n",
        "\n\nfor name in NAMES:\n    sio.on(name, join)\n",
        "\n\n@sio.on(f\"game:{kind}\")\nasync def any(sid, data):\n    pass\n",
        "\n\nregister(sio)\n",
        "\n\nhandlers = {\"x\": sio}\n",
        "\n\nsio.handlers[\"/\"].update(more)\n",
        "\n\nclass Game(socketio.AsyncNamespace):\n    async def trigger_event(self, event, *args):\n        pass\n\n\nsio.register_namespace(Game(\"/\"))\n",
        "\n\nTABLE = {\"game:leave\": leave}\n",
    ] {
        let seen = with(&format!("{SERVER}{more}"), &app);
        println!("{more}");
        seen.is_not_compared("web/game.ts:5 Sends /#game:leave", "");
    }
    // The library calls this one for every name without a function of its own.
    with(
        &format!("{SERVER}\n\n@sio.on(\"*\")\nasync def any(event, sid, data):\n    pass\n"),
        &app,
    )
    .is_right();
}

/// A program that is itself a client, and a file that is broken.
#[test]
fn a_client_in_python_and_a_file_that_cannot_be_read() {
    let server = "import { Server } from \"socket.io\";\nconst io = new Server(1);\nio.on(\"connection\", (s) => { s.on(\"scan\", save); });\nio.emit(\"print\", 1);\n";
    let client = "import socketio\n\nsio = socketio.Client()\n\n\n@sio.on(\"print\")\ndef on_print(data):\n    sio.emit(\"scan\", data)\n\n\nsio.connect(\"http://localhost\")\nsio.wait()\n";
    let of = |client: &str| repo(&[("server/io.ts", server), ("kiosk/main.py", client)]);
    of(client).is_right();
    assert_eq!(
        of(&client.replace("\"scan\"", "\"scam\""))
            .differences()
            .len(),
        2
    );
    let broken = client.replace("\"print\"", "\"other\"") + "\ndef (:\n";
    assert_eq!(of(&broken).differences(), Vec::<String>::new());
}

/// More ways to write it. Each has the fault too, and it is found.
#[test]
fn the_ways_to_write_a_server_in_python() {
    let head = "import socketio\n\nsio = socketio.AsyncServer()\n\n\n";
    let good = |text: String| {
        with(&text, APP).is_right();
        let app = APP
            .replace("game:join", "game:leave")
            .replace("game:players", "game:list");
        let app = app.replace("game:list", "board");
        assert_eq!(with(&text, &app).differences().len(), 4, "{text}");
    };
    for body in [
        // An enum, and a table of names.
        "class Ev(str, Enum):\n    JOIN = \"game:join\"\n    PLAYERS = \"game:players\"\n\n\n@sio.on(Ev.JOIN.value)\nasync def join(sid, data):\n    await sio.emit(Ev.PLAYERS, [])\n",
        // A class that holds the server.
        "class Hub:\n    def __init__(self, server):\n        self.server = server\n        self.server.on(\"game:join\", self.join)\n\n    async def join(self, sid, data):\n        await self.server.emit(\"game:players\", [], to=sid)\n\n\nhub = Hub(sio)\n",
        // By its type, by a keyword, and with another name in the function.
        "def setup(app, *, server: socketio.AsyncServer = None):\n    @server.on(\"game:join\", namespace=\"/\")\n    async def join(sid, data):\n        await server.emit(event=\"game:players\", data=[])\n\n\nsetup(app, server=sio)\n",
        // A server that sends from another program, and an exception that is caught.
        "@sio.on(\"game:join\")\nasync def join(sid, data):\n    pass\n\n\nasync def tell():\n    out = socketio.AsyncRedisManager(URL, write_only=True)\n    await out.emit(\"game:players\", [])\n",
        "@app.get(\"/x\")\nasync def x(request):\n    await request.app.state.sio.emit(\"game:players\", [])\n\n\napp.state.sio = sio\nsio.on(\"game:join\", handler=join)\n",
    ] {
        good(format!("{head}{body}"));
    }
}

/// A constant that an end is read from may go to another end that is not read.
#[test]
fn a_constant_that_also_goes_elsewhere_in_python_leaves_it_open() {
    let server = SERVER.replace("\"game:players\"", "PLAYERS") + "\n\nPLAYERS = \"game:players\"\n";
    let app = APP.replace("game:players", "game:all");
    assert_eq!(with(&server, &app).differences().len(), 2);
    let seen = with(&format!("{server}kiosk.show(PLAYERS)\n"), &app);
    assert_eq!(
        seen.differences(),
        ["NobodySends: web/game.ts:3 Receives /#game:all"]
    );
}

/// Another class may keep something else under the same key, and its `send` is no message here.
#[test]
fn the_same_key_in_another_class_is_something_else() {
    let head = "import boto3\nimport socketio\n\n\nclass Hub:\n    def __init__(self):\n        self.client = socketio.AsyncServer()\n        self.client.on(\"game:join\", self.join)\n\n    async def join(self, sid, data):\n        await self.client.emit(\"game:players\", [])\n\n\n";
    let other = "class Queue:\n    def __init__(self):\n        self.client = boto3.client(\"sqs\")\n\n    def put(self, kind):\n        self.client.send(kind)\n        self.client.emit(\"stored\")\n        self.client.purge()\n";
    with(&format!("{head}{other}"), APP).is_right();
    // A class that builds on it, and somebody who has the object.
    let sub = "class Big(Hub):\n    async def leave(self):\n        await self.client.emit(\"game:left\")\n\n\nasync def tell(hub, kind):\n    await hub.client.emit(kind)\n";
    let app = format!("{APP}socket.on(\"game:left\", show);\nsocket.on(\"game:over\", show);\n");
    with(&format!("{head}{sub}"), &app).is_not_compared(
        "web/game.ts:6 Receives /#game:over",
        "at run time could fit",
    );
}

/// `emit` of Flask answers in the namespace of the message it answers.
#[test]
fn flask_answers_in_the_namespace_it_was_asked_in() {
    let server = "from flask_socketio import Namespace, SocketIO, emit\n\nsocketio = SocketIO(app)\n\n\n@socketio.on(\"join\", namespace=\"/chat\")\ndef join(data):\n    emit(\"joined\", data)\n    tell()\n\n\n@socketio.on(\"ask\")\ndef ask(data):\n    emit(\"answer\", data)\n\n\ndef tell():\n    emit(\"told\")\n";
    let app = "import { io } from \"socket.io-client\";\nconst chat = io(\"/chat\");\nconst main = io();\nchat.on(\"joined\", show);\nchat.on(\"told\", show);\nchat.emit(\"join\", 1);\nmain.on(\"answer\", show);\nmain.emit(\"ask\", 1);\n";
    let seen = with(server, app);
    assert_eq!(seen.differences(), Vec::<String>::new());
    let open: Vec<String> = seen.not_compared();
    assert!(open.iter().all(|line| line.contains("told")), "{open:?}");
    assert_eq!(
        with(
            server,
            &app.replace("main.on(\"answer\"", "chat.on(\"answer\"")
        )
        .differences()
        .len(),
        2
    );
}

/// A name that a function sets or takes is not the one of the file, for a message as well.
#[test]
fn a_name_of_a_function_is_not_the_constant_of_the_file() {
    let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"open\", show);\ns.on(\"tick\", show);\n";
    let head = "import socketio\n\nsio = socketio.AsyncServer()\nname = \"Shop\"\n\n\nasync def tick():\n    await sio.emit(\"tick\", 1)\n\n\n";
    for body in [
        "async def f(name):\n    await sio.emit(name, 1)\n",
        "async def f(name: str = \"a\"):\n    await sio.emit(name, 1)\n",
        "async def f(*name):\n    await sio.emit(name, 1)\n",
        "async def f(order):\n    name = order.kind\n    await sio.emit(name, 1)\n",
        "async def f(order):\n    name, other = order\n    await sio.emit(name, 1)\n",
        "async def f(order):\n    for name in order:\n        await sio.emit(name, 1)\n",
        "async def f(order):\n    for _, (name, *_) in order:\n        await sio.emit(name, 1)\n",
        "async def f(order):\n    with order as name:\n        await sio.emit(name, 1)\n",
        "async def f(order):\n    if (name := order.kind):\n        await sio.emit(name, 1)\n",
        "async def f(order):\n    match order:\n        case [name, _]:\n            await sio.emit(name, 1)\n",
        "async def f(order):\n    [await sio.emit(name, 1) for name in order]\n",
        "async def f(order):\n    from .kinds import name\n    await sio.emit(name, 1)\n",
        "def f():\n    return lambda name: sio.emit(name, 1)\n",
        "def f(name):\n    async def g():\n        await sio.emit(name, 1)\n    return g\n",
        "def f(name):\n    async def g():\n        nonlocal name\n        name = name.lower()\n        await sio.emit(name, 1)\n    return g\n",
        "async def f(order):\n    global name\n    name = order.kind\n    await sio.emit(name, 1)\n",
        "class Room:\n    name = KIND\n    sio.emit(name, 1)\n",
        "class Ev:\n    name = \"Shop\"\n\n\ndef f(Ev):\n    sio.emit(Ev.name, 1)\n",
        // The file itself gives it a second value.
        "for name in KINDS:\n    sio.emit(name, 1)\n",
        "name, other = KINDS\nsio.emit(name, 1)\n",
    ] {
        println!("{body}");
        let seen = with(&format!("{head}{body}"), app);
        seen.is_not_compared("web/game.ts:3 Receives /#open", "run time");
    }
    // The names of another function and of a class are not those of a method.
    for body in [
        "def g(name=\"a\"):\n    pass\n\n\nsio.emit(name, 1)\n",
        "class Room:\n    name = \"room\"\n\n    async def f(self):\n        await sio.emit(name, 1)\n",
        "def g(name):\n    print(name)\n\n\nasync def f():\n    await sio.emit(name, 1)\n",
        "def f(name):\n    async def g():\n        global name\n        await sio.emit(name, 1)\n    return g\n",
    ] {
        println!("{body}");
        let differences = with(&format!("{head}{body}"), app).differences();
        assert_eq!(differences.len(), 2, "{differences:?}");
        let is_shop = |line: &String| line.ends_with("#Shop");
        assert!(differences.iter().any(is_shop), "{differences:?}");
    }
}

/// The reviewer's app: the constant is sent nowhere, so its listener must not look right.
#[test]
fn a_parameter_does_not_send_the_constant_of_its_name() {
    let head = "import socketio\nfrom names import TOPIC\nsio = socketio.AsyncServer()\nevent = \"clock\"\n\n";
    let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"clock\", a);\ns.on(\"news\", a);\n";
    let of = |body: &str| {
        repo(&[
            ("names.py", "TOPIC = \"news\"\n"),
            ("main.py", &format!("{head}{body}")),
            ("web.ts", app),
        ])
    };
    of("async def tell():\n    await sio.emit(event, 1)\n    await sio.emit(TOPIC, 1)\n")
        .is_right();
    let seen = of("async def tell(event, TOPIC):\n    await sio.emit(event, 1)\n    await sio.emit(TOPIC, 1)\n");
    seen.is_not_compared("web.ts:3 Receives /#clock", "run time");
    seen.is_not_compared("web.ts:4 Receives /#news", "run time");
}

/// A function that has the name of the server for something else says nothing about the server.
#[test]
fn a_name_of_a_function_is_not_the_server_of_the_file() {
    let app = format!("{APP}socket.on(\"stored\", show);\n");
    for body in [
        "def store(sio):\n    sio.emit(\"stored\", 1)\n\n\nstore(make_mailer())\n",
        "def store(sio, kind):\n    sio.emit(kind, 1)\n\n\nstore(make_mailer(), 1)\n",
        "def store():\n    sio = make_mailer()\n    sio.emit(\"stored\", 1)\n",
        "def store(all):\n    for sio in all:\n        sio.emit(\"stored\", 1)\n",
        "def store(all):\n    return [sio.emit(\"stored\", 1) for sio in all]\n",
        "def store():\n    from .mail import sio\n    sio.emit(\"stored\", 1)\n",
        "def store(sio):\n    out = sio\n    out.emit(\"stored\", 1)\n",
    ] {
        println!("{body}");
        let seen = with(&format!("{SERVER}\n\n{body}"), &app);
        seen.is_not_compared("web/game.ts:5 Receives /#stored", "");
        // It sends nothing for certain, so nobody has to hear it.
        assert_eq!(
            with(&format!("{SERVER}\n\n{body}"), APP).differences(),
            Vec::<String>::new()
        );
    }
    // The server itself goes in.
    let given =
        format!("{SERVER}\n\ndef store(sio):\n    sio.emit(\"stored\", 1)\n\n\nstore(sio)\n");
    with(&given, &app).is_right();
    assert_eq!(
        with(&given, APP).differences(),
        ["NobodyReceives: api/main.py:19 Sends /#stored"]
    );
    // A function that imports the server has that one.
    let seen = repo(&[
        ("api/core.py", "import socketio\n\nsio = socketio.AsyncServer()\n"),
        ("api/tell.py", "def tell():\n    from .core import sio\n    sio.emit(\"stored\", 1)\n\n\ndef other(sio):\n    sio.emit(\"lost\", 1)\n"),
        ("web/a.ts", "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"stored\", show);\n"),
    ]);
    seen.is_right();
    // `emit` of Flask is a name like any other.
    let flask = "from flask_socketio import SocketIO, emit\n\nsocketio = SocketIO(app)\n\n\n@socketio.on(\"game:join\")\ndef join(data):\n    emit(\"game:players\", [])\n\n\ndef store(emit, kind):\n    emit(kind)\n";
    with(flask, APP).is_right();
    with(flask, &app).is_not_compared("web/game.ts:5 Receives /#stored", "");
}
