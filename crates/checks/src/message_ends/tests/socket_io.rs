//! Socket.IO, in both directions.

use super::{linked, repo, repos};

const SERVER: &str = "import { Server } from \"socket.io\";\n\
     export const io = new Server(httpServer, { cors: {} });\n\
     io.on(\"connection\", (socket) => {\n\
     \x20 socket.on(\"order:join\", (id) => socket.join(id));\n\
     \x20 socket.on(\"disconnect\", () => console.log(\"gone\"));\n\
     });\n\
     export function paid(order) {\n\
     \x20 io.to(order.id).emit(\"order:paid\", { id: order.id });\n\
     }\n";

const SOCKET: (&str, &str) = (
    "web/socket.ts",
    "import { io } from \"socket.io-client\";\nexport const socket = io(import.meta.env.VITE_URL);\n",
);

/// A page that joins an order and waits for its payment.
fn page(joins: &str, waits_for: &str) -> String {
    format!(
        "import {{ useEffect }} from \"react\";\n\
         import {{ socket }} from \"./socket\";\n\
         export function Order({{ id, show }}) {{\n\
         \x20 useEffect(() => {{\n\
         \x20   socket.on(\"connect\", () => socket.emit(\"{joins}\", id));\n\
         \x20   socket.on(\"{waits_for}\", show);\n\
         \x20   return () => {{ socket.off(\"{waits_for}\", show); }};\n\
         \x20 }}, [id]);\n\
         \x20 return null;\n\
         }}\n"
    )
}

#[test]
fn a_renamed_event_is_found_in_both_directions_and_the_twin_is_silent() {
    let of = |page: &str| repo(&[("server/io.ts", SERVER), SOCKET, ("web/Order.tsx", page)]);
    assert_eq!(
        of(&page("order:join", "order:payed")).differences(),
        linked(
            "Spelling",
            "server/io.ts:8 Sends /#order:paid",
            "web/Order.tsx:6 Receives /#order:payed"
        )
    );
    assert_eq!(
        of(&page("order:jion", "order:paid")).differences(),
        linked(
            "Spelling",
            "web/Order.tsx:5 Sends /#order:jion",
            "server/io.ts:4 Receives /#order:join"
        )
    );
    of(&page("order:join", "order:paid")).is_right();
}

#[test]
fn the_app_and_the_server_may_be_two_repositories() {
    let right = page("order:join", "order:paid");
    let wrong = page("order:join", "invoice");
    let of = |page: &str| {
        repos(&[
            ("acme/api", &[("io.ts", SERVER)]),
            ("acme/web", &[SOCKET, ("web/Order.tsx", page)]),
        ])
    };
    of(&right).is_right();
    assert_eq!(
        of(&wrong).differences(),
        [
            "NobodyReceives: io.ts:8 Sends /#order:paid",
            "NobodySends: web/Order.tsx:6 Receives /#invoice",
        ]
    );
}

#[test]
fn an_event_that_only_the_sending_side_listens_to_is_found() {
    let app = "import { socket } from \"./socket\";\n\
               export const type = () => socket.emit(\"typing\");\n\
               socket.on(\"typing\", show);\n";
    let page = page("order:join", "order:paid");
    let files = |server: &str| {
        repo(&[
            ("server/io.ts", server),
            SOCKET,
            ("web/Order.tsx", &page),
            ("web/typing.ts", app),
        ])
    };
    assert_eq!(
        files(SERVER).differences(),
        linked(
            "SameSide",
            "web/typing.ts:2 Sends /#typing",
            "web/typing.ts:3 Receives /#typing"
        )
    );
    // The twin: the server hands it on to the others.
    let server = SERVER.replace(
        "socket.on(\"disconnect\"",
        "socket.on(\"typing\", () => socket.broadcast.emit(\"typing\"));\n  socket.on(\"disconnect\"",
    );
    files(&server).is_right();
}

