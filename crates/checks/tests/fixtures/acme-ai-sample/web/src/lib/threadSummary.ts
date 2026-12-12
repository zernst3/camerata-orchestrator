// The Acme thread summarizer: a made-up shared helper (acme-ai-sample, #786). It imports a model
// SDK, which never makes a file browser code: only the API route below imports it.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_OPENAI_KEY });

export async function summarizeThread(text: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-server-shared-lib-twin
  return client.chat.completions.create({ // planted: runtime-server-shared-lib-twin
    model: "acme-summary-medium-1",
    messages: [{ role: "user", content: text }],
  });
}
