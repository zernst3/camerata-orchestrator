// The Acme site helper: a made-up component of an app router package (acme-ai-sample, #786).
// With no "use client" line it is a server component unless a client component imports it, and
// nothing here shows which, so its runtime is not determined.
import OpenAI from "openai";

const client = new OpenAI();

export async function helpText(page: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-app-router-component-undetermined
  return client.chat.completions.create({ // planted: runtime-app-router-component-undetermined
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: page }],
  });
}