/// Every way to write it correctly.
#[test]
fn correct_code_is_silent_however_it_is_written() {
    let join_and_paid = page("order:join", "order:paid");
    let cases: &[(&str, &[(&str, &str)])] = &[
        (
            "names from an enum",
            &[
                ("shared/events.ts", "export enum Events { Join = \"order:join\", Paid = \"order:paid\" }\n"),
                ("server/io.ts", "import { Server } from \"socket.io\";\nimport { Events } from \"../shared/events\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {\n  socket.on(Events.Join, (id) => { socket.join(id); io.emit(Events.Paid); });\n});\n"),
                SOCKET,
                ("web/Order.tsx", &join_and_paid),
            ],
        ),
        (
            "a listener for every event, on both sides",
            &[
                ("server/io.ts", "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nio.on(\"connection\", (socket) => {\n  socket.onAny((event, ...args) => log(event, args));\n  socket.emit(\"hello\");\n});\n"),
                SOCKET,
                ("web/a.ts", "import { socket } from \"./socket\";\nsocket.onAny(log);\nsocket.emit(\"whatever\");\n"),
            ],
        ),
        (
            "a namespace, rooms, modifiers and acknowledgements",
            &[
                ("server/io.ts", "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nconst admin = io.of(\"/admin\");\nadmin.on(\"connection\", async (socket) => {\n  socket.on(\"ban\", (id, done) => done(\"ok\"));\n  admin.to(\"all\").except(socket.id).volatile.emit(\"banned\", 1);\n  socket.timeout(500).emit(\"ask\", (error, answer) => {});\n});\nio.on(\"connection\", (socket) => { socket.on(\"ping me\", () => socket.emit(\"pong you\")); });\n"),
                ("web/admin.ts", "import { io } from \"socket.io-client\";\nconst admin = io(`${URL}/admin`, { transports: [\"websocket\"] });\nadmin.emitWithAck(\"ban\", 7);\nadmin.on(\"banned\", show).on(\"ask\", (reply) => reply(1));\nconst plain = io(\"https://api.example.com\");\nplain.emit(\"ping me\");\nplain.once(\"pong you\", show);\n"),
            ],
        ),
        (
            "events of the library, and send with message",
            &[
                ("server/io.js", "const io = require(\"socket.io\")(server);\nio.on(\"connection\", function (socket) {\n  socket.on(\"message\", (text) => io.send(text));\n  socket.on(\"disconnecting\", bye);\n  socket.on(\"error\", bye);\n});\n"),
                ("web/a.js", "const socket = io();\nsocket.send(\"hello\");\nsocket.on(\"message\", show);\nsocket.on(\"connect_error\", retry);\nsocket.io.on(\"reconnect\", retry);\n"),
            ],
        ),
        (
            "handlers in files of their own",
            &[
                ("server/io.ts", "import { Server } from \"socket.io\";\nimport registerOrders from \"./orders\";\nimport { Chat } from \"./chat\";\nconst io = new Server(3000);\nconst onConnection = (socket) => { registerOrders(io, socket); new Chat(io, socket).start(); };\nio.on(\"connection\", onConnection);\n"),
                ("server/orders.ts", "import type { Server, Socket } from \"socket.io\";\nexport default (io: Server, socket: Socket) => {\n  const join = (id: string) => { socket.join(id); io.to(id).emit(\"order:paid\"); };\n  socket.on(\"order:join\", join);\n};\n"),
                ("server/chat.ts", "export class Chat {\n  constructor(private io, private socket) {}\n  start() {\n    this.socket.on(\"chat:say\", this.say.bind(this));\n  }\n  say(text) {\n    this.io.emit(\"chat:said\", text);\n  }\n}\n"),
                SOCKET,
                ("web/Order.tsx", &join_and_paid),
                ("web/chat.ts", "import { socket } from \"./socket\";\nsocket.emit(\"chat:say\", \"hi\");\nsocket.on(\"chat:said\", show);\n"),
            ],
        ),
        (
            "a socket that a function makes once",
            &[
                ("server/io.ts", SERVER),
                ("web/socket.ts", "import { io, Socket } from \"socket.io-client\";\nlet socket: Socket | null = null;\nexport function getSocket() {\n  if (!socket) socket = io();\n  return socket;\n}\n"),
                ("web/a.ts", "import { getSocket } from \"./socket\";\nconst socket = getSocket();\nsocket.emit(\"order:join\", 1);\nsocket.on(\"order:paid\", show);\n"),
            ],
        ),
        (
            "the sockets of a map",
            &[
                ("server/io.ts", "import { Server } from \"socket.io\";\nconst io = new Server(3000);\nconst users = new Map();\nio.on(\"connection\", (socket) => { users.set(socket.id, socket); socket.on(\"order:join\", tell); });\nexport const tell = (id) => {\n  users.get(id)?.emit(\"order:paid\");\n  io.sockets.sockets.get(id)?.emit(\"order:late\");\n};\n"),
                SOCKET,
                ("web/Order.tsx", &join_and_paid),
                ("web/late.ts", "import { socket } from \"./socket\";\nsocket.on(\"order:late\", show);\n"),
            ],
        ),
    ];
    for (what, files) in cases {
        println!("{what}");
        repo(files).is_right();
    }
}

