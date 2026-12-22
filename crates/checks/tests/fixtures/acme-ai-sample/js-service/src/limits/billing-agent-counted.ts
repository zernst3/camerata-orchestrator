// The Acme billing agent, bounded: made up (acme-ai-sample, #382). The loop that runs the tools
// stops after a fixed number of rounds.
import Anthropic from "@anthropic-ai/sdk";

const client = new Anthropic();
const MAX_ROUNDS = 8;

type Message = { role: "user" | "assistant"; content: unknown };

async function think(messages: Message[], tools: unknown[]) {
  return client.messages.create({ // planted: limits-agent-through-a-helper-twin
    model: "acme-large-2",
    max_tokens: 1024,
    tools,
    messages,
  });
}

export async function runCountedBillingAgent(messages: Message[], tools: unknown[], use: (block: unknown) => Promise<string>) {
  for (let round = 0; round < MAX_ROUNDS; round++) {
    const reply = await think(messages, tools);
    messages.push({ role: "assistant", content: reply.content });
    if (reply.stop_reason !== "tool_use") return reply;
    const calls = reply.content.filter((block: { type: string }) => block.type === "tool_use");
    const results = await Promise.all(
      calls.map(async (call: { id: string }) => ({ type: "tool_result", tool_use_id: call.id, content: await use(call) })),
    );
    messages.push({ role: "user", content: results });
  }
  return { stopped: "The assistant stopped after too many steps." };
}
