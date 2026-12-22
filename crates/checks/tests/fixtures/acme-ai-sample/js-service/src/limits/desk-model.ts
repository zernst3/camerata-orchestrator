// The model of the Acme desk agent: a made-up helper (acme-ai-sample, #382). The loop is in
// desk-agent.ts, and nothing there ends it.
import OpenAI from "openai";

const client = new OpenAI();

export async function askDesk(messages, tools) {
  return client.chat.completions.create({ model: "acme-chat-large-2", messages, tools, max_completion_tokens: 900 }); // planted: limits-agent-in-two-files
}
