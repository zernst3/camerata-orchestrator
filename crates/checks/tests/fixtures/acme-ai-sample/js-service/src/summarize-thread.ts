// The Acme thread summarizer: a made-up helper (acme-ai-sample, #459). Its system prompt is a
// template file in the repository, read in the call's own function.
import fs from "node:fs";
import path from "node:path";
import OpenAI from "openai";

const client = new OpenAI();

export async function summarizeThread() {
  const template = fs.readFileSync(path.join(__dirname, "..", "prompts", "summarize.txt"), "utf8");
  return client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [{ role: "system", content: template }], // planted: prompt-template-file
  });
}

export async function listModels() {
  return client.models.list(); // planted: no-entry-twin-of-prompt-template-file
}
