// The Acme billing agent: made up (acme-ai-sample, #382). One function asks the model, another
// runs the tools and asks again.
import Anthropic from "@anthropic-ai/sdk";

const client = new Anthropic();

type Message = { role: "user" | "assistant"; content: unknown };

async function think(messages: Message[], tools: unknown[]) {
  return client.messages.create({ // planted: limits-agent-through-a-helper
    model: "acme-large-2",
    max_tokens: 1024,
    tools,
    messages,
  });
}

export async function runBillingAgent(messages: Message[], tools: unknown[], use: (block: unknown) => Promise<string>) {
  while (true) {
    const reply = await think(messages, tools);
    messages.push({ role: "assistant", content: reply.content });
    if (reply.stop_reason !== "tool_use") return reply;
    const calls = reply.content.filter((block: { type: string }) => block.type === "tool_use");
    const results = await Promise.all(
      calls.map(async (call: { id: string }) => ({ type: "tool_result", tool_use_id: call.id, content: await use(call) })),
    );
    messages.push({ role: "user", content: results });
  }
}
