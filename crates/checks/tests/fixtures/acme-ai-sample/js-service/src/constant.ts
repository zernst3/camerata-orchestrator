// Made-up ticket summarizer of the Acme help desk (acme-ai-sample, #458): the model id is a
// module-level constant in the same file.
import Anthropic from "@anthropic-ai/sdk";

export const SUMMARY_MODEL = "acme-summary-medium-1";

const client = new Anthropic();

export async function summarize(ticket: string) {
  await client.models.list(); // planted: no-entry-twin-of-constant-model-id
  return client.messages.create({ // planted: constant-model-id
    model: SUMMARY_MODEL,
    max_tokens: 300,
    messages: [{ role: "user", content: ticket }],
  });
}