#[test]
fn a_listener_in_a_hook_shows_the_fault_where_the_name_is_written() {
    let hook = "import { useEffect } from \"react\";\n\
                import { socket } from \"./socket\";\n\
                export function useSocketEvent(event: string, handler: (x: unknown) => void) {\n\
                \x20 useEffect(() => {\n\
                \x20   socket.on(event, handler);\n\
                \x20   return () => { socket.off(event, handler); };\n\
                \x20 }, [event, handler]);\n\
                }\n";
    let page = |event: &str| {
        format!(
            "import {{ socket }} from \"./socket\";\n\
             import {{ useSocketEvent }} from \"./useSocketEvent\";\n\
             export function Order({{ show }}) {{\n\
             \x20 useSocketEvent(\"{event}\", show);\n\
             \x20 return <button onClick={{() => socket.emit(\"order:join\", 1)}} />;\n\
             }}\n"
        )
    };
    let of = |page: &str| {
        repo(&[
            ("server/io.ts", SERVER),
            SOCKET,
            ("web/useSocketEvent.ts", hook),
            ("web/Order.tsx", page),
        ])
    };
    assert_eq!(
        of(&page("order:payed")).differences(),
        linked(
            "Spelling",
            "server/io.ts:8 Sends /#order:paid",
            "web/Order.tsx:4 Receives /#order:payed"
        )
    );
    of(&page("order:paid")).is_right();
}

/// The three ways to hide an end that the design names: a helper (above), a table, decorators.
#[test]
fn a_table_of_handlers_and_decorators_are_not_compared() {
    let page = page("order:join", "order:paid");
    let table = "import { Server } from \"socket.io\";\n\
                 import { handlers } from \"./handlers\";\n\
                 const io = new Server(3000);\n\
                 io.on(\"connection\", (socket) => {\n\
                 \x20 for (const [name, run] of Object.entries(handlers)) socket.on(name, run);\n\
                 \x20 socket.emit(\"order:paid\");\n\
                 });\n";
    repo(&[("server/io.ts", table), SOCKET, ("web/Order.tsx", &page)])
        .is_not_compared("web/Order.tsx:5 Sends", "server/io.ts:5");

    let gateway = "import { SubscribeMessage, WebSocketGateway, WebSocketServer } from \"@nestjs/websockets\";\n\
                   @WebSocketGateway()\n\
                   export class Orders {\n\
                   \x20 @WebSocketServer() server;\n\
                   \x20 @SubscribeMessage(\"table:leave\")\n\
                   \x20 leave(client, id) { this.server.emit(\"order:paid\", id); }\n\
                   }\n";
    let seen = repo(&[
        ("server/orders.gateway.ts", gateway),
        ("server/io.ts", SERVER),
        SOCKET,
        ("web/Order.tsx", &page),
        (
            "web/b.ts",
            "import { socket } from \"./socket\";\nsocket.emit(\"table:leave\");\n",
        ),
    ]);
    seen.is_not_compared("web/b.ts:2 Sends", "server/orders.gateway.ts");
}

