//! Code for tests that stands in a folder of the app: a server that only plays one takes every
//! message, and with it every wrong name.

use super::{repo, Seen};

const PLAYED: &str = "import json\nimport pytest\nfrom websockets.asyncio.server import serve\n\nasync def play(socket):\n    while True:\n        message = json.loads(await socket.recv())\n        assert message[\"type\"] == \"follow\"\n        got.append(message)\n\n@pytest.fixture\nasync def played():\n    async with serve(play, port=1):\n        yield\n";
const SERVER: &str = "from fastapi import FastAPI, WebSocket\napp = FastAPI()\n\n@app.websocket(\"/live\")\nasync def live(socket: WebSocket):\n    hello = await socket.receive_json()\n    if hello[\"type\"] != \"follow\":\n        return await socket.close(1008)\n    message = await socket.receive_json()\n    if message[\"type\"] != \"filter\":\n        return await socket.close(1002)\n    start(message[\"since\"])\n";
const CLIENT: &str = "import json\nfrom websockets.asyncio.client import connect\n\nasync def follow():\n    async with connect(\"ws://localhost/live\") as socket:\n        await socket.send(json.dumps({\"type\": \"follow\"}))\n        await socket.send(json.dumps({\"type\": \"filter\", \"since\": 1}))\n";

fn app(client: &str, helper: &str) -> Seen {
    repo(&[
        ("shop/server.py", SERVER),
        ("shop/client.py", client),
        ("shop/testing/played.py", helper),
    ])
}

#[test]
fn a_server_that_a_test_plays_is_no_receiver() {
    app(CLIENT, PLAYED).is_right();
    let wrong = app(&CLIENT.replace("\"filter\"", "\"fliter\""), PLAYED);
    // Each end names the other one.
    assert_eq!(wrong.differences().len(), 2, "{:#?}", wrong.ends(""));
}

/// The same server without a sign that it is for tests belongs to the app.
#[test]
fn a_server_that_takes_all_and_is_of_the_app_still_counts() {
    let own = PLAYED
        .replace("import pytest\n", "")
        .replace("@pytest.fixture\n", "");
    let seen = app(&CLIENT.replace("\"filter\"", "\"fliter\""), &own);
    // It may take what the client sends. Nobody sends what the other server waits for.
    let found = seen.differences();
    let of_client = found.iter().filter(|line| line.contains("client.py"));
    assert_eq!(of_client.count(), 0, "{found:#?}");
}

/// The word alone, or an import that only one function makes, is no sign.
#[test]
fn a_file_that_only_names_the_test_tool_is_read() {
    for more in [
        "# import pytest\n",
        "TOOL = \"import pytest\"\n",
        "def check():\n    import pytest\n    pytest.main()\n",
        "import pytest_like\n",
        "\"\"\"How to test it:\n\nimport pytest\n\"\"\"\n",
        "HELP = '''\nimport pytest\n'''\n",
    ] {
        let client = format!("{more}{}", CLIENT.replace("\"filter\"", "\"fliter\""));
        let seen = app(&client, "");
        assert_eq!(seen.differences().len(), 2, "{more}: {:#?}", seen.ends(""));
    }
}
