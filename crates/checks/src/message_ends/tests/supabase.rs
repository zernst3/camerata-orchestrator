//! Supabase Realtime: broadcast on a channel.

use super::{linked, repo};

const CLIENT: (&str, &str) = (
    "lib/supabase.ts",
    "import { createClient } from \"@supabase/supabase-js\";\n\
     export const supabase = createClient(process.env.URL!, process.env.KEY!);\n",
);

/// The kitchen screen of a made-up restaurant.
fn screen(channel: &str, event: &str) -> String {
    format!(
        "import {{ useEffect }} from \"react\";\n\
         import {{ supabase }} from \"../lib/supabase\";\n\
         export function Kitchen({{ show }}) {{\n\
         \x20 useEffect(() => {{\n\
         \x20   const channel = supabase\n\
         \x20     .channel(\"{channel}\")\n\
         \x20     .on(\"broadcast\", {{ event: \"{event}\" }}, ({{ payload }}) => show(payload.id))\n\
         \x20     .subscribe();\n\
         \x20   return () => {{ supabase.removeChannel(channel); }};\n\
         \x20 }}, []);\n\
         }}\n"
    )
}

const SENDER: &str = "import { supabase } from \"../lib/supabase\";\n\
     export async function ready(id: string) {\n\
     \x20 const channel = supabase.channel(\"kitchen\");\n\
     \x20 await channel.send({ type: \"broadcast\", event: \"meal_ready\", payload: { id } });\n\
     }\n";

#[test]
fn a_renamed_event_is_found_and_the_twin_is_silent() {
    let files = |event: &str| screen("kitchen", event);
    let wrong = files("meal_redy");
    let seen = repo(&[
        CLIENT,
        ("app/ready.ts", SENDER),
        ("app/Kitchen.tsx", &wrong),
    ]);
    assert_eq!(
        seen.differences(),
        linked(
            "Spelling",
            "app/ready.ts:4 Sends kitchen#meal_ready",
            "app/Kitchen.tsx:7 Receives kitchen#meal_redy"
        )
    );
    let right = files("meal_ready");
    repo(&[
        CLIENT,
        ("app/ready.ts", SENDER),
        ("app/Kitchen.tsx", &right),
    ])
    .is_right();
}

#[test]
fn an_event_that_nobody_listens_to_is_found_beside_one_that_has_a_listener() {
    let more = format!(
        "{SENDER}export const gone = () =>\n\
         \x20 supabase.channel(\"kitchen\").send({{ type: \"broadcast\", event: \"sold_out\", payload: {{}} }});\n"
    );
    let screen = screen("kitchen", "meal_ready");
    let seen = repo(&[
        CLIENT,
        ("app/ready.ts", &more),
        ("app/Kitchen.tsx", &screen),
    ]);
    assert_eq!(
        seen.differences(),
        ["NobodyReceives: app/ready.ts:7 Sends kitchen#sold_out"]
    );
}

#[test]
fn a_channel_with_another_name_is_found() {
    let screen = screen("kitchens", "meal_ready");
    let seen = repo(&[
        CLIENT,
        ("app/ready.ts", SENDER),
        ("app/Kitchen.tsx", &screen),
    ]);
    assert_eq!(
        seen.differences(),
        linked(
            "Spelling",
            "app/ready.ts:4 Sends kitchen#meal_ready",
            "app/Kitchen.tsx:7 Receives kitchens#meal_ready"
        )
    );
}