#[test]
fn a_socket_from_a_context_still_shows_what_the_other_side_misses() {
    let context = "import { createContext, useContext, useEffect, useState } from \"react\";\n\
                   import { io } from \"socket.io-client\";\n\
                   const Context = createContext(null);\n\
                   export const useSocket = () => useContext(Context);\n\
                   export function SocketProvider({ children }) {\n\
                   \x20 const [socket, setSocket] = useState(null);\n\
                   \x20 useEffect(() => { const s = io(); setSocket(s); return () => s.close(); }, []);\n\
                   \x20 return <Context.Provider value={socket}>{children}</Context.Provider>;\n\
                   }\n";
    let page = |event: &str| {
        format!(
            "import {{ useSocket }} from \"./context\";\n\
             export function Order({{ show, player }}) {{\n\
             \x20 const socket = useSocket();\n\
             \x20 socket?.on(\"{event}\", show);\n\
             \x20 socket?.emit(\"order:join\", 1);\n\
             \x20 player.on(\"ended\", show);\n\
             \x20 return null;\n\
             }}\n"
        )
    };
    let of = |page: &str| {
        repo(&[
            ("server/io.ts", SERVER),
            ("web/context.tsx", context),
            ("web/Order.tsx", page),
        ])
    };
    assert_eq!(
        of(&page("order:payed")).differences(),
        linked(
            "Spelling",
            "server/io.ts:8 Sends /#order:paid",
            "web/Order.tsx:4 Receives /#order:payed"
        )
    );
    // `player.on("ended")` may be a socket for all the code shows. It is no fault.
    assert_eq!(of(&page("order:paid")).differences(), Vec::<String>::new());
}

#[test]
fn the_same_words_on_something_else_are_no_ends() {
    let page = page("order:join", "order:paid");
    let other = "import { EventEmitter } from \"node:events\";\n\
                 import { createClient } from \"redis\";\n\
                 import { useRef } from \"react\";\n\
                 import { socket } from \"./socket\";\n\
                 export const bus = new EventEmitter();\n\
                 bus.emit(\"stock\");\n\
                 const redis = createClient();\n\
                 redis.on(\"ready\", go);\n\
                 process.on(\"SIGTERM\", stop);\n\
                 class Own extends EventEmitter { go() { this.emit(\"went\"); } }\n\
                 export function Map() {\n\
                 \x20 const socketRef = useRef(null);\n\
                 \x20 const mapRef = useRef(null);\n\
                 \x20 socketRef.current = socket;\n\
                 \x20 mapRef.current.on(\"click\", go);\n\
                 }\n";
    let seen = repo(&[
        ("server/io.ts", SERVER),
        SOCKET,
        ("web/Order.tsx", &page),
        ("web/other.ts", other),
    ]);
    assert_eq!(seen.differences(), Vec::<String>::new());
    let from_other: Vec<String> = seen
        .ends("")
        .into_iter()
        .filter(|end| end.starts_with("web/other.ts"))
        .collect();
    // It may be a socket for all the code shows, on either side.
    assert!(
        from_other
            .iter()
            .all(|e| e.contains("click") && e.ends_with('?')),
        "{from_other:?}"
    );
}

