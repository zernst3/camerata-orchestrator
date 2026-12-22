"""Made-up parts agent of the Acme shop (acme-ai-sample, #382), over the Responses API. Nothing ends
the loop but the model."""

from openai import OpenAI

client = OpenAI(timeout=30)


def run_parts_agent(question, tools, use):
    input_list = [{"role": "user", "content": question}]
    while True:
        reply = client.responses.create(model="acme-chat-large-2", input=input_list, tools=tools, max_output_tokens=900)  # planted: limits-py-agent-over-responses
        input_list += reply.output
        calls = [item for item in reply.output if item.type == "function_call"]
        if not calls:
            return reply.output_text
        for call in calls:
            input_list.append({"type": "function_call_output", "call_id": call.call_id, "output": use(call)})
