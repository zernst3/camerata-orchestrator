// The Acme thumbnail captioner: a made-up helper (acme-ai-sample, #786) that starts a Node worker
// thread. A thread is not a queue worker, and nothing else shows where this file runs.
import { Worker } from "node:worker_threads";
import OpenAI from "openai";

const client = new OpenAI();

export function startResizer() {
  return new Worker(new URL("./resize.js", import.meta.url));
}

export async function caption(text: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-worker-threads-twin
  return client.chat.completions.create({ // planted: runtime-worker-threads-twin
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: text }],
  });
}