#[test]
fn what_is_not_read_hides_the_other_end() {
    let lonely = "import { socket } from \"./socket\";\nsocket.emit(\"lonely\");\nsocket.on(\"alone\", show);\n";
    let page = page("order:join", "order:paid");
    let with = |extra: (&str, &str)| {
        repo(&[
            ("server/io.ts", SERVER),
            SOCKET,
            ("web/Order.tsx", &page),
            ("web/lonely.ts", lonely),
            extra,
        ])
    };
    assert_eq!(with(("a.md", "socketio")).differences().len(), 2);
    let python = "@sio.on(\"lonely\")\ndef a(sid):\n    sio.emit(\"alone\")\n";
    let seen = with(("api/main.py", python));
    seen.is_not_compared("web/lonely.ts:2 Sends", "api/main.py:1");
    seen.is_not_compared("web/lonely.ts:3 Receives", "api/main.py:3");
    let handed = "import { io } from \"./io\";\nimport { wire } from \"some-plugin\";\nwire(io);\n";
    let seen = with(("server/plugin.ts", handed));
    seen.is_not_compared("web/lonely.ts:2 Sends", "server/plugin.ts:3");
    // An adapter of the library itself sends and receives nothing of its own.
    let adapter = "import { io } from \"./io\";\nimport { instrument } from \"@socket.io/admin-ui\";\ninstrument(io, {});\n";
    assert_eq!(with(("server/plugin.ts", adapter)).differences().len(), 2);
}

#[test]
fn an_app_without_a_server_is_not_compared() {
    let page = page("order:join", "order:paid");
    repo(&[SOCKET, ("web/Order.tsx", &page)])
        .is_not_compared("web/Order.tsx:6 Receives", "no other side");
}

#[test]
fn an_unknown_namespace_counts_as_the_one_that_has_the_name() {
    let app = "import { io } from \"socket.io-client\";\nconst socket = io(address());\nsocket.emit(\"order:jion\", 7);\nsocket.on(\"order:paid\", show);\n";
    let seen = repo(&[("server/io.ts", SERVER), ("web/a.ts", app)]);
    assert_eq!(
        seen.differences(),
        linked(
            "Spelling",
            "web/a.ts:3 Sends /#order:jion",
            "server/io.ts:4 Receives /#order:join"
        )
    );
    let several =
        format!("{SERVER}io.of(\"/admin\").on(\"connection\", (s) => s.on(\"disconnect\", go));\n");
    let app = app.replace("order:jion", "order:join");
    repo(&[("server/io.ts", &several), ("web/a.ts", &app)]).is_right();
    let app = app.replace("order:join", "order:jion");
    let seen = repo(&[("server/io.ts", &several), ("web/a.ts", &app)]);
    assert_eq!(seen.differences().len(), 2);
}

const SMALL_SERVER: &str = "import { Server } from \"socket.io\";\nconst io = new Server(http);\nio.on(\"connection\", (socket) => {\n  socket.on(\"order:join\", join);\n  socket.emit(\"order:paid\", 1);\n});\n";
const SMALL_APP: &str = "import { io } from \"socket.io-client\";\nconst s = io();\ns.emit(\"order:join\");\ns.on(\"order:paid\", go);\n";

/// Both libraries call their methods `on` and `emit`, and so does a class around one of them.
#[test]
fn a_class_around_the_socket_takes_its_names_only_from_its_own_callers() {
    let class = "import { io } from \"socket.io-client\";\nclass Live {\n  private socket = null;\n  connect() {\n    this.socket = io(URL);\n  }\n  emit(event: string, data: unknown) {\n    this.socket?.emit(event, data);\n  }\n  on(event: string, run: () => void) {\n    this.socket?.on(event, run);\n  }\n}\nexport const live = new Live();\n";
    let page = |name: &str| {
        format!("import {{ live }} from \"./live\";\nlive.connect();\nlive.emit(\"order:join\", 1);\nlive.on(\"{name}\", go);\n")
    };
    let with = |name: &str| {
        let page = page(name);
        repo(&[
            ("server/io.ts", SMALL_SERVER),
            ("web/live.ts", class),
            ("web/a.ts", &page),
        ])
        .differences()
    };
    assert_eq!(with("order:paid"), Vec::<String>::new());
    assert_eq!(
        with("order:payed"),
        linked(
            "Spelling",
            "server/io.ts:5 Sends /#order:paid",
            "web/a.ts:4 Receives /#order:payed"
        )
    );
}

