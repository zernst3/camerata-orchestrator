"""Made-up plugin agent of the Acme billing desk (acme-ai-sample, #460): the tools come from
plugins loaded at runtime, so the code does not list them."""

import anthropic

client = anthropic.Anthropic()


def plugin_reply(question, plugins):
    tools = [plugin.tool_schema() for plugin in plugins]
    return client.messages.create(  # planted: tools-set-at-runtime
        model="acme-chat-large-2",
        max_tokens=400,
        tools=tools,
        messages=[{"role": "user", "content": question}],
    )
