"""Made-up invoice agent of the Acme billing desk, bounded (acme-ai-sample, #382): it stops after a
number of steps and says so."""

from openai import OpenAI

client = OpenAI(timeout=30)


def run_counted_invoice_agent(messages, tools, use, max_steps=8):
    steps = 0
    while True:
        steps += 1
        if steps > max_steps:
            return "The assistant stopped after too many steps."
        reply = client.chat.completions.create(  # planted: limits-agent-with-no-end-twin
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
