// The Acme render helper: a made-up file of a Vite app that also has an Express server
// (acme-ai-sample, #786). Its src/ holds code for both sides, so the path decides nothing.
import OpenAI from "openai";

const client = new OpenAI();

export async function caption(text: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-vite-with-server-twin
  return client.chat.completions.create({ // planted: runtime-vite-with-server-twin
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: text }],
  });
}
