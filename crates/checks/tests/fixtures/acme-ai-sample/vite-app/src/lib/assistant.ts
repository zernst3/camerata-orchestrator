// The Acme kiosk assistant: a made-up helper of a Vite single-page app (acme-ai-sample, #786).
// Its path says nothing and nothing imports it yet, but everything under a Vite app's src/ is
// bundled for the browser.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: "acme-demo-key" });

export async function suggest(topic: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-browser-spa-src
  return client.chat.completions.create({ // planted: runtime-browser-spa-src
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: topic }],
  });
}