/// Every way to write it correctly.
#[test]
fn correct_code_is_silent_however_it_is_written() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        (
            "names from constants",
            &[
                ("app/names.ts", "export const EVENTS = { ready: \"meal_ready\" } as const;\nexport const ROOM = \"kitchen\";\n"),
                ("app/a.ts", "import { EVENTS, ROOM } from \"./names\";\nimport { supabase } from \"../lib/supabase\";\nsupabase.channel(ROOM).send({ type: \"broadcast\", event: EVENTS.ready, payload: {} });\n"),
                ("app/b.ts", "import * as names from \"./names\";\nimport { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").on(\"broadcast\", { event: names.EVENTS.ready }, show).subscribe();\n"),
            ],
        ),
        (
            "a listener for every event",
            &[
                ("app/a.ts", SENDER),
                ("app/b.ts", "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").on(\"broadcast\", { event: \"*\" }, show).subscribe();\n"),
            ],
        ),
        (
            "the case of an event doesn't matter to the library",
            &[
                ("app/a.ts", SENDER),
                ("app/b.ts", "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").on(\"broadcast\", { event: \"MEAL_READY\" }, show).subscribe();\n"),
            ],
        ),
        (
            "a channel for each room, and httpSend",
            &[
                ("app/a.ts", "import { supabase } from \"../lib/supabase\";\nexport const tell = (roomId) => supabase.channel(`room:${roomId}`).httpSend(\"typing\", {});\ntell(current());\n"),
                ("app/b.ts", "import { supabase } from \"../lib/supabase\";\nexport function listen(id) {\n  supabase.channel(`room:${id}`).on(\"broadcast\", { event: \"typing\" }, show).subscribe();\n}\nlisten(params.id);\n"),
            ],
        ),
        (
            "a channel kept in a ref, beside another one",
            &[
                ("app/Chat.tsx", "import { useEffect, useRef } from \"react\";\nimport { supabase } from \"../lib/supabase\";\nexport function Chat() {\n  const channelRef = useRef(null);\n  useEffect(() => {\n    const channel = supabase.channel(\"chat\");\n    channelRef.current = channel;\n    channel.on(\"broadcast\", { event: \"typing\" }, show).subscribe();\n  }, []);\n  const type = () => channelRef.current?.send({ type: \"broadcast\", event: \"typing\", payload: {} });\n  return <input onChange={type} />;\n}\n"),
                ("app/Map.tsx", "import { useEffect, useRef } from \"react\";\nimport { supabase } from \"../lib/supabase\";\nexport function Map() {\n  const channelRef = useRef(null);\n  useEffect(() => {\n    channelRef.current = supabase.channel(\"map\").on(\"broadcast\", { event: \"cursor\" }, show).subscribe();\n  }, []);\n  const move = () => channelRef.current?.send({ type: \"broadcast\", event: \"cursor\", payload: {} });\n  return <div onMouseMove={move} />;\n}\n"),
            ],
        ),
        (
            "a helper that takes the name",
            &[
                ("lib/tell.ts", "import { supabase } from \"./supabase\";\nexport async function tell(room: string, event: string, payload: unknown) {\n  await supabase.channel(room).send({ type: \"broadcast\", event, payload });\n}\n"),
                ("lib/listen.ts", "import { useEffect } from \"react\";\nimport { supabase } from \"./supabase\";\nexport function useBroadcast(room, event, handler) {\n  useEffect(() => {\n    const channel = supabase.channel(room).on(\"broadcast\", { event }, handler).subscribe();\n    return () => supabase.removeChannel(channel);\n  }, [room]);\n}\n"),
                ("app/a.ts", "import { tell } from \"../lib/tell\";\ntell(\"kitchen\", \"meal_ready\", {});\n"),
                ("app/b.tsx", "import { useBroadcast } from \"../lib/listen\";\nexport function Kitchen() {\n  useBroadcast(\"kitchen\", \"meal_ready\", (m) => show(m));\n  return null;\n}\n"),
            ],
        ),
        (
            "a client that a function of the repository makes",
            &[
                ("lib/server.ts", "import { createServerClient } from \"@supabase/ssr\";\nexport async function createClient() {\n  return createServerClient(url, key, {});\n}\n"),
                ("app/a.ts", "import { createClient } from \"../lib/server\";\nexport async function POST() {\n  const supabase = await createClient();\n  await supabase.channel(\"kitchen\").send({ type: \"broadcast\", event: \"meal_ready\", payload: {} });\n}\n"),
                ("app/b.ts", "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").on(\"broadcast\", { event: \"meal_ready\" }, show).subscribe();\n"),
            ],
        ),
    ];
    for (what, files) in cases {
        println!("{what}");
        let mut all = vec![CLIENT];
        all.extend_from_slice(files);
        repo(&all).is_right();
    }
}

