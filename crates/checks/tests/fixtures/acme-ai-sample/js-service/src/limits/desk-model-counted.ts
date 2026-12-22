// The model of the Acme counted desk agent: a made-up helper (acme-ai-sample, #382). The loop is in
// desk-agent-counted.ts, and it stops after eight steps.
import OpenAI from "openai";

const client = new OpenAI();

export async function askDeskCounted(messages, tools) {
  return client.chat.completions.create({ model: "acme-chat-large-2", messages, tools, max_completion_tokens: 900 }); // planted: limits-agent-in-two-files-twin
}
