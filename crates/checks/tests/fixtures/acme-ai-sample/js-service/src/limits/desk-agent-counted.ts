// The Acme counted desk agent: made-up (acme-ai-sample, #382). It asks the model of desk-model-counted.ts again after
// every tool result.
import { askDeskCounted } from "./desk-model-counted";

export async function runDeskCounted(messages, tools, use) {
  for (let step = 0; step < 8; step++) {
    const reply = await askDeskCounted(messages, tools);
    const message = reply.choices[0].message;
    messages.push(message);
    if (!message.tool_calls) return message.content;
    for (const call of message.tool_calls) {
      messages.push({ role: "tool", tool_call_id: call.id, content: await use(call) });
    }
  }
}
