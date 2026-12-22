// The Acme desk agent: made-up (acme-ai-sample, #382). It asks the model of desk-model.ts again after
// every tool result.
import { askDesk } from "./desk-model";

export async function runDesk(messages, tools, use) {
  while (true) {
    const reply = await askDesk(messages, tools);
    const message = reply.choices[0].message;
    messages.push(message);
    if (!message.tool_calls) return message.content;
    for (const call of message.tool_calls) {
      messages.push({ role: "tool", tool_call_id: call.id, content: await use(call) });
    }
  }
}
