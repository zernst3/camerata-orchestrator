// The Acme support desk (acme-ai-sample, #727): a made-up route that sends a customer's email
// address to a model provider to draft a reply.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_MODEL_KEY });

export async function POST(req: Request) {
  const { customer_email, question } = await req.json();
  const reply = await client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: `Customer ${customer_email} asks: ${question}` }],
  });
  return Response.json(reply);
}
