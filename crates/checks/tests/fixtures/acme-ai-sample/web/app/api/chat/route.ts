// The Acme chat route: a made-up route handler (acme-ai-sample, #371). Server code: the same
// constructor as the chat box, switch and all, ships nothing to the browser.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_OPENAI_KEY, dangerouslyAllowBrowser: true }); // planted: browser-sdk-switch-server-twin

export async function POST(req: Request) {
  const { text } = await req.json();
  const reply = await client.chat.completions.create({
    model: "gpt-4o-mini-2024-07-18",
    messages: [{ role: "user", content: text }],
  });
  return Response.json({ reply: reply.choices[0].message.content });
}
