"""Made-up invoice agent of the Acme billing desk (acme-ai-sample, #382). It keeps going until the
model is happy, which is usually after a few rounds."""

from openai import OpenAI

client = OpenAI(timeout=30)


def run_invoice_agent(messages, tools, use):
    while True:
        reply = client.chat.completions.create(  # planted: limits-agent-with-no-end
            model="acme-chat-large-2",
            messages=messages,
            tools=tools,
            max_tokens=800,
        )
        message = reply.choices[0].message
        messages.append(message)
        if not message.tool_calls:
            return message.content
        for call in message.tool_calls:
            messages.append({"role": "tool", "tool_call_id": call.id, "content": use(call)})
