//! #1061, from the PR 1020 round 2 review: a model call whose receiver is neither a plain name
//! nor a call (`clients["openai"].chat.completions.create(...)`) reaches the shape rule like a
//! plain name, so it is listed with the provider not determined and never dropped. Every model
//! id is made up (`acme-*`).

use super::*;

/// One entry recognized by its shape: the model is read and the provider is not determined.
#[track_caller]
fn by_shape(path: &str, source: &str, library: &str, model: &str) {
    let site = one(path, source);
    assert_eq!(site.library, library, "{source}");
    assert_eq!(site.model, literal(model), "{source}");
    assert_eq!(provider(&site), None, "{source}");
    let reason = site.provider.reason().expect("no provider").as_str();
    assert!(reason.contains("recognized by its shape"), "{reason}");
}

/// The library a plain name gives for the same method, which every other receiver must match.
fn library_of(path: &str, source: &str) -> String {
    one(path, source).library
}

#[test]
fn a_javascript_call_on_a_subscript_or_other_receiver_is_listed_by_its_shape() {
    let chat = library_of(
        "src/a.ts",
        "export const go = (c: any) => c.chat.completions.create({ model: \"acme-chat\" });\n",
    );
    for receiver in [
        "clients[\"openai\"]",
        "clients[name]",
        "clients[0]",
        "clients?.[name]",
        "this.clients[name]",
        "getClients()[name]",
        "(primary ?? backup)",
        "(kind ? primary : backup)",
        "new LocalClient()",
    ] {
        by_shape(
            "src/a.ts",
            &format!(
                "class LocalClient {{}}\nexport function go(clients: any, name: string, kind: boolean, primary: any, backup: any, getClients: any) {{\n  return {receiver}.chat.completions.create({{ model: \"acme-chat\" }});\n}}\n"
            ),
            &chat,
            "acme-chat",
        );
    }
}

#[test]
fn a_python_call_on_a_subscript_or_other_receiver_is_listed_by_its_shape() {
    let chat = library_of(
        "app/a.py",
        "def go(c):\n    return c.chat.completions.create(model=\"acme-chat\")\n",
    );
    for receiver in [
        "clients[\"openai\"]",
        "clients[name]",
        "clients[0]",
        "self.clients[name]",
        "get_clients()[name]",
        "(primary or backup)",
        "(primary if kind else backup)",
    ] {
        by_shape(
            "app/a.py",
            &format!(
                "def go(self, clients, name, kind, primary, backup, get_clients):\n    return {receiver}.chat.completions.create(model=\"acme-chat\")\n"
            ),
            &chat,
            "acme-chat",
        );
    }
}

#[test]
fn the_messages_method_on_a_subscript_is_listed_in_both_languages() {
    let ecma = library_of(
        "src/a.ts",
        "export const go = (c: any) => c.messages.create({ model: \"acme-msg\" });\n",
    );
    by_shape(
        "src/a.ts",
        "export const go = (registry: any, name: string) => registry[name].messages.create({ model: \"acme-msg\" });\n",
        &ecma,
        "acme-msg",
    );
    let python = library_of(
        "app/a.py",
        "def go(c):\n    return c.messages.create(model=\"acme-msg\")\n",
    );
    by_shape(
        "app/a.py",
        "def go(registry, name):\n    return registry[name].messages.create(model=\"acme-msg\")\n",
        &python,
        "acme-msg",
    );
}

/// The twins: no model, or a method of one segment after the receiver, is no entry, as on a
/// plain name.
#[test]
fn a_subscript_receiver_with_no_model_or_one_segment_is_not_an_entry() {
    for call in [
        "registry[name].messages.create({ max_tokens: 5 })",
        "registry[name].create({ model: \"acme-one\" })",
        "registry[name]({ model: \"acme-one\" })",
    ] {
        none(
            "src/a.ts",
            &format!("export const go = (registry: any, name: string) => {call};\n// messages\n"),
        );
    }
    for call in [
        "registry[name].messages.create(max_tokens=5)",
        "registry[name].create(model=\"acme-one\")",
        "registry[name](model=\"acme-one\")",
    ] {
        none(
            "app/a.py",
            &format!("def go(registry, name):\n    return {call}\n# messages\n"),
        );
    }
}

/// In JavaScript `client["chat"]` is `client.chat`: a string subscript is read as the property
/// it names, so the call keeps its own library and provider instead of a shorter method's.
#[test]
fn a_javascript_string_subscript_is_the_property_it_names() {
    for call in [
        "client[\"chat\"].completions.create",
        "client.chat['completions'].create",
        "client[\"chat\"][\"completions\"][\"create\"]",
    ] {
        let site = one(
            "src/a.ts",
            &format!("import OpenAI from \"openai\";\nconst client = new OpenAI();\nexport const go = () => {call}({{ model: \"acme-chat\" }});\n"),
        );
        assert_eq!(site.library, "openai", "{call}");
        assert_eq!(provider(&site), Some("openai"), "{call}");
    }
    let stored = one(
        "src/a.ts",
        "import OpenAI from \"openai\";\nconst clients: any = {};\nclients[\"main\"] = new OpenAI();\nexport const go = () => clients.main.chat.completions.create({ model: \"acme-chat\" });\n",
    );
    assert_eq!(provider(&stored), Some("openai"));
}

/// A registry object of a class that is not an SDK's may hold SDK clients: a subscript into it is
/// listed whether the key is a string or a name, though a method called on the object itself is
/// known not to be a model call.
#[test]
fn a_subscript_into_an_object_of_another_class_is_listed_by_its_shape() {
    let source = |receiver: &str| {
        format!(
            "import {{ Registry }} from \"acme-registry\";\nconst clients = new Registry();\nexport const go = (name: string) => {receiver}.chat.completions.create({{ model: \"acme-chat\" }});\n"
        )
    };
    let chat = library_of(
        "src/a.ts",
        "export const go = (c: any) => c.chat.completions.create({ model: \"acme-chat\" });\n",
    );
    for receiver in ["clients[name]", "clients[\"openai\"]"] {
        by_shape("src/a.ts", &source(receiver), &chat, "acme-chat");
    }
    none("src/a.ts", &source("clients"));
}
