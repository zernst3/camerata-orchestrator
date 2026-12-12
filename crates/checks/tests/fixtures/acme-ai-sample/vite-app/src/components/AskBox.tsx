// The Acme kiosk ask box: a made-up component of a Vite single-page app (acme-ai-sample, #786).
// It has no "use client" line, and needs none: a Vite app's components all run in the browser,
// whatever the Next.js package beside it does.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: "acme-demo-key" });

export async function ask(question: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-browser-sibling-package
  return client.chat.completions.create({ // planted: runtime-browser-sibling-package
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: question }],
  });
}
