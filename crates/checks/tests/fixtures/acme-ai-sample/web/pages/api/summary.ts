// The Acme summary endpoint: a made-up pages router API route (acme-ai-sample, #371). Server code.
import Anthropic from "@anthropic-ai/sdk";

const client = new Anthropic({ apiKey: process.env.ACME_ANTHROPIC_KEY, dangerouslyAllowBrowser: true }); // planted: browser-sdk-switch-pages-api-twin

export default async function handler(req: { body: { text: string } }, res: { json: (b: unknown) => void }) {
  const reply = await client.messages.create({
    model: "claude-haiku-acme-demo",
    max_tokens: 200,
    messages: [{ role: "user", content: req.body.text }],
  });
  res.json({ reply });
}
