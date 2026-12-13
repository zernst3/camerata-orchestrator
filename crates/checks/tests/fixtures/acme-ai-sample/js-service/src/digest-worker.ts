// The Acme digest worker: a made-up queue worker (acme-ai-sample, #786). It runs as a background
// job off the request path, so its runtime is a worker.
import { Worker } from "bullmq";
import OpenAI from "openai";

const client = new OpenAI();

export const worker = new Worker("acme-digest", async (job) => {
  await client.models.list(); // planted: no-entry-twin-of-runtime-worker-bullmq
  return client.chat.completions.create({ // planted: runtime-worker-bullmq
    model: "acme-summary-medium-1",
    messages: [{ role: "user", content: job.data.text }],
  });
});