#[test]
fn a_helper_shows_the_fault_at_the_place_that_writes_the_name() {
    let seen = repo(&[
        CLIENT,
        ("lib/tell.ts", "import { supabase } from \"./supabase\";\nexport async function tell(event: string, payload: unknown) {\n  await supabase.channel(\"kitchen\").send({ type: \"broadcast\", event, payload });\n}\n"),
        ("app/a.ts", "import { tell } from \"../lib/tell\";\ntell(\"meal_ready\", {});\ntell(\"sold_out\", {});\n"),
        ("app/b.ts", "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").on(\"broadcast\", { event: \"meal_ready\" }, show).subscribe();\n"),
    ]);
    assert_eq!(
        seen.differences(),
        ["NobodyReceives: app/a.ts:3 Sends kitchen#sold_out"]
    );
}

#[test]
fn changes_of_the_database_are_not_compared() {
    let seen = repo(&[
        CLIENT,
        ("app/a.ts", "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"any\").on(\"postgres_changes\", { event: \"INSERT\", schema: \"public\", table: \"orders\" }, show).subscribe();\n"),
    ]);
    seen.is_not_compared("app/a.ts:2 Receives", "the database sends them");
}

#[test]
fn presence_and_the_events_of_other_libraries_are_no_ends() {
    let seen = repo(&[
        CLIENT,
        ("app/a.ts", "import { supabase } from \"../lib/supabase\";\nimport Pusher from \"pusher-js\";\nsupabase.channel(\"room\").on(\"presence\", { event: \"sync\" }, show).subscribe();\nconst other = new Pusher(\"key\");\nother.channel(\"room\").on(\"broadcast\", { event: \"x\" }, show);\nemail.send({ to: \"a\", event: \"y\" });\n"),
    ]);
    assert_eq!(seen.ends(""), Vec::<String>::new());
}

