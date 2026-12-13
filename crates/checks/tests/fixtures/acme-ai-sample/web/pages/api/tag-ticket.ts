// The Acme ticket tagger: a made-up pages/api route (acme-ai-sample, #786) that calls the model
// itself. Its path makes it server code.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_OPENAI_KEY });

export default async function handler(req: { body: { text: string } }, res: { json: (v: unknown) => void }) {
  await client.models.list(); // planted: no-entry-twin-of-runtime-server-path
  const tags = await client.chat.completions.create({ // planted: runtime-server-path
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: req.body.text }],
  });
  res.json(tags);
}