#[test]
fn an_app_may_use_a_name_of_the_library() {
    let server = SMALL_SERVER.replace("order:join", "ping");
    let app = SMALL_APP.replace("order:join", "ping");
    repo(&[("server/io.ts", &server), ("web/a.ts", &app)]).is_right();
    // Nobody but the library listens to anything.
    let app = "import { io } from \"socket.io-client\";\nconst s = io();\ns.on(\"connect\", go);\n";
    repo(&[("server/io.ts", SMALL_SERVER), ("web/a.ts", app)])
        .is_not_compared("server/io.ts:5 Sends", "no other side");
}

#[test]
fn another_process_may_send_through_the_store_of_the_server() {
    let job = "import { Emitter } from \"@socket.io/redis-emitter\";\nconst e = new Emitter(redis);\ne.to(\"r\").emit(\"order:late\", 1);\n";
    let app = |name: &str| format!("{SMALL_APP}s.on(\"{name}\", go);\n");
    let with = |name: &str| {
        let app = app(name);
        repo(&[
            ("server/io.ts", SMALL_SERVER),
            ("jobs/a.ts", job),
            ("web/a.ts", &app),
        ])
    };
    with("order:late").is_right();
    assert_eq!(
        with("order:lat").differences(),
        linked(
            "Spelling",
            "jobs/a.ts:3 Sends /#order:late",
            "web/a.ts:5 Receives /#order:lat"
        )
    );
}

#[test]
fn a_python_file_that_only_imports_its_server_hides_both_sides() {
    let app = format!("{SMALL_APP}s.emit(\"chat\");\ns.on(\"said\", go);\n");
    let python =
        "from .server import sio\n\n@sio.on(\"chat\")\nasync def chat(sid):\n    await sio.emit(\"said\")\n";
    let files = [("server/io.ts", SMALL_SERVER), ("web/a.ts", app.as_str())];
    assert_eq!(repo(&files).differences().len(), 2);
    let seen = repo(&[files[0], files[1], ("api/chat.py", python)]);
    seen.is_not_compared("web/a.ts:5 Sends", "api/chat.py:3");
    seen.is_not_compared("web/a.ts:6 Receives", "api/chat.py:5");
}

#[test]
fn a_socket_from_our_own_package_in_another_repository_still_counts() {
    let app = "import { socket } from \"@acme/live\";\nsocket.emit(\"order:late\");\n";
    let server = format!("{SMALL_SERVER}io.on(\"connection\", (s) => s.on(\"order:late\", go));\n");
    let package = "{ \"name\": \"@acme/live\" }";
    let shop = [("server/io.ts", server.as_str()), ("web/a.ts", SMALL_APP)];
    assert_eq!(repos(&[("acme/shop", &shop)]).differences().len(), 1);
    let live = [("package.json", package)];
    let admin = [("web/b.ts", app)];
    let seen = repos(&[
        ("acme/shop", &shop),
        ("acme/live", &live),
        ("acme/admin", &admin),
    ]);
    assert_eq!(seen.differences(), Vec::<String>::new());
    assert!(seen
        .ends("app to server")
        .contains(&"web/b.ts:2 Sends /#order:late".to_string()));
}