#[test]
fn what_is_not_read_hides_the_other_end() {
    let listener = screen("kitchen", "meal_ready");
    let lonely = screen("kitchen", "sold_out");
    let base = [
        CLIENT,
        ("app/ready.ts", SENDER),
        ("app/Kitchen.tsx", &listener[..]),
    ];
    let with = |extra: &[(&str, &str)]| {
        let mut all = base.to_vec();
        all.extend_from_slice(extra);
        repo(&all)
    };
    // The database may send it.
    with(&[
        ("app/Sold.tsx", &lonely),
        ("supabase/migrations/1_sold.sql", "create function sold() returns trigger as $$\nbegin\n  perform realtime.send(to_jsonb(new), 'sold_out', 'kitchen', true);\n  return new;\nend $$ language plpgsql;\n"),
    ])
    .is_not_compared("app/Sold.tsx:7 Receives", "supabase/migrations/1_sold.sql:3");
    // A component that isn't read may listen to it.
    let gone = "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").send({ type: \"broadcast\", event: \"sold_out\", payload: {} });\n";
    with(&[
        ("app/gone.ts", gone),
        ("app/Sold.vue", "<script setup>\nsupabase.channel('kitchen').on('broadcast', { event: 'sold_out' }, show)\n</script>\n"),
    ])
    .is_not_compared("app/gone.ts:2 Sends", "app/Sold.vue:2");
    // One that says nothing of it hides nothing.
    let seen = with(&[
        ("app/gone.ts", gone),
        ("app/Other.vue", "<template>Hello</template>\n"),
    ]);
    assert_eq!(
        seen.differences(),
        ["NobodyReceives: app/gone.ts:2 Sends kitchen#sold_out"]
    );
}

/// One topic for each record: the fixed part of its name says whether another text may send on it.
#[test]
fn a_sender_that_is_not_read_hides_a_channel_for_each_record() {
    let listener = |channel: &str| {
        format!("import {{ supabase }} from \"../lib/supabase\";\nexport const listen = (id, reload) =>\n  supabase.channel(`{channel}`).on(\"broadcast\", {{ event: \"INSERT\" }}, reload).subscribe();\n")
    };
    // Another message has both its ends in the code.
    let kitchen = screen("kitchen", "meal_ready");
    let with = |extra: &[(&str, &str)]| {
        let base = [
            CLIENT,
            ("app/ready.ts", SENDER),
            ("app/Kitchen.tsx", &kitchen[..]),
        ];
        repo(&[&base, extra].concat())
    };
    let sql = |topic: &str| {
        format!("create function tell() returns trigger as $$\nbegin\n  perform realtime.broadcast_changes({topic}, tg_op, tg_op, tg_table_name, tg_table_schema, new, old);\n  return new;\nend $$ language plpgsql;\n")
    };
    let python = |topic: &str| {
        format!("import httpx\ndef tell(id, kind):\n    body = {{\"messages\": [{{\"topic\": {topic}, \"event\": kind, \"payload\": {{}}}}]}}\n    httpx.post(URL, json=body)\n")
    };
    for (channel, path, text) in [
        (
            "topic:${id}",
            "supabase/migrations/1.sql",
            sql("'topic:' || new.id"),
        ),
        (
            "room${id}",
            "supabase/migrations/1.sql",
            sql("'room' || new.id"),
        ),
        (
            "${id}:orders",
            "supabase/migrations/1.sql",
            sql("new.id || ':orders'"),
        ),
        ("topic:${id}", "tell.py", python("f\"topic:{id}\"")),
        ("topic:${id}", "tell.py", python("\"topic:\" + id")),
    ] {
        let app = listener(channel);
        with(&[("app/list.ts", &app), (path, &text)])
            .is_not_compared("app/list.ts:3 Receives", &format!("{path}:3"));
    }
    // Another channel hides nothing.
    for (channel, path, text) in [
        (
            "topic:${id}",
            "supabase/migrations/1.sql",
            sql("'orders:' || new.id"),
        ),
        ("room${id}", "supabase/migrations/1.sql", sql("'rooms'")),
        ("topic:${id}", "tell.py", python("\"subtopic:\" + id")),
    ] {
        let app = listener(channel);
        let seen = with(&[("app/list.ts", &app), (path, &text)]);
        assert_eq!(seen.differences().len(), 1, "{text}");
    }
}

#[test]
fn names_that_are_built_at_run_time_are_not_compared() {
    let listener = screen("kitchen", "meal_ready");
    let seen = repo(&[
        CLIENT,
        ("app/a.ts", "import { supabase } from \"../lib/supabase\";\nconst channel = supabase.channel(\"kitchen\");\nexport function tell(kind) {\n  channel.send({ type: \"broadcast\", event: `meal_${kind}`, payload: {} });\n}\n"),
        ("app/Kitchen.tsx", &listener),
    ]);
    seen.is_not_compared("app/a.ts:4 Sends kitchen#meal_{}", "at run time");
    seen.is_not_compared("app/Kitchen.tsx:7 Receives", "app/a.ts:4");
}

#[test]
fn a_test_that_sends_is_no_sender() {
    let listener = screen("kitchen", "sold_out");
    let both = screen("kitchen", "meal_ready");
    let seen = repo(&[
        CLIENT,
        ("app/ready.ts", SENDER),
        ("app/Kitchen.tsx", &both),
        ("app/Sold.tsx", &listener),
        ("app/sold.test.ts", "import { supabase } from \"../lib/supabase\";\nsupabase.channel(\"kitchen\").send({ type: \"broadcast\", event: \"sold_out\", payload: {} });\n"),
    ]);
    assert_eq!(
        seen.differences(),
        ["NobodySends: app/Sold.tsx:7 Receives kitchen#sold_out"]
    );
}

#[test]
fn a_file_that_was_not_given_hides_everything() {
    let files = [(
        "a.ts".to_string(),
        "import { supabase } from \"@supabase/supabase-js\";\nsupabase.channel(\"k\").send({ type: \"broadcast\", event: \"x\", payload: {} });\nsupabase.channel(\"k\").on(\"broadcast\", { event: \"other\" }, show);\n".to_string(),
    )];
    let not_given = [("big.ts".to_string(), "the file is too large".to_string())];
    let source = |not_given| super::Source {
        spec: "acme/shop",
        files: &files,
        not_given,
    };
    let found = super::super::compare(&super::read(&[source(&[])]));
    assert_eq!(found.differences.len(), 2);
    let found = super::super::compare(&super::read(&[source(&not_given)]));
    assert_eq!(found.differences.len(), 0);
}

#[test]
fn a_sender_in_another_language_hides_what_nothing_else_sends() {
    let app = "import { createClient } from \"@supabase/supabase-js\";\nconst db = createClient(a, b);\nconst c = db.channel(\"kitchen\");\nc.on(\"broadcast\", { event: \"meal_ready\" }, go).on(\"broadcast\", { event: \"late\" }, go);\nc.send({ type: \"broadcast\", event: \"meal_ready\", payload: 1 });\n";
    assert_eq!(
        repo(&[("app/a.ts", app)]).differences(),
        ["NobodySends: app/a.ts:4 Receives kitchen#late"]
    );
    let dart = "final c = supabase.channel('kitchen');\nc.sendBroadcastMessage(event: 'late', payload: {});\n";
    repo(&[("app/a.ts", app), ("mobile/lib/a.dart", dart)])
        .is_not_compared("app/a.ts:4 Receives kitchen#late", "mobile/lib/a.dart");
}

#[test]
fn a_function_at_the_edge_loads_the_library_from_an_address() {
    let app = "import { createClient } from \"@supabase/supabase-js\";\ncreateClient(a, b).channel(\"kitchen\").on(\"broadcast\", { event: \"meal_ready\" }, go);\n";
    for from in [
        "https://esm.sh/@supabase/supabase-js@2",
        "npm:@supabase/supabase-js@2",
        "jsr:@supabase/supabase-js@2",
        "https://deno.land/x/supabase@1.0.0/mod.ts",
    ] {
        let edge = |name: &str| {
            format!("import {{ createClient }} from \"{from}\";\nconst c = createClient(a, b).channel(\"kitchen\");\nawait c.send({{ type: \"broadcast\", event: \"{name}\", payload: 1 }});\n")
        };
        let with = |name: &str| {
            let edge = edge(name);
            repo(&[("app/b.ts", app), ("supabase/functions/x/index.ts", &edge)])
        };
        with("meal_ready").is_right();
        assert_eq!(with("meal_raedy").differences().len(), 2, "{from}");
    }
}

/// The name of a channel and what is sent on it come from the same caller.
#[test]
fn a_helper_that_makes_channels_keeps_each_with_its_own_events() {
    let helper = "import { createClient } from \"@supabase/supabase-js\";\nconst db = createClient(a, b);\nexport const room = (name) => db.channel(name);\n";
    let app = |event: &str| {
        format!("import {{ room }} from \"./room\";\nroom(\"kitchen\").on(\"broadcast\", {{ event: \"ready\" }}, go);\nroom(\"hall\").on(\"broadcast\", {{ event: \"seated\" }}, go);\nroom(\"kitchen\").send({{ type: \"broadcast\", event: \"ready\", payload: 1 }});\nroom(\"hall\").send({{ type: \"broadcast\", event: \"{event}\", payload: 1 }});\n")
    };
    let with = |event: &str| repo(&[("app/room.ts", helper), ("app/a.ts", &app(event))]);
    with("seated").is_right();
    assert_eq!(
        with("ready").differences(),
        [
            "NobodyReceives: app/a.ts:5 Sends hall#ready",
            "NobodySends: app/a.ts:3 Receives hall#seated"
        ]
    );
    // A class keeps the channel, and nothing here says which object is which.
    let class = "import { createClient } from \"@supabase/supabase-js\";\nconst db = createClient(a, b);\nexport class Room {\n  constructor(name) { this.line = db.channel(name); }\n  listen(event, run) { this.line.on(\"broadcast\", { event }, run); }\n  tell(event) { this.line.send({ type: \"broadcast\", event, payload: 1 }); }\n}\n";
    let app = "import { Room } from \"./room\";\nconst kitchen = new Room(\"kitchen\");\nconst hall = new Room(\"hall\");\nkitchen.listen(\"ready\", go);\nhall.listen(\"seated\", go);\nkitchen.tell(\"ready\");\nhall.tell(\"seated\");\n";
    assert_eq!(
        repo(&[("app/room.ts", class), ("app/a.ts", app)]).differences(),
        Vec::<String>::new()
    );
}

/// Both ends of a room, with `sent` and `received` for the event.
fn room(sent: &str, received: &str) -> String {
    format!("import {{ supabase }} from \"../lib/supabase\";\nexport const listen = (id, show) => supabase.channel(`room:${{id}}`).on(\"broadcast\", {{ event: \"{received}\" }}, show).subscribe();\nexport const tell = (id) => supabase.channel(`room:${{id}}`).send({{ type: \"broadcast\", event: \"{sent}\", payload: {{}} }});\n")
}

/// The start of a channel stands in many texts that can neither send nor receive.
const NO_SENDERS: [(&str, &str); 12] = [
    ("app/a.ts", "export const read = (id) => redis.get(`room:${id}`);\n"),
    ("app/a.ts", "localStorage.setItem(`room:${id}`, text);\n"),
    ("app/a.tsx", "export const A = ({ id }) => <div id={`room:${id}`} />;\n"),
    ("app/a.ts", "useQuery({ queryKey: [`room:${id}`], queryFn: load });\n"),
    ("supabase/migrations/1.sql", "create policy \"r\" on realtime.messages for select using (realtime.topic() like 'room:%');\n"),
    ("supabase/migrations/1.sql", "create policy \"r\" on realtime.messages for select using (realtime.topic() like 'room:%' and extension = 'broadcast');\n"),
    ("supabase/seed.sql", "insert into things values ('room:1');\n"),
    ("deploy/a.yml", "name: \"room:1\"\n"),
    ("jobs/a.py", "cache.get(f\"room:{id}\")\n"),
    ("web/a.html", "<div class=\"a\" id=\"room:1\"></div>\n"),
    ("web/b.html", "<live-room id=\"room:1\"></live-room>\n"),
    ("web/d.html", "<p data-id=\"room:1\"></p>\n"),
];

#[test]
fn a_text_that_cannot_send_hides_no_fault_on_a_channel_for_each_record() {
    let with = |app: &str, extra: &[(&str, &str)]| {
        repo(&[&[CLIENT, ("app/room.ts", app)], extra].concat())
    };
    let sent = |name: &str| format!("app/room.ts:3 Sends room:{{}}#{name}");
    let received = "app/room.ts:2 Receives room:{}#moved";
    let alike = linked("Spelling", &sent("move"), received);
    let (one, other) = (room("move", "moved"), room("position_changed", "moved"));
    for text in NO_SENDERS {
        let seen = with(&one, &[text]);
        assert_eq!(seen.differences(), alike, "{text:?}");
        assert!(seen.found.differences.iter().all(|d| d.is_held()));
        let expected = [
            format!("NobodyReceives: {}", sent("position_changed")),
            format!("NobodySends: {received}"),
        ];
        let seen = with(&other, &[text]);
        assert_eq!(seen.differences(), expected, "{text:?}");
        // What can't send at all leaves it firm. The others only look like it.
        let is_firm = text.1.contains("<div") || text.1.starts_with("create policy");
        let held = seen.found.differences.iter().filter(|d| d.is_held());
        assert_eq!(held.count(), if is_firm { 0 } else { 2 }, "{text:?}");
        with(&room("moved", "moved"), &[text]).is_right();
    }
}

#[test]
fn what_may_send_hides_two_names_and_leaves_two_spellings_to_a_person() {
    let (one, other) = (room("move", "moved"), room("position_changed", "moved"));
    for (path, text) in [
        ("supabase/migrations/1.sql", "create function tell() returns trigger as $$\nbegin\n  perform realtime.broadcast_changes('room:' || new.id, tg_op, tg_op, tg_table_name, tg_table_schema, new, old);\n  return new;\nend $$ language plpgsql;\n"),
        ("supabase/migrations/1.sql", "select realtime.send(jsonb_build_object('a', 1), kind, 'room:' || id, true) from things;\n"),
        ("supabase/migrations/1.sql", "insert into realtime.messages (topic, extension, event, payload) values ('room:1', 'broadcast', kind, '{}');\n"),
        ("tell.py", "body = {\"messages\": [{\"topic\": f\"room:{id}\", \"event\": kind, \"payload\": {}}]}\nhttpx.post(URL, json=body)\n"),
        ("web/c.html", "<p>\n<script>const id=\"room:1\"; go(id);</script>\n"),
        ("app/Live.kt", "supabase.channel(\"room:$id\").broadcast(kind, message)\n"),
        ("app/live.ts", "import { useRoom } from \"some-package\";\nuseRoom(`room:${id}`, show);\n"),
        ("app/live.tsx", "import { Room } from \"some-package\";\nexport const A = ({ id }) => <Room channel={`room:${id}`} />;\n"),
    ] {
        let with = |app: &str| repo(&[CLIENT, ("app/room.ts", app), (path, text)]);
        with(&other).is_not_compared("app/room.ts:2 Receives", path);
        let seen = with(&one);
        assert_eq!(seen.differences().len(), 2, "{path}");
        assert!(seen.found.differences.iter().all(|d| d.is_held()), "{path}");
    }
}

/// The third review: texts that were passed over and send after all. Nothing says so for sure, so a
/// person decides, with the place in front of them.
#[test]
fn a_text_that_was_passed_over_leaves_the_difference_to_a_person() {
    let listens = "import { supabase } from \"../lib/supabase\";\nexport const listen = (id, show) => supabase.channel(`room:${id}`).on(\"broadcast\", { event: \"created\" }, show).subscribe();\nexport const tell = (id) => supabase.channel(`hall:${id}`).send({ type: \"broadcast\", event: \"closed\", payload: {} });\nexport const hear = (id, show) => supabase.channel(`hall:${id}`).on(\"broadcast\", { event: \"closed\" }, show).subscribe();\n";
    for (path, text, line) in [
        ("app/a.ts", "import { rooms } from \"some-package\";\nexport const tell = (id, event, payload) => rooms.get(`room:${id}`).send({ type: \"broadcast\", event, payload });\n", 2),
        ("app/a.ts", "import { subs } from \"some-package\";\nsubs.set(`room:${id}`, handler);\n", 2),
        ("supabase/migrations/1.sql", "insert into jobs (topic, ev) values ('room:1', 'x');\ncreate function run() returns void as $$\n  select realtime.send('{}'::jsonb, j.ev, j.topic, true) from jobs j;\n$$ language sql;\n", 1),
        ("jobs/tell.py", "from some_package import publish\n\ndef tell(id, ev):\n    publish(f\"room:{id}\", ev, {})\n", 4),
        ("jobs/tell.rb", "require \"some_package\"\nSomePackage.publish(\"room:#{id}\", ev, {})\n", 2),
        ("config/channels.json", "{\n  \"channels\": [\"room:1\"]\n}\n", 2),
        ("config/channels.yml", "channels:\n  - \"room:1\"\n", 2),
    ] {
        let seen = repo(&[CLIENT, ("app/room.ts", listens), (path, text)]);
        assert_eq!(
            seen.differences(),
            ["NobodySends: app/room.ts:2 Receives room:{}#created"],
            "{path} {text}"
        );
        let lines = seen.found.lines(&seen.lists);
        let end = format!(", and nothing sends it. Its channel also stands in acme/shop {path}:{line}.");
        assert!(
            lines[1].starts_with("For a person to decide: ") && lines[1].ends_with(&end),
            "{path}: {lines:?}"
        );
    }
    // Without such a text it is firm.
    let seen = repo(&[CLIENT, ("app/room.ts", listens)]);
    assert!(!seen.found.differences[0].is_held());
}
