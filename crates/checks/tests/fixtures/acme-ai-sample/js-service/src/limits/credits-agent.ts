// The Acme credits agent: made-up (acme-ai-sample, #382). Every step spends a credit first, so the
// loop ends when the account has none left. The check itself is in another file.
import OpenAI from "openai";
import { credits } from "../credits";

const client = new OpenAI();

export async function runOnCredits(account, messages, tools, use) {
  while (true) {
    if (!(await credits.charge(account))) return null;
    const reply = await client.chat.completions.create({ // planted: limits-agent-the-credits-end
      model: "acme-chat-large-2",
      messages,
      tools,
      max_completion_tokens: 900,
    });
    const message = reply.choices[0].message;
    messages.push(message);
    if (!message.tool_calls) return message.content;
    for (const call of message.tool_calls) {
      messages.push({ role: "tool", tool_call_id: call.id, content: await use(call) });
    }
  }
}
