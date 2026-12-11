// The Acme reply drafter: a made-up helper imported from both sides (acme-ai-sample, #786): a
// client component and an API route. Where the call runs is not determined.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_OPENAI_KEY });

export async function draftReply(text: string) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-both-sides-undetermined
  return client.chat.completions.create({ // planted: runtime-both-sides-undetermined
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: text }],
  });
}