/// Its name begins like that of the library, and it isn't the library.
#[test]
fn a_package_that_gets_the_connection_may_listen_to_everything() {
    let server = format!("{SMALL_SERVER}io.emit(\"order:late\");\n");
    let socket = "import { io } from \"socket.io-client\";\nexport const s = io();\ns.emit(\"order:join\");\ns.on(\"order:paid\", go);\n";
    let files = [("server/io.ts", server.as_str()), ("web/a.ts", socket)];
    assert_eq!(repo(&files).differences().len(), 1);
    for text in [
        "import { useSocketEvent } from \"socket.io-react-hook\";\nimport { s } from \"./a\";\nexport const useAll = () => useSocketEvent(s, NAME);\n",
        "import { IoProvider } from \"socket.io-react-hook\";\nexport const A = () => <IoProvider><B /></IoProvider>;\n",
        "import { Server } from \"socket.io\";\nclass Hub extends Server {}\n",
    ] {
        repo(&[files[0], files[1], ("web/b.tsx", text)])
            .is_not_compared("server/io.ts:7 Sends /#order:late", "web/b.tsx");
    }
    let adapter = "import { createAdapter } from \"@socket.io/redis-adapter\";\nimport { s } from \"./a\";\nexport const a = createAdapter(x, y);\n";
    let seen = repo(&[files[0], files[1], ("web/b.tsx", adapter)]);
    assert_eq!(seen.differences().len(), 1);
}

/// Up to version 2 the connection itself told of `reconnect` and `ping`. Since version 3 it
/// doesn't, so a listener for them waits for nothing.
#[test]
fn what_the_library_sends_itself_depends_on_its_version() {
    let app = format!("{SMALL_APP}s.on(\"reconnect\", go);\ns.on(\"ping\", go);\n");
    let with = |package: Option<&str>| {
        let mut files = vec![("server/io.ts", SMALL_SERVER), ("web/a.ts", app.as_str())];
        files.extend(package.map(|text| ("web/package.json", text)));
        repo(&files)
    };
    for version in ["^4.8.4", "~3.0.0", ">=4", "4"] {
        let package = format!("{{\"dependencies\":{{\"socket.io-client\":\"{version}\"}}}}");
        assert_eq!(
            with(Some(&package)).differences(),
            [
                "NobodySends: web/a.ts:5 Receives /#reconnect",
                "NobodySends: web/a.ts:6 Receives /#ping"
            ],
            "{version}"
        );
    }
    let old = with(Some("{\"dependencies\":{\"socket.io-client\":\"^2.5.0\"}}"));
    old.is_right();
    for package in [
        None,
        Some("{\"dependencies\":{\"socket.io-client\":\"latest\"}}"),
    ] {
        let seen = with(package);
        seen.is_not_compared("web/a.ts:5 Receives /#reconnect", "version 2");
        seen.is_not_compared("web/a.ts:6 Receives /#ping", "version 2");
    }
}

/// `socket.io` is what holds the connection. `this.io` may be the server itself.
#[test]
fn only_the_events_of_the_library_are_taken_from_what_holds_the_connection() {
    let app = format!("{SMALL_APP}s.io.on(\"reconnect\", go);\n");
    repo(&[("server/io.ts", SMALL_SERVER), ("web/a.ts", &app)]).is_right();
    let app = format!("{SMALL_APP}s.on(\"order:late\", go);\n");
    let class = "export class Bill {\n  constructor(io) { this.io = io; }\n  late() { this.io.emit(\"order:late\"); }\n}\n";
    let files = [("server/io.ts", SMALL_SERVER), ("web/a.ts", &app[..])];
    assert_eq!(repo(&files).differences().len(), 1);
    let seen = repo(&[files[0], files[1], ("server/bill.ts", class)]);
    assert_eq!(seen.differences(), Vec::<String>::new());
}

/// The library calls `connection` on any server, also one that a function gets.
#[test]
fn the_connection_of_a_server_that_is_handed_in_is_no_message() {
    let sockets = "export function setUp(io) {\n  io.on(\"connection\", (socket) => { socket.on(\"order:join\", join); });\n  io.emit(\"order:paid\", 1);\n}\n";
    let index = "import { Server } from \"socket.io\";\nimport { setUp } from \"./sockets\";\nsetUp(new Server(http));\n";
    repo(&[
        ("server/sockets.ts", sockets),
        ("server/index.ts", index),
        ("web/a.ts", SMALL_APP),
    ])
    .is_right();
}
